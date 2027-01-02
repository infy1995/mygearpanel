//! The pairs of keys that a keyboard stores, as its page shows them: what the keyboard
//! has, with what was asked of it and is not answered yet, which of it is shown, and what is
//! picked for a new one.
//!
//! Picking changes nothing on the keyboard.

use std::collections::BTreeSet;

use mygearpanel_core::{KeyLayer, KeyPair, KeyPairs, KeyboardLayout, PairRule, PartId};
use mygearpanel_ui::widget::MapPick;

use crate::asked_keys::AskedChange;
use crate::devices::PairChange;
use crate::key_actions::key_parts;
use crate::picking::{HowMany, Picked, clicked};
use crate::settings_store::DeviceKey;

/// Something the user did with the pairs of keys that changes nothing on the keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairsMsg {
    /// Starts to choose the keys of a new pair.
    New,
    /// Gives up the new pair.
    GiveUp,
    /// Picked something on the drawing for a new pair.
    Pick(MapPick),
    /// Shows the pair of these two keys.
    PickPair([PartId; 2]),
    /// Shows what this key does on the tab with the keys.
    OpenKey(PartId),
    /// Both keys of the pair that is shown came from Windows together for a while: the
    /// keyboard does not hold one back.
    BothArrive,
}

/// Tells whether both are the same two keys, in either order.
pub(crate) fn are_same_keys(some: [PartId; 2], others: [PartId; 2]) -> bool {
    let [first, second] = others;
    some == others || some == [second, first]
}

/// An example of what a pair of keys does, played on its page once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairReplay {
    /// Tells it from every other replay.
    pub number: u64,
    /// The keyboard.
    pub device: DeviceKey,
    /// The pair as it was then. The page plays the example only while it is still the same.
    pub pair: KeyPair,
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
    /// Tells whether it is stored as `pair`.
    pub fn is(self, pair: KeyPair) -> bool {
        self.keys == [pair.first, pair.second] && self.rule == Some(pair.rule)
    }

    /// Returns it as it is stored, if it is stored whole.
    pub fn stored(self) -> Option<KeyPair> {
        let [first, second] = self.keys;
        self.rule.map(|rule| KeyPair {
            first,
            second,
            rule,
        })
    }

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
            PairChange::Set(pair) => shown.is_some_and(|shown| shown.is(pair)),
            PairChange::Separate(..) => shown.is_none(),
        }
    }

    /// Shows `change` as done.
    pub fn apply(&mut self, change: PairChange) {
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

    /// Tells whether there is no room for one more pair.
    pub fn is_full(&self) -> bool {
        let whole = self.pairs.iter().filter(|pair| pair.rule.is_some());
        whole.count() >= usize::from(self.most)
    }

    /// Tells whether `key` can be in a new pair.
    fn is_free(&self, key: PartId) -> bool {
        self.with(key).is_none() && !self.taken.contains(&key)
    }
}

/// Which keys are picked for a new pair.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PickedKeys {
    /// None.
    #[default]
    None,
    /// The first one.
    One(PartId),
    /// Both.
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

/// What is picked for a new pair.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NewPair {
    /// The keys.
    pub keys: PickedKeys,
    /// The key of the last click, if it cannot be in a new pair.
    pub refused: Option<PartId>,
}

impl NewPair {
    /// Tells whether `key` is picked.
    pub fn has(self, key: PartId) -> bool {
        self.keys.as_slice().contains(&key)
    }
}

/// Which pair of keys the page of the selected keyboard shows, or what is picked for a
/// new one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PairPick {
    /// The keys of the pair that was shown last.
    shown: Option<[PartId; 2]>,
    /// Whether a new pair is chosen.
    is_choosing: bool,
    /// The keys picked for it.
    picked: Picked,
    /// The one of them that was picked first.
    first: Option<PartId>,
    /// See [`NewPair::refused`].
    refused: Option<PartId>,
}

impl PairPick {
    /// Returns what is picked for a new pair, while one is chosen.
    pub(crate) fn new_pair(&self) -> Option<NewPair> {
        self.is_choosing.then(|| NewPair {
            keys: self.keys(),
            refused: self.refused,
        })
    }

    /// Returns the picked keys in the order of the clicks.
    fn keys(&self) -> PickedKeys {
        let mut keys = self.picked.parts().iter().copied();
        match (keys.next(), keys.next()) {
            (Some(one), Some(other)) if self.first == Some(other) => PickedKeys::Pair([other, one]),
            (Some(one), Some(other)) => PickedKeys::Pair([one, other]),
            (Some(key), None) => PickedKeys::One(key),
            (None, _) => PickedKeys::None,
        }
    }

    /// Returns where the arrow keys are on the drawing.
    pub(crate) const fn cursor(&self) -> Option<usize> {
        self.picked.cursor()
    }

    /// Returns which of `pairs` is shown: the one picked, or the one that has a key of it
    /// now. Without either it is the first one.
    pub(crate) fn shown_in(&self, pairs: &ShownPairs) -> Option<ShownPair> {
        let picked = self.shown.and_then(|keys| {
            let with_one = || keys.into_iter().find_map(|key| pairs.with(key));
            pairs.of(keys).or_else(with_one)
        });
        picked.or_else(|| pairs.all().first().copied())
    }

    /// Shows the pair of `keys` and gives up a new one.
    pub(crate) fn show(&mut self, keys: [PartId; 2]) {
        self.shown = Some(keys);
        self.give_up();
    }

    /// Starts to choose a new pair, unless `pairs` are as many as the keyboard stores.
    pub(crate) fn start(&mut self, pairs: &ShownPairs) {
        if !pairs.is_full() {
            self.give_up();
            self.is_choosing = true;
        }
    }

    /// Gives up the new pair.
    pub(crate) fn give_up(&mut self) {
        self.is_choosing = false;
        self.picked.pick_only([]);
        self.refused = None;
    }

    /// Takes up the new pair of `keys` again, which the keyboard did not take, if it is
    /// still the last one that was shown.
    pub(crate) fn refused(&mut self, keys: [PartId; 2], pairs: &ShownPairs) {
        if !self.is_choosing && self.shown == Some(keys) && pairs.of(keys).is_none() {
            self.is_choosing = true;
            self.picked.pick_only(keys);
            self.first = Some(keys[0]);
            self.follow(pairs);
        }
    }

    /// Follows the user on the drawing of `layout` while a new pair beside `pairs` is
    /// chosen.
    pub(crate) fn pick(&mut self, layout: &KeyboardLayout, pairs: &ShownPairs, pick: &MapPick) {
        if !self.is_choosing {
            return;
        }
        if *pick == MapPick::Clear {
            return self.give_up();
        }
        let part_of = |index| key_parts(layout).nth(index).map(|part| part.id);
        if let Some(index) = clicked(pick)
            && let Some(key) = part_of(index)
        {
            let is_picked = self.picked.parts().contains(&key);
            self.refused = (!is_picked && !pairs.is_free(key)).then_some(key);
            if self.refused.is_some() {
                if self.picked.parts().len() == 2 {
                    self.picked.pick_only([]);
                }
                self.picked
                    .follow(&MapPick::Cursor(index), HowMany::Two, part_of);
                return;
            }
        }
        self.picked.follow(pick, HowMany::Two, part_of);
        if self.picked.parts().len() == 1 {
            self.first = self.picked.parts().first().copied();
        }
    }

    /// Keeps a new pair possible after `pairs` changed: keys that cannot be in one any
    /// more are dropped, and one that is stored now is shown.
    pub(crate) fn follow(&mut self, pairs: &ShownPairs) {
        if !self.is_choosing {
            return;
        }
        if let PickedKeys::Pair(keys) = self.keys()
            && pairs.of(keys).is_some()
        {
            return self.show(keys);
        }
        if pairs.is_full() {
            return self.give_up();
        }
        if !self.picked.parts().iter().all(|&key| pairs.is_free(key)) {
            self.picked.pick_only([]);
        }
        self.refused = self.refused.filter(|&key| !pairs.is_free(key));
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::HalfPair;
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

    /// Clicks `keys` one after the other on the drawing for a new pair.
    fn clicked(pick: &mut PairPick, pairs: &ShownPairs, keys: &[PartId]) -> PickedKeys {
        for &key in keys {
            let click = MapPick::Part(index_of(key));
            pick.pick(&LAYOUT, pairs, &click);
        }
        pick.new_pair().unwrap().keys
    }

    /// Returns the pick of someone who chooses a new pair beside `pairs`.
    fn choosing(pairs: &ShownPairs) -> PairPick {
        let mut pick = PairPick::default();
        pick.start(pairs);
        pick
    }

    fn after_clicks(pairs: &ShownPairs, keys: &[PartId]) -> PickedKeys {
        clicked(&mut choosing(pairs), pairs, keys)
    }

    fn refused(pick: &PairPick) -> Option<PartId> {
        pick.new_pair().unwrap().refused
    }

    fn shown_keys(pick: &PairPick, pairs: &ShownPairs) -> Option<[PartId; 2]> {
        pick.shown_in(pairs).map(|pair| pair.keys)
    }

    #[test]
    fn two_free_keys_are_picked_as_a_new_pair() {
        let pairs = shown(&[]);

        assert_eq!(after_clicks(&pairs, &[A]), PickedKeys::One(A));
        assert_eq!(after_clicks(&pairs, &[A, D]), PickedKeys::Pair([A, D]));
        assert_eq!(after_clicks(&pairs, &[D, A]), PickedKeys::Pair([D, A]));
        assert_eq!(after_clicks(&pairs, &[A, D, F]), PickedKeys::One(F));
    }

    #[test]
    fn second_click_drops_one_key_of_a_new_pair() {
        let pairs = shown(&[]);

        assert_eq!(after_clicks(&pairs, &[B, B]), PickedKeys::None);
        assert_eq!(after_clicks(&pairs, &[B, F, F]), PickedKeys::One(B));
        assert_eq!(after_clicks(&pairs, &[B, F, B]), PickedKeys::One(F));
        // The key that stayed is the first one now.
        let keys = after_clicks(&pairs, &[B, F, B, A]);
        assert_eq!(keys, PickedKeys::Pair([F, A]));
    }

    #[test]
    fn nothing_is_picked_before_a_new_pair_is_asked_for_and_after_escape() {
        let pairs = shown(&[pair(A, D, PairRule::First)]);
        let mut pick = PairPick::default();
        pick.pick(&LAYOUT, &pairs, &MapPick::Part(index_of(B)));
        assert_eq!(pick, PairPick::default());

        for keys in [&[][..], &[B], &[B, F], &[PAUSE]] {
            let mut pick = choosing(&pairs);
            clicked(&mut pick, &pairs, keys);
            pick.pick(&LAYOUT, &pairs, &MapPick::Clear);
            assert_eq!(pick.new_pair(), None);
            assert_eq!(shown_keys(&pick, &pairs), Some([A, D]));
        }
    }

    #[test]
    fn drag_counts_as_its_first_key_and_the_cursor_picks_nothing() {
        let pairs = shown(&[]);
        let mut pick = choosing(&pairs);
        let frame = |start| MapPick::Frame {
            start,
            parts: vec![index_of(A), index_of(D)],
        };

        pick.pick(&LAYOUT, &pairs, &frame(None));
        assert_eq!(pick, choosing(&pairs), "it began between the keys");
        pick.pick(&LAYOUT, &pairs, &frame(Some(index_of(D))));
        assert_eq!(pick.new_pair().unwrap().keys, PickedKeys::One(D));
        assert_eq!(pick.cursor(), Some(index_of(D)));

        pick.pick(&LAYOUT, &pairs, &MapPick::Cursor(index_of(F)));
        assert_eq!(pick.new_pair().unwrap().keys, PickedKeys::One(D));
        assert_eq!(pick.cursor(), Some(index_of(F)));
    }

    #[test]
    fn key_that_cannot_be_paired_is_refused_and_leaves_the_first_key() {
        let pairs = shown(&[pair(B, F, PairRule::Latest)]);

        for key in [PAUSE, FN, VOLUME_UP, B, F] {
            let mut pick = choosing(&pairs);
            assert_eq!(clicked(&mut pick, &pairs, &[key]), PickedKeys::None);
            assert_eq!(refused(&pick), Some(key));
            assert_eq!(clicked(&mut pick, &pairs, &[A, key]), PickedKeys::One(A));
            assert_eq!(refused(&pick), Some(key));

            assert_eq!(clicked(&mut pick, &pairs, &[D]), PickedKeys::Pair([A, D]));
            assert_eq!(refused(&pick), None);
            assert_eq!(clicked(&mut pick, &pairs, &[key]), PickedKeys::None);
        }
    }

    #[test]
    fn no_new_pair_is_chosen_when_there_is_no_room() {
        let full = [pair(A, D, PairRule::First), pair(B, F, PairRule::Latest)];
        let pairs = shown(&full);
        assert!(pairs.is_full());
        assert_eq!(choosing(&pairs).new_pair(), None);

        // A pair that is being taken apart leaves room.
        let pairs = ShownPairs::new(&stored(&full), MOST, [PairChange::Separate(A, D).into()]);
        let mut pick = choosing(&pairs);
        assert_eq!(clicked(&mut pick, &pairs, &[A]), PickedKeys::One(A));
        pick.follow(&shown(&full));
        assert_eq!(pick.new_pair(), None, "the last room was taken");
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
        let mut pick = choosing(&pairs);
        clicked(&mut pick, &pairs, &[PartId(21)]);
        assert_eq!(
            refused(&pick),
            Some(PartId(21)),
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
    fn pair_that_is_shown_follows_what_is_stored() {
        let a_and_d = pair(A, D, PairRule::First);
        let b_and_f = pair(B, F, PairRule::First);
        let shown_after = |picked: Option<[PartId; 2]>, stored: &[KeyPair]| {
            let mut pick = PairPick::default();
            if let Some(keys) = picked {
                pick.show(keys);
            }
            shown_keys(&pick, &shown(stored))
        };

        assert_eq!(shown_after(None, &[]), None);
        assert_eq!(shown_after(None, &[a_and_d, b_and_f]), Some([A, D]));
        assert_eq!(shown_after(Some([F, B]), &[a_and_d, b_and_f]), Some([B, F]));
        // Gone, and one of its keys is in another pair now.
        assert_eq!(shown_after(Some([B, F]), &[a_and_d]), Some([A, D]));
        let d_and_f = pair(D, F, PairRule::First);
        let other = pair(A, B, PairRule::First);
        assert_eq!(
            shown_after(Some([PAUSE, F]), &[other, d_and_f]),
            Some([D, F])
        );
    }

    #[test]
    fn new_pair_follows_what_is_stored() {
        let follow = |clicks: &[PartId], after: &[KeyPair]| {
            let mut pick = choosing(&shown(&[]));
            clicked(&mut pick, &shown(&[]), clicks);
            pick.follow(&shown(after));
            pick
        };
        let keys = |pick: PairPick| pick.new_pair().unwrap().keys;
        let d_and_f = pair(D, F, PairRule::First);

        assert_eq!(keys(follow(&[A, D], &[])), PickedKeys::Pair([A, D]));
        assert_eq!(keys(follow(&[A], &[d_and_f])), PickedKeys::One(A));
        // One of the keys is in another pair now.
        assert_eq!(keys(follow(&[A, D], &[d_and_f])), PickedKeys::None);
        // Just stored, by another program.
        let stored = follow(&[D, F], &[d_and_f]);
        assert_eq!(stored.new_pair(), None);
        assert_eq!(stored.shown, Some([D, F]));
    }

    #[test]
    fn new_pair_that_was_not_taken_is_chosen_again_unless_the_user_went_on() {
        let pairs = shown(&[pair(B, F, PairRule::First)]);
        let mut pick = PairPick::default();
        pick.show([A, D]);

        let mut again = pick.clone();
        again.refused([A, D], &pairs);
        assert_eq!(again.new_pair().unwrap().keys, PickedKeys::Pair([A, D]));
        let mut turned = PairPick::default();
        turned.show([D, A]);
        turned.refused([D, A], &pairs);
        assert_eq!(turned.new_pair().unwrap().keys, PickedKeys::Pair([D, A]));

        let mut other = pick.clone();
        other.show([B, F]);
        let mut newer = pick.clone();
        newer.start(&pairs);
        for pick in [other, newer] {
            let mut after = pick.clone();
            after.refused([A, D], &pairs);
            assert_eq!(after, pick);
        }
        // A change of a pair that is still there.
        let mut changed = pick.clone();
        changed.refused([A, D], &shown(&[pair(A, D, PairRule::First)]));
        assert_eq!(changed, pick);
    }

    #[test]
    fn pick_of_a_key_that_got_other_work_is_dropped_and_the_reason_goes_with_its_cause() {
        let mut busy = stored(&[]);
        busy.taken.insert(A);
        let busy = ShownPairs::new(&busy, MOST, []);
        for clicks in [&[A][..], &[D, A]] {
            let mut pick = choosing(&busy);
            clicked(&mut pick, &shown(&[]), clicks);
            pick.follow(&busy);
            assert_eq!(pick.new_pair(), Some(NewPair::default()));
        }

        let mut pick = choosing(&busy);
        clicked(&mut pick, &busy, &[A]);
        pick.follow(&busy);
        assert_eq!(refused(&pick), Some(A));
        pick.follow(&shown(&[]));
        assert_eq!(refused(&pick), None);
    }
}
