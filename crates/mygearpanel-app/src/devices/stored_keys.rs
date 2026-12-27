//! What single keys do, as a keyboard stores it
//! ([`Device::stored_keys`](mygearpanel_core::Device::stored_keys)): how it is changed,
//! and which waiting change of it takes the place of another. When it is read: see the
//! `stored_tables` module.

use mygearpanel_core::{KeyChange, KeyLayer, KeyWork, StoredWork};

use super::backup::ChangeError;
use super::key_colors::Change;
use super::stored_tables::Table;
use super::{DeviceFailure, Environment, FailedAction, FailureReason, Msg, Worker, outcome};
use crate::settings_store::DeviceKey;

/// Returns what a key does once it was changed to `wanted`.
pub(super) fn work_after(wanted: Option<KeyWork>) -> StoredWork {
    wanted.map_or(StoredWork::Default, StoredWork::Set)
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Takes over of which keyboard and layer the page shows now what the keys do.
    pub(super) fn set_stored_keys_in_view(&mut self, shown: Option<(DeviceKey, KeyLayer)>) {
        self.stored_keys_in_view = shown;
        for layer in [KeyLayer::Plain, KeyLayer::WithFn] {
            self.follow_table_view(Table::Keys(layer));
        }
    }

    /// Queues `change`. It takes the place of the newest waiting one that is about its
    /// key on its layer, if that is not about a pair. The key then still does what was seen
    /// before that one. All others are sent in order: a key may have to leave a pair
    /// first, or be in one after it.
    pub(super) fn queue_stored_key(&mut self, key: DeviceKey, mut change: KeyChange) {
        if let Some(newest) = self.newest_waiting(key, change.layer, &[change.part])
            && let Change::StoredKey(old) = &self.pending[newest].1
        {
            change.seen = old.seen;
            self.pending.remove(newest);
        } else if let Some(seen) = self.seen_before_refused(key, &change) {
            change.seen = seen;
        }
        self.pending.push((key, Change::StoredKey(change)));
    }

    /// Makes a change the user asked for, and reads the keys of its layer again.
    pub(super) fn change_stored_key(&mut self, key: DeviceKey, change: &KeyChange) {
        let Some(index) = self.slots.iter().position(|slot| slot.key == key) else {
            self.report_refused_key(key, change, FailureReason::NotConnected);
            return;
        };
        let result = self.send_stored_key(index, change);
        self.log
            .note(|| format!("change key {change:?}: {}", outcome(&result)));
        let table = Table::Keys(change.layer);
        match result {
            Ok(()) => {
                self.refused_key = None;
                self.follow_taken_table(index, table);
                self.report(Msg::StoredKeyTaken(key, *change));
                self.note_success(key, FailedAction::ChangeStoredKey, None);
            }
            Err(error) => {
                self.report_refused_key(key, change, error.reason());
                self.follow_refused_table(index, table, &error);
                self.refused_key = Some((key, *change));
            }
        }
    }

    /// Returns what `change` of the keyboard `key` starts from, if the user chose it when the
    /// page still showed a refused one as done: what its key did before that. `None` if the
    /// key is not known to do that now, because the keyboard can have made the refused change
    /// all the same.
    fn seen_before_refused(&self, key: DeviceKey, change: &KeyChange) -> Option<StoredWork> {
        let (_, refused) = self.refused_key.filter(|(device, _)| *device == key)?;
        let is_next = (change.layer, change.part, change.seen)
            == (refused.layer, refused.part, work_after(refused.wanted));
        let slot = self.slots.iter().find(|slot| slot.key == key)?;
        let keys = slot.stored_keys.get(&change.layer)?;
        let now = keys.works.get(&change.part)?;
        (is_next && *now == refused.seen).then_some(refused.seen)
    }

    /// Reports that the keyboard `key` did not make `change`, and why.
    fn report_refused_key(&mut self, key: DeviceKey, change: &KeyChange, reason: FailureReason) {
        self.report(Msg::StoredKeyRefused(key, *change));
        let failure = DeviceFailure {
            device: key,
            action: FailedAction::ChangeStoredKey,
            setting: None,
            reason,
        };
        self.report_failed_change(failure, Change::StoredKey(*change));
    }

    /// Sends `change` like [`Self::send_table_change`].
    pub(super) fn send_stored_key(
        &mut self,
        index: usize,
        change: &KeyChange,
    ) -> Result<(), ChangeError> {
        let table = Table::Keys(change.layer);
        self.send_table_change(index, table, |device| device.change_key(change))
    }
}
