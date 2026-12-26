//! The drawing of the K100: where its keys and lights are.
//!
//! Which light is which comes from `docs/protocols/corsair.md`, "Lighting".
//! The places are our own drawing of the US keyboard, not measured: a letter
//! key is 100 wide.

use mygearpanel_core::{
    KeyboardLayout, KeyboardPart, PartId, PartKind, PartLabel, PartName, Place,
};

/// Left end of the letter block, the blocks right of it and the G keys.
const G_KEYS: u16 = 45;
const LETTERS: u16 = 170;
const ARROWS: u16 = 1695;
const NUMBERS: u16 = 2020;

/// The media keys above the number pad are lower than the others.
const MEDIA: Place = Place {
    x: NUMBERS,
    y: FUNCTION + 10,
    width: 100,
    height: 80,
};

/// The volume roller above the number pad. It has no light, and its keys come
/// from the keyboard as they are.
const ROLLER: Place = Place {
    x: NUMBERS + 45,
    y: TOP + 10,
    width: 200,
    height: 80,
};

/// Top of each row of keys.
const TOP: u16 = 45;
const FUNCTION: u16 = 175;
const DIGITS: u16 = 300;
const UPPER: u16 = 400;
const HOME: u16 = 500;
const LOWER: u16 = 600;
const BOTTOM: u16 = 700;

const WIDTH: u16 = 2465;
const HEIGHT: u16 = 800;

/// The ring of the wheel, and the wheel in its hole.
const RING: Place = Place {
    x: LETTERS + 60,
    y: 32,
    width: 140,
    height: 140,
};
const WHEEL: Place = Place {
    x: RING.x + 22,
    y: RING.y + 22,
    width: 96,
    height: 96,
};

/// Thickness of the lights on the edge.
const EDGE: u16 = 30;

const fn part(
    id: u8,
    label: &'static str,
    x: u16,
    y: u16,
    width: u16,
    height: u16,
) -> KeyboardPart {
    KeyboardPart {
        id: PartId(id),
        lights: 1,
        kind: PartKind::Key,
        label: PartLabel::Printed(label),
        place: Place {
            x,
            y,
            width,
            height,
        },
    }
}

/// Returns a key as wide as a letter.
const fn key(id: u8, label: &'static str, x: u16, y: u16) -> KeyboardPart {
    part(id, label, x, y, 100, 100)
}

/// Returns a part of the strip at the top, whose keys have no letters on them.
const fn named(id: u8, name: PartName, x: u16, width: u16) -> KeyboardPart {
    KeyboardPart {
        label: PartLabel::Named(name),
        ..part(id, "", x, TOP, width, 100)
    }
}

/// Returns the media key at `index` from the left.
const fn media(id: u8, name: PartName, index: u16) -> KeyboardPart {
    let place = Place {
        x: MEDIA.x + index * MEDIA.width,
        ..MEDIA
    };
    at(place, named(id, name, 0, 0))
}

/// Returns `part` at `place`.
const fn at(place: Place, part: KeyboardPart) -> KeyboardPart {
    KeyboardPart { place, ..part }
}

/// Returns `part` with `count` lights that always have one color together.
const fn lights(count: u8, part: KeyboardPart) -> KeyboardPart {
    KeyboardPart {
        lights: count,
        kind: PartKind::Light,
        ..part
    }
}

/// Returns `N` lights on the edge from `first` on, side by side or one below
/// the other, between `start` and `end`.
const fn edge<const N: usize>(
    first: u8,
    is_top: bool,
    across: u16,
    start: u16,
    end: u16,
) -> [KeyboardPart; N] {
    let mut parts = [key(first, "", 0, 0); N];
    let length = end - start;
    let mut index = 0;
    let mut id = first;
    let mut from = start;
    let mut number: u16 = 0;
    let mut count: u16 = 0;
    while (count as usize) < N {
        count += 1;
    }
    while index < N {
        number += 1;
        // Rounded from the start each time, so the pieces fill the edge.
        let to = start + length * number / count;
        let light = if is_top {
            part(id, "", from, across, to - from, EDGE)
        } else {
            part(id, "", across, from, EDGE, to - from)
        };
        parts[index] = KeyboardPart {
            kind: PartKind::Edge,
            ..light
        };
        from = to;
        id += 1;
        index += 1;
    }
    parts
}

const TOP_EDGE: [KeyboardPart; 22] = edge(138, true, 0, G_KEYS, NUMBERS + 400);
const LEFT_EDGE: [KeyboardPart; 11] = edge(160, false, 0, EDGE, HEIGHT);
const RIGHT_EDGE: [KeyboardPart; 11] = edge(171, false, WIDTH - EDGE, EDGE, HEIGHT);

const TOP_ROW: &[KeyboardPart] = &[
    named(128, PartName::Profile, RING.x - 115, 100),
    at(WHEEL, named(137, PartName::Wheel, 0, 0)),
    lights(8, at(RING, named(182, PartName::WheelRing, 0, 0))),
    named(114, PartName::Lock, RING.x + RING.width + 15, 100),
    lights(3, named(190, PartName::Logo, LETTERS + 775, 250)),
    named(102, PartName::Mute, ROLLER.x - 120, 100),
];

const FUNCTION_ROW: &[KeyboardPart] = &[
    key(131, "G1", G_KEYS, FUNCTION),
    key(41, "Esc", LETTERS, FUNCTION),
    key(58, "F1", LETTERS + 200, FUNCTION),
    key(59, "F2", LETTERS + 300, FUNCTION),
    key(60, "F3", LETTERS + 400, FUNCTION),
    key(61, "F4", LETTERS + 500, FUNCTION),
    key(62, "F5", LETTERS + 650, FUNCTION),
    key(63, "F6", LETTERS + 750, FUNCTION),
    key(64, "F7", LETTERS + 850, FUNCTION),
    key(65, "F8", LETTERS + 950, FUNCTION),
    key(66, "F9", LETTERS + 1100, FUNCTION),
    key(67, "F10", LETTERS + 1200, FUNCTION),
    key(68, "F11", LETTERS + 1300, FUNCTION),
    key(69, "F12", LETTERS + 1400, FUNCTION),
    key(70, "Prt", ARROWS, FUNCTION),
    key(71, "Scr", ARROWS + 100, FUNCTION),
    key(72, "Pau", ARROWS + 200, FUNCTION),
    media(123, PartName::Stop, 0),
    media(124, PartName::Previous, 1),
    media(125, PartName::Play, 2),
    media(126, PartName::Next, 3),
];

const DIGIT_ROW: &[KeyboardPart] = &[
    key(132, "G2", G_KEYS, DIGITS),
    key(53, "`", LETTERS, DIGITS),
    key(30, "1", LETTERS + 100, DIGITS),
    key(31, "2", LETTERS + 200, DIGITS),
    key(32, "3", LETTERS + 300, DIGITS),
    key(33, "4", LETTERS + 400, DIGITS),
    key(34, "5", LETTERS + 500, DIGITS),
    key(35, "6", LETTERS + 600, DIGITS),
    key(36, "7", LETTERS + 700, DIGITS),
    key(37, "8", LETTERS + 800, DIGITS),
    key(38, "9", LETTERS + 900, DIGITS),
    key(39, "0", LETTERS + 1000, DIGITS),
    key(45, "-", LETTERS + 1100, DIGITS),
    key(46, "=", LETTERS + 1200, DIGITS),
    part(42, "Back", LETTERS + 1300, DIGITS, 200, 100),
    key(73, "Ins", ARROWS, DIGITS),
    key(74, "Home", ARROWS + 100, DIGITS),
    key(75, "PgUp", ARROWS + 200, DIGITS),
    key(83, "Num", NUMBERS, DIGITS),
    key(84, "/", NUMBERS + 100, DIGITS),
    key(85, "*", NUMBERS + 200, DIGITS),
    key(86, "-", NUMBERS + 300, DIGITS),
];

const UPPER_ROW: &[KeyboardPart] = &[
    key(133, "G3", G_KEYS, UPPER),
    part(43, "Tab", LETTERS, UPPER, 150, 100),
    key(20, "Q", LETTERS + 150, UPPER),
    key(26, "W", LETTERS + 250, UPPER),
    key(8, "E", LETTERS + 350, UPPER),
    key(21, "R", LETTERS + 450, UPPER),
    key(23, "T", LETTERS + 550, UPPER),
    key(28, "Y", LETTERS + 650, UPPER),
    key(24, "U", LETTERS + 750, UPPER),
    key(12, "I", LETTERS + 850, UPPER),
    key(18, "O", LETTERS + 950, UPPER),
    key(19, "P", LETTERS + 1050, UPPER),
    key(47, "[", LETTERS + 1150, UPPER),
    key(48, "]", LETTERS + 1250, UPPER),
    part(49, "\\", LETTERS + 1350, UPPER, 150, 100),
    key(76, "Del", ARROWS, UPPER),
    key(77, "End", ARROWS + 100, UPPER),
    key(78, "PgDn", ARROWS + 200, UPPER),
    key(95, "7", NUMBERS, UPPER),
    key(96, "8", NUMBERS + 100, UPPER),
    key(97, "9", NUMBERS + 200, UPPER),
    part(87, "+", NUMBERS + 300, UPPER, 100, 200),
];

const HOME_ROW: &[KeyboardPart] = &[
    key(134, "G4", G_KEYS, HOME),
    part(57, "Caps", LETTERS, HOME, 175, 100),
    key(4, "A", LETTERS + 175, HOME),
    key(22, "S", LETTERS + 275, HOME),
    key(7, "D", LETTERS + 375, HOME),
    key(9, "F", LETTERS + 475, HOME),
    key(10, "G", LETTERS + 575, HOME),
    key(11, "H", LETTERS + 675, HOME),
    key(13, "J", LETTERS + 775, HOME),
    key(14, "K", LETTERS + 875, HOME),
    key(15, "L", LETTERS + 975, HOME),
    key(51, ";", LETTERS + 1075, HOME),
    key(52, "'", LETTERS + 1175, HOME),
    part(40, "Enter", LETTERS + 1275, HOME, 225, 100),
    key(92, "4", NUMBERS, HOME),
    key(93, "5", NUMBERS + 100, HOME),
    key(94, "6", NUMBERS + 200, HOME),
];

const LOWER_ROW: &[KeyboardPart] = &[
    key(135, "G5", G_KEYS, LOWER),
    part(106, "Shift", LETTERS, LOWER, 225, 100),
    key(29, "Z", LETTERS + 225, LOWER),
    key(27, "X", LETTERS + 325, LOWER),
    key(6, "C", LETTERS + 425, LOWER),
    key(25, "V", LETTERS + 525, LOWER),
    key(5, "B", LETTERS + 625, LOWER),
    key(17, "N", LETTERS + 725, LOWER),
    key(16, "M", LETTERS + 825, LOWER),
    key(54, ",", LETTERS + 925, LOWER),
    key(55, ".", LETTERS + 1025, LOWER),
    key(56, "/", LETTERS + 1125, LOWER),
    part(110, "Shift", LETTERS + 1225, LOWER, 275, 100),
    key(82, "↑", ARROWS + 100, LOWER),
    key(89, "1", NUMBERS, LOWER),
    key(90, "2", NUMBERS + 100, LOWER),
    key(91, "3", NUMBERS + 200, LOWER),
    part(88, "Ent", NUMBERS + 300, LOWER, 100, 200),
];

const BOTTOM_ROW: &[KeyboardPart] = &[
    key(136, "G6", G_KEYS, BOTTOM),
    part(105, "Ctrl", LETTERS, BOTTOM, 150, 100),
    key(108, "Win", LETTERS + 150, BOTTOM),
    part(107, "Alt", LETTERS + 250, BOTTOM, 125, 100),
    part(44, "Space", LETTERS + 375, BOTTOM, 650, 100),
    part(111, "Alt", LETTERS + 1025, BOTTOM, 125, 100),
    KeyboardPart {
        kind: PartKind::Fixed,
        ..key(122, "Fn", LETTERS + 1150, BOTTOM)
    },
    key(101, "≡", LETTERS + 1250, BOTTOM),
    part(109, "Ctrl", LETTERS + 1350, BOTTOM, 150, 100),
    key(80, "←", ARROWS, BOTTOM),
    key(81, "↓", ARROWS + 100, BOTTOM),
    key(79, "→", ARROWS + 200, BOTTOM),
    part(98, "0", NUMBERS, BOTTOM, 200, 100),
    key(99, ".", NUMBERS + 200, BOTTOM),
];

/// The K100 RGB: G1 to G6 and the control wheel.
pub const K100_LAYOUT: KeyboardLayout = KeyboardLayout {
    size: (WIDTH, HEIGHT),
    rows: &[
        &TOP_EDGE,
        &LEFT_EDGE,
        &RIGHT_EDGE,
        TOP_ROW,
        FUNCTION_ROW,
        DIGIT_ROW,
        UPPER_ROW,
        HOME_ROW,
        LOWER_ROW,
        BOTTOM_ROW,
    ],
    scenery: &[ROLLER],
    macro_keys: &[
        PartId(131),
        PartId(132),
        PartId(133),
        PartId(134),
        PartId(135),
        PartId(136),
    ],
    wheel_button: Some(PartId(137)),
    lock_button: Some(PartId(114)),
    profile_button: Some(PartId(128)),
    has_wheel: true,
};

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// Lights that stay dark on the US keyboard (`docs/protocols/corsair.md`).
    fn is_dark(light: u8) -> bool {
        matches!(
            light,
            0..=3 | 50 | 100 | 103 | 104 | 112 | 113 | 115..=121 | 127 | 129 | 130
        )
    }

    #[test]
    fn k100_has_every_light_exactly_once() {
        let mut seen = BTreeSet::new();
        for part in K100_LAYOUT.parts() {
            for light in part.id.0..part.id.0 + part.lights {
                assert!(seen.insert(light), "{light} twice");
            }
        }

        let expected: BTreeSet<u8> = (0..=192).filter(|&light| !is_dark(light)).collect();
        assert_eq!(seen, expected);
    }

    #[test]
    fn k100_parts_do_not_overlap_and_lie_on_the_drawing() {
        let parts: Vec<_> = K100_LAYOUT.parts().collect();
        let is_apart = |a: Place, b: Place| {
            a.x + a.width <= b.x
                || b.x + b.width <= a.x
                || a.y + a.height <= b.y
                || b.y + b.height <= a.y
        };
        for (index, one) in parts.iter().enumerate() {
            let (a, id) = (one.place, one.id);
            assert!(a.x + a.width <= WIDTH && a.y + a.height <= HEIGHT, "{id:?}");
            for other in &parts[index + 1..] {
                let apart = is_apart(a, other.place);
                // Only the wheel lies in another part: in the hole of its ring.
                let is_wheel = (id, other.id) == (PartId(137), PartId(182));
                assert!(apart || is_wheel, "{id:?} and {:?}", other.id);
            }
            assert!(is_apart(a, ROLLER), "{id:?} and the roller");
        }
    }

    #[test]
    fn k100_strip_and_media_keys_stand_where_the_keyboard_has_them() {
        let place = |id| {
            let part = K100_LAYOUT.parts().find(|part| part.id == PartId(id));
            part.unwrap().place
        };
        let middle = |id| place(id).x + place(id).width / 2;
        const { assert!(ROLLER.width > 100 && ROLLER.x > NUMBERS) };

        // Profile, wheel and lock above Esc to F2, the logo above F6 to F8.
        assert!(middle(128) < middle(41) && middle(41) < middle(137));
        assert!(middle(137) < middle(58) && middle(114) < middle(59));
        assert!(place(63).x < place(190).x && middle(190) < place(65).x);
        // Mute beside the roller, the media keys each above a key.
        assert!(middle(72) < middle(102) && middle(102) < ROLLER.x);
        for (media, below) in [(123, 83), (124, 84), (125, 85), (126, 86)] {
            assert_eq!(middle(media), middle(below));
            assert!(place(media).y > place(58).y && place(media).y < place(below).y);
        }
    }
}
