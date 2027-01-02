//! The drawing of the ALU104 Onionite: where its keys are, and which position each
//! has in its tables.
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
    KeyboardPart::key(0xE0, "Ctrl", 0, BOTTOM, 125, 100).shorter(&["Ctl"]),
    KeyboardPart::key(0xE3, "Win", 125, BOTTOM, 125, 100),
    KeyboardPart::key(0xE2, "Alt", 250, BOTTOM, 125, 100),
    KeyboardPart::key(0x2C, "Space", 375, BOTTOM, 625, 100).shorter(&["Spc"]),
    KeyboardPart::key(0xE6, "Alt", 1000, BOTTOM, 125, 100),
    // It has no usage either.
    KeyboardPart {
        kind: PartKind::Fixed,
        ..KeyboardPart::key(0xF0, "Fn", 1125, BOTTOM, 125, 100)
    },
    // Where "Menu" does not fit, the sign that many keyboards have on this key.
    KeyboardPart::key(0x65, "Menu", 1250, BOTTOM, 125, 100).shorter(&["≡"]),
    KeyboardPart::key(0xE4, "Ctrl", 1375, BOTTOM, 125, 100).shorter(&["Ctl"]),
];

/// What stands in [`PARTS_BY_POSITION`] for a position without a key of this
/// keyboard. No key has this usage.
const NO_PART: u8 = 0x00;
/// The number of the part at each position of the tables of keys and of key colors
/// (sonix.md, "Key positions"), ten in a row. No key is behind the last one.
const PARTS_BY_POSITION: [u8; 111] = [
    0x29, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, //
    0x43, 0x44, 0x45, 0xF4, 0xF3, 0xF2, 0x35, 0x1E, 0x1F, 0x20, //
    0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x53, //
    0x54, 0x55, 0x2B, 0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, //
    0x0C, 0x12, 0x13, 0x2F, 0x30, 0x5F, 0x60, 0x61, 0x39, 0x04, //
    0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, //
    0x31, 0x5C, 0x5D, 0x5E, 0xE1, 0x1D, 0x1B, 0x06, 0x19, 0x05, //
    0x11, 0x10, 0x36, 0x37, 0x38, 0xE5, 0x28, 0x59, 0x5A, 0x5B, //
    0xE0, 0xE3, 0xE2, 0x2C, 0xE6, 0xF0, 0x65, 0xE4, 0x50, 0x51, //
    0x52, 0x4F, 0x2A, 0x62, 0x63, 0x58, 0xF1, NO_PART, NO_PART, 0x46, //
    0x47, NO_PART, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x56, //
    0x57,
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
    unlit: &[],
    is_unlit_tried: true,
    screen: None,
    macro_keys: &[],
    wheel_button: None,
    lock_button: None,
    profile_button: None,
    has_wheel: false,
};

/// Returns the part at `position` of the tables of keys and of key colors, or `None`
/// if this keyboard has no key there.
pub(crate) fn part_at(position: u8) -> Option<PartId> {
    let id = PARTS_BY_POSITION.get(usize::from(position)).copied()?;
    (id != NO_PART).then_some(PartId(id))
}

/// Tells whether the keyboard has `part`.
pub(crate) fn has_part(part: PartId) -> bool {
    ALU104_LAYOUT.parts().any(|it| it.id == part)
}

/// Tells whether the number of `part` is the usage of a key on this keyboard, so that a
/// record can name it: that of a pair, or that of another key which types it. Fn and the
/// keys above the number pad have none.
pub(crate) fn has_usage(part: PartId) -> bool {
    let is_key = |it: &KeyboardPart| it.id == part && it.kind == PartKind::Key;
    let is_above_numbers = ABOVE_NUMBERS.iter().any(|it| it.id == part);
    !is_above_numbers && ALU104_LAYOUT.parts().any(is_key)
}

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
    fn every_part_of_alu104_has_exactly_one_position() {
        let mut parts: Vec<_> = ALU104_LAYOUT.parts().map(|part| part.id).collect();
        let mut placed: Vec<_> = (0..=u8::MAX).filter_map(part_at).collect();
        parts.sort_unstable();
        placed.sort_unstable();

        assert_eq!(placed, parts);
    }

    #[test]
    fn part_at_matches_capture() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Positions of
        // the keys, receiver; Keys; Keys with Fn; and Writing tables, receiver
        for (position, id) in [
            (0, Some(0x29)),
            (13, Some(0xF4)),
            (14, Some(0xF3)),
            (15, Some(0xF2)),
            (34, Some(0x1A)),
            (49, Some(0x04)),
            (50, Some(0x16)),
            (51, Some(0x07)),
            (66, Some(0x1B)),
            (69, Some(0x05)),
            (83, Some(0x2C)),
            (85, Some(0xF0)),
            (89, Some(0x51)),
            (90, Some(0x52)),
            (96, Some(0xF1)),
            (97, None),
            (101, None),
            (102, Some(0x48)),
            (106, Some(0x4C)),
            (110, Some(0x57)),
            (111, None),
            (127, None),
        ] {
            assert_eq!(part_at(position), id.map(PartId), "position {position}");
        }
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
