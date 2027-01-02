//! The drawing of the K100: where its keys and lights are.
//!
//! Which light is which comes from `docs/protocols/corsair.md`, "Lighting".
//! The places are our own drawing of the US keyboard, not measured: a letter
//! key is 100 wide.

use mygearpanel_core::{
    FullSizeKeys, KeyboardLayout, KeyboardPart, PartId, PartKind, PartLabel, PartName, Place,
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

/// The volume roller above the number pad. It has no light; Windows hears it as
/// the volume keys.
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

/// The keys that this keyboard has like any other.
const KEYS: FullSizeKeys = FullSizeKeys {
    letters: LETTERS,
    arrows: ARROWS,
    numbers: NUMBERS,
    function: FUNCTION,
    digits: DIGITS,
};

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

/// Returns a key as wide as a letter.
const fn key(id: u8, label: &'static str, x: u16, y: u16) -> KeyboardPart {
    KeyboardPart::key(id, label, x, y, 100, 100)
}

/// Returns a part of the strip at the top, whose keys have no letters on them.
const fn named(id: u8, name: PartName, x: u16, width: u16) -> KeyboardPart {
    KeyboardPart {
        label: PartLabel::Named(name),
        ..KeyboardPart::key(id, "", x, TOP, width, 100)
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

/// Returns a row of the parts of `left` and then those of `right`.
const fn joined<const A: usize, const B: usize, const N: usize>(
    left: [KeyboardPart; A],
    right: [KeyboardPart; B],
) -> [KeyboardPart; N] {
    assert!(A + B == N, "a row has the parts of both");
    let mut parts = [key(0, "", 0, 0); N];
    let mut index = 0;
    while index < N {
        parts[index] = if index < A {
            left[index]
        } else {
            right[index - A]
        };
        index += 1;
    }
    parts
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
            KeyboardPart::key(id, "", from, across, to - from, EDGE)
        } else {
            KeyboardPart::key(id, "", across, from, EDGE, to - from)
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

const FUNCTION_ROW: &[KeyboardPart] = &joined::<17, 4, 21>(
    joined([key(131, "G1", G_KEYS, FUNCTION)], KEYS.function_row()),
    [
        media(123, PartName::Stop, 0),
        media(124, PartName::Previous, 1),
        media(125, PartName::Play, 2),
        media(126, PartName::Next, 3),
    ],
);

const DIGIT_ROW: &[KeyboardPart] =
    &joined::<1, 21, 22>([key(132, "G2", G_KEYS, DIGITS)], KEYS.digit_row());

const UPPER_ROW: &[KeyboardPart] =
    &joined::<1, 21, 22>([key(133, "G3", G_KEYS, DIGITS + 100)], KEYS.upper_row());

const HOME_ROW: &[KeyboardPart] =
    &joined::<1, 16, 17>([key(134, "G4", G_KEYS, DIGITS + 200)], KEYS.home_row());

const LOWER_ROW: &[KeyboardPart] = &joined::<1, 17, 18>(
    [key(135, "G5", G_KEYS, DIGITS + 300)],
    KEYS.lower_row([PartId(106), PartId(110)]),
);

const BOTTOM: u16 = KEYS.bottom();
const BOTTOM_ROW: &[KeyboardPart] = &joined::<9, 5, 14>(
    [
        key(136, "G6", G_KEYS, BOTTOM),
        KeyboardPart::key(105, "Ctrl", LETTERS, BOTTOM, 150, 100).shorter(&["Ctl"]),
        key(108, "Win", LETTERS + 150, BOTTOM),
        KeyboardPart::key(107, "Alt", LETTERS + 250, BOTTOM, 125, 100),
        KeyboardPart::key(44, "Space", LETTERS + 375, BOTTOM, 650, 100).shorter(&["Spc"]),
        KeyboardPart::key(111, "Alt", LETTERS + 1025, BOTTOM, 125, 100),
        KeyboardPart {
            kind: PartKind::Fixed,
            ..key(122, "Fn", LETTERS + 1150, BOTTOM)
        },
        key(101, "≡", LETTERS + 1250, BOTTOM),
        KeyboardPart::key(109, "Ctrl", LETTERS + 1350, BOTTOM, 150, 100).shorter(&["Ctl"]),
    ],
    KEYS.bottom_right(),
);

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
    // 103 is the number of the key that the roller sends to turn the volume up.
    unlit: &[KeyboardPart::unlit(
        103,
        PartKind::Roller,
        PartName::VolumeRoller,
        ROLLER,
    )],
    is_unlit_tried: true,
    screen: None,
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
        let parts: Vec<_> = K100_LAYOUT.parts().chain(K100_LAYOUT.unlit).collect();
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
        }
    }

    #[test]
    fn k100_has_a_roller_without_a_light() {
        let [roller] = K100_LAYOUT.unlit else {
            panic!("{:?}", K100_LAYOUT.unlit);
        };

        // 103 is the key that turns the volume up, and a light that stays dark.
        assert_eq!((roller.id, roller.lights), (PartId(103), 0));
        assert_eq!(roller.kind, PartKind::Roller);
        assert_eq!(roller.label, PartLabel::Named(PartName::VolumeRoller));
        assert_eq!(roller.place, ROLLER);
        let mut lit = K100_LAYOUT.parts();
        assert!(lit.all(|part| !(part.id.0..part.id.0 + part.lights).contains(&103)));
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
