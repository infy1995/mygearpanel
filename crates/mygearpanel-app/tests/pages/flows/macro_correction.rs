//! The pauses of a macro and the corrections on its time line.

use mygearpanel_app::app::{self, Msg};
use mygearpanel_app::control::ControlChange;
use mygearpanel_app::key_editor::KeysMsg;
use mygearpanel_app::macros::{Pauses, PlayMode, PressChange};
use mygearpanel_app::profiles::ProfileMsg;
use mygearpanel_app::settings_store::DeviceKey;
use mygearpanel_core::PartId;
use mygearpanel_ui::canvas::DrawCall;
use mygearpanel_ui::{InputEvent, Key, Point, Rect};

use super::{LARGE_WINDOW, TestApp, app_with_macro};

const CAPS_LOCK: PartId = PartId(57);

/// Left Ctrl and C, a second long.
const COPY: &str = "a2+0 43+200 43-600 a2-200";

/// Three keys one after another, each held as long as the pause between them.
const THREE_KEYS: &str = "41+0 41-100 42+100 42-100 43+100 43-100";

/// As [`THREE_KEYS`] with the same key each time, so all bars are in one row.
const ONE_KEY: &str = "41+0 41-100 41+100 41-100 41+100 41-100";

fn app_with_copy() -> (TestApp, DeviceKey) {
    app_with(COPY)
}

/// Returns the app of [`app_with_macro`] with `steps` recorded, their pauses kept.
fn app_with(steps: &str) -> (TestApp, DeviceKey) {
    let (mut app, key) = app_with_macro();
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    let recorded = format!("once quick {steps}").parse().unwrap();
    app.worker(Msg::MacroRecorded(key, CAPS_LOCK, recorded));
    app.click(app.strings().macro_pauses_recorded);
    app.effects();
    (app, key)
}

/// Returns the macro as `app.ini` keeps it.
fn text(app: &TestApp, key: DeviceKey) -> String {
    let config = app.model().preferences.control_config(key);
    config.macros[&CAPS_LOCK].to_string()
}

/// Returns the bars of the time line, in the order the keys go down.
fn bars(app: &TestApp) -> Vec<Rect> {
    let painted = app.painted();
    // The rows of the time come first, all of one width.
    let rects = painted.calls().iter().filter_map(|call| match call {
        DrawCall::FillRect { rect, .. } => Some(*rect),
        _ => None,
    });
    let rects: Vec<Rect> = rects.collect();
    let is_row = |five: &[Rect]| {
        five.iter()
            .all(|row| (row.x, row.width) == (five[0].x, five[0].width))
    };
    let last = rects
        .windows(5)
        .position(|five| is_row(five) && five[0].height < 30.0);
    let first = last.expect("the time line is there");
    let (rows, after) = rects[first..].split_at(5);
    let is_bar = |rect: &&Rect| {
        rows.iter()
            .any(|row| (row.y, row.height) == (rect.y, rect.height))
    };
    let mut bars: Vec<Rect> = after.iter().take_while(is_bar).copied().collect();
    // The picked one is painted last.
    bars.sort_by(|one, other| one.x.total_cmp(&other.x));
    bars
}

fn pick(app: &mut TestApp, press: usize) {
    let at = bars(app)[press].center();
    app.click_at(at);
}

#[test]
fn hint_under_the_time_line_stays_when_the_keyboard_is_gone() {
    let (mut app, _) = app_with_copy();
    let mut views = app.model().device_views.clone();
    views[0].connection = None;

    app.worker(Msg::DevicesChanged(views));

    assert!(app.shows(app.strings().macro_pick_hint));
}

#[test]
fn macro_press_is_picked_and_let_go_with_a_click() {
    let (mut app, _) = app_with_copy();
    let strings = app.strings();
    assert!(app.shows(strings.macro_pick_hint));
    assert!(!app.shows(strings.macro_remove));

    pick(&mut app, 1);
    assert_eq!(app.model().key_editor.press(), Some(1));
    for shown in [strings.macro_held, strings.macro_pause_after, "600", "200"] {
        assert!(app.shows(shown), "{shown}");
    }
    assert!(!app.shows(strings.macro_pick_hint));
    pick(&mut app, 1);
    assert_eq!(app.model().key_editor.press(), None);

    // Ctrl is the last one to go up: nothing comes after it.
    let ctrl = bars(&app)[0];
    app.click_at(Point::new(ctrl.x + 5.0, ctrl.center().y));
    assert!(app.shows("1000") && !app.shows(strings.macro_pause_after));
    // The third row is empty.
    app.click_at(Point::new(ctrl.x + 5.0, ctrl.center().y + 44.0));
    assert_eq!(app.model().key_editor.press(), None);
    assert_eq!(app.effects(), [], "picking changes nothing");
}

#[test]
fn macro_press_gets_other_times_and_is_removed() {
    let (mut app, key) = app_with_copy();
    let strings = app.strings();
    pick(&mut app, 1);

    app.click_field(0);
    app.type_text("50");
    app.key(Key::Activate);
    assert_eq!(text(&app, key), "once recorded a2+0 43+200 43-50 a2-200");
    assert_eq!(app.model().key_editor.press(), Some(1), "it stays picked");
    app.click_field(1);
    app.key(Key::Up);
    assert_eq!(text(&app, key), "once recorded a2+0 43+200 43-50 a2-210");
    app.type_text("99999");
    app.key(Key::Activate);
    assert!(app.shows("10000"));
    assert_eq!(app.effects().len(), 3);

    app.click(strings.macro_remove);
    assert_eq!(text(&app, key), "once recorded a2+0 a2-10000");
    assert_eq!(app.model().key_editor.press(), Some(0), "the last one left");
    app.click(strings.macro_remove);

    assert_eq!(text(&app, key), "once recorded");
    assert!(app.shows(strings.macro_is_empty));
    assert!(!app.shows(strings.macro_play) && !app.shows(strings.macro_pick_hint));
}

#[test]
fn macro_press_clicked_while_a_time_is_typed_is_the_one_seen_under_the_mouse() {
    for steps in [THREE_KEYS, ONE_KEY] {
        let (mut app, key) = app_with(steps);
        pick(&mut app, 0);
        app.click_field(0);
        app.type_text("1000");
        assert_eq!(bars(&app).len(), 3);

        // The number makes the macro longer, so the bar is elsewhere afterwards.
        pick(&mut app, 1);

        let expected = steps.replacen("-100", "-1000", 1);
        assert_eq!(text(&app, key), format!("once recorded {expected}"));
        assert_eq!(app.model().key_editor.press(), Some(1), "{steps}");
        // The next click counts for the bars as they are now.
        pick(&mut app, 2);
        assert_eq!(app.model().key_editor.press(), Some(2), "{steps}");
    }
}

#[test]
fn macro_press_is_removed_while_a_time_is_typed() {
    let (mut app, key) = app_with_copy();
    let strings = app.strings();
    pick(&mut app, 1);
    app.click_field(0);
    app.type_text("50");

    app.click(strings.macro_remove);

    // The number counted first, and Ctrl is held through all that is left.
    assert_eq!(text(&app, key), "once recorded a2+0 a2-450");
    assert_eq!(app.model().key_editor.press(), Some(0));
    assert!(app.shows("450"));
}

#[test]
fn macro_press_is_corrected_with_the_keyboard() {
    let (mut app, key) = app_with_copy();
    let root = app.program.root();
    let mut line = root
        .clickable_ids()
        .into_iter()
        .filter(|&id| root.is_pickable(id));
    let line = line.next_back().expect("the time line can be picked on");
    app.focus_element(line);

    app.key(Key::Right);
    app.key(Key::Right);
    assert_eq!(app.model().key_editor.press(), Some(1));
    // To "Held for".
    app.key(Key::Tab);
    app.key(Key::Down);

    assert_eq!(text(&app, key), "once recorded a2+0 43+200 43-590 a2-200");
}

#[test]
fn macro_presses_are_removed_one_after_another_with_the_keyboard_only() {
    for pauses in [Pauses::Recorded, Pauses::default()] {
        let (mut app, key) = app_with(THREE_KEYS);
        app.worker(Msg::Keys(KeysMsg::SetPauses(pauses)));
        app.worker(Msg::Keys(KeysMsg::PickPress(Some(1))));
        let remove = Msg::Keys(KeysMsg::ChangePress(PressChange::Remove));
        app.focus(|msg| *msg == remove);

        app.key(Key::Activate);
        assert_eq!(app.model().key_editor.press(), Some(1), "that of C");
        assert_eq!(
            text(&app, key),
            format!("once {pauses} 41+0 41-100 43+100 43-100")
        );
        app.key(Key::Activate);
        assert_eq!(app.model().key_editor.press(), Some(0), "that of A");
        assert_eq!(text(&app, key), format!("once {pauses} 41+0 41-100"));
        app.key(Key::Activate);
        assert_eq!(app.model().key_editor.press(), None);
        assert_eq!(text(&app, key), format!("once {pauses}"));

        // Nothing is left to remove, so the focus is on "Record".
        app.effects();
        app.event(InputEvent::KeyRepeat(Key::Activate));
        assert_eq!(app.effects(), [], "Enter is still held");
        app.key(Key::Activate);
        assert_eq!(app.effects(), [app::Effect::StartRecording(key, CAPS_LOCK)]);
    }
}

#[test]
fn macro_pauses_are_fixed_and_the_recorded_ones_come_back() {
    let (mut app, key) = app_with_copy();
    let strings = app.strings();
    pick(&mut app, 1);

    app.click(strings.macro_pauses_fixed);
    assert_eq!(text(&app, key), format!("once quick {COPY}"));
    assert!(app.shows(strings.macro_remove));
    assert!(!app.shows(strings.macro_held) && !app.shows(strings.macro_pause_after));
    // The only field is that of the pauses.
    app.click_field(0);
    app.type_text("25");
    // A click elsewhere uses the number too.
    app.click(strings.macro_while_held);
    assert_eq!(text(&app, key), format!("while_held fixed:25 {COPY}"));
    app.click_field(0);
    app.type_text("3");
    app.key(Key::Activate);
    assert_eq!(text(&app, key), format!("while_held quick {COPY}"));

    app.click(strings.macro_pauses_recorded);

    assert_eq!(text(&app, key), format!("while_held recorded {COPY}"));
    assert!(app.shows(strings.macro_held));
}

#[test]
fn macro_press_is_let_go_when_something_else_takes_its_place() {
    let key = app_with_macro().1;
    let recorded = || format!("once quick {COPY}").parse().unwrap();
    for msg in [
        Msg::SelectTab(0),
        super::pick_key(4),
        Msg::Keys(KeysMsg::Open(super::ActionKind::Media)),
        Msg::Keys(KeysMsg::Record),
        Msg::MacroRecorded(key, CAPS_LOCK, recorded()),
        Msg::ChangeControl(key, ControlChange::Key(CAPS_LOCK, None)),
        Msg::Profile(key, ProfileMsg::Add),
    ] {
        let (mut app, _) = app_with_copy();
        pick(&mut app, 1);
        assert_eq!(app.model().key_editor.press(), Some(1));

        app.worker(msg.clone());

        assert_eq!(app.model().key_editor.press(), None, "{msg:?}");
    }
}

#[test]
fn macro_is_not_corrected_while_it_is_recorded() {
    let (mut app, key) = app_with_copy();
    app.worker(Msg::Keys(KeysMsg::Record));
    app.effects();

    for msg in [
        KeysMsg::PickPress(Some(0)),
        KeysMsg::ChangePress(mygearpanel_app::macros::PressChange::Remove),
        KeysMsg::SetPauses(Pauses::default()),
        KeysMsg::SetMode(PlayMode::HeldDown),
    ] {
        app.worker(Msg::Keys(msg));
    }

    assert_eq!(app.effects(), []);
    assert_eq!(text(&app, key), format!("once recorded {COPY}"));
    assert_eq!(app.model().key_editor.press(), None);
    assert_eq!(app.model().page, app::Page::Main);
}
