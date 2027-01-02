//! Devices that never report on their own ([`Device::must_be_asked`]): when
//! the worker asks them, and what follows from the answers.
//!
//! Everything is read again when such a device is found, when the window is
//! shown or the page of the device opened, when the session is unlocked or
//! the computer wakes up, and when the vendor application stops. In between
//! only the battery is read, which also tells whether the device is on: the
//! less of the app the user sees ([`Shown`]), the more rarely. While the
//! window is shown, the changes the device reported are collected more often,
//! without a question ([`Device::take_changes`]), and while its page is shown, the spare
//! battery of a headset is read after its battery ([`Device::spare_battery`]). While the
//! session is locked, the computer sleeps or the vendor application runs
//! nothing is asked and nothing wakes the worker (CONTRIBUTING.md, "Stay
//! light").
//!
//! Also here: devices that keep their settings themselves, whose values are
//! read again at the same moments together with their battery, and those that
//! are closed while their vendor application runs
//! ([`VendorApp::needs_device_alone`]). One that answers nothing while it sleeps
//! and reports when it is back ([`Device::reports_waking`]) is asked nothing until
//! then, except whether it is awake if that report
//! [can be missing](Device::can_miss_waking) and the user sees it. It may also be awake and have missed its questions, so opening its page
//! looks for it once.
//!
//! How often a device is asked is its own choice ([`Device::ask_schedule`]). One
//! that reports everything else, but not its level, has such times too, and is
//! asked for the level ([`Question::Level`]) by the same rules, but only while it
//! is connected. For a while after the page began to show the light it stores, that is
//! read with the level.

use std::collections::BTreeSet;
use std::mem;
use std::time::{Duration, Instant};

use mygearpanel_core::{AskSchedule, Battery, Connection, Device, Error, Setting};

use super::stored_light::{complete_setting, remember_color};
use super::{Environment, Msg, OTHER_PROGRAM_PAUSE, OTHER_PROGRAM_QUIET, Slot, VendorApp, Worker};
use crate::settings_store::DeviceKey;

/// How often a device that must be asked is asked for its battery, or, while
/// it does not answer, whether it is back, unless it has
/// [times of its own](Device::ask_schedule).
pub const ASK_BATTERY_EVERY: Duration = AskSchedule::DEFAULT.hidden;

/// [`ASK_BATTERY_EVERY`] while the window is shown: its bar tells
/// whether the device is connected.
pub const ASK_WHILE_WINDOW_SHOWN_EVERY: Duration = AskSchedule::DEFAULT.window;

/// [`ASK_BATTERY_EVERY`] while the page of the device is shown.
pub const ASK_SHOWN_DEVICE_EVERY: Duration = AskSchedule::DEFAULT.page;

/// How much too early a question may come at most when another device is asked
/// anyway, so that both need one wakeup. Not for the device whose page is shown.
const ASK_EARLIER_BY: Duration = Duration::from_secs(10);

/// The part of its own pause by which a question may come too early at most, so that
/// a device that is asked often is not asked much more often.
const ASK_EARLIER_PART: u32 = 4;

/// How long after the start of a [`Question::Level`] without an answer the next one
/// starts.
const ASK_LEVEL_AGAIN_AFTER: Duration = Duration::from_secs(5);

/// The same for a device whose [reports can be missing](Device::can_miss_waking). If it
/// only missed the questions, [`ASK_IF_AWAKE_EVERY`] soon finds it again.
const ASK_SOONER_AGAIN_AFTER: Duration = Duration::from_secs(2);

/// How many of them in a row must stay without an answer until the device counts
/// as asleep. Each holds up the other devices, so they are not asked at once.
const ASK_LEVEL_TRIES: usize = 3;

/// How often at most a device that is silent, but does not report when it is back, is
/// asked for its level: every try can hold up the others for more than a second.
const ASK_SILENT_EVERY: Duration = Duration::from_secs(20);

/// How often a silent device is [asked whether it is awake](Device::ask_if_awake)
/// while the user sees it.
const ASK_IF_AWAKE_EVERY: Duration = Duration::from_secs(10);

/// How long after the last key press or mouse move that is still asked: nobody
/// wakes a keyboard without using the computer.
const IN_USE_FOR: Duration = Duration::from_secs(20);

/// How often the changes that a connected device reported are collected while
/// the window is shown: its bar also tells whether a microphone is muted.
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
    /// Its battery, with one request: the device reports the rest.
    Level,
}

/// The next question for a device that does not report everything.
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
    /// How many questions in a row had no answer, for [`Question::Level`].
    misses: usize,
    schedule: AskSchedule,
}

impl NextQuestion {
    /// Returns the first question for `device`, or `None` if it reports everything.
    /// One that must be asked is asked at `now`. The level of another one was just
    /// read, unless it is not connected, so it has no due question yet.
    pub(super) fn first(device: &dyn Device, now: Instant) -> Option<Self> {
        let must_be_asked = device.must_be_asked();
        device.ask_schedule().map(|schedule| Self {
            question: if must_be_asked {
                Question::Everything
            } else {
                Question::Level
            },
            due: must_be_asked.then_some(now),
            collect: None,
            asked: None,
            misses: 0,
            schedule,
        })
    }

    /// Asks at `due`, for everything unless the device reports the rest.
    fn anew(self, due: Option<Instant>) -> Self {
        Self {
            question: match self.question {
                Question::Level => Question::Level,
                Question::Everything | Question::Battery => Question::Everything,
            },
            due,
            collect: None,
            asked: None,
            misses: 0,
            ..self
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

impl Slot {
    /// Tells whether the device never reports on its own.
    pub(super) fn must_be_asked(&self) -> bool {
        self.ask.is_some() && !self.is_asked_for_level()
    }

    /// Tells whether the device is open and asked by its schedule also while it does
    /// not answer, because it does not report when it is back.
    pub(super) fn is_asked_while_silent(&self) -> bool {
        self.device.is_some() && self.ask.is_some() && !self.reports_waking()
    }

    /// Takes the questions without an answer as answered.
    pub(super) fn forget_misses(&mut self) {
        if let Some(next) = self.ask.as_mut() {
            next.misses = 0;
        }
    }

    /// Asks nothing until the level was read again, if the device is asked for that
    /// only and reports when it is back.
    pub(super) fn stop_asking_for_level(&mut self) {
        if self.is_asked_for_level()
            && !self.is_asked_while_silent()
            && let Some(next) = self.ask.as_mut()
        {
            next.due = None;
        }
    }

    /// Returns what the user sees of this device while the app shows `shown`. The
    /// taskbar tells whether a device is there, as the window does; that matters for
    /// one whose [reports can be missing](Device::can_miss_waking).
    fn shown_with(&self, shown: Shown) -> Shown {
        let is_seen = self.is_on_taskbar && self.is_asked_for_level() && self.can_miss_waking();
        if shown == Shown::Nothing && is_seen {
            Shown::Window
        } else {
            shown
        }
    }

    /// Returns the time between two questions while the user sees `shown`.
    fn ask_pause(&self, shown: Shown) -> Duration {
        let schedule = self.ask.map_or(AskSchedule::DEFAULT, |next| next.schedule);
        let pause = match self.shown_with(shown) {
            Shown::Nothing => schedule.hidden,
            Shown::Device(key) if key == self.key => schedule.page,
            Shown::Window | Shown::Device(_) => schedule.window,
        };
        if !self.connected && self.is_asked_for_level() {
            pause.max(ASK_SILENT_EVERY)
        } else {
            pause
        }
    }

    /// Tells whether the device is asked for its level, but reports the rest.
    pub(super) fn is_asked_for_level(&self) -> bool {
        self.ask
            .is_some_and(|next| next.question == Question::Level)
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Plans to read everything of the devices that must be asked in this
    /// turn. The level of the others is read with their settings, unless they do
    /// not answer: those are asked once whether they are back.
    pub(super) fn ask_everything(&mut self) {
        for slot in &mut self.slots {
            if slot.must_be_asked() || !slot.connected && slot.is_asked_while_silent() {
                slot.ask = slot.ask.map(|next| next.anew(Some(self.now)));
            }
        }
    }

    /// Plans the next question for the level of the device in slot `index`, if it
    /// is asked for that: it was read just now.
    pub(super) fn plan_level(&mut self, index: usize) {
        let due = self.next_ask(index);
        let slot = &mut self.slots[index];
        if slot.is_asked_for_level() {
            slot.answered = self.now;
            slot.ask = slot.ask.map(|next| next.anew(due));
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
        for slot in &mut self.slots {
            if shown == Shown::Device(slot.key) {
                slot.firmware.page_opened();
            }
        }
        for index in 0..self.slots.len() {
            let slot = &self.slots[index];
            // It can be changed on the device, which does not tell.
            if !slot.must_be_asked()
                && slot.keeps_all
                && (before == Shown::Nothing || shown == Shown::Device(slot.key))
            {
                self.kept_due.push(slot.key);
            }
            // Without a due question nothing may be asked now.
            let Some(next) = slot.ask.filter(|next| next.due.is_some()) else {
                continue;
            };
            let next = if before == Shown::Nothing || shown == Shown::Device(slot.key) {
                next.anew(Some(self.now))
            } else {
                NextQuestion {
                    // One that is due in this turn is still asked. A question for
                    // the level stays as planned, however often the page changes:
                    // until then nothing tells that the device sleeps.
                    due: next
                        .due
                        .filter(|due| *due <= self.now || slot.is_asked_for_level())
                        .or_else(|| self.next_ask(index)),
                    collect: self
                        .next_collect()
                        .filter(|_| slot.connected && slot.must_be_asked()),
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

    /// Follows which devices the user wants on the taskbar. The next question for the
    /// level of one that is new there comes after its shorter time from now.
    pub(super) fn set_on_taskbar(&mut self, devices: BTreeSet<DeviceKey>) {
        self.on_taskbar = devices;
        for index in 0..self.slots.len() {
            let slot = &mut self.slots[index];
            slot.is_on_taskbar = self.on_taskbar.contains(&slot.key);
            let soonest = self.next_ask(index);
            let slot = &mut self.slots[index];
            if slot.is_asked_for_level()
                && let Some(next) = slot.ask.as_mut()
            {
                next.due = next.due.map(|due| soonest.map_or(due, |at| due.min(at)));
            }
        }
    }

    /// Asks the silent devices that the user sees whether they are awake: the
    /// report that they woke up can be missing (sonix.md). It waits for no answer.
    pub(super) fn ask_silent_if_awake(&mut self) {
        for index in 0..self.slots.len() {
            let slot = &self.slots[index];
            let is_wanted = !slot.connected
                && slot.can_miss_waking()
                && slot.is_asked_for_level()
                && slot.shown_with(self.shown) != Shown::Nothing
                && self.session_state.is_active()
                && !self.is_vendor_app_running(index);
            let due = slot.ask_if_awake_at.filter(|_| is_wanted);
            let next = self.now + ASK_IF_AWAKE_EVERY;
            let is_due = due.is_some_and(|due| self.now >= due);
            let slot = &mut self.slots[index];
            slot.ask_if_awake_at = is_wanted.then(|| due.filter(|_| !is_due).unwrap_or(next));
            if !is_due {
                continue;
            }
            let is_in_use = |idle| idle < IN_USE_FOR;
            if self.environment.idle_time().is_none_or(is_in_use)
                && let Some(device) = slot.device.as_mut()
                && let Err(error) = device.ask_if_awake()
            {
                self.lose_link(index, &error);
            }
        }
    }

    /// Returns when the device in slot `index`, asked in this turn, is asked
    /// again; `None`: not before the session is unlocked, which plans it anew.
    fn next_ask(&self, index: usize) -> Option<Instant> {
        let is_active = self.session_state.is_active();
        is_active.then(|| self.now + self.slots[index].ask_pause(self.shown))
    }

    /// Asks nothing until [`Self::ask_everything`] is called.
    pub(super) fn stop_asking(&mut self) {
        for next in self.slots.iter_mut().filter_map(|slot| slot.ask.as_mut()) {
            next.due = None;
        }
    }

    /// Asks the devices whose question is due, and collects the changes that
    /// the others reported. A question that is due soon is asked with them.
    pub(super) fn ask_devices(&mut self, vendor_apps_checked: bool) {
        let now = self.now;
        let shown = self.shown;
        let is_due_by = |slot: &Slot, by: Instant| {
            slot.next_question()
                .is_some_and(|next| next.is_question_due(by))
        };
        let is_any_due = self.slots.iter().any(|slot| is_due_by(slot, now));
        let has_question = |slot: &Slot| {
            let may_come_early = is_any_due
                && shown != Shown::Device(slot.key)
                && slot.ask.is_some_and(|next| next.misses == 0);
            let earlier_by = ASK_EARLIER_BY.min(slot.ask_pause(shown) / ASK_EARLIER_PART);
            is_due_by(slot, now) || may_come_early && is_due_by(slot, now + earlier_by)
        };
        if is_any_due {
            // The vendor application would lose its answers to us, so look
            // for it before every question; nothing tells when it starts. That
            // costs more than a question, so not for a vendor without one.
            let needs_check = |slot: &Slot| {
                let mut apps = VendorApp::ALL.iter();
                has_question(slot) && apps.any(|app| app.vendor_id() == slot.info.vendor_id)
            };
            if !vendor_apps_checked && self.slots.iter().any(needs_check) {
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
            let is_question = has_question(&self.slots[index]);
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
            let Some(next) = slot.ask.filter(|_| slot.info.vendor_id == app.vendor_id()) else {
                continue;
            };
            let mut next = next.anew(Some(self.now));
            if running || slot.is_silent() && !slot.is_asked_while_silent() {
                next.due = None;
            }
            slot.ask = Some(next);
            if running && slot.connected && slot.must_be_asked() {
                self.mark_disconnected(index);
            }
        }
    }

    /// Closes the devices of the vendor application `app` while it runs,
    /// and looks for them again once it stopped.
    fn leave_alone(&mut self, app: VendorApp, running: bool) {
        for index in 0..self.slots.len() {
            if self.slots[index].info.vendor_id != app.vendor_id() {
                continue;
            }
            if running {
                self.save_device_changes(index);
            }
            let slot = &mut self.slots[index];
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

    /// Handles a device that stopped answering. One with a schedule keeps its
    /// handle, unless that broke, and is asked by it until it answers. So does one
    /// that reports when it wakes up; it is asked nothing until then.
    pub(super) fn lose_link(&mut self, index: usize, error: &Error) {
        let slot = &self.slots[index];
        let is_asked = slot.is_asked_while_silent();
        if matches!(error, Error::Timeout) && (is_asked || slot.reports_waking()) {
            self.settle_use(index, false);
            self.mark_disconnected(index);
            if is_asked {
                let due = self.next_ask(index);
                let slot = &mut self.slots[index];
                slot.ask = slot.ask.map(|next| next.anew(due));
            }
        } else {
            self.lose_handle(index, error);
        }
    }

    /// Takes the values that the device keeps itself as they are now. A value
    /// that cannot be read stays as it was. What the device does not tell of its
    /// light comes from the settings file.
    ///
    /// # Errors
    ///
    /// Returns the error if the device does not answer; the rest is not read
    /// then, because every question would wait as long again.
    pub(super) fn read_kept_settings(&mut self, index: usize) -> mygearpanel_core::Result<()> {
        let slot = &mut self.slots[index];
        let mut is_new_color = false;
        let mut result = Ok(());
        if let Some(device) = slot.device.as_mut() {
            for &kind in &slot.kept_kinds {
                let setting = match device.read(kind) {
                    Ok(setting) => setting,
                    Err(error) if super::is_link_error(&error) => {
                        result = Err(error);
                        break;
                    }
                    Err(_) => continue,
                };
                is_new_color |=
                    setting.is_some_and(|read| remember_color(&mut self.store, slot.key, read));
                slot.kept.retain(|old| old.kind() != kind);
                slot.kept.extend(
                    setting.map(|setting| complete_setting(&self.store, slot.key, setting)),
                );
            }
        }
        if is_new_color {
            self.schedule_save();
        }
        result
    }

    /// Reads the values that the device keeps itself again after a change that it
    /// answered. One that fell asleep since then is not connected any more;
    /// every other error shows at the next request.
    pub(super) fn read_after_change(&mut self, index: usize) {
        if let Err(error @ Error::Timeout) = self.read_kept_settings(index)
            && self.slots[index].reports_waking()
        {
            self.lose_link(index, &error);
        }
    }

    /// Reads the battery of a device that keeps its settings and is asked for its
    /// level only: one that must be asked has its own times for that, and every other
    /// one reports it. A level that cannot be read stays as it was.
    ///
    /// # Errors
    ///
    /// Returns the error if the device does not answer.
    pub(super) fn read_kept_battery(&mut self, index: usize) -> mygearpanel_core::Result<()> {
        let slot = &mut self.slots[index];
        if !slot.keeps_all || !slot.is_asked_for_level() {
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
        self.plan_level(index);
        Ok(())
    }

    /// Remembers the value of a setting that the device in slot `index` keeps itself.
    pub(super) fn keep(&mut self, index: usize, setting: Setting) {
        let slot = &mut self.slots[index];
        if slot.keeps(setting.kind()) {
            slot.kept.retain(|old| old.kind() != setting.kind());
            let setting = complete_setting(&self.store, slot.key, setting);
            slot.kept.push(setting);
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
        slot.keeps_all
            && !slot.must_be_asked()
            && self.shown == Shown::Device(slot.key)
            && self.session_state.is_active()
    }

    /// Reads the values that are wanted again, and the battery: the user looks at
    /// them, the session was unlocked, or another program may have changed them.
    /// One that sleeps is only looked for, when that is planned.
    pub(super) fn read_due_settings(&mut self, vendor_apps_checked: bool) {
        for index in 0..self.slots.len() {
            let slot = &mut self.slots[index];
            let is_settled = slot.company.read_at.take_if(|at| self.now >= *at).is_some();
            if is_settled {
                slot.firmware.read_again();
            }
            // Opening the page or an unlock reads them anyway.
            if is_settled && self.shows_kept_values(index) {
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
        // Every other silent one is asked itself.
        let is_wanted =
            |slot: &&Slot| slot.is_silent() && slot.reports_waking() && keys.contains(&slot.key);
        let silent: Vec<DeviceKey> = self
            .slots
            .iter()
            .filter(is_wanted)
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
        // On Bluetooth only the handle that is open already can tell that it woke up.
        let on_bluetooth: Vec<DeviceKey> = self
            .slots
            .iter()
            .filter(|slot| slot.device.is_some() && slot.connection == Connection::Bluetooth)
            .map(|slot| slot.key)
            .collect();
        let skip = |vendor_id, product_id, on| {
            let key = DeviceKey::new(vendor_id, product_id);
            !silent.contains(&key)
                || on == Some(Connection::Bluetooth) && on_bluetooth.contains(&key)
        };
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

    pub(super) fn is_vendor_app_running(&self, index: usize) -> bool {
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
                    let soonest = next.asked.map(|at| at + next.schedule.page);
                    let due = soonest.map_or(self.now, |at| at.max(self.now));
                    *next = next.anew(Some(due));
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
        let slot = &mut self.slots[index];
        let must_be_asked = slot.must_be_asked();
        let (Some(next), Some(device)) = (slot.ask, slot.device.as_mut()) else {
            return;
        };
        let mut result = answer(device.as_mut(), next.question);
        if must_be_asked && slot.connected && matches!(result, Err(Error::Timeout)) {
            result = answer(device.as_mut(), next.question);
        }
        let name = &slot.info.name;
        self.log.note(|| {
            let result = result.as_ref().map(|_| ()).map_err(ToString::to_string);
            format!("asked {name} for {:?}: {result:?}", next.question)
        });
        if !must_be_asked {
            self.take_level(index, result);
            return;
        }
        let collect = self.next_collect();
        let slot = &mut self.slots[index];
        match result {
            Ok(battery) => {
                slot.ask = Some(NextQuestion {
                    question: Question::Battery,
                    due: ask_again,
                    collect,
                    asked: Some(self.now),
                    ..next
                });
                let was_away = !mem::replace(&mut slot.connected, true);
                slot.lost_since = None;
                if was_away {
                    slot.spare_battery = None;
                }
                let changed = slot.battery != battery;
                slot.battery = battery;
                self.batteries.note_level(slot.key);
                if changed {
                    self.mark_battery_oleds_dirty();
                }
                let _ = self.read_kept_settings(index);
                if was_away {
                    self.look_for_backup(index);
                }
                self.publish();
                self.read_spare_battery(index);
            }
            // It answers, but not as expected: keep what is known.
            Err(Error::Protocol { .. }) => {
                slot.ask = Some(NextQuestion {
                    due: ask_again,
                    collect,
                    ..next
                });
            }
            Err(error) => self.lose_link(index, &error),
        }
    }

    /// Reads the spare battery of the device in slot `index` if its page is
    /// shown. An error only leaves it out: the next question tells whether the device is
    /// still there.
    fn read_spare_battery(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        let Some(device) = slot.device.as_mut() else {
            return;
        };
        if self.shown != Shown::Device(slot.key) {
            return;
        }
        let spare = device.spare_battery().unwrap_or_default();
        if mem::replace(&mut slot.spare_battery, spare) != spare {
            self.publish();
        }
    }

    /// Takes the answer to a [`Question::Level`]. Without one it is asked again a
    /// little later; after [`ASK_LEVEL_TRIES`] the device stopped answering. One that
    /// had stopped is connected again by its answer, and has one try at a time.
    fn take_level(&mut self, index: usize, result: mygearpanel_core::Result<Option<Battery>>) {
        // Events that came with the answer wake nobody.
        self.events_waiting = true;
        let ask_again = self.next_ask(index);
        let slot = &mut self.slots[index];
        let was_silent = !slot.connected;
        let again_after = if slot.can_miss_waking() {
            ASK_SOONER_AGAIN_AFTER
        } else {
            ASK_LEVEL_AGAIN_AFTER
        };
        match result {
            Err(Error::Timeout) if was_silent => {
                slot.ask = slot.ask.map(|next| next.anew(ask_again));
                return;
            }
            Err(Error::Timeout)
                if let Some(next) = slot.ask.as_mut()
                    && next.misses + 1 < ASK_LEVEL_TRIES =>
            {
                next.misses += 1;
                next.due = Some(self.now + again_after);
                return;
            }
            Err(error) if super::is_link_error(&error) => {
                self.lose_link(index, &error);
                return;
            }
            Ok(Some(battery)) if slot.battery == Some(battery) && !was_silent => {
                self.batteries.note_level(slot.key);
            }
            Ok(Some(battery)) => {
                self.take_battery(index, battery);
                self.publish();
            }
            // It answers, but not as expected: keep what is known.
            Ok(None) | Err(_) => {}
        }
        // First, because a silent device is asked less often.
        self.slots[index].connected = true;
        self.plan_level(index);
        if was_silent {
            self.slots[index].lost_since = None;
            if self.take_control(index) {
                self.sync(index);
            }
            self.publish();
        } else {
            self.follow_stored_light(index);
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
    if question == Question::Level {
        return device.try_battery();
    }
    let battery = device.battery()?;
    if question == Question::Everything {
        device.refresh()?;
    }
    Ok(battery)
}
