//! The pairs of keys that a keyboard stores
//! ([`Device::key_pairs`](mygearpanel_core::Device::key_pairs)): how they are changed,
//! and which waiting change of them takes the place of another. When they are read: see
//! the `stored_tables` module.

use mygearpanel_core::{KeyLayer, KeyPair, PartId};

use super::backup::ChangeError;
use super::key_colors::Change;
use super::stored_tables::Table;
use super::{DeviceFailure, Environment, FailedAction, FailureReason, Msg, Worker, outcome};
use crate::settings_store::DeviceKey;

/// A change of the pairs of keys that a keyboard stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairChange {
    /// Store this pair on its two keys, also in place of another rule for them.
    Set(KeyPair),
    /// Make these two keys, a pair or half of one, plain keys again.
    Separate(PartId, PartId),
}

impl PairChange {
    /// Returns the two keys that it is about.
    #[must_use]
    pub const fn keys(self) -> [PartId; 2] {
        match self {
            Self::Set(pair) => [pair.first, pair.second],
            Self::Separate(first, second) => [first, second],
        }
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Remembers whether the pairs of the device in slot `index` are switched on, as it has
    /// told. It cannot be asked for that, so what it told last counts on every connection and
    /// after a restart.
    pub(super) fn take_pairs_on(&mut self, index: usize, are_on: bool) {
        if self.store.set_pairs_on(self.slots[index].key, are_on) {
            self.schedule_save();
            self.publish();
        }
        // Also when it is not new: the page may have guessed something else.
        self.report(Msg::PairsSwitched(self.slots[index].key));
    }

    /// Queues `change`. It takes the place of the newest waiting one that is about any
    /// of its keys, if that is about the same two. All others are sent in order: two
    /// pairs can share a key, and then the later one needs the earlier one. It can
    /// also need a change of a single key that comes before it.
    pub(super) fn queue_key_pair(&mut self, key: DeviceKey, change: PairChange) {
        let keys = change.keys();
        if let Some(newest) = self.newest_waiting(key, KeyLayer::Plain, &keys)
            && let Change::KeyPair(old) = &self.pending[newest].1
            && old.keys().iter().all(|it| keys.contains(it))
        {
            self.pending.remove(newest);
        }
        self.pending.push((key, Change::KeyPair(change)));
    }

    /// Returns the place of the newest waiting change of what any of `keys` on the
    /// keyboard `key` does on `layer`, alone or without Fn also in a pair. Changes of the
    /// other layer are in another table.
    pub(super) fn newest_waiting(
        &self,
        key: DeviceKey,
        layer: KeyLayer,
        keys: &[PartId],
    ) -> Option<usize> {
        self.pending.iter().rposition(|(other, waiting)| {
            let is_about_them = match waiting {
                Change::KeyPair(old) => {
                    layer == KeyLayer::Plain && old.keys().iter().any(|it| keys.contains(it))
                }
                Change::StoredKey(old) => old.layer == layer && keys.contains(&old.part),
                Change::Macros(task) => task
                    .key()
                    .is_none_or(|(on, part)| on == layer && keys.contains(&part)),
                Change::Setting(_) | Change::KeyColors(_) | Change::SaveCurve(_) => false,
            };
            *other == key && is_about_them
        })
    }

    /// Makes a change the user asked for, and reads the pairs again.
    pub(super) fn change_key_pair(&mut self, key: DeviceKey, change: PairChange) {
        let Some(index) = self.slots.iter().position(|slot| slot.key == key) else {
            self.report_refused_pair(key, change, FailureReason::NotConnected);
            return;
        };
        let result = self.send_key_pair(index, change);
        self.log
            .note(|| format!("change key pair {change:?}: {}", outcome(&result)));
        match result {
            Ok(()) => {
                self.follow_taken_table(index, Table::KeyPairs);
                self.report(Msg::KeyPairTaken(key, change));
                self.note_success(key, FailedAction::ChangeKeyPair, None);
            }
            Err(error) => {
                self.report_refused_pair(key, change, error.reason());
                self.follow_refused_table(index, Table::KeyPairs, &error);
            }
        }
    }

    /// Reports that the keyboard `key` did not make `change`, and why.
    fn report_refused_pair(&mut self, key: DeviceKey, change: PairChange, reason: FailureReason) {
        self.report(Msg::KeyPairRefused(key, change));
        let failure = DeviceFailure {
            device: key,
            action: FailedAction::ChangeKeyPair,
            setting: None,
            reason,
        };
        self.report_failed_change(failure, Change::KeyPair(change));
    }

    /// Sends `change` like [`Self::send_table_change`].
    pub(super) fn send_key_pair(
        &mut self,
        index: usize,
        change: PairChange,
    ) -> Result<(), ChangeError> {
        self.check_no_unfinished_macros(index)?;
        self.send_table_change(index, Table::KeyPairs, |device| match change {
            PairChange::Set(pair) => device.set_key_pair(&pair),
            PairChange::Separate(first, second) => device.separate_keys(first, second),
        })
    }
}
