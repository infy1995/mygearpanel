//! The levels of the DPI of a mouse on the tab "Sensor", and the buttons that add and remove
//! one.

use mygearpanel_app::app::LevelChange;

use super::*;

fn level_msg(change: LevelChange) -> Msg {
    Msg::DpiLevel(mouse().key, change)
}

/// Returns where the squares that add and remove a level are.
fn squares(app: &TestApp) -> [Point; 2] {
    [Glyph::ADD, Glyph::DELETE].map(|glyph| app.icon(glyph))
}

/// Returns the text of the hint at `at`.
fn hint_at(app: &mut TestApp, at: Point) -> Vec<String> {
    app.event(InputEvent::PointerMoved(at));
    app.program.open_hint(&mut app.canvas);
    let hint = app.program.root().open_popup().expect("a hint");
    let mut canvas = RecordingCanvas::new();
    hint.paint(&mut canvas, app.program.theme(), &Interaction::default());
    canvas.texts().into_iter().map(Into::into).collect()
}

#[test]
fn levels_are_chosen_added_changed_removed_and_taken_back() {
    let mut app = app_with_mouse();
    assert_eq!(app.effects(), [], "nothing is sent before a change");

    app.click("800");
    assert_eq!(app.effects(), [sends_levels("400 [800] 1600 3200")]);
    let [add, remove] = squares(&app);
    app.click_at(add);
    assert_eq!(app.effects(), [sends_levels("400 800 [1200] 1600 3200")]);
    app.press_slider(0, 1.0);
    app.release_slider(0, 1.0);
    let highest = "400 800 1600 3200 [44000]";
    assert_eq!(app.effects(), [sends_levels(highest)]);
    app.click_at(remove);
    assert_eq!(app.effects(), [sends_levels("400 800 1600 [3200]")]);

    // Only the last change, so the level of 44000 comes back.
    app.click_undo();
    assert_eq!(app.effects(), [sends_levels(highest)]);
}

#[test]
fn add_says_why_it_is_off_and_remove_names_its_level() {
    let mut app = TestApp::new(devices_in(SampleState::MouseLevels));
    let strings = app.strings();
    let [add, remove] = squares(&app);

    assert!(!app.can_send(&level_msg(LevelChange::Add)));
    assert_eq!(hint_at(&mut app, add), [strings.levels_full]);
    let page = app.program.describe();
    let mut names = page.nodes.iter().map(|it| &*it.telling.name);
    assert!(names.any(|it| it.ends_with(", X 20000, Y 32000")));
    let level = "Remove level X 20000, Y 32000";
    assert_eq!(hint_at(&mut app, remove), [level]);

    app.click_at(remove);
    assert_eq!(hint_at(&mut app, add), [strings.add_level]);
}

#[test]
fn squares_stay_at_the_right_end_of_the_first_line() {
    for window in WINDOWS {
        for language in Language::ALL {
            let places = |device: &DeviceView, lowest: &str| {
                let mut app = app_in(window, device, false);
                app.worker(Msg::SetLanguage(language));
                let (_, first) = app.clickables(lowest)[0];
                let squares = squares(&app);
                let is_beside = squares.iter().all(|it| (it.y - first.y).abs() < 1.0);
                assert!(is_beside, "{language:?}, {window:?}");
                squares
            };
            let usual = places(&mouse(), "400");
            let wide = places(&devices_in(SampleState::MouseLevels)[0], "12000");

            assert_eq!(usual, wide, "{language:?}, {window:?}");
        }
    }
}

#[test]
fn held_key_adds_one_level_and_the_bin_leaves_the_focus_near() {
    let mut app = app_with_mouse();
    app.focus(|msg| *msg == level_msg(LevelChange::Add));
    app.key(Key::Space);
    app.event(InputEvent::KeyRepeat(Key::Space));
    assert_eq!(app.effects(), [sends_levels("400 800 1600 [2400] 3200")]);

    app.focus(|msg| *msg == level_msg(LevelChange::Remove));
    for _ in 0..4 {
        app.key(Key::Space);
    }
    assert_eq!(app.effects().len(), 4);
    assert!(!app.can_send(&level_msg(LevelChange::Remove)));
    // The last level is left, and "Add level" has the focus.
    app.event(InputEvent::KeyRepeat(Key::Space));
    assert_eq!(app.effects(), []);
    app.key(Key::Space);
    assert_eq!(app.effects(), [sends_levels("3200 [6400]")]);
}
