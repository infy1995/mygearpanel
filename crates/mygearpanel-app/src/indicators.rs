//! Indicators of a keyboard that MyGearPanel controls: keys that show a state
//! over the user's colors and effects.
//!
//! Pure rules: which key an indicator is on, its color and how the choice is
//! written in `app.ini`. The device worker knows the states.

use std::collections::BTreeSet;
use std::convert::Infallible;
use std::fmt;
use std::str::FromStr;

use mygearpanel_core::{ControlCapabilities, KeyboardLayout, LightFrame, PartId, RgbColor};

use crate::key_actions::{CAPS_LOCK, code_of, key_parts};

/// Something that a key can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Indicator {
    /// Capital letters are on.
    CapsLock,
    /// The shortcuts are locked.
    ShortcutLock,
}

impl Indicator {
    /// Every indicator in the order of the page.
    pub const ALL: [Self; 2] = [Self::CapsLock, Self::ShortcutLock];

    const fn as_key(self) -> &'static str {
        match self {
            Self::CapsLock => "caps_lock",
            Self::ShortcutLock => "shortcut_lock",
        }
    }

    /// Returns the color that the key has while the state is on.
    #[must_use]
    pub const fn color(self) -> RgbColor {
        match self {
            Self::CapsLock => RgbColor::new(0xFF, 0xFF, 0xFF),
            Self::ShortcutLock => RgbColor::new(0xFF, 0x00, 0x00),
        }
    }

    /// Returns the part of a keyboard with `layout` that shows it; `None` if
    /// there is none.
    #[must_use]
    pub fn part(self, layout: &KeyboardLayout) -> Option<PartId> {
        match self {
            Self::CapsLock => key_parts(layout)
                .map(|part| part.id)
                .find(|&part| code_of(part) == Some(CAPS_LOCK)),
            Self::ShortcutLock => layout.lock_button,
        }
    }

    /// Tells whether a keyboard with `layout`, on which a program can run
    /// `can`, has a part for it and tells the state.
    #[must_use]
    pub fn is_offered(self, layout: &KeyboardLayout, can: ControlCapabilities) -> bool {
        let is_known = match self {
            Self::CapsLock => can.typing,
            Self::ShortcutLock => can.shortcut_lock,
        };
        is_known && self.part(layout).is_some()
    }
}

/// Which states are on now.
///
/// They belong in no log, so [`fmt::Debug`] leaves them out.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct IndicatorStates {
    /// Whether capital letters are on.
    pub caps_lock: bool,
    /// Whether the shortcuts are locked.
    pub shortcut_lock: bool,
}

impl IndicatorStates {
    const fn is_on(self, indicator: Indicator) -> bool {
        match indicator {
            Indicator::CapsLock => self.caps_lock,
            Indicator::ShortcutLock => self.shortcut_lock,
        }
    }
}

impl fmt::Debug for IndicatorStates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IndicatorStates")
    }
}

/// The indicators that the user wants to see.
///
/// Words of a newer version are kept, so they are not lost when this one
/// writes the file.
///
/// # Examples
///
/// ```
/// use mygearpanel_app::indicators::{Indicator, Indicators};
///
/// let usual = Indicators::default();
/// assert!(!usual.has(Indicator::CapsLock));
///
/// let both = usual.with(Indicator::CapsLock, true);
///
/// assert_eq!(both.to_string(), "caps_lock shortcut_lock");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indicators {
    chosen: BTreeSet<Indicator>,
    unknown: BTreeSet<String>,
}

impl Indicators {
    /// Tells whether the user wants to see `indicator`.
    #[must_use]
    pub fn has(&self, indicator: Indicator) -> bool {
        self.chosen.contains(&indicator)
    }

    /// Returns the same choice with `indicator` switched on or off.
    #[must_use]
    pub fn with(mut self, indicator: Indicator, is_on: bool) -> Self {
        if is_on {
            self.chosen.insert(indicator);
        } else {
            self.chosen.remove(&indicator);
        }
        self
    }

    /// Paints the chosen indicators that are on in `states` over `frame`, the
    /// lights of a keyboard with `layout`.
    pub fn paint(&self, layout: &KeyboardLayout, states: IndicatorStates, frame: &mut LightFrame) {
        for &indicator in self.chosen.iter().filter(|&&one| states.is_on(one)) {
            if let Some(part) = indicator.part(layout) {
                frame.set(part, indicator.color());
            }
        }
    }
}

/// The lock was always shown, so it stays without a choice of the user.
impl Default for Indicators {
    fn default() -> Self {
        Self {
            chosen: [Indicator::ShortcutLock].into(),
            unknown: BTreeSet::new(),
        }
    }
}

/// As in `app.ini`: `caps_lock shortcut_lock`, or nothing.
impl fmt::Display for Indicators {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let chosen = self.chosen.iter().map(|indicator| indicator.as_key());
        let words: Vec<&str> = chosen
            .chain(self.unknown.iter().map(String::as_str))
            .collect();
        f.write_str(&words.join(" "))
    }
}

impl FromStr for Indicators {
    type Err = Infallible;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut read = Self {
            chosen: BTreeSet::new(),
            unknown: BTreeSet::new(),
        };
        for word in text.split_whitespace() {
            let mut all = Indicator::ALL.into_iter();
            if let Some(indicator) = all.find(|indicator| indicator.as_key() == word) {
                read.chosen.insert(indicator);
            } else {
                read.unknown.insert(word.to_owned());
            }
        }
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::K100_LAYOUT;

    use super::*;

    const ALL_ON: IndicatorStates = IndicatorStates {
        caps_lock: true,
        shortcut_lock: true,
    };

    #[test]
    fn indicators_round_trip_with_words_of_a_newer_version() {
        for text in ["", "caps_lock", "shortcut_lock", "caps_lock num_lock"] {
            let Ok(indicators) = text.parse::<Indicators>();

            assert_eq!(indicators.to_string(), text);
        }
        let Ok(newer) = "num_lock caps_lock".parse::<Indicators>();
        let changed = newer
            .with(Indicator::CapsLock, false)
            .with(Indicator::ShortcutLock, true);
        assert_eq!(changed.to_string(), "shortcut_lock num_lock");
    }

    #[test]
    fn indicators_lie_on_the_keys_of_the_keyboard() {
        assert_eq!(Indicator::CapsLock.part(&K100_LAYOUT), Some(PartId(57)));
        assert_eq!(
            Indicator::ShortcutLock.part(&K100_LAYOUT),
            Some(PartId(114))
        );
    }

    #[test]
    fn indicators_paint_only_what_is_chosen_and_on() {
        let blue = RgbColor::new(0, 0, 255);
        let (caps_lock, lock) = (PartId(57), PartId(114));
        let painted = |indicators: &Indicators, states| {
            let mut frame = LightFrame::filled(blue);
            indicators.paint(&K100_LAYOUT, states, &mut frame);
            (frame.color(caps_lock), frame.color(lock))
        };
        let (white, red) = (Indicator::CapsLock.color(), Indicator::ShortcutLock.color());
        let usual = Indicators::default();
        let both = usual.clone().with(Indicator::CapsLock, true);

        assert_eq!(painted(&usual, ALL_ON), (blue, red));
        assert_eq!(painted(&both, ALL_ON), (white, red));
        assert_eq!(painted(&both, IndicatorStates::default()), (blue, blue));
    }

    #[test]
    fn indicator_states_are_not_told_by_debug() {
        let text = format!("{ALL_ON:?}");

        assert_eq!(text, "IndicatorStates");
    }
}
