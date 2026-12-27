//! The pairs of keys that a keyboard stores, as its page shows them: what the keyboard
//! has, with what was asked of it and is not answered yet, and which of it is picked.
//!
//! Picking changes nothing on the keyboard.

use std::collections::BTreeSet;

use mygearpanel_core::{KeyLayer, KeyPairs, KeyboardLayout, PairRule, PartId};
use mygearpanel_ui::widget::MapPick;

use crate::asked_keys::AskedChange;
use crate::devices::PairChange;
use crate::key_actions::key_parts;

/// Something the user did with the pairs of keys that changes nothing on the keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairsMsg {
    /// Picked something on the drawing.
    Pick(MapPick),
    /// Picked these two keys with the button of their pair.
    PickPair([PartId; 2]),
    /// Shows what this key does on the tab with the keys.
    OpenKey(PartId),
}

/// Tells whether both are the same two keys, in either order.
pub(crate) fn are_same_keys(some: [PartId; 2], others: [PartId; 2]) -> bool {
    let [first, second] = others;
    some == others || some == [second, first]
}

/// A pair of keys on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ShownPair {
    /// The first and the second key.
    pub keys: [PartId; 2],
    /// What works while both are held; `None` if the pair was stored only in part.
    pub rule: Option<PairRule>,
}

impl ShownPair {
    /// Tells whether it is about `keys`, in either order.
    fn has(self, keys: [PartId; 2]) -> bool {
        are_same_keys(self.keys, keys)
    }
}

/// All pairs of keys that the page of a keyboard shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShownPairs {
    pairs: Vec<ShownPair>,
    /// The keys that cannot be in one.
    taken: BTreeSet<PartId>,
    /// The most whole pairs that the keyboard stores.
    most: u8,
}

impl ShownPairs {
    /// Creates the pairs `stored` in a keyboard that has room for `most`, with what was
    /// `asked` for in their place, the oldest first. Two halves of one pair are one
    /// entry.
    pub fn new(stored: &KeyPairs, most: u8, asked: impl IntoIterator<Item = AskedChange>) -> Self {
        let whole = stored.pairs.iter().map(|pair| ShownPair {
            keys: [pair.first, pair.second],
            rule: Some(pair.rule),
        });
        let mut shown = Self {
            pairs: whole.collect(),
            taken: stored.taken.clone(),
            most,
        };
        for half in &stored.halves {
            let keys = [half.key, half.partner];
            if shown.of(keys).is_none() {
                shown.pairs.push(ShownPair { keys, rule: None });
            }
        }
        for change in asked {
            match change {
                AskedChange::Pair(change) => shown.apply(change),
                // A key with other work cannot be in one.
                AskedChange::Key(change) => {
                    if change.layer == KeyLayer::Plain && change.wanted.is_some() {
                        shown.taken.insert(change.part);
                    }
                }
            }
        }
        shown
    }

    /// Returns the pairs in the order of the keyboard, new ones last.
    pub fn all(&self) -> &[ShownPair] {
        &self.pairs
    }

    /// Returns the pair of `keys`, in either order.
    pub fn of(&self, keys: [PartId; 2]) -> Option<ShownPair> {
        self.pairs.iter().copied().find(|pair| pair.has(keys))
    }

    /// Returns the pair that `key` is in.
    pub fn with(&self, key: PartId) -> Option<ShownPair> {
        let mut pairs = self.pairs.iter();
        pairs.find(|pair| pair.keys.contains(&key)).copied()
    }

    /// Tells whether `change` would leave everything as it is.
    pub fn has_already(&self, change: PairChange) -> bool {
        let shown = self.of(change.keys());
        match change {
            PairChange::Set(pair) => shown
                .is_some_and(|shown| shown.keys == change.keys() && shown.rule == Some(pair.rule)),
            PairChange::Separate(..) => shown.is_none(),
        }
    }

    /// Shows `change` as done.
    fn apply(&mut self, change: PairChange) {
        match change {
            PairChange::Set(pair) => {
                let new = ShownPair {
                    keys: change.keys(),
                    rule: Some(pair.rule),
                };
                let mut pairs = self.pairs.iter_mut();
                match pairs.find(|old| old.has(new.keys)) {
                    Some(old) => *old = new,
                    None => self.pairs.push(new),
                }
            }
            PairChange::Separate(..) => self.pairs.retain(|pair| !pair.has(change.keys())),
        }
    }

    /// Returns why `key` cannot start a new pair, if it cannot.
    fn refusal(&self, key: PartId) -> Option<Refusal> {
        if !self.is_free(key) {
            Some(Refusal::Key(key))
        } else if self.is_full() {
            Some(Refusal::Full)
        } else {
            None
        }
    }

    /// Tells whether there is no room for one more pair.
    fn is_full(&self) -> bool {
        let whole = self.pairs.iter().filter(|pair| pair.rule.is_some());
        whole.count() >= usize::from(self.most)
    }

    /// Tells whether `key` can be in a new pair.
    fn is_free(&self, key: PartId) -> bool {
        self.with(key).is_none() && !self.taken.contains(&key)
    }
}

/// Why the last click on the drawing picked nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// This key cannot be in a pair.
    Key(PartId),
    /// The keyboard stores no more pairs.
    Full,
}

/// Which keys are picked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PickedKeys {
    /// None.
    #[default]
    None,
    /// The first key of a new pair.
    One(PartId),
    /// A pair, stored or new.
    Pair([PartId; 2]),
}

impl PickedKeys {
    /// Returns the picked keys in their order.
    const fn as_slice(&self) -> &[PartId] {
        match self {
            Self::None => &[],
            Self::One(key) => std::slice::from_ref(key),
            Self::Pair(keys) => keys,
        }
    }
}

/// The keys picked on the drawing of the selected keyboard to make a pair of them, or
/// the pair picked there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PairPick {
    keys: PickedKeys,
    refusal: Option<Refusal>,
    cursor: Option<usize>,
}

impl PairPick {
    /// Returns the picked keys.
    pub(crate) const fn keys(self) -> PickedKeys {
        self.keys
    }

    /// Returns why the last click picked nothing.
    pub(crate) const fn refusal(self) -> Option<Refusal> {
        self.refusal
    }

    /// Returns where the arrow keys are on the drawing.
    pub(crate) const fn cursor(self) -> Option<usize> {
        self.cursor
    }

    /// Tells whether `key` is picked.
    pub(crate) fn has(self, key: PartId) -> bool {
        self.keys.as_slice().contains(&key)
    }

    /// Picks the pair of `keys`.
    pub(crate) const fn pick_pair(&mut self, keys: [PartId; 2]) {
        self.keys = PickedKeys::Pair(keys);
        self.refusal = None;
    }

    /// Drops what is picked.
    pub(crate) const fn clear(&mut self) {
        self.keys = PickedKeys::None;
        self.refusal = None;
    }

    /// Follows the user on the drawing of `layout`, which shows `pairs`.
    pub(crate) fn pick(&mut self, layout: &KeyboardLayout, pairs: &ShownPairs, pick: &MapPick) {
        let index = match pick {
            // One key at a time: a frame is a click that slipped.
            MapPick::Part(index)
            | MapPick::Frame {
                start: Some(index), ..
            } => *index,
            MapPick::Frame { start: None, .. } => return,
            MapPick::Cursor(index) => {
                self.cursor = Some(*index);
                return;
            }
            MapPick::Clear => return self.clear(),
        };
        if let Some(part) = key_parts(layout).nth(index) {
            self.cursor = Some(index);
            self.click(part.id, pairs);
        }
    }

    /// Keeps what is picked true after `pairs` changed: a key that got into a pair
    /// picks that pair, and one that cannot be in one any more is dropped.
    pub(crate) fn follow(&mut self, pairs: &ShownPairs) {
        let picked = self.keys.as_slice();
        let is_stored = matches!(self.keys, PickedKeys::Pair(keys) if pairs.of(keys).is_some());
        if !is_stored && !picked.iter().all(|&key| pairs.is_free(key)) {
            let pair = picked.iter().find_map(|&key| pairs.with(key));
            self.keys = pair.map_or(PickedKeys::None, |pair| PickedKeys::Pair(pair.keys));
        }
        self.refusal = self.refusal.filter(|refusal| match *refusal {
            Refusal::Key(key) => !pairs.is_free(key),
            Refusal::Full => pairs.is_full(),
        });
    }

    /// Picks `key`, or drops the pick if it is a picked one. After a whole pair the
    /// next click starts anew.
    fn click(&mut self, key: PartId, pairs: &ShownPairs) {
        self.refusal = None;
        if self.has(key) {
            self.keys = PickedKeys::None;
        } else if let Some(pair) = pairs.with(key) {
            self.keys = PickedKeys::Pair(pair.keys);
        } else if let PickedKeys::One(first) = self.keys {
            if pairs.is_free(key) {
                self.keys = PickedKeys::Pair([first, key]);
            } else {
                self.refusal = Some(Refusal::Key(key));
            }
        } else {
            self.refusal = pairs.refusal(key);
            self.keys = match self.refusal {
                Some(_) => PickedKeys::None,
                None => PickedKeys::One(key),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{HalfPair, KeyPair};
    use mygearpanel_devices::ALU104_LAYOUT as LAYOUT;

    use super::*;

    const A: PartId = PartId(4);
    const B: PartId = PartId(5);
    const D: PartId = PartId(7);
    const F: PartId = PartId(9);
    const PAUSE: PartId = PartId(72);
    const FN: PartId = PartId(0xF0);
    const VOLUME_UP: PartId = PartId(0xF4);
    /// The most pairs in these tests.
    const MOST: u8 = 2;

    fn pair(first: PartId, second: PartId, rule: PairRule) -> KeyPair {
        KeyPair {
            first,
            second,
            rule,
        }
    }

    /// Returns `pairs` of a keyboard whose Pause does something else.
    fn stored(pairs: &[KeyPair]) -> KeyPairs {
        KeyPairs {
            pairs: pairs.to_vec(),
            halves: Vec::new(),
            taken: BTreeSet::from([PAUSE, FN, VOLUME_UP]),
        }
    }

    fn shown(pairs: &[KeyPair]) -> ShownPairs {
        ShownPairs::new(&stored(pairs), MOST, [])
    }

    fn index_of(key: PartId) -> usize {
        key_parts(&LAYOUT).position(|part| part.id == key).unwrap()
    }

    /// Clicks `keys` one after the other.
    fn clicked(pick: &mut PairPick, pairs: &ShownPairs, keys: &[PartId]) -> PickedKeys {
        for &key in keys {
            let click = MapPick::Part(index_of(key));
            pick.pick(&LAYOUT, pairs, &click);
        }
        pick.keys()
    }

    fn after_clicks(pairs: &ShownPairs, keys: &[PartId]) -> PickedKeys {
        clicked(&mut PairPick::default(), pairs, keys)
    }

    #[test]
    fn two_free_keys_are_picked_as_a_new_pair() {
        let pairs = shown(&[]);

        assert_eq!(after_clicks(&pairs, &[A]), PickedKeys::One(A));
        assert_eq!(after_clicks(&pairs, &[A, D]), PickedKeys::Pair([A, D]));
        assert_eq!(after_clicks(&pairs, &[A, D, F]), PickedKeys::One(F));
    }

    #[test]
    fn key_of_a_pair_picks_that_pair_also_as_the_second_key() {
        let pairs = shown(&[pair(A, D, PairRule::First)]);

        for keys in [&[A][..], &[D], &[F, D], &[B, F, A]] {
            assert_eq!(after_clicks(&pairs, keys), PickedKeys::Pair([A, D]));
        }
    }

    #[test]
    fn picked_key_clicked_again_and_escape_drop_the_pick() {
        let pairs = shown(&[pair(A, D, PairRule::First)]);

        for keys in [&[B, B][..], &[B, F, F], &[A, D]] {
            assert_eq!(after_clicks(&pairs, keys), PickedKeys::None);
        }
        for keys in [&[B][..], &[B, F], &[A], &[PAUSE]] {
            let mut pick = PairPick::default();
            clicked(&mut pick, &pairs, keys);
            pick.pick(&LAYOUT, &pairs, &MapPick::Clear);
            assert_eq!((pick.keys(), pick.refusal()), (PickedKeys::None, None));
        }
    }

    #[test]
    fn drag_counts_as_its_first_key_and_the_cursor_picks_nothing() {
        let pairs = shown(&[]);
        let mut pick = PairPick::default();
        let frame = |start| MapPick::Frame {
            start,
            parts: vec![index_of(A), index_of(D)],
        };

        pick.pick(&LAYOUT, &pairs, &frame(None));
        assert_eq!(pick.keys(), PickedKeys::None, "it began between the keys");
        pick.pick(&LAYOUT, &pairs, &frame(Some(index_of(D))));
        assert_eq!(pick.keys(), PickedKeys::One(D));
        assert_eq!(pick.cursor(), Some(index_of(D)));

        pick.pick(&LAYOUT, &pairs, &MapPick::Cursor(index_of(F)));
        assert_eq!(pick.keys(), PickedKeys::One(D));
        assert_eq!(pick.cursor(), Some(index_of(F)));
    }

    #[test]
    fn key_that_cannot_be_paired_is_refused_and_leaves_the_first_key() {
        let pairs = shown(&[]);

        for key in [PAUSE, FN, VOLUME_UP] {
            let mut pick = PairPick::default();
            assert_eq!(clicked(&mut pick, &pairs, &[key]), PickedKeys::None);
            assert_eq!(pick.refusal(), Some(Refusal::Key(key)));
            assert_eq!(clicked(&mut pick, &pairs, &[A, key]), PickedKeys::One(A));
            assert_eq!(pick.refusal(), Some(Refusal::Key(key)));

            assert_eq!(clicked(&mut pick, &pairs, &[D]), PickedKeys::Pair([A, D]));
            assert_eq!(pick.refusal(), None);
            assert_eq!(clicked(&mut pick, &pairs, &[key]), PickedKeys::None);
        }
    }

    #[test]
    fn free_key_starts_no_pair_when_there_is_no_room() {
        let full = [pair(A, D, PairRule::First), pair(B, F, PairRule::Latest)];
        let mut pick = PairPick::default();
        let pairs = shown(&full);
        let free = PartId(20);

        assert_eq!(clicked(&mut pick, &pairs, &[free]), PickedKeys::None);
        assert_eq!(pick.refusal(), Some(Refusal::Full));
        assert_eq!(clicked(&mut pick, &pairs, &[A]), PickedKeys::Pair([A, D]));
        assert_eq!(pick.refusal(), None);

        // A pair that is being taken apart leaves room.
        let pairs = ShownPairs::new(&stored(&full), MOST, [PairChange::Separate(A, D).into()]);
        assert_eq!(after_clicks(&pairs, &[free]), PickedKeys::One(free));
    }

    #[test]
    fn halves_of_the_same_keys_are_one_pair_without_a_rule() {
        let half = |key, partner| HalfPair { key, partner };
        let mut stored = stored(&[pair(B, F, PairRule::Latest)]);
        stored.halves = vec![half(A, D), half(D, A), half(PartId(20), PartId(21))];

        let pairs = ShownPairs::new(&stored, MOST, []);

        let shown: Vec<_> = pairs.all().iter().map(|it| (it.keys, it.rule)).collect();
        let expected = [
            ([B, F], Some(PairRule::Latest)),
            ([A, D], None),
            ([PartId(20), PartId(21)], None),
        ];
        assert_eq!(shown, expected);
        assert_eq!(
            after_clicks(&pairs, &[PartId(21)]),
            PickedKeys::Pair([PartId(20), PartId(21)]),
            "the key that holds nothing"
        );
    }

    #[test]
    fn asked_changes_are_shown_in_their_order() {
        let stored = stored(&[pair(A, D, PairRule::First), pair(B, F, PairRule::Latest)]);
        let shown = |asked: &[PairChange]| {
            let pairs = ShownPairs::new(&stored, MOST, asked.iter().map(|&it| it.into()));
            let pairs = pairs.all().iter();
            pairs.map(|it| (it.keys, it.rule)).collect::<Vec<_>>()
        };
        let other = ([B, F], Some(PairRule::Latest));

        let neither = PairChange::Set(pair(A, D, PairRule::Neither));
        let changed = ([A, D], Some(PairRule::Neither));
        assert_eq!(shown(&[neither]), [changed, other], "at its place");
        let apart = PairChange::Separate(D, A);
        assert_eq!(shown(&[apart]), [other]);
        let new = PairChange::Set(pair(A, PAUSE, PairRule::First));
        let added = ([A, PAUSE], Some(PairRule::First));
        assert_eq!(shown(&[apart, new]), [other, added]);
    }

    #[test]
    fn change_that_is_shown_already_is_told_apart() {
        let pairs = shown(&[pair(A, D, PairRule::First)]);
        let set = |rule| PairChange::Set(pair(A, D, rule));

        assert!(pairs.has_already(set(PairRule::First)));
        assert!(!pairs.has_already(set(PairRule::Second)));
        assert!(!pairs.has_already(PairChange::Separate(D, A)));
        assert!(pairs.has_already(PairChange::Separate(A, F)));
        assert!(!pairs.has_already(PairChange::Set(pair(B, F, PairRule::First))));
    }

    #[test]
    fn pick_follows_what_is_stored() {
        let follow = |clicks: &[PartId], before: &[KeyPair], after: &[KeyPair]| {
            let mut pick = PairPick::default();
            clicked(&mut pick, &shown(before), clicks);
            pick.follow(&shown(after));
            pick.keys()
        };
        let a_and_d = pair(A, D, PairRule::First);

        // Another rule, no pair any more, and just stored.
        let other_rule = pair(A, D, PairRule::Neither);
        for (before, after) in [
            (&[a_and_d][..], &[other_rule][..]),
            (&[a_and_d], &[]),
            (&[], &[a_and_d]),
        ] {
            let clicks: &[PartId] = if before.is_empty() { &[A, D] } else { &[A] };
            assert_eq!(follow(clicks, before, after), PickedKeys::Pair([A, D]));
        }
        // One of the keys is in another pair now.
        let d_and_f = pair(D, F, PairRule::First);
        assert_eq!(follow(&[A, D], &[], &[d_and_f]), PickedKeys::Pair([D, F]));
        assert_eq!(follow(&[D], &[], &[d_and_f]), PickedKeys::Pair([D, F]));
        assert_eq!(follow(&[A], &[], &[d_and_f]), PickedKeys::One(A));
    }

    #[test]
    fn pick_of_a_key_that_got_other_work_is_dropped_and_the_reason_goes_with_its_cause() {
        let mut busy = stored(&[]);
        busy.taken.insert(A);
        let busy = ShownPairs::new(&busy, MOST, []);
        for clicks in [&[A][..], &[D, A]] {
            let mut pick = PairPick::default();
            clicked(&mut pick, &shown(&[]), clicks);
            pick.follow(&busy);
            assert_eq!(pick.keys(), PickedKeys::None);
        }

        let mut pick = PairPick::default();
        clicked(&mut pick, &busy, &[A]);
        pick.follow(&busy);
        assert_eq!(pick.refusal(), Some(Refusal::Key(A)));
        pick.follow(&shown(&[]));
        assert_eq!(pick.refusal(), None);
    }
}
