//! The ALU104 Onionite moves between its connections: the device worker with the
//! real driver for Bluetooth and a made-up keyboard on the other two.
//!
//! How the keyboard behaves on Bluetooth is written in docs/protocols/sonix.md,
//! "Bluetooth": it stays connected while it sleeps, and only its level tells that it
//! is awake.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mygearpanel_app::app::Msg;
use mygearpanel_app::devices::{
    Command, DeviceView, Environment, Shown, VendorApp, WaitOutcome, Worker,
};
use mygearpanel_app::settings_store::{DeviceKey, SettingsStore};
use mygearpanel_core::{
    AskSchedule, Battery, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, DeviceKind,
    Error, Result, Setting, SettingKind, SleepTime, Transport, WaitHandle,
};
use mygearpanel_sonix::{BluetoothKeyboard, MODELS};
use mygearpanel_ui::shell::SessionState;

const KEY: DeviceKey = DeviceKey::new(0x0C45, 0x80CC);
const SLEEP: Setting = Setting::Sleep(SleepTime::DEFAULT);

fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The keyboard with its switch: where it is and what it does there.
struct Keyboard {
    /// `None`: nowhere, its switch is off.
    connection: Option<Connection>,
    is_asleep: bool,
    percent: u8,
    /// What it notified on Bluetooth and nobody has read.
    levels: VecDeque<u8>,
    /// Whether its receiver has to report that it left or is awake.
    events: VecDeque<DeviceEvent>,
    now: Instant,
}

type Shared = Arc<Mutex<Keyboard>>;

/// The transport of the driver for Bluetooth.
struct Notifications(Shared);

impl Transport for Notifications {
    fn write(&mut self, _report: &[u8]) -> Result<()> {
        Err(Error::Protocol {
            message: "nothing may be written on Bluetooth".to_owned(),
        })
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let mut keyboard = lock(&self.0);
        if keyboard.connection != Some(Connection::Bluetooth) {
            return Err(Error::Disconnected);
        }
        buf[0] = keyboard.levels.pop_front().ok_or(Error::Timeout)?;
        Ok(1)
    }
}

/// The keyboard on its receiver or its cable.
struct Other {
    keyboard: Shared,
    connection: Connection,
    info: DeviceInfo,
    is_waiting: bool,
}

impl Other {
    fn answer<T>(&self, value: impl FnOnce(&Keyboard) -> T) -> Result<T> {
        let keyboard = lock(&self.keyboard);
        let is_here = keyboard.connection == Some(self.connection);
        if self.connection == Connection::Wired && !is_here {
            return Err(Error::Disconnected);
        }
        if self.is_waiting || !is_here || keyboard.is_asleep {
            return Err(Error::Timeout);
        }
        Ok(value(&keyboard))
    }
}

impl Device for Other {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &[SettingKind::Sleep]
    }

    fn apply(&mut self, _setting: Setting) -> Result<()> {
        self.answer(|_| ())
    }

    fn connection(&self) -> Connection {
        self.connection
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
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

    fn read(&mut self, _kind: SettingKind) -> Result<Option<Setting>> {
        self.answer(|_| Some(SLEEP))
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        let is_charging = self.connection == Connection::Wired;
        let percent = self.answer(|keyboard| keyboard.percent)?;
        Battery::new(percent, is_charging).map(Some)
    }

    fn poll_event(&mut self, _timeout: Duration) -> Result<Option<DeviceEvent>> {
        let mut keyboard = lock(&self.keyboard);
        match self.connection {
            Connection::Wireless => Ok(keyboard.events.pop_front()),
            here if keyboard.connection == Some(here) => Ok(None),
            _ => Err(Error::Disconnected),
        }
    }

    fn keeps_settings(&self) -> bool {
        true
    }

    fn is_waiting(&self) -> bool {
        self.is_waiting
    }

    fn reports_waking(&self) -> bool {
        self.connection == Connection::Wireless
    }

    fn ask_schedule(&self) -> Option<AskSchedule> {
        Some(AskSchedule::DEFAULT)
    }
}

/// Finds the keyboard where it is, like `mygearpanel-devices`: its receiver is always
/// there, but left alone while the keyboard is somewhere else.
struct Desk {
    keyboard: Shared,
    /// How often devices were looked for.
    looks: Arc<Mutex<usize>>,
    /// Whether Windows has to tell that a device came.
    has_arrival: Arc<Mutex<bool>>,
}

impl Environment for Desk {
    fn discover(
        &mut self,
        skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
        _note: &mut dyn FnMut(String),
        _unsupported: &mut dyn FnMut(String),
    ) -> Vec<Box<dyn Device + Send>> {
        *lock(&self.looks) += 1;
        let (connection, is_asleep) = {
            let keyboard = lock(&self.keyboard);
            (keyboard.connection, keyboard.is_asleep)
        };
        let is_there = connection.is_some();
        let connection = connection.unwrap_or(Connection::Wireless);
        let model = MODELS[0];
        if skip(0x0C45, model.product_id, Some(connection)) {
            return Vec::new();
        }
        if connection == Connection::Bluetooth {
            let clock = Arc::clone(&self.keyboard);
            let clock = move || lock(&clock).now;
            let transport = Notifications(Arc::clone(&self.keyboard));
            return vec![Box::new(BluetoothKeyboard::with_clock(
                transport, model, clock,
            ))];
        }
        vec![Box::new(Other {
            keyboard: Arc::clone(&self.keyboard),
            connection,
            info: DeviceInfo {
                vendor_id: 0x0C45,
                product_id: model.product_id,
                name: model.name.to_owned(),
                kind: DeviceKind::Keyboard,
            },
            is_waiting: is_asleep || !is_there,
        })]
    }

    fn watch_vendor_apps(&mut self) -> Vec<(VendorApp, Option<WaitHandle>)> {
        Vec::new()
    }

    fn arrival_handle(&mut self) -> Option<WaitHandle> {
        Some(WaitHandle(1))
    }

    // Every test turns the worker itself. The handle of the arrivals is the last.
    fn wait(&mut self, handles: &[WaitHandle], _timeout: Option<Duration>) -> WaitOutcome {
        if std::mem::take(&mut *lock(&self.has_arrival)) {
            WaitOutcome::Handle(handles.len() - 1)
        } else {
            WaitOutcome::Timeout
        }
    }
}

/// One run of the worker. Time goes on in whole seconds, with a turn in each.
struct Run {
    worker: Worker<Desk, Box<dyn FnMut(Msg) -> bool>>,
    keyboard: Shared,
    /// How often devices were looked for.
    looks: Arc<Mutex<usize>>,
    /// Whether Windows has to tell that a device came.
    has_arrival: Arc<Mutex<bool>>,
    commands: Sender<Command>,
    receiver: Receiver<Command>,
    messages: Receiver<Msg>,
    view: Option<DeviceView>,
    /// Whether the keyboard was shown as connected since the test asked last.
    was_connected: bool,
}

impl Run {
    /// Starts the app with the keyboard on `connection`.
    fn start(connection: Connection, is_asleep: bool) -> Self {
        let keyboard = Arc::new(Mutex::new(Keyboard {
            connection: Some(connection),
            is_asleep,
            percent: 80,
            levels: VecDeque::new(),
            events: VecDeque::new(),
            now: Instant::now(),
        }));
        let looks = Arc::new(Mutex::new(0));
        let has_arrival = Arc::new(Mutex::new(false));
        let desk = Desk {
            keyboard: Arc::clone(&keyboard),
            looks: Arc::clone(&looks),
            has_arrival: Arc::clone(&has_arrival),
        };
        let (sink, messages) = mpsc::channel();
        let send: Box<dyn FnMut(Msg) -> bool> = Box::new(move |msg| sink.send(msg).is_ok());
        let mut worker = Worker::new(desk, send, SettingsStore::default(), None);
        let now = lock(&keyboard).now;
        worker.start(now);
        let (commands, receiver) = mpsc::channel();
        let mut run = Self {
            worker,
            keyboard,
            looks,
            has_arrival,
            commands,
            receiver,
            messages,
            view: None,
            was_connected: false,
        };
        run.pass(1);
        run
    }

    /// Lets `seconds` pass. An awake keyboard notifies its level on Bluetooth every
    /// 5 seconds.
    fn pass(&mut self, seconds: u64) {
        for _ in 0..seconds {
            let now = {
                let mut keyboard = lock(&self.keyboard);
                keyboard.now += Duration::from_secs(1);
                keyboard.now
            };
            assert!(self.worker.turn(&self.receiver, now));
            // What one turn left is due at once.
            assert!(self.worker.turn(&self.receiver, now));
            for msg in self.messages.try_iter() {
                assert!(!matches!(msg, Msg::ApplyFailed(_)), "{msg:?}");
                if let Msg::DevicesChanged(mut views) = msg {
                    assert!(views.len() < 2, "one keyboard is one device");
                    self.view = views.pop();
                    self.was_connected |= self.connection().is_some();
                }
            }
        }
    }

    /// Lets the keyboard be used for `seconds`, on Bluetooth.
    fn type_for(&mut self, seconds: u64) {
        for second in 0..seconds {
            if second % 5 == 0 {
                let mut keyboard = lock(&self.keyboard);
                let percent = keyboard.percent;
                keyboard.levels.push_back(percent);
            }
            self.pass(1);
        }
    }

    /// Moves the switch of the keyboard. `events`: what its receiver reports.
    fn move_to(&mut self, connection: Connection, events: &[DeviceEvent]) {
        {
            let mut keyboard = lock(&self.keyboard);
            keyboard.connection = Some(connection);
            keyboard.levels.clear();
            keyboard.events.extend(events);
        }
        *lock(&self.has_arrival) = true;
    }

    fn send(&mut self, command: Command) {
        assert!(self.commands.send(command).is_ok());
        self.pass(1);
    }

    fn connection(&self) -> Option<Connection> {
        self.view.as_ref().and_then(|view| view.connection)
    }

    fn last_connection(&self) -> Option<Connection> {
        self.view.as_ref().map(|view| view.last_connection)
    }

    fn battery(&self) -> Option<(u8, bool)> {
        let battery = self.view.as_ref()?.battery?;
        Some((battery.percent, battery.charging))
    }

    fn settings(&self) -> &[Setting] {
        self.view.as_ref().map_or(&[], |view| &view.settings)
    }
}

#[test]
fn sleeping_keyboard_stays_asleep_whatever_makes_the_app_look() {
    let mut run = Run::start(Connection::Bluetooth, true);
    run.pass(20);
    run.send(Command::SetShown(Shown::Window));
    run.send(Command::WindowShown);
    run.pass(30);
    run.send(Command::SetShown(Shown::Device(KEY)));
    run.pass(30);
    run.send(Command::SetSession(SessionState::Locked));
    run.pass(5);
    run.send(Command::SetSession(SessionState::Active));
    run.pass(30);
    *lock(&run.has_arrival) = true;
    run.pass(30);

    assert!(!run.was_connected);
    assert_eq!(run.last_connection(), Some(Connection::Bluetooth));
    assert_eq!(run.battery(), None);
}

#[test]
fn level_wakes_the_keyboard_without_another_look() {
    let mut run = Run::start(Connection::Bluetooth, true);
    run.pass(20);
    let looks = *lock(&run.looks);

    run.type_for(1);

    assert_eq!(run.connection(), Some(Connection::Bluetooth));
    assert_eq!(run.battery(), None, "the first level may be wrong");
    run.type_for(20);
    assert_eq!(run.battery(), Some((80, false)));
    assert_eq!(*lock(&run.looks), looks);
}

#[test]
fn silence_on_the_open_page_is_sleep_within_45_seconds() {
    let mut run = Run::start(Connection::Bluetooth, false);
    run.send(Command::SetShown(Shown::Device(KEY)));
    run.type_for(60);
    assert_eq!(run.connection(), Some(Connection::Bluetooth));

    run.pass(20);
    assert_eq!(run.connection(), Some(Connection::Bluetooth));
    run.pass(25);

    assert_eq!(run.connection(), None);
    assert_eq!(run.battery(), Some((80, false)));
    run.type_for(1);
    assert_eq!(run.connection(), Some(Connection::Bluetooth));
}

#[test]
fn silence_with_the_window_hidden_is_sleep_within_90_seconds() {
    let mut run = Run::start(Connection::Bluetooth, false);
    run.type_for(60);

    run.pass(90);

    assert_eq!(run.connection(), None);
}

#[test]
fn keyboard_moves_from_its_receiver_and_keeps_what_was_read() {
    let mut run = Run::start(Connection::Wireless, false);
    assert_eq!(run.connection(), Some(Connection::Wireless));
    let looks = *lock(&run.looks);
    lock(&run.keyboard).percent = 60;

    // The receiver has not told that it left.
    run.move_to(Connection::Bluetooth, &[]);
    run.pass(2);

    assert_eq!(run.connection(), None);
    assert_eq!(run.last_connection(), Some(Connection::Bluetooth));
    assert_eq!(*lock(&run.looks), looks + 1);
    run.type_for(5);
    assert_eq!(run.connection(), Some(Connection::Bluetooth));
    assert_eq!(run.battery(), Some((80, false)), "the last one it knows");
    assert_eq!(run.settings(), [SLEEP]);
    assert!(run.view.as_ref().is_some_and(|view| !view.can_change()));
    run.type_for(20);
    assert_eq!(run.battery(), Some((60, false)));
    assert_eq!(*lock(&run.looks), looks + 1);
}

#[test]
fn keyboard_that_its_receiver_reported_gone_is_found_on_bluetooth() {
    let mut run = Run::start(Connection::Wireless, false);

    run.move_to(Connection::Bluetooth, &[DeviceEvent::Disconnected]);
    run.type_for(20);

    assert_eq!(run.connection(), Some(Connection::Bluetooth));
    assert_eq!(run.settings(), [SLEEP]);
}

#[test]
fn keyboard_moves_back_to_its_receiver() {
    let mut run = Run::start(Connection::Bluetooth, false);
    run.type_for(20);

    run.move_to(Connection::Wireless, &[]);
    run.pass(10);

    assert_eq!(run.connection(), Some(Connection::Wireless));
    assert_eq!(run.settings(), [SLEEP]);
    assert!(run.view.as_ref().is_some_and(DeviceView::can_change));
}

#[test]
fn cable_is_charging_and_bluetooth_is_not() {
    let mut run = Run::start(Connection::Wired, false);
    assert_eq!(run.battery(), Some((80, true)));

    run.move_to(Connection::Bluetooth, &[]);
    run.pass(5);

    assert_eq!(run.last_connection(), Some(Connection::Bluetooth));
    assert_eq!(run.battery(), Some((80, false)));
    run.type_for(20);
    assert_eq!(run.connection(), Some(Connection::Bluetooth));
}
