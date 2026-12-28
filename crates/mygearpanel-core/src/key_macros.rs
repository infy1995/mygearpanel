//! [`KeyMacro`]: the macros that a keyboard stores and plays itself.

use std::collections::BTreeSet;
use std::fmt;
use std::time::Duration;

use crate::{Error, KeyUsage, StoredKeys};

/// The number of a macro in the keyboard, counted from 0. A key names the macro that it
/// plays by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MacroId(pub u8);

/// How often a key plays its macro when it is played several times: 2 to 255.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlayCount(u8);

impl PlayCount {
    /// The smallest number.
    pub const MIN: Self = Self(2);
    /// The biggest number.
    pub const MAX: Self = Self(u8::MAX);

    /// Returns the number of times, or `None` if `count` is below [`Self::MIN`]: once is
    /// [`MacroPlay::Once`].
    ///
    /// # Examples
    ///
    /// ```
    /// use mygearpanel_core::PlayCount;
    ///
    /// assert_eq!(PlayCount::new(3).map(PlayCount::get), Some(3));
    /// assert_eq!(PlayCount::new(1), None);
    /// ```
    #[must_use]
    pub const fn new(count: u8) -> Option<Self> {
        if count >= Self::MIN.0 {
            Some(Self(count))
        } else {
            None
        }
    }

    /// Returns the number.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// How a key plays its macro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MacroPlay {
    /// Once for each press.
    Once,
    /// Several times for each press.
    Times(PlayCount),
    /// Over and over until the key is pressed again.
    UntilPressed,
}

/// A key that goes down or up in a [`KeyMacro`].
///
/// [`fmt::Debug`] tells nothing about it: it is what the user typed.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacroEvent {
    /// The key.
    pub key: KeyUsage,
    /// Whether it goes down.
    pub is_down: bool,
    /// How long the keyboard waits before the next event, in real time. The driver
    /// stores the nearest time that the keyboard can keep.
    pub pause_after: Duration,
}

impl fmt::Debug for MacroEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MacroEvent")
    }
}

/// A macro in the form in which a keyboard stores it.
///
/// [`fmt::Debug`] tells nothing about what is in it, like that of [`MacroEvent`].
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct KeyMacro {
    /// The keys that go down and up, in their order.
    pub events: Vec<MacroEvent>,
}

impl fmt::Debug for KeyMacro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeyMacro")
    }
}

/// A macro at its place in the keyboard.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MacroSlot {
    /// Its number.
    pub id: MacroId,
    /// Where it starts in the space for macros, in bytes from 0. It takes
    /// [`MacroSpec::len_of`] bytes there.
    pub offset: usize,
    /// What it plays.
    pub contents: KeyMacro,
}

/// How much room a keyboard has for macros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacroSpec {
    /// The bytes for all macros together.
    pub bytes: usize,
    /// How many numbers there are: a [`MacroId`] is below it.
    pub count: u8,
    /// The bytes that each macro takes besides its events.
    pub bytes_per_macro: usize,
    /// The bytes of one event.
    pub bytes_per_event: usize,
}

impl MacroSpec {
    /// Returns how many bytes `contents` takes.
    #[must_use]
    pub const fn len_of(&self, contents: &KeyMacro) -> usize {
        let events = contents.events.len();
        self.bytes_per_macro
            .saturating_add(events.saturating_mul(self.bytes_per_event))
    }
}

/// Whose macros a keyboard holds, compared with those that the caller knows:
/// [`Device::check_macros`](crate::Device::check_macros).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MacroState {
    /// It holds no macro. That is also the answer when the slots before or after the
    /// change are none and the keyboard holds just that. Bytes that no number names may
    /// lie there all the same: they are not always read. After a write that broke off it
    /// is no more finished than [`Self::After`].
    Empty,
    /// Exactly the slots before the change.
    Before,
    /// Exactly the slots after the change, also when they are the same as before.
    ///
    /// After a write that [broke off](MacroWriteError::was_sent) the change is **not
    /// finished** all the same: the end of the write may be missing, which cannot be read,
    /// and the keyboard may forget it.
    /// [`Device::set_macros`](crate::Device::set_macros) has to run again.
    After,
    /// Something that a write of the slots after over those before can leave when it
    /// breaks off: each part that is sent at once is as before or after.
    Mixed,
    /// Anything else, so macros of another program or damaged ones. What is in them is
    /// never told.
    Foreign,
}

/// What is known about the macros that a keyboard holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMacros {
    /// Whose they are.
    pub state: MacroState,
    /// The numbers that have a macro, whoever stored it.
    pub ids: BTreeSet<MacroId>,
}

impl StoredMacros {
    /// Returns the numbers that keys in `layers` name although there is no such macro.
    /// The keyboard may play all macros for such a key.
    #[must_use]
    pub fn missing<'a>(
        &self,
        layers: impl IntoIterator<Item = &'a StoredKeys>,
    ) -> BTreeSet<MacroId> {
        let named = layers.into_iter().flat_map(StoredKeys::macro_ids);
        named.filter(|id| !self.ids.contains(id)).collect()
    }
}

/// Why [`Device::set_macros`](crate::Device::set_macros) failed, and whether that may
/// have changed the keyboard.
#[derive(Debug, thiserror::Error)]
#[error("{error}")]
pub struct MacroWriteError {
    /// What went wrong.
    pub error: Error,
    /// Whether a part of the write was sent. If not, nothing was changed. If so, only
    /// [reading them again](crate::Device::check_macros) tells what the keyboard holds, and
    /// the change is not finished before
    /// [`Device::set_macros`](crate::Device::set_macros) has succeeded, whatever is read.
    pub was_sent: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KeyWork, PartId, StoredWork};

    #[test]
    fn play_count_below_2_is_none() {
        assert_eq!(PlayCount::new(0), None);
        assert_eq!(PlayCount::new(1), None);
        assert_eq!(PlayCount::new(2), Some(PlayCount::MIN));
        assert_eq!(PlayCount::new(255), Some(PlayCount::MAX));
    }

    #[test]
    fn debug_of_a_macro_tells_neither_keys_nor_pauses() {
        let event = MacroEvent {
            key: KeyUsage(0x68),
            is_down: true,
            pause_after: Duration::from_millis(777),
        };
        let slot = MacroSlot {
            id: MacroId(3),
            offset: 12,
            contents: KeyMacro {
                events: vec![event, event],
            },
        };

        assert_eq!(format!("{event:?}"), "MacroEvent");
        assert_eq!(
            format!("{slot:?}"),
            "MacroSlot { id: MacroId(3), offset: 12, contents: KeyMacro }"
        );
    }

    #[test]
    fn len_of_a_macro_counts_its_events() {
        let spec = MacroSpec {
            bytes: 100,
            count: 5,
            bytes_per_macro: 6,
            bytes_per_event: 3,
        };
        let event = MacroEvent {
            key: KeyUsage(0x68),
            is_down: true,
            pause_after: Duration::ZERO,
        };

        let empty = spec.len_of(&KeyMacro::default());
        let two = spec.len_of(&KeyMacro {
            events: vec![event; 2],
        });

        assert_eq!((empty, two), (6, 12));
    }

    #[test]
    fn missing_macros_are_those_that_any_layer_names_without_an_entry() {
        let work = |id| {
            StoredWork::Set(KeyWork::Macro {
                id: MacroId(id),
                play: MacroPlay::Once,
            })
        };
        let plain = StoredKeys {
            works: [(PartId(4), work(1)), (PartId(5), work(2))].into(),
            ..StoredKeys::default()
        };
        let with_fn = StoredKeys {
            other_macros: [MacroId(2), MacroId(9)].into(),
            ..StoredKeys::default()
        };
        let macros = StoredMacros {
            state: MacroState::Foreign,
            ids: [MacroId(1), MacroId(7)].into(),
        };

        assert_eq!(
            macros.missing([&plain, &with_fn]),
            [MacroId(2), MacroId(9)].into()
        );
        assert_eq!(macros.missing([]), BTreeSet::new());
    }
}
