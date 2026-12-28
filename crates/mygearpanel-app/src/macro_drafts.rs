//! What the user makes of the macros of a keyboard that stores them itself, on the tab
//! "Keys".
//!
//! A macro is a draft until the user saves it: a write takes seconds, so there is one for all
//! corrections, and nothing is lost if it fails. A key without a draft shows the macro that it
//! plays. Before such a key gets other work its macro becomes the draft, because the keyboard
//! and our file lose it then. The drafts live until the app ends, one for each key.

use mygearpanel_core::{KeyLayer, MacroSpec, StoredWork};

use crate::app::{DeviceTab, Effect, Model, next_replay, shown_works, tab_in_view};
use crate::devices::{DeviceView, MacroSave, MacroTask, MacrosState, MacrosView, UnfinishedChange};
use crate::key_editor::KeysMsg;
use crate::key_recording::{self, MacroKey, RecordedMacro, bytes_with, key_in_view};
use crate::macros::{Macro, MacroReplay, PressChange};
use crate::settings_store::DeviceKey;

/// The macros that are not in their keyboards yet, at most one for each key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MacroDrafts(Vec<MacroDraft>);

/// A macro that is not in its keyboard yet, or not any more.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MacroDraft {
    key: MacroKey,
    played: Macro,
    /// Whether the user has chosen other work for the key since then, so that the page does
    /// not go on with the macro on its own.
    is_put_aside: bool,
}

impl MacroDrafts {
    /// Returns the draft for `key`.
    #[must_use]
    pub fn get(&self, key: MacroKey) -> Option<&Macro> {
        let mut drafts = self.0.iter();
        let draft = drafts.find(|draft| draft.key == key);
        draft.map(|draft| &draft.played)
    }

    /// Keeps `played` for `key` in place of the draft before.
    fn set(&mut self, key: MacroKey, played: Macro) {
        self.0.retain(|draft| draft.key != key);
        self.0.push(MacroDraft {
            key,
            played,
            is_put_aside: false,
        });
    }

    /// Forgets the drafts that the keyboard `view` holds as they are.
    fn forget_stored(&mut self, view: &DeviceView) {
        self.0.retain(|draft| {
            draft.key.device != view.key || stored_macro(view, draft.key) != Some(&draft.played)
        });
    }
}

/// What the user has asked of the macros in a keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacroRequest {
    /// Save the macro of a key.
    Save,
    /// Finish a change that broke off.
    Finish,
    /// Remove all of them.
    RemoveAll,
}

/// Returns what can be stored as a macro in the keyboard `view`, and what is known of its
/// macros.
pub(crate) fn macros_of(view: &DeviceView) -> Option<(MacroSpec, &MacrosView)> {
    let spec = view.capabilities.stored_keys?.macros?;
    Some((spec, view.macros.as_ref()?))
}

/// Returns the macro that `key` of the keyboard `view` plays.
fn stored_macro(view: &DeviceView, key: MacroKey) -> Option<&Macro> {
    match &view.macros.as_ref()?.state {
        MacrosState::Ours { played, .. } => played.get(&(key.layer, key.part)),
        _ => None,
    }
}

/// Returns the macro of `key` as the page of the keyboard `view` shows it: the draft, or what
/// the key plays, or what it should play although the keyboard does not hold it.
pub(crate) fn shown_macro<'a>(
    drafts: &'a MacroDrafts,
    view: &'a DeviceView,
    key: MacroKey,
) -> Option<&'a Macro> {
    let missing = || {
        let missing = &view.macros.as_ref()?.missing;
        missing.get(&(key.layer, key.part))?.as_ref()
    };
    let draft = drafts.get(key).or_else(|| stored_macro(view, key));
    draft.or_else(missing)
}

/// Tells whether `key` of the keyboard `view` does not play the macro that its page shows.
pub(crate) fn is_unsaved(drafts: &MacroDrafts, view: &DeviceView, key: MacroKey) -> bool {
    let shown = shown_macro(drafts, view, key);
    shown.is_some_and(|shown| stored_macro(view, key) != Some(shown))
}

/// Tells whether the keys of `view` can be changed now: not while its macros are, and not
/// after a change of them broke off.
pub(crate) fn can_change_keys(model: &Model, view: &DeviceView) -> bool {
    let macros = view.macros.as_ref();
    let is_ready =
        macros.is_none_or(|macros| !macros.is_changing && macros.state != MacrosState::Unfinished);
    view.can_change() && is_ready && request_of(model, view.key).is_none()
}

/// Returns what the user has asked of the macros in the keyboard `device`, until that is over.
pub(crate) fn request_of(model: &Model, device: DeviceKey) -> Option<MacroRequest> {
    let mut asked = model.asked_macros.iter();
    asked.find(|(of, _)| *of == device).map(|(_, asked)| *asked)
}

/// Follows a new state of the keyboards: what is stored is no draft any more, unless its key
/// is being changed, and nobody answers a question about macros that are not there.
pub(crate) fn follow(model: &mut Model) {
    for view in &model.device_views {
        let macros = view.macros.as_ref();
        let is_changing = macros.is_some_and(|macros| macros.is_changing)
            || model.asked_keys.of(view.key).next().is_some();
        if !is_changing {
            model.macro_drafts.forget_stored(view);
        }
    }
    let views = &model.device_views;
    model.asked_macros.retain(|(device, _)| {
        let mut views = views.iter();
        views.any(|view| view.key == *device && view.can_change())
    });
    let can_remove = views.get(model.selected_device).is_some_and(|view| {
        let macros = view.macros.as_ref();
        view.can_change() && macros.is_some_and(can_remove_all)
    });
    model.asks_remove_macros &= can_remove;
}

/// Tells whether removing all macros is the way out of what `macros` are.
const fn can_remove_all(macros: &MacrosView) -> bool {
    !macros.is_changing
        && matches!(
            macros.state,
            MacrosState::OtherProgram | MacrosState::Unfinished
        )
}

/// Keeps the macro of `key` as its draft before the key gets other work: the keyboard and our
/// file hold the only copy, and lose it with that change. A draft that there is already is
/// newer and stays.
pub(crate) fn put_aside(model: &mut Model, key: MacroKey) {
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == key.device);
    let shown = view.and_then(|view| shown_macro(&model.macro_drafts, view, key));
    if let Some(played) = shown.cloned() {
        model.macro_drafts.0.retain(|draft| draft.key != key);
        model.macro_drafts.0.push(MacroDraft {
            key,
            played,
            is_put_aside: true,
        });
    }
}

/// Takes what was `recorded` as the draft for its key. How the macro plays stays.
pub(crate) fn take(model: &mut Model, recorded: &RecordedMacro) {
    let key = recorded.key;
    if recorded.recorded.is_empty() {
        return;
    }
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == key.device);
    let shown = view.and_then(|view| shown_macro(&model.macro_drafts, view, key));
    let mut draft = shown.cloned().unwrap_or_default();
    draft.replace_keys(recorded.recorded.clone());
    model.macro_drafts.set(key, draft);
    // A press was picked in the macro from before.
    model.key_editor.pick_press(None);
}

/// Does what the user wants with the macro of the picked key, or with all macros of the
/// keyboard in view.
pub(crate) fn change(model: &mut Model, msg: &KeysMsg) -> Effect {
    match msg {
        KeysMsg::Record => key_recording::start(model),
        KeysMsg::StopRecording => key_recording::stop(model),
        KeysMsg::Play => replay(model),
        KeysMsg::PickPress(press) => model.key_editor.pick_press(*press),
        KeysMsg::ChangePress(change) => {
            let press = model.key_editor.press();
            let left = change_draft(model, |draft| {
                if let Some(press) = press {
                    draft.change_press(press, *change);
                }
            });
            if *change == PressChange::Remove {
                // The next one gets its number; after the last one there is only the one
                // before.
                let last = left.and_then(|left| left.checked_sub(1));
                let next = press.zip(last).map(|(press, last)| press.min(last));
                model.key_editor.pick_press(next);
            }
        }
        KeysMsg::SetMode(mode) => _ = change_draft(model, |draft| draft.mode = *mode),
        KeysMsg::SetPauses(pauses) => _ = change_draft(model, |draft| draft.pauses = *pauses),
        KeysMsg::SaveMacro => return save(model).unwrap_or(Effect::None),
        KeysMsg::FinishMacros => return finish(model),
        KeysMsg::AskRemoveMacros(asks) => {
            model.asks_remove_macros = *asks;
            // Only if there is something to ask about.
            follow(model);
        }
        KeysMsg::RemoveAllMacros => return remove_all(model),
        KeysMsg::ReadMacrosAgain => return Effect::ReadStoredKeysAgain,
        _ => {}
    }
    Effect::None
}

/// Returns the picked key if its macro can be changed now.
fn key_to_change(model: &Model) -> Option<(MacroKey, &DeviceView)> {
    let key = key_in_view(model)?;
    let view = tab_in_view(model, DeviceTab::Keys)?;
    let (_, macros) = macros_of(view)?;
    let is_known = matches!(macros.state, MacrosState::None | MacrosState::Ours { .. });
    let can_change = is_known && model.key_recording.is_none() && can_change_keys(model, view);
    can_change.then_some((key, view))
}

/// Makes `change` to the macro of the picked key, which is a draft then. Returns how many
/// presses it has.
fn change_draft(model: &mut Model, change: impl FnOnce(&mut Macro)) -> Option<usize> {
    let (key, view) = key_to_change(model)?;
    let shown = shown_macro(&model.macro_drafts, view, key);
    let mut draft = shown.cloned().unwrap_or_default();
    change(&mut draft);
    let presses = draft.presses().len();
    model.macro_drafts.set(key, draft);
    model.recorded_macro = None;
    follow(model);
    Some(presses)
}

/// Shows on the page what the macro of the picked key does, from its start.
fn replay(model: &mut Model) {
    let Some((key, view)) = key_to_change(model) else {
        return;
    };
    let Some(played) = shown_macro(&model.macro_drafts, view, key).cloned() else {
        return;
    };
    let number = next_replay(model);
    model.pair_example = None;
    model.macro_replay = Some(MacroReplay {
        number,
        device: key.device,
        layer: key.layer,
        part: key.part,
        played,
    });
}

/// Asks the keyboard to store the macro of the picked key, if it does not hold it already and
/// has room for it.
fn save(model: &mut Model) -> Option<Effect> {
    let (key, view) = key_to_change(model)?;
    let played = shown_macro(&model.macro_drafts, view, key)?;
    let (spec, _) = macros_of(view)?;
    played.to_stored(&spec).ok()?;
    let is_wanted = is_unsaved(&model.macro_drafts, view, key)
        && bytes_with(view, key.layer, key.part, played)? <= spec.bytes;
    let works = shown_works(model, view, key.layer).filter(|_| is_wanted)?;
    let seen = works.stored(key.part);
    if matches!(seen, StoredWork::Paired(_) | StoredWork::Reset) {
        return None;
    }
    let task = MacroTask::Save(MacroSave {
        layer: key.layer,
        part: key.part,
        seen,
        played: played.clone(),
    });
    // It stays a draft until the keyboard holds it, also one that was missing there.
    let draft = played.clone();
    model.macro_drafts.set(key, draft);
    model.recorded_macro = None;
    model.asked_macros.push((key.device, MacroRequest::Save));
    Some(Effect::ChangeMacros(key.device, task))
}

/// Returns the keyboard in view if removing all of its macros is offered, and which change
/// broke off.
fn keyboard_to_repair(model: &Model) -> Option<(DeviceKey, Option<UnfinishedChange>)> {
    let view = tab_in_view(model, DeviceTab::Keys).filter(|view| view.can_change())?;
    let (_, macros) = macros_of(view)?;
    let is_free = request_of(model, view.key).is_none();
    (is_free && can_remove_all(macros)).then_some((view.key, macros.unfinished))
}

/// Asks the keyboard in view to finish the change that broke off.
fn finish(model: &mut Model) -> Effect {
    let Some((device, Some(UnfinishedChange::Saving | UnfinishedChange::Removing))) =
        keyboard_to_repair(model)
    else {
        return Effect::None;
    };
    model.asked_macros.push((device, MacroRequest::Finish));
    Effect::ChangeMacros(device, MacroTask::Finish)
}

/// Asks the keyboard in view to remove all of its macros, if the user was asked before.
fn remove_all(model: &mut Model) -> Effect {
    let Some((device, _)) = keyboard_to_repair(model).filter(|_| model.asks_remove_macros) else {
        return Effect::None;
    };
    model.asks_remove_macros = false;
    model.asked_macros.push((device, MacroRequest::RemoveAll));
    Effect::ChangeMacros(device, MacroTask::RemoveAll)
}

/// Tells whether there is a macro to go on with for the picked key on `layer`: not if the user
/// has chosen other work for it since then.
pub(crate) fn has_draft(model: &Model, layer: KeyLayer) -> bool {
    let picked = model.key_editor.part();
    let view = model.device_views.get(model.selected_device);
    let key = view.zip(picked).map(|(view, part)| MacroKey {
        device: view.key,
        layer,
        part,
    });
    key.is_some_and(|key| {
        let mut drafts = model.macro_drafts.0.iter();
        drafts.any(|draft| draft.key == key && !draft.is_put_aside && !draft.played.is_empty())
    })
}
