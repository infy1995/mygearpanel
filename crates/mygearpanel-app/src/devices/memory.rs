//! Devices that the user lets work with the settings in their own memory, as a Logitech mouse
//! can ([`Device::can_release_control`]).
//!
//! While that is chosen such a device gets no setting, whatever happens: [`Worker::take_control`]
//! brings it back to its memory instead of taking it over, and every change is refused
//! ([`Slot::is_closed`]). What it uses is read at each connect, only to show it: the saved
//! values stay as they are and are sent once the user chooses MyGearPanel again. A keyboard that
//! MyGearPanel controls has the same choice, see the `controlled` module.

use std::time::Instant;

use mygearpanel_core::{Connection, Error, Setting, SettingKind};

use super::controlled::choices_of;
use super::key_colors::Change;
use super::{
    DeviceFailure, Environment, FailedAction, FailureReason, Msg, Slot, Worker, is_link_error,
    replaces,
};
use crate::control::Source;

impl Slot {
    /// Takes over a `setting` that the device changed by itself, if it uses its own memory.
    /// Returns whether it does.
    fn follow_memory(&mut self, setting: Setting) -> bool {
        let Some(memory) = &mut self.memory else {
            return false;
        };
        let kind = setting.kind();
        // Another DPI in use leaves the other levels.
        let stays = |old: SettingKind| {
            !replaces(kind, old) || (old == SettingKind::DpiLevels && kind != old)
        };
        memory.retain(|old| stays(old.kind()));
        memory.push(setting);
        true
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Takes over a `setting` that the device in slot `index` changed by itself. One that gets
    /// its settings from the computer changes nothing that counts.
    pub(super) fn follow_own_change(&mut self, index: usize, setting: Setting) {
        let slot = &mut self.slots[index];
        if !slot.follow_memory(setting) {
            if !slot.keeps(setting.kind()) {
                return;
            }
            self.keep(index, setting);
        }
        self.publish();
    }

    /// Tells whether the user lets the device in slot `index` use its own memory, if it can. A
    /// choice that may be lost does not count: nobody asked for it.
    pub(super) fn is_for_memory(&self, index: usize) -> bool {
        let slot = &self.slots[index];
        let source = choices_of(&self.control_configs, slot.key).source;
        slot.has_memory && source == Source::Device
    }

    /// Brings each device to the settings that the user chose for it since the last time: back
    /// to its own memory, or under control with the saved values.
    pub(super) fn follow_sources(&mut self) {
        for index in 0..self.slots.len() {
            let is_for_memory = self.is_for_memory(index);
            if is_for_memory == self.slots[index].memory.is_some() {
                continue;
            }
            if is_for_memory {
                self.keep_waiting_changes(index);
            }
            self.slots[index].memory = is_for_memory.then(Vec::new);
            if self.slots[index].connected {
                // The application of its vendor may have been started since the last look.
                self.check_vendor_apps(self.now);
                if self.take_control(index) {
                    self.sync(index);
                }
            }
            self.publish();
        }
    }

    /// Brings each device whose own memory was chosen right before the exit back to it, while
    /// there is time before `end`. Nobody sees any more what the memory holds.
    pub(super) fn follow_last_choices(&mut self, end: Instant) {
        for index in 0..self.slots.len() {
            let slot = &self.slots[index];
            if !self.is_for_memory(index) || slot.memory.is_some() || !slot.connected {
                continue;
            }
            self.slots[index].memory = Some(Vec::new());
            // Only looked up: following a program that just closed would start a scan.
            self.vendor_app_watches = self.environment.watch_vendor_apps();
            if self.clock() < end && !self.is_vendor_app_running(index) {
                self.release(index);
            }
        }
    }

    /// Lets the device in slot `index` go back to its own memory. Returns whether it still
    /// answers.
    fn release(&mut self, index: usize) -> bool {
        let Some(device) = self.slots[index].device.as_mut() else {
            return false;
        };
        let result = device.release_control();
        self.log
            .note(|| format!("release control: {}", super::outcome(&result)));
        self.follow_outcome(index, FailedAction::ReleaseControl, &result)
    }

    /// Saves the settings asked of the device in slot `index` that were not sent yet, for the
    /// time when MyGearPanel controls it again.
    fn keep_waiting_changes(&mut self, index: usize) {
        let key = self.slots[index].key;
        let (own, others) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|(device, _)| *device == key);
        self.pending = others;
        let own: Vec<_> = own;
        for (_, change) in own {
            if let Change::Setting(setting) = change {
                self.remember_unsent(index, setting);
            }
        }
    }

    /// Makes the device in slot `index` use its own memory, and reads what that holds. While the
    /// application of its vendor runs, which controls the device itself, it is only read.
    pub(super) fn leave_on_memory(&mut self, index: usize) {
        if self.slots[index].device.is_none()
            || (!self.is_vendor_app_running(index) && !self.release(index))
        {
            return;
        }
        let result = self.read_memory(index);
        self.follow_outcome(index, FailedAction::Read, &result);
    }

    /// Reads what the device in slot `index` uses now, only to show it. A value that it does
    /// not tell is left out.
    ///
    /// # Errors
    ///
    /// Returns the error if the device stopped answering.
    fn read_memory(&mut self, index: usize) -> mygearpanel_core::Result<()> {
        let slot = &mut self.slots[index];
        let device = slot.device.as_mut().ok_or(Error::Disconnected)?;
        let own = match device.own_settings() {
            Err(error) if is_link_error(&error) => return Err(error),
            own => own.unwrap_or_default().settings,
        };
        let connection = slot.connection;
        let is_used = |(setting, on): &(Setting, Option<Connection>)| {
            slot.supported.contains(&setting.kind()) && on.is_none_or(|on| on == connection)
        };
        let own = own.into_iter().filter(is_used);
        let mut memory: Vec<Setting> = own.map(|(setting, _)| setting).collect();
        for &kind in &slot.supported {
            // Nobody but the memory knows the levels.
            if kind == SettingKind::DpiLevels || memory.iter().any(|it| it.kind() == kind) {
                continue;
            }
            match device.read(kind) {
                Err(error) if is_link_error(&error) => return Err(error),
                value => memory.extend(value.ok().flatten()),
            }
        }
        slot.memory = Some(memory);
        Ok(())
    }

    /// Tells the page how `action`, which concerns no single setting, ended for the device in
    /// slot `index`. Returns whether the device still answers.
    pub(super) fn follow_outcome(
        &mut self,
        index: usize,
        action: FailedAction,
        result: &mygearpanel_core::Result<()>,
    ) -> bool {
        let device = self.slots[index].key;
        let Err(error) = result else {
            self.note_success(device, action, None);
            return true;
        };
        self.report_failure(DeviceFailure {
            device,
            action,
            setting: None,
            reason: FailureReason::from_error(error),
        });
        if is_link_error(error) {
            self.drop_handle(index);
            return false;
        }
        true
    }
}
