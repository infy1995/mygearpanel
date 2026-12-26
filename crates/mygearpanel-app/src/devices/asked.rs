//! Devices that never report on their own ([`Device::must_be_asked`]): when
//! the worker asks them, and what follows from the answers.
//!
//! Everything is read again when such a device is found, when the window is
//! shown or the page of the device opened, when the session is unlocked or
//! the computer wakes up, and when the vendor application stops. In between
//! only the battery is read, which also tells whether the device is on: the
//! less of the app the user sees ([`Shown`]), the more rarely. While the
//! window is shown, the changes the device reported are collected more often,
//! without a question ([`Device::take_changes`]). While the
//! session is locked, the computer sleeps or the vendor application runs
//! nothing is asked and nothing wakes the worker (CONTRIBUTING.md, "Stay
//! light").
//!
//! Also here: devices that keep their settings themselves, whose values are
//! read again at the same moments together with their battery, and those that
//! are closed while their vendor application runs
//! ([`VendorApp::needs_device_alone`]). One that answers nothing while it sleeps
//! and reports when it is back ([`Device::reports_waking`]) is asked nothing until
//! then. It may also be awake and have missed its questions, so opening its page
//! looks for it once.

use std::time::{Duration, Instant};

use mygearpanel_core::{Battery, Device, Error, Setting};

use super::{Environment, Msg, OTHER_PROGRAM_PAUSE, OTHER_PROGRAM_QUIET, Slot, VendorApp, Worker};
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

/// How often the changes that a connected device reported are collected while
/// the window is shown: its sidebar also tells whether a microphone is muted.
/// The device is not asked for anything then.
pub const COLLECT_CHANGES_EVERY: Duration = Duration::from_millis(500);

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
    /// When the changes the device reported are collected; `None` while the
    /// window is hidden. Counts only while a question is due.
    collect: Option<Instant>,
    /// When it answered the last question.
    asked: Option<Instant>,
}

impl NextQuestion {
    /// Asks for everything at `due`.
    pub(super) const fn everything(due: Instant) -> Self {
        Self {
            question: Question::Everything,
            due: Some(due),
            collect: None,
            asked: None,
        }
    }

    fn is_question_due(self, now: Instant) -> bool {
        self.due.is_some_and(|due| now >= due)
    }

    /// Returns when the worker has something to do for the device.
    pub(super) fn wakes_at(self) -> Option<Instant> {
        self.due
            .map(|due| self.collect.map_or(due, |collect| due.min(collect)))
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
    /// was opened, and of all of them when the window was shown. A silent
    /// keyboard is looked for then too, because its waking may not have been heard.
    pub(super) fn set_shown(&mut self, shown: Shown) {
        let before = std::mem::replace(&mut self.shown, shown);
        if before == shown {
            return;
        }
        if before == Shown::Nothing {
            self.look_for_all_silent();
        } else if let Shown::Device(key) = shown {
            self.look_for.push(key);
        }
        for index in 0..self.slots.len() {
            let slot = &self.slots[index];
            // It can be changed on the device, which does not tell.
            if slot.ask.is_none()
                && slot.kept.is_some()
                && (before == Shown::Nothing || shown == Shown::Device(slot.key))
            {
                self.kept_due.push(slot.key);
            }
            // Without a due question nothing may be asked now.
            let Some(next) = slot.ask.filter(|next| next.due.is_some()) else {
                continue;
            };
            let next = if before == Shown::Nothing || shown == Shown::Device(slot.key) {
                NextQuestion::everything(self.now)
            } else {
                NextQuestion {
                    // One that is due in this turn is still asked.
                    due: next
                        .due
                        .filter(|due| *due <= self.now)
                        .or_else(|| Some(self.next_ask(index))),
                    collect: self.next_collect().filter(|_| slot.connected),
                    ..next
                }
            };
            self.slots[index].ask = Some(next);
        }
    }

    /// Plans one look in this turn for every silent keyboard.
    pub(super) fn look_for_all_silent(&mut self) {
        let silent = self.slots.iter().filter(|slot| slot.is_silent());
        self.look_for.extend(silent.map(|slot| slot.key));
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

    /// Asks the devices whose question is due, and collects the changes that
    /// the others reported.
    pub(super) fn ask_devices(&mut self, vendor_apps_checked: bool) {
        let now = self.now;
        let has_question = |slot: &super::Slot| {
            slot.next_question()
                .is_some_and(|next| next.is_question_due(now))
        };
        if self.slots.iter().any(has_question) {
            // The vendor application would lose its answers to us, so look
            // for it before every question; nothing tells when it starts.
            if !vendor_apps_checked {
                self.check_vendor_apps(now);
            }
            // An answer can take seconds, and the app waits only a moment for
            // this thread when it exits.
            if self.save_due.is_some() {
                self.save_now();
            }
        }
        for index in 0..self.slots.len() {
            let Some(next) = self.slots[index].next_question() else {
                continue;
            };
            let is_question = next.is_question_due(now);
            if !is_question && next.wakes_at().is_none_or(|at| now < at) {
                continue;
            }
            if !self.session_state.is_active() || self.is_vendor_app_running(index) {
                self.slots[index].ask = Some(NextQuestion { due: None, ..next });
            } else if is_question {
                self.ask(index);
            } else {
                // Without looking for the vendor application: that costs 200
                // times as much. The device tells when that is needed.
                self.collect_changes(index);
            }
        }
    }

    /// Takes devices that must be asked away from the worker while `app` of
    /// their vendor runs, and reads them again once it stopped.
    pub(super) fn vendor_app_changed(&mut self, app: VendorApp, running: bool) {
        if app.needs_device_alone() {
            self.leave_alone(app, running);
        }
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

    /// Closes the devices of the vendor application `app` while it runs,
    /// and looks for them again once it stopped.
    fn leave_alone(&mut self, app: VendorApp, running: bool) {
        for index in 0..self.slots.len() {
            let slot = &mut self.slots[index];
            if slot.info.vendor_id != app.vendor_id() {
                continue;
            }
            slot.closed_for = running.then_some(app);
            slot.lost_since = Some(self.now);
            if running {
                slot.note_silent_keys();
                slot.device = None;
                self.mark_disconnected(index);
            } else {
                self.retries.refill();
                self.rescan_due = true;
            }
        }
    }

    /// Handles a device that stopped answering: one that must be asked keeps
    /// its handle, which belongs to the transmitter and not to the device,
    /// unless the transmitter itself is gone. So does one that reports when it
    /// wakes up; nothing looks for it until then.
    pub(super) fn lose_link(&mut self, index: usize, error: &Error) {
        let slot = &self.slots[index];
        let is_asked = slot.ask.is_some();
        if matches!(error, Error::Timeout) && (is_asked || slot.reports_waking()) {
            if is_asked {
                self.slots[index].ask = Some(NextQuestion::everything(self.next_ask(index)));
            }
            self.mark_disconnected(index);
        } else {
            self.lose_handle(index, error);
        }
    }

    /// Takes the values a device that keeps its settings has now. A value
    /// that cannot be read stays as it was.
    ///
    /// # Errors
    ///
    /// Returns the error if the device does not answer; the rest is not read
    /// then, because every question would wait as long again.
    pub(super) fn read_kept_settings(&mut self, index: usize) -> mygearpanel_core::Result<()> {
        let slot = &mut self.slots[index];
        if let Some(device) = slot.device.as_mut()
            && let Some(kept) = slot.kept.as_mut()
        {
            for &kind in &slot.supported {
                let setting = match device.read(kind) {
                    Ok(setting) => setting,
                    Err(error) if super::is_link_error(&error) => return Err(error),
                    Err(_) => continue,
                };
                kept.retain(|old| old.kind() != kind);
                kept.extend(setting);
            }
        }
        Ok(())
    }

    /// Reads the values of a device that keeps its settings again after a change
    /// that it answered. One that fell asleep since then is not connected any more;
    /// every other error shows at the next request.
    pub(super) fn read_after_change(&mut self, index: usize) {
        if let Err(error @ Error::Timeout) = self.read_kept_settings(index)
            && self.slots[index].reports_waking()
        {
            self.lose_link(index, &error);
        }
    }

    /// Reads the battery of a device that keeps its settings, unless it is one
    /// that must be asked, which has its own times for that. A level that cannot
    /// be read stays as it was.
    ///
    /// # Errors
    ///
    /// Returns the error if the device does not answer.
    pub(super) fn read_kept_battery(&mut self, index: usize) -> mygearpanel_core::Result<()> {
        let slot = &mut self.slots[index];
        if slot.kept.is_none() || slot.ask.is_some() {
            return Ok(());
        }
        let Some(device) = slot.device.as_mut() else {
            return Ok(());
        };
        match device.battery() {
            Ok(Some(battery)) => self.take_battery(index, battery),
            Err(error) if super::is_link_error(&error) => return Err(error),
            Ok(None) | Err(_) => {}
        }
        Ok(())
    }

    /// Remembers a value that a device which keeps its settings has taken.
    pub(super) fn keep(&mut self, index: usize, setting: Setting) {
        if let Some(kept) = self.slots[index].kept.as_mut() {
            kept.retain(|old| old.kind() != setting.kind());
            kept.push(setting);
        }
    }

    /// Plans to read the values of the device in slot `index` again, because
    /// another program, such as the command line tool, talks to it and may
    /// change them: once that is quiet, and only while its page is shown.
    pub(super) fn plan_reading(&mut self, index: usize) {
        if !self.shows_kept_values(index) {
            return;
        }
        let company = &mut self.slots[index].company;
        let quiet = self.now + OTHER_PROGRAM_QUIET;
        let soonest = company.read.map(|read| read + OTHER_PROGRAM_PAUSE);
        company.read_at = Some(soonest.map_or(quiet, |soonest| soonest.max(quiet)));
    }

    /// Tells whether the user sees the values of the device in slot `index`,
    /// which it keeps itself.
    fn shows_kept_values(&self, index: usize) -> bool {
        let slot = &self.slots[index];
        slot.kept.is_some()
            && slot.ask.is_none()
            && self.shown == Shown::Device(slot.key)
            && self.session_state.is_active()
    }

    /// Reads the values that are wanted again, and the battery: the user looks at
    /// them, the session was unlocked, or another program may have changed them.
    /// One that sleeps is only looked for, when that is planned.
    pub(super) fn read_due_settings(&mut self, vendor_apps_checked: bool) {
        for index in 0..self.slots.len() {
            let company = &mut self.slots[index].company;
            // Opening the page or an unlock reads them anyway.
            if company.read_at.take_if(|at| self.now >= *at).is_some()
                && self.shows_kept_values(index)
            {
                self.slots[index].company.read = Some(self.now);
                self.kept_due.push(self.slots[index].key);
            }
            let slot = &mut self.slots[index];
            // Unlocking looks for it anyway.
            if slot.look_at.take_if(|at| self.now >= *at).is_some()
                && self.session_state.is_active()
            {
                self.look_for.push(slot.key);
            }
        }
        let due = std::mem::take(&mut self.kept_due);
        let mut look_for = std::mem::take(&mut self.look_for);
        look_for.retain(|key| {
            let mut slots = self.slots.iter();
            slots.any(|slot| slot.key == *key && slot.is_silent())
        });
        if due.is_empty() && look_for.is_empty() {
            return;
        }
        if !vendor_apps_checked {
            self.check_vendor_apps(self.now);
        }
        for index in 0..self.slots.len() {
            let slot = &self.slots[index];
            if !due.contains(&slot.key) || slot.is_silent() {
                continue;
            }
            let read = self.read_kept_settings(index);
            if let Err(error) = read.and_then(|()| self.read_kept_battery(index)) {
                self.lose_link(index, &error);
            }
        }
        self.look_for_silent(&look_for);
        // Events that came with the answers wake nobody.
        self.events_waiting = true;
        self.publish();
    }

    /// Looks once for those of the devices `keys` that are silent and takes over
    /// the ones that answer. The handle of the others stays, to tell when they wake
    /// up. This is no rescan: no other device is connected, and a failure plans no
    /// retry.
    fn look_for_silent(&mut self, keys: &[DeviceKey]) {
        let silent: Vec<DeviceKey> = self
            .slots
            .iter()
            .filter(|slot: &&Slot| slot.is_silent() && keys.contains(&slot.key))
            .map(|slot| slot.key)
            .collect();
        // A rescan in this turn finds them too.
        let rescans = self.rescan_due || self.retries.due.is_some_and(|due| self.now >= due);
        if rescans || silent.is_empty() {
            return;
        }
        // An answer can take seconds, and the app may exit meanwhile.
        if self.save_due.is_some() {
            self.save_now();
        }
        let skip =
            |vendor_id, product_id, _| !silent.contains(&DeviceKey::new(vendor_id, product_id));
        let mut failures = Vec::new();
        let found = self
            .environment
            .discover(&skip, &mut |note| failures.push(note), &mut |_| {});
        for note in failures {
            self.log.note(|| note);
        }
        let awake: Vec<_> = found
            .into_iter()
            .filter(|device| !device.is_waiting())
            .collect();
        for key in &silent {
            self.log.note(|| {
                let is_found = awake.iter().any(|device| {
                    let info = device.info();
                    DeviceKey::new(info.vendor_id, info.product_id) == *key
                });
                let result = if is_found { "found" } else { "no answer" };
                format!("looked for {key}: {result}")
            });
        }
        for device in awake {
            self.attach(device);
        }
    }

    fn is_vendor_app_running(&self, index: usize) -> bool {
        let vendor_id = self.slots[index].info.vendor_id;
        self.vendor_app_watches
            .iter()
            .any(|(app, _)| app.vendor_id() == vendor_id)
    }

    /// Returns when the changes the devices reported are collected next.
    fn next_collect(&self) -> Option<Instant> {
        (self.shown != Shown::Nothing).then(|| self.now + COLLECT_CHANGES_EVERY)
    }

    /// Takes the changes the device in slot `index` reported.
    fn collect_changes(&mut self, index: usize) {
        let collect = self.next_collect();
        let slot = &mut self.slots[index];
        let (Some(next), Some(device)) = (slot.ask.as_mut(), slot.device.as_mut()) else {
            return;
        };
        next.collect = collect;
        match device.take_changes() {
            Ok(is_outdated) => {
                if is_outdated {
                    // Perhaps the vendor application has just started. It is
                    // looked for before the question, and until then nothing
                    // more is taken from it. Not more often than on the page
                    // of the device, should another program ask all the time.
                    let soonest = next.asked.map(|at| at + ASK_SHOWN_DEVICE_EVERY);
                    let due = soonest.map_or(self.now, |at| at.max(self.now));
                    *next = NextQuestion::everything(due);
                }
                let _ = self.read_kept_settings(index);
                self.publish();
            }
            // Not as expected: keep what is known.
            Err(Error::Protocol { .. }) => {}
            Err(error) => self.lose_link(index, &error),
        }
    }

    /// Asks the device in slot `index` what is due.
    fn ask(&mut self, index: usize) {
        let ask_again = self.next_ask(index);
        let collect = self.next_collect();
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
                    collect,
                    asked: Some(self.now),
                });
                slot.connected = true;
                slot.lost_since = None;
                let changed = slot.battery != battery;
                slot.battery = battery;
                self.batteries.note_level(slot.key);
                if changed {
                    self.mark_battery_oleds_dirty();
                }
                let _ = self.read_kept_settings(index);
                self.publish();
            }
            // It answers, but not as expected: keep what is known.
            Err(Error::Protocol { .. }) => {
                slot.ask = Some(NextQuestion {
                    due: Some(ask_again),
                    collect,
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
