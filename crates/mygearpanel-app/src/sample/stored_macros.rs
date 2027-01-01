//! The wireless keyboard, which stores its macros itself, with these in every state that the
//! page tells about.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use mygearpanel_core::{KeyLayer, KeyWork, MacroId, MacroPlay, StoredMacro, StoredWork};
use mygearpanel_ui::{RawKey, RawKeyChange, ScanCode};

use super::{KEY_G, KEY_PAUSE, LONGER_MACRO, SHORT_MACRO, keyboard_with_stored_keys, keys_steps};
use crate::app::{HelpTopic, Msg};
use crate::devices::{
    DeviceView, FailureReason, MacroFailure, MacroFailureReason, MacrosState, MacrosView,
    UnfinishedChange,
};
use crate::key_editor::{ActionKind, KeysMsg};

/// What there is to say about the macro of Pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoredMacroState {
    /// It has none.
    Empty,
    /// It plays one.
    Saved,
    /// A press of that one is picked.
    Press,
    /// The explanation beside the ways to play is open.
    Help,
    /// One is being recorded.
    Recording,
    /// One is recorded and not saved.
    Draft,
    /// The recording ended because the user left the window.
    Left,
    /// The recording ended because there was no more room.
    Full,
    /// There is no room any more for the recorded one.
    TooLong,
    /// Not even one key can be recorded.
    NoRoom,
    /// It is being saved.
    Saving,
    /// It was not saved, and the key does nothing now.
    Failed,
    /// It was not saved, and the keyboard is gone, so nobody knows what it holds now.
    Away,
    /// The key plays one that the keyboard does not hold, and the app knows it.
    Missing,
    /// The same, and nobody knows it.
    MissingUnknown,
    /// The macros could not be read.
    Unreadable,
    /// The macros are those of another program.
    Foreign,
    /// The page asks before it removes them.
    ForeignAsk,
    /// A change broke off.
    Unfinished,
    /// The page asks before it removes all in place of finishing that change.
    UnfinishedAsk,
    /// That change is being finished.
    Finishing,
    /// Removing all of them broke off.
    UnfinishedRemoval,
    /// A change broke off, and somebody has changed the keyboard since then.
    Unclear,
}

impl StoredMacroState {
    /// Returns its name on the command line.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Empty => "keyboard-stored-macro",
            Self::Saved => "keyboard-stored-macro-saved",
            Self::Press => "keyboard-stored-macro-press",
            Self::Help => "keyboard-stored-macro-help",
            Self::Recording => "keyboard-stored-macro-recording",
            Self::Draft => "keyboard-stored-macro-draft",
            Self::Left => "keyboard-stored-macro-left",
            Self::Full => "keyboard-stored-macro-full",
            Self::TooLong => "keyboard-stored-macro-too-long",
            Self::NoRoom => "keyboard-stored-macro-no-room",
            Self::Saving => "keyboard-stored-macro-saving",
            Self::Failed => "keyboard-stored-macro-failed",
            Self::Away => "keyboard-stored-macro-away",
            Self::Missing => "keyboard-stored-macro-missing",
            Self::MissingUnknown => "keyboard-stored-macro-missing-unknown",
            Self::Unreadable => "keyboard-stored-macro-unreadable",
            Self::Foreign => "keyboard-stored-macro-foreign",
            Self::ForeignAsk => "keyboard-stored-macro-foreign-ask",
            Self::Unfinished => "keyboard-stored-macro-unfinished",
            Self::UnfinishedAsk => "keyboard-stored-macro-unfinished-ask",
            Self::Finishing => "keyboard-stored-macro-finishing",
            Self::UnfinishedRemoval => "keyboard-stored-macro-unfinished-removal",
            Self::Unclear => "keyboard-stored-macro-unclear",
        }
    }
}

/// Returns the keyboard as it is found.
pub(super) fn keyboard(state: StoredMacroState) -> DeviceView {
    let mut keyboard = keyboard_with_stored_keys();
    set_work(&mut keyboard, StoredWork::Default);
    let macros = MacrosView {
        state: match state {
            StoredMacroState::Unreadable => MacrosState::Unreadable,
            StoredMacroState::Foreign | StoredMacroState::ForeignAsk => MacrosState::OtherProgram,
            StoredMacroState::Unfinished
            | StoredMacroState::UnfinishedAsk
            | StoredMacroState::Finishing
            | StoredMacroState::UnfinishedRemoval
            | StoredMacroState::Unclear => MacrosState::Unfinished,
            StoredMacroState::Full => with_others(492),
            StoredMacroState::NoRoom => with_others(504),
            _ => with_others(200),
        },
        unfinished: match state {
            StoredMacroState::Unfinished
            | StoredMacroState::UnfinishedAsk
            | StoredMacroState::Finishing => Some(UnfinishedChange::Saving),
            StoredMacroState::UnfinishedRemoval => Some(UnfinishedChange::Removing),
            StoredMacroState::Unclear => Some(UnfinishedChange::Unclear),
            _ => None,
        },
        ..MacrosView::default()
    };
    keyboard.macros = Some(macros);
    match state {
        StoredMacroState::Saved | StoredMacroState::Press | StoredMacroState::Help => {
            play_macro(&mut keyboard);
        }
        StoredMacroState::Foreign | StoredMacroState::ForeignAsk => {
            set_work(&mut keyboard, PLAYS);
        }
        StoredMacroState::Missing | StoredMacroState::MissingUnknown => {
            set_work(&mut keyboard, PLAYS);
            let is_known = state == StoredMacroState::Missing;
            let known = LONGER_MACRO.parse().ok().filter(|_| is_known);
            if let Some(macros) = &mut keyboard.macros {
                let key = (KeyLayer::Plain, KEY_PAUSE);
                macros.missing.insert(key, known);
            }
        }
        _ => {}
    }
    keyboard
}

/// Returns what the user did there.
pub(super) fn steps(state: StoredMacroState) -> Vec<Msg> {
    // Nobody can choose anything in a window that is not there.
    let mut steps = vec![Msg::WindowVisible(true)];
    steps.extend(keys_steps(KeyLayer::Plain, Some(KEY_PAUSE)));
    steps.push(keys(KeysMsg::Open(ActionKind::Macro)));
    match state {
        StoredMacroState::Press => steps.push(keys(KeysMsg::PickPress(Some(1)))),
        StoredMacroState::Help => steps.push(Msg::ToggleHelp(HelpTopic::Macro)),
        StoredMacroState::Recording | StoredMacroState::Full => steps.extend(recording()),
        StoredMacroState::Draft => steps.extend(draft()),
        StoredMacroState::Left => {
            steps.extend(recording());
            steps.push(Msg::WindowFocused(false));
        }

        StoredMacroState::TooLong => {
            steps.extend(draft());
            let mut fuller = keyboard(state);
            if let Some(macros) = &mut fuller.macros {
                macros.state = with_others(492);
            }
            steps.push(Msg::DevicesChanged(vec![fuller]));
        }
        StoredMacroState::Saving => {
            steps.extend(draft());
            steps.push(keys(KeysMsg::SaveMacro));
        }
        StoredMacroState::Failed | StoredMacroState::Away => {
            steps.extend(draft());
            let mut failed = keyboard(state);
            if state == StoredMacroState::Failed {
                set_work(&mut failed, StoredWork::Set(KeyWork::Nothing));
            } else {
                failed.connection = None;
            }
            if let Some(macros) = &mut failed.macros {
                if state == StoredMacroState::Away {
                    macros.state = MacrosState::Unknown;
                }
                macros.failure = Some(MacroFailure {
                    key: Some((KeyLayer::Plain, KEY_PAUSE)),
                    reason: MacroFailureReason::Device(FailureReason::TimedOut),
                });
            }
            steps.push(Msg::DevicesChanged(vec![failed]));
        }
        StoredMacroState::ForeignAsk | StoredMacroState::UnfinishedAsk => {
            steps.push(keys(KeysMsg::AskRemoveMacros(true)));
        }
        StoredMacroState::Finishing => steps.push(keys(KeysMsg::FinishMacros)),
        _ => {}
    }
    steps
}

/// The work of a key that plays a macro.
const PLAYS: StoredWork = StoredWork::Set(KeyWork::Macro(StoredMacro {
    id: MacroId(0),
    play: MacroPlay::Once,
}));

const fn keys(msg: KeysMsg) -> Msg {
    Msg::Keys(msg)
}

/// Gives Pause this work.
fn set_work(keyboard: &mut DeviceView, work: StoredWork) {
    if let Some(plain) = keyboard.stored_keys.get_mut(&KeyLayer::Plain) {
        plain.works.insert(KEY_PAUSE, work);
    }
}

/// Lets Pause play a macro.
fn play_macro(keyboard: &mut DeviceView) {
    set_work(keyboard, PLAYS);
    if let Some(MacrosState::Ours { played, bytes, .. }) =
        keyboard.macros.as_mut().map(|macros| &mut macros.state)
        && let Ok(longer) = LONGER_MACRO.parse()
    {
        played.insert((KeyLayer::Plain, KEY_PAUSE), longer);
        *bytes += 36;
    }
}

/// Returns the state with macros on other keys that take these `bytes`.
fn with_others(bytes: usize) -> MacrosState {
    let short = SHORT_MACRO.parse().ok();
    let key = (KeyLayer::WithFn, KEY_G);
    MacrosState::Ours {
        played: short.map(|short| (key, short)).into_iter().collect(),
        shared: BTreeSet::new(),
        bytes,
    }
}

/// Returns the steps of a recording that is not stopped: Ctrl + C, the arrow down and V.
fn recording() -> Vec<Msg> {
    const CTRL: ScanCode = ScanCode::new(0x1D);
    const C: ScanCode = ScanCode::new(0x2E);
    const DOWN: ScanCode = ScanCode::extended(0x50);
    const V: ScanCode = ScanCode::new(0x2F);
    use RawKeyChange::{Down, Up};
    let start = Instant::now();
    let typed = [
        (CTRL, Down, 0),
        (C, Down, 60),
        (C, Up, 200),
        (CTRL, Up, 300),
        (DOWN, Down, 330),
        (DOWN, Up, 390),
        (V, Down, 440),
        (V, Up, 570),
    ];
    let typed = typed.map(|(key, change, at)| {
        let at = start + Duration::from_millis(at);
        Msg::KeyTaken(RawKey { key, change, at })
    });
    let start = [Msg::WindowFocused(true), keys(KeysMsg::Record)];
    start.into_iter().chain(typed).collect()
}

/// Returns the steps to a macro that is not saved.
fn draft() -> Vec<Msg> {
    let stop = [keys(KeysMsg::StopRecording)];
    recording().into_iter().chain(stop).collect()
}
