//! The tables that a keyboard stores and that are read as a whole: when they are
//! read.
//!
//! They are many requests, on the thread that serves all devices. So a table is read
//! only when the page that shows it comes into view, when the keyboard is back while
//! it is in view, and after a change that failed; never on a timer. It lives in the
//! keyboard: the app never saves it or sends it on its own.

use super::backup::ChangeError;
use super::{Environment, Msg, SettingsAccess, Slot, Worker, is_link_error};
use crate::settings_store::DeviceKey;

/// How many reads of a table in a row may fail until a keyboard that is only found to
/// be awake gets no more. The first may have failed because it slept.
const TABLE_TRIES: usize = 2;

/// What a keyboard stores for all its keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Table {
    /// Their colors ([`Device::key_colors`](mygearpanel_core::Device::key_colors)).
    KeyColors,
}

impl Table {
    const ALL: [Self; 1] = [Self::KeyColors];

    /// Returns its name for the log.
    const fn name(self) -> &'static str {
        match self {
            Self::KeyColors => "key colors",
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
        }
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Returns the keyboard whose `table` the page shows.
    const fn table_in_view(&self, table: Table) -> Option<DeviceKey> {
        match table {
            Table::KeyColors => self.stored_light_in_view,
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

    /// Plans to read the tables of the device in slot `index`, which is back. Not one
    /// that could not be read [`TABLE_TRIES`] times in a row: a keyboard that answers
    /// everything else would count as silent and as back again and again.
    pub(super) fn plan_tables_on_connect(&mut self, index: usize) {
        for table in Table::ALL {
            let misses = self.slots[index].table_misses.get(&table);
            if misses.is_none_or(|&misses| misses < TABLE_TRIES) {
                self.plan_table(index, table);
            }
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

    /// Reads `table` if that is planned. If it cannot be read, what was read last
    /// stays.
    fn read_due_table(&mut self, table: Table) {
        if !self.tables_due.remove(&table) {
            return;
        }
        let in_view = self.table_in_view(table);
        let mut slots = self.slots.iter();
        let Some(index) = slots.position(|slot| Some(slot.key) == in_view) else {
            return;
        };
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
        };
        let name = &slot.info.name;
        self.log.note(|| {
            let result = result.as_ref().map_err(ToString::to_string);
            format!("asked {name} for its {}: {result:?}", table.name())
        });
        if result.is_ok() {
            slot.table_misses.remove(&table);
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

    /// Follows the `error` of a change of `table`. The device may have taken it all the
    /// same.
    pub(super) fn follow_failed_table(&mut self, index: usize, table: Table, error: &ChangeError) {
        let ChangeError::Device(error) = error else {
            return;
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
