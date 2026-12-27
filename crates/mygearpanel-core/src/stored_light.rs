//! The light that a keyboard computes itself and stores: [`StoredLight`], its
//! value types, and what a device offers of it ([`StoredEffects`]).

use std::fmt;
use std::str::FromStr;

use crate::{Brightness, Direction, Error, Result, RgbColor, SettingKind};

/// The text of a value that is not known or that the effect does not have.
const NOTHING: &str = "-";

/// An effect that a keyboard computes itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoredEffect {
    /// One color that does not move.
    Static,
    /// Colors that move over the keyboard.
    Wave,
    /// The light gets darker and brighter.
    Breathing,
    /// One color for all keys that goes through the rainbow.
    ColorCycle,
    /// Single keys light up and fade.
    Stars,
    /// Snow falls over the keyboard.
    Snow,
    /// A slanted wave goes across the keyboard.
    Tilt,
    /// Colors rise like the water of a fountain.
    Fountain,
    /// Colors move up or down like a curtain.
    Curtain,
    /// Colors turn around the middle of the keyboard.
    Rotating,
    /// The light pulses.
    Pulsating,
    /// A light runs along the keys, row by row.
    Flowing,
    /// A light goes there and back.
    Shuttle,
    /// Every key has its own color, which changes.
    Colorful,
    /// A pressed key lights up.
    KeyLight,
    /// A pressed key goes dark.
    KeyDark,
    /// Rings grow from a pressed key.
    Rings,
    /// Light bursts from a pressed key.
    Explode,
    /// Light shoots away from a pressed key.
    Launch,
    /// The colors that the user gave to single keys.
    KeyColors,
}

impl StoredEffect {
    /// Every effect. A device offers only some of them, in an order of its own
    /// ([`StoredEffects::effects`]).
    pub const ALL: [Self; 20] = [
        Self::Static,
        Self::Wave,
        Self::Breathing,
        Self::ColorCycle,
        Self::Stars,
        Self::Snow,
        Self::Tilt,
        Self::Fountain,
        Self::Curtain,
        Self::Rotating,
        Self::Pulsating,
        Self::Flowing,
        Self::Shuttle,
        Self::Colorful,
        Self::KeyLight,
        Self::KeyDark,
        Self::Rings,
        Self::Explode,
        Self::Launch,
        Self::KeyColors,
    ];

    /// Tells whether the effect starts from the keys that are pressed.
    #[must_use]
    pub const fn follows_keys(self) -> bool {
        matches!(
            self,
            Self::KeyLight | Self::KeyDark | Self::Rings | Self::Explode | Self::Launch
        )
    }
}

impl fmt::Display for StoredEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Static => "static",
            Self::Wave => "wave",
            Self::Breathing => "breathing",
            Self::ColorCycle => "color_cycle",
            Self::Stars => "stars",
            Self::Snow => "snow",
            Self::Tilt => "tilt",
            Self::Fountain => "fountain",
            Self::Curtain => "curtain",
            Self::Rotating => "rotating",
            Self::Pulsating => "pulsating",
            Self::Flowing => "flowing",
            Self::Shuttle => "shuttle",
            Self::Colorful => "colorful",
            Self::KeyLight => "key_light",
            Self::KeyDark => "key_dark",
            Self::Rings => "rings",
            Self::Explode => "explode",
            Self::Launch => "launch",
            Self::KeyColors => "key_colors",
        };
        f.write_str(name)
    }
}

impl FromStr for StoredEffect {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|effect| effect.to_string() == text)
            .ok_or_else(|| invalid(format!("{text:?} is not an effect")))
    }
}

/// How fast a stored effect moves, guaranteed to be within
/// [`LightSpeed::MIN`]..=[`LightSpeed::MAX`].
///
/// # Examples
///
/// ```
/// use mygearpanel_core::LightSpeed;
///
/// assert_eq!(LightSpeed::new(5)?.get(), 5);
/// assert!(LightSpeed::new(6).is_err());
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LightSpeed(u8);

impl LightSpeed {
    /// The slowest speed accepted.
    pub const MIN: u8 = 1;
    /// The fastest speed accepted.
    pub const MAX: u8 = 5;
    /// Every speed, from slowest to fastest.
    pub const ALL: [Self; 5] = [Self(1), Self(2), Self(3), Self(4), Self(5)];
    /// The speed to offer when no other one is known (3).
    pub const DEFAULT: Self = Self(3);

    /// Creates a speed.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] if `value` is outside
    /// [`LightSpeed::MIN`]..=[`LightSpeed::MAX`].
    pub fn new(value: u8) -> Result<Self> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(invalid(format!(
                "speed {value} is outside {}..={}",
                Self::MIN,
                Self::MAX
            )))
        }
    }

    /// Returns the speed as a plain number.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// Which color a stored effect has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoredColor {
    /// All colors of the rainbow.
    Rainbow,
    /// One color.
    One(RgbColor),
    /// One color, but the keyboard does not tell which.
    Unknown,
}

impl fmt::Display for StoredColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rainbow => f.write_str("rainbow"),
            Self::One(RgbColor { r, g, b }) => write!(f, "{r:02x}{g:02x}{b:02x}"),
            Self::Unknown => f.write_str("unknown"),
        }
    }
}

impl FromStr for StoredColor {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        match text {
            "rainbow" => Ok(Self::Rainbow),
            "unknown" => Ok(Self::Unknown),
            other => other.parse().map(Self::One).map_err(|_| {
                invalid(format!(
                    "{other:?} is not rainbow, unknown or a hex color like 00aaff"
                ))
            }),
        }
    }
}

/// The whole light that a keyboard computes itself. It is one setting, because
/// it is written whole and the keyboard does not tell every part of it.
///
/// As a text it is on or off, the effect, the brightness in percent, the
/// speed, the direction and the color, with `-` for no effect or direction.
///
/// # Examples
///
/// ```
/// use mygearpanel_core::{StoredEffect, StoredLight};
///
/// let light: StoredLight = "on wave 100 3 right rainbow".parse()?;
///
/// assert_eq!(light.effect, Some(StoredEffect::Wave));
/// assert_eq!(light.to_string(), "on wave 100 3 right rainbow");
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StoredLight {
    /// Whether the light is on.
    pub is_on: bool,
    /// The effect; `None` if the light is off or shows something unknown, and
    /// the keyboard does not tell which effect it had.
    pub effect: Option<StoredEffect>,
    /// How bright it is.
    pub brightness: Brightness,
    /// How fast the effect moves; without a meaning if it has no speed.
    pub speed: LightSpeed,
    /// Where the effect goes; `None` if it has no direction.
    pub direction: Option<Direction>,
    /// Which color the effect has.
    pub color: StoredColor,
}

impl fmt::Display for StoredLight {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.is_on { "on" } else { "off" })?;
        match self.effect {
            Some(effect) => write!(f, " {effect}")?,
            None => write!(f, " {NOTHING}")?,
        }
        write!(f, " {} {}", self.brightness.get(), self.speed.get())?;
        match self.direction {
            Some(direction) => write!(f, " {direction}")?,
            None => write!(f, " {NOTHING}")?,
        }
        write!(f, " {}", self.color)
    }
}

impl FromStr for StoredLight {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let [state, effect, brightness, speed, direction, color] = words[..] else {
            return Err(invalid(format!(
                "{text:?} is not a light like \"on wave 100 3 right rainbow\""
            )));
        };
        let number = |word: &str| {
            word.parse::<u8>()
                .map_err(|_| invalid(format!("{word:?} is not a number of a light")))
        };
        Ok(Self {
            is_on: match state {
                "on" => true,
                "off" => false,
                other => return Err(invalid(format!("{other:?} is not on or off"))),
            },
            effect: match effect {
                NOTHING => None,
                name => Some(name.parse()?),
            },
            brightness: Brightness::new(number(brightness)?)
                .map_err(|_| invalid(format!("{brightness} is not a brightness in percent")))?,
            speed: LightSpeed::new(number(speed)?)?,
            direction: match direction {
                NOTHING => None,
                name => Some(
                    name.parse()
                        .map_err(|_| invalid(format!("{name:?} is not a direction")))?,
                ),
            },
            color: color.parse()?,
        })
    }
}

/// What the user can choose for one stored effect of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EffectOptions {
    /// The effect.
    pub effect: StoredEffect,
    /// Whether its speed can be chosen.
    pub has_speed: bool,
    /// Where it can go, the usual direction first; empty if it has none.
    pub directions: &'static [Direction],
    /// Whether its color can be chosen.
    pub has_color: bool,
}

/// The effects that a device computes itself, and the limits of its light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StoredEffects {
    /// The effects in the order of a page.
    pub effects: &'static [EffectOptions],
    /// Distance between two values of the brightness in percent; the first
    /// value is one step.
    pub brightness_step: u8,
    /// Whether it stores a color for every key
    /// ([`Device::key_colors`](crate::Device::key_colors)).
    pub key_colors: bool,
}

impl StoredEffects {
    /// Returns the options of `effect`, or `None` if the device does not list
    /// it.
    #[must_use]
    pub fn options(&self, effect: StoredEffect) -> Option<&'static EffectOptions> {
        self.effects.iter().find(|options| options.effect == effect)
    }

    /// Checks that the device takes `light`.
    ///
    /// [`StoredEffect::KeyColors`] is taken without being listed, so the
    /// brightness of the key colors can change. A light that is off may have no
    /// effect, if it is not known which one it had.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`] if the brightness is 0 or not on a step,
    /// the effect is not offered or missing while the light is on, the direction
    /// is not one of the effect or missing, or the color is
    /// [`StoredColor::Unknown`] although the effect may have one.
    pub fn check(&self, light: StoredLight) -> Result<()> {
        let percent = light.brightness.get();
        if percent == 0 || !percent.is_multiple_of(self.brightness_step) {
            return Err(invalid(format!(
                "brightness {percent}% is not a step of {}% above 0%",
                self.brightness_step
            )));
        }
        let (directions, has_color) = match light.effect {
            Some(effect) => match self.options(effect) {
                Some(options) => (options.directions, options.has_color),
                None if effect == StoredEffect::KeyColors => (&[][..], false),
                None => return Err(invalid(format!("the device does not offer {effect}"))),
            },
            None if light.is_on => {
                return Err(invalid("a light that is on needs an effect".to_owned()));
            }
            // The effect it had may be one with a color.
            None => (&[][..], true),
        };
        match light.direction {
            Some(direction) if !directions.contains(&direction) => {
                return Err(invalid(format!("the effect does not go {direction}")));
            }
            None if !directions.is_empty() => {
                return Err(invalid("the effect needs a direction".to_owned()));
            }
            _ => {}
        }
        if has_color && light.color == StoredColor::Unknown {
            return Err(invalid("the color of the light is unknown".to_owned()));
        }
        Ok(())
    }
}

/// Returns the error for a light that cannot be used because of `reason`.
fn invalid(reason: String) -> Error {
    Error::InvalidValue {
        setting: SettingKind::StoredLight,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EFFECTS: StoredEffects = StoredEffects {
        effects: &[
            EffectOptions {
                effect: StoredEffect::Static,
                has_speed: false,
                directions: &[],
                has_color: true,
            },
            EffectOptions {
                effect: StoredEffect::Wave,
                has_speed: true,
                directions: &[Direction::Right, Direction::Left],
                has_color: true,
            },
            EffectOptions {
                effect: StoredEffect::ColorCycle,
                has_speed: true,
                directions: &[],
                has_color: false,
            },
        ],
        brightness_step: 20,
        key_colors: false,
    };

    fn light(text: &str) -> StoredLight {
        text.parse().unwrap()
    }

    /// Returns the reason of a refused value.
    fn refusal(result: Result<()>) -> String {
        match result {
            Err(Error::InvalidValue {
                setting: SettingKind::StoredLight,
                reason,
            }) => reason,
            other => panic!("unexpected result: {other:?}"),
        }
    }

    #[test]
    fn stored_light_text_round_trips_for_every_effect_and_color() {
        let colors = [
            StoredColor::Rainbow,
            StoredColor::One(RgbColor::new(0x00, 0xCC, 0xFF)),
            StoredColor::Unknown,
        ];
        let effects = StoredEffect::ALL.into_iter().map(Some).chain([None]);
        for effect in effects {
            for color in colors {
                for direction in Direction::ALL.into_iter().map(Some).chain([None]) {
                    for is_on in [true, false] {
                        let light = StoredLight {
                            is_on,
                            effect,
                            brightness: Brightness::new(60).unwrap(),
                            speed: LightSpeed::DEFAULT,
                            direction,
                            color,
                        };

                        let text = light.to_string();

                        assert_eq!(text.parse::<StoredLight>().unwrap(), light, "{text}");
                    }
                }
            }
        }
    }

    #[test]
    fn stored_light_text_is_one_line_of_words() {
        let wave = StoredLight {
            is_on: true,
            effect: Some(StoredEffect::Wave),
            brightness: Brightness::FULL,
            speed: LightSpeed::DEFAULT,
            direction: Some(Direction::Right),
            color: StoredColor::Rainbow,
        };
        let off = StoredLight {
            is_on: false,
            effect: None,
            brightness: Brightness::new(60).unwrap(),
            speed: LightSpeed::DEFAULT,
            direction: None,
            color: StoredColor::One(RgbColor::new(0x00, 0xCC, 0xFF)),
        };

        assert_eq!(wave.to_string(), "on wave 100 3 right rainbow");
        assert_eq!(off.to_string(), "off - 60 3 - 00ccff");
    }

    #[test]
    fn stored_light_with_bad_text_is_rejected() {
        for bad in [
            "",
            "on",
            "on wave 100 3 right",
            "on wave 100 3 right rainbow more",
            "yes wave 100 3 right rainbow",
            "on laser 100 3 right rainbow",
            "on wave 101 3 right rainbow",
            "on wave 300 3 right rainbow",
            "on wave full 3 right rainbow",
            "on wave 100 0 right rainbow",
            "on wave 100 6 right rainbow",
            "on wave 100 - right rainbow",
            "on wave 100 3 sideways rainbow",
            "on wave 100 3 right red",
            "on wave 100 3 right -",
        ] {
            let result = bad.parse::<StoredLight>();

            assert!(
                matches!(
                    result,
                    Err(Error::InvalidValue {
                        setting: SettingKind::StoredLight,
                        ..
                    })
                ),
                "unexpected result for {bad:?}: {result:?}"
            );
        }
    }

    #[test]
    fn light_speed_takes_1_to_5() {
        for value in 1..=5 {
            assert_eq!(LightSpeed::new(value).unwrap().get(), value);
        }
        for value in [0, 6, u8::MAX] {
            let reason = refusal(LightSpeed::new(value).map(|_| ()));

            assert_eq!(reason, format!("speed {value} is outside 1..=5"));
        }
        assert_eq!(LightSpeed::ALL.map(LightSpeed::get), [1, 2, 3, 4, 5]);
        assert_eq!(LightSpeed::DEFAULT.get(), 3);
    }

    #[test]
    fn five_effects_follow_the_keys() {
        let following: Vec<_> = StoredEffect::ALL
            .into_iter()
            .filter(|effect| effect.follows_keys())
            .collect();

        assert_eq!(
            following,
            [
                StoredEffect::KeyLight,
                StoredEffect::KeyDark,
                StoredEffect::Rings,
                StoredEffect::Explode,
                StoredEffect::Launch,
            ]
        );
    }

    #[test]
    fn check_accepts_what_the_device_offers() {
        for text in [
            "on wave 100 3 right rainbow",
            "on wave 20 1 left 00ccff",
            "off wave 100 3 right rainbow",
            "on static 60 3 - 00ccff",
            "on color_cycle 100 5 - unknown",
            "off - 60 3 - rainbow",
            "on key_colors 40 3 - rainbow",
            "on key_colors 40 3 - unknown",
        ] {
            let result = EFFECTS.check(light(text));

            assert!(result.is_ok(), "{text}: {result:?}");
        }
    }

    #[test]
    fn check_refuses_what_the_device_does_not_take() {
        for (text, expected) in [
            (
                "on wave 0 3 right rainbow",
                "brightness 0% is not a step of 20% above 0%",
            ),
            (
                "on wave 50 3 right rainbow",
                "brightness 50% is not a step of 20% above 0%",
            ),
            (
                "on flowing 100 3 right rainbow",
                "the device does not offer flowing",
            ),
            (
                "off flowing 100 3 right rainbow",
                "the device does not offer flowing",
            ),
            ("on - 100 3 - rainbow", "a light that is on needs an effect"),
            ("on wave 100 3 up rainbow", "the effect does not go up"),
            (
                "on static 100 3 right rainbow",
                "the effect does not go right",
            ),
            (
                "on key_colors 100 3 right rainbow",
                "the effect does not go right",
            ),
            ("on wave 100 3 - rainbow", "the effect needs a direction"),
            (
                "on wave 100 3 right unknown",
                "the color of the light is unknown",
            ),
            (
                "off wave 100 3 right unknown",
                "the color of the light is unknown",
            ),
            ("off - 100 3 - unknown", "the color of the light is unknown"),
        ] {
            let reason = refusal(EFFECTS.check(light(text)));

            assert_eq!(reason, expected, "{text}");
        }
    }

    #[test]
    fn check_without_a_brightness_step_refuses_every_light() {
        let effects = StoredEffects {
            brightness_step: 0,
            ..EFFECTS
        };

        assert!(effects.check(light("on wave 100 3 right rainbow")).is_err());
    }
}
