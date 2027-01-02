//! Records a macro from the keys that the window gets, for a keyboard that stores its
//! macros itself. One that MyGearPanel controls gives its keys to the device worker.
//!
//! The page starts it with [`KeysMsg::Record`] and ends it with [`KeysMsg::StopRecording`].
//! Meanwhile the window hands every key to the recording and to nothing else
//! ([`Element::on_raw_key`]), which [`crate::app::view`] asks for. The place of a key
//! counts, not its letter. However the recording ends, what was recorded is the draft of its
//! key ([`crate::macro_drafts`]), and in [`Model::recorded_macro`] with the reason.
//!
//! The Windows keys are left out. The window hears of them and sends a key that no keyboard
//! has, to keep Start closed meanwhile: not documented by Microsoft, seen in our trial on
//! Windows 11. A macro with a Windows key would open Start when it is played.

use std::fmt;

use mygearpanel_core::{KeyLayer, KeyboardLayout, MacroSpec, PartId};
#[cfg(doc)]
use mygearpanel_ui::Element;
use mygearpanel_ui::{RawKey, RawKeyChange, ScanCode};

use crate::app::{DeviceTab, Model, is_typed_here, tab_in_view};
use crate::devices::{DeviceView, MacrosState};
use crate::key_actions::{WINDOWS_KEYS, code_of};
#[cfg(doc)]
use crate::key_editor::KeysMsg;
use crate::macro_drafts::{self, can_change_keys};
use crate::macros::{Macro, Recorder, steps_in};
use crate::scan_codes::scan_code_of;
use crate::settings_store::DeviceKey;
use crate::stored_works::stored_keys_of;

/// Those of Shift and Ctrl, each left and right.
const SHIFT_AND_CTRL_KEYS: [u16; 4] = [0xA0, 0xA1, 0xA2, 0xA3];

/// Those of the left and the right Alt.
const ALT_KEYS: [u16; 2] = [0xA4, 0xA5];

/// The key that a recorded macro is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacroKey {
    /// The keyboard.
    pub device: DeviceKey,
    /// The layer of the key.
    pub layer: KeyLayer,
    /// The key.
    pub part: PartId,
}

/// Why a recording ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingEnd {
    /// The user stopped it.
    Stopped,
    /// There was no room for the key pressed last, which is left out.
    Full,
    /// It took as long as one can take
    /// ([`MAX_RECORDING`](crate::macros::MAX_RECORDING)).
    TooLong,
    /// The user went to another window, or the desktop was locked.
    FocusLost,
    /// The page shows something else: another key, layer, tab or device, or that no macro can
    /// be stored now.
    Left,
}

/// What was recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedMacro {
    /// The key it is for.
    pub key: MacroKey,
    /// The macro, which lets go of every key. It is empty if no key was pressed.
    pub recorded: Macro,
    /// Why the recording ended.
    pub end: RecordingEnd,
}

/// A recording that runs.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyRecording {
    key: MacroKey,
    /// The drawing whose keys can be recorded.
    layout: &'static KeyboardLayout,
    recorder: Recorder,
}

/// Without the recorded keys.
impl fmt::Debug for KeyRecording {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyRecording")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl KeyRecording {
    /// Returns the key that the macro is for.
    #[must_use]
    pub const fn key(&self) -> MacroKey {
        self.key
    }

    /// Returns what was recorded until now. It lets go of every key.
    #[must_use]
    pub fn so_far(&self) -> Macro {
        self.recorder.clone().finish()
    }

    /// Records `raw`; a key that is not on the drawing is left out. Returns `false` if there
    /// is no room for it.
    fn record(&mut self, raw: RawKey) -> bool {
        let Some(code) = code_at(self.layout, raw.key) else {
            return true;
        };
        match raw.change {
            RawKeyChange::Down => return self.recorder.add(code, true, raw.at),
            RawKeyChange::Up => {
                self.recorder.add(code, false, raw.at);
            }
            RawKeyChange::NeverDown => self.recorder.take_back(code),
            RawKeyChange::NeverUp => self.recorder.take_back_release(code),
        }
        true
    }
}

/// Returns the virtual-key code, as a [`Macro`] has it, of the key of `layout` that is at
/// `place`; `None` if there is none, it types nothing or it is a Windows key.
fn code_at(layout: &KeyboardLayout, place: ScanCode) -> Option<u16> {
    let mut parts = layout.parts();
    let part = parts.find(|part| scan_code_of(part) == Some(place))?;
    code_of(part.id).filter(|code| !WINDOWS_KEYS.contains(code))
}

/// Returns how many bytes the keyboard `view` has for another macro of the key `part` on
/// `layer`, with those that its macro takes now, unless another key plays that too; `None` if
/// no macro can be stored now.
#[must_use]
pub fn free_bytes(view: &DeviceView, layer: KeyLayer, part: PartId) -> Option<usize> {
    let spec = view.capabilities.stored_keys?.macros?;
    match &view.macros.as_ref()?.state {
        MacrosState::None => Some(spec.bytes),
        MacrosState::Ours {
            played,
            shared,
            bytes,
        } => {
            let key = (layer, part);
            let goes = played.get(&key).filter(|_| !shared.contains(&key));
            let own = goes.map_or(0, |played| len_of(played, &spec));
            Some((spec.bytes + own).saturating_sub(*bytes))
        }
        MacrosState::Unknown
        | MacrosState::Unreadable
        | MacrosState::OtherProgram
        | MacrosState::Unfinished => None,
    }
}

/// Returns how many bytes all macros in the keyboard `view` take once the key `part` on
/// `layer` plays `played`; `None` if no macro can be stored now.
#[must_use]
pub fn bytes_with(
    view: &DeviceView,
    layer: KeyLayer,
    part: PartId,
    played: &Macro,
) -> Option<usize> {
    let spec = view.capabilities.stored_keys?.macros?;
    let free = free_bytes(view, layer, part)?;
    if let MacrosState::Ours {
        played: stored,
        bytes,
        ..
    } = &view.macros.as_ref()?.state
        && let Some(stored) = stored.get(&(layer, part))
        && let (Ok((before, _)), Ok((after, _))) =
            (stored.to_stored(&spec), played.to_stored(&spec))
        && before == after
    {
        // Only the way in which the key plays it is written.
        return Some(*bytes);
    }
    Some(spec.bytes.saturating_sub(free) + len_of(played, &spec))
}

/// Returns how many bytes `played` takes in a keyboard with this `spec`: none if it cannot be
/// stored.
fn len_of(played: &Macro, spec: &MacroSpec) -> usize {
    let stored = played.to_stored(spec);
    stored.map_or(0, |(contents, _)| spec.len_of(&contents))
}

/// Starts recording a macro for the picked key of the keyboard in view. Nothing starts if
/// one is recorded already, the keys are tested, no key is picked, there is no room for a
/// single key ([`free_bytes`]) or the user is not at this window.
pub(crate) fn start(model: &mut Model) {
    let is_tested = model.key_test.as_ref().is_some_and(|test| !test.is_over());
    if model.key_recording.is_some() || is_tested || !is_typed_here(model) {
        return;
    }
    let Some((key, layout, recorder)) = prepare(model) else {
        return;
    };
    model.recorded_macro = None;
    model.key_recording = Some(KeyRecording {
        key,
        layout,
        recorder,
    });
}

/// Returns the picked key, the drawing and a recorder for the room that there is, if it is
/// enough for a key.
fn prepare(model: &Model) -> Option<(MacroKey, &'static KeyboardLayout, Recorder)> {
    let key = key_in_view(model)?;
    let view = tab_in_view(model, DeviceTab::Keys)?;
    let (spec, layout) = stored_keys_of(view)?;
    let bytes = free_bytes(view, key.layer, key.part).filter(|_| can_change_keys(model, view))?;
    let recorder = Recorder::new(steps_in(&spec.macros?, bytes));
    recorder.has_room().then_some((key, layout, recorder))
}

/// Ends the recording, if one runs, because the user wants it.
pub(crate) fn stop(model: &mut Model) {
    end(model, RecordingEnd::Stopped);
}

/// Records `raw`, and ends the recording if there is no room for it.
pub(crate) fn record(model: &mut Model, raw: RawKey) {
    let recording = model.key_recording.as_mut();
    if recording.is_some_and(|recording| !recording.record(raw)) {
        end(model, RecordingEnd::Full);
    }
}

/// Ends the recording because it took too long.
pub(crate) fn time_over(model: &mut Model) {
    end(model, RecordingEnd::TooLong);
}

/// Ends the recording if the user is not at this window, its key is not in view any more, or
/// no macro can be stored now, after any change of `model`. The page has no button to stop it
/// then.
pub(crate) fn follow(model: &mut Model) {
    let Some(recording) = &model.key_recording else {
        return;
    };
    if !model.window_visible || !is_typed_here(model) {
        end(model, RecordingEnd::FocusLost);
    } else if key_in_view(model) != Some(recording.key) || !has_macros(model, recording.key) {
        end(model, RecordingEnd::Left);
    }
}

/// Tells whether the macros in the keyboard of `key` are known and none of another program.
fn has_macros(model: &Model, key: MacroKey) -> bool {
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == key.device);
    view.is_some_and(|view| free_bytes(view, key.layer, key.part).is_some())
}

fn end(model: &mut Model, end: RecordingEnd) {
    if let Some(mut recording) = model.key_recording.take() {
        if end == RecordingEnd::FocusLost {
            forget_way_out(&mut recording.recorder);
        }
        let recorded = RecordedMacro {
            key: recording.key,
            recorded: recording.recorder.finish(),
            end,
        };
        macro_drafts::take(model, &recorded);
        model.recorded_macro = Some(recorded);
    }
}

/// Takes the keys out of `recorder` with which the user left the window: Alt, for Tab or F4,
/// and Shift and Ctrl if they are held with it. Another key after them shows that they were
/// meant for that.
fn forget_way_out(recorder: &mut Recorder) {
    let last = recorder.pressed_last();
    let is_held_with = |code: &u16| ALT_KEYS.contains(code) || SHIFT_AND_CTRL_KEYS.contains(code);
    let held: Vec<u16> = last.take_while(is_held_with).collect();
    if held.iter().any(|code| ALT_KEYS.contains(code)) {
        for code in held {
            recorder.take_back(code);
        }
    }
}

/// Returns the picked key on the page of the keys, if that is in view.
pub(crate) fn key_in_view(model: &Model) -> Option<MacroKey> {
    let view = tab_in_view(model, DeviceTab::Keys)?;
    Some(MacroKey {
        device: view.key,
        layer: model.key_editor.layer(),
        part: model.key_editor.part()?,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use mygearpanel_core::PartLabel;
    use mygearpanel_devices::{ALU104_LAYOUT, K100_LAYOUT, ONIONITE_KEYS};

    use super::*;

    #[test]
    fn every_key_of_the_alu104_is_recorded_and_stored_but_for_a_few() {
        // The Windows key is left out, and Windows never hears of Fn. The four above the
        // number pad are media keys, and a keyboard stores only keys of the keyboard page in
        // a macro.
        const LEFT_OUT: [u8; 6] = [0xE3, 0xF0, 0xF1, 0xF2, 0xF3, 0xF4];
        let spec = ONIONITE_KEYS.macros.expect("it stores macros");
        for part in ALU104_LAYOUT.parts() {
            let code = scan_code_of(part).and_then(|place| code_at(&ALU104_LAYOUT, place));
            let is_left_out = LEFT_OUT.contains(&part.id.0);
            assert_eq!(code.is_none(), is_left_out, "{part:?}");
            let Some(code) = code else {
                continue;
            };
            let now = Instant::now();
            let mut recorder = Recorder::new(2);
            assert!(recorder.add(code, true, now) && recorder.add(code, false, now));

            let (stored, _) = recorder
                .finish()
                .to_stored(&spec)
                .expect("it can be stored");

            // The number of a part is the usage of its key. Enter of the number pad
            // becomes the other one.
            let usage = if part.id.0 == 0x58 { 0x28 } else { part.id.0 };
            let usages: Vec<u8> = stored.events.iter().map(|event| event.key.0).collect();
            assert_eq!(usages, [usage; 2], "{part:?}");
        }
    }

    #[test]
    fn keys_are_known_by_their_place_and_not_by_their_letter() {
        let label_at = |place| {
            let code = code_at(&K100_LAYOUT, place)?;
            let mut parts = K100_LAYOUT.parts();
            let part = parts.find(|part| code_of(part.id) == Some(code))?;
            match part.label {
                PartLabel::Printed(label) => Some((code, label)),
                PartLabel::Named(_) => None,
            }
        };

        // On a German keyboard Windows calls the first one Z.
        assert_eq!(label_at(ScanCode::new(0x15)), Some((0x59, "Y")));
        assert_eq!(label_at(ScanCode::new(0x2C)), Some((0x5A, "Z")));
        // 7 of the number pad, also while it is Home, and Home.
        assert_eq!(label_at(ScanCode::new(0x47)), Some((0x67, "7")));
        assert_eq!(label_at(ScanCode::extended(0x47)), Some((0x24, "Home")));
        // Both Windows keys.
        assert_eq!(label_at(ScanCode::extended(0x5B)), None);
        assert_eq!(label_at(ScanCode::extended(0x5C)), None);
        // Beside the left Shift in Europe; on no drawing.
        assert_eq!(label_at(ScanCode::new(0x56)), None);
    }
}
