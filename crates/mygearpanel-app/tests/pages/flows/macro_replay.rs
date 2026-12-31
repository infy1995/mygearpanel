//! The time line of a macro and its replay on the page.

use std::time::Duration;

use mygearpanel_app::app::{self, Msg};
use mygearpanel_app::control::ControlChange;
use mygearpanel_app::key_editor::KeysMsg;
use mygearpanel_app::macros::{FixedPause, Macro, Pauses, PlayMode};
use mygearpanel_app::profiles::ProfileMsg;
use mygearpanel_app::settings_store::DeviceKey;
use mygearpanel_core::PartId;
use mygearpanel_ui::canvas::DrawCall;
use mygearpanel_ui::{HeldKey, InputEvent, Key, ScanCode};

use super::{TestApp, app_with_macro};

const CAPS_LOCK: PartId = PartId(57);

/// Left Ctrl and C, a second long.
const COPY: &str = "a2+0 43+200 43-600 a2-200";

/// Returns the app of [`app_with_macro`] with `steps` recorded and their pauses kept.
fn app_with_recorded(steps: &str) -> (TestApp, DeviceKey) {
    let (mut app, key) = app_with_macro();
    let recorded = format!("once quick {steps}").parse().unwrap();
    app.worker(Msg::MacroRecorded(key, CAPS_LOCK, recorded));
    let pauses = ControlChange::MacroPauses(CAPS_LOCK, Pauses::Recorded);
    app.worker(Msg::ChangeControl(key, pauses));
    app.effects();
    let_keys_up(&mut app);
    (app, key)
}

/// Waits until the key that was clicked to pick it is up again.
fn let_keys_up(app: &mut TestApp) {
    app.program.advance(Duration::from_millis(150));
}

/// Tells whether the line of a replay stands on the time line. The pictures in the bar have
/// lines too.
fn is_replaying(app: &TestApp) -> bool {
    let painted = app.painted();
    let mut calls = painted.calls().iter();
    let bar = app.program.theme().metrics.sidebar_width;
    calls.any(|call| matches!(call, DrawCall::Line { from, .. } if from.x > bar))
}

/// Returns where the first `label` is painted, that of the key on the drawing.
fn label_top(app: &TestApp, label: &str) -> f32 {
    let painted = app.painted();
    let mut calls = painted.calls().iter();
    let top = calls.find_map(|call| match call {
        DrawCall::Text { text, rect, .. } if &**text == label => Some(rect.y),
        _ => None,
    });
    top.expect("the key is painted")
}

/// Moves the program on until nothing moves; returns how long that took.
fn wait(app: &mut TestApp) -> Duration {
    let mut took = Duration::ZERO;
    while let Some(next) = app.program.next_picture() {
        app.program.advance(next);
        took += next;
        assert!(took < Duration::from_secs(10), "it never ends");
    }
    took
}

#[test]
fn macro_is_replayed_on_its_time_line_and_on_the_drawing() {
    let (mut app, _) = app_with_recorded(COPY);
    let strings = app.strings();
    let up = label_top(&app, "C");
    assert!(app.shows("1.00 s"));

    app.click(strings.macro_play);
    assert!(is_replaying(&app));
    app.program.advance(Duration::from_millis(500));

    assert!(label_top(&app, "C") > up);
    assert!(wait(&mut app) <= Duration::from_millis(1000));
    assert!((label_top(&app, "C") - up).abs() < 0.01);
    assert!(!is_replaying(&app));
    assert_eq!(app.effects(), [], "nothing is pressed or sent");

    app.click(strings.macro_play);
    assert!(is_replaying(&app), "it can be played again");
}

#[test]
fn macro_replay_takes_at_most_a_second_and_a_half() {
    let presses: Vec<String> = (0..200).map(|_| "43+300 43-80".to_owned()).collect();
    for steps in ["43+0 43-0", COPY, "43+0 43-10000", &presses.join(" ")] {
        let (mut app, _) = app_with_recorded(steps);

        app.click(app.strings().macro_play);

        let took = wait(&mut app);
        assert!(took >= Duration::from_millis(500), "{took:?}");
        assert!(took < Duration::from_millis(1500), "{took:?}");
    }
}

#[test]
fn macro_replay_ends_when_something_else_comes_into_view() {
    let key = app_with_macro().1;
    let change = |change| Msg::ChangeControl(key, change);
    let recorded = "once quick 41+0 41-50".parse().unwrap();
    for msg in [
        Msg::SelectTab(0),
        Msg::ShowPage(app::Page::Settings),
        super::pick_key(4),
        Msg::Keys(KeysMsg::Open(super::ActionKind::Media)),
        Msg::Keys(KeysMsg::Record),
        Msg::MacroRecorded(key, CAPS_LOCK, recorded),
        change(ControlChange::MacroPauses(
            CAPS_LOCK,
            Pauses::Fixed(FixedPause::default()),
        )),
        change(ControlChange::MacroMode(CAPS_LOCK, PlayMode::WhileHeld)),
        change(ControlChange::Key(CAPS_LOCK, None)),
        Msg::Profile(key, ProfileMsg::Add),
    ] {
        let (mut app, _) = app_with_recorded(COPY);
        app.click(app.strings().macro_play);
        assert!(is_replaying(&app));

        app.worker(msg.clone());

        assert_eq!(app.program.next_picture(), None, "{msg:?}");
        // Back where it was, it does not go on.
        app.worker(Msg::ShowPage(app::Page::Main));
        app.worker(Msg::SelectTab(1));
        app.worker(super::pick_key(CAPS_LOCK.0));
        assert!(!is_replaying(&app), "{msg:?}");
        assert_eq!(app.program.next_picture(), None, "{msg:?}");
    }
}

#[test]
fn macro_replay_ends_when_the_window_loses_the_focus() {
    let (mut app, _) = app_with_recorded(COPY);
    app.click(app.strings().macro_play);

    app.event(InputEvent::FocusLost);

    assert!(!is_replaying(&app));
    assert_eq!(app.program.next_picture(), None);
}

#[test]
fn macro_replay_ends_when_the_user_presses_a_key() {
    let (mut app, _) = app_with_recorded(COPY);
    app.click(app.strings().macro_play);

    app.event(InputEvent::Held(HeldKey::Down(ScanCode::new(0x24))));

    assert!(!is_replaying(&app));
    assert_eq!(app.program.next_picture(), None);
}

#[test]
fn macro_without_keys_cannot_be_played() {
    let (mut app, _) = app_with_macro();
    let strings = app.strings();
    let_keys_up(&mut app);
    assert!(!app.shows(strings.macro_play));

    app.worker(Msg::Keys(KeysMsg::Play));

    assert!(!is_replaying(&app));
    assert_eq!(app.program.next_picture(), None);
}

#[test]
fn macro_cannot_be_played_while_windows_shows_no_animations() {
    let (mut app, _) = app_with_recorded(COPY);
    let strings = app.strings();
    let height = app.page_height();
    let show = |app: &mut TestApp, shows| {
        app.worker(Msg::AnimationsShown(shows));
        assert_eq!(app.shows(strings.macro_play), shows);
        assert!(app.shows(strings.record));
        assert_eq!(app.page_height(), height);
    };

    show(&mut app, false);
    show(&mut app, true);
}

#[test]
fn macro_is_not_played_while_it_is_recorded() {
    let (mut app, key) = app_with_recorded(COPY);
    let strings = app.strings();
    assert!(app.shows("1.00 s"));

    app.focus(|msg| *msg == Msg::Keys(KeysMsg::Record));
    app.key(Key::Activate);

    assert!(!app.shows(strings.macro_play));
    assert!(!app.shows("1.00 s"), "the time line is empty");
    assert!(app.shows(strings.stop_recording));

    // Nor afterwards, when nothing was recorded and the old macro is there again.
    app.worker(Msg::Keys(KeysMsg::Play));
    app.worker(Msg::MacroRecorded(key, CAPS_LOCK, Macro::default()));
    assert!(app.shows(strings.macro_play));
    assert!(!is_replaying(&app));
}
