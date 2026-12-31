//! How a macro plays, and what is said about it.

use mygearpanel_app::app::{HelpTopic, Msg};
use mygearpanel_app::key_editor::KeysMsg;
use mygearpanel_app::macros::{Macro, PlayMode};
use mygearpanel_app::sample::{SampleState, StoredMacroState, devices_in, steps_in};
use mygearpanel_core::{PartId, PlayCount};
use mygearpanel_i18n::Language;
use mygearpanel_ui::canvas::{DrawCall, Fill};
use mygearpanel_ui::{Key, Rect};

use super::{LARGE_WINDOW, TestApp, WINDOWS, app_with_macro, click_help, explanation, sender};

const CAPS_LOCK: PartId = PartId(57);

/// Left Ctrl and C.
const COPY: &str = "a2+0 43+200 43-600 a2-200";

const fn choose(mode: PlayMode) -> Msg {
    Msg::Keys(KeysMsg::SetMode(mode))
}

/// Returns the mode that plays `count` times.
fn times(count: u8) -> PlayMode {
    PlayMode::Times(PlayCount::new(count).unwrap())
}

#[test]
fn macro_is_chosen_to_hold_its_keys_by_mouse_and_keyboard() {
    let (mut app, key) = app_with_macro();
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    let strings = app.strings();
    let recorded: Macro = format!("once quick {COPY}").parse().unwrap();
    app.worker(Msg::MacroRecorded(key, CAPS_LOCK, recorded));

    app.click(strings.macro_hold);
    let config = app.model().preferences.control_config(key);
    let expected = format!("held_down quick {COPY}");
    assert_eq!(config.macros[&CAPS_LOCK].to_string(), expected);
    // The time line shows the recording, with every key going up.
    assert!(app.shows("Ctrl · C") && app.shows("0.03 s"));

    let once = choose(PlayMode::Once);
    app.focus(|msg| *msg == once);
    app.key(Key::Activate);
    let config = app.model().preferences.control_config(key);
    assert_eq!(config.macros[&CAPS_LOCK].mode, PlayMode::Once);
}

#[test]
fn macro_modes_take_few_lines_that_never_move() {
    for language in Language::ALL {
        for size in WINDOWS {
            let (mut app, _) = app_with_macro();
            app.program.resize(size, &mut app.canvas);
            app.worker(Msg::SetLanguage(language));
            let places = |app: &TestApp| PlayMode::ALL.map(|mode| sender(app, &choose(mode)));
            let (before, height) = (places(&app), app.page_height());
            let mut lines: Vec<f32> = before.iter().map(|rect| rect.y).collect();
            lines.dedup();
            // Beside the drawing the column of the names leaves too little for two lines.
            let options = app.program.root().regions().pop().expect("the options");
            let most = if options.rect().width < 600.0 { 4 } else { 2 };
            assert!(lines.len() <= most, "{lines:?}, {language:?}, {size:?}");

            for mode in PlayMode::ALL {
                app.worker(choose(mode));
                assert_eq!(places(&app), before, "{mode:?}, {language:?}, {size:?}");
                assert_eq!(
                    app.page_height(),
                    height,
                    "{mode:?}, {language:?}, {size:?}"
                );
            }
        }
    }
}

#[test]
fn macro_plays_as_many_times_as_the_field_says() {
    let (mut app, key) = app_with_macro();
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    let strings = app.strings();
    let mode = |app: &TestApp| app.model().preferences.control_config(key).macros[&CAPS_LOCK].mode;
    app.click(strings.macro_times);
    assert_eq!(mode(&app), times(2));

    // The first field: that of the pauses is below it.
    // Keys of the drawing are labelled with one digit, so only longer numbers prove what
    // the field shows.
    for (typed, count, gone) in [
        ("33", 33, None),
        ("999", 255, Some("33")),
        ("1", 2, Some("255")),
        ("40", 40, None),
        ("0", 2, Some("40")),
        ("40", 40, None),
    ] {
        app.click_field(0);
        app.type_text(typed);
        app.key(Key::Activate);
        assert_eq!(mode(&app), times(count), "{typed}");
        assert!(count < 10 || app.shows(&count.to_string()), "{typed}");
        assert!(gone.is_none_or(|gone| !app.shows(gone)), "{typed}");
    }
    app.key(Key::Up);
    assert_eq!(mode(&app), times(41));
    app.key(Key::Down);
    assert_eq!(mode(&app), times(40));

    app.click(strings.macro_once);
    assert_eq!(mode(&app), PlayMode::Once);
    assert!(!app.shows("40"), "the field is only there for its mode");
}

#[test]
fn macro_help_tells_of_the_rules_of_games_and_moves_nothing() {
    let (mut app, _) = app_with_macro();
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    let strings = app.strings();
    let height = app.page_height();
    assert_eq!(explanation(&app), None);

    click_help(&mut app, HelpTopic::Macro);

    assert_eq!(app.model().open_help, Some(HelpTopic::Macro));
    let said = [
        strings.macro_hold_help,
        strings.macro_times_help,
        strings.macro_games_help,
    ];
    let said = said.join(" ");
    assert_eq!(explanation(&app).as_deref(), Some(&*said));
    assert_eq!(app.page_height(), height);
    app.key(Key::Escape);
    assert_eq!(app.model().open_help, None);
}

/// Each way to play is a button of its own, not a choice on a trough of its own.
#[test]
fn macro_modes_are_buttons_at_full_height_without_a_trough() {
    let (with_macro, _) = app_with_macro();
    let stored = SampleState::KeyboardStoredMacro(StoredMacroState::Saved);
    let mut with_stored = TestApp::new(devices_in(stored));
    for step in steps_in(stored) {
        with_stored.worker(step);
    }
    for mut app in [with_macro, with_stored] {
        app.program.resize(LARGE_WINDOW, &mut app.canvas);
        let colors = &app.program.theme().colors;
        let root = app.program.root();
        let places: Vec<Rect> = root
            .clickable_ids()
            .into_iter()
            .filter(|&id| matches!(root.message(id), Some(Msg::Keys(KeysMsg::SetMode(_)))))
            .map(|id| root.find(id).expect("a clickable of this tree").rect())
            .collect();
        assert!(places.len() > 1, "{places:?}");

        let canvas = app.painted();
        let fills: Vec<(Rect, Fill)> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::FillRect { rect, fill, .. } => Some((*rect, *fill)),
                _ => None,
            })
            .collect();
        for place in places {
            let faces = [colors.control, colors.accent].map(|color| (place, Fill::Solid(color)));
            assert!(faces.iter().any(|face| fills.contains(face)), "{place:?}");
            let trough = Fill::Solid(colors.control_pressed);
            let on_trough =
                |&(rect, fill): &(Rect, Fill)| fill == trough && rect.intersection(place).is_some();
            assert!(!fills.iter().any(on_trough), "{place:?}");
        }
    }
}
