//! Which keys the keyboard types itself while the computer controls it.
//!
//! Pure functions, no I/O. The byte layouts and their sources are in
//! `docs/protocols/corsair.md`, "Keys the keyboard types itself".

use mygearpanel_core::PartId;

use crate::protocol::{COMMAND_WRITE_DATA, REPORT_LEN, TARGET_KEYBOARD, encode_close, encode_open};

/// Number the driver gives the open resource of the keys.
const KEYS_HANDLE: u8 = 0x02;
/// The resource of the keys.
const KEYS_RESOURCE: u8 = 0x02;
/// How many keys the data has, one byte each.
const KEY_COUNT: u8 = 138;
/// Where the keys start in a report.
const KEYS_AT: usize = 8;

/// Builds the request that opens the keys for writing.
#[must_use]
pub fn encode_open_keys() -> [u8; REPORT_LEN] {
    encode_open(KEYS_HANDLE, KEYS_RESOURCE)
}

/// Builds the request that closes the keys again.
#[must_use]
pub fn encode_close_keys() -> [u8; REPORT_LEN] {
    encode_close(KEYS_HANDLE)
}

/// Builds the request that lets the keyboard type every key itself except
/// `taken`.
// [0] report id 0x00  [1] target 0x08  [2] command 0x06  [3] handle
// [4..8] data length (little endian)  [8..] 1 types itself, 0 event only
#[must_use]
pub fn encode_taken_keys(taken: &[PartId]) -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[1] = TARGET_KEYBOARD;
    report[2] = COMMAND_WRITE_DATA;
    report[3] = KEYS_HANDLE;
    report[4] = KEY_COUNT;
    for (key, byte) in (0..KEY_COUNT).zip(&mut report[KEYS_AT..]) {
        *byte = u8::from(!taken.contains(&PartId(key)));
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    // capture: docs/protocols/captures/corsair-k100-rgb.md, Keys the keyboard
    // types itself
    #[test]
    fn encode_taken_keys_without_any_matches_the_capture() {
        let report = encode_taken_keys(&[]);

        assert_eq!(
            report[..12],
            [0x00, 0x08, 0x06, 0x02, 0x8A, 0x00, 0x00, 0x00, 1, 1, 1, 1]
        );
        assert_eq!(report[8..146], [1; 138]);
        assert!(report[146..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn encode_taken_keys_silences_only_these() {
        // Caps Lock.
        let report = encode_taken_keys(&[PartId(57)]);

        let silent: Vec<usize> = (0..138).filter(|key| report[8 + key] == 0).collect();
        assert_eq!(silent, [57]);
    }
}
