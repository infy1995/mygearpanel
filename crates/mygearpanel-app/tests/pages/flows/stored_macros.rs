//! The macros that a keyboard stores itself, on its tab "Keys": a draft until it is saved,
//! and every state with its way out.

use mygearpanel_app::devices::{
    MacroFailure, MacroFailureReason, MacroSave, MacroTask, MacrosState, UnfinishedChange,
};
use mygearpanel_app::key_actions::key_parts;
use mygearpanel_app::key_recording::MacroKey;
use mygearpanel_app::macro_drafts::MacroDrafts;
use mygearpanel_app::macros::{Pauses, PlayMode, PressChange};
use mygearpanel_app::pair_pick::PairsMsg;
use mygearpanel_app::sample::StoredMacroState;
use mygearpanel_core::{KeyChange, KeyLayer, KeyWork, MacroMode, PlayCount, StoredWork};
use mygearpanel_devices::ALU104_LAYOUT;
use mygearpanel_ui::widget::MapPick;

use super::*;

const PAUSE: PartId = PartId(72);
const G: PartId = PartId(10);
const SNAP_TAP_TAB: usize = 2;
const KEYS_TAB: usize = 1;

/// Those in which the macro of the key and its button are shown.
const WITH_MACRO: [StoredMacroState; 11] = [
    StoredMacroState::Empty,
    StoredMacroState::Saved,
    StoredMacroState::Press,
    StoredMacroState::Recording,
    StoredMacroState::Draft,
    StoredMacroState::Left,
    StoredMacroState::Full,
    StoredMacroState::TooLong,
    StoredMacroState::NoRoom,
    StoredMacroState::Saving,
    StoredMacroState::Failed,
];

/// Starts the app in `state`, in a window where nothing has to be scrolled.
fn app_in_state(state: StoredMacroState) -> TestApp {
    app_as(state, Language::English, LARGE_WINDOW)
}

pub(super) fn app_as(state: StoredMacroState, language: Language, size: Size) -> TestApp {
    let state = SampleState::KeyboardStoredMacro(state);
    let mut app = TestApp::new(devices_in(state));
    app.program.resize(size, &mut app.canvas);
    app.worker(Msg::SetLanguage(language));
    app.effects();
    for msg in steps_in(state) {
        app.worker(msg);
    }
    app
}

fn view(app: &TestApp) -> &DeviceView {
    &app.model().device_views[0]
}

/// Delivers the keyboard after `change`.
fn change_view(app: &mut TestApp, change: impl FnOnce(&mut DeviceView)) {
    let mut changed = view(app).clone();
    change(&mut changed);
    app.worker(Msg::DevicesChanged(vec![changed]));
}

/// Lets the keyboard hold the macro that was asked `saved`, or fail, and ends the task.
pub(super) fn answer(app: &mut TestApp, saved: Option<&MacroSave>) {
    change_view(app, |keyboard| {
        let macros = keyboard.macros.as_mut().unwrap();
        let Some(saved) = saved else {
            macros.failure = Some(MacroFailure {
                key: Some((KeyLayer::Plain, PAUSE)),
                reason: MacroFailureReason::Device(FailureReason::TimedOut),
            });
            return;
        };
        let MacrosState::Ours { played, .. } = &mut macros.state else {
            panic!("they are ours");
        };
        played.insert((saved.layer, saved.part), saved.played.clone());
    });
    let device = view(app).key;
    app.worker(Msg::MacroTaskOver(device));
}

/// Returns what was asked of the macros since the last call. Nothing else is asked meanwhile.
fn asked(app: &mut TestApp) -> Vec<MacroTask> {
    let effects = app.effects().into_iter();
    let tasks = effects.map(|effect| match effect {
        Effect::ChangeMacros(_, task) => task,
        other => panic!("{other:?}"),
    });
    tasks.collect()
}

/// Returns the only macro that was asked to be saved since the last call.
pub(super) fn asked_save(app: &mut TestApp) -> MacroSave {
    let tasks = asked(app);
    let [MacroTask::Save(save)] = &tasks[..] else {
        panic!("{} tasks", tasks.len());
    };
    save.clone()
}

fn pick_part(app: &mut TestApp, part: PartId) {
    let index = key_parts(&ALU104_LAYOUT).position(|key| key.id == part);
    app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Part(index.unwrap()))));
}

/// Tells whether the page says `text`, whatever is beside it and wherever its lines break.
fn says(app: &TestApp, text: &str) -> bool {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    words(&app.texts().join(" ")).contains(&words(text))
}

/// Returns where `text` is painted first.
pub(super) fn place(app: &TestApp, text: &str) -> Rect {
    let painted = app.painted();
    let mut calls = painted.calls().iter();
    let found = calls.find_map(|call| match call {
        DrawCall::Text {
            text: shown, rect, ..
        } if shown == text => Some(*rect),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("\"{text}\" is not there"))
}

const fn keys(msg: KeysMsg) -> Msg {
    Msg::Keys(msg)
}

#[test]
fn choosing_macro_and_recording_one_asks_nothing_of_the_keyboard() {
    let mut app = app_in_state(StoredMacroState::Empty);
    let strings = app.strings();
    assert!(app.shows(strings.macro_space) && !app.shows(strings.save_macro));

    let mut app_with_draft = app_in_state(StoredMacroState::Draft);

    assert!(says(&app_with_draft, strings.macro_not_saved));
    assert_eq!(app.effects(), []);
    assert_eq!(app_with_draft.effects(), []);
}

#[test]
fn macro_is_saved_with_one_command_and_is_no_draft_then() {
    let mut app = app_in_state(StoredMacroState::Draft);
    let strings = app.strings();

    app.click(strings.save_macro);

    let save = asked_save(&mut app);
    assert_eq!((save.layer, save.part), (KeyLayer::Plain, PAUSE));
    assert_eq!(save.seen, StoredWork::Default);
    assert_eq!(save.played.presses().len(), 4);
    assert!(says(&app, strings.macros_saving));
    // Nothing else can be changed meanwhile.
    app.click_at(place(&app, strings.save_macro).center());
    app.worker(keys(KeysMsg::SaveMacro));
    app.worker(keys(KeysMsg::SetMode(PlayMode::UntilPressed)));
    app.worker(keys(KeysMsg::Record));
    app.click_at(place(&app, strings.wheel_nothing).center());
    assert_eq!(app.effects(), []);

    answer(&mut app, Some(&save));

    assert!(!app.shows(strings.save_macro) && !says(&app, strings.macro_not_saved));
    assert_eq!(app.model().macro_drafts, MacroDrafts::default());
}

#[test]
fn draft_starts_from_the_stored_macro_and_is_gone_when_it_is_the_same_again() {
    let mut app = app_in_state(StoredMacroState::Saved);
    let strings = app.strings();
    assert!(!app.shows(strings.save_macro));
    assert!(!says(&app, strings.unknown_work_is_lost));

    app.click(strings.macro_until_pressed);

    assert!(says(&app, strings.macro_not_saved));
    app.click(strings.save_macro);
    let save = asked_save(&mut app);
    assert_eq!(save.played.mode, PlayMode::UntilPressed);
    assert_eq!(save.played.presses().len(), 4);
    answer(&mut app, None);

    app.click(strings.macro_once);
    assert!(!app.shows(strings.save_macro));
    assert_eq!(app.effects(), []);
}

#[test]
fn macro_that_was_not_saved_stays_and_can_be_saved_again() {
    let mut app = app_in_state(StoredMacroState::Draft);
    let strings = app.strings();
    app.click(strings.save_macro);
    let first = asked_save(&mut app);

    answer(&mut app, None);

    let failed = format!("{} {}", strings.macro_not_stored, strings.reason_timed_out);
    assert!(says(&app, &failed));
    assert!(app.tells_at_once(&failed));
    assert!(!says(&app, strings.key_does_nothing_now));
    assert_eq!(app.effects(), [], "it does not try again on its own");
    app.click(strings.save_macro);
    assert_eq!(asked_save(&mut app), first);
}

#[test]
fn failure_says_that_the_key_does_nothing_now() {
    let app = app_in_state(StoredMacroState::Failed);
    let strings = app.strings();

    assert!(says(&app, strings.key_does_nothing_now));
    assert!(app.can_send(&keys(KeysMsg::SaveMacro)));
}

#[test]
fn draft_is_there_again_after_another_key_layer_and_page() {
    let mut app = app_in_state(StoredMacroState::Draft);
    let strings = app.strings();

    pick_part(&mut app, G);
    assert!(!app.shows(strings.save_macro));
    pick_part(&mut app, PAUSE);
    assert!(says(&app, strings.macro_not_saved), "its tile is open");
    app.worker(keys(KeysMsg::ShowLayer(KeyLayer::WithFn)));
    pick_part(&mut app, PAUSE);
    assert!(!app.shows(strings.save_macro), "it is for the other layer");
    app.worker(Msg::SelectTab(SNAP_TAP_TAB));
    app.worker(Msg::SelectTab(KEYS_TAB));
    app.worker(keys(KeysMsg::ShowLayer(KeyLayer::Plain)));
    pick_part(&mut app, PAUSE);
    assert!(says(&app, strings.macro_not_saved));

    assert_eq!(app.effects(), []);
    app.click(strings.save_macro);
    assert_eq!(asked_save(&mut app).part, PAUSE);
}

#[test]
fn macro_that_two_keys_play_needs_no_more_room_for_another_way_to_play() {
    let mut app = app_in_state(StoredMacroState::Saved);
    let strings = app.strings();
    change_view(&mut app, |keyboard| {
        let macros = keyboard.macros.as_mut().unwrap();
        let MacrosState::Ours { shared, bytes, .. } = &mut macros.state else {
            panic!("they are ours");
        };
        shared.insert((KeyLayer::Plain, PAUSE));
        *bytes = 512;
    });
    assert!(app.shows(&(strings.macro_bytes)(512, 512)));

    app.click(strings.macro_until_pressed);

    assert!(app.shows(&(strings.macro_bytes)(512, 512)));
    app.click(strings.save_macro);
    asked_save(&mut app);
    answer(&mut app, None);
    // Another pause makes it another macro, and the one of the other key stays.
    app.worker(keys(KeysMsg::SetPauses(Pauses::default())));
    assert!(app.shows(&(strings.macro_bytes)(548, 512)));
    assert!(says(&app, strings.macro_too_long));
}

/// Gives the key other work with a click and returns what was asked of the keyboard.
fn choose_nothing(app: &mut TestApp) -> KeyChange {
    app.click(app.strings().wheel_nothing);
    let effects = app.effects();
    let [Effect::ChangeStoredKey(_, change)] = effects[..] else {
        panic!("{effects:?}");
    };
    change
}

/// Gives the key other work in place of its macro.
fn lose_macro(keyboard: &mut DeviceView) {
    let plain = keyboard.stored_keys.get_mut(&KeyLayer::Plain).unwrap();
    plain.works.insert(PAUSE, StoredWork::Set(KeyWork::Nothing));
    let macros = keyboard.macros.as_mut().unwrap();
    if let MacrosState::Ours { played, .. } = &mut macros.state {
        played.remove(&(KeyLayer::Plain, PAUSE));
    }
}

#[test]
fn macro_of_a_key_that_gets_other_work_is_there_again_and_can_be_saved() {
    for state in [StoredMacroState::Saved, StoredMacroState::Missing] {
        let mut app = app_in_state(state);
        let strings = app.strings();
        let device = view(&app).key;

        let change = choose_nothing(&mut app);
        // The worker tells of other things before the key is changed.
        change_view(&mut app, |_| {});
        change_view(&mut app, |keyboard| {
            keyboard.macros.as_mut().unwrap().is_changing = true;
        });
        app.worker(Msg::StoredKeyTaken(device, change));
        change_view(&mut app, |keyboard| {
            lose_macro(keyboard);
            let macros = keyboard.macros.as_mut().unwrap();
            macros.is_changing = false;
            macros.missing.clear();
        });

        // The key shows what it does.
        pick_part(&mut app, G);
        pick_part(&mut app, PAUSE);
        assert!(!app.shows(strings.macro_playback), "{state:?}");
        app.click(strings.key_macro);
        assert!(says(&app, strings.macro_not_saved), "{state:?}");
        app.click(strings.save_macro);
        let save = asked_save(&mut app);
        assert_eq!(save.played.presses().len(), 4);
        assert_eq!(save.seen, StoredWork::Set(KeyWork::Nothing));
    }
}

#[test]
fn macro_is_kept_if_the_change_to_other_work_fails() {
    for is_lost in [false, true] {
        let mut app = app_in_state(StoredMacroState::Saved);
        let strings = app.strings();
        let device = view(&app).key;
        let before = view(&app).macros.clone();

        let change = choose_nothing(&mut app);
        app.worker(Msg::StoredKeyRefused(device, change));
        // Nobody knows what was written until it is read again.
        change_view(&mut app, |keyboard| {
            keyboard.macros.as_mut().unwrap().state = MacrosState::Unknown;
        });
        change_view(&mut app, |keyboard| {
            keyboard.macros = before;
            if is_lost {
                lose_macro(keyboard);
            }
        });

        app.worker(keys(KeysMsg::Open(ActionKind::Macro)));
        assert!(app.shows(strings.macro_play), "{is_lost}");
        assert_eq!(app.shows(strings.save_macro), is_lost);
    }
}

#[test]
fn newer_draft_is_kept_when_the_key_gets_other_work() {
    let mut app = app_in_state(StoredMacroState::Saved);
    app.click(app.strings().macro_until_pressed);

    choose_nothing(&mut app);

    app.worker(keys(KeysMsg::Open(ActionKind::Macro)));
    let kept = app.model().macro_drafts.get(MacroKey {
        device: view(&app).key,
        layer: KeyLayer::Plain,
        part: PAUSE,
    });
    assert_eq!(kept.unwrap().mode, PlayMode::UntilPressed);
}

#[test]
fn keyboard_that_went_away_during_a_change_keeps_the_draft_and_the_failure_in_view() {
    let mut app = app_in_state(StoredMacroState::Saved);
    let strings = app.strings();
    app.click(strings.macro_until_pressed);
    app.click(strings.save_macro);
    asked_save(&mut app);

    change_view(&mut app, |keyboard| {
        keyboard.connection = None;
        keyboard.macros.as_mut().unwrap().state = MacrosState::Unknown;
    });
    answer(&mut app, None);

    assert!(says(&app, strings.macros_read_when_back));
    assert!(!says(&app, strings.macros_not_read));
    let failed = format!("{} {}", strings.macro_not_stored, strings.reason_timed_out);
    assert!(says(&app, &failed));
    assert!(app.shows(strings.macro_playback) && app.shows(strings.save_macro));
    // How much room there is may have changed.
    assert!(!app.texts().iter().any(|text| text.contains("512")));
    assert!(!app.can_send(&keys(KeysMsg::SaveMacro)));
    // A key without a draft may play something else than what was read last.
    pick_part(&mut app, G);
    app.worker(keys(KeysMsg::Open(ActionKind::Macro)));
    assert!(says(&app, strings.macros_read_when_back));
    assert!(!app.shows(strings.macro_playback));

    change_view(&mut app, |keyboard| {
        keyboard.connection = Some(mygearpanel_core::Connection::Wireless);
    });
    assert!(says(&app, strings.macros_not_read), "now they are");
}

#[test]
fn macro_is_saved_for_the_layer_that_is_shown() {
    let mut app = app_in_state(StoredMacroState::Empty);
    app.worker(keys(KeysMsg::ShowLayer(KeyLayer::WithFn)));
    // A macro of another key is there already.
    pick_part(&mut app, G);
    app.worker(keys(KeysMsg::Open(ActionKind::Macro)));
    app.worker(keys(KeysMsg::SetMode(PlayMode::HeldDown)));

    app.click(app.strings().save_macro);

    assert_eq!(asked_save(&mut app).layer, KeyLayer::WithFn);
}

#[test]
fn macro_is_saved_with_the_keyboard_only() {
    let mut app = app_in_state(StoredMacroState::Draft);

    app.focus(|msg| *msg == keys(KeysMsg::SaveMacro));
    app.key(Key::Activate);
    app.key(Key::Activate);

    asked_save(&mut app);
}

#[test]
fn macro_without_keys_cannot_be_saved() {
    let mut app = app_in_state(StoredMacroState::Saved);
    let strings = app.strings();
    app.worker(keys(KeysMsg::PickPress(Some(0))));
    for _ in 0..4 {
        app.worker(keys(KeysMsg::ChangePress(PressChange::Remove)));
    }

    assert!(says(&app, strings.macro_without_keys));
    assert!(!app.shows(strings.save_macro));
    app.worker(keys(KeysMsg::SaveMacro));
    assert_eq!(app.effects(), []);
}

#[test]
fn macro_that_needs_too_much_room_says_so_and_is_not_saved() {
    let mut app = app_in_state(StoredMacroState::TooLong);
    let strings = app.strings();

    assert!(says(&app, strings.macro_too_long));
    assert!(app.shows(&(strings.macro_bytes)(528, 512)));
    app.click_at(place(&app, strings.save_macro).center());
    app.worker(keys(KeysMsg::SaveMacro));
    assert_eq!(app.effects(), []);

    app.worker(keys(KeysMsg::PickPress(Some(0))));
    app.worker(keys(KeysMsg::ChangePress(PressChange::Remove)));
    app.worker(keys(KeysMsg::ChangePress(PressChange::Remove)));
    // Another click at the same place this soon would be the second half of a double click.
    app.event(InputEvent::PointerMoved(Point::default()));
    app.focus(|msg| *msg == keys(KeysMsg::SaveMacro));
    app.key(Key::Activate);
    assert_eq!(asked_save(&mut app).played.presses().len(), 2);
}

#[test]
fn full_keyboard_says_what_makes_room() {
    let app = app_in_state(StoredMacroState::NoRoom);

    assert!(says(&app, app.strings().macros_are_full));
    assert!(!app.can_send(&keys(KeysMsg::Record)));
}

#[test]
fn end_of_a_recording_that_was_not_stopped_is_explained() {
    for (state, why) in [
        (
            StoredMacroState::Full,
            Language::English.strings().recording_was_full,
        ),
        (
            StoredMacroState::Left,
            Language::English.strings().recording_lost_window,
        ),
    ] {
        let mut app = app_in_state(state);
        let strings = app.strings();
        assert!(says(&app, why), "{state:?}");
        assert!(says(&app, strings.macro_not_saved));

        app.click(strings.macro_hold);

        assert!(!says(&app, why), "the user has gone on");
    }
    let app = app_in_state(StoredMacroState::Draft);
    assert!(!says(&app, app.strings().recording_was_left));
}

#[test]
fn time_line_shows_the_keys_while_they_are_recorded() {
    let app = app_in_state(StoredMacroState::Recording);

    assert!(app.model().key_recording.is_some());
    assert!(app.shows("0.07 s"));
    assert!(app.shows(&(app.strings().macro_bytes)(236, 512)));
}

#[test]
fn macros_of_another_program_are_removed_only_after_the_question() {
    let mut app = app_in_state(StoredMacroState::Foreign);
    let strings = app.strings();
    assert!(app.shows(strings.foreign_macro));
    assert!(says(&app, strings.foreign_macros_text));
    // Other work for the key would replace it.
    assert!(says(&app, strings.unknown_work_is_lost));
    assert!(!app.shows(strings.save_macro) && !app.shows(strings.record));
    let asking = place(&app, strings.remove_all_macros);

    app.click(strings.remove_all_macros);

    assert!(says(&app, strings.ask_remove_macros));
    assert_eq!(app.effects(), []);
    // A second click at the same place removes nothing.
    app.click_at(asking.center());
    assert_eq!(app.effects(), []);
    app.worker(keys(KeysMsg::AskRemoveMacros(true)));
    app.click(strings.cancel);
    assert_eq!(app.effects(), []);
    assert!(app.shows(strings.remove_all_macros));

    app.click(strings.remove_all_macros);
    app.click(strings.remove_for_good);
    assert_eq!(asked(&mut app), [MacroTask::RemoveAll]);
    assert!(says(&app, strings.macros_removing));
    app.worker(keys(KeysMsg::RemoveAllMacros));
    assert_eq!(app.effects(), []);

    change_view(&mut app, |keyboard| {
        keyboard.macros.as_mut().unwrap().state = MacrosState::None;
        let plain = keyboard.stored_keys.get_mut(&KeyLayer::Plain).unwrap();
        plain.works.insert(PAUSE, StoredWork::Default);
    });
    let device = view(&app).key;
    app.worker(Msg::MacroTaskOver(device));
    assert!(app.can_send(&keys(KeysMsg::Record)));
}

#[test]
fn removal_is_not_done_without_the_question() {
    let mut app = app_in_state(StoredMacroState::Foreign);

    app.worker(keys(KeysMsg::RemoveAllMacros));
    assert_eq!(app.effects(), []);

    // Another key is another page: nobody answers the question from before there.
    app.worker(keys(KeysMsg::AskRemoveMacros(true)));
    pick_part(&mut app, G);
    app.worker(keys(KeysMsg::RemoveAllMacros));
    assert_eq!(app.effects(), []);

    let mut own = app_in_state(StoredMacroState::Saved);
    own.worker(keys(KeysMsg::AskRemoveMacros(true)));
    own.worker(keys(KeysMsg::RemoveAllMacros));
    assert_eq!(own.effects(), [], "ours are not removed all at once");
}

#[test]
fn removal_that_failed_says_so_and_can_be_tried_again() {
    let mut app = app_in_state(StoredMacroState::ForeignAsk);
    let strings = app.strings();
    app.click(strings.remove_for_good);
    assert_eq!(asked(&mut app), [MacroTask::RemoveAll]);

    change_view(&mut app, |keyboard| {
        keyboard.macros.as_mut().unwrap().failure = Some(MacroFailure {
            key: None,
            reason: MacroFailureReason::Device(FailureReason::NotConnected),
        });
    });
    let device = view(&app).key;
    app.worker(Msg::MacroTaskOver(device));

    let failed = format!(
        "{} {}",
        strings.macros_not_changed, strings.reason_not_connected
    );
    assert!(says(&app, &failed));
    assert!(app.tells_at_once(&failed));
    assert!(app.can_send(&keys(KeysMsg::AskRemoveMacros(true))));
}

#[test]
fn unfinished_change_offers_what_settles_it() {
    let strings = Language::English.strings();
    for (state, text, finish) in [
        (
            StoredMacroState::Unfinished,
            strings.macros_unfinished_text,
            Some(strings.finish_macros),
        ),
        (
            StoredMacroState::UnfinishedRemoval,
            strings.removal_unfinished_text,
            Some(strings.finish_removal),
        ),
        (StoredMacroState::Unclear, strings.macros_unclear_text, None),
    ] {
        let mut app = app_in_state(state);
        assert!(says(&app, text), "{state:?}");
        assert!(app.can_send(&keys(KeysMsg::AskRemoveMacros(true))));
        assert_eq!(app.effects(), []);

        if let Some(finish) = finish {
            app.click(finish);
            assert_eq!(asked(&mut app), [MacroTask::Finish]);
            assert!(says(&app, strings.macros_finishing));
        } else {
            app.worker(keys(KeysMsg::FinishMacros));
            assert_eq!(app.effects(), []);
        }
    }
}

#[test]
fn finish_that_was_refused_says_why_unless_the_page_does() {
    for (state, is_said) in [
        (StoredMacroState::Foreign, true),
        (StoredMacroState::Unfinished, true),
        (StoredMacroState::Unclear, false),
    ] {
        let mut app = app_in_state(state);
        let strings = app.strings();

        change_view(&mut app, |keyboard| {
            keyboard.macros.as_mut().unwrap().failure = Some(MacroFailure {
                key: None,
                reason: MacroFailureReason::ChangedMeanwhile,
            });
        });

        let failed = format!(
            "{} {}",
            strings.macros_not_changed, strings.reason_changed_meanwhile
        );
        assert_eq!(says(&app, &failed), is_said, "{state:?}");
    }
}

#[test]
fn unfinished_change_is_shown_whatever_is_picked_and_stops_every_other_change() {
    let mut app = app_in_state(StoredMacroState::Unfinished);
    let strings = app.strings();
    for part in [G, PAUSE] {
        pick_part(&mut app, part);
        assert!(app.shows(strings.finish_macros), "{part:?}");
        assert!(!app.shows(strings.key_media));
        app.worker(keys(KeysMsg::Record));
        app.worker(keys(KeysMsg::SaveMacro));
        assert_eq!(app.effects(), []);
    }

    app.worker(Msg::SelectTab(SNAP_TAP_TAB));

    assert!(says(&app, strings.keys_wait_for_macros));
    assert!(!app.can_send(&Msg::Pairs(PairsMsg::New)));
    app.click(strings.open_keys);
    assert!(app.shows(strings.finish_macros));
}

#[test]
fn finished_change_brings_the_choices_back() {
    let mut app = app_in_state(StoredMacroState::Finishing);
    let strings = app.strings();
    assert!(says(&app, strings.macros_finishing));

    change_view(&mut app, |keyboard| {
        let macros = keyboard.macros.as_mut().unwrap();
        macros.state = MacrosState::None;
        macros.unfinished = None::<UnfinishedChange>;
    });
    let device = view(&app).key;
    app.worker(Msg::MacroTaskOver(device));

    assert!(app.shows(strings.key_media) && app.can_send(&keys(KeysMsg::Record)));
}

#[test]
fn unreadable_macros_are_only_read_again() {
    let mut app = app_in_state(StoredMacroState::Unreadable);
    let strings = app.strings();
    assert!(says(&app, strings.macros_unreadable_text));
    assert!(!app.shows(strings.remove_all_macros));
    app.worker(keys(KeysMsg::AskRemoveMacros(true)));
    assert!(!app.shows(strings.remove_for_good));

    app.click(strings.update_try_again);

    assert_eq!(app.effects(), [Effect::ReadStoredKeysAgain]);
}

#[test]
fn missing_macro_is_marked_and_offers_what_repairs_it() {
    let mut app = app_in_state(StoredMacroState::Missing);
    let strings = app.strings();
    assert!(app.shows(strings.macro_is_missing));
    assert!(says(&app, strings.missing_macro_plays_all));
    assert!(says(&app, strings.save_macro_again));

    app.click(strings.save_macro);

    let save = asked_save(&mut app);
    assert!(matches!(save.seen, StoredWork::Set(KeyWork::Macro { .. })));
    assert_eq!(save.played.presses().len(), 4);

    let mut unknown = app_in_state(StoredMacroState::MissingUnknown);
    assert!(says(&unknown, strings.record_macro_again));
    assert!(!unknown.shows(strings.save_macro));
    assert!(unknown.can_send(&keys(KeysMsg::Record)));
    unknown.click(strings.key_default);
    let effects = unknown.effects();
    assert!(
        matches!(effects[..], [Effect::ChangeStoredKey(_, change)] if change.wanted.is_none()),
        "{effects:?}"
    );
}

#[test]
fn help_is_about_this_keyboard() {
    let app = app_in_state(StoredMacroState::Help);
    let strings = app.strings();

    let said = explanation(&app).unwrap();

    for text in [
        strings.stored_macro_help,
        strings.macro_draft_help,
        strings.macro_stops_help,
        &(strings.macro_restart_help)(12),
        strings.macro_keys_help,
        strings.macro_games_help,
    ] {
        assert!(said.contains(text), "{text}");
    }
    // Nobody has measured it.
    assert!(!said.contains(strings.macro_times_help));
}

#[test]
fn keyboard_that_can_be_read_while_it_plays_is_not_said_to_stop() {
    let mut app = app_in_state(StoredMacroState::Saved);
    change_view(&mut app, |keyboard| {
        let stored = keyboard.capabilities.stored_keys.as_mut().unwrap();
        let macros = stored.macros.as_mut().unwrap();
        macros.stops_when_read = false;
        macros.pause_between_plays = Duration::from_millis(35);
    });
    let strings = app.strings();

    app.worker(Msg::ToggleHelp(HelpTopic::Macro));

    let said = explanation(&app).unwrap();
    assert!(!said.contains(strings.macro_stops_help));
    assert!(said.contains(&(strings.macro_restart_help)(35)));
}

#[test]
fn keyboard_with_fewer_ways_to_play_offers_only_those() {
    let mut app = app_in_state(StoredMacroState::Saved);
    let strings = app.strings();
    let offered = |app: &TestApp| {
        let modes = [
            (strings.macro_once, PlayMode::Once),
            (strings.macro_hold, PlayMode::HeldDown),
            (strings.macro_until_pressed, PlayMode::UntilPressed),
            (strings.macro_times, PlayMode::Times(PlayCount::MIN)),
        ];
        let shown = modes.into_iter().filter(|(name, _)| app.shows(name));
        shown.map(|(_, mode)| mode).collect::<Vec<_>>()
    };
    assert_eq!(offered(&app).len(), 4);

    change_view(&mut app, |keyboard| {
        let stored = keyboard.capabilities.stored_keys.as_mut().unwrap();
        stored.macros.as_mut().unwrap().modes = &[MacroMode::UntilPressed, MacroMode::Once];
    });

    assert_eq!(offered(&app), [PlayMode::Once, PlayMode::UntilPressed]);
    app.worker(Msg::ToggleHelp(HelpTopic::Macro));
    assert!(!explanation(&app).unwrap().contains(strings.macro_hold_help));
    // Nothing else can be saved either.
    app.worker(keys(KeysMsg::SetMode(PlayMode::HeldDown)));
    app.worker(keys(KeysMsg::SaveMacro));
    assert_eq!(app.effects(), []);
}

#[test]
fn keyboard_on_bluetooth_offers_no_macro() {
    let mut app = app_in_state(StoredMacroState::Draft);
    change_view(&mut app, |keyboard| {
        keyboard.connection = Some(mygearpanel_core::Connection::Bluetooth);
        keyboard.takes_settings = false;
    });

    for msg in [KeysMsg::SaveMacro, KeysMsg::Record, KeysMsg::Play] {
        assert!(!app.can_send(&keys(msg.clone())), "{msg:?}");
        app.worker(keys(msg));
    }
    assert_eq!(app.effects(), []);
    assert!(app.model().key_recording.is_none());
}

#[test]
fn nothing_moves_whatever_the_state_of_the_macro_is() {
    for language in Language::ALL {
        for size in [WINDOW_MIN_SIZE, WINDOW_SIZE, LARGE_WINDOW] {
            let strings = language.strings();
            let places = |state| {
                let mut app = app_as(state, language, size);
                app.program
                    .resize(Size::new(size.width, 1400.0), &mut app.canvas);
                let names = [
                    strings.macro_playback,
                    strings.macro_until_pressed,
                    strings.macro_pauses,
                    strings.macro_space,
                ];
                names.map(|name| place(&app, name))
            };
            let height = |state| app_as(state, language, size).page_height();
            let expected = places(StoredMacroState::Empty);
            let expected_height = height(StoredMacroState::Empty);
            for state in WITH_MACRO {
                let at = format!("{state:?}, {language:?}, {size:?}");
                assert_eq!(places(state), expected, "{at}");
                // What went wrong may need more lines, which nothing else has room for.
                let is_wrong = matches!(
                    state,
                    StoredMacroState::Left
                        | StoredMacroState::Full
                        | StoredMacroState::TooLong
                        | StoredMacroState::NoRoom
                        | StoredMacroState::Failed
                );
                let more = height(state) - expected_height;
                assert!(
                    more.abs() < 0.01 || (is_wrong && more > 0.0),
                    "{at}: {more}"
                );
            }
        }
    }
}

#[test]
fn row_that_saves_says_when_the_macro_is_in_the_keyboard() {
    for state in SampleState::ALL {
        let SampleState::KeyboardStoredMacro(state) = state else {
            continue;
        };
        let app = app_in_state(state);
        let is_saved = matches!(
            state,
            StoredMacroState::Saved | StoredMacroState::Press | StoredMacroState::Help
        );
        assert_eq!(
            app.shows(app.strings().macro_is_saved),
            is_saved,
            "{state:?}"
        );
    }
}

#[test]
fn row_that_saves_keeps_no_room_for_what_goes_wrong() {
    for size in WINDOWS {
        let size = Size::new(size.width, 1400.0);
        let app = app_as(StoredMacroState::Saved, Language::Polish, size);
        let below = place(&app, app.strings().debounce_of_all_keys).y;
        let saved = place(&app, app.strings().macro_is_saved);
        // Room for the longest text of a failure would make it 66 beside the drawing.
        assert!(
            below - saved.bottom() < 50.0,
            "{saved:?} to {below}, {size:?}"
        );
    }
}

#[test]
fn save_button_stays_where_it_is_in_every_state() {
    for language in Language::ALL {
        let place_in = |state| {
            let size = Size::new(WINDOW_MIN_SIZE.width, 1400.0);
            place(
                &app_as(state, language, size),
                language.strings().save_macro,
            )
        };
        let expected = place_in(StoredMacroState::Draft);
        for state in [
            StoredMacroState::Full,
            StoredMacroState::Left,
            StoredMacroState::TooLong,
            StoredMacroState::Saving,
            StoredMacroState::Failed,
        ] {
            assert_eq!(place_in(state), expected, "{state:?}, {language:?}");
        }
    }
}

#[test]
fn rows_keep_their_distance_while_the_keyboard_is_gone() {
    for language in Language::ALL {
        let strings = language.strings();
        for width in [WINDOW_MIN_SIZE.width, WINDOW_SIZE.width] {
            let rows_in = |state| {
                let app = app_as(state, language, Size::new(width, 1500.0));
                let top = place(&app, strings.macro_playback).y;
                [strings.macro_pauses, strings.save_macro].map(|name| place(&app, name).y - top)
            };

            let away = rows_in(StoredMacroState::Away);

            assert_eq!(away, rows_in(StoredMacroState::Draft), "{language:?}");
        }
    }
}

#[test]
fn question_and_its_answers_keep_their_line() {
    for language in Language::ALL {
        let strings = language.strings();
        let size = Size::new(WINDOW_MIN_SIZE.width, 1400.0);
        for (before, asking) in [
            (StoredMacroState::Foreign, StoredMacroState::ForeignAsk),
            (
                StoredMacroState::Unfinished,
                StoredMacroState::UnfinishedAsk,
            ),
        ] {
            let ask = place(&app_as(before, language, size), strings.remove_all_macros);
            let app = app_as(asking, language, size);
            let cancel = place(&app, strings.cancel);
            let remove = place(&app, strings.remove_for_good);

            assert_eq!((cancel.y, remove.y), (ask.y, ask.y), "{language:?}");
            assert!(remove.right() < ask.x, "{language:?}");
        }
    }
}
