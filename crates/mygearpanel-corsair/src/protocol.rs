//! Reading properties of the keyboard: building requests, parsing replies.
//!
//! Pure functions, no I/O. The byte layouts and their sources are in
//! `docs/protocols/corsair.md`.

use std::fmt;

use mygearpanel_core::{Error, PollingRate, Result};

/// Length of a report of the control collection, with the report ID.
pub const REPORT_LEN: usize = 1025;

/// First byte of every request to the keyboard itself.
const TARGET_KEYBOARD: u8 = 0x08;
/// Command that reads a property.
const COMMAND_READ: u8 = 0x02;
/// Status of a request that worked.
const STATUS_OK: u8 = 0x00;

/// A property MyGearPanel may read.
///
/// The list is closed on purpose: no caller can ask for a property whose
/// effect is not written down in the protocol notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Property {
    /// Report rate of the keyboard.
    PollingRate,
    /// Version of the firmware.
    FirmwareVersion,
}

impl Property {
    /// Returns the number of the property in requests.
    const fn id(self) -> u8 {
        match self {
            Self::PollingRate => 0x01,
            Self::FirmwareVersion => 0x13,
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
    if report[2] != COMMAND_READ {
        return Err(protocol_error(format!(
            "reply answers command {:#04x}, not a read",
            report[2]
        )));
    }
    if report[3] != STATUS_OK {
        return Err(protocol_error(format!(
            "reading failed with status {:#04x}",
            report[3]
        )));
    }
    Ok([report[4], report[5], report[6], report[7]])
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
    fn decode_firmware_version_reads_three_parts() {
        let version = decode_firmware_version([0x00, 0x20, 0x06, 0x01]);

        assert_eq!(version.to_string(), "0.32.262");
    }
}
