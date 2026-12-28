//! The light that the keyboard computes itself: its effects and its block.
//!
//! Pure functions, no I/O. The mode numbers, the byte layout and their sources
//! are in `docs/protocols/sonix.md`, "Lighting".

use mygearpanel_core::{
    Brightness, Direction, EffectOptions, LightSpeed, Result, RgbColor, StoredColor, StoredEffect,
    StoredEffects, StoredLight,
};

use crate::protocol::{Block, MODE_READ_KEY_COLORS, MODE_READ_OFF, check_len};

/// Mode "off" in a write.
const MODE_OFF: u8 = 0x00;
/// Mode "key colors" in a write.
const MODE_KEY_COLORS: u8 = 0x80;
/// The brightness in percent from one level of the keyboard to the next.
const BRIGHTNESS_STEP: u8 = 25;
/// The level of the brightness at which the keyboard is dark. The lowest one that
/// Fn reaches.
const DARK_LEVEL: u8 = 1;
/// The highest level of the brightness.
const MAX_LEVEL: u8 = level_of(Brightness::FULL);

/// Directions of the effects that go sideways, the usual one first.
const SIDEWAYS: &[Direction] = &[Direction::Right, Direction::Left];
/// Directions of the effect that goes up and down, the usual one first.
const UP_AND_DOWN: &[Direction] = &[Direction::Down, Direction::Up];

/// The effects of the ALU104 Onionite in the order of a page: calm ones,
/// moving ones, then those that follow the keys.
pub const ONIONITE_EFFECTS: &[EffectOptions] = &[
    EffectOptions {
        has_speed: false,
        ..effect(StoredEffect::Static)
    },
    effect(StoredEffect::Breathing),
    EffectOptions {
        has_color: false,
        ..effect(StoredEffect::ColorCycle)
    },
    effect(StoredEffect::Stars),
    directed(StoredEffect::Wave, SIDEWAYS),
    directed(StoredEffect::Curtain, UP_AND_DOWN),
    directed(StoredEffect::Rotating, SIDEWAYS),
    effect(StoredEffect::Pulsating),
    effect(StoredEffect::Fountain),
    effect(StoredEffect::Snow),
    directed(StoredEffect::Tilt, SIDEWAYS),
    directed(StoredEffect::Flowing, SIDEWAYS),
    effect(StoredEffect::Shuttle),
    EffectOptions {
        has_color: false,
        ..effect(StoredEffect::Colorful)
    },
    effect(StoredEffect::KeyLight),
    effect(StoredEffect::KeyDark),
    effect(StoredEffect::Rings),
    effect(StoredEffect::Explode),
    effect(StoredEffect::Launch),
];

/// What the keyboard gives in place of a color that was written, not chosen with Fn.
const UNTOLD_COLOR: [u8; 3] = [0xFD; 3];

/// The light of the ALU104 Onionite: [`ONIONITE_EFFECTS`], its five levels
/// of brightness, and a color for every key.
pub const ONIONITE_LIGHT: StoredEffects = StoredEffects {
    effects: ONIONITE_EFFECTS,
    brightness_step: BRIGHTNESS_STEP,
    key_colors: true,
};

/// Returns the light in the contents of [`Block::Lighting`] as the keyboard
/// gives them.
///
/// The keyboard tells one color only if it was chosen with Fn, else it is
/// [`StoredColor::Unknown`]. A level that does not exist becomes the nearest one.
/// Without brightness the light is off, but its effect is known.
///
/// # Errors
///
/// Returns [`Error::Protocol`](mygearpanel_core::Error::Protocol) if `contents`
/// is not the whole block.
// [0] mode  [1..4] red, green, blue  [8] 1 rainbow, 0 one color
// [9] brightness  [10] speed  [11] direction
pub fn decode_light(contents: &[u8]) -> Result<StoredLight> {
    check_len(Block::Lighting, contents)?;
    let mode = read_mode(contents[0]);
    let effect = effect_of(mode);
    let level = contents[9];
    // A dark one gets the lowest brightness, because 0 is none.
    let steps = level.clamp(DARK_LEVEL + 1, MAX_LEVEL) - DARK_LEVEL;
    Ok(StoredLight {
        is_on: mode != MODE_READ_OFF && level > DARK_LEVEL,
        effect,
        brightness: Brightness::new(steps * BRIGHTNESS_STEP)?,
        speed: LightSpeed::new(contents[10].clamp(LightSpeed::MIN, LightSpeed::MAX))?,
        direction: effect.and_then(|effect| direction_of(effect, contents[11])),
        color: if contents[8] == 1 {
            StoredColor::Rainbow
        } else {
            one_color([contents[1], contents[2], contents[3]])
        },
    })
}

/// Returns the one color of a light that the keyboard gives as `bytes`.
///
/// Black counts as unknown too: no keyboard has told it, and nobody would choose it.
const fn one_color(bytes: [u8; 3]) -> StoredColor {
    match bytes {
        UNTOLD_COLOR | [0, 0, 0] => StoredColor::Unknown,
        [r, g, b] => StoredColor::One(RgbColor::new(r, g, b)),
    }
}

/// Returns the contents to write to [`Block::Lighting`] for `light`, when the
/// keyboard has given `current`.
///
/// While the light is off, brightness, speed and direction stay as they are.
///
/// # Errors
///
/// Returns [`Error::Protocol`](mygearpanel_core::Error::Protocol) if `current` is
/// not the whole block, and
/// [`Error::InvalidValue`](mygearpanel_core::Error::InvalidValue) if the keyboard
/// does not take `light` ([`StoredEffects::check`]).
// [0] mode  [1..4] red, green, blue  [4] 0xff  [8] 1 rainbow, 0 one color
// [9] brightness  [10] speed  [11] direction  [14..16] 0xaa 0x55
pub fn with_light(current: &[u8], light: &StoredLight) -> Result<Vec<u8>> {
    check_len(Block::Lighting, current)?;
    ONIONITE_LIGHT.check(*light)?;
    // After the check, an unknown color is only there where it does not matter.
    let (RgbColor { r, g, b }, is_rainbow) = match light.color {
        StoredColor::One(color) => (color, false),
        StoredColor::Rainbow | StoredColor::Unknown => (RgbColor::new(0xFF, 0xFF, 0xFF), true),
    };
    let mut changed = current.to_vec();
    changed[0] = MODE_OFF;
    if let Some(effect) = light.effect.filter(|_| light.is_on) {
        changed[0] = mode_of(effect);
        changed[9] = level_of(light.brightness);
        changed[10] = light.speed.get();
        if let Some(direction) = light.direction {
            changed[11] = direction_byte(direction);
        } else if read_mode(current[0]) != read_mode(changed[0]) {
            changed[11] = 0;
        }
    }
    changed[1..5].copy_from_slice(&[r, g, b, 0xFF]);
    changed[8] = u8::from(is_rainbow);
    changed[14..16].copy_from_slice(&[0xAA, 0x55]);
    Ok(changed)
}

/// Tells whether `stored`, as the keyboard gives it, is the light of `written`,
/// as far as it tells. After a write it does not tell the color; one that it does tell
/// is from before the write.
///
/// Only what the effect has is compared, and for a light that is off only that.
/// Nobody sees the rest, and the keyboard may keep it in its own way.
// [0] mode  [1..4] red, green, blue  [8] rainbow  [9] brightness  [10] speed
// [11] direction
pub(crate) fn has_light(stored: &[u8], written: &[u8]) -> bool {
    let (Some(&stored_mode), Some(&written_mode)) = (stored.first(), written.first()) else {
        return false;
    };
    let mode = read_mode(written_mode);
    if read_mode(stored_mode) != mode {
        return false;
    }
    if mode == MODE_READ_OFF {
        return true;
    }
    let is_same = |offset: usize| stored.get(offset) == written.get(offset);
    let options = effect_of(mode).and_then(|effect| ONIONITE_LIGHT.options(effect));
    is_same(9)
        && options.is_none_or(|options| {
            (!options.has_color || (is_same(8) && !tells_other_color(stored, written)))
                && (!options.has_speed || is_same(10))
                && (options.directions.is_empty() || is_same(11))
        })
}

/// Tells whether `stored` has one color that the keyboard tells, but not the one of
/// `written`.
fn tells_other_color(stored: &[u8], written: &[u8]) -> bool {
    let color = |block: &[u8]| match *block {
        [_, r, g, b, _, _, _, _, 0, ..] => one_color([r, g, b]),
        _ => StoredColor::Unknown,
    };
    let told = color(stored);
    told != StoredColor::Unknown && told != color(written)
}

/// Returns the mode number of `effect` in a write.
const fn mode_of(effect: StoredEffect) -> u8 {
    match effect {
        StoredEffect::Static => 1,
        StoredEffect::KeyLight => 2,
        StoredEffect::KeyDark => 3,
        StoredEffect::Stars => 4,
        StoredEffect::Snow => 5,
        StoredEffect::Colorful => 6,
        StoredEffect::Breathing => 7,
        StoredEffect::ColorCycle => 8,
        StoredEffect::Fountain => 9,
        StoredEffect::Curtain => 10,
        StoredEffect::Wave => 11,
        StoredEffect::Rotating => 12,
        StoredEffect::Explode => 13,
        StoredEffect::Launch => 14,
        StoredEffect::Rings => 15,
        StoredEffect::Flowing => 16,
        StoredEffect::Pulsating => 17,
        StoredEffect::Tilt => 18,
        StoredEffect::Shuttle => 19,
        StoredEffect::KeyColors => MODE_KEY_COLORS,
    }
}

/// Returns the effect for which the keyboard gives the number `mode`, or `None` if
/// it is off or the number is not known.
fn effect_of(mode: u8) -> Option<StoredEffect> {
    let mut effects = StoredEffect::ALL.into_iter();
    effects.find(|&effect| read_mode(mode_of(effect)) == mode)
}

/// Returns the number that the keyboard gives for `mode` after a write.
const fn read_mode(mode: u8) -> u8 {
    match mode {
        MODE_OFF => MODE_READ_OFF,
        MODE_KEY_COLORS => MODE_READ_KEY_COLORS,
        other => other,
    }
}

/// Returns the level of `brightness` in a read and a write.
const fn level_of(brightness: Brightness) -> u8 {
    DARK_LEVEL + brightness.get() / BRIGHTNESS_STEP
}

/// Returns the number of `direction`, the same in a read and a write.
const fn direction_byte(direction: Direction) -> u8 {
    match direction {
        Direction::Right | Direction::Down => 0,
        Direction::Left | Direction::Up => 1,
    }
}

/// Returns where `effect` goes when its direction is `byte`: the usual
/// direction if no direction has that number, and `None` if the effect has none.
fn direction_of(effect: StoredEffect, byte: u8) -> Option<Direction> {
    let directions = ONIONITE_LIGHT.options(effect)?.directions;
    let direction = directions
        .iter()
        .find(|&&listed| direction_byte(listed) == byte);
    direction.or(directions.first()).copied()
}

/// Returns `effect` with a speed and a color but no direction, like most.
const fn effect(effect: StoredEffect) -> EffectOptions {
    directed(effect, &[])
}

/// Returns `effect` with a speed, a color and these directions.
const fn directed(effect: StoredEffect, directions: &'static [Direction]) -> EffectOptions {
    EffectOptions {
        effect,
        has_speed: true,
        directions,
        has_color: true,
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::Error;

    use super::*;
    use crate::models::Link;
    use crate::protocol::encode_write;

    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Lighting
    const WAVE: [u8; 16] = [
        0x0B, 0xFD, 0xFD, 0xFD, 0, 0, 0, 0, 0x01, 0x05, 0x03, 0, 0, 0, 0, 0,
    ];
    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing the
    // light, receiver: each as it was written and as it was read after that
    const RED: [[u8; 16]; 2] = written_and_read(0x01, 0x01);
    const KEY_COLORS: [[u8; 16]; 2] = written_and_read(0x80, 0x14);
    const OFF: [[u8; 16]; 2] = written_and_read(0x00, 0x15);

    // capture: docs/protocols/captures/sonix-alu104-onionite.md, The color of the light
    const FN_RED: [u8; 16] = [0x09, 0xFF, 0, 0, 0, 0, 0, 0, 0, 5, 3, 0, 0, 0, 0, 0];

    const fn written_and_read(written: u8, read: u8) -> [[u8; 16]; 2] {
        [
            [
                written, 0xFF, 0, 0, 0xFF, 0, 0, 0, 0, 5, 3, 0, 0, 0, 0xAA, 0x55,
            ],
            [read, 0xFD, 0xFD, 0xFD, 0, 0, 0, 0, 0, 5, 3, 0, 0, 0, 0, 0],
        ]
    }

    /// Returns `block` with other bytes at these places.
    fn changed(block: [u8; 16], bytes: &[(usize, u8)]) -> [u8; 16] {
        let mut changed = block;
        for &(offset, byte) in bytes {
            changed[offset] = byte;
        }
        changed
    }

    fn light(text: &str) -> StoredLight {
        text.parse().unwrap()
    }

    #[test]
    fn decode_light_reads_captured_blocks() {
        for (block, expected) in [
            (WAVE, "on wave 100 3 right rainbow"),
            (changed(WAVE, &[(0, 5), (9, 3)]), "on snow 50 3 - rainbow"),
            (RED[1], "on static 100 3 - unknown"),
            (KEY_COLORS[1], "on key_colors 100 3 - unknown"),
            (OFF[1], "off - 100 3 - unknown"),
            // Chosen with Fn, the captures of 2026-12-28.
            (FN_RED, "on fountain 100 3 - ff0000"),
            (changed(FN_RED, &[(2, 0x80)]), "on fountain 100 3 - ff8000"),
            (
                changed(FN_RED, &[(2, 0xFF), (3, 0xFF)]),
                "on fountain 100 3 - ffffff",
            ),
            (changed(FN_RED, &[(9, 1)]), "off fountain 25 3 - ff0000"),
            // Made up: a color where none is shown, and black.
            (
                changed(FN_RED, &[(0, 0x14)]),
                "on key_colors 100 3 - ff0000",
            ),
            (changed(FN_RED, &[(8, 1)]), "on fountain 100 3 - rainbow"),
            (changed(FN_RED, &[(1, 0)]), "on fountain 100 3 - unknown"),
        ] {
            assert_eq!(decode_light(&block).unwrap(), light(expected));
        }
    }

    #[test]
    fn decode_light_with_values_that_do_not_exist_takes_what_is_nearest() {
        for (bytes, expected) in [
            (&[(0, 63)][..], "on - 100 3 - rainbow"),
            (&[(0, 63), (8, 0)], "on - 100 3 - unknown"),
            (&[(0, 20), (11, 1)], "on key_colors 100 3 - rainbow"),
            // Dark, but the mode is told.
            (&[(9, 0)], "off wave 25 3 right rainbow"),
            (&[(9, 1)], "off wave 25 3 right rainbow"),
            (&[(9, 2)], "on wave 25 3 right rainbow"),
            (&[(0, 5), (8, 0), (9, 0)], "off snow 25 3 - unknown"),
            (&[(0, 63), (9, 0)], "off - 25 3 - rainbow"),
            (&[(9, 6), (10, 0)], "on wave 100 1 right rainbow"),
            (&[(9, 255), (10, 255)], "on wave 100 5 right rainbow"),
            (&[(8, 2)], "on wave 100 3 right unknown"),
        ] {
            let block = changed(WAVE, bytes);

            assert_eq!(decode_light(&block).unwrap(), light(expected));
        }
    }

    #[test]
    fn decode_light_reads_the_direction_of_the_effect() {
        for (mode, directions) in [
            (11, ["right", "left", "right", "right", "right"]),
            (10, ["down", "up", "down", "down", "down"]),
            (1, ["-"; 5]),
        ] {
            for (byte, expected) in [0, 1, 2, 3, 9].into_iter().zip(directions) {
                let block = changed(WAVE, &[(0, mode), (11, byte)]);

                let direction = decode_light(&block).unwrap().direction;

                let direction = direction.map_or("-".to_owned(), |it| it.to_string());
                assert_eq!(direction, expected, "mode {mode}, byte {byte}");
            }
        }
    }

    #[test]
    fn decode_light_of_every_known_mode_can_be_written_again() {
        for mode in 0..=u8::MAX {
            for direction in 0..5 {
                let block = changed(WAVE, &[(0, mode), (11, direction)]);

                let light = decode_light(&block).unwrap();

                let can_be_written = ONIONITE_LIGHT.check(light).is_ok();
                let is_known = light.effect.is_some() || !light.is_on;
                assert_eq!(can_be_written, is_known, "mode {mode}");
            }
        }
    }

    #[test]
    fn color_that_the_keyboard_tells_can_be_written_again() {
        let written = with_light(&FN_RED, &decode_light(&FN_RED).unwrap()).unwrap();

        let expected = [9, 0xFF, 0, 0, 0xFF, 0, 0, 0, 0, 5, 3, 0, 0, 0, 0xAA, 0x55];
        assert_eq!(written, expected);
    }

    #[test]
    fn lighting_block_of_another_length_is_rejected() {
        let wave = light("on wave 100 3 right rainbow");
        for contents in [&[][..], &WAVE[..15], &[0; 17]] {
            let decoded = decode_light(contents);
            let encoded = with_light(contents, &wave);

            assert!(matches!(decoded, Err(Error::Protocol { .. })));
            assert!(matches!(encoded, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn with_light_matches_captured_writes() {
        for ([written, _], text) in [
            (RED, "on static 100 3 - ff0000"),
            (KEY_COLORS, "on key_colors 100 3 - ff0000"),
            (OFF, "off static 100 3 - ff0000"),
        ] {
            assert_eq!(with_light(&WAVE, &light(text)).unwrap(), written, "{text}");
        }
    }

    #[test]
    fn with_light_writes_the_number_and_direction_of_every_effect() {
        for (text, mode, direction) in [
            ("static 25 2 -", 1, 0),
            ("key_light 25 2 -", 2, 0),
            ("key_dark 25 2 -", 3, 0),
            ("stars 25 2 -", 4, 0),
            ("snow 25 2 -", 5, 0),
            ("colorful 25 2 -", 6, 0),
            ("breathing 25 2 -", 7, 0),
            ("color_cycle 25 2 -", 8, 0),
            ("fountain 25 2 -", 9, 0),
            ("curtain 25 2 down", 10, 0),
            ("curtain 25 2 up", 10, 1),
            ("wave 25 2 right", 11, 0),
            ("wave 25 2 left", 11, 1),
            ("rotating 25 2 right", 12, 0),
            ("rotating 25 2 left", 12, 1),
            ("explode 25 2 -", 13, 0),
            ("launch 25 2 -", 14, 0),
            ("rings 25 2 -", 15, 0),
            ("flowing 25 2 right", 16, 0),
            ("flowing 25 2 left", 16, 1),
            ("pulsating 25 2 -", 17, 0),
            ("tilt 25 2 right", 18, 0),
            ("tilt 25 2 left", 18, 1),
            ("shuttle 25 2 -", 19, 0),
            ("key_colors 25 2 -", 0x80, 0),
        ] {
            let light = light(&format!("on {text} rainbow"));
            // An effect that is not in the table, with a direction of its own.
            let current = changed(WAVE, &[(0, 63), (11, 1)]);

            let written = with_light(&current, &light).unwrap();

            let expected = [
                mode, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 1, 2, 2, direction, 0, 0, 0xAA, 0x55,
            ];
            assert_eq!(written, expected, "{text}");
            // The keyboard gives it back in its own form.
            let read = match mode {
                0x80 => 0x14,
                mode => mode,
            };
            let stored = changed(WAVE, &[(0, read), (9, 2), (10, 2), (11, direction)]);
            assert!(has_light(&stored, &written), "{text}");
            assert_eq!(decode_light(&stored).unwrap(), light);
        }
    }

    #[test]
    fn with_light_writes_one_color_without_the_rainbow_and_unknown_as_the_rainbow() {
        for (text, color, rainbow) in [
            ("on wave 100 3 right 00ccff", [0x00, 0xCC, 0xFF], 0),
            ("off - 100 3 - 00ccff", [0x00, 0xCC, 0xFF], 0),
            ("on wave 100 3 right rainbow", [0xFF; 3], 1),
            ("off - 100 3 - rainbow", [0xFF; 3], 1),
            ("on color_cycle 100 3 - unknown", [0xFF; 3], 1),
            ("on key_colors 100 3 - unknown", [0xFF; 3], 1),
        ] {
            let written = with_light(&WAVE, &light(text)).unwrap();

            assert_eq!(
                (&written[1..4], written[8]),
                (&color[..], rainbow),
                "{text}"
            );
        }
    }

    #[test]
    fn with_light_changes_no_other_byte() {
        // Bytes whose meaning for this keyboard is not known, and a direction
        // that the static color does not have.
        let current = changed(RED[1], &[(5, 1), (6, 2), (7, 3), (11, 1), (12, 4), (13, 5)]);

        let same_effect = with_light(&current, &light("on static 25 1 - 010203")).unwrap();
        let off = with_light(&current, &light("off static 25 1 - 010203")).unwrap();

        let expected = [1, 1, 2, 3, 0xFF, 1, 2, 3, 0, 2, 1, 1, 4, 5, 0xAA, 0x55];
        assert_eq!(same_effect, expected);
        // Off keeps the brightness and speed for the next time.
        let expected = [0, 1, 2, 3, 0xFF, 1, 2, 3, 0, 5, 3, 1, 4, 5, 0xAA, 0x55];
        assert_eq!(off, expected);
    }

    #[test]
    fn with_light_makes_a_block_that_can_be_written_from_every_block_that_was_read() {
        for mode in 0..=u8::MAX {
            let current = changed(WAVE, &[(0, mode)]);
            for text in ["on wave 100 3 right rainbow", "off - 100 3 - rainbow"] {
                let written = with_light(&current, &light(text)).unwrap();

                assert_ne!(written[1..4], [0xFD; 3]);
                let request = encode_write(Link::Receiver, Block::Lighting, &written, 0);
                assert!(request.is_ok(), "{request:?}");
            }
        }
    }

    #[test]
    fn with_light_refuses_what_the_keyboard_does_not_take() {
        for text in [
            "on - 100 3 - rainbow",
            "on wave 60 3 right rainbow",
            "on wave 0 3 right rainbow",
            "on wave 100 3 - rainbow",
            "on wave 100 3 up rainbow",
            "on wave 100 3 right unknown",
        ] {
            let result = with_light(&WAVE, &light(text));

            assert!(matches!(result, Err(Error::InvalidValue { .. })), "{text}");
        }
    }

    #[test]
    fn has_light_compares_only_what_the_effect_has() {
        for (text, read, compared) in [
            (
                "on wave 100 3 right 00ccff",
                11,
                &[0, 1, 2, 3, 8, 9, 10, 11][..],
            ),
            ("on snow 100 3 - 00ccff", 5, &[0, 1, 2, 3, 8, 9, 10]),
            ("on static 100 3 - 00ccff", 1, &[0, 1, 2, 3, 8, 9]),
            ("on color_cycle 100 3 - 00ccff", 8, &[0, 9, 10]),
            ("on key_colors 100 3 - 00ccff", 0x14, &[0, 9]),
            ("off wave 100 3 right 00ccff", 0x15, &[0]),
        ] {
            let written = with_light(&WAVE, &light(text)).unwrap();
            let stored = changed(WAVE, &[(0, read), (8, 0)]);
            assert!(has_light(&stored, &written), "{text}");
            for offset in 0..16 {
                let other = changed(stored, &[(offset, 7)]);

                let is_same = has_light(&other, &written);

                let expected = !compared.contains(&offset);
                assert_eq!(is_same, expected, "{text}, offset {offset}");
            }
        }
    }

    #[test]
    fn onionite_lists_every_effect_but_the_key_colors_once() {
        for effect in StoredEffect::ALL {
            let count = ONIONITE_EFFECTS
                .iter()
                .filter(|options| options.effect == effect)
                .count();

            let expected = usize::from(effect != StoredEffect::KeyColors);
            assert_eq!(count, expected, "{effect}");
        }
        let without = |has: fn(&EffectOptions) -> bool| -> Vec<_> {
            let effects = ONIONITE_EFFECTS.iter().filter(|&options| !has(options));
            effects.map(|options| options.effect).collect()
        };
        assert_eq!(without(|options| options.has_speed), [StoredEffect::Static]);
        assert_eq!(
            without(|options| options.has_color),
            [StoredEffect::ColorCycle, StoredEffect::Colorful]
        );
    }
}
