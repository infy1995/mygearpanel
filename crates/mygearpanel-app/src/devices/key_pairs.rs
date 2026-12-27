//! The pairs of keys that a keyboard stores
//! ([`Device::key_pairs`](mygearpanel_core::Device::key_pairs)): how they are changed,
//! and which waiting change of them takes the place of another. When they are read: see
//! the `stored_tables` module.

use mygearpanel_core::{Connection, Error, KeyPair, PartId, TableOutcome};

use super::backup::ChangeError;
use super::key_colors::Change;
use super::stored_tables::Table;
use super::{
    DeviceFailure, Environment, FailedAction, FailureReason, Msg, SettingsAccess, Slot, Worker,
    outcome,
};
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

impl Slot {
    /// Returns whether its pairs are switched on, if it has told that over `connection`:
    /// on another one they may have been switched since then.
    pub(super) fn pairs_on_over(&self, connection: Connection) -> Option<bool> {
        self.pairs_on.filter(|_| self.connection == connection)
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Takes over whether the pairs of the device in slot `index` are switched on, as it
    /// has told. It cannot be asked for that.
    pub(super) fn take_pairs_on(&mut self, index: usize, are_on: bool) {
        self.slots[index].pairs_on = Some(are_on);
        self.publish();
    }

    /// Queues `change`. It takes the place of the newest waiting one that is about any
    /// of its keys, if that is about the same two. All others are sent in order: two
    /// pairs can share a key, and then the later one needs the earlier one.
    pub(super) fn queue_key_pair(&mut self, key: DeviceKey, change: PairChange) {
        let keys = change.keys();
        let shared = |waiting: &Change| match waiting {
            Change::KeyPair(old) => old.keys().iter().filter(|it| keys.contains(it)).count(),
            Change::Setting(_) | Change::KeyColors(_) => 0,
        };
        let newest = self
            .pending
            .iter()
            .rposition(|(other, waiting)| *other == key && shared(waiting) > 0);
        if let Some(newest) = newest
            && shared(&self.pending[newest].1) == keys.len()
        {
            self.pending.remove(newest);
        }
        self.pending.push((key, Change::KeyPair(change)));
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
                // The pairs from before are not true any more, also if the new ones
                // cannot be read. They are read here and not worked out: only the
                // keyboard knows their order, and what else was changed in it.
                self.slots[index].key_pairs = None;
                // Also while the page is hidden: this read is the end of the change.
                self.read_table(index, Table::KeyPairs);
                self.plan_unread_pairs(index);
                self.report(Msg::KeyPairTaken(key, change));
                self.note_success(key, FailedAction::ChangeKeyPair, None);
            }
            Err(error) => {
                self.report_refused_pair(key, change, error.reason());
                let may_differ = match &error {
                    ChangeError::Device(_) => self.can_have_been_asked(index),
                    ChangeError::ChangedMeanwhile => true,
                    ChangeError::NoBackup(_) | ChangeError::Unsupported => false,
                };
                if may_differ {
                    self.follow_failed_table(index, Table::KeyPairs, &error);
                    // One that is gone or silent now keeps those that were read last,
                    // like every keyboard that sleeps: they are read once it is back.
                    if self.slots[index].connected {
                        self.slots[index].key_pairs = None;
                    }
                    self.read_due_table(Table::KeyPairs);
                    self.plan_unread_pairs(index);
                    self.publish();
                }
            }
        }
    }

    /// Plans to read the pairs of the device in slot `index` once more, if the read after
    /// a change failed.
    fn plan_unread_pairs(&mut self, index: usize) {
        if self.slots[index].key_pairs.is_none() {
            self.plan_table_again(index, Table::KeyPairs);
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

    /// Sends `change` once, after a backup if there is one to make. The driver repeats
    /// what needs it.
    pub(super) fn send_key_pair(
        &mut self,
        index: usize,
        change: PairChange,
    ) -> Result<(), ChangeError> {
        let slot = &self.slots[index];
        let is_closed = slot.connected && slot.access == SettingsAccess::Closed;
        if is_closed || !slot.stores(Table::KeyPairs) {
            return Err(ChangeError::Unsupported);
        }
        self.check_connected(index)?;
        self.save_backup(index)?;
        let device = self.slots[index].device.as_mut();
        let device = device.ok_or(Error::Disconnected)?;
        let answer = match change {
            PairChange::Set(pair) => device.set_key_pair(&pair)?,
            PairChange::Separate(first, second) => device.separate_keys(first, second)?,
        };
        match answer {
            TableOutcome::Stored => Ok(()),
            TableOutcome::ChangedMeanwhile => Err(ChangeError::ChangedMeanwhile),
        }
    }
}
