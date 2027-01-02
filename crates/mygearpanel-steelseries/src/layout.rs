//! The drawing of the Apex Pro: where its keys and its small screen are.
//!
//! Where the places come from is written down in
//! `docs/protocols/steelseries.md`, "Layout of the Apex Pro". They are our own
//! drawing of the US keyboard, not measured: a letter key is 100 wide.

use mygearpanel_core::{
    FullSizeKeys, KeyboardLayout, KeyboardPart, PartId, PartKind, PartName, Place,
};

/// The keys that this keyboard has like any other. The keys are at the edge of
/// the drawing, because nothing is around them.
const KEYS: FullSizeKeys = FullSizeKeys {
    letters: 0,
    arrows: 1525,
    numbers: 1850,
    function: 20,
    digits: 145,
};

const WIDTH: u16 = KEYS.numbers + 400;
const HEIGHT: u16 = KEYS.bottom() + 100;

/// The screen above the left half of the number pad.
const OLED: Place = Place {
    x: KEYS.numbers,
    y: KEYS.function,
    width: 205,
    height: 95,
};

/// The volume roller right of the screen. It has no light.
const ROLLER: Place = Place {
    x: OLED.x + OLED.width + 10,
    y: OLED.y,
    width: 110,
    height: 40,
};

/// The media key below the roller. It has a fixed white light, not RGB.
const MEDIA_KEY: Place = Place {
    y: ROLLER.y + ROLLER.height + 5,
    height: 50,
    ..ROLLER
};

const BOTTOM: u16 = KEYS.bottom();
const BOTTOM_LEFT: &[KeyboardPart] = &[
    KeyboardPart::key(0xE0, "Ctrl", 0, BOTTOM, 125, 100).shorter(&["Ctl"]),
    KeyboardPart::key(0xE3, "Win", 125, BOTTOM, 125, 100),
    KeyboardPart::key(0xE2, "Alt", 250, BOTTOM, 125, 100),
    KeyboardPart::key(0x2C, "Space", 375, BOTTOM, 625, 100).shorter(&["Spc"]),
    KeyboardPart::key(0xE6, "Alt", 1000, BOTTOM, 125, 100),
    KeyboardPart::key(0xE7, "Win", 1125, BOTTOM, 125, 100),
    // The SteelSeries key, which has the logo of the maker on it.
    KeyboardPart {
        kind: PartKind::Fixed,
        ..KeyboardPart::key(0xF0, "SS", 1250, BOTTOM, 125, 100)
    },
    KeyboardPart::key(0xE4, "Ctrl", 1375, BOTTOM, 125, 100).shorter(&["Ctl"]),
];

/// The original full-size Apex Pro.
pub const APEX_PRO_LAYOUT: KeyboardLayout = KeyboardLayout {
    size: (WIDTH, HEIGHT),
    rows: &[
        &KEYS.function_row(),
        &KEYS.digit_row(),
        &KEYS.upper_row(),
        &KEYS.home_row(),
        &KEYS.lower_row([PartId(0xE1), PartId(0xE5)]),
        BOTTOM_LEFT,
        &KEYS.bottom_right(),
    ],
    // The numbers are our own: the keyboard tells none for these two.
    unlit: &[
        KeyboardPart::unlit(0xF1, PartKind::Roller, PartName::VolumeRoller, ROLLER),
        KeyboardPart::unlit(0xFB, PartKind::Key, PartName::Play, MEDIA_KEY),
    ],
    is_unlit_tried: false,
    screen: Some(OLED),
    macro_keys: &[],
    wheel_button: None,
    lock_button: None,
    profile_button: None,
    has_wheel: false,
};

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use mygearpanel_core::PartLabel;

    use super::*;
    use crate::models::MODELS;

    #[test]
    fn apex_pro_has_104_keys_that_all_get_the_color() {
        let ids: BTreeSet<u8> = APEX_PRO_LAYOUT.parts().map(|part| part.id.0).collect();
        let is_lit = |id: u8| {
            let mut ranges = MODELS[0].lighting_key_ranges.iter();
            ranges.any(|range| (range.first..=range.last).contains(&id))
        };

        assert_eq!(APEX_PRO_LAYOUT.parts().count(), 104);
        assert_eq!(ids.len(), 104);
        assert!(ids.iter().all(|&id| is_lit(id)));
    }

    #[test]
    fn apex_pro_parts_do_not_overlap_and_lie_on_the_drawing() {
        let parts = APEX_PRO_LAYOUT.parts().chain(APEX_PRO_LAYOUT.unlit);
        let parts: Vec<_> = parts.collect();

        for (index, part) in parts.iter().enumerate() {
            let (place, id) = (part.place, part.id);
            let is_inside = place.x + place.width <= WIDTH && place.y + place.height <= HEIGHT;
            assert!(is_inside, "{id:?}");
            for other in &parts[index + 1..] {
                assert!(!place.overlaps(other.place), "{id:?} and {:?}", other.id);
            }
            assert!(!place.overlaps(OLED), "{id:?} and the screen");
        }
    }

    #[test]
    fn apex_pro_has_a_roller_and_a_media_key_without_a_light() {
        let parts: Vec<_> = APEX_PRO_LAYOUT
            .unlit
            .iter()
            .map(|part| (part.id.0, part.lights, part.kind, part.label, part.place))
            .collect();
        let named = PartLabel::Named;

        assert_eq!(
            parts,
            [
                (
                    0xF1,
                    0,
                    PartKind::Roller,
                    named(PartName::VolumeRoller),
                    ROLLER
                ),
                (0xFB, 0, PartKind::Key, named(PartName::Play), MEDIA_KEY),
            ]
        );
        let mut lit = APEX_PRO_LAYOUT.parts();
        assert!(lit.all(|part| part.id != PartId(0xF1) && part.id != PartId(0xFB)));
    }
}
