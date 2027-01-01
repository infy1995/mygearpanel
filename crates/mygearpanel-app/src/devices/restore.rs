//! Putting the backup of a device back, as far as the device takes it.
//!
//! First the backup is compared with what the device holds now, and only when the user
//! has seen what differs it is written. Both are one call of the driver for each part and
//! turn, so that other devices need not wait for all of them. Meanwhile other changes of
//! the device wait. The file of the backup is only read.
//!
//! A device that must be asked tells what it told last, so it is read anew before the first
//! comparison, and once more after the last write: then every part is compared again. A
//! setting that another write changed is written once more.

use std::collections::VecDeque;
use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

use mygearpanel_core::{
    Backup, BackupContents, Device, DeviceInfo, Equalizer, Error, HeadsetSettingKind, KeyLayer,
    Setting, SettingKind, StoredColor, StoredEffects, StoredLight, TableOutcome, is_whole_backup,
};

use super::backup::{Backups, ChangeError};
use super::curve::custom_of;
use super::stored_light::{complete, remember_color, saved_light};
use super::stored_tables::Table;
use super::{Environment, FailedAction, FailureReason, Msg, Worker, is_link_error};
use crate::data_file::read_patiently;
use crate::settings_store::{DeviceKey, SettingsStore};

/// What the user asks of the backup of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreTask {
    /// Find out what differs from it now. Nothing is changed.
    Compare,
    /// Put back what differed, or what is still missing after a failure.
    Restore,
    /// Forget what was found.
    Close,
}

/// A part of a backup that is put back at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestorePart {
    /// What the keys do on a layer.
    Keys(KeyLayer),
    /// The colors of the keys.
    KeyColors,
    /// A single setting.
    Setting(SettingKind),
    /// The curve of an equalizer that uses none of the presets.
    Curve(Equalizer),
}

/// The backup of a device, and what is being done with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreView {
    /// The file.
    pub backup: BackupState,
    /// What is being done with it.
    pub state: RestoreState,
    /// What the last comparison found; nothing before it is over.
    pub found: Comparison,
}

/// What is known of the file of a backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupState {
    /// There is none yet: nothing was changed so far.
    Missing,
    /// It is damaged, or could not be read.
    Unreadable,
    /// It can be put back.
    Saved {
        /// When it was saved, by the local clock in seconds since 1970, if Windows
        /// tells.
        at: Option<u64>,
        /// What it holds, in the order in which it is put back.
        parts: Vec<RestorePart>,
        /// Whether an earlier one is damaged, so this one was made after other changes.
        follows_damaged: bool,
    },
}

/// How far the restore of a backup is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreState {
    /// Nobody has asked for one.
    Idle,
    /// The device is asked what it holds.
    Comparing,
    /// It is known what differs; the user decides.
    Compared,
    /// The parts that differ are being written.
    Restoring {
        /// Those that are back.
        restored: Vec<RestorePart>,
        /// The one that is being written.
        current: RestorePart,
        /// Those that are written after it.
        waiting: Vec<RestorePart>,
    },
    /// These parts, all that differed, are back.
    Restored(Vec<RestorePart>),
    /// It ended early.
    Failed(RestoreFailure),
}

/// What a restore would change, and what it would not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparison {
    /// The parts that differ and can be put back.
    pub parts: Vec<RestorePart>,
    /// The parts that differ and stay as they are.
    pub left_out: Vec<RestorePart>,
    /// How many keys play a macro now, which they keep.
    pub kept_macros: usize,
    /// How many keys played a macro in the backup and get their default.
    pub lost_macros: usize,
    /// Whether the backup has the factory reset on a key, which is not put back.
    pub leaves_out_reset: bool,
    /// How many keys get their default, because the other key of their pair in the backup
    /// plays a macro now.
    pub lost_pairs: usize,
    /// What is special about the light.
    pub light: Option<LightNote>,
    /// Whether lights stay as they are because their charging hub is not there.
    pub is_hub_missing: bool,
    /// The equalizers for which a curve of the user's own is lost: the app keeps only one
    /// for each, and that will be the one of the backup.
    pub lost_curves: Vec<Equalizer>,
}

/// What the user should know about the light of a backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightNote {
    /// It is the same, but the device does not tell its one color: what the app remembers
    /// is that of the backup.
    ColorNotCompared,
    /// It is the same but for its one color, which the backup does not have.
    ColorNotSaved,
    /// It gets the one color that was chosen last: the backup does not have its own.
    GetsLastColor,
    /// It is left out, because no color was chosen that it could get.
    LacksColor,
    /// It is left out, because its effect in the backup is not known.
    UnknownEffect,
}

/// Why a comparison or a restore ended early.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreFailure {
    /// The parts that are back.
    pub restored: Vec<RestorePart>,
    /// Those that are not, or perhaps only partly; none if only the comparison failed.
    pub missing: Vec<RestorePart>,
    /// What went wrong first.
    pub problem: RestoreProblem,
}

/// What went wrong with a restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreProblem {
    /// The device did not give or take a part.
    Device(FailureReason),
    /// A change of the macros is not finished; it must be first.
    UnfinishedMacros,
    /// Our own copy of the macros cannot be read, so nobody knows whether one is.
    MacrosNotKnown,
    /// The device took a part, but has something else now.
    NotKept,
    /// The device has another curve than when it was compared, so that one stays.
    CurveChanged,
}

/// One call of the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// Read everything anew.
    Refresh,
    Compare(RestorePart),
    Write(RestorePart),
    /// Read everything anew and compare all parts, after the last write.
    Verify,
}

impl Call {
    const fn part(self) -> Option<RestorePart> {
        match self {
            Self::Compare(part) | Self::Write(part) => Some(part),
            Self::Refresh | Self::Verify => None,
        }
    }
}

/// The backup of a device in the worker.
#[derive(Debug)]
pub(super) struct Restore {
    pub(super) view: RestoreView,
    contents: BackupContents,
    /// What is still to do.
    calls: VecDeque<Call>,
    /// Whether the first of them was made. Until then earlier changes go first.
    has_begun: bool,
    /// What the calls found so far.
    found: Comparison,
    /// The curves that the device had at the last comparison.
    seen_curves: Vec<(Equalizer, Option<String>)>,
    /// How the parts that were written ended.
    restored: Vec<RestorePart>,
    missing: Vec<RestorePart>,
    problem: Option<RestoreProblem>,
    /// Whether settings that differed after the last write were written once more.
    has_corrected: bool,
}

impl Restore {
    fn new(backup: BackupState, contents: BackupContents) -> Self {
        Self {
            view: RestoreView {
                backup,
                state: RestoreState::Idle,
                found: Comparison::default(),
            },
            contents,
            calls: VecDeque::new(),
            has_begun: false,
            found: Comparison::default(),
            seen_curves: Vec::new(),
            restored: Vec::new(),
            missing: Vec::new(),
            problem: None,
            has_corrected: false,
        }
    }

    fn begin(&mut self, calls: impl Iterator<Item = Call>, state: RestoreState) {
        self.calls = calls.collect();
        self.has_begun = false;
        self.missing.clear();
        self.problem = None;
        self.has_corrected = false;
        self.view.state = state;
    }

    /// Tells which part is written now, if one is.
    fn show_progress(&mut self) {
        let mut writes = self.calls.iter().filter_map(|call| match call {
            Call::Write(part) => Some(*part),
            Call::Refresh | Call::Compare(_) | Call::Verify => None,
        });
        if let Some(current) = writes.next() {
            self.view.state = RestoreState::Restoring {
                restored: self.restored.clone(),
                current,
                waiting: writes.collect(),
            };
        }
    }

    /// Ends what is being done, and tells how it went.
    fn end(&mut self) {
        let was_comparing = self.view.state == RestoreState::Comparing;
        self.calls.clear();
        self.view.state = if let Some(problem) = self.problem {
            RestoreState::Failed(RestoreFailure {
                restored: self.restored.clone(),
                missing: self.missing.clone(),
                problem,
            })
        } else if was_comparing {
            self.view.found = self.found.clone();
            RestoreState::Compared
        } else {
            RestoreState::Restored(self.restored.clone())
        };
    }

    /// Forgets what was compared, but not what is still missing after a failure.
    fn forget_comparison(&mut self) {
        if let RestoreState::Compared | RestoreState::Restored(_) = self.view.state {
            self.view.state = RestoreState::Idle;
        }
    }

    /// Takes over the parts that `differ` from the backup after the last write.
    fn follow_check(&mut self, mut differ: Vec<RestorePart>) {
        self.restored.retain(|part| !differ.contains(part));
        differ.retain(|part| !self.missing.contains(part));
        // One setting can change another, whatever the order. A curve is written only once:
        // another one now would be a new one.
        let (again, lost): (Vec<_>, Vec<_>) = differ
            .into_iter()
            .partition(|part| !self.has_corrected && matches!(part, RestorePart::Setting(_)));
        if !lost.is_empty() {
            self.missing.extend(lost);
            self.problem.get_or_insert(RestoreProblem::NotKept);
        }
        if !again.is_empty() {
            self.has_corrected = true;
            self.calls.extend(again.into_iter().map(Call::Write));
            self.calls.push_back(Call::Verify);
        }
    }

    /// Returns the curve of `equalizer` in the backup.
    fn curve(&self, equalizer: Equalizer) -> Option<&str> {
        let mut curves = self.contents.curves.iter();
        let (_, curve) = curves.find(|(it, _)| *it == equalizer)?;
        Some(curve)
    }

    /// Returns the value of `kind` in the backup.
    fn setting(&self, kind: SettingKind) -> Option<Setting> {
        let mut settings = self.contents.settings.iter().copied();
        settings.find(|setting| setting.kind() == kind)
    }
}

impl Backups {
    /// Reads the whole backup of the device `key`, if there is one, and `decode`s it.
    fn read(
        &self,
        key: DeviceKey,
        info: &DeviceInfo,
        decode: impl FnOnce(&Backup) -> mygearpanel_core::Result<BackupContents>,
    ) -> (BackupState, BackupContents) {
        let nothing = BackupContents::default();
        // A file that is not whole is left alone, and the next one was made after it.
        let none = |number| match number {
            1 => BackupState::Missing,
            _ => BackupState::Unreadable,
        };
        let mut number = 1;
        let (path, content) = loop {
            let Some(path) = self.file(key, info, number) else {
                return (none(number), nothing);
            };
            match read_patiently(&path) {
                Ok(content) if is_whole_backup(&content, info) => break (path, content),
                Ok(_) => number += 1,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return (none(number), nothing);
                }
                Err(_) => return (BackupState::Unreadable, nothing),
            }
        };
        let contents = Backup::parse(&content, info).and_then(|backup| decode(&backup));
        contents.map_or((BackupState::Unreadable, nothing), |contents| {
            let backup = BackupState::Saved {
                at: saved_at(&path),
                parts: parts_of(&contents),
                follows_damaged: number > 1,
            };
            (backup, contents)
        })
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Looks for the backup of the device in slot `index`, if it can be put back.
    pub(super) fn look_for_backup(&mut self, index: usize) {
        let slot = &self.slots[index];
        let Some(device) = slot.device.as_ref().filter(|device| device.can_restore()) else {
            return;
        };
        let (mut backup, contents) = self
            .backups
            .read(slot.key, &slot.info, |backup| device.decode_backup(backup));
        if let BackupState::Saved { at: Some(at), .. } = &mut backup {
            *at = self.environment.local_time(*at);
        }
        match self.restores.get_mut(&slot.key) {
            // What is being done goes on with what it began with.
            Some(restore) if !restore.calls.is_empty() => {}
            Some(restore) => {
                restore.view.backup = backup;
                restore.contents = contents;
                // While the device was away, anybody could change it.
                restore.forget_comparison();
            }
            None => {
                self.restores
                    .insert(slot.key, Restore::new(backup, contents));
            }
        }
    }

    /// Begins `task` with the backup of the device `key`. Nothing is asked of the device
    /// yet.
    pub(super) fn begin_restore(&mut self, key: DeviceKey, task: RestoreTask) {
        if task == RestoreTask::Compare
            && let Some(index) = self.slots.iter().position(|slot| slot.key == key)
        {
            self.look_for_backup(index);
        }
        let must_be_asked = self
            .slots
            .iter()
            .any(|slot| slot.key == key && slot.must_be_asked());
        let Some(restore) = self.restores.get_mut(&key) else {
            return;
        };
        if !restore.calls.is_empty() {
            return;
        }
        // What is missing may be old by now: the user could change the device since then, and
        // see it told anew what is lost. So such a device is compared again first.
        let is_retry = matches!(restore.view.state, RestoreState::Failed(_));
        let task = match task {
            RestoreTask::Restore if must_be_asked && is_retry => RestoreTask::Compare,
            task => task,
        };
        let missing = match &restore.view.state {
            RestoreState::Compared => restore.view.found.parts.as_slice(),
            RestoreState::Failed(failure) => &failure.missing,
            _ => &[],
        };
        match task {
            RestoreTask::Compare => {
                let BackupState::Saved { parts, .. } = &restore.view.backup else {
                    restore.view.state = RestoreState::Idle;
                    self.publish();
                    return;
                };
                let first = must_be_asked.then_some(Call::Refresh);
                let calls = parts.iter().copied().map(Call::Compare);
                let calls: Vec<Call> = first.into_iter().chain(calls).collect();
                restore.found = Comparison::default();
                restore.view.found = Comparison::default();
                restore.restored.clear();
                restore.begin(calls.into_iter(), RestoreState::Comparing);
            }
            RestoreTask::Restore if missing.is_empty() => return,
            RestoreTask::Restore => {
                let last = must_be_asked.then_some(Call::Verify);
                let calls = missing.iter().copied().map(Call::Write);
                let calls: Vec<Call> = calls.chain(last).collect();
                restore.begin(calls.into_iter(), RestoreState::Idle);
                restore.show_progress();
            }
            RestoreTask::Close => restore.view.state = RestoreState::Idle,
        }
        self.publish();
    }

    /// Tells whether something is still to do with a backup.
    pub(super) fn is_restoring(&self) -> bool {
        self.restores
            .values()
            .any(|restore| !restore.calls.is_empty())
    }

    /// Tells whether a change of the device `key` has to wait until its backup was compared
    /// or is back.
    pub(super) fn waits_for_restore(&self, key: DeviceKey) -> bool {
        let restore = self.restores.get(&key);
        restore.is_some_and(|restore| restore.has_begun && !restore.calls.is_empty())
    }

    /// Forgets what was compared with the backup of the device `key`: it is being changed.
    /// What is still missing of a restore stays known.
    pub(super) fn forget_comparison(&mut self, key: DeviceKey) {
        if let Some(restore) = self.restores.get_mut(&key)
            && restore.calls.is_empty()
        {
            restore.forget_comparison();
        }
    }

    /// Leaves what is still to do with the backups, because the app exits. No part starts
    /// that could end in its middle.
    pub(super) fn leave_restores(&mut self) {
        self.restores.clear();
    }

    /// Makes the next call for the backup of each device that has one to make.
    pub(super) fn call_for_restores(&mut self) {
        let keys: Vec<DeviceKey> = self.restores.keys().copied().collect();
        for key in keys {
            if self.stopped {
                return;
            }
            // A change that came before it goes first.
            let is_held = self.is_changing_macros(key)
                || (!self.waits_for_restore(key) && self.pending.iter().any(|(it, _)| *it == key));
            if !is_held {
                self.call_for_restore(key);
            }
        }
    }

    fn call_for_restore(&mut self, key: DeviceKey) {
        let Some(restore) = self.restores.get_mut(&key) else {
            return;
        };
        let Some(call) = restore.calls.front().copied() else {
            return;
        };
        restore.has_begun = true;
        let result = self.make_restore_call(key, call);
        self.log.note(|| match &result {
            Ok(()) => format!("backup, {call:?}: ok"),
            Err(error) => format!("backup, {call:?}: {error}"),
        });
        let Some(restore) = self.restores.get_mut(&key) else {
            return;
        };
        restore.calls.pop_front();
        match (call, &result) {
            (Call::Refresh | Call::Compare(_) | Call::Verify, Ok(())) => {}
            (Call::Write(part), Ok(())) => restore.restored.push(part),
            (Call::Refresh | Call::Compare(_) | Call::Verify, Err(_)) => restore.calls.clear(),
            (Call::Write(part), Err(error)) => {
                restore.missing.push(part);
                if !can_go_on(error) {
                    let left = restore.calls.drain(..);
                    restore.missing.extend(left.filter_map(Call::part));
                }
            }
        }
        if let Err(error) = result {
            restore.problem.get_or_insert(match error {
                RestoreError::UnfinishedMacros => RestoreProblem::UnfinishedMacros,
                RestoreError::MacrosNotKnown => RestoreProblem::MacrosNotKnown,
                RestoreError::Change(ChangeError::ChangedMeanwhile)
                    if matches!(call, Call::Write(RestorePart::Curve(_))) =>
                {
                    RestoreProblem::CurveChanged
                }
                RestoreError::Change(error) => RestoreProblem::Device(error.reason()),
            });
        }
        match restore.calls.front() {
            Some(_) => restore.show_progress(),
            None => restore.end(),
        }
        self.publish();
    }

    /// Makes `call` for the device `key`.
    fn make_restore_call(&mut self, key: DeviceKey, call: Call) -> Result<(), RestoreError> {
        let index = self.slots.iter().position(|slot| slot.key == key);
        let index = index.ok_or(mygearpanel_core::Error::Disconnected)?;
        self.check_connected(index)?;
        if let Call::Compare(RestorePart::Keys(_)) | Call::Write(RestorePart::Keys(_)) = call {
            self.check_no_unfinished_macros(index)
                .map_err(|error| match error {
                    ChangeError::ChangedMeanwhile => RestoreError::UnfinishedMacros,
                    ChangeError::NoBackup(_) => RestoreError::MacrosNotKnown,
                    other => RestoreError::Change(other),
                })?;
        }
        match call {
            Call::Write(part) => self.write_part(index, part)?,
            Call::Refresh | Call::Compare(_) | Call::Verify => {
                let result = match call {
                    Call::Refresh => self.read_anew(index),
                    Call::Verify => self.check_all_parts(index),
                    Call::Compare(part) | Call::Write(part) => self.compare_part(index, part),
                };
                if let Err(ChangeError::Device(error)) = &result
                    && is_link_error(error)
                    && self.can_have_been_asked(index)
                {
                    self.lose_link(index, error);
                }
                result?;
            }
        }
        Ok(())
    }

    /// Reads all settings of the device in slot `index` anew, also for its page.
    fn read_anew(&mut self, index: usize) -> Result<(), ChangeError> {
        self.ask_patiently(index, |device| device.refresh())?;
        Ok(self.read_kept_settings(index)?)
    }

    /// Asks the device in slot `index`, once more after a timeout. One that is asleep then
    /// and reports when it wakes up is asked once.
    pub(super) fn ask_patiently<T>(
        &mut self,
        index: usize,
        mut ask: impl FnMut(&mut dyn Device) -> mygearpanel_core::Result<T>,
    ) -> mygearpanel_core::Result<T> {
        let slot = &mut self.slots[index];
        let is_tried_once = slot.reports_waking();
        let device = slot.device.as_mut().ok_or(Error::Disconnected)?;
        match ask(device.as_mut()) {
            Err(Error::Timeout) if !is_tried_once => ask(device.as_mut()),
            result => result,
        }
    }

    /// Compares every part of the backup with what the device in slot `index` holds after
    /// the last write: a write can change something else too, and so can another computer.
    fn check_all_parts(&mut self, index: usize) -> Result<(), ChangeError> {
        self.read_anew(index)?;
        let key = self.slots[index].key;
        let Some(restore) = self.restores.get_mut(&key) else {
            return Ok(());
        };
        let parts = parts_of(&restore.contents);
        // What the user was told before the restore stays.
        let told = std::mem::take(&mut restore.found);
        let result = parts
            .into_iter()
            .try_for_each(|part| self.compare_part(index, part));
        if let Some(restore) = self.restores.get_mut(&key) {
            let found = std::mem::replace(&mut restore.found, told);
            if result.is_ok() {
                restore.follow_check(found.parts);
            }
        }
        result
    }

    /// Compares `part` of the backup with what the device in slot `index` holds now.
    fn compare_part(&mut self, index: usize, part: RestorePart) -> Result<(), ChangeError> {
        let key = self.slots[index].key;
        let Some(restore) = self.restores.get(&key) else {
            return Ok(());
        };
        let mut found = restore.found.clone();
        let device = self.slots[index].device.as_mut();
        let device = device.ok_or(mygearpanel_core::Error::Disconnected)?;
        let (differs, stays) = match part {
            RestorePart::Keys(layer) => {
                let mut tables = restore.contents.keys.iter();
                let Some((_, table)) = tables.find(|(it, _)| *it == layer) else {
                    return Ok(());
                };
                let changes = device.compare_keys(layer, table)?;
                found.kept_macros += changes.kept_macros;
                found.lost_macros += changes.lost_macros;
                found.lost_pairs += changes.lost_pairs;
                found.leaves_out_reset |= changes.leaves_out_reset;
                let special = changes.kept_macros + changes.lost_macros + changes.lost_pairs;
                (changes.changed > 0, special > 0 || changes.leaves_out_reset)
            }
            RestorePart::KeyColors => {
                let now = device.key_colors()?;
                let saved = restore.contents.key_colors.as_ref();
                (saved.is_some_and(|saved| *saved != now), false)
            }
            RestorePart::Setting(kind) => {
                let now = match device.read(kind) {
                    Ok(now) => now,
                    // It has a value that we do not know: another one than the backup.
                    Err(mygearpanel_core::Error::Protocol { .. }) => None,
                    Err(error) => return Err(error.into()),
                };
                match restore.setting(kind) {
                    None => (false, true),
                    Some(_) if now.is_none() && is_hub_light(kind) => {
                        found.is_hub_missing = true;
                        (false, true)
                    }
                    Some(Setting::StoredLight(saved)) => {
                        let lighting = self.slots[index].capabilities.lighting;
                        let effects = lighting.and_then(|lighting| lighting.stored);
                        let Some(effects) = effects else {
                            return Ok(());
                        };
                        let now = match now {
                            Some(Setting::StoredLight(now)) => Some(now),
                            _ => None,
                        };
                        // A color that was just chosen with Fn is the last one too.
                        let new_color = now
                            .map(Setting::StoredLight)
                            .filter(|now| remember_color(&mut self.store, key, *now));
                        let light = light_to_restore(&self.store, key, saved);
                        let last = saved_light(&self.store, key);
                        let same =
                            now.filter(|now| is_same_light(&effects, complete(*now, last), saved));
                        let is_same = same.is_some();
                        found.light = note_about(&effects, saved, light, same);
                        if let Some(read) = new_color {
                            self.keep(index, read);
                            self.schedule_save();
                        }
                        let stays = matches!(
                            found.light,
                            Some(LightNote::LacksColor | LightNote::UnknownEffect)
                        );
                        (!is_same && !stays, stays)
                    }
                    Some(saved) => (now != Some(saved), false),
                }
            }
            RestorePart::Curve(equalizer) => {
                let Some(saved) = restore.curve(equalizer).map(ToOwned::to_owned) else {
                    return Ok(());
                };
                let now = self.ask_patiently(index, |device| device.custom_curve(equalizer))?;
                let differs = now.as_deref() != Some(&saved);
                let kept = self.store.custom_curve(key, equalizer);
                let is_other = |curve: &str| curve != saved;
                // Also a part of a curve that broke off: it could be a new one by now.
                if differs && (now.as_deref().is_some_and(is_other) || kept.is_some_and(is_other)) {
                    found.lost_curves.push(equalizer);
                }
                if let Some(restore) = self.restores.get_mut(&key) {
                    restore.seen_curves.retain(|(it, _)| *it != equalizer);
                    restore.seen_curves.push((equalizer, now));
                }
                (differs, false)
            }
        };
        if differs {
            found.parts.push(part);
        } else if stays {
            found.left_out.push(part);
        }
        if let Some(restore) = self.restores.get_mut(&key) {
            restore.found = found;
        }
        Ok(())
    }

    /// Writes `part` of the backup into the device in slot `index`, like a change that the
    /// user asked for, and follows what became of it.
    fn write_part(&mut self, index: usize, part: RestorePart) -> Result<(), ChangeError> {
        let key = self.slots[index].key;
        let Some(restore) = self.restores.get(&key) else {
            return Ok(());
        };
        match part {
            RestorePart::Keys(layer) => {
                let mut tables = restore.contents.keys.iter();
                let Some((_, table)) = tables.find(|(it, _)| *it == layer).cloned() else {
                    return Ok(());
                };
                let kind = Table::Keys(layer);
                let result = self.send_table_change(index, kind, |device| {
                    device.restore_keys(layer, &table)?;
                    Ok(TableOutcome::Stored)
                });
                match &result {
                    Ok(()) => {
                        self.follow_taken_table(index, kind);
                        self.note_restored_keys(key);
                    }
                    Err(error) => self.follow_refused_table(index, kind, error),
                }
                result
            }
            RestorePart::KeyColors => {
                let Some(colors) = restore.contents.key_colors.clone() else {
                    return Ok(());
                };
                let result = self.send_key_colors(index, &colors);
                match &result {
                    Ok(()) => {
                        self.slots[index].key_colors = Some(colors.clone());
                        self.report(Msg::KeyColorsTaken(key, colors));
                        self.note_success(key, FailedAction::ChangeKeyColors, None);
                    }
                    Err(error) => self.follow_failed_table(index, Table::KeyColors, error),
                }
                result
            }
            RestorePart::Setting(kind) => {
                let Some(saved) = restore.setting(kind) else {
                    return Ok(());
                };
                let setting = match saved {
                    Setting::StoredLight(light) => {
                        Setting::StoredLight(light_to_restore(&self.store, key, light))
                    }
                    other => other,
                };
                let result = self.send_change(index, setting);
                match &result {
                    Ok(()) => self.follow_taken_setting(index, setting, setting),
                    Err(ChangeError::Device(error)) => {
                        self.follow_failed_setting(index, setting.kind(), error);
                    }
                    Err(_) => {}
                }
                result
            }
            RestorePart::Curve(equalizer) => {
                let Some(curve) = restore.curve(equalizer).map(ToOwned::to_owned) else {
                    return Ok(());
                };
                let setting = custom_of(equalizer);
                let result = self.send_curve(index, equalizer, curve);
                match &result {
                    Ok(()) => self.follow_taken_setting(index, setting, setting),
                    Err(ChangeError::Device(error)) => {
                        self.follow_failed_setting(index, setting.kind(), error);
                    }
                    Err(_) => {}
                }
                result
            }
        }
    }

    /// Makes `equalizer` of the device in slot `index` use `curve` of the backup, which
    /// takes the place of the one that the app keeps for it.
    fn send_curve(
        &mut self,
        index: usize,
        equalizer: Equalizer,
        curve: String,
    ) -> Result<(), ChangeError> {
        let setting = custom_of(equalizer);
        self.check_access(index, setting.kind())?;
        self.save_backup(index)?;
        // Without an answer now the kept curve stays.
        let now = self.ask_patiently(index, |device| device.custom_curve(equalizer))?;
        let key = self.slots[index].key;
        let seen = self
            .restores
            .get(&key)
            .into_iter()
            .flat_map(|restore| &restore.seen_curves)
            .find(|(it, _)| *it == equalizer);
        // The user was told only of the one that was there at the comparison.
        if now.is_some_and(|now| now != curve && seen != Some(&(equalizer, Some(now)))) {
            return Err(ChangeError::ChangedMeanwhile);
        }
        let is_new = self.store.set_custom_curve(key, equalizer, curve);
        // From here on the device may have only a part of it, also after a crash.
        if self.store.set_curve_unfinished(key, equalizer, true) || is_new {
            self.save_now();
        }
        let result = self.send_checked(index, setting);
        // A damaged curve was not sent.
        if matches!(result, Ok(()) | Err(Error::InvalidValue { .. })) {
            self.finish_curve(index, setting);
        }
        if result.is_ok() {
            self.follow_preset(index, setting);
        }
        Ok(result?)
    }
}

/// Why a call for a backup failed.
#[derive(Debug)]
enum RestoreError {
    UnfinishedMacros,
    MacrosNotKnown,
    Change(ChangeError),
}

impl std::fmt::Display for RestoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnfinishedMacros => f.write_str("a change of the macros is not finished"),
            Self::MacrosNotKnown => f.write_str("our copy of the macros cannot be read"),
            Self::Change(error) => error.fmt(f),
        }
    }
}

impl From<ChangeError> for RestoreError {
    fn from(error: ChangeError) -> Self {
        Self::Change(error)
    }
}

impl From<mygearpanel_core::Error> for RestoreError {
    fn from(error: mygearpanel_core::Error) -> Self {
        Self::Change(error.into())
    }
}

/// Tells whether `kind` is a light of a charging hub, which can be somewhere else.
const fn is_hub_light(kind: SettingKind) -> bool {
    matches!(kind, SettingKind::Headset(HeadsetSettingKind::HubLight(_)))
}

/// Tells whether the next part can be written after one that failed with `error`: the
/// device is there and refused only this one.
const fn can_go_on(error: &RestoreError) -> bool {
    use mygearpanel_core::Error::{InvalidValue, Protocol, UnsupportedSetting};
    matches!(
        error,
        RestoreError::Change(ChangeError::Device(
            InvalidValue { .. } | Protocol { .. } | UnsupportedSetting(_)
        ))
    )
}

/// Returns the parts of `contents` in the order in which they are put back: the light
/// comes last of the settings, as the driver lists it, and then the curves.
fn parts_of(contents: &BackupContents) -> Vec<RestorePart> {
    let keys = contents
        .keys
        .iter()
        .map(|(layer, _)| RestorePart::Keys(*layer));
    let colors = contents.key_colors.iter().map(|_| RestorePart::KeyColors);
    let settings = contents.settings.iter();
    let settings = settings.map(Setting::kind);
    let settings = contents.unknown.iter().copied().chain(settings);
    let settings = settings.map(RestorePart::Setting);
    let curves = contents.curves.iter();
    let curves = curves.map(|(equalizer, _)| RestorePart::Curve(*equalizer));
    keys.chain(colors).chain(settings).chain(curves).collect()
}

/// Returns the light `saved` in a backup of the device `key` with what the backup lacks
/// taken from the light in `store`.
///
/// For one that is off nobody sees the color, so any will do.
fn light_to_restore(store: &SettingsStore, key: DeviceKey, saved: StoredLight) -> StoredLight {
    let mut light = complete(saved, saved_light(store, key));
    if !light.is_on && light.color == StoredColor::Unknown {
        light.color = StoredColor::Rainbow;
    }
    light
}

/// Returns what to tell about the light `saved` in a backup that would be written as
/// `light`, if the device has the `same` one now, as it tells it, or another one.
fn note_about(
    effects: &StoredEffects,
    saved: StoredLight,
    light: StoredLight,
    same: Option<StoredLight>,
) -> Option<LightNote> {
    if saved.is_on && saved.effect.is_none() {
        return Some(LightNote::UnknownEffect);
    }
    let options = saved.effect.and_then(|effect| effects.options(effect));
    if !saved.is_on || !options.is_some_and(|options| options.has_color) {
        return None;
    }
    match (saved.color, same) {
        (StoredColor::Rainbow, _) | (StoredColor::One(_), None) => None,
        (StoredColor::One(_), Some(now)) => {
            (now.color == StoredColor::Unknown).then_some(LightNote::ColorNotCompared)
        }
        (StoredColor::Unknown, Some(_)) => Some(LightNote::ColorNotSaved),
        (StoredColor::Unknown, None) if light.color == StoredColor::Unknown => {
            Some(LightNote::LacksColor)
        }
        (StoredColor::Unknown, None) => Some(LightNote::GetsLastColor),
    }
}

/// Tells whether a light looks `now` as it was `saved`. One color is compared only if the
/// backup has it.
fn is_same_light(effects: &StoredEffects, now: StoredLight, saved: StoredLight) -> bool {
    if !now.is_on || !saved.is_on {
        return now.is_on == saved.is_on;
    }
    let has_color_of_backup = match saved.color {
        StoredColor::Unknown => now.color != StoredColor::Rainbow,
        color => now.color == color,
    };
    let options = saved.effect.and_then(|effect| effects.options(effect));
    now.effect == saved.effect
        && now.brightness == saved.brightness
        && options.is_none_or(|options| {
            (!options.has_speed || now.speed == saved.speed)
                && (!options.has_color || has_color_of_backup)
                && (options.directions.is_empty() || now.direction == saved.direction)
        })
}

/// Returns when the file at `path` was written, in seconds since 1970.
fn saved_at(path: &Path) -> Option<u64> {
    let written = path.metadata().and_then(|it| it.modified()).ok()?;
    let since = written.duration_since(UNIX_EPOCH).ok()?;
    Some(since.as_secs())
}
