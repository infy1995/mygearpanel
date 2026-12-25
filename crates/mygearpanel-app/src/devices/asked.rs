//! Devices that never report on their own ([`Device::must_be_asked`]): when
//! the worker asks them, and what follows from the answers.
//!
//! Everything is read again when such a device is found, when the window is
//! shown or the page of the device opened, when the session is unlocked or
//! the computer wakes up, and when the vendor application stops. In between
//! only the battery is read, which also tells whether the device is on: the
//! less of the app the user sees ([`Shown`]), the more rarely. While the
//! session is locked, the computer sleeps or the vendor application runs
//! nothing is asked and nothing wakes the worker (CONTRIBUTING.md, "Stay
//! light").

use std::time::{Duration, Instant};

use mygearpanel_core::{Battery, Device, Error};

use super::{Environment, Msg, VendorApp, Worker};
use crate::settings_store::DeviceKey;

/// How often a device that must be asked is asked for its battery, or, while
/// it does not answer, whether it is back.
pub const ASK_BATTERY_EVERY: Duration = Duration::from_mins(5);

/// [`ASK_BATTERY_EVERY`] while the window is shown: its sidebar tells
/// whether the device is connected.
pub const ASK_WHILE_WINDOW_SHOWN_EVERY: Duration = Duration::from_mins(1);

/// [`ASK_BATTERY_EVERY`] while the page of the device is shown. A device
/// that is off holds up the changes of the others for a quarter of a second
/// each time, so not more often.
pub const ASK_SHOWN_DEVICE_EVERY: Duration = Duration::from_secs(3);

/// What the user sees of the app; a device that must be asked is asked the
/// more often, the more of it is seen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    /// The window is hidden or minimized.
    #[default]
    Nothing,
    /// The window, on a page of no device.
    Window,
    /// The page of this device.
    Device(DeviceKey),
}

/// What a device is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Question {
    /// Its battery and all its settings.
    Everything,
    /// Its battery.
    Battery,
}

/// The next question for a device that must be asked.
#[derive(Debug, Clone, Copy)]
pub(super) struct NextQuestion {
    question: Question,
    /// When it is asked; `None` until something allows it again.
    due: Option<Instant>,
}

impl NextQuestion {
    /// Asks for everything at `due`.
    pub(super) const fn everything(due: Instant) -> Self {
        Self {
            question: Question::Everything,
            due: Some(due),
        }
    }

    /// Returns when the question is asked.
    pub(super) const fn due(self) -> Option<Instant> {
        self.due
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Plans to read everything of the devices that must be asked in this
    /// turn.
    pub(super) fn ask_everything(&mut self) {
        let now = self.now;
        for next in self.slots.iter_mut().filter_map(|slot| slot.ask.as_mut()) {
            *next = NextQuestion::everything(now);
        }
    }

    /// Follows what the user sees: reads everything of a device whose page
    /// was opened, and of all of them when the window was shown.
    pub(super) fn set_shown(&mut self, shown: Shown) {
        let before = std::mem::replace(&mut self.shown, shown);
        if before == shown {
            return;
        }
        for index in 0..self.slots.len() {
            let slot = &self.slots[index];
            // Without a due question nothing may be asked now.
            let Some(next) = slot.ask.filter(|next| next.due.is_some()) else {
                continue;
            };
            let next = if before == Shown::Nothing || shown == Shown::Device(slot.key) {
                NextQuestion::everything(self.now)
            } else {
                NextQuestion {
                    due: Some(self.next_ask(index)),
                    ..next
                }
            };
            self.slots[index].ask = Some(next);
        }
    }

    /// Returns when the device in slot `index`, asked in this turn, is asked
    /// again.
    fn next_ask(&self, index: usize) -> Instant {
        self.now
            + match self.shown {
                Shown::Nothing => ASK_BATTERY_EVERY,
                Shown::Device(key) if key == self.slots[index].key => ASK_SHOWN_DEVICE_EVERY,
                Shown::Window | Shown::Device(_) => ASK_WHILE_WINDOW_SHOWN_EVERY,
            }
    }

    /// Asks nothing until [`Self::ask_everything`] is called.
    pub(super) fn stop_asking(&mut self) {
        for next in self.slots.iter_mut().filter_map(|slot| slot.ask.as_mut()) {
            next.due = None;
        }
    }

    /// Asks the devices whose question is due.
    pub(super) fn ask_devices(&mut self, vendor_apps_checked: bool) {
        let now = self.now;
        let is_due = |slot: &super::Slot| {
            slot.device.is_some()
                && slot
                    .ask
                    .and_then(NextQuestion::due)
                    .is_some_and(|due| now >= due)
        };
        if !self.slots.iter().any(is_due) {
            return;
        }
        // The vendor application would lose its answers to us, so look for it
        // before every question; nothing tells when it starts.
        if !vendor_apps_checked {
            self.check_vendor_apps(now);
        }
        // An answer can take seconds, and the app waits only a moment for
        // this thread when it exits.
        if self.save_due.is_some() {
            self.save_now();
        }
        for index in 0..self.slots.len() {
            if !is_due(&self.slots[index]) {
                continue;
            }
            if self.session_paused || self.is_vendor_app_running(index) {
                if let Some(next) = self.slots[index].ask.as_mut() {
                    next.due = None;
                }
                continue;
            }
            self.ask(index);
        }
    }

    /// Takes devices that must be asked away from the worker while `app` of
    /// their vendor runs, and reads them again once it stopped.
    pub(super) fn vendor_app_changed(&mut self, app: VendorApp, running: bool) {
        for index in 0..self.slots.len() {
            let slot = &mut self.slots[index];
            if slot.ask.is_none() || slot.info.vendor_id != app.vendor_id() {
                continue;
            }
            let mut next = NextQuestion::everything(self.now);
            if running {
                next.due = None;
            }
            slot.ask = Some(next);
            if running && slot.connected {
                self.mark_disconnected(index);
            }
        }
    }

    /// Handles a device that stopped answering: one that must be asked keeps
    /// its handle, which belongs to the transmitter and not to the device,
    /// unless the transmitter itself is gone.
    pub(super) fn lose_link(&mut self, index: usize, error: &Error) {
        if self.slots[index].ask.is_some() && matches!(error, Error::Timeout) {
            self.slots[index].ask = Some(NextQuestion::everything(self.next_ask(index)));
            self.mark_disconnected(index);
        } else {
            self.drop_handle(index);
        }
    }

    /// Takes the values a device that keeps its settings has now.
    pub(super) fn read_kept_settings(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        if let Some(device) = slot.device.as_mut()
            && let Some(kept) = slot.kept.as_mut()
        {
            *kept = slot
                .supported
                .iter()
                .filter_map(|kind| device.read(*kind).ok().flatten())
                .collect();
        }
    }

    fn is_vendor_app_running(&self, index: usize) -> bool {
        let vendor_id = self.slots[index].info.vendor_id;
        self.vendor_app_watches
            .iter()
            .any(|(app, _)| app.vendor_id() == vendor_id)
    }

    /// Asks the device in slot `index` what is due.
    fn ask(&mut self, index: usize) {
        let ask_again = self.next_ask(index);
        let slot = &mut self.slots[index];
        let (Some(next), Some(device)) = (slot.ask, slot.device.as_mut()) else {
            return;
        };
        let mut result = answer(device.as_mut(), next.question);
        if slot.connected && matches!(result, Err(Error::Timeout)) {
            result = answer(device.as_mut(), next.question);
        }
        let name = &slot.info.name;
        self.log.note(|| {
            let result = result.as_ref().map(|_| ()).map_err(ToString::to_string);
            format!("asked {name} for {:?}: {result:?}", next.question)
        });
        match result {
            Ok(battery) => {
                slot.ask = Some(NextQuestion {
                    question: Question::Battery,
                    due: Some(ask_again),
                });
                slot.connected = true;
                slot.lost_since = None;
                let changed = slot.battery != battery;
                slot.battery = battery;
                if changed {
                    self.mark_battery_oleds_dirty();
                }
                self.read_kept_settings(index);
                self.publish();
            }
            // It answers, but not as expected: keep what is known.
            Err(Error::Protocol { .. }) => {
                slot.ask = Some(NextQuestion {
                    due: Some(ask_again),
                    ..next
                });
            }
            Err(error) => self.lose_link(index, &error),
        }
    }
}

/// Asks `device` for its battery, and for everything else if `question` says
/// so. The battery comes first: when the device is off, only one request
/// waits for its answer.
fn answer(
    device: &mut dyn Device,
    question: Question,
) -> mygearpanel_core::Result<Option<Battery>> {
    let battery = device.battery()?;
    if question == Question::Everything {
        device.refresh()?;
    }
    Ok(battery)
}
