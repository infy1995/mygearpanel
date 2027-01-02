//! Driver tests for [`CorsairKeyboard`] against a scripted keyboard.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use mygearpanel_core::{
    Brightness, BrightnessControl, ComputerControl, Connection, ControlCapabilities, Device,
    DeviceEvent, Dpi, Error, FirmwarePart, FirmwareVersion, InputEvent, KeyboardPart, LightFrame,
    MockTransport, PartId, PartKind, PollingRate, Result, RgbColor, Setting, SettingKind, Shortcut,
    Transport,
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
const FIRMWARE: u8 = 0x13;
const CLOSE: u8 = 0x05;
const FRAME: u8 = 0x06;
const OPEN: u8 = 0x0D;
const KEEP_ALIVE: u8 = 0x12;
const LOCK: u8 = 0x45;
const SHORTCUTS: u8 = 0x4A;
/// Number of the open keys.
const KEYS: u8 = 0x02;

/// What the keyboard does wrong.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Fault {
    #[default]
    None,
    /// Answers every request with this status.
    Status(u8),
    /// Does not answer the next request in time, but later.
    LateOnce,
    /// Answers this many requests, and the one after them too late.
    LateAfter(u8),
    /// Does nothing and does not answer.
    Silent,
    /// Neither answers what concerns the keys nor does it.
    IgnoresKeys,
    /// Refuses to open the keys.
    RefusesKeys,
    /// Opens the keys, and neither does nor answers anything else.
    OnlyOpensKeys,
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
    /// Whether the keys are open for writing.
    has_open_keys: bool,
    /// The keys that do not type.
    silent: Vec<usize>,
    /// The shortcut lock and the bits of its shortcuts.
    lock: u16,
    shortcuts: u16,
    fault: Fault,
    written: Vec<Vec<u8>>,
    replies: VecDeque<Vec<u8>>,
    late: Option<Vec<u8>>,
    /// How long the driver waited for replies that did not come.
    waited: Duration,
    /// Whether that waiting takes real time.
    takes_time: bool,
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

// capture: docs/protocols/captures/corsair-k100-rgb.md, Start and end of computer control
fn firmware_reply() -> Vec<u8> {
    let mut report = reply(READ, 0, 0);
    report[4..8].copy_from_slice(&[0x00, 0x20, 0x06, 0x01]);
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
            (Fault::OnlyOpensKeys, OPEN, KEYS) => reply(OPEN, 0, 0),
            (Fault::Silent | Fault::OnlyOpensKeys, ..)
            | (Fault::IgnoresKeys, OPEN | FRAME, KEYS) => return Ok(()),
            (Fault::RefusesKeys, OPEN, KEYS) => reply(OPEN, 0x03, 0),
            (_, READ, RATE) => reply(READ, 0, keyboard.rate.into()),
            (_, READ, FIRMWARE) => firmware_reply(),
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
            (_, OPEN, KEYS) => {
                let works = keyboard.controller == 2 && !keyboard.has_open_keys;
                keyboard.has_open_keys |= works;
                reply(OPEN, if works { 0 } else { 0x03 }, 0)
            }
            (_, CLOSE, _) if report[4] == KEYS => {
                keyboard.has_open_keys = false;
                reply(CLOSE, 0, 0)
            }
            (_, FRAME, KEYS) => {
                let works = keyboard.has_open_keys;
                keyboard.silent = (0..138).filter(|key| report[8 + key] == 0).collect();
                reply(FRAME, if works { 0 } else { 0x03 }, 0)
            }
            (_, READ, LOCK) => reply(READ, 0, keyboard.lock),
            (_, READ, SHORTCUTS) => reply(READ, 0, keyboard.shortcuts),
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
            (_, WRITE, LOCK) => {
                keyboard.lock = value;
                reply(WRITE, 0, 0)
            }
            (_, WRITE, SHORTCUTS) => {
                keyboard.shortcuts = value;
                reply(WRITE, 0, 0)
            }
            (_, WRITE, BRIGHTNESS) => {
                keyboard.brightness = value;
                reply(WRITE, 0, 0)
            }
            _ => reply(command, 0x05, 0),
        };
        match keyboard.fault {
            Fault::LateAfter(left @ 1..) => {
                keyboard.fault = Fault::LateAfter(left - 1);
                keyboard.replies.push_back(answer);
            }
            Fault::LateOnce | Fault::LateAfter(0) => {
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

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        let mut keyboard = self.0.borrow_mut();
        if keyboard.fault == Fault::Gone {
            return Err(Error::Disconnected);
        }
        let Some(report) = keyboard.replies.pop_front() else {
            keyboard.waited += timeout;
            if keyboard.takes_time {
                thread::sleep(timeout);
            }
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

#[test]
fn firmware_is_read_with_one_request_and_without_the_control() {
    let keyboard = FakeKeyboard::new(7, 920);
    let mut driver = keyboard.driver();

    let firmware = driver.firmware().unwrap();

    assert!(driver.tells_firmware());
    assert_eq!(
        firmware,
        [FirmwareVersion {
            part: FirmwarePart::Device,
            version: "0.32.262".to_owned(),
        }]
    );
    let written = &keyboard.0.borrow().written;
    assert_eq!(written.len(), 1);
    assert_eq!(written[0][..4], [0x00, 0x08, READ, FIRMWARE]);
}

#[test]
fn firmware_that_the_keyboard_refuses_is_a_protocol_error() {
    let keyboard = FakeKeyboard::new(7, 920);
    keyboard.set_fault(Fault::Status(0x05));

    let result = keyboard.driver().firmware();

    assert!(matches!(result, Err(Error::Protocol { .. })));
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

#[test]
fn keyboard_hands_over_everything() {
    let mut driver = FakeKeyboard::new(7, 1000).driver();
    let control = driver.computer_control().unwrap();

    assert_eq!(
        control.control_capabilities(),
        ControlCapabilities {
            typing: true,
            keys: true,
            fixed_keys: true,
            shortcut_lock: true,
        }
    );
    assert_eq!(control.keep_alive_every(), Some(Duration::from_secs(50)));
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

// capture: docs/protocols/captures/corsair-k100-rgb.md, Keys the keyboard
// types itself
#[test]
fn take_keys_silences_and_reports_only_these_until_stop() {
    const CAPS_LOCK: PartId = PartId(57);
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    assert!(matches!(
        driver.take_keys(&[CAPS_LOCK]),
        Err(Error::Protocol { .. })
    ));
    driver.start().unwrap();

    driver.take_keys(&[CAPS_LOCK]).unwrap();
    assert_eq!(keyboard.0.borrow().silent, [57]);
    // Caps Lock and Enter go down together.
    let mut both = [0; 20];
    both[2] = 0x02;
    both[3 + 57 / 8] = 1 << (57 % 8);
    both[3 + 40 / 8] |= 1 << (40 % 8);
    keyboard.report_event(&both);
    let first = driver.poll_event(Duration::ZERO).unwrap();
    let second = driver.poll_event(Duration::ZERO).unwrap();
    driver.stop().unwrap();

    assert_eq!(first, Some(DeviceEvent::Input(InputEvent::Down(CAPS_LOCK))));
    assert_eq!(second, None);
    assert_eq!(keyboard.0.borrow().silent, [0; 0]);
    assert!(!keyboard.0.borrow().has_open_keys);
    assert_eq!(keyboard.controller(), 1);
}

#[test]
fn stop_gives_the_control_back_even_if_the_keys_stay_silent() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    driver.take_keys(&[PartId(57)]).unwrap();
    keyboard.set_fault(Fault::IgnoresKeys);

    let stopped = driver.stop();

    assert!(stopped.is_err());
    assert_eq!(keyboard.controller(), 1);
}

#[test]
fn stop_leaves_no_silent_key_and_no_lock_when_one_reply_is_late() {
    // Open, write and close the keys, two writes for the lock, the control.
    for answered in 0..6 {
        let keyboard = FakeKeyboard::new(7, 1000);
        keyboard.0.borrow_mut().shortcuts = 0x0E;
        let mut driver = keyboard.driver();
        driver.start().unwrap();
        driver.take_keys(&[PartId(57)]).unwrap();
        driver.lock_shortcuts(&[Shortcut::WindowsKey]).unwrap();
        keyboard.set_fault(Fault::LateAfter(answered));

        let stopped = driver.stop();

        assert!(stopped.is_ok(), "{answered}");
        assert_eq!(keyboard.0.borrow().silent, [0; 0], "{answered}");
        assert_eq!(keyboard.0.borrow().lock, 0, "{answered}");
        assert_eq!(keyboard.0.borrow().shortcuts, 0x0E, "{answered}");
        assert_eq!(keyboard.controller(), 1, "{answered}");
    }
}

#[test]
fn stop_lets_keys_type_that_a_failed_request_left_silent() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    driver.take_keys(&[PartId(57)]).unwrap();
    keyboard.set_fault(Fault::LateOnce);
    let released = driver.take_keys(&[]);
    assert!(matches!(released, Err(Error::Timeout)));
    assert_eq!(keyboard.0.borrow().silent, [57]);

    driver.stop().unwrap();

    assert_eq!(keyboard.0.borrow().silent, [0; 0]);
    assert_eq!(keyboard.controller(), 1);
}

#[test]
fn stop_of_a_silent_keyboard_is_short_and_still_sends_the_control_back() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    driver.take_keys(&[PartId(57)]).unwrap();
    driver.lock_shortcuts(&[Shortcut::WindowsKey]).unwrap();
    keyboard.set_fault(Fault::Silent);
    keyboard.0.borrow_mut().waited = Duration::ZERO;

    let stopped = driver.stop();

    assert!(matches!(stopped, Err(Error::Timeout)));
    let waited = keyboard.0.borrow().waited;
    assert!(waited <= Duration::from_millis(1200), "{waited:?}");
    let last = keyboard.writes().pop();
    assert_eq!(last, Some(vec![0x00, 0x08, WRITE, CONTROLLER, 0, 1, 0, 0]));
}

#[test]
fn stop_has_a_limit_in_all_and_still_sends_the_control_back() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    driver.take_keys(&[PartId(57)]).unwrap();
    driver.lock_shortcuts(&[Shortcut::WindowsKey]).unwrap();
    // With the replies to the open keys every try goes on to its end, which
    // would take 1.5 s.
    keyboard.set_fault(Fault::OnlyOpensKeys);
    keyboard.0.borrow_mut().waited = Duration::ZERO;
    keyboard.0.borrow_mut().takes_time = true;

    let stopped = driver.stop();

    assert!(matches!(stopped, Err(Error::Timeout)));
    let waited = keyboard.0.borrow().waited;
    assert!(waited <= Duration::from_millis(1200), "{waited:?}");
    let last = keyboard.writes().pop();
    assert_eq!(last, Some(vec![0x00, 0x08, WRITE, CONTROLLER, 0, 1, 0, 0]));
}

/// Returns a report of the events collection with only `key` down.
fn only_down(key: u8) -> [u8; 20] {
    let mut report = [0; 20];
    report[2] = 0x02;
    report[3 + usize::from(key / 8)] = 1 << (key % 8);
    report
}

#[test]
fn key_taken_while_it_is_down_counts_from_its_next_press() {
    const CAPS_LOCK: PartId = PartId(57);
    for is_lost in [false, true] {
        let keyboard = FakeKeyboard::new(7, 1000);
        let mut driver = keyboard.driver();
        driver.start().unwrap();
        keyboard.report_event(&only_down(CAPS_LOCK.0));
        assert_eq!(driver.poll_event(Duration::ZERO).unwrap(), None);
        if is_lost {
            keyboard.0.borrow_mut().controller = 1;
            assert!(!driver.keep_alive().unwrap());
            driver.start().unwrap();
        }

        driver.take_keys(&[CAPS_LOCK]).unwrap();
        keyboard.report_event(&only_down(CAPS_LOCK.0));
        keyboard.report_event(&[0x00, 0x00, 0x02]);
        keyboard.report_event(&only_down(CAPS_LOCK.0));

        let events: Vec<_> =
            std::iter::from_fn(|| driver.poll_event(Duration::ZERO).unwrap()).collect();
        let expected = [InputEvent::Up(CAPS_LOCK), InputEvent::Down(CAPS_LOCK)];
        assert!(events == expected.map(DeviceEvent::Input), "{is_lost}");
    }
}

/// A, and Caps Lock.
const TWO_KEYS: [PartId; 2] = [PartId(4), PartId(57)];

#[test]
fn take_keys_tells_which_new_keys_are_down() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    keyboard.report_event(&only_down(57));

    assert_eq!(driver.take_keys(&TWO_KEYS).unwrap(), [PartId(57)]);
    // It is taken already.
    assert_eq!(driver.take_keys(&[PartId(57)]).unwrap(), []);
    keyboard.report_event(&[0x00, 0x00, 0x02]);
    assert_eq!(driver.take_keys(&TWO_KEYS).unwrap(), []);
}

#[test]
fn take_keys_tells_all_keys_until_the_keyboard_reported_some() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    assert_eq!(driver.take_keys(&TWO_KEYS).unwrap(), TWO_KEYS);

    // What was down before the control was lost says nothing about now.
    keyboard.report_event(&[0x00, 0x00, 0x02]);
    assert_eq!(driver.poll_event(Duration::ZERO).unwrap(), None);
    keyboard.0.borrow_mut().controller = 1;
    assert!(!driver.keep_alive().unwrap());
    driver.start().unwrap();

    assert_eq!(driver.take_keys(&TWO_KEYS).unwrap(), TWO_KEYS);
}

#[test]
fn take_keys_tells_the_keys_that_are_down_after_a_late_reply_too() {
    for answered in 0..3 {
        let keyboard = FakeKeyboard::new(7, 1000);
        let mut driver = keyboard.driver();
        driver.start().unwrap();
        keyboard.report_event(&only_down(57));
        assert_eq!(driver.poll_event(Duration::ZERO).unwrap(), None);
        keyboard.set_fault(Fault::LateAfter(answered));

        let first = driver.take_keys(&TWO_KEYS);
        let second = driver.take_keys(&TWO_KEYS);

        assert!(matches!(first, Err(Error::Timeout)), "{answered}");
        assert_eq!(second.unwrap(), [PartId(57)], "{answered}");
    }
}

#[test]
fn keys_the_keyboard_does_not_hand_over_are_not_reported() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    keyboard.set_fault(Fault::RefusesKeys);

    let taken = driver.take_keys(&[PartId(57)]);
    keyboard.report_event(&only_down(57));

    assert!(matches!(taken, Err(Error::Protocol { .. })));
    assert_eq!(driver.poll_event(Duration::ZERO).unwrap(), None);
}

#[test]
fn driver_knows_that_keys_may_be_silent_until_the_keyboard_took_none() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    // Refused when it had none: nothing is silent.
    keyboard.set_fault(Fault::RefusesKeys);
    assert!(driver.take_keys(&TWO_KEYS).is_err());
    assert!(!driver.may_have_silent_keys());
    keyboard.set_fault(Fault::None);
    driver.take_keys(&TWO_KEYS).unwrap();
    keyboard.set_fault(Fault::RefusesKeys);

    let stopped = driver.stop();

    assert!(matches!(stopped, Err(Error::Protocol { .. })));
    assert_eq!(keyboard.controller(), 1);
    assert_eq!(keyboard.0.borrow().silent, [4, 57]);
    assert!(driver.may_have_silent_keys());
    driver.start().unwrap();
    assert!(driver.take_keys(&[]).is_err());
    assert!(driver.may_have_silent_keys());
    keyboard.set_fault(Fault::None);
    driver.take_keys(&[]).unwrap();
    assert!(!driver.may_have_silent_keys());
}

#[test]
fn stop_forgets_the_keys_of_a_late_reply_and_a_refusal() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    driver.take_keys(&[PartId(57)]).unwrap();
    // The keys are written, but the reply to that is lost.
    keyboard.set_fault(Fault::LateAfter(1));
    let first = driver.take_keys(&TWO_KEYS);
    keyboard.set_fault(Fault::RefusesKeys);
    let second = driver.take_keys(&TWO_KEYS);
    keyboard.set_fault(Fault::None);

    driver.stop().unwrap();
    driver.start().unwrap();
    keyboard.report_event(&only_down(57));

    assert!(matches!(first, Err(Error::Timeout)));
    assert!(matches!(second, Err(Error::Protocol { .. })));
    assert_eq!(keyboard.0.borrow().silent, [0; 0]);
    assert_eq!(driver.poll_event(Duration::ZERO).unwrap(), None);
}

// capture: docs/protocols/captures/corsair-k100-rgb.md, Shortcut lock
#[test]
fn stop_brings_back_the_shortcuts_of_the_lock_and_switches_it_off() {
    let keyboard = FakeKeyboard::new(7, 1000);
    // As a run that crashed leaves it.
    keyboard.0.borrow_mut().lock = 1;
    keyboard.0.borrow_mut().shortcuts = 0x0E;
    let mut driver = keyboard.driver();
    driver.start().unwrap();

    driver
        .lock_shortcuts(&[Shortcut::WindowsKey, Shortcut::AltTab])
        .unwrap();
    let locked = (keyboard.0.borrow().lock, keyboard.0.borrow().shortcuts);
    driver.lock_shortcuts(&[]).unwrap();
    let unlocked = keyboard.0.borrow().lock;
    driver.lock_shortcuts(&Shortcut::ALL).unwrap();
    driver.stop().unwrap();

    assert_eq!(locked, (1, 0x03));
    assert_eq!(unlocked, 0);
    assert_eq!(keyboard.0.borrow().lock, 0);
    assert_eq!(keyboard.0.borrow().shortcuts, 0x0E);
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

/// Returns everything the user did since the last call.
fn inputs_of(driver: &mut impl Device) -> Vec<InputEvent> {
    let mut inputs = Vec::new();
    while let Ok(Some(DeviceEvent::Input(input))) = driver.poll_event(Duration::ZERO) {
        inputs.push(input);
    }
    inputs
}

// docs/protocols/corsair.md, "Events": one bit for every key that is down,
// also for those the keyboard types itself.
#[test]
fn watch_typing_reports_presses_of_keys_that_still_type() {
    let (a, caps_lock, g1) = (PartId(4), PartId(57), PartId(131));
    let none = [0x00, 0x00, 0x02];
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    driver.take_keys(&[caps_lock]).unwrap();
    keyboard.report_event(&only_down(a.0));
    assert!(inputs_of(&mut driver).is_empty(), "not asked for");
    let requests = keyboard.commands().len();

    driver.watch_typing(true);
    // It is held since before, and comes again with another key.
    let mut two = only_down(a.0);
    two[3 + 40 / 8] |= 1 << (40 % 8);
    keyboard.report_event(&two);
    keyboard.report_event(&none);
    keyboard.report_event(&only_down(a.0));
    keyboard.report_event(&only_down(caps_lock.0));
    keyboard.report_event(&only_down(g1.0));
    // The volume roller is no key of the drawing.
    keyboard.report_event(&only_down(103));
    let inputs = inputs_of(&mut driver);

    let expected = [
        InputEvent::Typed(PartId(40)),
        InputEvent::Typed(a),
        InputEvent::Down(caps_lock),
        InputEvent::Up(caps_lock),
        InputEvent::Down(g1),
        InputEvent::Up(g1),
    ];
    assert!(inputs == expected, "{} inputs", inputs.len());
    assert_eq!(keyboard.commands().len(), requests, "nothing is sent");
    assert_eq!(keyboard.0.borrow().silent, [57], "all others still type");
}

// It reports itself always, so an effect that follows the keys hears of it once.
#[test]
fn watch_typing_tells_of_fn_only_as_a_button() {
    let fn_key = PartId(122);
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    driver.watch_typing(true);

    keyboard.report_event(&only_down(fn_key.0));
    keyboard.report_event(&[0x00, 0x00, 0x02]);

    let both = [InputEvent::Down(fn_key), InputEvent::Up(fn_key)];
    assert_eq!(inputs_of(&mut driver), both);
}

#[test]
fn watch_typing_ends_when_it_is_switched_off_or_the_control_goes_back() {
    let none = [0x00, 0x00, 0x02];
    for is_stopped in [false, true] {
        let keyboard = FakeKeyboard::new(7, 1000);
        let mut driver = keyboard.driver();
        driver.start().unwrap();
        driver.watch_typing(true);
        keyboard.report_event(&only_down(4));
        // The event arrives before the reply and nobody collects it.
        driver.read(SettingKind::Brightness).unwrap();

        if is_stopped {
            driver.stop().unwrap();
            driver.start().unwrap();
        } else {
            driver.watch_typing(false);
        }
        keyboard.report_event(&none);
        keyboard.report_event(&only_down(4));

        assert!(inputs_of(&mut driver).is_empty(), "{is_stopped}");
    }
}

#[test]
fn key_that_types_again_while_it_is_held_is_no_press() {
    let a = PartId(4);
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    // As during the recording of a macro.
    driver.take_keys(&[a]).unwrap();
    keyboard.report_event(&only_down(a.0));
    assert_eq!(inputs_of(&mut driver), [InputEvent::Down(a)]);

    driver.take_keys(&[]).unwrap();
    driver.watch_typing(true);
    inputs_of(&mut driver);
    keyboard.report_event(&only_down(a.0));

    let inputs = inputs_of(&mut driver);
    assert!(!inputs.contains(&InputEvent::Typed(a)));
    assert_eq!(keyboard.0.borrow().silent, [0; 0]);
}

#[test]
fn watch_releases_reports_only_these_keys_and_no_press() {
    let (a, caps_lock) = (PartId(4), PartId(57));
    let none = [0x00, 0x00, 0x02];
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    let requests = keyboard.commands().len();

    driver.watch_releases(&[caps_lock]);
    let mut both = only_down(a.0);
    both[3 + 57 / 8] |= 1 << (57 % 8);
    keyboard.report_event(&both);
    assert!(inputs_of(&mut driver).is_empty(), "it is held");
    keyboard.report_event(&only_down(a.0));
    keyboard.report_event(&none);

    let inputs = inputs_of(&mut driver);
    assert_eq!(inputs, [InputEvent::Released(caps_lock)]);
    assert_eq!(keyboard.commands().len(), requests, "nothing is sent");

    // Once it does not type, its release is told as that of a button.
    driver.take_keys(&[caps_lock]).unwrap();
    keyboard.report_event(&only_down(caps_lock.0));
    keyboard.report_event(&none);
    let inputs = inputs_of(&mut driver);
    assert_eq!(
        inputs,
        [InputEvent::Down(caps_lock), InputEvent::Up(caps_lock)]
    );
}

#[test]
fn watch_releases_ends_with_the_control() {
    let caps_lock = PartId(57);
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    driver.watch_releases(&[caps_lock]);

    driver.stop().unwrap();
    driver.start().unwrap();
    keyboard.report_event(&only_down(caps_lock.0));
    keyboard.report_event(&[0x00, 0x00, 0x02]);

    assert_eq!(inputs_of(&mut driver), []);
}

#[test]
fn every_known_model_has_a_short_name() {
    let names: Vec<_> = MODELS
        .iter()
        .map(|model| CorsairKeyboard::new(MockTransport::new(), model).short_name())
        .collect();

    assert_eq!(names, [Some("K100")]);
}

// The contract of `ControlCapabilities::keys`, which the test of the keys relies on.
#[test]
fn every_button_of_the_layout_is_reported_without_a_request() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    driver.start().unwrap();
    let requests = keyboard.commands();
    let layout = driver.keyboard_layout().unwrap();
    let is_button =
        |part: &&KeyboardPart| layout.is_silent(part.id) || part.kind == PartKind::Fixed;
    let buttons = layout.parts().filter(is_button);
    let buttons: Vec<PartId> = buttons.map(|part| part.id).collect();
    assert_eq!(buttons.len(), 10);

    for &part in &buttons {
        let mut report = [0; 24];
        report[2] = 0x02;
        report[3 + usize::from(part.0 / 8)] = 1 << (part.0 % 8);
        keyboard.report_event(&report);
        keyboard.report_event(&[0x00, 0x00, 0x02]);
        let both = [InputEvent::Down(part), InputEvent::Up(part)];
        assert!(inputs_of(&mut driver) == both, "{part:?}");
    }
    for (steps, bytes) in [(1, [1, 0, 0, 0]), (-1, [0xFF; 4])] {
        let [a, b, c, d] = bytes;
        keyboard.report_event(&[0x00, 0x00, 0x05, 0x60, 0x00, a, b, c, d]);
        assert_eq!(inputs_of(&mut driver), [InputEvent::Wheel(steps)]);
    }
    assert_eq!(keyboard.commands(), requests);
}

/// A keyboard for which the user never chose gets this without a click, so nothing else may be
/// among it.
// capture: docs/protocols/captures/corsair-k100-rgb.md, Start and end of
// computer control
#[test]
fn default_session_writes_only_the_known_requests() {
    let keyboard = FakeKeyboard::new(7, 1000);
    let mut driver = keyboard.driver();
    let light = LightFrame::filled(RgbColor::new(0x00, 0xCC, 0xFF));

    driver.start().unwrap();
    driver.take_keys(&[]).unwrap();
    driver.lock_shortcuts(&[]).unwrap();
    driver.show(&light).unwrap();
    driver.stop().unwrap();

    let keyboard = keyboard.0.borrow();
    let starts = keyboard.written.iter().map(|report| &report[2..6]);
    let sent: Vec<&[u8]> = starts.collect();
    let expected = [
        // The control, and the lights.
        [WRITE, CONTROLLER, 0, 2],
        [OPEN, 0x01, 0x22, 0],
        // The list of the keys that do not type: none.
        [OPEN, KEYS, 0x02, 0],
        [FRAME, KEYS, 138, 0],
        [CLOSE, 0x01, KEYS, 0],
        // Which shortcuts a lock has, then the lock off.
        [READ, SHORTCUTS, 0, 0],
        [WRITE, LOCK, 0, 0],
        // The picture, which has 581 bytes.
        [FRAME, 0x01, 0x45, 0x02],
        // The end: the lock off, its shortcuts as they were, and the control back.
        [WRITE, LOCK, 0, 0],
        [WRITE, SHORTCUTS, 0, 0],
        [WRITE, CONTROLLER, 0, 1],
    ];
    assert_eq!(sent, expected);
}
