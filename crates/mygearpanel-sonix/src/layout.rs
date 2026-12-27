//! The drawing of the ALU104 Onionite: where its keys are.
//!
//! Where the places come from is written down in `docs/protocols/sonix.md`,
//! "Layout of the ALU104 Onionite". They are our own drawing of the US
//! keyboard, not measured: a letter key is 100 wide.

use mygearpanel_core::{
    FullSizeKeys, KeyboardLayout, KeyboardPart, PartId, PartKind, PartLabel, PartName,
};

/// The keys that this keyboard has like any other. The keys are at the edge of
/// the drawing, because nothing is around them.
const KEYS: FullSizeKeys = FullSizeKeys {
    letters: 0,
    arrows: 1550,
    numbers: 1900,
    function: 0,
    digits: 125,
};

const WIDTH: u16 = KEYS.numbers + 400;
const HEIGHT: u16 = KEYS.bottom() + 100;

/// The keys above the number pad. They send media keys, which have no numbers on
/// the keyboard page, so these numbers are our own.
const ABOVE_NUMBERS: &[KeyboardPart] = &[
    named(0xF1, PartName::Calculator, KEYS.numbers),
    named(0xF2, PartName::Mute, KEYS.numbers + 100),
    named(0xF3, PartName::VolumeDown, KEYS.numbers + 200),
    named(0xF4, PartName::VolumeUp, KEYS.numbers + 300),
];

const BOTTOM: u16 = KEYS.bottom();
const BOTTOM_LEFT: &[KeyboardPart] = &[
    KeyboardPart::key(0xE0, "Ctrl", 0, BOTTOM, 125, 100),
    KeyboardPart::key(0xE3, "Win", 125, BOTTOM, 125, 100),
    KeyboardPart::key(0xE2, "Alt", 250, BOTTOM, 125, 100),
    KeyboardPart::key(0x2C, "Space", 375, BOTTOM, 625, 100),
    KeyboardPart::key(0xE6, "Alt", 1000, BOTTOM, 125, 100),
    // It has no usage either.
    KeyboardPart {
        kind: PartKind::Fixed,
        ..KeyboardPart::key(0xF0, "Fn", 1125, BOTTOM, 125, 100)
    },
    KeyboardPart::key(0x65, "Menu", 1250, BOTTOM, 125, 100),
    KeyboardPart::key(0xE4, "Ctrl", 1375, BOTTOM, 125, 100),
];

/// The full-size ALU104 Onionite.
pub const ALU104_LAYOUT: KeyboardLayout = KeyboardLayout {
    size: (WIDTH, HEIGHT),
    rows: &[
        &KEYS.function_row(),
        ABOVE_NUMBERS,
        &KEYS.digit_row(),
        &KEYS.upper_row(),
        &KEYS.home_row(),
        &KEYS.lower_row([PartId(0xE1), PartId(0xE5)]),
        BOTTOM_LEFT,
        &KEYS.bottom_right(),
    ],
    scenery: &[],
    screen: None,
    macro_keys: &[],
    wheel_button: None,
    lock_button: None,
    profile_button: None,
    has_wheel: false,
};

/// Returns a key above the number pad, which has a sign on it instead of letters.
const fn named(id: u8, name: PartName, x: u16) -> KeyboardPart {
    KeyboardPart {
        label: PartLabel::Named(name),
        ..KeyboardPart::key(id, "", x, KEYS.function, 100, 100)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::ops::Range;

    use super::*;

    #[test]
    fn alu104_has_108_parts_with_different_numbers() {
        let ids: BTreeSet<_> = ALU104_LAYOUT.parts().map(|part| part.id).collect();

        // The 104 keys of a US keyboard and the four above the number pad.
        assert_eq!(ALU104_LAYOUT.parts().count(), 108);
        assert_eq!(ids.len(), 108);
    }

    #[test]
    fn alu104_parts_do_not_overlap_and_lie_on_the_drawing() {
        let parts: Vec<_> = ALU104_LAYOUT.parts().collect();

        for (index, part) in parts.iter().enumerate() {
            let (place, id) = (part.place, part.id);
            let is_inside = place.x + place.width <= WIDTH && place.y + place.height <= HEIGHT;
            assert!(is_inside, "{id:?}");
            for other in &parts[index + 1..] {
                assert!(!place.overlaps(other.place), "{id:?} and {:?}", other.id);
            }
        }
    }

    #[test]
    fn alu104_has_no_gap_among_the_letters_and_the_numbers() {
        // Only the row with Esc has gaps among the letters.
        let width_at = |y: u16, columns: Range<u16>| -> u16 {
            ALU104_LAYOUT
                .parts()
                .filter(|part| {
                    let (top, height) = (part.place.y, part.place.height);
                    columns.contains(&part.place.x) && (top..top + height).contains(&y)
                })
                .map(|part| part.place.width)
                .sum()
        };

        for y in [125, 225, 325, 425, 525] {
            assert_eq!(width_at(y, 0..1500), 1500, "row at {y}");
        }
        for y in [0, 125, 225, 325, 425, 525] {
            assert_eq!(width_at(y, 1900..2300), 400, "row at {y}");
        }
    }

    #[test]
    fn alu104_has_the_calculator_and_the_volume_above_the_number_pad() {
        let mut above: Vec<_> = ALU104_LAYOUT
            .parts()
            .filter(|part| part.place.x >= KEYS.numbers && part.place.y == 0)
            .collect();
        above.sort_by_key(|part| part.place.x);

        let labels: Vec<_> = above.iter().map(|part| part.label).collect();

        assert_eq!(
            labels,
            [
                PartLabel::Named(PartName::Calculator),
                PartLabel::Named(PartName::Mute),
                PartLabel::Named(PartName::VolumeDown),
                PartLabel::Named(PartName::VolumeUp),
            ]
        );
    }
}
