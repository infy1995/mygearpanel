//! The tables that a keyboard stores and that are read as a whole: when they are
//! read.
//!
//! They are many requests, on the thread that serves all devices. So a table is read
//! only when the page that shows it comes into view, when the keyboard is back while
//! it is in view, and after a change that failed. After one that was taken the pairs of
//! keys and what single keys do are read too, even while they are hidden. Never on a timer.
//! It lives in the keyboard: the app never saves it or sends it on its own.

use mygearpanel_core::{Device, Error, KeyLayer, TableOutcome};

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
    /// What they do on one layer ([`Device::stored_keys`]).
    Keys(KeyLayer),
    /// The macros that they play ([`Device::check_macros`]).
    Macros,
}

impl Table {
    const ALL: [Self; 5] = [
        Self::KeyColors,
        Self::KeyPairs,
        Self::Keys(KeyLayer::Plain),
        Self::Keys(KeyLayer::WithFn),
        // After the keys, which tell what of them is still played.
        Self::Macros,
    ];

    /// Returns its name for the log.
    const fn name(self) -> &'static str {
        match self {
            Self::KeyColors => "key colors",
            Self::KeyPairs => "key pairs",
            Self::Keys(KeyLayer::Plain) => "keys without Fn",
            Self::Keys(KeyLayer::WithFn) => "keys with Fn",
            Self::Macros => "macros",
        }
    }

    /// Returns the tables that a change of this one makes old, also itself. A pair is
    /// stored as what its two keys do without Fn.
    const fn changed_with(self) -> &'static [Self] {
        match self {
            Self::KeyColors => &[Self::KeyColors],
            Self::KeyPairs | Self::Keys(KeyLayer::Plain) => {
                &[Self::KeyPairs, Self::Keys(KeyLayer::Plain)]
            }
            Self::Keys(KeyLayer::WithFn) => &[Self::Keys(KeyLayer::WithFn)],
            Self::Macros => &[Self::Macros],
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
            Table::Keys(layer) => {
                let stored = self.capabilities.stored_keys;
                stored.is_some_and(|stored| layer == KeyLayer::Plain || stored.has_fn_layer)
            }
            Table::Macros => {
                let stored = self.capabilities.stored_keys;
                stored.is_some_and(|stored| stored.macros.is_some())
            }
        }
    }

    /// Tells whether what `table` holds is known.
    fn knows(&self, table: Table) -> bool {
        match table {
            Table::KeyColors => self.key_colors.is_some(),
            Table::KeyPairs => self.key_pairs.is_some(),
            Table::Keys(layer) => self.stored_keys.contains_key(&layer),
            Table::Macros => self.macros.is_some(),
        }
    }

    /// Forgets what `table` holds: it is not true any more.
    fn forget(&mut self, table: Table) {
        match table {
            Table::KeyColors => self.key_colors = None,
            Table::KeyPairs => self.key_pairs = None,
            Table::Keys(layer) => {
                self.stored_keys.remove(&layer);
            }
            Table::Macros => self.macros = None,
        }
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Returns the keyboard whose `table` the page shows.
    pub(super) fn table_in_view(&self, table: Table) -> Option<DeviceKey> {
        match table {
            Table::KeyColors => self.stored_light_in_view,
            Table::KeyPairs => self.key_pairs_in_view,
            Table::Keys(layer) => {
                let shown = self.stored_keys_in_view.filter(|shown| shown.1 == layer);
                shown.map(|(device, _)| device)
            }
            Table::Macros => self.stored_keys_in_view.map(|(device, _)| device),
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

    /// Reads `table` if that is planned. While the macros of the keyboard are being changed
    /// it waits: what the keys do is not settled then.
    pub(super) fn read_due_table(&mut self, table: Table) {
        let in_view = self.table_in_view(table);
        let is_unsettled = table != Table::KeyColors
            && in_view.is_some_and(|device| self.is_changing_macros(device));
        if is_unsettled || !self.tables_due.remove(&table) {
            return;
        }
        let mut slots = self.slots.iter();
        let Some(index) = slots.position(|slot| Some(slot.key) == in_view) else {
            return;
        };
        self.read_table(index, table);
    }

    /// Reads `table` of the device in slot `index`. If it cannot be read, what was read
    /// last stays.
    fn read_table(&mut self, index: usize, table: Table) {
        let in_view = self.table_in_view(table);
        let slot = &self.slots[index];
        if !slot.connected || slot.access == SettingsAccess::Closed || !slot.stores(table) {
            return;
        }
        let own = slot.macro_spec().filter(|_| table == Table::Macros);
        let own = own.and_then(|spec| Some(self.read_own_macros(index)?.to_slots(&spec)));
        let slot = &mut self.slots[index];
        let Some(device) = slot.device.as_mut() else {
            return;
        };
        let result = match table {
            Table::KeyColors => device
                .key_colors()
                .map(|colors| slot.key_colors = Some(colors)),
            Table::KeyPairs => device.key_pairs().map(|pairs| slot.key_pairs = Some(pairs)),
            Table::Keys(layer) => device.stored_keys(layer).map(|keys| {
                slot.stored_keys.insert(layer, keys);
            }),
            Table::Macros => match own {
                Some((before, after)) => {
                    let macros = device.check_macros(&before, &after);
                    macros.map(|macros| slot.macros = Some(macros))
                }
                None => Err(Error::Protocol {
                    message: "our copy of the macros cannot be read".to_owned(),
                }),
            },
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

    /// Plans to read what the device in slot `index` has after a change of `table`, if it
    /// is in view and not known: another table, or the same once more if the read after the
    /// change failed.
    fn plan_unread_tables(&mut self, index: usize, table: Table) {
        for &table in table.changed_with() {
            if !self.slots[index].knows(table) {
                self.plan_table_again(index, table);
            }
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

    /// Follows a change of `table` that the device in slot `index` has taken: what was
    /// read before is not true any more, also if it cannot be read now. It is read and not
    /// worked out: only the device knows what else was changed in it.
    pub(super) fn follow_taken_table(&mut self, index: usize, table: Table) {
        for &changed in table.changed_with() {
            self.slots[index].forget(changed);
        }
        // Also while it is hidden: the user may try the keys in another window, and
        // still see the page.
        self.read_table(index, table);
        self.plan_unread_tables(index, table);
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
        // One that is gone or silent now keeps what was read last of this table, like every
        // keyboard that sleeps: it is read once it is back.
        let slot = &mut self.slots[index];
        for &changed in table.changed_with() {
            if changed != table || slot.connected {
                slot.forget(changed);
            }
        }
        self.read_due_table(table);
        self.plan_unread_tables(index, table);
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
