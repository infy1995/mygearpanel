//! How a macro plays, and what is said about it.

use mygearpanel_app::app::{HelpTopic, Msg};
use mygearpanel_app::control::ControlChange;
use mygearpanel_app::macros::{Macro, PlayMode};
use mygearpanel_core::PartId;
use mygearpanel_i18n::Language;
use mygearpanel_ui::Key;

use super::{LARGE_WINDOW, TestApp, WINDOWS, app_with_macro, click_help, explanation, sender};

const CAPS_LOCK: PartId = PartId(57);

/// Left Ctrl and C.
const COPY: &str = "a2+0 43+200 43-600 a2-200";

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

    let once = Msg::ChangeControl(key, ControlChange::MacroMode(CAPS_LOCK, PlayMode::Once));
    app.focus(|msg| *msg == once);
    app.key(Key::Activate);
    let config = app.model().preferences.control_config(key);
    assert_eq!(config.macros[&CAPS_LOCK].mode, PlayMode::Once);
}

#[test]
fn macro_modes_take_at_most_two_lines_that_never_move() {
    for language in Language::ALL {
        for size in WINDOWS {
            let (mut app, key) = app_with_macro();
            app.program.resize(size, &mut app.canvas);
            app.worker(Msg::SetLanguage(language));
            let change = |mode| Msg::ChangeControl(key, ControlChange::MacroMode(CAPS_LOCK, mode));
            let places = |app: &TestApp| PlayMode::ALL.map(|mode| sender(app, &change(mode)));
            let (before, height) = (places(&app), app.page_height());
            let mut lines: Vec<f32> = before.iter().map(|rect| rect.y).collect();
            lines.dedup();
            assert!(lines.len() <= 2, "{lines:?}, {language:?}, {size:?}");

            for mode in PlayMode::ALL {
                app.worker(change(mode));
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
fn macro_help_tells_of_the_rules_of_games_and_moves_nothing() {
    let (mut app, _) = app_with_macro();
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    let strings = app.strings();
    let height = app.page_height();
    assert_eq!(explanation(&app), None);

    click_help(&mut app, HelpTopic::Macro);

    assert_eq!(app.model().open_help, Some(HelpTopic::Macro));
    let said = strings.macro_help.replace('\n', " ");
    assert_eq!(explanation(&app).as_deref(), Some(&*said));
    assert_eq!(app.page_height(), height);
    app.key(Key::Escape);
    assert_eq!(app.model().open_help, None);
}
