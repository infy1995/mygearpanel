//! Events of the keyboard while the computer controls it: the G keys and the
//! control wheel.
//!
//! Pure functions, no I/O. The byte layouts and their sources are in
//! `docs/protocols/corsair.md`. The reports contain every key the user
//! presses. Only the [`BUTTONS`] and the keys asked for leave this module, so
//! no key that types can end up in a log.

use mygearpanel_core::PartId;

use crate::protocol::REPORT_LEN;

/// Length of a report of the events collection, with the report ID.
pub const EVENT_LEN: usize = 65;

/// Report with the keys that are down.
const KEYS: u8 = 0x02;
/// Report of the control wheel.
const WHEEL: u8 = 0x05;
/// Where the bits of the keys start in a report.
const KEYS_AT: usize = 3;

// The two collections must never be mixed up.
const _: () = assert!(EVENT_LEN != REPORT_LEN);

/// The buttons that type nothing by themselves: shortcut lock, Fn, profile, G1
/// to G6 and the middle of the wheel. They are always reported.
pub const BUTTONS: [PartId; 10] = [
    PartId(114),
    PartId(122),
    PartId(128),
    PartId(131),
    PartId(132),
    PartId(133),
    PartId(134),
    PartId(135),
    PartId(136),
    PartId(137),
];

/// What a report of the events collection says.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub enum KeyboardEvent {
    /// These of the [`BUTTONS`] and the keys asked for are down now, and no
    /// others of them.
    Down(Vec<PartId>),
    /// The control wheel turned by this many steps; positive is clockwise.
    Wheel(i32),
}
/// Returns what `report` says, or `None` if it is of no use to MyGearPanel.
/// Of the keys that type only those in `keys` are told.
// [0] report id 0x00  [2] 0x02 keys, 0x05 wheel
// keys: [3..] one bit per key  wheel: [5..9] signed steps (little endian)
#[must_use]
pub fn decode_event(report: &[u8], keys: &[PartId]) -> Option<KeyboardEvent> {
    let report: &[u8; EVENT_LEN] = report.try_into().ok()?;
    if report[0] != 0x00 {
        return None;
    }
    match report[2] {
        KEYS => {
            let is_down = |part: &PartId| {
                let bit = usize::from(part.0);
                report[KEYS_AT + bit / 8] & (1 << (bit % 8)) != 0
            };
            Some(KeyboardEvent::Down(
                BUTTONS
                    .iter()
                    .chain(keys)
                    .copied()
                    .filter(is_down)
                    .collect(),
            ))
        }
        WHEEL => {
            let steps = i32::from_le_bytes([report[5], report[6], report[7], report[8]]);
            Some(KeyboardEvent::Wheel(steps))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns a whole report that starts with `bytes`.
    fn report(bytes: &[u8]) -> [u8; EVENT_LEN] {
        let mut report = [0; EVENT_LEN];
        report[..bytes.len()].copy_from_slice(bytes);
        report
    }

    #[test]
    fn decode_event_names_the_g_keys_that_are_down() {
        // capture: docs/protocols/captures/corsair-k100-rgb.md, Events
        let first = [
            0x00, 0x00, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x08,
        ];
        let last = [
            0x00, 0x00, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x01,
        ];
        let none = [0x00, 0x00, 0x02];

        let down = |bytes: &[u8]| decode_event(&report(bytes), &[]);
        assert_eq!(down(&first), Some(KeyboardEvent::Down(vec![PartId(131)])));
        assert_eq!(down(&last), Some(KeyboardEvent::Down(vec![PartId(136)])));
        assert_eq!(down(&none), Some(KeyboardEvent::Down(Vec::new())));
    }

    #[test]
    fn decode_event_names_the_shortcut_lock() {
        // capture: docs/protocols/captures/corsair-k100-rgb.md, Shortcut lock
        let lock = [
            0x00, 0x00, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x04,
        ];

        assert_eq!(
            decode_event(&report(&lock), &[]),
            Some(KeyboardEvent::Down(vec![PartId(114)]))
        );
    }

    #[test]
    fn decode_event_keeps_typed_keys_to_itself() {
        let mut typed = report(&[0x00, 0x00, 0x02]);
        // Every key up to Fn except the shortcut lock.
        for bit in (4..=121).filter(|&bit| bit != 114) {
            typed[KEYS_AT + bit / 8] |= 1 << (bit % 8);
        }

        assert_eq!(
            decode_event(&typed, &[]),
            Some(KeyboardEvent::Down(Vec::new()))
        );
    }

    #[test]
    fn decode_event_reads_the_steps_of_the_wheel() {
        // capture: docs/protocols/captures/corsair-k100-rgb.md, Events
        let forward = [0x00, 0x00, 0x05, 0x60, 0x00, 0x01];
        let back = [0x00, 0x00, 0x05, 0x60, 0x00, 0xFF, 0xFF, 0xFF, 0xFF];

        assert_eq!(
            decode_event(&report(&forward), &[]),
            Some(KeyboardEvent::Wheel(1))
        );
        assert_eq!(
            decode_event(&report(&back), &[]),
            Some(KeyboardEvent::Wheel(-1))
        );
    }

    #[test]
    fn decode_event_ignores_other_reports() {
        assert_eq!(decode_event(&report(&[0x00, 0x00, 0x01]), &[]), None);
        assert_eq!(decode_event(&[0x00, 0x00, 0x02], &[]), None);
        assert_eq!(decode_event(&[0; REPORT_LEN], &[]), None);
    }
}
