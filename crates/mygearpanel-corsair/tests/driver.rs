//! Driver tests for [`CorsairKeyboard`] against a scripted keyboard.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use mygearpanel_core::{
    Brightness, BrightnessControl, ComputerControl, Connection, Device, DeviceEvent, Dpi, Error,
    InputEvent, LightFrame, PartId, PollingRate, Result, RgbColor, Setting, SettingKind, Transport,
};
use mygearpanel_corsair::{
    CorsairKeyboard, EVENT_LEN, MODELS, REPORT_LEN, find_keyboards_noting, is_control_collection,
    is_events_collection,
};

const READ: u8 = 0x02;
const WRITE: u8 = 0x01;
const RATE: u8 = 0x01;
const BRIGHTNESS: u8 = 0x02;
const CONTROLLER: u8 = 0x03;
const CLOSE: u8 = 0x05;
const FRAME: u8 = 0x06;
const OPEN: u8 = 0x0D;
const KEEP_ALIVE: u8 = 0x12;

/// What the keyboard does wrong.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Fault {
    #[default]
    None,
    /// Answers every request with this status.
    Status(u8),
    /// Does not answer the next request in time, but later.
    LateOnce,
    /// Leaves the bus before it answers a change of a setting.
    GoneAfterWrite,
    /// Leaves the bus after it answered a change of a setting.
    GoneAfterReply,
    /// Refuses every change of a setting.
    Refuses,
    /// Does not answer the first request to give the control back.
    KeepsControlOnce,
    /// Stops answering when its polling rate changes, but stays on the bus.
    SilentAfterRate,
    /// Takes a new polling rate without a reply, and leaves the bus when it is
    /// asked again.
    SilentThenGone,
    /// Is unplugged after the next reply is read.
    GoneAfterRead,
    /// Is unplugged.
    Gone,
}

#[derive(Debug, Default)]
struct Keyboard {
    rate: u8,
    brightness: u16,
    /// 1: the keyboard itself, 2: the computer.
    controller: u8,
    /// Whether the lights are open for writing.
    is_open: bool,
    fault: Fault,
    written: Vec<Vec<u8>>,
    replies: VecDeque<Vec<u8>>,
    late: Option<Vec<u8>>,
}

/// A keyboard that answers like the recorded one.
#[derive(Debug, Clone)]
struct FakeKeyboard(Rc<RefCell<Keyboard>>);

impl FakeKeyboard {
    fn new(rate: u8, brightness: u16) -> Self {
        Self(Rc::new(RefCell::new(Keyboard {
            rate,
            brightness,
            controller: 1,
            ..Keyboard::default()
        })))
    }

    fn driver(&self) -> CorsairKeyboard<Self> {
        CorsairKeyboard::new(self.clone(), &MODELS[0])
    }

    fn set_fault(&self, fault: Fault) {
        self.0.borrow_mut().fault = fault;
    }

    fn controller(&self) -> u8 {
        self.0.borrow().controller
    }

    /// Returns the start of every request that changed a setting.
    fn changes(&self) -> Vec<Vec<u8>> {
        let mut writes = self.writes();
        writes.retain(|report| report[3] != CONTROLLER);
        writes
    }

    /// Returns the commands of all requests so far.
    fn commands(&self) -> Vec<u8> {
        let keyboard = self.0.borrow();
        keyboard.written.iter().map(|report| report[2]).collect()
    }

    /// Makes the events collection report `bytes`.
    fn report_event(&self, bytes: &[u8]) {
        let mut report = vec![0; EVENT_LEN];
        report[..bytes.len()].copy_from_slice(bytes);
        self.0.borrow_mut().replies.push_back(report);
    }

    /// Returns the start of every write request so far.
    fn writes(&self) -> Vec<Vec<u8>> {
        let keyboard = self.0.borrow();
        let writes = keyboard.written.iter().filter(|report| report[2] == WRITE);
        writes.map(|report| report[..8].to_vec()).collect()
    }
}

fn reply(command: u8, status: u8, value: u16) -> Vec<u8> {
    let mut report = vec![0; REPORT_LEN];
    report[2] = command;
    report[3] = status;
    report[4..6].copy_from_slice(&value.to_le_bytes());
    report
}

impl Transport for FakeKeyboard {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        let mut keyboard = self.0.borrow_mut();
        if keyboard.fault == Fault::Gone {
            return Err(Error::Disconnected);
        }
        keyboard.written.push(report.to_vec());
        let (command, property) = (report[2], report[3]);
        let value = u16::from_le_bytes([report[5], report[6]]);
        let answer = match (keyboard.fault, command, property) {
            (Fault::Status(status), ..) => reply(command, status, 0x3E2D),
            (_, READ, RATE) => reply(READ, 0, keyboard.rate.into()),
            (_, READ, CONTROLLER) => reply(READ, 0, keyboard.controller.into()),
            (Fault::KeepsControlOnce, WRITE, CONTROLLER) if value == 1 => {
                keyboard.fault = Fault::None;
                return Ok(());
            }
            (_, WRITE, CONTROLLER) => {
                keyboard.controller = report[5];
                reply(WRITE, 0, 0)
            }
            (_, KEEP_ALIVE, _) => reply(KEEP_ALIVE, 0, 0),
            (_, OPEN, _) => {
                let works = keyboard.controller == 2 && !keyboard.is_open;
                keyboard.is_open |= works;
                reply(OPEN, if works { 0 } else { 0x03 }, 0)
            }
            (_, CLOSE, _) => {
                keyboard.is_open = false;
                reply(CLOSE, 0, 0)
            }
            (_, FRAME, _) => reply(FRAME, if keyboard.is_open { 0 } else { 0x03 }, 0),
            // What the real keyboard answers while it controls itself.
            (fault, WRITE, _) if fault == Fault::Refuses || keyboard.controller == 1 => {
                reply(WRITE, 0x03, 0)
            }
            (_, READ, BRIGHTNESS) => reply(READ, 0, keyboard.brightness),
            (_, WRITE, RATE) => {
                keyboard.rate = report[5];
                reply(WRITE, 0, 0)
            }
            (_, WRITE, BRIGHTNESS) => {
                keyboard.brightness = value;
                reply(WRITE, 0, 0)
            }
            _ => reply(command, 0x05, 0),
        };
        match keyboard.fault {
            Fault::LateOnce => {
                keyboard.fault = Fault::None;
                keyboard.late = Some(answer);
            }
            // The keyboard gets quiet: this reply and the next one are lost.
            Fault::SilentAfterRate if command == WRITE && property == RATE => {
                keyboard.fault = Fault::KeepsControlOnce;
            }
            Fault::SilentThenGone if command == WRITE && property == RATE => {
                keyboard.fault = Fault::GoneAfterRead;
            }
            Fault::GoneAfterWrite if command == WRITE && property != CONTROLLER => {
                keyboard.fault = Fault::Gone;
            }
            Fault::GoneAfterReply if command == WRITE && property != CONTROLLER => {
                keyboard.replies.push_back(answer);
                keyboard.fault = Fault::GoneAfterRead;
            }
            _ => keyboard.replies.push_back(answer),
        }
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let mut keyboard = self.0.borrow_mut();
        if keyboard.fault == Fault::Gone {
            return Err(Error::Disconnected);
        }
        let Some(report) = keyboard.replies.pop_front() else {
            // The late reply arrives right after the driver gave up.
            let late = keyboard.late.take();
            keyboard.replies.extend(late);
            return Err(Error::Timeout);
        };
        if keyboard.fault == Fault::GoneAfterRead {
            keyboard.fault = Fault::Gone;
        }
        buf[..report.len()].copy_from_slice(&report);
        Ok(report.len())
    }
}

fn percent(value: u8) -> Result<Setting> {
    Brightness::new(value).map(Setting::Brightness)
}

fn hz(value: u32) -> Result<Setting> {
    PollingRate::from_hz(value).map(Setting::PollingRate)
}

#[test]
fn new_driver_describes_the_keyboard_and_sends_nothing() {
    let keyboard = FakeKeyboard::new(7, 920);
    let mut driver = keyboard.driver();

    let capabilities = driver.capabilities().unwrap();

    assert_eq!(driver.info().vendor_id, 0x1B1C);
    assert_eq!(driver.info().product_id, 0x1B7D);
    assert_eq!(driver.connection(), Connection::Wired);
    assert_eq!(
        driver.supported_settings(),
        [SettingKind::PollingRate, SettingKind::Brightness]
    );
    assert_eq!(capabilities.polling_rates, PollingRate::ALL);
    let lighting = capabilities.lighting.unwrap();
    assert_eq!(lighting.brightness, BrightnessControl::Independent);
    assert!(!lighting.static_color);
    assert!(driver.keeps_settings());
    assert_eq!(keyboard.0.borrow().written.len(), 0);
}

#[test]
fn read_returns_the_values_of_the_keyboard() {
    let mut driver = FakeKeyboard::new(7, 920).driver();

    let rate = driver.read(SettingKind::PollingRate).unwrap();
    let brightness = driver.read(SettingKind::Brightness).unwrap();

    assert_eq!(rate, Some(hz(8000).unwrap()));
    assert_eq!(brightness, Some(percent(92).unwrap()));
}

// capture: docs/protocols/captures/corsair-k100-rgb.md, Brightness
#[test]
fn apply_brightness_sends_the_captured_request() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();

    for value in [44, 0, 92, 100] {
        driver.apply(percent(value).unwrap()).unwrap();
    }

    assert_eq!(
        keyboard.changes(),
        [
            [0x00, 0x08, 0x01, 0x02, 0x00, 0xB8, 0x01, 0x00],
            [0x00, 0x08, 0x01, 0x02, 0x00, 0x00, 0x00, 0x00],
            [0x00, 0x08, 0x01, 0x02, 0x00, 0x98, 0x03, 0x00],
            [0x00, 0x08, 0x01, 0x02, 0x00, 0xE8, 0x03, 0x00],
        ]
    );
}

// capture: docs/protocols/captures/corsair-k100-rgb.md, Polling rate
#[test]
fn apply_polling_rate_sends_the_captured_request() {
    let keyboard = FakeKeyboard::new(7, 1000);

    keyboard.driver().apply(hz(125).unwrap()).unwrap();

    assert_eq!(
        keyboard.changes(),
        [[0x00, 0x08, 0x01, 0x01, 0x00, 0x01, 0x00, 0x00]]
    );
}

#[test]
fn apply_polling_rate_the_keyboard_has_changes_nothing() {
    let keyboard = FakeKeyboard::new(7, 1000);

    keyboard.driver().apply(hz(8000).unwrap()).unwrap();

    assert_eq!(keyboard.changes().len(), 0);
}

#[test]
fn apply_polling_rate_succeeds_when_the_keyboard_leaves_the_bus() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::GoneAfterWrite);

    let result = keyboard.driver().apply(hz(1000).unwrap());

    assert!(result.is_ok());
    assert_eq!(keyboard.0.borrow().rate, 4);
}

#[test]
fn apply_polling_rate_succeeds_when_the_keyboard_leaves_after_its_reply() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::GoneAfterReply);

    let result = keyboard.driver().apply(hz(1000).unwrap());

    assert!(result.is_ok());
    assert_eq!(keyboard.0.borrow().rate, 4);
}

// capture: docs/protocols/captures/corsair-k100-rgb.md, Start and end of computer control
#[test]
fn apply_takes_the_control_only_for_the_change() {
    let keyboard = FakeKeyboard::new(7, 1000);

    keyboard.driver().apply(percent(92).unwrap()).unwrap();

    assert_eq!(
        keyboard.writes(),
        [
            [0x00, 0x08, 0x01, 0x03, 0x00, 0x02, 0x00, 0x00],
            [0x00, 0x08, 0x01, 0x02, 0x00, 0x98, 0x03, 0x00],
            [0x00, 0x08, 0x01, 0x03, 0x00, 0x01, 0x00, 0x00],
        ]
    );
}

#[test]
fn apply_gives_the_control_back_after_a_refused_change() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::Refuses);

    let result = keyboard.driver().apply(percent(50).unwrap());

    assert!(matches!(result, Err(Error::Protocol { .. })));
    assert_eq!(keyboard.controller(), 1);
}

#[test]
fn apply_again_gives_back_the_control_that_was_kept() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::KeepsControlOnce);
    let mut driver = keyboard.driver();

    let first = driver.apply(percent(50).unwrap());
    let kept = keyboard.controller();
    let second = driver.apply(percent(50).unwrap());

    assert!(matches!(first, Err(Error::Timeout)));
    assert_eq!(kept, 2);
    assert!(second.is_ok());
    assert_eq!(keyboard.controller(), 1);
}

#[test]
fn apply_polling_rate_gives_the_control_back_after_lost_replies() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::SilentAfterRate);

    let result = keyboard.driver().apply(hz(1000).unwrap());

    assert!(result.is_ok());
    assert_eq!(keyboard.0.borrow().rate, 4);
    assert_eq!(keyboard.controller(), 1);
}

#[test]
fn apply_polling_rate_succeeds_when_the_keyboard_is_silent_before_it_leaves() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::SilentThenGone);

    let result = keyboard.driver().apply(hz(1000).unwrap());

    assert!(result.is_ok());
    assert_eq!(keyboard.0.borrow().rate, 4);
}

#[test]
fn apply_gives_back_the_control_that_nobody_uses() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.0.borrow_mut().controller = 2;

    keyboard.driver().apply(percent(50).unwrap()).unwrap();

    assert_eq!(keyboard.controller(), 1);
}

#[test]
fn apply_leaves_the_control_to_another_program() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.0.borrow_mut().controller = 2;
    let foreign = reply(WRITE, 0, 0);
    keyboard.0.borrow_mut().replies.push_back(foreign);

    keyboard.driver().apply(percent(50).unwrap()).unwrap();

    assert_eq!(keyboard.writes().len(), 1);
    assert_eq!(keyboard.controller(), 2);
}

#[test]
fn apply_brightness_fails_when_the_keyboard_leaves_the_bus() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::GoneAfterWrite);

    let result = keyboard.driver().apply(percent(50).unwrap());

    assert!(matches!(result, Err(Error::Disconnected)));
}

#[test]
fn unplugged_keyboard_is_reported_as_disconnected() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::Gone);
    let mut driver = keyboard.driver();

    let read = driver.read(SettingKind::Brightness);
    let applied = driver.apply(hz(1000).unwrap());
    let polled = driver.poll_event(Duration::ZERO);

    assert!(matches!(read, Err(Error::Disconnected)));
    assert!(matches!(applied, Err(Error::Disconnected)));
    assert!(matches!(polled, Err(Error::Disconnected)));
}

#[test]
fn error_status_is_an_error_and_not_a_value() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::Status(0x05));
    let mut driver = keyboard.driver();

    let read = driver.read(SettingKind::Brightness);
    let applied = driver.apply(percent(50).unwrap());

    assert!(matches!(read, Err(Error::Protocol { .. })));
    assert!(matches!(applied, Err(Error::Protocol { .. })));
}

#[test]
fn late_reply_is_not_taken_for_the_answer_to_the_next_request() {
    let keyboard = FakeKeyboard::new(7, 920);
    keyboard.set_fault(Fault::LateOnce);
    let mut driver = keyboard.driver();

    let first = driver.read(SettingKind::PollingRate);
    let second = driver.read(SettingKind::Brightness).unwrap();

    assert!(matches!(first, Err(Error::Timeout)));
    assert_eq!(second, Some(percent(92).unwrap()));
}

#[test]
fn settings_the_keyboard_lacks_are_rejected_before_sending() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();

    let applied = driver.apply(Setting::Dpi(Dpi::new(800).unwrap()));
    let read = driver.read(SettingKind::Lighting);

    assert!(matches!(applied, Err(Error::UnsupportedSetting(_))));
    assert!(matches!(read, Err(Error::UnsupportedSetting(_))));
    assert_eq!(keyboard.0.borrow().written.len(), 0);
}

#[test]
fn poll_event_reports_replies_to_other_programs() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.0.borrow_mut().replies.push_back(reply(READ, 0, 7));
    let mut driver = keyboard.driver();

    let first = driver.poll_event(Duration::ZERO).unwrap();
    let second = driver.poll_event(Duration::ZERO).unwrap();

    assert_eq!(first, Some(DeviceEvent::OtherProgram));
    assert_eq!(second, None);
}

#[test]
fn poll_event_ignores_an_own_late_reply() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::LateOnce);
    let mut driver = keyboard.driver();
    assert!(driver.read(SettingKind::Brightness).is_err());

    let event = driver.poll_event(Duration::ZERO).unwrap();

    assert_eq!(event, None);
}

// capture: docs/protocols/captures/corsair-k100-rgb.md, Start and end of
// computer control
#[test]
fn start_takes_the_control_until_stop() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();

    driver.start().unwrap();
    driver.start().unwrap();
    let between = keyboard.controller();
    driver.stop().unwrap();
    driver.stop().unwrap();

    assert_eq!(between, 2);
    assert_eq!(keyboard.controller(), 1);
    assert_eq!(keyboard.commands(), [WRITE, OPEN, WRITE]);
}

#[test]
fn start_closes_lights_another_run_left_open() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.0.borrow_mut().is_open = true;
    let mut driver = keyboard.driver();

    driver.start().unwrap();

    assert_eq!(keyboard.commands(), [WRITE, OPEN, CLOSE, OPEN]);
}

#[test]
fn start_that_fails_gives_the_control_back() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.set_fault(Fault::LateOnce);
    let mut driver = keyboard.driver();

    let started = driver.start();

    assert!(matches!(started, Err(Error::Timeout)));
    assert_eq!(keyboard.controller(), 1);
}

#[test]
fn change_of_a_setting_does_not_end_the_control() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();

    driver.apply(percent(44).unwrap()).unwrap();

    assert_eq!(keyboard.0.borrow().brightness, 440);
    assert_eq!(keyboard.controller(), 2);
}

#[test]
fn show_sends_the_frame_only_with_the_control() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    let red = LightFrame::filled(RgbColor::new(0xFF, 0x00, 0x00));

    let before = driver.show(&red);
    driver.start().unwrap();
    driver.show(&red).unwrap();

    assert!(matches!(before, Err(Error::Protocol { .. })));
    assert_eq!(keyboard.commands(), [WRITE, OPEN, FRAME]);
}

#[test]
fn keep_alive_notices_that_the_keyboard_took_the_control_back() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();

    let first = driver.keep_alive().unwrap();
    keyboard.0.borrow_mut().controller = 1;
    let second = driver.keep_alive().unwrap();
    driver.start().unwrap();

    assert!(first);
    assert!(!second);
    assert_eq!(keyboard.controller(), 2);
}

// capture: docs/protocols/captures/corsair-k100-rgb.md, Events
#[test]
fn poll_event_reports_g_keys_and_the_wheel_while_in_control() {
    let mut g1 = [0; 20];
    g1[2] = 0x02;
    g1[19] = 0x08;
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();

    keyboard.report_event(&g1);
    // A key that types comes with the same key still down.
    let mut typed = g1;
    typed[3] = 0x10;
    keyboard.report_event(&typed);
    keyboard.report_event(&[0x00, 0x00, 0x05, 0x60, 0x00, 0xFF, 0xFF, 0xFF, 0xFF]);
    keyboard.report_event(&[0x00, 0x00, 0x02]);
    // Events that arrive before a reply are kept.
    driver.read(SettingKind::Brightness).unwrap();

    let events: Vec<_> =
        std::iter::from_fn(|| driver.poll_event(Duration::ZERO).unwrap()).collect();
    let input = |event| DeviceEvent::Input(event);
    assert_eq!(
        events,
        [
            input(InputEvent::Down(PartId(131))),
            input(InputEvent::Wheel(-1)),
            input(InputEvent::Up(PartId(131))),
        ]
    );
}

#[test]
fn poll_event_reports_no_buttons_without_the_control() {
    let keyboard = FakeKeyboard::new(7, 1000);
    keyboard.report_event(&[0x00, 0x00, 0x05, 0x60, 0x00, 0x01]);

    let event = keyboard.driver().poll_event(Duration::ZERO).unwrap();

    assert_eq!(event, None);
}

#[test]
fn control_and_events_collections_are_told_apart() {
    assert!(is_events_collection(0x1B1C, 0xFF42, 0x0002));
    assert!(!is_events_collection(0x1B1C, 0xFF42, 0x0001));
    assert!(!is_events_collection(0x1B1C, 0x0001, 0x0006));
    assert!(is_control_collection(0x1B1C, 0xFF42, 0x0001));
    assert!(!is_control_collection(0x1B1C, 0xFF42, 0x0002));
    assert!(!is_control_collection(0x1B1C, 0x0001, 0x0006));
    assert!(!is_control_collection(0x046D, 0xFF42, 0x0001));
}

#[test]
fn find_keyboards_opens_only_known_models_that_are_not_skipped() {
    let open = || Ok(FakeKeyboard::new(7, 1000));

    let found = find_keyboards_noting(0x1B7D, open, |_| false, |_| {});
    let skipped = find_keyboards_noting(0x1B7D, open, |_| true, |_| {});
    let unknown = find_keyboards_noting(0x1B7C, open, |_| false, |_| {});

    assert_eq!(found.len(), 1);
    assert!(skipped.is_empty());
    assert!(unknown.is_empty());
}

#[test]
fn find_keyboards_notes_a_keyboard_that_cannot_be_opened() {
    let mut notes = Vec::new();

    let found = find_keyboards_noting(
        0x1B7D,
        || Err::<FakeKeyboard, _>(Error::Timeout),
        |_| false,
        |line| notes.push(line),
    );

    assert!(found.is_empty());
    assert_eq!(notes, ["probe of 1B7D: open failed: timed out"]);
}
