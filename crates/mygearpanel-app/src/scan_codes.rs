//! Which key of the keyboard a part of a drawing is, for Windows.
//!
//! One table for every keyboard. It knows places and not letters, so it is right with
//! every language of Windows.

use mygearpanel_core::{KeyWork, KeyboardPart, MediaKey, Modifiers, PartKind, PartLabel, PartName};
use mygearpanel_ui::ScanCode;

/// Returns the scan code of the key `part` of a drawing; `None` for what Windows does not
/// hear of, such as Fn, a G key or a wheel.
// Source: Microsoft, "Keyboard Input Overview", scan codes.
#[must_use]
pub(crate) const fn scan_code_of(part: &KeyboardPart) -> Option<ScanCode> {
    if !matches!(part.kind, PartKind::Key) {
        return None;
    }
    match part.label {
        // These have no common numbers.
        PartLabel::Named(name) => media_key(name),
        PartLabel::Printed(_) => typing_key(part.id.0),
    }
}

/// Returns the scan code that Windows gets from a key with this `work`; `None` for what is not
/// one single key. The keys from F13 on, which no drawing has, are left out.
pub(crate) fn scan_code_of_work(work: KeyWork) -> Option<ScanCode> {
    match work {
        KeyWork::Press {
            modifiers: Modifiers::NONE,
            key,
        } => match key.0 {
            // In between `typing_key` has numbers of its own.
            ..=101 | 0xE0.. => typing_key(key.0),
            _ => None,
        },
        KeyWork::Media(key) => media_key(match key {
            MediaKey::VolumeDown => PartName::VolumeDown,
            MediaKey::VolumeUp => PartName::VolumeUp,
            MediaKey::Mute => PartName::Mute,
            MediaKey::PreviousTrack => PartName::Previous,
            MediaKey::PlayPause => PartName::Play,
            MediaKey::NextTrack => PartName::Next,
            MediaKey::Calculator => PartName::Calculator,
        }),
        _ => None,
    }
}

/// Returns every scan code that Windows gets from a key with this `work`, those of held keys
/// such as Ctrl too. Of a macro none is known.
pub(crate) fn scan_codes_of_work(work: KeyWork) -> impl Iterator<Item = ScanCode> {
    /// Ctrl, Shift, Alt and Win on the left.
    const HELD: [(Modifiers, u8); 4] = [
        (Modifiers::CTRL, 0xE0),
        (Modifiers::SHIFT, 0xE1),
        (Modifiers::ALT, 0xE2),
        (Modifiers::WIN, 0xE3),
    ];
    let (modifiers, alone) = match work {
        KeyWork::Press { modifiers, key } => {
            let none = Modifiers::NONE;
            (
                modifiers,
                KeyWork::Press {
                    modifiers: none,
                    key,
                },
            )
        }
        work => (Modifiers::NONE, work),
    };
    let held = HELD.into_iter().filter(move |(it, _)| modifiers.has(*it));
    held.filter_map(|(_, number)| typing_key(number))
        .chain(scan_code_of_work(alone))
}

/// Returns the way that the volume roller turned by one step if Windows gets this `key` from it:
/// positive for louder.
pub(crate) fn roller_steps(key: ScanCode) -> Option<i32> {
    let is = |name| media_key(name) == Some(key);
    if is(PartName::VolumeUp) {
        Some(1)
    } else if is(PartName::VolumeDown) {
        Some(-1)
    } else {
        None
    }
}

const fn media_key(name: PartName) -> Option<ScanCode> {
    let code = match name {
        PartName::Previous => 0x10,
        PartName::Next => 0x19,
        PartName::Mute => 0x20,
        PartName::Calculator => 0x21,
        PartName::Play => 0x22,
        PartName::Stop => 0x24,
        PartName::VolumeDown => 0x2E,
        PartName::VolumeUp => 0x30,
        PartName::Profile
        | PartName::Wheel
        | PartName::WheelRing
        | PartName::Lock
        | PartName::Logo
        // It sends two keys, not one.
        | PartName::VolumeRoller => return None,
    };
    Some(ScanCode::extended(code))
}

/// Returns the scan code of the key with this `number`: that of the USB HID usage table,
/// where some keyboards have the modifiers from 105 on.
const fn typing_key(number: u8) -> Option<ScanCode> {
    /// The keys from A (4) to F12 (69), in the order of the usage table.
    const FROM_A_TO_F12: [u8; 66] = [
        // A to Z.
        0x1E, 0x30, 0x2E, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, //
        0x31, 0x18, 0x19, 0x10, 0x13, 0x1F, 0x14, 0x16, 0x2F, 0x11, 0x2D, 0x15, 0x2C, //
        // 1 to 9 and 0.
        0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, //
        // Enter, Esc, Backspace, Tab, Space.
        0x1C, 0x01, 0x0E, 0x0F, 0x39, //
        // - = [ ] \, the key beside Enter in Europe, ; ' ` , . /
        0x0C, 0x0D, 0x1A, 0x1B, 0x2B, 0x2B, 0x27, 0x28, 0x29, 0x33, 0x34, 0x35, //
        // Caps Lock, F1 to F12.
        0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0x58,
    ];
    /// 1 to 9 on the number pad (89 to 97), then its 0 and its point.
    const NUMBER_PAD: [u8; 11] = [
        0x4F, 0x50, 0x51, 0x4B, 0x4C, 0x4D, 0x47, 0x48, 0x49, 0x52, 0x53,
    ];
    let code = match number {
        4..=69 => FROM_A_TO_F12[number as usize - 4],
        // Scroll Lock, Pause.
        71 => 0x46,
        72 => 0x45,
        // * - + of the number pad.
        85 => 0x37,
        86 => 0x4A,
        87 => 0x4E,
        89..=99 => NUMBER_PAD[number as usize - 89],
        // The key beside the left Shift in Europe.
        100 => 0x56,
        // Ctrl, Shift, Alt on the left, Shift on the right.
        105 | 0xE0 => 0x1D,
        106 | 0xE1 => 0x2A,
        107 | 0xE2 => 0x38,
        110 | 0xE5 => 0x36,
        _ => return extended_key(number),
    };
    Some(ScanCode::new(code))
}

/// Returns the scan code of a key with a prefix, like [`typing_key`].
const fn extended_key(number: u8) -> Option<ScanCode> {
    let code = match number {
        // Print Screen.
        70 => 0x37,
        // Insert, Home, Page Up, Delete, End, Page Down.
        73 => 0x52,
        74 => 0x47,
        75 => 0x49,
        76 => 0x53,
        77 => 0x4F,
        78 => 0x51,
        // Right, left, down, up.
        79 => 0x4D,
        80 => 0x4B,
        81 => 0x50,
        82 => 0x48,
        // Num Lock, / and Enter of the number pad.
        83 => 0x45,
        84 => 0x35,
        88 => 0x1C,
        // The menu key.
        101 => 0x5D,
        // Win on the left, then Ctrl, Alt and Win on the right.
        108 | 0xE3 => 0x5B,
        109 | 0xE4 => 0x1D,
        111 | 0xE6 => 0x38,
        0xE7 => 0x5C,
        _ => return None,
    };
    Some(ScanCode::extended(code))
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::KeyboardLayout;
    use mygearpanel_devices::{ALU104_LAYOUT, APEX_PRO_LAYOUT, K100_LAYOUT};

    use super::*;

    const LAYOUTS: [&KeyboardLayout; 3] = [&K100_LAYOUT, &ALU104_LAYOUT, &APEX_PRO_LAYOUT];

    #[test]
    fn every_key_that_windows_hears_of_has_a_scan_code_of_its_own() {
        for layout in LAYOUTS {
            let mut codes = Vec::new();
            for part in layout.parts().chain(layout.unlit) {
                let is_named = |names: &[PartName]| {
                    names
                        .iter()
                        .any(|&name| part.label == PartLabel::Named(name))
                };
                let is_heard = part.kind == PartKind::Key
                    && !layout.is_silent(part.id)
                    && !is_named(&[PartName::Profile, PartName::Lock, PartName::Wheel]);
                let code = scan_code_of(part);

                assert_eq!(code.is_some(), is_heard, "{part:?}");
                if let Some(code) = code {
                    assert!(!codes.contains(&code), "{part:?}");
                    codes.push(code);
                }
            }
            assert!(codes.len() >= 103, "{}", codes.len());
        }
    }

    /// Returns the scan codes of the keys of `layout` with `label`, from the left.
    fn codes(layout: &KeyboardLayout, label: &str) -> Vec<ScanCode> {
        let parts = layout.parts();
        let mut parts: Vec<_> = parts
            .filter(|part| matches!(part.label, PartLabel::Printed(text) if text == label))
            .collect();
        parts.sort_by_key(|part| part.place.x);
        parts.into_iter().filter_map(scan_code_of).collect()
    }

    #[test]
    fn scan_codes_tell_keys_with_the_same_label_apart_on_every_keyboard() {
        let (plain, extended) = (ScanCode::new, ScanCode::extended);
        for layout in LAYOUTS {
            for (label, expected) in [
                ("Ctrl", vec![plain(0x1D), extended(0x1D)]),
                ("Shift", vec![plain(0x2A), plain(0x36)]),
                ("Alt", vec![plain(0x38), extended(0x38)]),
                ("Enter", vec![plain(0x1C)]),
                ("7", vec![plain(0x08), plain(0x47)]),
                ("/", vec![plain(0x35), extended(0x35)]),
                ("-", vec![plain(0x0C), plain(0x4A)]),
                ("Home", vec![extended(0x47)]),
                ("Num", vec![extended(0x45)]),
                ("Pau", vec![plain(0x45)]),
                ("Q", vec![plain(0x10)]),
                ("M", vec![plain(0x32)]),
                ("F12", vec![plain(0x58)]),
                ("Space", vec![plain(0x39)]),
            ] {
                let codes = codes(layout, label);
                // The label of the Enter key of the number pad differs.
                assert!(codes.starts_with(&expected), "{label}");
            }
        }
    }
}
