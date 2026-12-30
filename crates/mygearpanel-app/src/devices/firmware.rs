//! The versions of the firmware that a device tells ([`Device::firmware`]): when they are
//! read.
//!
//! Once after the device was found or connected, and only while the user sees its page: a
//! rested mouse can take seconds to answer, on the thread that serves all devices. So they
//! are read late in a turn, after what the user asked for, and never on a timer. They are
//! only shown, so a read that fails is no failure for the user and says nothing about the
//! link; the next opening of the page tries again, also for a receiver that told none. What
//! was read stays while the device is away.

use std::mem;

use mygearpanel_core::{Connection, Device, FirmwarePart, FirmwareVersion};

use super::{Environment, Msg, Shown, Worker};

/// Whether the versions are read while the page of the device is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Reading {
    /// They are: it was found or connected since the last read, or that may be wrong.
    #[default]
    Due,
    /// The version of the device itself or of its receiver was not told. The next opening of
    /// the page tries again.
    Missed,
    /// They are known.
    Done,
}

/// What is known of the firmware of a device.
#[derive(Debug, Default)]
pub(super) struct Firmware {
    /// Whether its driver tells versions ([`Device::tells_firmware`]).
    pub(super) is_told: bool,
    /// The versions, as they were read last.
    pub(super) versions: Vec<FirmwareVersion>,
    reading: Reading,
    /// Whether the log has it already that the receiver told none, since the device was found
    /// or connected.
    is_receiver_noted: bool,
}

impl Firmware {
    /// Returns what is known of the firmware of `device`, which was found just now and of
    /// which `before` was known. It may use another receiver now, or none.
    pub(super) fn of(device: &dyn Device, before: Option<&Self>) -> Self {
        let mut versions = before.map_or_default(|before| before.versions.clone());
        versions.retain(|known| known.part != FirmwarePart::Receiver);
        Self {
            is_told: device.tells_firmware(),
            versions,
            reading: Reading::Due,
            is_receiver_noted: false,
        }
    }

    /// Follows that the device went away or connected, or that what was read may have been a
    /// reply to another program.
    pub(super) const fn read_again(&mut self) {
        self.is_receiver_noted = false;
        self.reading = Reading::Due;
    }

    /// Follows that the page of the device was opened.
    pub(super) fn page_opened(&mut self) {
        if self.reading == Reading::Missed {
            self.reading = Reading::Due;
        }
    }

    /// Takes the versions `told`; the device `has_receiver` or not. A part that is missing
    /// keeps the version known before. Returns those that are new.
    fn take(&mut self, told: Vec<FirmwareVersion>, has_receiver: bool) -> Vec<FirmwareVersion> {
        let is_whole = tells(&told, FirmwarePart::Device)
            && (!has_receiver || tells(&told, FirmwarePart::Receiver));
        self.reading = if is_whole {
            Reading::Done
        } else {
            Reading::Missed
        };
        let mut new = told;
        new.retain(|told| !self.versions.contains(told));
        for told in &new {
            self.versions.retain(|known| known.part != told.part);
            self.versions.push(told.clone());
        }
        // The device first, whatever came later.
        self.versions
            .sort_by_key(|known| known.part == FirmwarePart::Receiver);
        new
    }
}

fn tells(told: &[FirmwareVersion], part: FirmwarePart) -> bool {
    told.iter().any(|told| told.part == part)
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Reads the versions of the device whose page is shown, if that is due and it is
    /// connected.
    ///
    /// A command that arrived in the middle of the turn is not followed yet. So a change that
    /// can be sent goes first, in the next turn, which begins at once.
    pub(super) fn read_due_firmware(&mut self) {
        let Shown::Device(key) = self.shown else {
            return;
        };
        let Some(index) = self.slots.iter().position(|slot| slot.key == key) else {
            return;
        };
        let firmware = &self.slots[index].firmware;
        let is_due = firmware.is_told && firmware.reading == Reading::Due;
        let can_be_read = self.session_state.is_active() && self.slots[index].connected;
        if is_due && can_be_read && self.next_pending().is_none() {
            self.read_firmware(index);
        }
    }

    /// Reads the versions of the device in slot `index` once, unless its vendor application
    /// needs it alone. Then they stay due.
    fn read_firmware(&mut self, index: usize) {
        // An answer can take seconds, and the app may exit meanwhile.
        if self.save_due.is_some() {
            self.save_now();
        }
        // The page may have been opened after the last look for that application in this turn.
        if self.check_connected(index).is_err() {
            return;
        }
        let slot = &mut self.slots[index];
        let Some(device) = slot.device.as_mut() else {
            return;
        };
        let name = &slot.info.name;
        let told = match device.firmware() {
            Ok(told) if told.is_empty() => {
                self.log
                    .note(|| format!("{name}: firmware not read: it told no version"));
                told
            }
            Ok(told) => told,
            // Whatever it is, the next request handles a broken link.
            Err(error) => {
                self.log
                    .note(|| format!("{name}: firmware not read: {error}"));
                Vec::new()
            }
        };
        let has_receiver = slot.connection == Connection::Wireless;
        let lacks_receiver = has_receiver
            && tells(&told, FirmwarePart::Device)
            && !tells(&told, FirmwarePart::Receiver);
        // Some drivers never tell one, so not at every opening.
        if lacks_receiver && !mem::replace(&mut slot.firmware.is_receiver_noted, true) {
            self.log
                .note(|| format!("{name}: firmware of its receiver not told"));
        }
        for FirmwareVersion { part, version } in slot.firmware.take(told, has_receiver) {
            let part = match part {
                FirmwarePart::Device => "firmware",
                FirmwarePart::Receiver => "receiver firmware",
            };
            self.log.note(|| format!("{name}: {part} {version}"));
        }
        // Events that came with the answers wake nobody.
        self.events_waiting = true;
        self.publish();
    }
}
