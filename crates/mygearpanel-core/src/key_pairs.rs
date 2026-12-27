//! [`KeyPairs`]: the pairs of keys that cancel each other, stored by a keyboard.

use std::collections::BTreeSet;

use crate::PartId;

/// What a keyboard types while both keys of a [`KeyPair`] are held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PairRule {
    /// The key that was pressed later.
    Latest,
    /// Always [`KeyPair::first`].
    First,
    /// Always [`KeyPair::second`].
    Second,
    /// None of them.
    Neither,
}

/// Two keys that cancel each other: the keyboard never types both at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyPair {
    /// The key that [`PairRule::First`] names.
    pub first: PartId,
    /// The key that [`PairRule::Second`] names.
    pub second: PartId,
    /// What is typed while both are held.
    pub rule: PairRule,
}

/// Half of a pair: a key that is stored as one of a pair, while the other key does
/// not hold the same pair. A change that broke off can leave it.
///
/// When both keys hold a pair with each other, but not the same one, each is a half
/// of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HalfPair {
    /// The key that holds the pair.
    pub key: PartId,
    /// The other key that it names.
    pub partner: PartId,
}

/// All pairs of keys that a keyboard stores, and the keys that cannot be in one.
///
/// They live in the keyboard and are not a [`Setting`](crate::Setting): the app
/// never saves them or sends them on its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyPairs {
    /// The whole pairs. No key is in two of them.
    pub pairs: Vec<KeyPair>,
    /// The pairs that only one key holds. [Separating](crate::Device::separate_keys)
    /// the two keys makes them plain again.
    pub halves: Vec<HalfPair>,
    /// The parts of the [layout](crate::Device::keyboard_layout) that cannot be in a
    /// pair: a key that does something else already, and one that never can, such as
    /// Fn.
    pub taken: BTreeSet<PartId>,
}

/// How a change of the pairs ended, when the keyboard answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use]
pub enum PairOutcome {
    /// The keyboard holds what was asked for.
    Stored,
    /// The pair is not stored, because the keys are not any more what they were when
    /// they were read: another program or computer has changed them, or there is no
    /// room for one more pair. Nothing was written, unless a first write broke off
    /// before the keys were read again: that one may have left
    /// [half of a pair](KeyPairs::halves). The caller reads them again.
    ChangedMeanwhile,
}
