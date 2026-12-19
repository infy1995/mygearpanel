//! `omnigear` command line tool.
//!
//! All logic lives in [`run`], which takes the arguments and a way to find
//! devices and returns the text to print. `main` only does I/O and picks the
//! exit code, so `run` can be unit tested without spawning a process or
//! touching hardware.

#![forbid(unsafe_code)]

use std::fmt;
use std::process::ExitCode;

use omnigear_core::{Battery, Connection, Device, Dpi, LiftOff, PollingRate, Setting, SettingKind};
use omnigear_devices::connected_devices;

#[cfg(windows)]
mod hid_cmd;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "\
omnigear - one tool for the settings of your mouse, keyboard and headset

USAGE:
    omnigear <COMMAND>

COMMANDS:
    list            List supported devices that are connected, with their
                    connection and battery
    get <SETTING>   Read a setting of the first device in the list:
                    dpi, dpi-xy, lift-off, polling-rate or battery
    set <SETTING> <VALUE>
                    Change a setting of the first device in the list:
                    set dpi 1600, set dpi-xy 1600 800, set lift-off low,
                    set polling-rate 2000 (lift-off takes low, medium or
                    high, in lower case)
    hid list        List HID interfaces (developer tool, Windows only)
    hid send <VID:PID> <USAGE_PAGE[:USAGE]> <HEX BYTES>
                    Write one report, print the reports read for 500 ms

OPTIONS:
    -h, --help      Print this help
    -V, --version   Print the version";

/// The settings `get` and `set` know, as typed on the command line.
const SETTING_NAMES: &str = "dpi, dpi-xy, lift-off, polling-rate or battery";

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
            Self::Usage(message) => write!(f, "{message}\n\nRun `omnigear --help` for usage."),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl From<omnigear_core::Error> for CliError {
    /// A value the device rejects is wrong usage; everything else failed.
    fn from(error: omnigear_core::Error) -> Self {
        match error {
            omnigear_core::Error::InvalidValue { .. } => Self::Usage(error.to_string()),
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

/// The devices a command works on.
type Devices = Vec<Box<dyn Device + Send>>;

fn main() -> ExitCode {
    match run(std::env::args().skip(1), connected_devices) {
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
/// `discover` finds the devices; it is called only by commands that need
/// them. Returns what should be printed on stdout.
fn run<I, S>(args: I, discover: impl FnOnce() -> Devices) -> Result<String, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        return Ok(HELP.to_owned());
    };
    let rest: Vec<String> = args.map(|arg| arg.as_ref().to_owned()).collect();

    match command.as_ref() {
        "-h" | "--help" => no_arguments(&rest).map(|()| HELP.to_owned()),
        "-V" | "--version" => no_arguments(&rest).map(|()| format!("omnigear {VERSION}")),
        "list" => {
            no_arguments(&rest)?;
            Ok(list(&mut discover()))
        }
        "get" => {
            let query = parse_get(&rest)?;
            get(query, &mut discover())
        }
        "set" => {
            let setting = parse_set(&rest)?;
            set(setting, &mut discover())
        }
        "hid" => hid(&rest),
        other => Err(CliError::Usage(format!("unknown command: {other}"))),
    }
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
        "polling-rate" => Ok(Query::Setting(SettingKind::PollingRate)),
        "battery" => Ok(Query::Battery),
        other => Err(unknown_setting(other)),
    }
}

/// Parses the words after `set` into the setting to apply.
///
/// Values are checked here as far as every device agrees (a DPI in
/// 50..=50000, a known rate); the device checks its own limits.
fn parse_set(args: &[String]) -> Result<Setting, CliError> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let setting = match words.as_slice() {
        ["dpi", value] => Setting::Dpi(Dpi::new(parse_number("dpi", value)?)?),
        ["dpi-xy", x, y] => Setting::DpiXy {
            x: Dpi::new(parse_number("dpi-xy", x)?)?,
            y: Dpi::new(parse_number("dpi-xy", y)?)?,
        },
        ["lift-off", value] => Setting::LiftOff(value.parse::<LiftOff>()?),
        ["polling-rate", value] => {
            Setting::PollingRate(PollingRate::from_hz(parse_number("polling-rate", value)?)?)
        }
        ["dpi-xy", ..] => {
            return Err(CliError::Usage(
                "dpi-xy needs two values: X and Y, like `set dpi-xy 1600 800`".to_owned(),
            ));
        }
        [name @ ("dpi" | "lift-off" | "polling-rate"), ..] => {
            return Err(CliError::Usage(format!("{name} needs exactly one value")));
        }
        [other, ..] => return Err(unknown_setting(other)),
        [] => {
            return Err(CliError::Usage(
                "set needs a setting and a value, like `set dpi 1600`".to_owned(),
            ));
        }
    };
    Ok(setting)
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
                Ok(None) => "no battery".to_owned(),
                Err(_) => "battery unknown".to_owned(),
            };
            let info = device.info();
            let connection = match device.connection() {
                Connection::Wired => "wired",
                Connection::Wireless => "wireless",
            };
            format!(
                "{:04x}:{:04x}  {:?}  {}  {connection}  {battery}",
                info.vendor_id, info.product_id, info.kind, info.name
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Reads `query` from the first device.
fn get(query: Query, devices: &mut Devices) -> Result<String, CliError> {
    let device = first_device(devices)?;
    match query {
        Query::Battery => Ok(match device.battery()? {
            Some(battery) => format_battery(battery),
            None => "no battery".to_owned(),
        }),
        Query::Setting(kind) => Ok(format_setting(device.read(kind)?)),
    }
}

/// Applies `setting` to the first device.
fn set(setting: Setting, devices: &mut Devices) -> Result<String, CliError> {
    first_device(devices)?.apply(setting)?;
    Ok(format!(
        "{} set to {}",
        setting.kind(),
        format_setting(setting)
    ))
}

/// Returns the device `get` and `set` work on: the first one found.
fn first_device(devices: &mut Devices) -> Result<&mut (dyn Device + Send + 'static), CliError> {
    devices
        .first_mut()
        .map(AsMut::as_mut)
        .ok_or_else(|| CliError::Failed("no supported device found".to_owned()))
}

/// Formats the value of a setting.
fn format_setting(setting: Setting) -> String {
    match setting {
        Setting::Dpi(dpi) => dpi.to_string(),
        Setting::DpiXy { x, y } => format!("X {x}, Y {y}"),
        Setting::PollingRate(rate) => rate.to_string(),
        Setting::LiftOff(lift_off) => lift_off.to_string(),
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
    use std::time::Duration;

    use omnigear_core::{Capabilities, DeviceEvent, DeviceInfo, DeviceKind};

    use super::*;

    /// A device that remembers the settings it was given.
    struct FakeMouse {
        info: DeviceInfo,
        dpi: Dpi,
        battery: Option<Battery>,
    }

    impl FakeMouse {
        fn boxed() -> Box<dyn Device + Send> {
            Box::new(Self {
                info: DeviceInfo {
                    vendor_id: 0x046d,
                    product_id: 0x40a9,
                    name: "Test Mouse".to_owned(),
                    kind: DeviceKind::Mouse,
                },
                dpi: Dpi::new(800).unwrap(),
                battery: Some(Battery::new(80, true).unwrap()),
            })
        }
    }

    impl Device for FakeMouse {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[SettingKind::Dpi]
        }

        fn apply(&mut self, setting: Setting) -> omnigear_core::Result<()> {
            match setting {
                Setting::Dpi(dpi) if dpi.get() <= 32_000 => {
                    self.dpi = dpi;
                    Ok(())
                }
                Setting::Dpi(dpi) => Err(omnigear_core::Error::InvalidValue {
                    setting: SettingKind::Dpi,
                    reason: format!("{dpi} is above 32000"),
                }),
                other => Err(omnigear_core::Error::UnsupportedSetting(other.kind())),
            }
        }

        fn connection(&self) -> Connection {
            Connection::Wireless
        }

        fn capabilities(&mut self) -> omnigear_core::Result<Capabilities> {
            Err(omnigear_core::Error::Disconnected)
        }

        fn read(&mut self, kind: SettingKind) -> omnigear_core::Result<Setting> {
            match kind {
                SettingKind::Dpi => Ok(Setting::Dpi(self.dpi)),
                other => Err(omnigear_core::Error::UnsupportedSetting(other)),
            }
        }

        fn battery(&mut self) -> omnigear_core::Result<Option<Battery>> {
            Ok(self.battery)
        }

        fn poll_event(&mut self, _timeout: Duration) -> omnigear_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }
    }

    fn no_devices() -> Devices {
        Vec::new()
    }

    fn one_mouse() -> Devices {
        vec![FakeMouse::boxed()]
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
            ["list", "get", "set", "hid list", "hid send"],
            "the help's command lines changed"
        );
        for command in commands {
            assert!(
                doc.contains(&format!("### `omnigear {command}")),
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
        let expected = format!("omnigear {VERSION}");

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

        assert_eq!(setting, Ok(Setting::Dpi(Dpi::new(1600).unwrap())));
    }

    #[test]
    fn set_dpi_xy_needs_two_values() {
        let one = parse_set(&words("dpi-xy 1600"));
        let two = parse_set(&words("dpi-xy 1600 800"));

        assert!(matches!(one, Err(CliError::Usage(_))));
        assert_eq!(
            two,
            Ok(Setting::DpiXy {
                x: Dpi::new(1600).unwrap(),
                y: Dpi::new(800).unwrap()
            })
        );
    }

    #[test]
    fn set_lift_off_unknown_is_usage_error() {
        let unknown = parse_set(&words("lift-off lowest"));
        let low = parse_set(&words("lift-off low"));

        assert!(matches!(unknown, Err(CliError::Usage(_))));
        assert_eq!(low, Ok(Setting::LiftOff(LiftOff::Low)));
    }

    #[test]
    fn set_polling_rate_parses_hertz() {
        let rate = parse_set(&words("polling-rate 2000"));
        let unknown = parse_set(&words("polling-rate 300"));

        assert_eq!(rate, Ok(Setting::PollingRate(PollingRate::Hz2000)));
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
        let names = ["dpi", "dpi-xy", "lift-off", "polling-rate", "battery"];

        let queries: Vec<_> = names.map(|name| parse_get(&words(name)).unwrap()).into();

        assert_eq!(
            queries,
            [
                Query::Setting(SettingKind::Dpi),
                Query::Setting(SettingKind::DpiXy),
                Query::Setting(SettingKind::LiftOff),
                Query::Setting(SettingKind::PollingRate),
                Query::Battery,
            ]
        );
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
    fn run_set_dpi_applies_and_confirms() {
        let output = run(["set", "dpi", "1600"], one_mouse);

        assert_eq!(output, Ok("DPI set to 1600 DPI".to_owned()));
    }

    #[test]
    fn run_set_value_device_rejects_is_usage_error() {
        let result = run(["set", "dpi", "40000"], one_mouse);

        assert!(matches!(result, Err(CliError::Usage(_))));
    }

    #[test]
    fn run_get_unsupported_setting_fails() {
        let result = run(["get", "lift-off"], one_mouse);

        assert!(matches!(result, Err(CliError::Failed(_))));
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
