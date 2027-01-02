//! A picked key and what it does are in view beside or below the drawing, and the panel ends
//! with what it shows.

use mygearpanel_app::key_actions::{key_parts, parse_action};
use mygearpanel_app::macros::PlayMode;
use mygearpanel_app::sample::StoredMacroState;
use mygearpanel_core::KeyLayer;
use mygearpanel_ui::widget::MapPick;

use super::drawing::drawing;
use super::stored_macros::{answer, app_as, asked_save, place};
use super::*;

const KEYS_TAB: usize = 1;
const G: PartId = PartId(10);

/// Every kind of work, whichever of them a keyboard has.
const KINDS: [ActionKind; 7] = [
    ActionKind::Usual,
    ActionKind::Press,
    ActionKind::Macro,
    ActionKind::Media,
    ActionKind::Mouse,
    ActionKind::Keyboard,
    ActionKind::Nothing,
];

/// Returns the keyboards whose keys can be changed on their tab, by MyGearPanel or in their own
/// memory.
fn keyboards() -> [DeviceView; 2] {
    let keyboards = [SampleState::Keyboard, SampleState::KeyboardKeys];
    keyboards.map(|state| devices_in(state).remove(0))
}

/// Starts the app on the keys of `keyboard`, which MyGearPanel controls if it can.
fn app_on_keys(keyboard: &DeviceView, language: Language, window: Size) -> TestApp {
    let mut app = app_in(window, keyboard, keyboard.control.is_some());
    app.worker(Msg::SetLanguage(language));
    app.worker(Msg::SelectTab(KEYS_TAB));
    app
}

/// Picks the key `part` on the drawing.
fn pick(app: &mut TestApp, part: PartId) {
    let layout = app.model().device_views[0].layout.unwrap();
    let index = key_parts(layout).position(|key| key.id == part);
    app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Part(index.unwrap()))));
}

fn options(app: &TestApp) -> &Element<Msg> {
    app.program.root().regions().pop().expect("the options")
}

fn scrolled(app: &TestApp) -> f32 {
    *app.program.scrolls().last().expect("the options scroll")
}

fn scroll_down(app: &mut TestApp) {
    let middle = options(app).scroll_view().expect("they scroll").center();
    app.event(InputEvent::PointerMoved(middle));
    app.event(InputEvent::Wheel { notches: -1.0 });
    assert!(scrolled(app) > 0.0, "there is something to scroll");
}

/// Returns where the tile is that gives a key its usual work back, if there is one.
fn first_tile(app: &TestApp) -> Option<Rect> {
    let root = app.program.root();
    let gives_back = |msg: &Msg| match msg {
        Msg::ChangeControl(_, ControlChange::Key(_, None)) => true,
        Msg::ChangeStoredKey(_, change) => change.wanted.is_none(),
        _ => false,
    };
    let mut ids = root.clickable_ids().into_iter();
    let tile = ids.find(|&id| root.message(id).is_some_and(gives_back))?;
    root.find(tile).map(Element::rect)
}

#[test]
fn picked_key_and_its_first_choice_are_in_view_in_the_smallest_window() {
    let plain = [KeyLayer::Plain].as_slice();
    let both = [KeyLayer::Plain, KeyLayer::WithFn].as_slice();
    for (keyboard, layers) in keyboards().iter().zip([plain, both]) {
        let layout = keyboard.layout.unwrap();
        for &layer in layers {
            let mut app = app_on_keys(keyboard, Language::Polish, WINDOW_MIN_SIZE);
            app.worker(Msg::Keys(KeysMsg::ShowLayer(layer)));
            let map = drawing(app.program.root()).clickable_ids()[0];
            app.focus_element(map);
            let mut with_tile = 0;
            for index in 0..key_parts(layout).count() {
                // Something tall is there to scroll before the next key is picked.
                pick(&mut app, G);
                app.worker(Msg::Keys(KeysMsg::Open(ActionKind::Macro)));
                scroll_down(&mut app);

                app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Part(index))));

                let part = key_parts(layout).nth(index).unwrap().id;
                let at = format!("{part:?} on {layer:?} of {}", keyboard.info.name);
                if part != G {
                    assert_eq!(scrolled(&app), 0.0, "{at}");
                }
                assert!(app.has_focus(map), "{at}");
                // The name of the key stands above it.
                if let Some(tile) = first_tile(&app).filter(|_| part != G) {
                    with_tile += 1;
                    let view = options(&app).scroll_view().unwrap();
                    assert!(tile.bottom() <= view.bottom(), "{at}: {tile:?}");
                }
            }
            assert!(with_tile > 80, "{with_tile}");
        }
    }
}

#[test]
fn same_work_reads_the_same_on_both_keyboards() {
    for keyboard in keyboards() {
        for language in Language::ALL {
            let mut app = app_on_keys(&keyboard, language, LARGE_WINDOW);
            let strings = app.strings();
            pick(&mut app, G);
            let media = [
                strings.volume_down,
                strings.volume_up,
                strings.part_mute,
                strings.previous_track,
                strings.play_pause,
                strings.next_track,
                strings.part_calculator,
            ];
            let light = [strings.function_dimmer, strings.function_brighter];
            for (kind, names) in [
                (strings.key_media, &media[..]),
                (strings.key_keyboard, &light[..]),
            ] {
                app.click(kind);
                let texts = app.texts();
                let mut rows = texts.windows(names.len());
                assert!(rows.any(|row| row == names), "{names:?} in {texts:?}");
                for name in names {
                    app.click(name);
                    assert!(app.says("G", name), "{name}: {:?}", app.texts());
                }
            }

            app.click(strings.key_or_shortcut);
            pick(&mut app, PartId(76));
            assert!(app.says("G", "Delete"), "{:?}", app.texts());
        }
    }
}

#[test]
fn another_layer_begins_at_the_top_and_keeps_the_focus_on_its_choice() {
    let [_, keyboard] = keyboards();
    let mut app = app_on_keys(&keyboard, Language::Polish, WINDOW_MIN_SIZE);
    for layer in [KeyLayer::WithFn, KeyLayer::Plain] {
        pick(&mut app, G);
        app.worker(Msg::Keys(KeysMsg::Open(ActionKind::Macro)));
        let choice = Msg::Keys(KeysMsg::ShowLayer(layer));
        app.focus(|msg| *msg == choice);

        app.key(Key::Activate);

        assert_eq!(scrolled(&app), 0.0, "{layer:?}");
        let root = app.program.root();
        let mut ids = root.clickable_ids().into_iter();
        let choice = ids.find(|&id| root.message(id) == Some(&choice)).unwrap();
        assert!(app.has_focus(choice), "{layer:?}");
    }
}

#[test]
fn second_click_on_the_picked_key_drops_it_and_writes_nothing() {
    for keyboard in keyboards() {
        let mut app = app_on_keys(&keyboard, Language::English, LARGE_WINDOW);
        let before = app.texts();
        let preferences = app.model().preferences.clone();
        app.effects();

        pick(&mut app, PartId(4));
        assert_ne!(app.texts(), before);
        pick(&mut app, PartId(4));

        assert_eq!(app.texts(), before);
        let editor = &app.model().key_editor;
        assert!(editor.part().is_none() && editor.cursor().is_some());
        assert_eq!(app.effects(), []);
        assert_eq!(app.model().preferences, preferences);
    }
}

#[test]
fn choices_for_the_same_key_keep_the_offset() {
    let (mut app, _) = app_with_macro();
    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
    scroll_down(&mut app);
    let before = scrolled(&app);

    for msg in [
        KeysMsg::SetMode(PlayMode::WhileHeld),
        KeysMsg::Record,
        KeysMsg::StopRecording,
    ] {
        app.worker(Msg::Keys(msg.clone()));
        assert_eq!(scrolled(&app), before, "{msg:?}");
    }
}

#[test]
fn stored_macro_scrolled_to_its_end_does_not_move() {
    for language in Language::ALL {
        for window in WINDOWS {
            let mut app = app_as(StoredMacroState::Saved, language, window);
            let middle = options(&app).scroll_view().expect("options").center();
            app.event(InputEvent::PointerMoved(middle));
            app.event(InputEvent::Wheel { notches: -100.0 });
            let before = (scrolled(&app), app.page_height());

            for msg in [
                KeysMsg::Record,
                KeysMsg::StopRecording,
                KeysMsg::SetMode(PlayMode::UntilPressed),
                KeysMsg::SetMode(PlayMode::Once),
            ] {
                app.worker(Msg::Keys(msg.clone()));
                let now = (scrolled(&app), app.page_height());
                assert_eq!(now, before, "{msg:?}, {language:?}, {window:?}");
            }

            // A change that is saved.
            app.worker(Msg::Keys(KeysMsg::SetMode(PlayMode::UntilPressed)));
            app.worker(Msg::Keys(KeysMsg::SaveMacro));
            let save = asked_save(&mut app);
            assert_eq!(
                (scrolled(&app), app.page_height()),
                before,
                "while it is saved"
            );
            answer(&mut app, Some(&save));
            assert!(app.shows(app.strings().macro_is_saved));
            assert_eq!((scrolled(&app), app.page_height()), before, "saved");
        }
    }
}

#[test]
fn hint_to_choose_a_key_is_in_view_wherever_the_options_are_scrolled() {
    for keyboard in keyboards() {
        for language in Language::ALL {
            for window in WINDOWS {
                for notches in [0.0, -100.0] {
                    let mut app = app_on_keys(&keyboard, language, window);
                    pick(&mut app, G);
                    app.worker(Msg::Keys(KeysMsg::Open(ActionKind::Press)));
                    let view = options(&app).scroll_view().expect("options");
                    app.event(InputEvent::PointerMoved(view.center()));
                    app.event(InputEvent::Wheel { notches });

                    app.worker(Msg::Keys(KeysMsg::Choose(true)));

                    let hint = place(&app, app.strings().choose_key_hint);
                    let cancel = sender(&app, &Msg::Keys(KeysMsg::Choose(false)));
                    let at = format!("{}, {language:?}, {window:?}", keyboard.info.name);
                    for line in [hint, cancel] {
                        let is_in_view = line.y >= view.y && line.bottom() <= view.bottom();
                        assert!(is_in_view, "{line:?} in {view:?}, {at}, {notches}");
                    }
                    let middle = hint.center().y - cancel.center().y;
                    assert!(middle.abs() < 0.01, "in one line, {at}");
                }
            }
        }
    }
}

#[test]
fn choosing_another_key_keeps_the_focus_and_adds_one_line() {
    let caps_lock = PartId(57);
    for keyboard in keyboards() {
        for language in Language::ALL {
            for window in WINDOWS {
                let mut app = app_on_keys(&keyboard, language, window);
                if keyboard.control.is_some() {
                    let press = Some(parse_action("key:ctrl+2e").unwrap());
                    app.worker(Msg::ChangeControl(
                        keyboard.key,
                        ControlChange::Key(caps_lock, press),
                    ));
                }
                pick(&mut app, caps_lock);
                let at = format!("{}, {language:?}, {window:?}", keyboard.info.name);
                let start = Msg::Keys(KeysMsg::Choose(true));
                let cancel = Msg::Keys(KeysMsg::Choose(false));
                // The tile of this kind of work, before them, starts it too.
                let button = |app: &TestApp, msg: &Msg| {
                    let root = app.program.root();
                    let ids = root.clickable_ids().into_iter();
                    ids.rev().find(|&id| root.message(id) == Some(msg)).unwrap()
                };
                let height = app.page_height();
                app.focus_element(button(&app, &start));

                app.key(Key::Activate);
                assert!(app.has_focus(button(&app, &cancel)), "{at}");
                // The line and the gap after it. Measured here the text may need a second
                // line, which it does not on the screen (`text.rs` of `mygearpanel-win`).
                let added = app.page_height() - height;
                assert!((44.0..=47.0).contains(&added), "{added}, {at}");

                app.key(Key::Activate);
                assert!(app.has_focus(button(&app, &start)), "{at}");
                assert_eq!(app.page_height(), height, "{at}");
            }
        }
    }
}

#[test]
fn hint_to_pick_a_bar_stands_right_below_the_time_line() {
    for window in WINDOWS {
        let window = Size::new(window.width, 1400.0);
        let app = app_as(StoredMacroState::Saved, Language::Polish, window);
        let strings = app.strings();
        let hint = place(&app, strings.macro_pick_hint);
        let playback = place(&app, strings.macro_playback);
        // In the middle of the kept room it would be 22.5.
        assert!(playback.y - hint.bottom() > 25.0, "{hint:?}, {playback:?}");
    }
}

#[test]
fn tiles_stand_still_and_the_panel_is_as_high_as_what_it_shows() {
    for keyboard in keyboards() {
        for language in Language::ALL {
            for window in WINDOWS {
                let mut app = app_on_keys(&keyboard, language, window);
                let at = format!("{} in {language:?}, {window:?}", keyboard.info.name);
                let nothing_picked = app.page_height();
                pick(&mut app, G);
                let mut tile = None;
                let heights = KINDS.map(|kind| {
                    app.worker(Msg::Keys(KeysMsg::Open(kind)));
                    let first = first_tile(&app);
                    assert_eq!(*tile.get_or_insert(first), first, "{kind:?}, {at}");
                    app.page_height()
                });

                // The usual work has no options.
                assert!(nothing_picked < heights[0], "{at}");
                for (kind, height) in KINDS.into_iter().zip(heights).skip(1) {
                    let is_there = kind != ActionKind::Mouse || keyboard.control.is_none();
                    if is_there && kind != ActionKind::Nothing {
                        assert!(height > heights[0], "{kind:?}, {at}");
                    }
                }
                assert_eq!(heights[6], heights[0], "{at}");
            }
        }
    }
}

#[test]
fn hint_stands_right_below_the_top_of_the_panel() {
    let [controlled, stored] = keyboards();
    let mut not_read = stored.clone();
    not_read.stored_keys.clear();
    for window in WINDOWS {
        let hint = |keyboard: &DeviceView, text: fn(&Strings) -> &'static str| {
            let app = app_on_keys(keyboard, Language::Polish, window);
            let at = place(&app, text(app.strings()));
            at.y - options(&app).scroll_view().unwrap().y
        };
        // Below the choice of the layer where there is one.
        assert!(hint(&controlled, |it| it.pick_a_key) < 40.0, "{window:?}");
        assert!(
            hint(&stored, |it| it.pick_a_stored_key) < 100.0,
            "{window:?}"
        );
        assert!(
            hint(&not_read, |it| it.stored_keys_not_read_open_again) < 100.0,
            "{window:?}"
        );
    }
}

#[test]
fn keys_that_cannot_be_picked_say_so_in_the_place_of_the_hint() {
    type Hint = fn(&Strings) -> &'static str;
    let [mut controlled, stored] = keyboards();
    // With one the head says that it is away, and no notice above the groups.
    controlled.capabilities.battery = true;
    let cases: [(_, _, Hint); 3] = [
        (&controlled, None, |it| it.pick_a_key),
        (&stored, Some(KeyLayer::Plain), |it| it.pick_a_stored_key),
        (&stored, Some(KeyLayer::WithFn), |it| it.pick_a_shortcut),
    ];
    for (language, window) in Language::ALL
        .into_iter()
        .flat_map(|language| WINDOWS.map(|window| (language, window)))
    {
        for (keyboard, layer, hint) in cases {
            let at = format!("{language:?}, {layer:?}, {window:?}");
            let mut app = app_on_keys(keyboard, language, window);
            if let Some(layer) = layer {
                app.worker(Msg::Keys(KeysMsg::ShowLayer(layer)));
            }
            let strings = app.strings();
            let before = (place(&app, hint(strings)), app.page_height());
            assert!(!app.shows(strings.keys_cannot_change), "{at}");

            let away = DeviceView {
                connection: None,
                ..keyboard.clone()
            };
            app.worker(Msg::DevicesChanged(vec![away]));

            assert!(!app.shows(hint(strings)), "{at}");
            let now = place(&app, strings.keys_cannot_change);
            // That one stands beside a title, which the wide letters of the test canvas push
            // into two lines.
            if layer == Some(KeyLayer::WithFn) {
                continue;
            }
            assert_eq!((now.y, now.height), (before.0.y, before.0.height), "{at}");
            assert_eq!(app.page_height(), before.1, "{at}");
        }
    }
}

/// Checks that every control in the options lies inside the panel.
#[track_caller]
fn assert_inside(app: &TestApp, what: &str) {
    let panel = options(app);
    let side = app.program.theme().spacing.xl;
    let inside = panel.rect().inset(side - 0.01, 0.0);
    for id in panel.clickable_ids() {
        let rect = panel.find(id).unwrap().rect();
        let is_inside = rect.x >= inside.x && rect.right() <= inside.right();
        assert!(is_inside, "{what}: {rect:?} in {inside:?}");
    }
}

#[test]
fn no_control_reaches_out_of_the_narrowest_panel() {
    let window = WINDOWS[2];
    assert_eq!(window.width, 1280.0);
    for language in Language::ALL {
        for keyboard in keyboards() {
            for layer in [KeyLayer::Plain, KeyLayer::WithFn] {
                let mut app = app_on_keys(&keyboard, language, window);
                app.worker(Msg::Keys(KeysMsg::ShowLayer(layer)));
                let inside = options(&app).rect().width - 2.0 * app.program.theme().spacing.xl;
                assert_eq!(inside, 452.0);
                for index in 0..key_parts(keyboard.layout.unwrap()).count() {
                    app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Part(index))));
                    let what = format!("{language:?}, {layer:?}, part {index}");
                    assert_inside(&app, &what);
                    app.worker(Msg::Keys(KeysMsg::ShowPressing(true)));
                    for kind in KINDS {
                        app.worker(Msg::Keys(KeysMsg::Open(kind)));
                        assert_inside(&app, &format!("{what}, {kind:?}"));
                    }
                }
            }
        }
        for state in SampleState::ALL {
            if !state.name().contains("macro") {
                continue;
            }
            let mut app = app_on_keys(&devices_in(state)[0], language, window);
            for step in steps_in(state) {
                app.worker(step);
            }
            assert_inside(&app, &format!("{language:?}, {}", state.name()));
        }
    }
}

#[test]
fn macro_rows_have_a_narrow_column_of_names() {
    let (mut app, _) = app_with_macro();
    for window in WINDOWS {
        app.program.resize(window, &mut app.canvas);
        let strings = app.strings();
        let name = place(&app, strings.macro_pauses);
        let first = Msg::Keys(KeysMsg::SetPauses(Pauses::Recorded));
        let control = sender(&app, &first);
        assert!(control.x - name.x < 96.0 + 12.0 + 4.0, "{window:?}");
        assert!(control.y < name.bottom(), "{window:?}: beside the name");
    }
}
