//! `mygearpanel-cli` command line tool.
//!
//! All logic lives in [`execute`], which takes the arguments, a way to find
//! devices and a pause, and returns the text to print. `main` only does I/O and
//! picks the exit code, so `execute` can be unit tested without spawning a process or
//! touching hardware.

#![forbid(unsafe_code)]

use std::fmt;
use std::process::ExitCode;
use std::time::Duration;

use mygearpanel_core::{
    Battery, Brightness, Connection, Device, DeviceKind, Dpi, LiftOff, Lighting, PollingRate,
    RgbColor, ScrollGuard, Setting, SettingKind, SurfaceMode, SwitchMode,
};
use mygearpanel_devices::connected_devices_except;

#[cfg(windows)]
mod hid_cmd;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "\
mygearpanel-cli - one tool for the settings of your mouse, keyboard and headset

USAGE:
    mygearpanel-cli <COMMAND>

COMMANDS:
    list            List supported devices that are connected, with their
                    connection and battery (not a keyboard on Bluetooth)
    get <SETTING> [--device <VID:PID>]
                    Read a setting of the first device that supports it, or
                    of the one with these IDs (list shows them):
                    dpi, dpi-xy, lift-off, surface, switches, polling-rate,
                    lighting, brightness, sleep, debounce (both can only be
                    read, not set) or
                    battery (only of a mouse; list shows it for every device)
    set <SETTING> <VALUE> [--device <VID:PID>]
                    Change a setting of the first device that supports it, or
                    of the one with these IDs:
                    set dpi 1600, set dpi-xy 1600 800, set lift-off low,
                    set surface gaming, set switches optical,
                    set scroll-guard 300 (100 to 1000 ms, or off),
                    set polling-rate 2000, set lighting 00aaff [80],
                    set lighting onboard (lift-off takes low, medium or
                    high, in lower case)
    hid list        List HID interfaces (developer tool, Windows only)
    hid caps <VID:PID> <USAGE_PAGE[:USAGE]>
                    Print the declared input, output and feature report lengths
    hid send <VID:PID> <USAGE_PAGE[:USAGE]> <HEX BYTES> --yes-write-raw
                    Write one report, print the reports read for 500 ms
    hid listen <VID:PID> <USAGE_PAGE[:USAGE]>... <SECONDS>
                    Print the reports a device sends on its own
    hid feature <VID:PID> <USAGE_PAGE[:USAGE]> <HEX BYTES> --yes-write-raw
                    Send one HID feature report to the chosen collection.
                    WARNING: hid send and hid feature send your bytes as
                    they are. Wrong ones can change or damage a device, so
                    both need --yes-write-raw.

OPTIONS:
    -h, --help      Print this help
    -V, --version   Print the version";

/// The settings `get` and `set` know, as typed on the command line.
const SETTING_NAMES: &str = "dpi, dpi-xy, lift-off, surface, switches, scroll-guard, polling-rate, lighting, brightness, \
     sleep, debounce or battery";

/// Errors the CLI reports to the user.
#[derive(Debug, PartialEq, Eq)]
enum CliError {
    /// The arguments did not make sense. Exit code 2, like most CLI tools.
    Usage(String),
    /// The arguments were fine, but talking to the hardware failed. Exit code 1.
    Failed(String),
}

impl CliError {
    /// Returns the process exit code for this error.
    fn exit_code(&self) -> ExitCode {
        match self {
            Self::Usage(_) => ExitCode::from(2),
            Self::Failed(_) => ExitCode::FAILURE,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => {
                write!(f, "{message}\n\nRun `mygearpanel-cli --help` for usage.")
            }
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl From<mygearpanel_core::Error> for CliError {
    /// A value the device rejects is wrong usage; everything else failed.
    fn from(error: mygearpanel_core::Error) -> Self {
        match error {
            mygearpanel_core::Error::InvalidValue { .. } => Self::Usage(error.to_string()),
            other => Self::Failed(other.to_string()),
        }
    }
}

/// What `get` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Query {
    /// The current value of one setting.
    Setting(SettingKind),
    /// The battery level.
    Battery,
}

/// What `set` applies to a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SetRequest {
    /// One standalone setting.
    One(Setting),
    /// A static RGB color together with a brightness percentage.
    LightingWithBrightness {
        color: RgbColor,
        brightness: Brightness,
    },
}

/// The devices a command works on.
type Devices = Vec<Box<dyn Device + Send>>;

/// The vendor and the product ID of a device.
type DeviceIds = (u16, u16);

/// Returns the connected devices, without a headset or a Corsair keyboard
/// whose vendor application runs: that one would lose its answers to us.
fn connected_devices() -> Devices {
    #[cfg(windows)]
    let skipped: Vec<u16> = [
        (
            mygearpanel_devices::TURTLE_BEACH_APP_PROCESSES,
            mygearpanel_devices::TURTLE_BEACH_VENDOR_ID,
        ),
        (
            mygearpanel_devices::CORSAIR_APP_PROCESSES,
            mygearpanel_devices::CORSAIR_VENDOR_ID,
        ),
    ]
    .into_iter()
    .filter(|(processes, _)| mygearpanel_win::any_process_running(processes))
    .map(|(_, vendor_id)| vendor_id)
    .collect();
    #[cfg(not(windows))]
    let skipped: Vec<u16> = Vec::new();
    connected_devices_except(&|vendor_id, _| skipped.contains(&vendor_id))
}

/// How long after a look that did not find the wanted device the devices are looked
/// for again.
/// Windows needs a moment after a cable was plugged in or pulled out.
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(1);

/// Returns the devices that `discover` finds; when none of them `is_wanted`, it
/// looks once more after `pause`.
fn look_twice(
    discover: impl Fn() -> Devices,
    pause: impl FnOnce(),
    is_wanted: impl Fn(&dyn Device) -> bool,
) -> Devices {
    let devices = discover();
    if devices.iter().any(|device| is_wanted(device.as_ref())) {
        return devices;
    }
    // They are opened anew by the second look.
    drop(devices);
    pause();
    discover()
}

fn main() -> ExitCode {
    let pause = || std::thread::sleep(LOOK_AGAIN_AFTER);
    match execute(std::env::args().skip(1), connected_devices, pause) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            err.exit_code()
        }
    }
}

/// The `hid` commands exist only on Windows.
#[cfg(not(windows))]
fn hid(_args: &[String]) -> Result<String, CliError> {
    Err(CliError::Usage(
        "the hid commands work only on Windows".to_owned(),
    ))
}

#[cfg(windows)]
use hid_cmd::hid;

/// Executes the command given by `args` (without the program name).
///
/// `discover` finds the devices; it is called only by commands that need them, and
/// once more after `pause` when the device that the command is for is missing.
/// Returns what should be printed on stdout.
fn execute<I, S>(
    args: I,
    discover: impl Fn() -> Devices,
    pause: impl FnOnce(),
) -> Result<String, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        return Ok(HELP.to_owned());
    };
    let mut rest: Vec<String> = args.map(|arg| arg.as_ref().to_owned()).collect();

    match command.as_ref() {
        "-h" | "--help" => no_arguments(&rest).map(|()| HELP.to_owned()),
        "-V" | "--version" => no_arguments(&rest).map(|()| format!("mygearpanel-cli {VERSION}")),
        "list" => {
            no_arguments(&rest)?;
            Ok(list(&mut look_twice(discover, pause, |_| true)))
        }
        "get" => {
            let chosen = take_device_option(&mut rest)?;
            let query = parse_get(&rest)?;
            let devices = look_twice(discover, pause, |device| {
                is_wanted(device, chosen, || answers(device, query, chosen))
            });
            get(query, chosen, &mut only_chosen(devices, chosen)?)
        }
        "set" => {
            let chosen = take_device_option(&mut rest)?;
            let setting = parse_set(&rest)?;
            let devices = look_twice(discover, pause, |device| {
                is_wanted(device, chosen, || {
                    device.supported_settings().contains(&setting.kind())
                })
            });
            set(setting, &mut only_chosen(devices, chosen)?)
        }
        "hid" => hid(&rest),
        other => Err(CliError::Usage(format!("unknown command: {other}"))),
    }
}

/// Takes `--device <VID:PID>` out of `args` and returns its IDs.
fn take_device_option(args: &mut Vec<String>) -> Result<Option<DeviceIds>, CliError> {
    let Some(index) = args.iter().position(|arg| arg == "--device") else {
        return Ok(None);
    };
    let Some(ids) = args.get(index + 1) else {
        return Err(CliError::Usage(
            "--device needs VID:PID, as `mygearpanel-cli list` shows them".to_owned(),
        ));
    };
    let ids = parse_vid_pid(ids)?;
    args.drain(index..=index + 1);
    Ok(Some(ids))
}

/// Tells whether `device` has the IDs `chosen`, or none was chosen.
fn is_chosen(device: &dyn Device, chosen: Option<DeviceIds>) -> bool {
    let info = device.info();
    chosen.is_none_or(|ids| ids == (info.vendor_id, info.product_id))
}

/// Tells whether a command is for `device`: it is the one `chosen`, or none was
/// chosen and it `can_do` what is asked.
fn is_wanted(
    device: &dyn Device,
    chosen: Option<DeviceIds>,
    can_do: impl FnOnce() -> bool,
) -> bool {
    is_chosen(device, chosen) && (chosen.is_some() || can_do())
}

/// Tells whether `query` is one for `device`; `chosen` tells whether the user picked
/// the device.
fn answers(device: &dyn Device, query: Query, chosen: Option<DeviceIds>) -> bool {
    let supported = device.supported_settings();
    match query {
        // The level of a headset or a keyboard would pass for the one of a mouse
        // that is asleep; `list` names the device.
        Query::Battery => chosen.is_some() || device.info().kind == DeviceKind::Mouse,
        Query::Setting(SettingKind::Lighting) => {
            supported.contains(&SettingKind::Lighting)
                || supported.contains(&SettingKind::StoredLight)
        }
        Query::Setting(kind) => supported.contains(&kind),
    }
}

/// Returns the device with the IDs `chosen` out of `devices`, or all of them if
/// none was chosen.
fn only_chosen(mut devices: Devices, chosen: Option<DeviceIds>) -> Result<Devices, CliError> {
    devices.retain(|device| is_chosen(device.as_ref(), chosen));
    if let Some((vendor_id, product_id)) = chosen
        && devices.is_empty()
    {
        return Err(CliError::Failed(format!(
            "no supported device {vendor_id:04x}:{product_id:04x} found"
        )));
    }
    Ok(devices)
}

/// Parses `046d:c54d` into vendor and product id.
fn parse_vid_pid(text: &str) -> Result<DeviceIds, CliError> {
    let usage = || {
        CliError::Usage(format!(
            "expected VID:PID in hex, like 046d:c54d, got: {text}"
        ))
    };
    let (vid, pid) = text.split_once(':').ok_or_else(usage)?;
    let vid = u16::from_str_radix(vid, 16).map_err(|_| usage())?;
    let pid = u16::from_str_radix(pid, 16).map_err(|_| usage())?;
    Ok((vid, pid))
}

/// Fails on a leftover argument.
fn no_arguments(rest: &[String]) -> Result<(), CliError> {
    match rest.first() {
        Some(extra) => Err(CliError::Usage(format!("unexpected argument: {extra}"))),
        None => Ok(()),
    }
}

/// Parses the words after `get`.
fn parse_get(args: &[String]) -> Result<Query, CliError> {
    let Some((name, rest)) = args.split_first() else {
        return Err(CliError::Usage(format!(
            "get needs a setting: {SETTING_NAMES}"
        )));
    };
    no_arguments(rest)?;
    match name.as_str() {
        "dpi" => Ok(Query::Setting(SettingKind::Dpi)),
        "dpi-xy" => Ok(Query::Setting(SettingKind::DpiXy)),
        "lift-off" => Ok(Query::Setting(SettingKind::LiftOff)),
        "surface" => Ok(Query::Setting(SettingKind::Surface)),
        "switches" => Ok(Query::Setting(SettingKind::Switches)),
        "scroll-guard" => Ok(Query::Setting(SettingKind::ScrollGuard)),
        "polling-rate" => Ok(Query::Setting(SettingKind::PollingRate)),
        "lighting" => Ok(Query::Setting(SettingKind::Lighting)),
        "brightness" => Ok(Query::Setting(SettingKind::Brightness)),
        "sleep" => Ok(Query::Setting(SettingKind::Sleep)),
        "debounce" => Ok(Query::Setting(SettingKind::Debounce)),
        "battery" => Ok(Query::Battery),
        other => Err(unknown_setting(other)),
    }
}

/// Parses the words after `set` into the request to apply.
///
/// Values are checked here as far as every device agrees (a DPI in
/// 50..=50000, a known rate); the device checks its own limits.
fn parse_set(args: &[String]) -> Result<SetRequest, CliError> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let request = match words.as_slice() {
        ["dpi", value] => SetRequest::One(Setting::Dpi(Dpi::new(parse_number("dpi", value)?)?)),
        ["dpi-xy", x, y] => SetRequest::One(Setting::DpiXy {
            x: Dpi::new(parse_number("dpi-xy", x)?)?,
            y: Dpi::new(parse_number("dpi-xy", y)?)?,
        }),
        ["lift-off", value] => SetRequest::One(Setting::LiftOff(value.parse::<LiftOff>()?)),
        ["surface", value] => SetRequest::One(Setting::Surface(value.parse::<SurfaceMode>()?)),
        ["switches", value] => SetRequest::One(Setting::Switches(value.parse::<SwitchMode>()?)),
        ["scroll-guard", value] => {
            SetRequest::One(Setting::ScrollGuard(value.parse::<ScrollGuard>()?))
        }
        ["polling-rate", value] => SetRequest::One(Setting::PollingRate(PollingRate::from_hz(
            parse_number("polling-rate", value)?,
        )?)),
        ["lighting", value] => SetRequest::One(Setting::Lighting(value.parse::<Lighting>()?)),
        ["lighting", color, brightness] => {
            if *color == "onboard" {
                return Err(CliError::Usage(
                    "onboard lighting does not take a brightness".to_owned(),
                ));
            }
            SetRequest::LightingWithBrightness {
                color: color.parse::<RgbColor>()?,
                brightness: parse_brightness(brightness)?,
            }
        }
        ["brightness", value] => SetRequest::One(Setting::Brightness(parse_brightness(value)?)),
        // Only the app saves a backup of what a device stores first.
        ["sleep", ..] => {
            return Err(CliError::Usage(
                "sleep can only be read here; change the sleep time in the app".to_owned(),
            ));
        }
        ["debounce", ..] => {
            return Err(CliError::Usage(
                "debounce can only be read here; change the debounce level in the app".to_owned(),
            ));
        }
        ["dpi-xy", ..] => {
            return Err(CliError::Usage(
                "dpi-xy needs two values: X and Y, like `set dpi-xy 1600 800`".to_owned(),
            ));
        }
        ["lighting", ..] => {
            return Err(CliError::Usage(
                "lighting takes a color (rrggbb), optional brightness (0-100), or onboard"
                    .to_owned(),
            ));
        }
        [
            name @ ("dpi" | "lift-off" | "surface" | "switches" | "scroll-guard" | "polling-rate"
            | "brightness"),
            ..,
        ] => {
            return Err(CliError::Usage(format!("{name} needs exactly one value")));
        }
        [other, ..] => return Err(unknown_setting(other)),
        [] => {
            return Err(CliError::Usage(
                "set needs a setting and a value, like `set dpi 1600`".to_owned(),
            ));
        }
    };
    Ok(request)
}

/// Parses a brightness percentage (`0..=100`).
fn parse_brightness(value: &str) -> Result<Brightness, CliError> {
    let raw = parse_number("brightness", value)?;
    let percent = u8::try_from(raw).map_err(|_| mygearpanel_core::Error::InvalidValue {
        setting: SettingKind::Brightness,
        reason: format!("{raw} is outside {}..={}", Brightness::MIN, Brightness::MAX),
    })?;
    Ok(Brightness::new(percent)?)
}

/// Builds the error for a setting name `get` and `set` do not know.
fn unknown_setting(name: &str) -> CliError {
    CliError::Usage(format!(
        "unknown setting: {name} (expected {SETTING_NAMES})"
    ))
}

/// Parses a number typed for `setting`.
fn parse_number(setting: &str, text: &str) -> Result<u32, CliError> {
    text.parse()
        .map_err(|_| CliError::Usage(format!("{setting} needs a whole number, got: {text}")))
}

/// Formats the output of the `list` command.
fn list(devices: &mut Devices) -> String {
    if devices.is_empty() {
        return "No supported devices found.".to_owned();
    }
    devices
        .iter_mut()
        .map(|device| {
            let battery = match device.battery() {
                Ok(Some(battery)) => format!("battery {}", format_battery(battery)),
                Ok(None) if !has_battery(device.as_mut()) => "no battery".to_owned(),
                Ok(None) | Err(_) => "battery unknown".to_owned(),
            };
            let info = device.info();
            let connection = match device.connection() {
                Connection::Wired => "wired",
                Connection::Wireless => "wireless",
                Connection::Bluetooth => "bluetooth",
            };
            format!(
                "{:04x}:{:04x}  {:?}  {}  {connection}  {battery}",
                info.vendor_id, info.product_id, info.kind, info.name
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `device` has a battery, also one whose level it does not tell.
fn has_battery(device: &mut dyn Device) -> bool {
    device.capabilities().is_ok_and(|caps| caps.battery)
}

/// Reads `query` from the first of `devices` that supports it; `chosen` tells
/// whether the user picked the device.
fn get(query: Query, chosen: Option<DeviceIds>, devices: &mut Devices) -> Result<String, CliError> {
    match query {
        Query::Battery => {
            let devices = devices
                .iter_mut()
                .filter(|device| answers(device.as_ref(), query, chosen));
            // A level comes before one that is unknown, and that before an error.
            let mut is_unknown = false;
            let mut first_error = None;
            for device in devices {
                match device.battery() {
                    Ok(Some(battery)) => return Ok(format_battery(battery)),
                    Ok(None) => is_unknown |= has_battery(device.as_mut()),
                    Err(error) => {
                        first_error.get_or_insert(error);
                    }
                }
            }
            if is_unknown {
                return Ok("unknown".to_owned());
            }
            if let Some(error) = first_error {
                return Err(error.into());
            }
            Err(CliError::Failed(
                if chosen.is_some() {
                    "this device has no battery"
                } else {
                    "no supported device found"
                }
                .to_owned(),
            ))
        }
        Query::Setting(kind) => {
            let kind = match kind {
                SettingKind::Lighting => light_kind(devices),
                other => other,
            };
            let device = device_for_setting(devices, kind)?;
            match device.read(kind)? {
                Some(setting) => Ok(format_setting(setting)),
                None => Err(CliError::Failed(format!(
                    "this device cannot report its {kind}"
                ))),
            }
        }
    }
}

/// Returns the kind of light that the first device with a light has: one that a
/// program sets, or one that a keyboard computes itself and stores.
fn light_kind(devices: &Devices) -> SettingKind {
    devices
        .iter()
        .flat_map(|device| device.supported_settings())
        .copied()
        .find(|kind| matches!(kind, SettingKind::Lighting | SettingKind::StoredLight))
        .unwrap_or(SettingKind::Lighting)
}

impl SetRequest {
    /// The setting that a device must support to take the request.
    fn kind(self) -> SettingKind {
        match self {
            Self::One(setting) => setting.kind(),
            Self::LightingWithBrightness { .. } => SettingKind::Lighting,
        }
    }
}

/// Applies `request` to the first device that supports it, and says which it was.
fn set(request: SetRequest, devices: &mut Devices) -> Result<String, CliError> {
    match request {
        SetRequest::One(Setting::Brightness(brightness)) => {
            let device = device_for_setting(devices, SettingKind::Brightness)?;
            let caps = device.capabilities()?;
            if caps
                .lighting
                .is_some_and(|lighting| !lighting.brightness.is_independent())
            {
                return Err(CliError::Failed(
                    "this device has no separate hardware brightness; set color and brightness \
                     together with `mygearpanel-cli set lighting rrggbb <percent>`"
                        .to_owned(),
                ));
            }
            device.apply(Setting::Brightness(brightness))?;
            Ok(format!(
                "{}: {} set to {brightness}",
                device.info().name,
                SettingKind::Brightness
            ))
        }
        SetRequest::One(setting) => {
            let device = device_for_setting(devices, setting.kind())?;
            device.apply(setting)?;
            Ok(format!(
                "{}: {} set to {}",
                device.info().name,
                setting.kind(),
                format_setting(setting)
            ))
        }
        SetRequest::LightingWithBrightness { color, brightness } => {
            let device = device_for_setting(devices, SettingKind::Lighting)?;
            device.apply(Setting::Brightness(brightness))?;
            device.apply(Setting::Lighting(Lighting::Static(color)))?;
            Ok(format!(
                "{}: {} set to {color} at {brightness}",
                device.info().name,
                SettingKind::Lighting
            ))
        }
    }
}

/// Returns the first device that supports `kind`; for the brightness rather
/// one with a brightness of its own, which can be read and set alone.
fn device_for_setting(
    devices: &mut Devices,
    kind: SettingKind,
) -> Result<&mut (dyn Device + Send + 'static), CliError> {
    if devices.is_empty()
        || devices
            .iter()
            .all(|device| device.supported_settings().is_empty())
    {
        return Err(CliError::Failed("no supported device found".to_owned()));
    }
    let independent = devices.iter_mut().position(|device| {
        kind == SettingKind::Brightness
            && device.supported_settings().contains(&kind)
            && device
                .capabilities()
                .is_ok_and(|caps| caps.lighting.is_some_and(|l| l.brightness.is_independent()))
    });
    independent
        .or_else(|| {
            devices
                .iter()
                .position(|device| device.supported_settings().contains(&kind))
        })
        .and_then(|index| devices.get_mut(index))
        .map(AsMut::as_mut)
        .ok_or_else(|| mygearpanel_core::Error::UnsupportedSetting(kind).into())
}

/// Formats the value of a setting.
fn format_setting(setting: Setting) -> String {
    match setting {
        Setting::Dpi(dpi) => dpi.to_string(),
        Setting::DpiXy { x, y } => format!("X {x}, Y {y}"),
        Setting::DpiLevels(levels) => levels.to_string(),
        Setting::PollingRate(rate) => rate.to_string(),
        Setting::LiftOff(lift_off) => lift_off.to_string(),
        Setting::Surface(mode) => mode.to_string(),
        Setting::Switches(mode) => mode.to_string(),
        Setting::ScrollGuard(guard) => guard
            .ms()
            .map_or_else(|| guard.to_string(), |ms| format!("{ms} ms")),
        Setting::Lighting(lighting) => lighting.to_string(),
        Setting::Brightness(brightness) => brightness.to_string(),
        Setting::Sleep(time) => time.to_string(),
        Setting::Debounce(level) => level.to_string(),
        Setting::StoredLight(light) => light.to_string(),
        // No command reads or changes a headset setting yet.
        Setting::Headset(setting) => format!("{setting:?}"),
    }
}

/// Formats a battery state: `80%`, or `80%, charging`.
fn format_battery(battery: Battery) -> String {
    if battery.charging {
        format!("{}%, charging", battery.percent)
    } else {
        format!("{}%", battery.percent)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use mygearpanel_core::{
        Capabilities, DebounceLevel, DeviceEvent, DeviceInfo, DeviceKind, SleepTime,
    };

    use super::*;

    /// A device that remembers the settings it was given.
    struct FakeMouse {
        info: DeviceInfo,
        dpi: Dpi,
        battery: Option<Battery>,
        /// Whether it does not answer when asked for its battery.
        is_silent: bool,
    }

    impl FakeMouse {
        /// One whose battery only tells levels.
        fn without_charge() -> Box<dyn Device + Send> {
            Box::new(Self {
                battery: None,
                ..Self::new(DeviceKind::Mouse)
            })
        }

        fn boxed() -> Box<dyn Device + Send> {
            Self::of_kind(DeviceKind::Mouse)
        }

        fn of_kind(kind: DeviceKind) -> Box<dyn Device + Send> {
            Box::new(Self::new(kind))
        }

        fn new(kind: DeviceKind) -> Self {
            Self {
                info: DeviceInfo {
                    vendor_id: 0x046d,
                    product_id: 0x40a9,
                    name: "Test Mouse".to_owned(),
                    kind,
                },
                dpi: Dpi::new(800).unwrap(),
                battery: Some(Battery::new(80, true).unwrap()),
                is_silent: false,
            }
        }
    }

    impl Device for FakeMouse {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[SettingKind::Dpi]
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            match setting {
                Setting::Dpi(dpi) if dpi.get() <= 32_000 => {
                    self.dpi = dpi;
                    Ok(())
                }
                Setting::Dpi(dpi) => Err(mygearpanel_core::Error::InvalidValue {
                    setting: SettingKind::Dpi,
                    reason: format!("{dpi} is above 32000"),
                }),
                other => Err(mygearpanel_core::Error::UnsupportedSetting(other.kind())),
            }
        }

        fn connection(&self) -> Connection {
            Connection::Wireless
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Ok(Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: true,
                oled: None,
                lighting: None,
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            })
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            match kind {
                SettingKind::Dpi => Ok(Some(Setting::Dpi(self.dpi))),
                other => Err(mygearpanel_core::Error::UnsupportedSetting(other)),
            }
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            if self.is_silent {
                return Err(mygearpanel_core::Error::Timeout);
            }
            Ok(self.battery)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }
    }

    /// A wired keyboard with no mouse settings and no battery.
    struct FakeKeyboard {
        info: DeviceInfo,
    }

    impl FakeKeyboard {
        fn boxed() -> Box<dyn Device + Send> {
            Box::new(Self {
                info: DeviceInfo {
                    vendor_id: 0x1038,
                    product_id: 0x1610,
                    name: "Apex Pro".to_owned(),
                    kind: DeviceKind::Keyboard,
                },
            })
        }
    }

    impl Device for FakeKeyboard {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[]
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            Err(mygearpanel_core::Error::UnsupportedSetting(setting.kind()))
        }

        fn connection(&self) -> Connection {
            Connection::Wired
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Err(mygearpanel_core::Error::Disconnected)
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            Err(mygearpanel_core::Error::UnsupportedSetting(kind))
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            Ok(None)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }
    }

    fn no_devices() -> Devices {
        Vec::new()
    }

    /// Runs `args` without the pause between two looks for the devices.
    fn run<S: AsRef<str>>(
        args: impl IntoIterator<Item = S>,
        discover: impl Fn() -> Devices,
    ) -> Result<String, CliError> {
        execute(args, discover, || {})
    }

    fn one_mouse() -> Devices {
        vec![FakeMouse::boxed()]
    }

    fn one_keyboard() -> Devices {
        vec![FakeKeyboard::boxed()]
    }

    fn keyboard_and_mouse() -> Devices {
        vec![FakeKeyboard::boxed(), FakeMouse::boxed()]
    }

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn help_commands_are_documented_in_cli_md() {
        let doc = include_str!("../../../docs/CLI.md");
        let commands: Vec<&str> = HELP
            .lines()
            .skip_while(|line| *line != "COMMANDS:")
            .take_while(|line| *line != "OPTIONS:")
            .filter(|line| line.starts_with("    ") && !line.starts_with("     "))
            .map(|line| {
                let line = line.trim_start();
                let end = [line.find(" <"), line.find("  ")]
                    .into_iter()
                    .flatten()
                    .min()
                    .unwrap_or(line.len());
                &line[..end]
            })
            .collect();

        assert_eq!(
            commands,
            [
                "list",
                "get",
                "set",
                "hid list",
                "hid caps",
                "hid send",
                "hid listen",
                "hid feature"
            ],
            "the help's command lines changed"
        );
        for command in commands {
            assert!(
                doc.contains(&format!("### `mygearpanel-cli {command}")),
                "docs/CLI.md has no section for `{command}`"
            );
        }
    }

    #[test]
    fn run_without_arguments_prints_help() {
        assert_eq!(run(Vec::<String>::new(), no_devices), Ok(HELP.to_owned()));
    }

    #[test]
    fn run_with_help_flag_prints_help() {
        assert_eq!(run(["--help"], no_devices), Ok(HELP.to_owned()));
        assert_eq!(run(["-h"], no_devices), Ok(HELP.to_owned()));
    }

    #[test]
    fn run_with_version_flag_prints_version() {
        let expected = format!("mygearpanel-cli {VERSION}");

        assert_eq!(run(["--version"], no_devices), Ok(expected.clone()));
        assert_eq!(run(["-V"], no_devices), Ok(expected));
    }

    #[test]
    fn run_list_without_devices_says_none_found() {
        let output = run(["list"], no_devices);

        assert_eq!(output, Ok("No supported devices found.".to_owned()));
    }

    #[test]
    fn run_with_unknown_command_is_usage_error() {
        let err = run(["frobnicate"], no_devices).unwrap_err();

        assert_eq!(
            err,
            CliError::Usage("unknown command: frobnicate".to_owned())
        );
        assert_eq!(err.exit_code(), ExitCode::from(2));
    }

    #[test]
    fn run_with_extra_argument_is_usage_error() {
        let result = run(["list", "now"], no_devices);

        assert!(matches!(result, Err(CliError::Usage(_))));
    }

    #[test]
    fn list_with_device_shows_ids_kind_name_connection_and_battery() {
        let output = list(&mut one_mouse());

        assert_eq!(
            output,
            "046d:40a9  Mouse  Test Mouse  wireless  battery 80%, charging"
        );
    }

    #[test]
    fn set_dpi_parses_value() {
        let setting = parse_set(&words("dpi 1600"));

        assert_eq!(
            setting,
            Ok(SetRequest::One(Setting::Dpi(Dpi::new(1600).unwrap())))
        );
    }

    #[test]
    fn set_dpi_xy_needs_two_values() {
        let one = parse_set(&words("dpi-xy 1600"));
        let two = parse_set(&words("dpi-xy 1600 800"));

        assert!(matches!(one, Err(CliError::Usage(_))));
        assert_eq!(
            two,
            Ok(SetRequest::One(Setting::DpiXy {
                x: Dpi::new(1600).unwrap(),
                y: Dpi::new(800).unwrap()
            }))
        );
    }

    #[test]
    fn set_lift_off_unknown_is_usage_error() {
        let unknown = parse_set(&words("lift-off lowest"));
        let low = parse_set(&words("lift-off low"));

        assert!(matches!(unknown, Err(CliError::Usage(_))));
        assert_eq!(low, Ok(SetRequest::One(Setting::LiftOff(LiftOff::Low))));
    }

    #[test]
    fn set_surface_switches_and_scroll_guard_parse_their_names() {
        let guard = ScrollGuard::after_ms(300).unwrap();
        for (text, setting) in [
            ("surface gaming", Setting::Surface(SurfaceMode::Gaming)),
            ("switches optical", Setting::Switches(SwitchMode::Optical)),
            ("scroll-guard 300", Setting::ScrollGuard(guard)),
            ("scroll-guard off", Setting::ScrollGuard(ScrollGuard::OFF)),
        ] {
            assert_eq!(parse_set(&words(text)), Ok(SetRequest::One(setting)));
        }
        for text in [
            "surface soft",
            "switches",
            "scroll-guard 90",
            "scroll-guard 305",
            "scroll-guard on",
        ] {
            let result = parse_set(&words(text));

            assert!(matches!(result, Err(CliError::Usage(_))), "{text:?}");
        }
    }

    #[test]
    fn set_polling_rate_parses_hertz() {
        let rate = parse_set(&words("polling-rate 2000"));
        let unknown = parse_set(&words("polling-rate 300"));

        assert_eq!(
            rate,
            Ok(SetRequest::One(Setting::PollingRate(PollingRate::Hz2000)))
        );
        assert!(matches!(unknown, Err(CliError::Usage(_))));
    }

    #[test]
    fn set_with_bad_number_missing_value_or_extra_word_is_usage_error() {
        for text in ["dpi fast", "dpi", "dpi 1600 800", "", "volume 3", "dpi 10"] {
            let result = parse_set(&words(text));

            assert!(matches!(result, Err(CliError::Usage(_))), "{text:?}");
        }
    }

    #[test]
    fn get_unknown_setting_is_usage_error() {
        let unknown = parse_get(&words("volume"));
        let missing = parse_get(&[]);
        let extra = parse_get(&words("dpi now"));

        assert!(matches!(unknown, Err(CliError::Usage(_))));
        assert!(matches!(missing, Err(CliError::Usage(_))));
        assert!(matches!(extra, Err(CliError::Usage(_))));
    }

    #[test]
    fn get_parses_every_setting_name() {
        let names = [
            "dpi",
            "dpi-xy",
            "lift-off",
            "surface",
            "switches",
            "scroll-guard",
            "polling-rate",
            "lighting",
            "brightness",
            "sleep",
            "debounce",
            "battery",
        ];

        let queries: Vec<_> = names.map(|name| parse_get(&words(name)).unwrap()).into();

        assert_eq!(
            queries,
            [
                Query::Setting(SettingKind::Dpi),
                Query::Setting(SettingKind::DpiXy),
                Query::Setting(SettingKind::LiftOff),
                Query::Setting(SettingKind::Surface),
                Query::Setting(SettingKind::Switches),
                Query::Setting(SettingKind::ScrollGuard),
                Query::Setting(SettingKind::PollingRate),
                Query::Setting(SettingKind::Lighting),
                Query::Setting(SettingKind::Brightness),
                Query::Setting(SettingKind::Sleep),
                Query::Setting(SettingKind::Debounce),
                Query::Battery,
            ]
        );
    }

    #[test]
    fn set_lighting_and_brightness_parse_valid_and_reject_invalid_values() {
        assert_eq!(
            parse_set(&words("lighting onboard")),
            Ok(SetRequest::One(Setting::Lighting(Lighting::Onboard)))
        );
        assert_eq!(
            parse_set(&words("lighting 00aaff")),
            Ok(SetRequest::One(Setting::Lighting(Lighting::Static(
                RgbColor::new(0x00, 0xAA, 0xFF)
            ))))
        );
        assert_eq!(
            parse_set(&words("lighting #00aaff")),
            Ok(SetRequest::One(Setting::Lighting(Lighting::Static(
                RgbColor::new(0x00, 0xAA, 0xFF)
            ))))
        );
        assert_eq!(
            parse_set(&words("lighting 00aaff 80")),
            Ok(SetRequest::LightingWithBrightness {
                color: RgbColor::new(0x00, 0xAA, 0xFF),
                brightness: Brightness::new(80).unwrap(),
            })
        );
        assert_eq!(
            parse_set(&words("brightness 80")),
            Ok(SetRequest::One(Setting::Brightness(
                Brightness::new(80).unwrap()
            )))
        );
        for bad in [
            "lighting",
            "lighting rainbow",
            "lighting onboard 80",
            "lighting #00aaff 101",
            "lighting #00aaff 80 extra",
            "brightness",
            "brightness 101",
            "brightness 300",
            "brightness dim",
        ] {
            assert!(
                matches!(parse_set(&words(bad)), Err(CliError::Usage(_))),
                "{bad:?}"
            );
        }
    }

    /// A write-only lighting keyboard whose `read()` returns `Ok(None)`.
    struct WriteOnlyKeyboard {
        info: DeviceInfo,
        independent_brightness: bool,
        applied: std::sync::Arc<std::sync::Mutex<Vec<Setting>>>,
    }

    impl WriteOnlyKeyboard {
        fn pair(
            independent_brightness: bool,
        ) -> (
            impl Fn() -> Devices,
            std::sync::Arc<std::sync::Mutex<Vec<Setting>>>,
        ) {
            let applied = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let log = std::sync::Arc::clone(&applied);
            let discover = move || -> Devices {
                vec![Box::new(Self {
                    info: DeviceInfo {
                        vendor_id: 0x1038,
                        product_id: 0x1610,
                        name: "Apex Pro".to_owned(),
                        kind: DeviceKind::Keyboard,
                    },
                    independent_brightness,
                    applied: std::sync::Arc::clone(&applied),
                })]
            };
            (discover, log)
        }
    }

    impl Device for WriteOnlyKeyboard {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[SettingKind::Brightness, SettingKind::Lighting]
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            self.applied.lock().unwrap().push(setting);
            Ok(())
        }

        fn connection(&self) -> Connection {
            Connection::Wired
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Ok(Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: false,
                oled: None,
                lighting: Some(mygearpanel_core::LightingCapabilities {
                    static_color: true,
                    onboard: true,
                    brightness: if self.independent_brightness {
                        mygearpanel_core::BrightnessControl::Independent
                    } else {
                        mygearpanel_core::BrightnessControl::StaticColorOnly
                    },
                    stored: None,
                }),
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            })
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            match kind {
                SettingKind::Lighting | SettingKind::Brightness => Ok(None),
                other => Err(mygearpanel_core::Error::UnsupportedSetting(other)),
            }
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            Ok(None)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }
    }

    #[test]
    fn run_get_and_set_on_write_only_lighting_keyboard() {
        let (discover, _) = WriteOnlyKeyboard::pair(false);
        assert_eq!(
            run(["get", "lighting"], discover),
            Err(CliError::Failed(
                "this device cannot report its lighting".to_owned()
            ))
        );

        let (discover, log) = WriteOnlyKeyboard::pair(false);
        assert_eq!(
            run(["set", "lighting", "00aaff"], discover),
            Ok("Apex Pro: lighting set to #00aaff".to_owned())
        );
        assert_eq!(
            *log.lock().unwrap(),
            vec![Setting::Lighting(Lighting::Static(RgbColor::new(
                0x00, 0xAA, 0xFF
            )))]
        );

        let (discover, log) = WriteOnlyKeyboard::pair(false);
        assert_eq!(
            run(["set", "lighting", "00aaff", "80"], discover),
            Ok("Apex Pro: lighting set to #00aaff at 80%".to_owned())
        );
        assert_eq!(
            *log.lock().unwrap(),
            vec![
                Setting::Brightness(Brightness::new(80).unwrap()),
                Setting::Lighting(Lighting::Static(RgbColor::new(0x00, 0xAA, 0xFF))),
            ]
        );

        let (discover, log) = WriteOnlyKeyboard::pair(false);
        let err = run(["set", "brightness", "80"], discover).unwrap_err();
        assert!(matches!(err, CliError::Failed(ref msg) if msg.contains("set lighting rrggbb")));
        assert!(log.lock().unwrap().is_empty());

        let (discover, log) = WriteOnlyKeyboard::pair(true);
        assert_eq!(
            run(["set", "brightness", "80"], discover),
            Ok("Apex Pro: brightness set to 80%".to_owned())
        );
        assert_eq!(
            *log.lock().unwrap(),
            vec![Setting::Brightness(Brightness::new(80).unwrap())]
        );
    }

    #[test]
    fn run_set_brightness_prefers_a_keyboard_with_a_brightness_of_its_own() {
        let (software, software_log) = WriteOnlyKeyboard::pair(false);
        let (hardware, hardware_log) = WriteOnlyKeyboard::pair(true);

        let output = run(["set", "brightness", "80"], || {
            software().into_iter().chain(hardware()).collect()
        });

        assert_eq!(output, Ok("Apex Pro: brightness set to 80%".to_owned()));
        assert!(software_log.lock().unwrap().is_empty());
        assert_eq!(hardware_log.lock().unwrap().len(), 1);
    }

    /// A keyboard that stores its sleep time, its debounce level (2) and its light
    /// itself.
    struct StoringKeyboard {
        info: DeviceInfo,
        time: std::sync::Arc<std::sync::Mutex<SleepTime>>,
        light: &'static str,
    }

    impl Device for StoringKeyboard {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[
                SettingKind::Sleep,
                SettingKind::Debounce,
                SettingKind::StoredLight,
            ]
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            if let Setting::Sleep(time) = setting {
                *self.time.lock().unwrap() = time;
            }
            Ok(())
        }

        fn connection(&self) -> Connection {
            Connection::Wireless
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Err(mygearpanel_core::Error::Disconnected)
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            match kind {
                SettingKind::Sleep => Ok(Some(Setting::Sleep(*self.time.lock().unwrap()))),
                SettingKind::Debounce => DebounceLevel::new(2).map(Setting::Debounce).map(Some),
                SettingKind::StoredLight => self.light.parse().map(Setting::StoredLight).map(Some),
                other => Err(mygearpanel_core::Error::UnsupportedSetting(other)),
            }
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            Ok(None)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }
    }

    #[test]
    fn run_get_sleep_prints_the_time_and_set_sleep_is_refused() {
        let time = std::sync::Arc::new(std::sync::Mutex::new(SleepTime::NEVER));
        let keyboard = || -> Devices {
            vec![Box::new(StoringKeyboard {
                info: DeviceInfo {
                    vendor_id: 0x1038,
                    product_id: 0x1610,
                    name: "Test Keyboard".to_owned(),
                    kind: DeviceKind::Keyboard,
                },
                time: std::sync::Arc::clone(&time),
                light: "off - 100 3 - unknown",
            })]
        };
        assert_eq!(run(["get", "sleep"], keyboard), Ok("never".to_owned()));
        let three = SleepTime::after_minutes(3).unwrap();
        *time.lock().unwrap() = three;
        assert_eq!(run(["get", "sleep"], keyboard), Ok("3 min".to_owned()));

        for text in ["set sleep 5", "set sleep never", "set sleep"] {
            let err = run(words(text), keyboard).unwrap_err();

            assert_eq!(err.exit_code(), ExitCode::from(2), "{text:?}");
            assert!(err.to_string().contains("in the app"), "{err}");
        }
        assert_eq!(*time.lock().unwrap(), three);
    }

    #[test]
    fn run_get_debounce_prints_the_level_and_set_debounce_is_refused() {
        let keyboard = || -> Devices {
            vec![Box::new(StoringKeyboard {
                info: DeviceInfo {
                    vendor_id: 0x0C45,
                    product_id: 0x80CC,
                    name: "Test Keyboard".to_owned(),
                    kind: DeviceKind::Keyboard,
                },
                time: std::sync::Arc::new(std::sync::Mutex::new(SleepTime::NEVER)),
                light: "off - 100 3 - unknown",
            })]
        };

        assert_eq!(run(["get", "debounce"], keyboard), Ok("2".to_owned()));
        for text in ["set debounce 3", "set debounce"] {
            let err = run(words(text), || panic!("no device is needed")).unwrap_err();

            assert_eq!(err.exit_code(), ExitCode::from(2), "{text:?}");
            assert!(err.to_string().contains("in the app"), "{err}");
        }
    }

    #[test]
    fn run_get_lighting_prints_the_light_that_a_keyboard_stores() {
        let keyboard = |light: &'static str| -> Box<dyn Device + Send> {
            Box::new(StoringKeyboard {
                info: DeviceInfo {
                    vendor_id: 0x0C45,
                    product_id: 0x80CC,
                    name: "Test Keyboard".to_owned(),
                    kind: DeviceKind::Keyboard,
                },
                time: std::sync::Arc::new(std::sync::Mutex::new(SleepTime::NEVER)),
                light,
            })
        };
        for light in [
            "on wave 100 3 right rainbow",
            "on static 40 3 - unknown",
            "off - 100 3 - rainbow",
        ] {
            let output = run(["get", "lighting"], || vec![keyboard(light)]);

            assert_eq!(output, Ok(light.to_owned()));
        }

        let light = "on wave 100 3 right rainbow";
        // The first device with a light counts, whichever kind it is.
        let output = run(["get", "lighting"], || {
            let (write_only, _) = WriteOnlyKeyboard::pair(false);
            write_only().into_iter().chain([keyboard(light)]).collect()
        });
        let expected = "this device cannot report its lighting".to_owned();
        assert_eq!(output, Err(CliError::Failed(expected)));
        // Only the app changes it, because it saves a backup first.
        let output = run(["set", "lighting", "00aaff"], || vec![keyboard(light)]);
        assert!(matches!(output, Err(CliError::Failed(_))), "{output:?}");
    }

    #[test]
    fn run_get_dpi_reads_first_device() {
        let output = run(["get", "dpi"], one_mouse);

        assert_eq!(output, Ok("800 DPI".to_owned()));
    }

    #[test]
    fn run_get_battery_shows_level_and_charging() {
        let output = run(["get", "battery"], one_mouse);

        assert_eq!(output, Ok("80%, charging".to_owned()));
    }

    #[test]
    fn battery_that_only_tells_levels_is_unknown() {
        let mouse = || vec![FakeMouse::without_charge()];

        assert_eq!(run(["get", "battery"], mouse), Ok("unknown".to_owned()));
        let listed = run(["list"], mouse).unwrap();
        assert!(listed.ends_with("battery unknown"), "{listed}");
    }

    #[test]
    fn known_battery_comes_before_an_unknown_one_and_that_before_an_error() {
        let silent = || -> Box<dyn Device + Send> {
            let mut mouse = FakeMouse::new(DeviceKind::Mouse);
            mouse.is_silent = true;
            Box::new(mouse)
        };
        let known = Ok("80%, charging".to_owned());
        let timeout = Err(mygearpanel_core::Error::Timeout.into());
        let battery = |mice: &dyn Fn() -> Devices| run(["get", "battery"], mice);

        let unknown_first = || vec![FakeMouse::without_charge(), FakeMouse::boxed()];
        assert_eq!(battery(&unknown_first), known);
        assert_eq!(battery(&|| vec![silent(), FakeMouse::boxed()]), known);
        let error_last = || vec![FakeMouse::without_charge(), silent()];
        assert_eq!(battery(&error_last), Ok("unknown".to_owned()));
        assert_eq!(battery(&|| vec![silent()]), timeout);
    }

    #[test]
    fn run_get_battery_leaves_a_headset_out() {
        let headset = || vec![FakeMouse::of_kind(DeviceKind::Headset)];

        let output = run(["get", "battery"], headset);

        assert_eq!(
            output,
            Err(CliError::Failed("no supported device found".to_owned()))
        );
    }

    #[test]
    fn run_get_battery_is_only_that_of_a_mouse() {
        let keyboard = || vec![FakeMouse::of_kind(DeviceKind::Keyboard)];
        let no_device = Err(CliError::Failed("no supported device found".to_owned()));

        assert_eq!(run(["get", "battery"], keyboard), no_device);
        let listed = run(["list"], keyboard).unwrap();
        assert!(listed.contains("battery 80%"), "{listed}");
    }

    #[test]
    fn run_set_dpi_applies_and_confirms() {
        let output = run(["set", "dpi", "1600"], one_mouse);

        assert_eq!(output, Ok("Test Mouse: DPI set to 1600 DPI".to_owned()));
    }

    #[test]
    fn run_set_value_device_rejects_is_usage_error() {
        let result = run(["set", "dpi", "40000"], one_mouse);

        assert!(matches!(result, Err(CliError::Usage(_))));
    }

    #[test]
    fn run_get_unsupported_setting_fails() {
        let err = run(["get", "lift-off"], one_mouse).unwrap_err();

        assert_eq!(
            err,
            CliError::Failed(
                mygearpanel_core::Error::UnsupportedSetting(SettingKind::LiftOff).to_string()
            )
        );
    }

    #[test]
    fn run_get_without_devices_fails_with_exit_code_1() {
        let err = run(["get", "dpi"], no_devices).unwrap_err();

        assert_eq!(
            err,
            CliError::Failed("no supported device found".to_owned())
        );
        assert_eq!(err.exit_code(), ExitCode::FAILURE);
    }

    #[test]
    fn run_get_and_set_with_only_keyboard_fail() {
        let no_device = Err(CliError::Failed("no supported device found".to_owned()));

        assert_eq!(run(["get", "dpi"], one_keyboard), no_device);
        assert_eq!(run(["set", "dpi", "1600"], one_keyboard), no_device);
        assert_eq!(run(["get", "battery"], one_keyboard), no_device);
    }

    #[test]
    fn run_get_and_set_pick_the_first_device_that_supports_the_setting() {
        assert_eq!(
            run(["get", "dpi"], keyboard_and_mouse),
            Ok("800 DPI".to_owned())
        );
        assert_eq!(
            run(["set", "dpi", "1600"], keyboard_and_mouse),
            Ok("Test Mouse: DPI set to 1600 DPI".to_owned())
        );
        assert_eq!(
            run(["get", "battery"], keyboard_and_mouse),
            Ok("80%, charging".to_owned())
        );
        assert_eq!(
            run(["get", "lift-off"], keyboard_and_mouse),
            Err(CliError::Failed(
                mygearpanel_core::Error::UnsupportedSetting(SettingKind::LiftOff).to_string()
            ))
        );
    }

    /// Two mice with a DPI, `046d:40a9` first, and a keyboard with a battery.
    fn several_devices() -> Devices {
        let mut second = FakeMouse::new(DeviceKind::Mouse);
        second.info.product_id = 0xc09b;
        second.info.name = "Second Mouse".to_owned();
        second.dpi = Dpi::new(400).unwrap();
        let mut keyboard = FakeMouse::new(DeviceKind::Keyboard);
        keyboard.info.product_id = 0x0001;
        keyboard.battery = Some(Battery::new(30, false).unwrap());
        vec![FakeMouse::boxed(), Box::new(second), Box::new(keyboard)]
    }

    #[test]
    fn device_option_picks_the_device_anywhere_among_the_arguments() {
        for (text, expected) in [
            ("get dpi", "800 DPI"),
            ("get dpi --device 046d:c09b", "400 DPI"),
            ("get --device 046D:C09B dpi", "400 DPI"),
            (
                "set dpi 1600 --device 046d:c09b",
                "Second Mouse: DPI set to 1600 DPI",
            ),
            (
                "set --device 046d:40a9 dpi 1600",
                "Test Mouse: DPI set to 1600 DPI",
            ),
            ("get battery --device 046d:0001", "30%"),
        ] {
            assert_eq!(
                run(words(text), several_devices),
                Ok(expected.to_owned()),
                "{text}"
            );
        }
    }

    #[test]
    fn device_option_never_falls_back_to_another_device() {
        let missing = run(words("set dpi 1600 --device 1038:1610"), several_devices);

        assert_eq!(
            missing,
            Err(CliError::Failed(
                "no supported device 1038:1610 found".to_owned()
            ))
        );
        assert_eq!(
            run(words("get battery --device 1038:1610"), one_keyboard),
            Err(CliError::Failed("this device has no battery".to_owned()))
        );
    }

    #[test]
    fn device_option_without_proper_ids_is_usage_error() {
        for text in [
            "get dpi --device",
            "get dpi --device mouse",
            "get dpi --device 046d",
            "set dpi 1600 --device 046d:xyz",
            "get dpi --device 046d:40a9 --device 046d:c09b",
            "list --device 046d:40a9",
        ] {
            let result = run(words(text), several_devices);

            assert!(matches!(result, Err(CliError::Usage(_))), "{text}");
        }
    }

    #[test]
    fn parse_vid_pid_reads_hex_pair() {
        assert_eq!(parse_vid_pid("046d:C54d"), Ok((0x046d, 0xc54d)));
    }

    #[test]
    fn parse_vid_pid_rejects_missing_colon() {
        assert!(matches!(parse_vid_pid("046dc54d"), Err(CliError::Usage(_))));
        assert!(matches!(parse_vid_pid("046d:xyz"), Err(CliError::Usage(_))));
    }

    #[test]
    fn devices_are_looked_for_once_more_only_when_the_wanted_one_is_missing() {
        let not_found = |text: &str| Err(CliError::Failed(text.to_owned()));
        for (text, first, second, looks, expected) in [
            (
                "get dpi",
                one_mouse as fn() -> Devices,
                no_devices as fn() -> Devices,
                1,
                Ok("800 DPI".to_owned()),
            ),
            (
                "get dpi",
                no_devices,
                one_mouse,
                2,
                Ok("800 DPI".to_owned()),
            ),
            // The keyboard is there, the mouse was just plugged in.
            (
                "get dpi",
                one_keyboard,
                keyboard_and_mouse,
                2,
                Ok("800 DPI".to_owned()),
            ),
            (
                "set dpi 1600",
                one_keyboard,
                keyboard_and_mouse,
                2,
                Ok("Test Mouse: DPI set to 1600 DPI".to_owned()),
            ),
            (
                "get battery",
                one_keyboard,
                keyboard_and_mouse,
                2,
                Ok("80%, charging".to_owned()),
            ),
            (
                "get dpi --device 046d:c09b",
                one_mouse,
                several_devices,
                2,
                Ok("400 DPI".to_owned()),
            ),
            (
                "get dpi",
                one_keyboard,
                one_keyboard,
                2,
                not_found("no supported device found"),
            ),
            (
                "get dpi",
                no_devices,
                no_devices,
                2,
                not_found("no supported device found"),
            ),
            // The chosen one is there: a second look would find it as it is.
            (
                "get dpi --device 1038:1610",
                one_keyboard,
                no_devices,
                1,
                not_found("no supported device found"),
            ),
            ("list", no_devices, no_devices, 2, run(["list"], no_devices)),
        ] {
            let look = Cell::new(0);
            let pauses = Cell::new(0);
            let discover = || {
                look.set(look.get() + 1);
                if look.get() == 1 { first() } else { second() }
            };

            let result = execute(words(text), discover, || pauses.set(pauses.get() + 1));

            assert_eq!(result, expected, "{text}");
            assert_eq!((look.get(), pauses.get()), (looks, looks - 1), "{text}");
        }
    }

    #[test]
    fn run_get_with_bad_arguments_does_not_look_for_devices() {
        let result = run(["get", "volume"], || -> Devices {
            panic!("devices were looked for")
        });

        assert!(matches!(result, Err(CliError::Usage(_))));
    }

    #[test]
    fn run_hid_without_subcommand_is_usage_error() {
        assert!(matches!(run(["hid"], no_devices), Err(CliError::Usage(_))));
        assert!(matches!(
            run(["hid", "frob"], no_devices),
            Err(CliError::Usage(_))
        ));
    }

    #[test]
    fn run_hid_feature_and_caps_with_bad_arguments_are_usage_errors() {
        assert!(matches!(
            run(["hid", "feature", "1038:1610", "ffc0"], no_devices),
            Err(CliError::Usage(_))
        ));
        assert!(matches!(
            run(["hid", "caps", "1038:1610"], no_devices),
            Err(CliError::Usage(_))
        ));
    }

    // The hid commands exist only on Windows.
    #[cfg(windows)]
    #[test]
    fn raw_writes_need_their_option() {
        for command in ["send", "feature"] {
            let result = run(["hid", command, "ffff:ffff", "ff00", "10"], no_devices);

            assert!(
                matches!(&result, Err(CliError::Usage(text)) if text.contains("--yes-write-raw")),
                "{result:?}"
            );
        }
    }

    #[test]
    fn run_hid_send_with_bad_arguments_is_usage_error() {
        assert!(matches!(
            run(["hid", "send", "046d", "ff00", "10"], no_devices),
            Err(CliError::Usage(_))
        ));
        assert!(matches!(
            run(["hid", "send", "046d:c54d", "ff00"], no_devices),
            Err(CliError::Usage(_))
        ));
    }
}
