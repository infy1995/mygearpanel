//! [`BluetoothKeyboard`]: the [`Device`] driver for the keyboard on Bluetooth.
//!
//! There it takes no request, so its settings can be neither read nor changed. It
//! only reports its battery level, and that it does so tells that it is awake
//! (sonix.md, "Bluetooth").

use std::time::{Duration, Instant};

use mygearpanel_core::{
    AskSchedule, Battery, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, Error,
    KeyboardLayout, Result, Setting, SettingKind, Transport, WaitHandle,
};

use crate::driver::{ASK_SCHEDULE, SUPPORTED_SETTINGS, capabilities, info_of};
use crate::layout::ALU104_LAYOUT;
use crate::models::Model;

/// How long the reported level may be wrong after the keyboard connected.
const SETTLES_AFTER: Duration = Duration::from_secs(15);
/// After how long without a level the keyboard counts as asleep. Awake it reports
/// one at least every 14 s.
const SILENT_AFTER: Duration = Duration::from_secs(20);

/// A Sonix keyboard on Bluetooth.
///
/// Its transport reads the battery level, one byte in percent, whenever the keyboard
/// reports it; nothing is ever written. Until the first level it
/// [is waiting](Device::is_waiting), because one that sleeps stays connected.
#[derive(Debug)]
pub struct BluetoothKeyboard<T: Transport, C: Fn() -> Instant = fn() -> Instant> {
    transport: T,
    clock: C,
    info: DeviceInfo,
    short_name: &'static str,
    is_waiting: bool,
    /// When it reported a level for the first time and last.
    heard: Option<(Instant, Instant)>,
    /// The newest level that was reported after [`SETTLES_AFTER`].
    level: Option<Battery>,
    /// The level that [`Device::poll_event`] returned last.
    told_level: Option<Battery>,
    /// Whether the caller was told that it does not answer.
    is_told_silent: bool,
    /// Whether [`Device::poll_event`] has yet to return that it is awake.
    owes_connected: bool,
}

impl<T: Transport> BluetoothKeyboard<T> {
    /// Returns the keyboard `model` behind `transport`, which waits until it is heard.
    pub fn new(transport: T, model: Model) -> Self {
        Self::with_clock(transport, model, Instant::now)
    }
}

impl<T: Transport, C: Fn() -> Instant> BluetoothKeyboard<T, C> {
    /// Like [`BluetoothKeyboard::new`], but `clock` tells the time.
    pub fn with_clock(transport: T, model: Model, clock: C) -> Self {
        Self {
            transport,
            clock,
            info: info_of(model),
            short_name: model.short_name,
            is_waiting: true,
            heard: None,
            level: None,
            told_level: None,
            is_told_silent: false,
            owes_connected: false,
        }
    }

    /// Reads one report and keeps what it says, whoever asked for it:
    /// [`Device::poll_event`] returns it later.
    fn receive(&mut self, timeout: Duration) -> Result<()> {
        let mut buf = [0; 1];
        if self.transport.read(&mut buf, timeout)? == 0 {
            return Ok(());
        }
        let now = (self.clock)();
        let first = self.heard.map_or(now, |(first, _)| first);
        if self.heard.is_none() || std::mem::take(&mut self.is_told_silent) {
            self.owes_connected = true;
        }
        self.heard = Some((first, now));
        // A level that cannot be still tells that the keyboard is awake.
        if now.duration_since(first) >= SETTLES_AFTER
            && let Ok(level) = Battery::new(buf[0], false)
        {
            self.level = Some(level);
        }
        Ok(())
    }

    /// Takes in what the keyboard has reported already.
    fn receive_all(&mut self) -> Result<()> {
        loop {
            match self.receive(Duration::ZERO) {
                Ok(()) => {}
                Err(Error::Timeout) => return Ok(()),
                Err(error) => return Err(error),
            }
        }
    }

    /// Returns the next event that is known already.
    fn next_event(&mut self) -> Option<DeviceEvent> {
        if std::mem::take(&mut self.owes_connected) {
            self.is_waiting = false;
            return Some(DeviceEvent::Connected);
        }
        if self.level == self.told_level {
            return None;
        }
        self.told_level = self.level;
        self.level.map(DeviceEvent::Battery)
    }
}

impl<T: Transport, C: Fn() -> Instant> Device for BluetoothKeyboard<T, C> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        SUPPORTED_SETTINGS
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        Err(no_settings(setting.kind()))
    }

    fn short_name(&self) -> Option<&'static str> {
        Some(self.short_name)
    }

    fn connection(&self) -> Connection {
        Connection::Bluetooth
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(capabilities())
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        Err(no_settings(kind))
    }

    fn takes_settings(&self) -> bool {
        false
    }

    /// Returns the last level. One that was not heard for 20 s did not
    /// answer; [`Error::Protocol`] tells that it is awake but its level is not
    /// known yet.
    fn battery(&mut self) -> Result<Option<Battery>> {
        self.receive_all()?;
        let Some((_, last)) = self.heard.filter(|_| !self.is_waiting) else {
            return Err(Error::Timeout);
        };
        if (self.clock)().duration_since(last) >= SILENT_AFTER {
            self.is_told_silent = true;
            return Err(Error::Timeout);
        }
        self.level.map(Some).ok_or_else(|| Error::Protocol {
            message: "the level is not steady yet".to_owned(),
        })
    }

    fn ask_schedule(&self) -> Option<AskSchedule> {
        Some(ASK_SCHEDULE)
    }

    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(event) = self.next_event() {
                return Ok(Some(event));
            }
            match self.receive(deadline.saturating_duration_since(Instant::now())) {
                Ok(()) => {}
                Err(Error::Timeout) => return Ok(None),
                Err(error) => return Err(error),
            }
        }
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }

    fn keeps_settings(&self) -> bool {
        true
    }

    fn keyboard_layout(&self) -> Option<&'static KeyboardLayout> {
        Some(&ALU104_LAYOUT)
    }

    fn is_waiting(&self) -> bool {
        self.is_waiting
    }

    /// Its first level after a silence tells it.
    fn reports_waking(&self) -> bool {
        true
    }
}

/// Returns the error for a setting that the keyboard may have, but not here.
fn no_settings(kind: SettingKind) -> Error {
    if SUPPORTED_SETTINGS.contains(&kind) {
        Error::Protocol {
            message: "no settings over Bluetooth".to_owned(),
        }
    } else {
        Error::UnsupportedSetting(kind)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::rc::Rc;

    use mygearpanel_core::SleepTime;

    use super::*;
    use crate::models::MODELS;

    const NOTHING: [DeviceEvent; 0] = [];

    /// What the transport of the keyboard holds; the test keeps a clone.
    #[derive(Clone, Default)]
    struct Notifications(Rc<RefCell<VecDeque<Result<u8>>>>);

    impl Transport for Notifications {
        fn write(&mut self, _report: &[u8]) -> Result<()> {
            panic!("nothing may be written on Bluetooth");
        }

        fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
            let level = self.0.borrow_mut().pop_front();
            buf[0] = level.unwrap_or(Err(Error::Timeout))?;
            Ok(1)
        }
    }

    /// The keyboard, what it notifies and the time in seconds.
    struct Bench {
        keyboard: Box<dyn Device>,
        notifications: Notifications,
        second: Rc<Cell<u64>>,
    }

    impl Bench {
        fn new() -> Self {
            let notifications = Notifications::default();
            let second = Rc::new(Cell::new(0));
            let start = Instant::now();
            let now = Rc::clone(&second);
            let clock = move || start + Duration::from_secs(now.get());
            Self {
                keyboard: Box::new(BluetoothKeyboard::with_clock(
                    notifications.clone(),
                    MODELS[0],
                    clock,
                )),
                notifications,
                second,
            }
        }

        /// Returns a keyboard that is awake and told its level, 57 %, at second 15.
        fn settled() -> Self {
            let mut bench = Self::new();
            bench.notify_at(0, 60);
            assert_eq!(bench.events(), [DeviceEvent::Connected]);
            bench.notify_at(15, 57);
            assert_eq!(bench.events(), [level(57)]);
            bench
        }

        /// Lets the keyboard notify `level` at `second`.
        fn notify_at(&mut self, second: u64, level: u8) {
            self.second.set(second);
            self.notifications.0.borrow_mut().push_back(Ok(level));
        }

        /// Returns all events that are there.
        fn events(&mut self) -> Vec<DeviceEvent> {
            std::iter::from_fn(|| self.keyboard.poll_event(Duration::ZERO).unwrap()).collect()
        }

        /// Returns what a question for the level at `second` gives.
        fn battery_at(&mut self, second: u64) -> Result<Option<Battery>> {
            self.second.set(second);
            self.keyboard.try_battery()
        }
    }

    fn level(percent: u8) -> DeviceEvent {
        DeviceEvent::Battery(Battery::new(percent, false).unwrap())
    }

    fn is_unsteady(battery: &Result<Option<Battery>>) -> bool {
        matches!(battery, Err(Error::Protocol { .. }))
    }

    #[test]
    fn keyboard_waits_until_it_is_heard() {
        let mut bench = Bench::new();
        assert_eq!(bench.events(), NOTHING);
        assert!(matches!(bench.battery_at(5), Err(Error::Timeout)));
        assert!(bench.keyboard.is_waiting());

        bench.notify_at(6, 60);

        assert_eq!(bench.events(), [DeviceEvent::Connected]);
        assert!(!bench.keyboard.is_waiting());
        assert!(is_unsteady(&bench.battery_at(6)));
    }

    #[test]
    fn first_level_is_not_lost_when_a_question_takes_it() {
        let mut bench = Bench::new();
        bench.notify_at(0, 60);

        assert!(matches!(bench.battery_at(0), Err(Error::Timeout)));
        assert!(bench.keyboard.is_waiting());

        assert_eq!(bench.events(), [DeviceEvent::Connected]);
        assert!(is_unsteady(&bench.battery_at(1)));
    }

    #[test]
    fn level_counts_only_when_it_was_reported_after_15_seconds() {
        let mut bench = Bench::new();
        for (second, percent) in [(0, 68), (5, 71), (14, 59)] {
            bench.notify_at(second, percent);
            let _ = bench.events();
        }

        // Heard at second 14, so it is not silent yet; but that level may be wrong.
        assert!(is_unsteady(&bench.battery_at(20)));
        bench.notify_at(21, 58);

        let battery = bench.battery_at(21).unwrap().unwrap();
        assert_eq!((battery.percent, battery.charging), (58, false));
        assert_eq!(bench.events(), [level(58)]);
    }

    #[test]
    fn level_is_told_once_until_it_changes() {
        let mut bench = Bench::settled();

        bench.notify_at(20, 57);
        assert_eq!(bench.events(), NOTHING);
        bench.notify_at(25, 56);

        assert_eq!(bench.events(), [level(56)]);
    }

    #[test]
    fn keyboard_is_silent_after_20_seconds_and_back_with_its_next_level() {
        let mut bench = Bench::settled();

        assert!(bench.battery_at(34).is_ok());
        assert!(matches!(bench.battery_at(35), Err(Error::Timeout)));
        assert!(matches!(bench.keyboard.battery(), Err(Error::Timeout)));
        assert_eq!(bench.events(), NOTHING);
        bench.notify_at(300, 55);

        // A question may take the level before the event is collected.
        assert!(bench.battery_at(300).is_ok());
        assert_eq!(bench.events(), [DeviceEvent::Connected, level(55)]);
        assert!(!bench.keyboard.is_waiting());
    }

    #[test]
    fn keyboard_that_falls_silent_before_its_level_is_steady_is_asleep() {
        let mut bench = Bench::new();
        bench.notify_at(0, 60);
        let _ = bench.events();

        assert!(matches!(bench.battery_at(20), Err(Error::Timeout)));
    }

    #[test]
    fn impossible_level_only_tells_that_the_keyboard_is_awake() {
        let mut bench = Bench::settled();
        assert!(bench.battery_at(35).is_err());

        bench.notify_at(40, 101);

        assert_eq!(bench.events(), [DeviceEvent::Connected]);
        assert_eq!(bench.battery_at(40).unwrap().unwrap().percent, 57);
    }

    #[test]
    fn keyboard_that_left_is_an_error() {
        let mut bench = Bench::settled();
        let gone = Err(Error::Disconnected);
        bench.notifications.0.borrow_mut().push_back(gone);

        let event = bench.keyboard.poll_event(Duration::ZERO);

        assert!(matches!(event, Err(Error::Disconnected)));
    }

    #[test]
    fn keyboard_is_the_one_of_the_other_connections_but_takes_no_settings() {
        let mut keyboard = Bench::settled().keyboard;

        let info = keyboard.info();
        assert_eq!((info.vendor_id, info.product_id), (0x0C45, 0x80CC));
        assert_eq!(keyboard.connection(), Connection::Bluetooth);
        assert_eq!(keyboard.keyboard_layout(), Some(&ALU104_LAYOUT));
        assert!(keyboard.capabilities().unwrap().battery);
        assert!(keyboard.keeps_settings() && keyboard.reports_waking());
        assert!(!keyboard.takes_settings() && !keyboard.has_backup());
        assert!(!keyboard.tells_firmware() && keyboard.firmware().unwrap().is_empty());
        let kinds = [
            SettingKind::Sleep,
            SettingKind::Debounce,
            SettingKind::StoredLight,
        ];
        assert_eq!(keyboard.supported_settings(), kinds);
        for kind in kinds {
            let read = keyboard.read(kind);
            assert!(matches!(read, Err(Error::Protocol { .. })));
        }
        let sleep = Setting::Sleep(SleepTime::DEFAULT);
        assert!(matches!(keyboard.apply(sleep), Err(Error::Protocol { .. })));
    }
}
