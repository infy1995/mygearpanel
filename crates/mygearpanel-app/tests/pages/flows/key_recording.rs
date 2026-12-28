//! A macro for a keyboard that stores its macros is recorded from the keys of the window.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use mygearpanel_app::devices::{MacrosState, MacrosView};
use mygearpanel_app::key_actions::key_parts;
use mygearpanel_app::key_recording::{MacroKey, RecordedMacro, RecordingEnd};
use mygearpanel_core::{KeyLayer, MacroMode, MacroSpec};
use mygearpanel_devices::ALU104_LAYOUT;
use mygearpanel_ui::widget::MapPick;
use mygearpanel_ui::{RawKey, RawKeyChange, ScanCode};

use super::*;

const G: PartId = PartId(10);
const KEYS_TAB: usize = 1;

const LEFT_CTRL: ScanCode = ScanCode::new(0x1D);
const LEFT_ALT: ScanCode = ScanCode::new(0x38);
const LEFT_SHIFT: ScanCode = ScanCode::new(0x2A);
const RIGHT_ALT: ScanCode = ScanCode::extended(0x38);
/// The key right of T, which types Z in Germany.
const KEY_Y: ScanCode = ScanCode::new(0x15);
const NUMBER_PAD_7: ScanCode = ScanCode::new(0x47);
const LOUDER: ScanCode = ScanCode::extended(0x30);

use RawKeyChange::{Down, NeverDown, NeverUp, Up};

/// Returns the keyboard with macros in this `state`. `bytes` is all the room there is.
fn keyboard(state: MacrosState, bytes: usize) -> DeviceView {
    let mut keyboard = devices_in(SampleState::KeyboardKeys).remove(0);
    let spec = keyboard.capabilities.stored_keys.as_mut().unwrap();
    spec.macros = Some(MacroSpec {
        bytes,
        count: 100,
        bytes_per_macro: 4,
        bytes_per_event: 4,
        modes: &[
            MacroMode::Once,
            MacroMode::Times,
            MacroMode::UntilPressed,
            MacroMode::Held,
        ],
        longest_pause: Duration::from_secs(60),
        pause_between_plays: Duration::from_millis(12),
        stops_when_read: true,
    });
    keyboard.macros = Some(MacrosView {
        state,
        ..MacrosView::default()
    });
    keyboard
}

/// Starts the app at the page of the key G of `keyboard` and asks for a recording.
fn app_recording(keyboard: &DeviceView) -> TestApp {
    let mut app = app_in(LARGE_WINDOW, keyboard, false);
    let index = key_parts(&ALU104_LAYOUT).position(|key| key.id == G);
    for msg in [
        Msg::WindowVisible(true),
        Msg::WindowFocused(true),
        Msg::SelectTab(KEYS_TAB),
        Msg::Keys(KeysMsg::Pick(MapPick::Part(index.unwrap()))),
        Msg::Keys(KeysMsg::Record),
    ] {
        app.worker(msg);
    }
    app.effects();
    app
}

fn empty_keyboard() -> DeviceView {
    keyboard(MacrosState::None, 512)
}

/// Types `keys` as the window tells them, each with its time in milliseconds.
fn type_keys(app: &mut TestApp, keys: &[(ScanCode, RawKeyChange, u64)]) {
    let start = Instant::now();
    for &(key, change, at) in keys {
        let at = start + Duration::from_millis(at);
        app.event(InputEvent::RawKey(RawKey { key, change, at }));
    }
}

/// Returns what was recorded, without how it plays, and why that ended. The page takes no
/// keys any more.
fn recorded(app: &TestApp) -> Option<(String, RecordingEnd)> {
    assert!(!app.program.takes_raw_keys() && app.model().key_recording.is_none());
    let RecordedMacro { key, recorded, end } = app.model().recorded_macro.as_ref()?;
    let expected = MacroKey {
        device: empty_keyboard().key,
        layer: KeyLayer::Plain,
        part: G,
    };
    assert_eq!(*key, expected);
    let text = recorded.to_string();
    let keys = text.strip_prefix("once quick").unwrap().trim_start();
    Some((keys.to_owned(), *end))
}

#[test]
fn recording_takes_the_places_of_the_keys_and_the_time_between_them() {
    let mut app = app_recording(&empty_keyboard());
    assert_eq!(
        app.program.longest_raw_keys(),
        Some(Duration::from_secs(60))
    );

    type_keys(
        &mut app,
        &[
            // The Enter that started it.
            (ScanCode::new(0x1C), Up, 0),
            (LEFT_SHIFT, Down, 10),
            (KEY_Y, Down, 100),
            (KEY_Y, Up, 150),
            (LEFT_SHIFT, Up, 160),
            // AltGr, as the window tells it.
            (LEFT_CTRL, Down, 300),
            (LEFT_CTRL, NeverDown, 300),
            (RIGHT_ALT, Down, 300),
            (NUMBER_PAD_7, Down, 350),
            // A media key has no place in a macro.
            (LOUDER, Down, 360),
            (LOUDER, Up, 370),
            (NUMBER_PAD_7, Up, 400),
        ],
    );
    app.worker(Msg::Keys(KeysMsg::StopRecording));

    // AltGr is still down.
    let keys = "a0+0 59+90 59-50 a0-10 a5+140 67+50 67-50 a5-0";
    let expected = (keys.to_owned(), RecordingEnd::Stopped);
    assert_eq!(recorded(&app), Some(expected));
    assert!(app.effects().iter().all(|effect| *effect == Effect::None));
    let RecordedMacro { recorded, .. } = app.model().recorded_macro.clone().unwrap();
    let spec = empty_keyboard().capabilities.stored_keys.unwrap();
    let spec = spec.macros.unwrap();
    assert!(recorded.to_stored(&spec).is_ok());
}

#[test]
fn keys_do_nothing_on_the_page_while_they_are_recorded() {
    let mut app = app_recording(&empty_keyboard());
    let before = app.texts();
    let editor = app.model().key_editor.clone();

    for key in [Key::Tab, Key::Activate, Key::Space, Key::Escape, Key::Right] {
        app.event(InputEvent::Key(key));
        app.event(InputEvent::KeyRepeat(key));
    }
    app.event(InputEvent::Text('5'));

    assert_eq!(app.effects(), []);
    assert_eq!(app.texts(), before);
    assert_eq!(app.model().key_editor, editor);
    assert!(app.program.takes_raw_keys());
}

#[test]
fn recording_ends_with_the_room_and_lets_go_of_every_key() {
    // Room for five steps: two keys.
    let mut app = app_recording(&keyboard(MacrosState::None, 27));

    let shifted = [(LEFT_SHIFT, Down, 0), (KEY_Y, Down, 10)];
    type_keys(&mut app, &shifted);
    assert!(app.program.takes_raw_keys(), "both fit");
    type_keys(&mut app, &[(KEY_Y, Up, 0), (KEY_Y, Down, 0)]);

    let (keys, end) = recorded(&app).unwrap();
    assert_eq!(end, RecordingEnd::Full);
    let codes: Vec<&str> = keys.split(' ').map(|step| &step[..3]).collect();
    assert_eq!(codes, ["a0+", "59+", "59-", "a0-"]);
}

#[test]
fn alt_gr_takes_the_room_of_one_key() {
    let mut app = app_recording(&keyboard(MacrosState::None, 12));

    type_keys(
        &mut app,
        &[
            (LEFT_CTRL, Down, 0),
            (LEFT_CTRL, NeverDown, 0),
            (RIGHT_ALT, Down, 0),
            (RIGHT_ALT, Up, 40),
        ],
    );
    app.worker(Msg::Keys(KeysMsg::StopRecording));

    let expected = ("a5+0 a5-40".to_owned(), RecordingEnd::Stopped);
    assert_eq!(recorded(&app), Some(expected));
}

#[test]
fn recording_ends_when_the_user_leaves_and_after_a_minute() {
    let pick_other = MapPick::Part(0);
    for (msg, end) in [
        (Msg::RecordingTimeOver, RecordingEnd::TooLong),
        (Msg::WindowFocused(false), RecordingEnd::FocusLost),
        (Msg::WindowVisible(false), RecordingEnd::FocusLost),
        (
            Msg::SessionChanged(SessionState::Locked),
            RecordingEnd::FocusLost,
        ),
        (Msg::SelectTab(0), RecordingEnd::Left),
        (Msg::ShowPage(Page::Settings), RecordingEnd::Left),
        (Msg::DevicesChanged(Vec::new()), RecordingEnd::Left),
        (
            Msg::Keys(KeysMsg::ShowLayer(KeyLayer::WithFn)),
            RecordingEnd::Left,
        ),
        (Msg::Keys(KeysMsg::Pick(pick_other)), RecordingEnd::Left),
    ] {
        let mut app = app_recording(&empty_keyboard());
        type_keys(&mut app, &[(KEY_Y, Down, 0)]);
        // What the device worker tells meanwhile changes nothing.
        app.worker(Msg::DevicesChanged(vec![empty_keyboard()]));
        assert!(app.program.takes_raw_keys());

        app.worker(msg.clone());

        let expected = ("59+0 59-0".to_owned(), end);
        assert_eq!(recorded(&app), Some(expected), "{msg:?}");
    }

    let mut app = app_recording(&empty_keyboard());
    app.event(InputEvent::RawKeysOver);
    assert_eq!(recorded(&app), Some((String::new(), RecordingEnd::TooLong)));
    app.worker(Msg::Keys(KeysMsg::Record));
    assert!(app.program.takes_raw_keys());
    assert_eq!(app.model().recorded_macro, None);
}

#[test]
fn recording_ends_when_no_macro_can_be_stored_any_more() {
    for state in [
        MacrosState::Unknown,
        MacrosState::Unreadable,
        MacrosState::OtherProgram,
        MacrosState::Unfinished,
    ] {
        let mut app = app_recording(&empty_keyboard());
        type_keys(&mut app, &[(KEY_Y, Down, 0)]);

        app.worker(Msg::DevicesChanged(vec![keyboard(state.clone(), 512)]));

        let expected = ("59+0 59-0".to_owned(), RecordingEnd::Left);
        assert_eq!(recorded(&app), Some(expected), "{state:?}");
    }
}

#[test]
fn shift_stays_down_for_the_number_pad_with_num_lock() {
    // Room for the two keys and no more.
    let mut app = app_recording(&keyboard(MacrosState::None, 20));

    // As the window tells it.
    let keys = [
        (LEFT_SHIFT, Down, 0),
        (LEFT_SHIFT, Up, 90),
        (LEFT_SHIFT, NeverUp, 90),
        (NUMBER_PAD_7, Down, 90),
        (NUMBER_PAD_7, Up, 150),
        (LEFT_SHIFT, Up, 200),
    ];
    type_keys(&mut app, &keys);
    app.worker(Msg::Keys(KeysMsg::StopRecording));

    let keys = "a0+0 67+90 67-60 a0-50".to_owned();
    assert_eq!(recorded(&app), Some((keys, RecordingEnd::Stopped)));
}

#[test]
fn alt_that_left_the_window_is_not_in_the_macro() {
    let y = [(KEY_Y, Down, 0), (KEY_Y, Up, 50)];
    let used = [(LEFT_ALT, Down, 90), (KEY_Y, Down, 100), (KEY_Y, Up, 150)];
    let lost = Msg::WindowFocused(false);
    let stop = Msg::Keys(KeysMsg::StopRecording);
    for (alt, msg, keys, end) in [
        (LEFT_ALT, &lost, "59+0 59-50", RecordingEnd::FocusLost),
        (RIGHT_ALT, &lost, "59+0 59-50", RecordingEnd::FocusLost),
        // Only a stolen focus tells that it was no part of the macro.
        (
            LEFT_ALT,
            &stop,
            "59+0 59-50 a4+40 a4-0",
            RecordingEnd::Stopped,
        ),
        // Any other key stays.
        (
            LEFT_CTRL,
            &lost,
            "59+0 59-50 a2+40 a2-0",
            RecordingEnd::FocusLost,
        ),
    ] {
        let mut app = app_recording(&empty_keyboard());
        type_keys(&mut app, &[y[0], y[1], (alt, Down, 90)]);
        app.worker(msg.clone());
        assert_eq!(recorded(&app), Some((keys.to_owned(), end)));
    }

    // The way to the window before, in either order. Without Alt it is no way out.
    for (held, keys) in [
        ([LEFT_SHIFT, LEFT_ALT], "59+0 59-50"),
        ([LEFT_ALT, LEFT_SHIFT], "59+0 59-50"),
        ([LEFT_CTRL, RIGHT_ALT], "59+0 59-50"),
        ([LEFT_CTRL, LEFT_SHIFT], "59+0 59-50 a2+40 a0+5 a0-0 a2-0"),
    ] {
        let mut app = app_recording(&empty_keyboard());
        let held = [(held[0], Down, 90), (held[1], Down, 95)];
        type_keys(&mut app, &[y[0], y[1], held[0], held[1]]);
        app.worker(lost.clone());
        assert_eq!(
            recorded(&app),
            Some((keys.to_owned(), RecordingEnd::FocusLost))
        );
    }

    // Alt that was held for another key stays.
    let mut app = app_recording(&empty_keyboard());
    type_keys(&mut app, &used);
    app.worker(lost);
    let keys = "a4+0 59+10 59-50 a4-0".to_owned();
    assert_eq!(recorded(&app), Some((keys, RecordingEnd::FocusLost)));
}

#[test]
fn windows_keys_are_not_recorded() {
    let mut app = app_recording(&empty_keyboard());
    let windows = ScanCode::extended(0x5B);

    let tap = [
        (windows, Down, 0),
        (KEY_Y, Down, 50),
        (KEY_Y, Up, 90),
        (windows, Up, 99),
    ];
    type_keys(&mut app, &tap);
    app.worker(Msg::Keys(KeysMsg::StopRecording));

    let expected = ("59+0 59-40".to_owned(), RecordingEnd::Stopped);
    assert_eq!(recorded(&app), Some(expected));
}

#[test]
fn recording_starts_only_with_room_for_a_macro_that_can_be_stored() {
    let own: Macro = "once quick 7c+0 7c-0".parse().unwrap();
    let ours = |part| MacrosState::Ours {
        played: BTreeMap::from([((KeyLayer::Plain, part), own.clone())]),
        shared: BTreeSet::new(),
        bytes: 12,
    };
    let both = [G, PartId(4)].map(|part| (KeyLayer::Plain, part));
    let shared = MacrosState::Ours {
        played: both.map(|key| (key, own.clone())).into(),
        shared: both.into(),
        bytes: 12,
    };
    let mut no_macros = empty_keyboard();
    no_macros.macros = None;
    for (keyboard, starts) in [
        (keyboard(MacrosState::None, 12), true),
        (keyboard(MacrosState::None, 11), false),
        // The macro of the key itself makes room.
        (keyboard(ours(G), 12), true),
        (keyboard(ours(PartId(4)), 12), false),
        (keyboard(ours(PartId(4)), 24), true),
        // Another key plays the same one, so it stays.
        (keyboard(shared.clone(), 12), false),
        (keyboard(shared, 24), true),
        (keyboard(MacrosState::Unknown, 512), false),
        (keyboard(MacrosState::Unreadable, 512), false),
        (keyboard(MacrosState::OtherProgram, 512), false),
        (keyboard(MacrosState::Unfinished, 512), false),
        (no_macros, false),
    ] {
        let app = app_recording(&keyboard);
        assert_eq!(
            app.program.takes_raw_keys(),
            starts,
            "{:?}",
            keyboard.macros
        );
    }

    let mut app = app_recording(&empty_keyboard());
    app.worker(Msg::WindowFocused(false));
    app.worker(Msg::Keys(KeysMsg::Record));
    assert!(!app.program.takes_raw_keys(), "the user is elsewhere");
}

#[test]
fn debug_output_is_the_same_whatever_is_recorded() {
    let debug = |keys: &[(ScanCode, RawKeyChange, u64)]| {
        let mut app = app_recording(&empty_keyboard());
        type_keys(&mut app, keys);
        let running = format!("{:?} {:?}", app.model(), app.program);
        app.worker(Msg::Keys(KeysMsg::StopRecording));
        let (key, change, _) = keys[0];
        let at = Instant::now();
        let msg = Msg::KeyTaken(RawKey { key, change, at });
        format!("{running} {:?} {msg:?}", app.model())
    };

    let first = debug(&[(KEY_Y, Down, 0), (KEY_Y, Up, 77)]);
    let second = debug(&[(LEFT_CTRL, Down, 5), (NUMBER_PAD_7, Down, 9)]);

    assert_eq!(first, second);
}
