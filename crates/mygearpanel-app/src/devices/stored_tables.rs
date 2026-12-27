//! The tables that a keyboard stores and that are read as a whole: when they are
//! read.
//!
//! They are many requests, on the thread that serves all devices. So a table is read
//! only when the page that shows it comes into view, when the keyboard is back while
//! it is in view, after a change that failed, and for the pairs of keys also as the end
//! of one that was taken; never on a timer. It lives in the keyboard: the app never saves
//! it or sends it on its own.

use mygearpanel_core::{Device, Error, TableOutcome};

use super::backup::ChangeError;
use super::{Environment, Msg, SettingsAccess, Slot, Worker, is_link_error};
use crate::settings_store::DeviceKey;

/// How many reads of a table in a row may fail until a keyboard that is only found to
/// be awake gets no more. The first may have failed because it slept.
const TABLE_TRIES: usize = 2;

/// What a keyboard stores for all its keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Table {
    /// Their colors ([`Device::key_colors`]).
    KeyColors,
    /// The pairs of them ([`Device::key_pairs`]).
    KeyPairs,
}

impl Table {
    const ALL: [Self; 2] = [Self::KeyColors, Self::KeyPairs];

    /// Returns its name for the log.
    const fn name(self) -> &'static str {
        match self {
            Self::KeyColors => "key colors",
            Self::KeyPairs => "key pairs",
        }
    }
}

impl Slot {
    /// Tells whether the device stores `table`.
    pub(super) fn stores(&self, table: Table) -> bool {
        match table {
            Table::KeyColors => {
                let stored = self.capabilities.lighting.and_then(|caps| caps.stored);
                stored.is_some_and(|stored| stored.key_colors)
            }
            Table::KeyPairs => self.capabilities.key_pairs.is_some(),
        }
    }

    /// Tells whether what `table` holds is known.
    fn knows(&self, table: Table) -> bool {
        match table {
            Table::KeyColors => self.key_colors.is_some(),
            Table::KeyPairs => self.key_pairs.is_some(),
        }
    }

    /// Forgets what `table` holds: it is not true any more.
    pub(super) fn forget(&mut self, table: Table) {
        match table {
            Table::KeyColors => self.key_colors = None,
            Table::KeyPairs => self.key_pairs = None,
        }
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Returns the keyboard whose `table` the page shows.
    const fn table_in_view(&self, table: Table) -> Option<DeviceKey> {
        match table {
            Table::KeyColors => self.stored_light_in_view,
            Table::KeyPairs => self.key_pairs_in_view,
        }
    }

    /// Plans to read `table`, which the page shows for another device than before, or
    /// for none.
    pub(super) fn follow_table_view(&mut self, table: Table) {
        let device = self.table_in_view(table);
        if device.is_some() {
            self.tables_due.insert(table);
        } else {
            self.tables_due.remove(&table);
        }
        for slot in &mut self.slots {
            if Some(slot.key) == device {
                slot.table_misses.remove(&table);
            }
        }
    }

    /// Plans to read the tables of the device in slot `index`, which is back.
    pub(super) fn plan_tables_on_connect(&mut self, index: usize) {
        for table in Table::ALL {
            self.plan_table_again(index, table);
        }
    }

    /// Plans to read `table` like [`Self::plan_table`], but not if it could not be read
    /// [`TABLE_TRIES`] times in a row: a keyboard that answers everything else would
    /// count as silent and as back again and again.
    pub(super) fn plan_table_again(&mut self, index: usize, table: Table) {
        let misses = self.slots[index].table_misses.get(&table);
        if misses.is_none_or(|&misses| misses < TABLE_TRIES) {
            self.plan_table(index, table);
        }
    }

    /// Plans to read `table` of the device in slot `index` in this turn, if the page
    /// shows it.
    pub(super) fn plan_table(&mut self, index: usize, table: Table) {
        if self.table_in_view(table) == Some(self.slots[index].key) {
            self.tables_due.insert(table);
        }
    }

    /// Reads the tables that the page shows, if that is planned.
    pub(super) fn read_due_tables(&mut self) {
        for table in Table::ALL {
            self.read_due_table(table);
        }
    }

    /// Reads `table` if that is planned.
    pub(super) fn read_due_table(&mut self, table: Table) {
        if !self.tables_due.remove(&table) {
            return;
        }
        let in_view = self.table_in_view(table);
        let mut slots = self.slots.iter();
        let Some(index) = slots.position(|slot| Some(slot.key) == in_view) else {
            return;
        };
        self.read_table(index, table);
    }

    /// Reads `table` of the device in slot `index`. If it cannot be read, what was read
    /// last stays.
    pub(super) fn read_table(&mut self, index: usize, table: Table) {
        let in_view = self.table_in_view(table);
        let slot = &mut self.slots[index];
        if !slot.connected || slot.access == SettingsAccess::Closed || !slot.stores(table) {
            return;
        }
        let Some(device) = slot.device.as_mut() else {
            return;
        };
        let result = match table {
            Table::KeyColors => device
                .key_colors()
                .map(|colors| slot.key_colors = Some(colors)),
            Table::KeyPairs => device.key_pairs().map(|pairs| slot.key_pairs = Some(pairs)),
        };
        let name = &slot.info.name;
        self.log.note(|| {
            let result = result.as_ref().map_err(ToString::to_string);
            format!("asked {name} for its {}: {result:?}", table.name())
        });
        if result.is_ok() {
            slot.table_misses.remove(&table);
            if in_view == Some(slot.key) {
                self.tables_due.remove(&table);
            }
        } else {
            *slot.table_misses.entry(table).or_default() += 1;
        }
        if let Err(error) = result
            && is_link_error(&error)
        {
            self.lose_link(index, &error);
        }
        // Events that came with the answers wake nobody.
        self.events_waiting = true;
        self.publish();
    }

    /// Plans to read `table` of the device in slot `index` once more, if the read after a
    /// change failed.
    pub(super) fn plan_unread_table(&mut self, index: usize, table: Table) {
        if !self.slots[index].knows(table) {
            self.plan_table_again(index, table);
        }
    }

    /// Sends a change of `table` once with `send`, after a backup if there is one to
    /// make. The driver repeats what needs it.
    pub(super) fn send_table_change(
        &mut self,
        index: usize,
        table: Table,
        send: impl FnOnce(&mut dyn Device) -> mygearpanel_core::Result<TableOutcome>,
    ) -> Result<(), ChangeError> {
        let slot = &self.slots[index];
        let is_closed = slot.connected && slot.access == SettingsAccess::Closed;
        if is_closed || !slot.stores(table) {
            return Err(ChangeError::Unsupported);
        }
        self.check_connected(index)?;
        self.save_backup(index)?;
        let device = self.slots[index].device.as_mut();
        let device = device.ok_or(Error::Disconnected)?;
        match send(device.as_mut())? {
            TableOutcome::Stored => Ok(()),
            TableOutcome::ChangedMeanwhile => Err(ChangeError::ChangedMeanwhile),
        }
    }

    /// Follows the `error` of a change of `table` that was reported: what it held may
    /// not be true any more, and is read again if the page shows it.
    pub(super) fn follow_refused_table(&mut self, index: usize, table: Table, error: &ChangeError) {
        let may_differ = match error {
            ChangeError::Device(_) => self.can_have_been_asked(index),
            ChangeError::ChangedMeanwhile => true,
            ChangeError::NoBackup(_) | ChangeError::Unsupported => false,
        };
        if !may_differ {
            return;
        }
        self.follow_failed_table(index, table, error);
        // One that is gone or silent now keeps what was read last, like every keyboard
        // that sleeps: it is read once it is back.
        if self.slots[index].connected {
            self.slots[index].forget(table);
        }
        self.read_due_table(table);
        self.plan_unread_table(index, table);
        self.publish();
    }

    /// Follows the `error` of a change of `table`. The device may have taken it all the
    /// same.
    pub(super) fn follow_failed_table(&mut self, index: usize, table: Table, error: &ChangeError) {
        let error = match error {
            ChangeError::Device(error) => error,
            ChangeError::ChangedMeanwhile => return self.plan_table(index, table),
            ChangeError::NoBackup(_) | ChangeError::Unsupported => return,
        };
        if !self.can_have_been_asked(index) {
            return;
        }
        if is_link_error(error) {
            self.lose_link(index, error);
        } else {
            self.plan_table(index, table);
        }
    }
}
