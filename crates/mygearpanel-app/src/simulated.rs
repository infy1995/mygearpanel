//! Simulated devices for the device worker, controlled by lines of text.
//!
//! They stand in for the real devices when the running app is tested: the
//! real [`Worker`](crate::devices::Worker) runs over a
//! [`SimulatedEnvironment`] instead of the system, and [`read_commands`]
//! changes the devices while it runs. Nothing here opens a device or looks at
//! other programs.
//!
//! | Line                 | What happens                                      |
//! | -------------------- | ------------------------------------------------- |
//! | `add`                | one more mouse arrives                            |
//! | `add keyboard`       | one keyboard arrives                              |
//! | `add headset`        | one headset arrives                               |
//! | `1 15`               | device 1 reports a battery level of 15 %          |
//! | `1 80 charging`      | device 1 reports 80 % and that it charges         |
//! | `1 off`, `1 on`      | device 1 goes out of range, comes back            |
//!
//! Two threads share the devices: one types, one is the worker's. The lock is
//! only held while the state is read or changed, never while waiting. A
//! command changes the state first and sets the [`Wake`] after it, so the
//! worker either sees the change before it sleeps or does not sleep.

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use mygearpanel_core::{
    Battery, Capabilities, ComputerControl, Connection, ControlCapabilities, Device, DeviceEvent,
    DeviceInfo, DeviceKind, DeviceParts, Error, FirmwareVersion, KeyboardLayout, LightFrame,
    PartId, Setting, SettingKind, Shortcut, WaitHandle,
};

use crate::devices::{DeviceView, Environment, VendorApp, WaitOutcome};
use crate::sample::{SampleState, devices_in, sample_mouse};
use crate::settings_store::DeviceKey;
use crate::wake::Wake;

/// Made-up vendor ID of the simulated devices; the product ID is the number of
/// the device, from 1.
pub const VENDOR_ID: u16 = 0xffff;

/// The made-up handle for "a new device waits". Only
/// [`SimulatedEnvironment::wait`] knows it; it never reaches the system.
const ARRIVAL_HANDLE: WaitHandle = WaitHandle(usize::MAX);

/// Something a typed line asks the simulated devices to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimCommand {
    /// Add one more device of this kind.
    Add(DeviceKind),
    /// Make a device report this battery state.
    Battery {
        /// Number of the device, from 1.
        device: usize,
        /// The new battery state.
        battery: Battery,
    },
    /// Turn a device on or off.
    Connected {
        /// Number of the device, from 1.
        device: usize,
        /// Whether it is on afterwards.
        on: bool,
    },
}

impl SimCommand {
    /// Reads one line; case, spaces and the line end do not matter.
    /// `Ok(None)` is a blank line.
    ///
    /// # Errors
    ///
    /// Returns a message with the line if it is not a command.
    pub fn parse(line: &str) -> Result<Option<Self>, String> {
        // Windows PowerShell may send a byte order mark before the first
        // line.
        let text = line.trim_start_matches('\u{feff}').to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        let command = match words[..] {
            [] => return Ok(None),
            ["add"] => Some(Self::Add(DeviceKind::Mouse)),
            ["add", "keyboard"] => Some(Self::Add(DeviceKind::Keyboard)),
            ["add", "headset"] => Some(Self::Add(DeviceKind::Headset)),
            [device, "on"] => {
                parse_number(device).map(|device| Self::Connected { device, on: true })
            }
            [device, "off"] => {
                parse_number(device).map(|device| Self::Connected { device, on: false })
            }
            [device, percent] => parse_battery(device, percent, false),
            [device, percent, "charging"] => parse_battery(device, percent, true),
            _ => None,
        };
        command.map(Some).ok_or_else(|| {
            format!(
                "unknown command {:?}, expected \"add [keyboard|headset]\", \
                 \"<device> <0-100> [charging]\", \"<device> off\" or \"<device> on\"",
                line.trim()
            )
        })
    }
}

/// The state of one simulated device, apart from its settings.
#[derive(Debug)]
struct State {
    kind: DeviceKind,
    /// Its number, from 1; also its product ID.
    number: u16,
    /// Whether the worker has its handle.
    found: bool,
    on: bool,
    battery: Option<Battery>,
    /// What it reported and the worker did not collect yet.
    events: VecDeque<DeviceEvent>,
}

impl State {
    /// Creates a device that is on, with the battery of its sample.
    fn new(kind: DeviceKind, number: u16) -> Self {
        Self {
            kind,
            number,
            found: false,
            on: true,
            battery: sample_of(kind).battery,
            events: VecDeque::new(),
        }
    }

    fn set_battery(&mut self, battery: Battery) -> Result<(), String> {
        if !self.on {
            return Err(format!("device {} is off", self.number));
        }
        self.battery = Some(battery);
        self.events.push_back(DeviceEvent::Battery(battery));
        Ok(())
    }

    fn set_on(&mut self, on: bool) -> Result<(), String> {
        if self.on == on {
            let state = if on { "on" } else { "off" };
            return Err(format!("device {} is already {state}", self.number));
        }
        self.on = on;
        if on {
            self.events.push_back(DeviceEvent::Connected);
            self.events.extend(self.battery.map(DeviceEvent::Battery));
        } else {
            self.events.push_back(DeviceEvent::Disconnected);
        }
        Ok(())
    }
}

/// The simulated devices; clones share them.
#[derive(Debug, Clone)]
pub struct SimulatedDevices(Arc<Mutex<Vec<State>>>);

impl SimulatedDevices {
    /// Creates one mouse, connected, with 85 %.
    #[must_use]
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(vec![State::new(DeviceKind::Mouse, 1)])))
    }

    /// Runs `command`. The caller then sets the worker's [`Wake`].
    ///
    /// # Errors
    ///
    /// Returns a message if there is no such device or its state does not
    /// allow the command (a battery level while off, off twice).
    pub fn run(&self, command: SimCommand) -> Result<(), String> {
        let mut devices = self.lock();
        match command {
            SimCommand::Add(kind) => {
                let number = u16::try_from(devices.len() + 1)
                    .map_err(|_| format!("there are already {} devices", devices.len()))?;
                devices.push(State::new(kind, number));
                Ok(())
            }
            SimCommand::Battery { device, battery } => {
                find_device(&mut devices, device)?.set_battery(battery)
            }
            SimCommand::Connected { device, on } => find_device(&mut devices, device)?.set_on(on),
        }
    }

    /// Tells whether there is a device the worker has not found yet.
    fn has_new(&self) -> bool {
        self.lock().iter().any(|device| !device.found)
    }

    fn lock(&self) -> MutexGuard<'_, Vec<State>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for SimulatedDevices {
    fn default() -> Self {
        Self::new()
    }
}

/// The driver of one simulated device.
///
/// Its settings live here, because the worker keeps the driver as long as
/// it runs. No call fails with a link error: the worker would drop the
/// driver, and [`SimulatedEnvironment::discover`] returns it only once.
struct SimulatedDevice {
    devices: SimulatedDevices,
    /// Position of its state in `devices`.
    index: usize,
    /// The sample of its kind with the name and IDs of this one.
    sample: DeviceView,
}

impl SimulatedDevice {
    /// Creates the driver of the device of this `kind` with this `number`.
    fn new(devices: SimulatedDevices, kind: DeviceKind, number: u16) -> Self {
        let mut sample = sample_of(kind);
        sample.key = DeviceKey::new(VENDOR_ID, number);
        sample.info = DeviceInfo {
            vendor_id: VENDOR_ID,
            product_id: number,
            name: format!("Sample {} {number}", kind.name()),
            kind,
        };
        Self {
            devices,
            index: usize::from(number) - 1,
            sample,
        }
    }
}

impl Device for SimulatedDevice {
    fn info(&self) -> &DeviceInfo {
        &self.sample.info
    }

    fn parts(&self) -> DeviceParts {
        self.sample.parts
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &self.sample.supported
    }

    fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
        self.sample
            .settings
            .retain(|value| value.kind() != setting.kind());
        self.sample.settings.push(setting);
        Ok(())
    }

    fn connection(&self) -> Connection {
        self.sample.last_connection
    }

    fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
        Ok(self.sample.capabilities.clone())
    }

    fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
        // Each sample has a value for every setting it supports.
        self.sample
            .settings
            .iter()
            .find(|value| value.kind() == kind)
            .copied()
            .map(Some)
            .ok_or(Error::UnsupportedSetting(kind))
    }

    fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
        Ok(self.devices.lock()[self.index].battery)
    }

    fn short_name(&self) -> Option<&'static str> {
        // The name tells which simulated device it is.
        None
    }

    fn keeps_settings(&self) -> bool {
        self.sample.keeps_settings
    }

    /// Nothing is sent, so the values stay the same on its memory.
    fn can_release_control(&self) -> bool {
        self.sample.has_memory
    }

    fn keyboard_layout(&self) -> Option<&'static KeyboardLayout> {
        self.sample.layout
    }

    fn computer_control(&mut self) -> Option<&mut dyn ComputerControl> {
        if self.sample.control.is_some() {
            Some(self)
        } else {
            None
        }
    }

    fn tells_firmware(&self) -> bool {
        self.sample.tells_firmware
    }

    fn firmware(&mut self) -> mygearpanel_core::Result<Vec<FirmwareVersion>> {
        Ok(self.sample.firmware.clone())
    }

    /// Never waits: the [`Wake`] tells the worker about events, so it only
    /// polls with a zero timeout.
    fn poll_event(&mut self, _timeout: Duration) -> mygearpanel_core::Result<Option<DeviceEvent>> {
        Ok(self.devices.lock()[self.index].events.pop_front())
    }
}

/// Takes the control as a keyboard would, and does nothing with it: it sends no
/// key events.
impl ComputerControl for SimulatedDevice {
    fn control_capabilities(&self) -> ControlCapabilities {
        self.sample.control.unwrap_or_default()
    }

    fn keep_alive_every(&self) -> Option<Duration> {
        None
    }

    fn start(&mut self) -> mygearpanel_core::Result<()> {
        Ok(())
    }

    fn stop(&mut self) -> mygearpanel_core::Result<()> {
        Ok(())
    }

    fn show(&mut self, _frame: &LightFrame) -> mygearpanel_core::Result<()> {
        Ok(())
    }

    fn take_keys(&mut self, _keys: &[PartId]) -> mygearpanel_core::Result<Vec<PartId>> {
        Ok(Vec::new())
    }

    fn lock_shortcuts(&mut self, _shortcuts: &[Shortcut]) -> mygearpanel_core::Result<()> {
        Ok(())
    }
}

/// The system as the device worker sees it in the test mode: simulated
/// devices, no G HUB, and the [`Wake`] the UI and the typed commands set.
#[derive(Debug)]
pub struct SimulatedEnvironment {
    devices: SimulatedDevices,
    wake: Arc<Wake>,
}

impl SimulatedEnvironment {
    /// Creates the environment of `devices`; its waits end when `wake` is set.
    #[must_use]
    pub fn new(devices: SimulatedDevices, wake: Arc<Wake>) -> Self {
        Self { devices, wake }
    }
}

impl Environment for SimulatedEnvironment {
    /// Returns every device once, when it is new, even if it was turned off
    /// meanwhile: its waiting events then tell the worker. A device the
    /// worker skips is one it has, so it is never new.
    fn discover(
        &mut self,
        _skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
        _note: &mut dyn FnMut(String),
        _unsupported: &mut dyn FnMut(String),
    ) -> Vec<Box<dyn Device + Send>> {
        let mut found: Vec<Box<dyn Device + Send>> = Vec::new();
        for state in self.devices.lock().iter_mut().filter(|state| !state.found) {
            state.found = true;
            found.push(Box::new(SimulatedDevice::new(
                self.devices.clone(),
                state.kind,
                state.number,
            )));
        }
        found
    }

    fn watch_vendor_apps(&mut self) -> Vec<(VendorApp, Option<WaitHandle>)> {
        Vec::new()
    }

    fn arrival_handle(&mut self) -> Option<WaitHandle> {
        Some(ARRIVAL_HANDLE)
    }

    fn wait(&mut self, handles: &[WaitHandle], timeout: Option<Duration>) -> WaitOutcome {
        let arrival = || {
            let index = handles
                .iter()
                .position(|handle| *handle == ARRIVAL_HANDLE)?;
            self.devices.has_new().then_some(WaitOutcome::Handle(index))
        };
        // A device added after the first look sets the wake, so the sleep
        // ends and the second look finds it. No made-up handle is passed on.
        arrival().unwrap_or_else(|| {
            let outcome = self.wake.wait(&[], timeout);
            arrival().unwrap_or(outcome)
        })
    }
}

/// Runs every line of `input`, waking the worker after each command that
/// worked; writes problems to `errors`, one line each. Returns at the end of
/// `input`, or when it cannot be read (a program without a console may have
/// none).
pub fn read_commands(
    input: impl BufRead,
    devices: &SimulatedDevices,
    wake: &Wake,
    mut errors: impl Write,
) {
    // Split by hand: `lines` fails on a line that is not UTF-8.
    for line in input.split(b'\n').map_while(Result::ok) {
        let result = SimCommand::parse(&String::from_utf8_lossy(&line)).and_then(|command| {
            let Some(command) = command else {
                return Ok(());
            };
            devices.run(command)?;
            wake.set();
            Ok(())
        });
        if let Err(problem) = result {
            // Without a place for the message the commands still work.
            let _ = writeln!(errors, "mygearpanel: {problem}");
        }
    }
}

/// Returns the sample device that stands for a simulated one of this `kind`.
fn sample_of(kind: DeviceKind) -> DeviceView {
    let state = match kind {
        DeviceKind::Mouse => return sample_mouse(),
        DeviceKind::Keyboard => SampleState::Keyboard,
        DeviceKind::Headset => SampleState::Headset,
    };
    // Both states have one device.
    devices_in(state).swap_remove(0)
}

/// Reads the number of a device, from 1.
fn parse_number(word: &str) -> Option<usize> {
    word.parse().ok().filter(|&device| device > 0)
}

/// Reads the number of a device and its battery level.
fn parse_battery(device: &str, percent: &str, charging: bool) -> Option<SimCommand> {
    Some(SimCommand::Battery {
        device: parse_number(device)?,
        battery: Battery::new(percent.parse().ok()?, charging).ok()?,
    })
}

/// Returns the device with this `number`, from 1.
fn find_device(devices: &mut [State], number: usize) -> Result<&mut State, String> {
    number
        .checked_sub(1)
        .and_then(|index| devices.get_mut(index))
        .ok_or_else(|| format!("there is no device {number}"))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread;
    use std::time::Instant;

    use mygearpanel_core::Dpi;

    use super::*;
    use crate::app::Msg;
    use crate::control::{ControlConfig, Source};
    use crate::devices::{Command, DeviceFailure, DeviceView, Worker};
    use crate::settings_store::{DeviceKey, SettingsStore};
    use crate::wake::{self, CommandInbox, CommandSender};

    /// How long a test waits for another thread before it fails.
    const PATIENCE: Duration = Duration::from_secs(10);

    fn battery(percent: u8, charging: bool) -> Battery {
        Battery::new(percent, charging).unwrap()
    }

    fn key(mouse: u16) -> DeviceKey {
        DeviceKey::new(VENDOR_ID, mouse)
    }

    /// Runs `lines` as if they were typed; every one must be right.
    fn type_lines(lines: &str, devices: &SimulatedDevices, wake: &Wake) {
        let mut errors = Vec::new();
        read_commands(lines.as_bytes(), devices, wake, &mut errors);
        assert_eq!(String::from_utf8(errors).unwrap(), "");
    }

    /// Returns a worker over `devices` that sends its messages to `messages`
    /// and has nowhere to save the settings.
    fn worker(
        devices: &SimulatedDevices,
        wake: &Arc<Wake>,
        messages: Sender<Msg>,
    ) -> Worker<SimulatedEnvironment, impl FnMut(Msg) -> bool + use<>> {
        Worker::new(
            SimulatedEnvironment::new(devices.clone(), Arc::clone(wake)),
            move |msg| messages.send(msg).is_ok(),
            SettingsStore::default(),
            None,
        )
    }

    /// The real worker over simulated devices, turned by hand.
    struct Harness<S> {
        worker: Worker<SimulatedEnvironment, S>,
        sim: SimulatedDevices,
        commands: CommandSender,
        inbox: CommandInbox,
        messages: Receiver<Msg>,
        /// The device list the worker sent last.
        devices: Vec<DeviceView>,
        /// Every failure it reported.
        failures: Vec<DeviceFailure>,
    }

    /// Starts a worker after `lines` were typed.
    fn started_after(lines: &str) -> Harness<impl FnMut(Msg) -> bool + use<>> {
        let devices = SimulatedDevices::new();
        let (commands, inbox) = wake::channel().unwrap();
        type_lines(lines, &devices, &inbox.wake);
        let (sender, messages) = mpsc::channel();
        let mut worker = worker(&devices, &inbox.wake, sender);
        worker.start(Instant::now());
        let mut harness = Harness {
            worker,
            sim: devices,
            commands,
            inbox,
            messages,
            devices: Vec::new(),
            failures: Vec::new(),
        };
        harness.settle();
        harness
    }

    impl<S: FnMut(Msg) -> bool> Harness<S> {
        /// Runs enough turns to handle everything that waits.
        fn settle(&mut self) {
            for _ in 0..4 {
                // A turn with nothing to do would sleep.
                self.inbox.wake.set();
                assert!(self.worker.turn(&self.inbox.receiver, Instant::now()));
            }
            for msg in self.messages.try_iter() {
                match msg {
                    Msg::DevicesChanged(devices) => self.devices = devices,
                    Msg::ApplyFailed(failure) => self.failures.push(failure),
                    _ => {}
                }
            }
        }

        /// Types `lines` and lets the worker handle them.
        fn type_lines(&mut self, lines: &str) {
            type_lines(lines, &self.sim, &self.inbox.wake);
            self.settle();
        }

        /// Sends `command` and lets the worker handle it.
        fn send(&mut self, command: Command) {
            self.commands.send(command).unwrap();
            self.settle();
        }

        fn names(&self) -> Vec<&str> {
            self.devices
                .iter()
                .map(|device| device.info.name.as_str())
                .collect()
        }
    }

    #[test]
    fn parse_reads_every_command() {
        let cases = [
            ("add", SimCommand::Add(DeviceKind::Mouse)),
            ("add keyboard", SimCommand::Add(DeviceKind::Keyboard)),
            ("add headset", SimCommand::Add(DeviceKind::Headset)),
            (
                "1 15",
                SimCommand::Battery {
                    device: 1,
                    battery: battery(15, false),
                },
            ),
            (
                "1 80 charging",
                SimCommand::Battery {
                    device: 1,
                    battery: battery(80, true),
                },
            ),
            (
                "2 off",
                SimCommand::Connected {
                    device: 2,
                    on: false,
                },
            ),
            (
                "2 on",
                SimCommand::Connected {
                    device: 2,
                    on: true,
                },
            ),
        ];

        for (line, command) in cases {
            assert_eq!(SimCommand::parse(line), Ok(Some(command)), "{line:?}");
        }
    }

    #[test]
    fn parse_ignores_case_spaces_and_line_ends() {
        let charging = SimCommand::Battery {
            device: 1,
            battery: battery(80, true),
        };

        assert_eq!(
            SimCommand::parse("  1   80  CHARGING\r"),
            Ok(Some(charging))
        );
        for blank in ["", "  ", "\r"] {
            assert_eq!(SimCommand::parse(blank), Ok(None), "{blank:?}");
        }
    }

    #[test]
    fn parse_ignores_a_byte_order_mark() {
        assert_eq!(
            SimCommand::parse("\u{feff}add\r"),
            Ok(Some(SimCommand::Add(DeviceKind::Mouse)))
        );
    }

    #[test]
    fn parse_rejects_what_it_does_not_know() {
        for line in [
            "nope",
            "1",
            "0 50",
            "1 101",
            "1 -1",
            "1 50 full",
            "x off",
            "1 off now",
            "add 2",
        ] {
            assert!(SimCommand::parse(line).is_err(), "{line:?}");
        }
    }

    #[test]
    fn run_on_a_missing_mouse_is_an_error() {
        let result = SimulatedDevices::new().run(SimCommand::Connected {
            device: 9,
            on: false,
        });

        assert_eq!(result, Err("there is no device 9".to_owned()));
    }

    #[test]
    fn run_battery_while_off_is_an_error_and_on_restores_the_level() {
        let mut harness = started_after("1 off\n");

        let result = harness.sim.run(SimCommand::Battery {
            device: 1,
            battery: battery(40, false),
        });
        harness.type_lines("1 on\n");

        assert_eq!(result, Err("device 1 is off".to_owned()));
        assert_eq!(harness.devices[0].battery, Some(battery(85, false)));
    }

    #[test]
    fn run_off_twice_is_an_error() {
        let devices = SimulatedDevices::new();
        let off = SimCommand::Connected {
            device: 1,
            on: false,
        };

        assert_eq!(devices.run(off), Ok(()));
        assert_eq!(devices.run(off), Err("device 1 is already off".to_owned()));
    }

    #[test]
    fn run_on_while_on_is_an_error() {
        let result = SimulatedDevices::new().run(SimCommand::Connected {
            device: 1,
            on: true,
        });

        assert_eq!(result, Err("device 1 is already on".to_owned()));
    }

    #[test]
    fn read_commands_goes_on_after_a_bad_line_and_stops_at_the_end() {
        let mut harness = started_after("");
        let mut errors = Vec::new();

        read_commands(
            &b"nope\n\n\xff\n9 off\n1 15\n"[..],
            &harness.sim,
            &harness.inbox.wake,
            &mut errors,
        );
        harness.settle();

        let errors = String::from_utf8(errors).unwrap();
        assert_eq!(errors.lines().count(), 3, "{errors}");
        assert_eq!(harness.devices[0].battery, Some(battery(15, false)));
    }

    #[test]
    fn read_commands_wakes_the_worker_only_for_a_change() {
        let devices = SimulatedDevices::new();
        let wake = Wake::new().unwrap();

        read_commands(&b"\nnope\n9 off\n"[..], &devices, &wake, Vec::new());
        assert_eq!(wake.wait(&[], Some(Duration::ZERO)), WaitOutcome::Timeout);

        type_lines("1 15\n", &devices, &wake);
        assert_eq!(wake.wait(&[], Some(Duration::ZERO)), WaitOutcome::Command);
    }

    #[test]
    fn read_commands_without_input_returns_at_once() {
        let mut errors = Vec::new();

        read_commands(
            std::io::empty(),
            &SimulatedDevices::new(),
            &Wake::new().unwrap(),
            &mut errors,
        );

        assert_eq!(String::from_utf8(errors).unwrap(), "");
    }

    #[test]
    fn wait_with_a_new_mouse_returns_the_arrival_until_it_is_found() {
        let devices = SimulatedDevices::new();
        let wake = Arc::new(Wake::new().unwrap());
        let mut environment = SimulatedEnvironment::new(devices.clone(), wake);
        let handles = [WaitHandle(7), environment.arrival_handle().unwrap()];
        let first = environment.discover(&|_, _, _| false, &mut |_| {}, &mut |_| {});
        devices.run(SimCommand::Add(DeviceKind::Mouse)).unwrap();
        devices.run(SimCommand::Add(DeviceKind::Mouse)).unwrap();

        let new = environment.wait(&handles, None);
        let added = environment.discover(&|_, _, _| false, &mut |_| {}, &mut |_| {});
        let found = environment.wait(&handles, Some(Duration::ZERO));

        assert_eq!(first.len(), 1);
        assert_eq!(new, WaitOutcome::Handle(1));
        assert_eq!(added.len(), 2);
        assert_eq!(found, WaitOutcome::Timeout);
    }

    #[test]
    fn worker_lists_the_first_mouse_and_one_added_later() {
        let mut harness = started_after("");
        assert_eq!(harness.names(), ["Sample mouse 1"]);
        assert!(harness.devices[0].tells_firmware);

        harness.type_lines("add\n");

        assert_eq!(harness.names(), ["Sample mouse 1", "Sample mouse 2"]);
        assert_eq!(harness.devices[1].key, key(2));
        assert!(harness.devices[1].connection.is_some());
        assert_eq!(harness.devices[1].battery, Some(battery(85, false)));
    }

    #[test]
    fn worker_lists_a_keyboard_and_a_headset_added_later() {
        let mut harness = started_after("");

        harness.type_lines("add keyboard\nadd headset\n");

        assert_eq!(
            harness.names(),
            ["Sample mouse 1", "Sample keyboard 2", "Sample headset 3"]
        );
        assert_eq!(harness.devices[1].key, key(2));
        assert_eq!(harness.devices[1].info.kind, DeviceKind::Keyboard);
        assert_eq!(harness.devices[1].battery, None);
        assert!(harness.devices[1].layout.is_some());
        assert_eq!(harness.devices[2].info.kind, DeviceKind::Headset);
        assert!(harness.devices[2].battery.is_some());
        assert!(harness.devices[2].keeps_settings);
    }

    #[test]
    fn simulated_keyboard_lets_the_app_control_it() {
        let mut harness = started_after("add keyboard\n");
        let config = ControlConfig {
            source: Source::App,
            ..ControlConfig::default()
        };

        harness.send(Command::SetControl(key(2), config));

        assert!(harness.devices[1].control.is_some());
        assert_eq!(harness.failures, []);
    }

    #[test]
    fn worker_lists_mice_added_before_it_started() {
        let harness = started_after("add\n2 30\n2 off\n");

        assert_eq!(harness.names(), ["Sample mouse 1", "Sample mouse 2"]);
        assert!(harness.devices[0].connection.is_some());
        assert_eq!(harness.devices[1].connection, None);
        assert_eq!(harness.devices[1].battery, Some(battery(30, false)));
    }

    #[test]
    fn worker_handles_a_battery_level_and_several_new_mice_at_once() {
        let mut harness = started_after("");

        harness.type_lines("1 15\nadd\nadd\n3 60 charging\n");

        assert_eq!(harness.devices.len(), 3);
        assert_eq!(harness.devices[0].battery, Some(battery(15, false)));
        assert_eq!(harness.devices[2].battery, Some(battery(60, true)));
    }

    #[test]
    fn worker_reports_a_new_battery_level() {
        let mut harness = started_after("");

        harness.type_lines("1 80 charging\n");

        assert_eq!(harness.devices[0].battery, Some(battery(80, true)));
    }

    #[test]
    fn worker_shows_a_mouse_off_and_on_again_with_its_level() {
        let mut harness = started_after("1 40\n");

        harness.type_lines("1 off\n");
        let off = harness.devices[0].clone();
        harness.type_lines("1 on\n");

        assert_eq!(off.connection, None);
        assert!(harness.devices[0].connection.is_some());
        assert_eq!(harness.devices[0].battery, Some(battery(40, false)));
    }

    #[test]
    fn worker_applies_and_keeps_a_setting() {
        let mut harness = started_after("");
        let dpi = Setting::Dpi(Dpi::new(800).unwrap());

        harness.send(Command::Apply(key(1), dpi));
        let applied = harness.devices[0].settings.clone();
        harness.type_lines("1 off\n1 on\n");

        assert!(applied.contains(&dpi), "{applied:?}");
        assert_eq!(harness.devices[0].settings, applied);
    }

    #[test]
    fn device_reads_back_what_was_applied() {
        let mut device = SimulatedDevice::new(SimulatedDevices::new(), DeviceKind::Mouse, 1);
        let dpi = Setting::Dpi(Dpi::new(800).unwrap());

        device.apply(dpi).unwrap();

        assert_eq!(device.read(SettingKind::Dpi).unwrap(), Some(dpi));
    }

    #[test]
    fn worker_does_not_find_a_mouse_that_is_off_when_the_window_is_shown() {
        let mut harness = started_after("");
        harness.type_lines("1 off\n");

        harness.send(Command::WindowShown);
        let shown = harness.devices[0].connection;
        harness.type_lines("1 on\n");

        assert_eq!(shown, None);
        assert!(harness.devices[0].connection.is_some());
    }

    /// The worker sleeps on its own thread, as in the app: only the wake of
    /// a typed line may end its sleep.
    #[test]
    fn worker_asleep_on_its_thread_sees_every_typed_line() {
        let devices = SimulatedDevices::new();
        let (commands, CommandInbox { receiver, wake }) = wake::channel().unwrap();
        let (sender, messages) = mpsc::channel();
        let worker = worker(&devices, &wake, sender);
        let thread = thread::spawn(move || worker.run(&receiver));
        let wait_for = |expected: &dyn Fn(&[DeviceView]) -> bool| {
            loop {
                if let Msg::DevicesChanged(devices) = messages.recv_timeout(PATIENCE).unwrap()
                    && expected(&devices)
                {
                    return;
                }
            }
        };
        wait_for(&|devices| devices.len() == 1);

        for count in 2..50 {
            let percent = u8::try_from(count).unwrap();
            type_lines(&format!("1 {percent}\n"), &devices, &wake);
            wait_for(&|devices| devices[0].battery == Some(battery(percent, false)));
            type_lines("add\n", &devices, &wake);
            wait_for(&|devices| devices.len() == count);
        }

        drop(commands);
        thread.join().unwrap();
    }
}
