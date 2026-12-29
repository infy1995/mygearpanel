//! What the tab "Keys" shows of the macro of a key: the rows that are the same for every
//! keyboard, and those about the memory of a keyboard that stores its macros itself.
//!
//! Everything about such a keyboard comes from its [`MacroSpec`], so the next one gets the
//! rows with its driver alone.

use mygearpanel_core::{
    KeyLayer, KeyWork, KeyboardLayout, MacroMode, MacroSpec, PartId, StoredWork,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;

use crate::app::{Model, Msg};
use crate::devices::{
    DeviceView, FailureReason, MacroFailureReason, MacrosState, MacrosView, UnfinishedChange,
};
use crate::key_actions::{KeyPress, code_of, key_parts};
use crate::key_editor::KeysMsg;
use crate::key_recording::{
    KeyRecording, MacroKey, RecordedMacro, RecordingEnd, bytes_with, free_bytes,
};
use crate::keys_page::{KeyRow, PickedPress, Problem, RowButton, SaveButton, Status, StoredMacro};
use crate::macro_drafts::{
    MacroDrafts, MacroRequest, is_unsaved, macros_of, request_of, shown_macro,
};
use crate::macro_line::MacroLine;
use crate::macros::{Macro, MacroReplay, NotStorable, modes_in, steps_in};
use crate::mouse_page::reason_text;

/// The reasons that a keyboard whose macros are ours gives for not storing one.
const REASONS: [MacroFailureReason; 9] = [
    MacroFailureReason::Device(FailureReason::NotConnected),
    MacroFailureReason::Device(FailureReason::TimedOut),
    MacroFailureReason::Device(FailureReason::Protocol),
    MacroFailureReason::Device(FailureReason::Transport),
    MacroFailureReason::Device(FailureReason::NoBackup),
    MacroFailureReason::NotStorable(NotStorable::UnknownKey),
    MacroFailureReason::Full,
    MacroFailureReason::ChangedMeanwhile,
    MacroFailureReason::NotSaved,
];

/// Returns what `played` presses and when, with the keys of `layout`.
pub(crate) fn macro_line(played: &Macro, layout: &KeyboardLayout) -> MacroLine {
    let presses = played.presses().into_iter();
    MacroLine::new(presses.map(|press| (press.code, press.time)), |&code| {
        let part = key_parts(layout).find(|part| code_of(part.id) == Some(code));
        (KeyPress::new(code).name(layout), part.map(|part| part.id))
    })
}

/// Returns the press with the index `picked` of `played`, whose `line` this is, to correct it.
pub(crate) fn picked_press(
    played: &Macro,
    line: &MacroLine,
    picked: Option<usize>,
) -> Option<PickedPress> {
    let index = picked.filter(|&press| line.key_of(press).is_some())?;
    Some(PickedPress {
        index,
        times: played.press_times(index),
    })
}

/// Everything that the rows about the macros in a keyboard are made from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MacroRows<'a> {
    device: &'a DeviceView,
    layout: &'static KeyboardLayout,
    spec: MacroSpec,
    /// What is known of its macros.
    macros: &'a MacrosView,
    drafts: &'a MacroDrafts,
    /// The macro that is being recorded.
    recording: Option<&'a KeyRecording>,
    recorded: Option<&'a RecordedMacro>,
    /// What the user has asked of the macros and is not over yet.
    request: Option<MacroRequest>,
    /// Whether the page asks before it removes all macros.
    asks_remove: bool,
    replay: Option<&'a MacroReplay>,
    /// The press of the macro that is picked.
    press: Option<usize>,
    strings: &'static Strings,
}

impl<'a> MacroRows<'a> {
    /// Creates the rows for the keyboard `device` with the drawing `layout`; `None` if it
    /// cannot store macros.
    pub fn new(
        model: &'a Model,
        device: &'a DeviceView,
        layout: &'static KeyboardLayout,
    ) -> Option<Self> {
        let (spec, macros) = macros_of(device)?;
        Some(Self {
            device,
            layout,
            spec,
            macros,
            drafts: &model.macro_drafts,
            recording: model.key_recording.as_ref(),
            recorded: model.recorded_macro.as_ref(),
            request: request_of(model, device.key),
            asks_remove: model.asks_remove_macros,
            replay: model.macro_replay.as_ref(),
            press: model.key_editor.press(),
            strings: model.strings(),
        })
    }

    /// Tells whether a macro is being recorded.
    pub const fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Tells whether the page asks before it removes all macros.
    pub const fn asks_remove(&self) -> bool {
        self.asks_remove
    }

    /// Tells whether the macros in the keyboard are ours.
    pub const fn are_ours(&self) -> bool {
        matches!(self.macros.state, MacrosState::Ours { .. })
    }

    /// Returns the sentence that says why no key can be changed for a few seconds, if so.
    pub const fn busy_text(&self) -> Option<&'static str> {
        match self.request {
            Some(MacroRequest::Save) => Some(self.strings.macros_saving),
            Some(MacroRequest::Finish) => Some(self.strings.macros_finishing),
            Some(MacroRequest::RemoveAll) => Some(self.strings.macros_removing),
            None if self.macros.is_changing => Some(self.strings.macros_saving),
            None => None,
        }
    }

    /// Tells whether the key `part` on `layer` names a macro that the keyboard does not hold.
    pub fn is_missing(&self, layer: KeyLayer, part: PartId) -> bool {
        self.macros.missing.contains_key(&(layer, part))
    }

    /// Returns the keys on `layer` that name such a macro.
    pub fn missing_on(&self, layer: KeyLayer) -> impl Iterator<Item = PartId> + '_ {
        let missing = self.macros.missing.keys();
        let missing = missing.filter(move |(on, _)| *on == layer);
        missing.map(|(_, part)| *part)
    }

    /// Returns what a key does that plays a macro, in words, if there is more to say than
    /// that.
    pub fn work_text(&self, layer: KeyLayer, part: PartId) -> Option<&'static str> {
        if self.is_missing(layer, part) {
            Some(self.strings.macro_is_missing)
        } else if self.macros.state == MacrosState::OtherProgram {
            Some(self.strings.foreign_macro)
        } else {
            None
        }
    }

    /// Returns what the card shows in place of all else, for every key: a change broke off,
    /// and no key can be changed until that is settled.
    pub fn problem_of_all(&self) -> Option<Problem> {
        let is_removing = self.request == Some(MacroRequest::RemoveAll);
        if !is_removing && self.macros.state != MacrosState::Unfinished {
            return None;
        }
        let strings = self.strings;
        if let Some(text) = self.busy_text() {
            let is_unfinished = self.macros.state == MacrosState::Unfinished;
            return Some(Problem {
                title: if is_unfinished {
                    strings.macros_unfinished
                } else {
                    strings.foreign_macros
                },
                text,
                ..Problem::default()
            });
        }
        let (text, finish) = match self.macros.unfinished {
            Some(UnfinishedChange::Removing) => (
                strings.removal_unfinished_text,
                Some(strings.finish_removal),
            ),
            Some(UnfinishedChange::Unclear) => (strings.macros_unclear_text, None),
            Some(UnfinishedChange::Saving) | None => {
                (strings.macros_unfinished_text, Some(strings.finish_macros))
            }
        };
        let finish = finish.map(|name| RowButton {
            name,
            icon: Glyph::CHECK,
            is_primary: true,
            msg: Msg::Keys(KeysMsg::FinishMacros),
        });
        Some(self.removable(strings.macros_unfinished, text, finish))
    }

    /// Returns the rows for the macro of the key `part` on `layer`, which has this work
    /// `stored`.
    pub fn rows(&self, layer: KeyLayer, part: PartId, stored: StoredWork) -> Vec<KeyRow> {
        let strings = self.strings;
        let key = MacroKey {
            device: self.device.key,
            layer,
            part,
        };
        let is_missing = self.is_missing(layer, part);
        let problem = match self.macros.state {
            MacrosState::Unknown if self.is_away() && self.drafts.get(key).is_some() => None,
            MacrosState::Unknown if self.is_away() => {
                return vec![KeyRow::Note(strings.macros_read_when_back)];
            }
            MacrosState::Unknown => return vec![KeyRow::Note(strings.macros_not_read)],
            MacrosState::Unreadable => Some(self.unreadable()),
            MacrosState::OtherProgram | MacrosState::Unfinished => {
                Some(self.removable(strings.foreign_macros, strings.foreign_macros_text, None))
            }
            MacrosState::None | MacrosState::Ours { .. } => None,
        };
        if let Some(problem) = problem {
            let missing = is_missing.then(|| strings.missing_macro_plays_all.to_owned());
            let missing = missing.map(KeyRow::Warning);
            return missing
                .into_iter()
                .chain([KeyRow::Problem(problem)])
                .collect();
        }
        let mut rows = Vec::new();
        if is_missing {
            let known = shown_macro(self.drafts, self.device, key);
            rows.push(self.missing_row(known.is_some_and(|known| !known.is_empty())));
        }
        rows.extend([self.macro_row(key), self.stored_row(key, stored)]);
        rows
    }

    /// Tells whether the keyboard cannot be asked now, so that what is not known of its macros
    /// has to wait.
    const fn is_away(&self) -> bool {
        !self.device.can_change()
    }

    /// Returns the rows that need the most room.
    pub fn tallest(&self) -> Vec<KeyRow> {
        let key = MacroKey {
            device: self.device.key,
            layer: KeyLayer::Plain,
            part: PartId(0),
        };
        vec![
            self.missing_row(true),
            self.macro_row(key),
            self.stored_row(key, StoredWork::Default),
        ]
    }

    /// Returns what a key does whose macro is missing, and what helps if it is `known`.
    fn missing_row(&self, is_known: bool) -> KeyRow {
        let strings = self.strings;
        let helps = if is_known {
            strings.save_macro_again
        } else {
            strings.record_macro_again
        };
        KeyRow::Warning(format!("{} {helps}", strings.missing_macro_plays_all))
    }

    /// Returns the macro of `key` as it is now, also while it is recorded.
    fn macro_of(&self, key: MacroKey) -> Macro {
        let shown = shown_macro(self.drafts, self.device, key);
        let mut shown = shown.cloned().unwrap_or_default();
        if let Some(recording) = self.recording {
            shown.replace_keys(recording.so_far());
        }
        shown
    }

    /// Returns what the macro of `key` presses and how it plays.
    fn macro_row(&self, key: MacroKey) -> KeyRow {
        let shown = self.macro_of(key);
        let line = macro_line(&shown, self.layout);
        let picked = picked_press(&shown, &line, self.press);
        let replay = self.replay.filter(|replay| {
            self.recording.is_none()
                && (replay.device, replay.layer, replay.part) == (key.device, key.layer, key.part)
                && replay.played == shown
        });
        let free = free_bytes(self.device, key.layer, key.part);
        KeyRow::Macro {
            line,
            replay: replay.map(|replay| replay.number),
            picked,
            mode: shown.mode,
            modes: modes_in(&self.spec),
            modes_help: self.help(),
            pauses: shown.pauses,
            // A key that goes down has to go up.
            can_record: free.is_some_and(|free| steps_in(&self.spec, free) >= 2),
        }
    }

    /// Returns what to know about a macro that the keyboard plays itself.
    fn help(&self) -> String {
        let strings = self.strings;
        let restart = u32::try_from(self.spec.pause_between_plays.as_millis());
        let restart = restart.unwrap_or(u32::MAX);
        let mut lines = vec![
            strings.stored_macro_help.to_owned(),
            strings.macro_draft_help.to_owned(),
        ];
        if self.spec.stops_when_read {
            lines.push(strings.macro_stops_help.to_owned());
        }
        if self.spec.modes.contains(&MacroMode::Held) {
            lines.push(strings.macro_hold_help.to_owned());
        }
        lines.extend([
            (strings.macro_restart_help)(restart),
            strings.macro_keys_help.to_owned(),
            strings.macro_games_help.to_owned(),
        ]);
        lines.join("\n")
    }

    /// Returns the room for macros and whether the macro of `key` is in the keyboard, which
    /// has this work `stored` for it.
    fn stored_row(&self, key: MacroKey, stored: StoredWork) -> KeyRow {
        let shown = self.macro_of(key);
        let room = self.spec.bytes;
        let used = bytes_with(self.device, key.layer, key.part, &shown);
        let is_unsaved = self.recording.is_none() && is_unsaved(self.drafts, self.device, key);
        let shows_save = is_unsaved && !shown.is_empty();
        let has_room = used.is_some_and(|used| used <= room);
        let is_ready = self.busy_text().is_none() && has_room;
        KeyRow::Stored(StoredMacro {
            used,
            room,
            status: self.status(key, &shown, is_unsaved, used, stored),
            texts: self.status_texts(),
            save: match (shows_save, is_ready) {
                (false, _) => SaveButton::Hidden,
                (true, false) => SaveButton::Disabled,
                (true, true) => SaveButton::Enabled,
            },
        })
    }

    /// Returns what there is to say beside the button that saves the macro `shown` of `key`.
    /// The macros take `used` bytes with it, if that is known, and the key has this work
    /// `stored`.
    fn status(
        &self,
        key: MacroKey,
        shown: &Macro,
        is_unsaved: bool,
        used: Option<usize>,
        stored: StoredWork,
    ) -> Option<Status> {
        let strings = self.strings;
        let note = |text: &str| Status {
            text: text.to_owned(),
            is_warning: false,
        };
        if let Some(text) = self.busy_text() {
            return Some(note(text));
        }
        if self.recording.is_some() {
            return None;
        }
        let warning = |text: &str| {
            Some(Status {
                text: text.to_owned(),
                is_warning: true,
            })
        };
        let room = self.spec.bytes;
        if used.is_some_and(|used| used > room) {
            return warning(strings.macro_too_long);
        }
        let mut failures = self.macros.failure.iter();
        let failure = failures.find(|failure| failure.key == Some((key.layer, key.part)));
        if let Some(failure) = failure.filter(|_| is_unsaved) {
            let text = self.failure_text(strings.macro_not_stored, failure.reason);
            let does_nothing = stored == StoredWork::Set(KeyWork::Nothing);
            let then = does_nothing.then_some(strings.key_does_nothing_now);
            return warning(&then.map_or(text.clone(), |then| format!("{text} {then}")));
        }
        let recorded = self.recorded.filter(|recorded| recorded.key == key);
        let ended = recorded.and_then(|recorded| self.ended(recorded.end));
        if !shown.is_empty() {
            return match ended {
                Some(ended) if is_unsaved => {
                    warning(&format!("{ended} {}", strings.macro_not_saved))
                }
                Some(ended) => warning(ended),
                None => is_unsaved.then(|| note(strings.macro_not_saved)),
            };
        }
        let plays = matches!(stored, StoredWork::Set(KeyWork::Macro { .. }));
        let is_missing = self.is_missing(key.layer, key.part);
        let has_room = used.is_none_or(|used| steps_in(&self.spec, room - used) >= 2);
        match ended {
            Some(ended) => warning(ended),
            None if plays && !is_missing => warning(strings.macro_without_keys),
            None if !has_room => warning(strings.macros_are_full),
            None => None,
        }
    }

    /// Returns the texts that can stand there and need the most room.
    fn status_texts(&self) -> Vec<String> {
        let strings = self.strings;
        let ends = [
            RecordingEnd::Full,
            RecordingEnd::TooLong,
            RecordingEnd::FocusLost,
            RecordingEnd::Left,
        ];
        let ends = ends.into_iter().filter_map(|end| self.ended(end));
        let ends = ends.map(|ended| format!("{ended} {}", strings.macro_not_saved));
        let failed = REASONS.map(|reason| {
            let text = self.failure_text(strings.macro_not_stored, reason);
            format!("{text} {}", strings.key_does_nothing_now)
        });
        let others = [
            strings.macros_saving,
            strings.macro_too_long,
            strings.macros_are_full,
            strings.macro_without_keys,
        ];
        let others = others.map(str::to_owned);
        ends.chain(failed).chain(others).collect()
    }

    /// Returns why a recording ended, unless the user stopped it.
    const fn ended(&self, end: RecordingEnd) -> Option<&'static str> {
        match end {
            RecordingEnd::Stopped => None,
            RecordingEnd::Full => Some(self.strings.recording_was_full),
            RecordingEnd::TooLong => Some(self.strings.recording_was_long),
            RecordingEnd::FocusLost => Some(self.strings.recording_lost_window),
            RecordingEnd::Left => Some(self.strings.recording_was_left),
        }
    }

    /// Returns the way out of macros that could not be read. They may be ours, so removing
    /// them is not offered.
    fn unreadable(&self) -> Problem {
        let strings = self.strings;
        Problem {
            title: strings.macros_unreadable,
            text: strings.macros_unreadable_text,
            right: Some(RowButton {
                name: strings.update_try_again,
                icon: Glyph::REFRESH,
                is_primary: true,
                msg: Msg::Keys(KeysMsg::ReadMacrosAgain),
            }),
            ..Problem::default()
        }
    }

    /// Returns a problem that removing all macros solves, or `other`, if there is one. That
    /// they are gone then is asked first, and the button that does it is not where the one
    /// was that asks.
    fn removable(
        &self,
        title: &'static str,
        text: &'static str,
        other: Option<RowButton>,
    ) -> Problem {
        let strings = self.strings;
        let button = |name, icon, msg| RowButton {
            name,
            icon,
            is_primary: false,
            msg: Msg::Keys(msg),
        };
        let texts = vec![text, strings.ask_remove_macros];
        if self.asks_remove {
            return Problem {
                title,
                text: strings.ask_remove_macros,
                texts,
                failure: None,
                left: Some(button(
                    strings.remove_for_good,
                    Glyph::DELETE,
                    KeysMsg::RemoveAllMacros,
                )),
                right: Some(button(
                    strings.cancel,
                    Glyph::CROSS,
                    KeysMsg::AskRemoveMacros(false),
                )),
            };
        }
        // If the change cannot be finished any more, `text` says why.
        let is_unclear = self.macros.unfinished == Some(UnfinishedChange::Unclear);
        let failure = self.macros.failure.filter(|failure| {
            let is_told = is_unclear && failure.reason == MacroFailureReason::ChangedMeanwhile;
            failure.key.is_none() && !is_told
        });
        let failure =
            failure.map(|failure| self.failure_text(strings.macros_not_changed, failure.reason));
        Problem {
            title,
            text,
            texts,
            failure,
            left: other,
            right: Some(button(
                strings.remove_all_macros,
                Glyph::DELETE,
                KeysMsg::AskRemoveMacros(true),
            )),
        }
    }

    /// Returns `what` did not work, and the `reason`.
    fn failure_text(&self, what: &str, reason: MacroFailureReason) -> String {
        let strings = self.strings;
        let reason = match reason {
            MacroFailureReason::Device(reason) => reason_text(reason, None, strings),
            MacroFailureReason::NotStorable(NotStorable::Mode)
            | MacroFailureReason::Unsupported => strings.reason_unsupported,
            MacroFailureReason::NotStorable(_) => strings.macro_unknown_key,
            MacroFailureReason::Full => strings.macros_are_full,
            MacroFailureReason::OtherProgram => strings.foreign_macros,
            MacroFailureReason::ChangedMeanwhile => strings.reason_changed_meanwhile,
            MacroFailureReason::Unfinished => strings.macros_unfinished,
            MacroFailureReason::NotSaved => strings.macro_no_copy,
        };
        format!("{what} {reason}")
    }
}
