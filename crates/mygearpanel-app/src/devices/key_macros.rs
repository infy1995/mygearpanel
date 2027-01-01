//! The macros that a keyboard stores and plays itself
//! ([`Device::set_macros`](mygearpanel_core::Device::set_macros)): how they are changed, and
//! what the page is told of them.
//!
//! A change is up to eight calls of the driver, and together they take seconds. So
//! each call is a turn of the worker, and it serves the other devices in between. Until the last
//! one no other change of the keys of that keyboard is sent. The order of the calls comes from
//! [`crate::macro_plan`], and what was begun is in the file of [`crate::keyboard_macros`]
//! before the first of them that writes. After a write of the macros that broke off only two
//! things can be done with them: finish the change, or remove all.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::io;
use std::mem;
use std::path::Path;

use mygearpanel_core::{
    Device, Error, KeyChange, KeyLayer, KeyWork, MacroId, MacroSpec, MacroState, PartId,
    StoredKeys, StoredMacro, StoredMacros, StoredWork, TableOutcome,
};

use super::backup::ChangeError;
use super::key_colors::Change;
use super::stored_tables::Table;
use super::{Environment, FailureReason, SettingsAccess, Slot, Worker};
use crate::app::Msg;
use crate::keyboard_macros::{KeyboardMacros, OwnMacros, to_slots};
use crate::macro_plan::{
    Asked, Held, Refusal, Step, Wanted, as_played, may_name_macro, plan_change, plan_finish,
};
use crate::macros::{Macro, NotStorable};
use crate::settings_store::DeviceKey;

/// A key and the macro that a keyboard is to store for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroSave {
    /// The layer of the key.
    pub layer: KeyLayer,
    /// The key that plays it.
    pub part: PartId,
    /// What the key did when the user chose. If it does something else by the time of the
    /// change, nothing is written.
    pub seen: StoredWork,
    /// The macro, with the way it is played.
    pub played: Macro,
}

/// Something to do with the macros that a keyboard stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroTask {
    /// Store a macro for a key.
    Save(MacroSave),
    /// Give a key that plays a macro other work, and take the macro out of the keyboard.
    /// The worker makes it of [`Command::ChangeStoredKey`](super::Command::ChangeStoredKey).
    Replace(KeyChange),
    /// Finish the change that broke off.
    Finish,
    /// Remove every macro, whoever stored it.
    RemoveAll,
}

impl MacroTask {
    /// Returns the key that it is about, or `None` if it is about all of them.
    #[must_use]
    pub const fn key(&self) -> Option<(KeyLayer, PartId)> {
        match self {
            Self::Save(save) => Some((save.layer, save.part)),
            Self::Replace(change) => Some((change.layer, change.part)),
            Self::Finish | Self::RemoveAll => None,
        }
    }
}

/// What the page is told of the macros that a keyboard stores.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MacrosView {
    /// Whose they are.
    pub state: MacrosState,
    /// Which change is not finished: always there with [`MacrosState::Unfinished`], and never
    /// with another state.
    pub unfinished: Option<UnfinishedChange>,
    /// The keys that play a macro which the keyboard does not hold, on the layers that were
    /// read. Such a key may play all macros. If it was one of ours, it comes along: saved for
    /// the key once more, it is back.
    pub missing: BTreeMap<(KeyLayer, PartId), Option<Macro>>,
    /// Whether they are being changed now. Until that is over no key can be changed.
    pub is_changing: bool,
    /// What went wrong the last time. It is gone with the next try.
    pub failure: Option<MacroFailure>,
}

/// What a change of the macros was that broke off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnfinishedChange {
    /// A key was to get a macro or other work. [`MacroTask::Finish`] does that.
    Saving,
    /// The user has asked to remove all macros. [`MacroTask::Finish`] does that.
    Removing,
    /// It cannot be told any more what is ours, because somebody has changed the keyboard
    /// since then. [`MacroTask::Finish`] is refused; only [`MacroTask::RemoveAll`] is left.
    Unclear,
}

/// Whose macros a keyboard stores.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum MacrosState {
    /// They were not read yet.
    #[default]
    Unknown,
    /// They could not be read, or our copy of them could not, because another program holds
    /// the file. They may be ours, so this is no reason to remove them. They are read again
    /// when the page is opened, and by the next change.
    Unreadable,
    /// It holds none.
    None,
    /// They are all from us.
    Ours {
        /// The keys that play one of them.
        played: BTreeMap<(KeyLayer, PartId), Macro>,
        /// Those of them that play the same one as another key: it stays when only one of
        /// them gets something else.
        shared: BTreeSet<(KeyLayer, PartId)>,
        /// How many bytes these macros take.
        bytes: usize,
    },
    /// They are from another program, or damaged. None can be saved until all are
    /// [removed](MacroTask::RemoveAll).
    OtherProgram,
    /// A change of them broke off, so a key can play wrong keys or nothing. No key can be
    /// changed until that is [finished](MacroTask::Finish) or all macros are
    /// [removed](MacroTask::RemoveAll). Which change it was is in [`MacrosView::unfinished`].
    Unfinished,
}

/// Why the macros of a keyboard were not changed as the user asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacroFailure {
    /// The key that was to be changed, or `None` if it was about all macros.
    pub key: Option<(KeyLayer, PartId)>,
    /// Why.
    pub reason: MacroFailureReason,
}

/// The reason of a [`MacroFailure`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacroFailureReason {
    /// The keyboard did not take it.
    Device(FailureReason),
    /// The keyboard cannot store this macro.
    NotStorable(NotStorable),
    /// There is no room for it.
    Full,
    /// The keyboard holds macros of another program.
    OtherProgram,
    /// Another program or computer has changed the key or the macros meanwhile.
    ChangedMeanwhile,
    /// A change before this one is not finished.
    Unfinished,
    /// The keyboard has no room for macros, or this key cannot play one.
    Unsupported,
    /// The change could not be written to the file first, or the file could not be read, so
    /// it was not begun.
    NotSaved,
}

impl From<Refusal> for MacroFailureReason {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::NotStorable(reason) => Self::NotStorable(reason),
            Refusal::Full => Self::Full,
            Refusal::OtherProgram => Self::OtherProgram,
            Refusal::KeyChanged => Self::ChangedMeanwhile,
            Refusal::Unfinished => Self::Unfinished,
            Refusal::Unsupported => Self::Unsupported,
        }
    }
}

/// One call of the driver in a [`MacroRun`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// Read what the keys of a layer do.
    ReadKeys(KeyLayer),
    /// Read whose the macros are, and plan the rest.
    Check,
    /// Read whether what is left of a removal that broke off can be removed: not if another
    /// program has stored macros meanwhile.
    CheckRest,
    /// A step of the plan.
    Step(Step),
    /// Remove all macros.
    RemoveAll,
}

/// A change of the macros in a keyboard on its way.
#[derive(Debug)]
pub(super) struct MacroRun {
    key: DeviceKey,
    task: MacroTask,
    /// What is still to be called.
    calls: VecDeque<Call>,
    /// What the keys do, as it was read for this change.
    layers: BTreeMap<KeyLayer, StoredKeys>,
    /// What was known of the macros before this change wrote its journal.
    put_back: Option<OwnMacros>,
    /// Whether only the way changes in which a key plays its macro.
    is_only_playback: bool,
    /// Whether something may have been written.
    was_written: bool,
}

impl MacroRun {
    /// Returns the macros as they were known before, if nothing is left to finish when this
    /// change ends early. A key that was written already may have lost its macro, which then
    /// is still in the keyboard: that has to be finished.
    fn left_as_before(&self) -> Option<&OwnMacros> {
        let is_finished = !self.was_written || self.is_only_playback;
        self.put_back.as_ref().filter(|_| is_finished)
    }
}

/// Why a [`MacroRun`] ended early.
enum RunError {
    /// It was not begun.
    Refused(Refusal),
    /// The file could not be written.
    NotSaved,
    /// A call failed.
    Call(ChangeError),
}

impl RunError {
    fn reason(&self) -> MacroFailureReason {
        match self {
            Self::Refused(refusal) => (*refusal).into(),
            Self::NotSaved => MacroFailureReason::NotSaved,
            Self::Call(ChangeError::ChangedMeanwhile) => MacroFailureReason::ChangedMeanwhile,
            Self::Call(error) => MacroFailureReason::Device(error.reason()),
        }
    }

    /// Returns the reason for the change of a key, whose page knows nothing of macros.
    const fn reason_for_key(&self) -> FailureReason {
        match self {
            Self::Refused(Refusal::Unsupported) => FailureReason::Unsupported,
            // Nothing was stored, and another try helps once the macros are in order.
            Self::Refused(_) => FailureReason::ChangedMeanwhile,
            Self::NotSaved => FailureReason::NoBackup,
            Self::Call(error) => error.reason(),
        }
    }
}

/// For the log: it names no key and no pause.
impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => write!(f, "refused: {refusal:?}"),
            Self::NotSaved => f.write_str("the file with the macros cannot be written"),
            Self::Call(error) => error.fmt(f),
        }
    }
}

impl From<ChangeError> for RunError {
    fn from(error: ChangeError) -> Self {
        Self::Call(error)
    }
}

impl From<Error> for RunError {
    fn from(error: Error) -> Self {
        Self::Call(ChangeError::Device(error))
    }
}

impl Slot {
    /// Tells whether what was read of the macros is what we have stored.
    fn holds_ours(&self) -> bool {
        let state = self.macros.as_ref().map(|macros| macros.state);
        matches!(state, Some(MacroState::Before | MacroState::After))
    }

    /// Returns what the page is told of the macros, but for what the worker does with them
    /// now. `own` is what we have stored.
    fn macros_view(&self, own: &OwnMacros) -> MacrosView {
        let Some(stored) = &self.macros else {
            let has_failed = self.table_misses.contains_key(&Table::Macros);
            return MacrosView {
                state: match has_failed {
                    _ if own.is_unfinished() => MacrosState::Unfinished,
                    true => MacrosState::Unreadable,
                    false => MacrosState::Unknown,
                },
                unfinished: unfinished_in(own),
                ..MacrosView::default()
            };
        };
        let is_empty = stored.state == MacroState::Empty;
        let state = if own.is_unfinished() {
            MacrosState::Unfinished
        } else if self.holds_ours() {
            let played = self.played_macros(own);
            MacrosState::Ours {
                bytes: self.bytes_of(own, &played),
                shared: shared_in(&played),
                played: played
                    .into_iter()
                    .map(|(key, (_, played))| (key, played))
                    .collect(),
            }
        } else if is_empty {
            MacrosState::None
        } else {
            MacrosState::OtherProgram
        };
        let missing = self
            .macro_keys()
            .filter(|(_, id, _)| !stored.ids.contains(id));
        let missing = missing.map(|((layer, part), id, work)| {
            let mut slots = own.slots.iter();
            let known = slots.find(|slot| (slot.id, slot.layer, slot.part) == (id, layer, part));
            (
                (layer, part),
                known.map(|slot| played_as(&slot.played, work)),
            )
        });
        MacrosView {
            state,
            unfinished: unfinished_in(own),
            missing: missing.collect(),
            ..MacrosView::default()
        }
    }

    /// Returns what the keyboard can store as a macro, if it can.
    pub(super) fn macro_spec(&self) -> Option<MacroSpec> {
        self.capabilities.stored_keys?.macros
    }

    /// Returns every key that plays a macro, with its number and the work, on the layers that
    /// were read.
    fn macro_keys(&self) -> impl Iterator<Item = ((KeyLayer, PartId), MacroId, KeyWork)> + '_ {
        self.stored_keys.iter().flat_map(|(&layer, keys)| {
            keys.works.iter().filter_map(move |(&part, work)| {
                let StoredWork::Set(work @ KeyWork::Macro(StoredMacro { id, .. })) = *work else {
                    return None;
                };
                Some(((layer, part), id, work))
            })
        })
    }

    /// Returns the keys that play one of the macros in `own`. On a layer that was not read
    /// it is the key that the macro was recorded for.
    fn played_macros(&self, own: &OwnMacros) -> BTreeMap<(KeyLayer, PartId), (MacroId, Macro)> {
        let unread = own.slots.iter();
        let unread = unread.filter(|slot| !self.stored_keys.contains_key(&slot.layer));
        let unread = unread.map(|slot| ((slot.layer, slot.part), (slot.id, slot.played.clone())));
        let read = self.macro_keys().filter_map(|(key, id, work)| {
            let slot = own.slots.iter().find(|slot| slot.id == id)?;
            Some((key, (id, played_as(&slot.played, work))))
        });
        unread.chain(read).collect()
    }

    /// Returns how many bytes the macros take that are `played`.
    fn bytes_of(
        &self,
        own: &OwnMacros,
        played: &BTreeMap<(KeyLayer, PartId), (MacroId, Macro)>,
    ) -> usize {
        let Some(spec) = self.macro_spec() else {
            return 0;
        };
        let ids: BTreeSet<MacroId> = played.values().map(|(id, _)| *id).collect();
        let slots = to_slots(&own.slots, &spec).into_iter();
        let used = slots.filter(|slot| ids.contains(&slot.id));
        used.map(|slot| spec.len_of(&slot.contents)).sum()
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Loads the macros that we have stored in keyboards from the files in `folder`. Without
    /// it none can be stored.
    pub fn load_keyboard_macros(&mut self, folder: &Path) {
        self.keyboard_macros = KeyboardMacros::load(folder);
    }

    /// Returns what the page is told of the macros in the keyboard of `slot`; `None` if it
    /// cannot store any.
    pub(super) fn macros_view(&self, slot: &Slot) -> Option<MacrosView> {
        if !slot.stores(Table::Macros) {
            return None;
        }
        // Until a change ends the page shows what was there before it.
        let run = self.macro_runs.iter().find(|run| run.key == slot.key);
        let before = run.and_then(|run| run.put_back.clone());
        let own = before.unwrap_or_else(|| self.own_macros(slot.key));
        Some(MacrosView {
            is_changing: run.is_some(),
            failure: self.macro_failures.get(&slot.key).copied(),
            ..slot.macros_view(&own)
        })
    }

    /// Returns what we have stored in the keyboard `key`.
    pub(super) fn own_macros(&self, key: DeviceKey) -> OwnMacros {
        self.keyboard_macros.get(key).cloned().unwrap_or_default()
    }

    /// Returns what we have stored in the keyboard in slot `index`, whose file is read now if
    /// that was not possible before. `None` if it still is not.
    pub(super) fn read_own_macros(&mut self, index: usize) -> Option<OwnMacros> {
        let slot = &self.slots[index];
        let key = slot.key;
        let room = slot.macro_spec()?;
        let is_read = self.keyboard_macros.read(key, &room);
        is_read.then(|| self.own_macros(key))
    }

    /// Tells whether the macros of the keyboard `key` are being changed.
    pub(super) fn is_changing_macros(&self, key: DeviceKey) -> bool {
        self.macro_runs.iter().any(|run| run.key == key)
    }

    /// Tells whether `change` has to wait until the macros of its keyboard are changed: it
    /// writes what the keys do too.
    pub(super) fn waits_for_macros(&self, key: DeviceKey, change: &Change) -> bool {
        let is_about_keys = match change {
            Change::KeyPair(_) | Change::StoredKey(_) | Change::Macros(_) => true,
            Change::Setting(_) | Change::KeyColors(_) | Change::SaveCurve(_) => false,
        };
        is_about_keys && self.is_changing_macros(key)
    }

    /// Checks that the keys of the keyboard in slot `index` may be changed, in a pair or
    /// alone: not after a change of the macros that broke off, because then finishing it could
    /// not tell any more what the keys did.
    pub(super) fn check_no_unfinished_macros(&mut self, index: usize) -> Result<(), ChangeError> {
        let slot = &self.slots[index];
        if !slot.stores(Table::Macros) {
            return Ok(());
        }
        // This also writes what could not be written before: a change that is closed must not
        // come back with a restart.
        let own = self.read_own_macros(index).ok_or_else(|| {
            ChangeError::NoBackup(io::Error::other("our copy of the macros cannot be read"))
        })?;
        if own.is_unfinished() {
            return Err(ChangeError::ChangedMeanwhile);
        }
        Ok(())
    }

    /// Tells whether `change` of a key of the keyboard `key` has to be made with its macros:
    /// the key plays one, or may name one in a way that we do not know.
    pub(super) fn is_about_macro(&self, key: DeviceKey, change: &KeyChange) -> bool {
        let mut slots = self.slots.iter();
        let slot = slots.find(|slot| slot.key == key);
        slot.is_some_and(|slot| slot.stores(Table::Macros)) && may_name_macro(change.seen)
    }

    /// Begins `task` for the keyboard `key`. Nothing is asked of the keyboard yet.
    pub(super) fn begin_macro_task(&mut self, key: DeviceKey, task: MacroTask) {
        self.macro_failures.remove(&key);
        let index = self.slots.iter().position(|slot| slot.key == key);
        if let Some(index) = index {
            // If it cannot be read, the change ends at its first look at the macros.
            let _ = self.read_own_macros(index);
        }
        let own = self.own_macros(key);
        let slot = index.map(|index| &self.slots[index]);
        let is_unfinished = own.is_unfinished();
        let has_fn = slot
            .and_then(|slot| slot.capabilities.stored_keys)
            .is_some_and(|stored| stored.has_fn_layer);
        let calls = match task {
            // What was begun last was to remove them all.
            MacroTask::Finish if own.is_removing => vec![Call::CheckRest, Call::RemoveAll],
            // The first one shows that the keyboard answers: until then nothing is begun.
            MacroTask::RemoveAll => vec![Call::ReadKeys(KeyLayer::Plain), Call::RemoveAll],
            _ => [KeyLayer::Plain, KeyLayer::WithFn]
                .into_iter()
                .filter(|layer| *layer == KeyLayer::Plain || has_fn)
                .map(Call::ReadKeys)
                .chain([Call::Check])
                .collect(),
        };
        let run = MacroRun {
            key,
            task,
            calls: calls.into(),
            layers: BTreeMap::new(),
            put_back: None,
            is_only_playback: false,
            was_written: false,
        };
        let is_finish = run.task == MacroTask::Finish;
        if is_finish && !is_unfinished {
            // There is nothing to finish, as the page sees then.
            self.publish();
            self.report_task_over(&run);
        } else if is_finish && unfinished_in(&own) == Some(UnfinishedChange::Unclear) {
            // Only a removal helps, and nobody has asked for one.
            self.end_refused_run(&run, &RunError::Refused(Refusal::KeyChanged));
        } else if is_unfinished && !is_finish && run.task != MacroTask::RemoveAll {
            self.end_refused_run(&run, &RunError::Refused(Refusal::Unfinished));
        } else {
            self.macro_runs.push_back(run);
            self.publish();
        }
    }

    /// Makes the next call for the macros of one keyboard, if there is one to make.
    pub(super) fn call_for_macros(&mut self) {
        if self.stopped {
            return;
        }
        let Some(mut run) = self.macro_runs.pop_front() else {
            return;
        };
        let Some(call) = run.calls.pop_front() else {
            return;
        };
        let result = self.make_call(&mut run, call);
        self.log.note(|| match &result {
            Ok(()) => format!("macros, {:?}, {call:?}: ok", run.task),
            Err(error) => format!("macros, {:?}, {call:?}: {error}", run.task),
        });
        match result {
            Ok(()) if run.calls.is_empty() => self.end_run(&run),
            // At the end, so that keyboards take turns.
            Ok(()) => self.macro_runs.push_back(run),
            Err(error) => self.end_refused_run(&run, &error),
        }
    }

    /// Makes `call` for `run`.
    fn make_call(&mut self, run: &mut MacroRun, call: Call) -> Result<(), RunError> {
        let index = self.index_for_macros(run.key)?;
        self.save_backup(index)?;
        let own = self.own_macros(run.key);
        if call == Call::RemoveAll {
            // Without the file they are removed all the same: it is the way out.
            let is_removing = true;
            self.keyboard_macros
                .set(run.key, &OwnMacros { is_removing, ..own });
            run.was_written = true;
            self.slots[index].macros = None;
            return Ok(self.open_device(index)?.remove_macros()?);
        }
        match call {
            Call::ReadKeys(layer) => {
                let keys = self.open_device(index)?.stored_keys(layer)?;
                self.slots[index].stored_keys.insert(layer, keys.clone());
                run.layers.insert(layer, keys);
            }
            Call::CheckRest => self.check_rest(run.key, index, &own)?,
            Call::Check => {
                let spec = self.spec_for_macros(index)?;
                let own = self.read_own_macros(index).ok_or(RunError::NotSaved)?;
                let (before, after) = own.to_slots(&spec);
                let stored = self.open_device(index)?.check_macros(&before, &after)?;
                self.slots[index].macros = Some(stored.clone());
                self.plan_run(run, index, own, &stored)?;
            }
            Call::Step(Step::Key(change)) => {
                let result = self.open_device(index)?.change_key(&change);
                // An error does not tell whether something was sent.
                run.was_written |= !matches!(result, Ok(TableOutcome::ChangedMeanwhile));
                stored_or_changed(result?)?;
            }
            Call::Step(Step::Macros) => {
                let (before, after) = own.to_slots(&self.spec_for_macros(index)?);
                let result = self.open_device(index)?.set_macros(&before, &after);
                let may_differ = match &result {
                    Ok(outcome) => *outcome == TableOutcome::Stored,
                    Err(failure) => failure.was_sent,
                };
                run.was_written |= may_differ;
                stored_or_changed(result.map_err(|failure| failure.error)?)?;
            }
            Call::RemoveAll => {}
        }
        Ok(())
    }

    /// Plans the rest of `run`, now that it is known what the keyboard in slot `index` holds:
    /// the `stored` macros, and `own` of us. The journal is in the file afterwards.
    fn plan_run(
        &mut self,
        run: &mut MacroRun,
        index: usize,
        own: OwnMacros,
        stored: &StoredMacros,
    ) -> Result<(), RunError> {
        let spec = self.slots[index].capabilities.stored_keys;
        let spec = spec.ok_or(RunError::Refused(Refusal::Unsupported))?;
        let held = Held {
            layers: &run.layers,
            macros: stored,
        };
        let asked = match &run.task {
            MacroTask::Save(save) => Asked {
                layer: save.layer,
                part: save.part,
                seen: save.seen,
                wanted: Wanted::Macro(save.played.clone()),
            },
            MacroTask::Replace(change) => Asked {
                layer: change.layer,
                part: change.part,
                seen: change.seen,
                wanted: Wanted::Work(change.wanted),
            },
            MacroTask::Finish | MacroTask::RemoveAll => {
                let journal = own.journal.as_ref();
                let steps =
                    journal.and_then(|journal| plan_finish(&spec, held, &own.slots, journal));
                let Some(steps) = steps else {
                    // It is not known any more what is ours. If the index is empty, what we wrote
                    // can still lie behind it, and only a removal takes that out. The user has not
                    // asked for one, and this is the only copy of the other macros.
                    let left = if stored.ids.is_empty() {
                        OwnMacros {
                            slots: own.slots,
                            journal: None,
                            is_removing: false,
                            is_unclear: true,
                        }
                    } else {
                        self.slots[index].macros = Some(StoredMacros {
                            state: MacroState::Foreign,
                            ids: stored.ids.clone(),
                        });
                        OwnMacros::default()
                    };
                    self.keyboard_macros.set(run.key, &left);
                    return Err(RunError::Refused(Refusal::KeyChanged));
                };
                run.calls.extend(steps.into_iter().map(Call::Step));
                return Ok(());
            }
        };
        let plan = plan_change(&spec, held, &own.slots, &asked).map_err(RunError::Refused)?;
        run.is_only_playback = plan.is_only_playback();
        if plan.journal.is_some() {
            let begun = OwnMacros {
                slots: own.slots.clone(),
                journal: plan.journal,
                ..OwnMacros::default()
            };
            if let Err(error) = self.keyboard_macros.save(run.key, begun) {
                eprintln!("mygearpanel: cannot save the macros of the keyboards: {error}");
                return Err(RunError::NotSaved);
            }
            run.put_back = Some(own);
        }
        run.calls.extend(plan.steps.into_iter().map(Call::Step));
        Ok(())
    }

    /// Checks that the keyboard `key` in slot `index` holds nothing but what a removal of `own`
    /// can have left. If another program stored macros after it broke off, `own` is forgotten
    /// and they stay.
    fn check_rest(
        &mut self,
        key: DeviceKey,
        index: usize,
        own: &OwnMacros,
    ) -> Result<(), RunError> {
        let spec = self.spec_for_macros(index)?;
        let mut stored = None;
        // A change that broke off before the removal can have left either.
        let after = own.journal.as_ref().map(|journal| &journal.after);
        for slots in [Some(&own.slots), after].into_iter().flatten() {
            let slots = to_slots(slots, &spec);
            let found = self.open_device(index)?.check_macros(&slots, &[])?;
            // Without a number there is no macro of anybody, only what a change left behind.
            let is_ours = found.state != MacroState::Foreign || found.ids.is_empty();
            stored = Some(found);
            if is_ours {
                break;
            }
        }
        let is_foreign = stored
            .as_ref()
            .is_some_and(|found| found.state == MacroState::Foreign && !found.ids.is_empty());
        self.slots[index].macros = stored;
        if is_foreign {
            self.keyboard_macros.set(key, &OwnMacros::default());
            return Err(RunError::Refused(Refusal::KeyChanged));
        }
        Ok(())
    }

    /// Ends `run`, whose calls all worked.
    fn end_run(&mut self, run: &MacroRun) {
        let key = run.key;
        let own = self.own_macros(key);
        let changed = own.journal.as_ref().map(|it| (it.layer, it.part));
        let is_removed = own.is_removing;
        let closed = if is_removed {
            Some(OwnMacros::default())
        } else {
            own.journal.map(|journal| OwnMacros {
                slots: journal.after,
                ..OwnMacros::default()
            })
        };
        let Some(index) = self.slots.iter().position(|slot| slot.key == key) else {
            self.report_task_over(run);
            return;
        };
        // Without a journal the macros are those of another program, and stay.
        if let Some(closed) = closed {
            self.keyboard_macros.set(key, &closed);
            let ids: BTreeSet<MacroId> = closed.slots.iter().map(|slot| slot.id).collect();
            let state = if ids.is_empty() {
                MacroState::Empty
            } else {
                MacroState::After
            };
            self.slots[index].macros = Some(StoredMacros { state, ids });
        }
        if is_removed {
            self.follow_taken_table(index, Table::Keys(KeyLayer::Plain));
            if self.slots[index].stores(Table::Keys(KeyLayer::WithFn)) {
                self.follow_taken_table(index, Table::Keys(KeyLayer::WithFn));
            }
        } else if let Some((layer, _)) = run.task.key().or(changed) {
            self.follow_taken_table(index, Table::Keys(layer));
        }
        if let MacroTask::Replace(change) = run.task {
            self.report_taken_key(key, change);
        }
        self.publish();
        self.report_task_over(run);
    }

    /// Ends `run`, which came to an `error`. If nothing was written, the macros are what they
    /// were, and the journal is closed.
    fn end_refused_run(&mut self, run: &MacroRun, error: &RunError) {
        let key = run.key;
        if let Some(own) = run.left_as_before() {
            self.keyboard_macros.set(key, own);
        }
        let failure = MacroFailure {
            key: run.task.key(),
            reason: error.reason(),
        };
        self.macro_failures.insert(key, failure);
        if let MacroTask::Replace(change) = &run.task {
            self.report_refused_key(key, change, error.reason_for_key());
        }
        let Some(index) = self.slots.iter().position(|slot| slot.key == key) else {
            self.report_task_over(run);
            return;
        };
        if let RunError::Call(error) = error {
            if run.was_written || matches!(error, ChangeError::ChangedMeanwhile) {
                self.slots[index].macros = None;
            }
            let layers = match run.task.key() {
                Some((layer, _)) => vec![layer],
                None => vec![KeyLayer::Plain, KeyLayer::WithFn],
            };
            for layer in layers {
                self.follow_refused_table(index, Table::Keys(layer), error);
            }
            if self.slots[index].macros.is_none() {
                self.plan_table_again(index, Table::Macros);
            }
        }
        self.publish();
        self.report_task_over(run);
    }

    /// Tells the page that what it asked of the macros is over. The change of a key has an
    /// answer of its own.
    fn report_task_over(&mut self, run: &MacroRun) {
        if !matches!(run.task, MacroTask::Replace(_)) {
            self.report(Msg::MacroTaskOver(run.key));
        }
    }

    /// Leaves the changes of macros that are on their way, because the app exits. One that
    /// has not written anything is not begun; the others can be finished after the next
    /// start.
    pub(super) fn leave_macro_runs(&mut self) {
        for run in mem::take(&mut self.macro_runs) {
            if let Some(own) = run.left_as_before() {
                self.keyboard_macros.set(run.key, own);
            }
        }
        self.keyboard_macros.save_again();
    }

    /// Returns the slot of the keyboard `key` if its macros can be talked about now.
    fn index_for_macros(&mut self, key: DeviceKey) -> Result<usize, RunError> {
        let index = self.slots.iter().position(|slot| slot.key == key);
        let index = index.ok_or(Error::Disconnected)?;
        let slot = &self.slots[index];
        let is_closed = slot.connected && slot.access == SettingsAccess::Closed;
        if is_closed || !slot.stores(Table::Macros) {
            return Err(RunError::Refused(Refusal::Unsupported));
        }
        self.check_connected(index)?;
        Ok(index)
    }

    /// Returns what the keyboard in slot `index` can store as a macro.
    fn spec_for_macros(&self, index: usize) -> Result<MacroSpec, RunError> {
        let spec = self.slots[index].macro_spec();
        spec.ok_or(RunError::Refused(Refusal::Unsupported))
    }

    fn open_device(&mut self, index: usize) -> Result<&mut (dyn Device + Send), Error> {
        let device = self.slots[index].device.as_mut();
        Ok(device.ok_or(Error::Disconnected)?.as_mut())
    }
}

/// Returns which change of `own` is not finished.
const fn unfinished_in(own: &OwnMacros) -> Option<UnfinishedChange> {
    if own.is_removing {
        Some(UnfinishedChange::Removing)
    } else if own.is_unclear {
        Some(UnfinishedChange::Unclear)
    } else if own.journal.is_some() {
        Some(UnfinishedChange::Saving)
    } else {
        None
    }
}

/// Returns the keys in `played` that play the same macro as another one.
fn shared_in(
    played: &BTreeMap<(KeyLayer, PartId), (MacroId, Macro)>,
) -> BTreeSet<(KeyLayer, PartId)> {
    let keys_with = |id| played.values().filter(move |(other, _)| *other == id);
    let shared = played
        .iter()
        .filter(|(_, (id, _))| keys_with(*id).count() > 1);
    shared.map(|(&key, _)| key).collect()
}

/// Returns `played` as a key with `work` plays it.
fn played_as(played: &Macro, work: KeyWork) -> Macro {
    match work {
        KeyWork::Macro(StoredMacro { play, .. }) => as_played(played, play),
        _ => played.clone(),
    }
}

/// Returns an error if something else was stored meanwhile.
const fn stored_or_changed(outcome: TableOutcome) -> Result<(), ChangeError> {
    match outcome {
        TableOutcome::Stored => Ok(()),
        TableOutcome::ChangedMeanwhile => Err(ChangeError::ChangedMeanwhile),
    }
}
