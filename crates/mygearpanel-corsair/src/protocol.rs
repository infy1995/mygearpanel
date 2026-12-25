//! Properties of the keyboard: building requests, parsing replies.
//!
//! Pure functions, no I/O. The byte layouts and their sources are in
//! `docs/protocols/corsair.md`.

use std::fmt;

use mygearpanel_core::{Brightness, Error, PollingRate, Result, SettingKind, Shortcut};

/// Length of a report of the control collection, with the report ID.
pub const REPORT_LEN: usize = 1025;

/// First byte of every request to the keyboard itself.
pub(crate) const TARGET_KEYBOARD: u8 = 0x08;
/// Command that writes a property.
const COMMAND_WRITE: u8 = 0x01;
/// Command that reads a property.
const COMMAND_READ: u8 = 0x02;
/// Command that tells the keyboard the computer is still there.
const COMMAND_KEEP_ALIVE: u8 = 0x12;
/// Command that closes a resource.
const COMMAND_CLOSE: u8 = 0x05;
/// Command that opens a resource.
const COMMAND_OPEN: u8 = 0x0D;
/// Command that writes the first part of the data of an open resource.
pub(crate) const COMMAND_WRITE_DATA: u8 = 0x06;
/// Status of a request that worked.
const STATUS_OK: u8 = 0x00;
/// Brightness steps of the keyboard in one percent.
const STEPS_PER_PERCENT: u16 = 10;

/// A property MyGearPanel may read.
///
/// The list is closed on purpose: no caller can ask for a property whose
/// effect is not written down in the protocol notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Property {
    /// Report rate of the keyboard.
    PollingRate,
    /// Brightness of all lights.
    Brightness,
    /// Who controls the keyboard.
    Controller,
    /// Version of the firmware.
    FirmwareVersion,
    /// Whether the shortcut lock is on.
    ShortcutLock,
    /// Which shortcuts the lock keeps from working.
    LockedShortcuts,
}

impl Property {
    /// Returns the number of the property in requests.
    const fn id(self) -> u8 {
        match self {
            Self::PollingRate => 0x01,
            Self::Brightness => 0x02,
            Self::Controller => 0x03,
            Self::FirmwareVersion => 0x13,
            Self::ShortcutLock => 0x45,
            Self::LockedShortcuts => 0x4A,
        }
    }
}

/// Version of the keyboard's firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FirmwareVersion {
    /// First part.
    pub major: u8,
    /// Second part.
    pub minor: u8,
    /// Third part.
    pub patch: u16,
}

impl fmt::Display for FirmwareVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Builds the request that reads `property`.
// [0] report id 0x00  [1] target 0x08  [2] command 0x02  [3] property
#[must_use]
pub fn encode_read_property(property: Property) -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[1] = TARGET_KEYBOARD;
    report[2] = COMMAND_READ;
    report[3] = property.id();
    report
}

/// Who controls the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Controller {
    /// The keyboard itself; it then refuses changes of its settings.
    Keyboard,
    /// A program on the computer.
    Computer,
}

/// Builds the request that hands the control of the keyboard to `controller`.
#[must_use]
pub fn encode_set_controller(controller: Controller) -> [u8; REPORT_LEN] {
    let number = match controller {
        Controller::Keyboard => 1,
        Controller::Computer => 2,
    };
    encode_write_property(Property::Controller, number)
}

/// Builds the request that keeps the control with the computer. Without any
/// request the keyboard takes it back after about a minute.
// [0] report id 0x00  [1] target 0x08  [2] command 0x12
#[must_use]
pub fn encode_keep_alive() -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[1] = TARGET_KEYBOARD;
    report[2] = COMMAND_KEEP_ALIVE;
    report
}

/// Builds the request that sets the polling rate.
///
/// The keyboard leaves the USB bus after it and comes back.
///
/// # Errors
///
/// Returns [`Error::InvalidValue`] if the protocol has no number for `rate`.
pub fn encode_set_polling_rate(rate: PollingRate) -> Result<[u8; REPORT_LEN]> {
    let number = (1..=u16::MAX)
        .zip(PollingRate::ALL)
        .find_map(|(number, known)| (known == rate).then_some(number))
        .ok_or_else(|| Error::InvalidValue {
            setting: SettingKind::PollingRate,
            reason: format!("the keyboard has no rate of {} Hz", rate.as_hz()),
        })?;
    Ok(encode_write_property(Property::PollingRate, number))
}

/// Builds the request that sets the brightness of all lights.
#[must_use]
pub fn encode_set_brightness(brightness: Brightness) -> [u8; REPORT_LEN] {
    let steps = u16::from(brightness.get()) * STEPS_PER_PERCENT;
    encode_write_property(Property::Brightness, steps)
}

/// Builds the request that turns the shortcut lock on or off.
#[must_use]
pub fn encode_set_shortcut_lock(is_on: bool) -> [u8; REPORT_LEN] {
    encode_write_property(Property::ShortcutLock, u16::from(is_on))
}

/// Builds the request that chooses the shortcuts the lock keeps from working,
/// one bit for each ([`shortcut_bits`]).
#[must_use]
pub fn encode_set_locked_shortcuts(bits: u8) -> [u8; REPORT_LEN] {
    encode_write_property(Property::LockedShortcuts, u16::from(bits))
}

/// Returns the bits of `shortcuts` for [`encode_set_locked_shortcuts`].
#[must_use]
pub fn shortcut_bits(shortcuts: &[Shortcut]) -> u8 {
    shortcuts.iter().fold(0, |bits, shortcut| {
        bits | match shortcut {
            Shortcut::WindowsKey => 1,
            Shortcut::AltTab => 2,
            Shortcut::AltF4 => 4,
            Shortcut::ShiftTab => 8,
        }
    })
}

/// Builds the request that opens `resource` for writing; the program picks
/// the `handle`.
// [0] report id 0x00  [1] target 0x08  [2] command 0x0d  [3] handle
// [4..6] resource (little endian)
pub(crate) const fn encode_open(handle: u8, resource: u8) -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[1] = TARGET_KEYBOARD;
    report[2] = COMMAND_OPEN;
    report[3] = handle;
    report[4] = resource;
    report
}

/// Builds the request that closes what is open as `handle`.
// [0] report id 0x00  [1] target 0x08  [2] command 0x05  [3] 0x01  [4] handle
pub(crate) const fn encode_close(handle: u8) -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[1] = TARGET_KEYBOARD;
    report[2] = COMMAND_CLOSE;
    report[3] = 0x01;
    report[4] = handle;
    report
}
/// Builds the request that writes `value` to `property`. Private, so only the
/// properties with a function of their own can be written.
// [0] report id 0x00  [1] target 0x08  [2] command 0x01  [3] property
// [4] 0x00  [5..7] value (little endian)
fn encode_write_property(property: Property, value: u16) -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[1] = TARGET_KEYBOARD;
    report[2] = COMMAND_WRITE;
    report[3] = property.id();
    report[5..7].copy_from_slice(&value.to_le_bytes());
    report
}

/// Tells whether `report` answers the same command as `request`.
#[must_use]
pub fn is_reply_to(request: &[u8; REPORT_LEN], report: &[u8]) -> bool {
    report.first() == Some(&0x00) && report.get(2) == Some(&request[2])
}

/// Returns the four value bytes in the reply to a read request.
///
/// The reply does not name the property, so the caller has to know which
/// request it answers.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `report` has the wrong length or report ID,
/// answers another command or carries an error status.
// [0] report id 0x00  [2] command 0x02  [3] status  [4..8] value
pub fn decode_property(report: &[u8]) -> Result<[u8; 4]> {
    check_reply(report, COMMAND_READ)?;
    Ok([report[4], report[5], report[6], report[7]])
}

/// Checks that `report` says the keyboard accepted `request`.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `report` has the wrong length or report ID,
/// answers another command or carries an error status.
// [0] report id 0x00  [2] command  [3] status
pub fn decode_accepted(request: &[u8; REPORT_LEN], report: &[u8]) -> Result<()> {
    check_reply(report, request[2])
}
/// Checks that `report` is the reply to a `command` that worked.
fn check_reply(report: &[u8], command: u8) -> Result<()> {
    if report.len() != REPORT_LEN {
        return Err(protocol_error(format!(
            "reply has {} bytes instead of {REPORT_LEN}",
            report.len()
        )));
    }
    if report[0] != 0x00 {
        return Err(protocol_error(format!(
            "reply has report ID {:#04x}",
            report[0]
        )));
    }
    if report[2] != command {
        return Err(protocol_error(format!(
            "reply answers command {:#04x}, not {command:#04x}",
            report[2]
        )));
    }
    if report[3] != STATUS_OK {
        return Err(protocol_error(format!(
            "command {command:#04x} failed with status {:#04x}",
            report[3]
        )));
    }
    Ok(())
}

/// Returns the polling rate in the value of [`Property::PollingRate`].
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the value names no known rate.
// [0..4] 1 = 125 Hz up to 7 = 8000 Hz (little endian)
pub fn decode_polling_rate(value: [u8; 4]) -> Result<PollingRate> {
    let number = u32::from_le_bytes(value);
    usize::try_from(number)
        .ok()
        .and_then(|number| number.checked_sub(1))
        .and_then(|index| PollingRate::ALL.get(index))
        .copied()
        .ok_or_else(|| protocol_error(format!("unknown polling rate {number}")))
}

/// Returns the brightness in the value of [`Property::Brightness`], rounded
/// to whole percent.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the value is above full brightness.
// [0..4] 0 to 1000 (little endian)
pub fn decode_brightness(value: [u8; 4]) -> Result<Brightness> {
    let steps = u32::from_le_bytes(value);
    let per_percent = u32::from(STEPS_PER_PERCENT);
    if steps > u32::from(Brightness::MAX) * per_percent {
        return Err(protocol_error(format!("unknown brightness {steps}")));
    }
    u8::try_from((steps + per_percent / 2) / per_percent)
        .ok()
        .and_then(|percent| Brightness::new(percent).ok())
        .ok_or_else(|| protocol_error(format!("unknown brightness {steps}")))
}

/// Returns who has the control in the value of [`Property::Controller`].
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the number is not a known one.
// [0..4] 1 the keyboard, 2 the computer (little endian)
pub fn decode_controller(value: [u8; 4]) -> Result<Controller> {
    match u32::from_le_bytes(value) {
        1 => Ok(Controller::Keyboard),
        2 => Ok(Controller::Computer),
        number => Err(protocol_error(format!("unknown controller {number}"))),
    }
}

/// Returns the version in the value of [`Property::FirmwareVersion`].
// [0] major  [1] minor  [2..4] patch (little endian)
#[must_use]
pub const fn decode_firmware_version(value: [u8; 4]) -> FirmwareVersion {
    let [major, minor, patch_low, patch_high] = value;
    FirmwareVersion {
        major,
        minor,
        patch: u16::from_le_bytes([patch_low, patch_high]),
    }
}

/// Returns a protocol error with `message`.
const fn protocol_error(message: String) -> Error {
    Error::Protocol { message }
}

#[cfg(test)]
mod tests {
    use super::*;

    // capture: docs/protocols/captures/corsair-k100-rgb.md, Start and end of
    // computer control
    const FIRMWARE_REPLY: [u8; 8] = [0x00, 0x00, 0x02, 0x00, 0x00, 0x20, 0x06, 0x01];
    const RATE_REPLY: [u8; 8] = [0x00, 0x00, 0x02, 0x00, 0x07, 0x00, 0x00, 0x00];
    const UNSUPPORTED_REPLY: [u8; 8] = [0x00, 0x00, 0x02, 0x05, 0x2D, 0x3E, 0x01, 0x00];

    /// Returns a whole report that starts with `bytes`.
    fn report(bytes: [u8; 8]) -> [u8; REPORT_LEN] {
        let mut report = [0; REPORT_LEN];
        report[..8].copy_from_slice(&bytes);
        report
    }

    #[test]
    fn encode_read_property_names_target_command_and_property() {
        let rate = encode_read_property(Property::PollingRate);
        let firmware = encode_read_property(Property::FirmwareVersion);

        assert_eq!(rate[..4], [0x00, 0x08, 0x02, 0x01]);
        assert_eq!(firmware[..4], [0x00, 0x08, 0x02, 0x13]);
        assert!(rate[4..].iter().all(|&byte| byte == 0));
        assert!(firmware[4..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn encode_keep_alive_matches_capture() {
        // capture: docs/protocols/captures/corsair-k100-rgb.md, Keep alive
        let report = encode_keep_alive();

        assert_eq!(report[..3], [0x00, 0x08, 0x12]);
        assert!(report[3..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn decode_property_returns_value_bytes() {
        let value = decode_property(&report(FIRMWARE_REPLY)).unwrap();

        assert_eq!(value, [0x00, 0x20, 0x06, 0x01]);
    }

    #[test]
    fn decode_property_with_wrong_length_is_rejected() {
        for report in [&[][..], &[0; 65][..], &[0; REPORT_LEN + 1][..]] {
            let result = decode_property(report);

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn decode_property_that_the_keyboard_lacks_is_rejected() {
        let result = decode_property(&report(UNSUPPORTED_REPLY));

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn decode_property_with_other_id_command_or_status_is_rejected() {
        for (offset, byte) in [(0, 0x01), (2, 0x01), (2, 0x12), (3, 0x01), (3, 0x05)] {
            let mut report = report(RATE_REPLY);
            report[offset] = byte;

            let result = decode_property(&report);

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn decode_polling_rate_reads_captured_reply() {
        let value = decode_property(&report(RATE_REPLY)).unwrap();

        assert_eq!(decode_polling_rate(value).unwrap().as_hz(), 8000);
    }

    #[test]
    fn decode_polling_rate_maps_every_known_number() {
        for (number, hz) in [
            (1, 125),
            (2, 250),
            (3, 500),
            (4, 1000),
            (5, 2000),
            (6, 4000),
            (7, 8000),
        ] {
            let rate = decode_polling_rate([number, 0, 0, 0]).unwrap();

            assert_eq!(rate.as_hz(), hz);
        }
    }

    #[test]
    fn decode_polling_rate_with_unknown_number_is_rejected() {
        for value in [[0, 0, 0, 0], [8, 0, 0, 0], [4, 1, 0, 0], [0xFF; 4]] {
            let result = decode_polling_rate(value);

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn every_polling_rate_is_read_back_as_it_was_set() {
        for rate in PollingRate::ALL {
            let request = encode_set_polling_rate(rate).unwrap();

            let value = [request[5], request[6], 0, 0];

            assert_eq!(decode_polling_rate(value).unwrap(), rate);
        }
    }

    #[test]
    fn decode_controller_unknown_number_is_rejected() {
        let result = decode_controller([3, 0, 0, 0]);

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn decode_brightness_rounds_to_whole_percent() {
        for (steps, percent) in [
            (0_u32, 0),
            (4, 0),
            (5, 1),
            (920, 92),
            (996, 100),
            (1000, 100),
        ] {
            let brightness = decode_brightness(steps.to_le_bytes()).unwrap();

            assert_eq!(brightness.get(), percent);
        }
    }

    #[test]
    fn decode_brightness_above_full_is_rejected() {
        for steps in [1001_u32, u32::MAX] {
            let result = decode_brightness(steps.to_le_bytes());

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn decode_accepted_takes_only_a_good_reply_to_the_request() {
        let request = encode_set_controller(Controller::Computer);
        let mut accepted = [0; REPORT_LEN];
        accepted[2] = 0x01;
        let mut failed = accepted;
        failed[3] = 0x03;

        assert!(decode_accepted(&request, &accepted).is_ok());
        assert!(decode_accepted(&request, &failed).is_err());
        assert!(decode_accepted(&request, &report(RATE_REPLY)).is_err());
    }

    #[test]
    fn decode_firmware_version_reads_three_parts() {
        let version = decode_firmware_version([0x00, 0x20, 0x06, 0x01]);

        assert_eq!(version.to_string(), "0.32.262");
    }
}
