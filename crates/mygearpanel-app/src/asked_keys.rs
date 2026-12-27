//! What was asked of keyboards to do with the keys they store and is not answered yet:
//! pairs of keys and what single keys do. Both stand in one order, because both change
//! the same keys.

use mygearpanel_core::{KeyChange, KeyLayer, PartId};

use crate::devices::PairChange;
use crate::pair_pick::are_same_keys;
use crate::settings_store::DeviceKey;

/// One change of the keys that a keyboard stores.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AskedChange {
    /// One of a pair ([`Command::ChangeKeyPair`](crate::devices::Command::ChangeKeyPair)).
    Pair(PairChange),
    /// One of a single key
    /// ([`Command::ChangeStoredKey`](crate::devices::Command::ChangeStoredKey)).
    Key(KeyChange),
}

impl From<PairChange> for AskedChange {
    fn from(change: PairChange) -> Self {
        Self::Pair(change)
    }
}

impl From<KeyChange> for AskedChange {
    fn from(change: KeyChange) -> Self {
        Self::Key(change)
    }
}

impl AskedChange {
    /// Tells whether it changes `part` on `layer`. A pair is stored without Fn.
    fn touches(self, layer: KeyLayer, part: PartId) -> bool {
        match self {
            Self::Pair(change) => layer == KeyLayer::Plain && change.keys().contains(&part),
            Self::Key(change) => (change.layer, change.part) == (layer, part),
        }
    }

    /// Tells whether both change a key that they have in common.
    fn shares_a_key(self, other: Self) -> bool {
        match self {
            Self::Pair(change) => {
                let mut keys = change.keys().into_iter();
                keys.any(|key| other.touches(KeyLayer::Plain, key))
            }
            Self::Key(change) => other.touches(change.layer, change.part),
        }
    }

    /// Tells whether both are about the same: the same pair, or the same key on the same
    /// layer.
    fn is_about_the_same(self, other: Self) -> bool {
        match (self, other) {
            (Self::Pair(one), Self::Pair(other)) => are_same_keys(one.keys(), other.keys()),
            (Self::Key(_), Self::Key(_)) => self.shares_a_key(other),
            _ => false,
        }
    }

    /// Tells whether `answer` is about this one. What it saw can be that of an older
    /// change whose place it took.
    fn is_answered_by(self, answer: Self) -> bool {
        match (self, answer) {
            (Self::Pair(asked), Self::Pair(answer)) => asked == answer,
            (Self::Key(asked), Self::Key(answer)) => {
                (asked.layer, asked.part, asked.wanted)
                    == (answer.layer, answer.part, answer.wanted)
            }
            _ => false,
        }
    }
}

/// The changes of the keys of all keyboards that wait for an answer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AskedChanges(Vec<(DeviceKey, AskedChange)>);

impl AskedChanges {
    /// Adds `change` for `device`. The device worker drops an older one about the same
    /// without an answer, unless another change of one of its keys waits between them;
    /// that one is dropped here too.
    pub(crate) fn ask(&mut self, device: DeviceKey, change: impl Into<AskedChange>) {
        let change = change.into();
        let mut asked = self.0.iter();
        let newest = asked.rposition(|(key, asked)| *key == device && change.shares_a_key(*asked));
        if let Some(index) = newest.filter(|&index| change.is_about_the_same(self.0[index].1)) {
            self.0.remove(index);
        }
        self.0.push((device, change));
    }

    /// Forgets the oldest change of `device` that `answer` is about: it is done, or not.
    pub(crate) fn answered(&mut self, device: DeviceKey, answer: impl Into<AskedChange>) {
        let answer = answer.into();
        let mut asked = self.0.iter();
        let index = asked.position(|(key, asked)| *key == device && asked.is_answered_by(answer));
        if let Some(index) = index {
            self.0.remove(index);
        }
    }

    /// Keeps only the changes of the devices that `is_there` accepts.
    pub(crate) fn retain(&mut self, is_there: impl Fn(DeviceKey) -> bool) {
        self.0.retain(|(key, _)| is_there(*key));
    }

    /// Returns the changes of `device`, the oldest first.
    pub fn of(&self, device: DeviceKey) -> impl Iterator<Item = AskedChange> + '_ {
        let asked = self.0.iter().filter(move |(key, _)| *key == device);
        asked.map(|&(_, change)| change)
    }

    /// Tells whether nothing waits.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{KeyWork, MediaKey, StoredWork};

    use super::*;

    const KEYBOARD: DeviceKey = DeviceKey::new(1, 2);
    const A: PartId = PartId(4);
    const D: PartId = PartId(7);
    const G: PartId = PartId(10);
    const MUTE: Option<KeyWork> = Some(KeyWork::Media(MediaKey::Mute));

    fn key(layer: KeyLayer, part: PartId, wanted: Option<KeyWork>) -> AskedChange {
        AskedChange::Key(KeyChange {
            layer,
            part,
            seen: StoredWork::Default,
            wanted,
        })
    }

    fn separate(first: PartId, second: PartId) -> AskedChange {
        AskedChange::Pair(PairChange::Separate(first, second))
    }

    #[track_caller]
    fn assert_waiting(asked: &[AskedChange], expected: &[AskedChange]) {
        let mut changes = AskedChanges::default();
        for change in asked {
            changes.ask(KEYBOARD, *change);
        }
        assert_eq!(changes.of(KEYBOARD).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn newer_change_of_a_key_replaces_the_older_one_on_its_layer() {
        let first = key(KeyLayer::Plain, A, MUTE);
        let with_fn = key(KeyLayer::WithFn, A, MUTE);
        let last = key(KeyLayer::Plain, A, None);

        assert_waiting(&[first, with_fn, last], &[with_fn, last]);
        let other = key(KeyLayer::Plain, G, MUTE);
        assert_waiting(&[first, other, last], &[other, last]);
    }

    #[test]
    fn change_of_a_pair_between_two_of_its_key_keeps_both() {
        let first = key(KeyLayer::Plain, A, MUTE);
        let last = key(KeyLayer::Plain, A, None);
        let pair = separate(A, D);

        assert_waiting(&[first, pair, last], &[first, pair, last]);
        assert_waiting(&[pair, first, pair], &[pair, first, pair]);
        // Pairs are stored without Fn.
        let first = key(KeyLayer::WithFn, A, MUTE);
        let last = key(KeyLayer::WithFn, A, None);
        assert_waiting(&[first, pair, last], &[pair, last]);
    }

    #[test]
    fn newer_change_of_a_pair_replaces_the_older_one_in_either_order() {
        assert_waiting(&[separate(A, D), separate(D, A)], &[separate(D, A)]);
        let all = [separate(A, D), separate(D, G), separate(A, D)];
        assert_waiting(&all, &all);
    }

    #[test]
    fn answer_counts_for_the_oldest_change_whatever_it_saw() {
        let asked = [
            key(KeyLayer::Plain, A, MUTE),
            separate(A, D),
            key(KeyLayer::Plain, A, MUTE),
        ];
        let mut changes = AskedChanges::default();
        for change in asked {
            changes.ask(KEYBOARD, change);
        }

        let answer = KeyChange {
            layer: KeyLayer::Plain,
            part: A,
            seen: StoredWork::Reset,
            wanted: MUTE,
        };
        changes.answered(DeviceKey::new(1, 3), answer);
        changes.answered(KEYBOARD, answer);

        assert_eq!(changes.of(KEYBOARD).collect::<Vec<_>>(), asked[1..]);
    }
}
