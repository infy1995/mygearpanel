//! The drawing of a keyboard, which stands beside or above the options on every tab.

use mygearpanel_app::effects::EdgeLight;
use mygearpanel_app::selection::{DrawingMsg, PartGroup};
use mygearpanel_ui::widget::MapPick;

use super::frame::{device_pages, shown_in};
use super::*;

/// Returns the drawing of the device on the page.
pub(super) fn drawing(root: &Element<Msg>) -> &Element<Msg> {
    let page = root.children().last().expect("the page");
    &page.children()[1]
}

/// Counts the drawings of a whole device that `root` paints.
fn drawings(root: &Element<Msg>, theme: &Theme) -> usize {
    let mut canvas = RecordingCanvas::new();
    root.paint(&mut canvas, theme, &Interaction::default());
    let ground = Fill::Solid(theme.colors.drawing_ground);
    let is_body = |call: &&DrawCall| matches!(call, DrawCall::FillRect { rect, fill, .. } if *fill == ground && rect.width >= 600.0);
    canvas.calls().iter().filter(is_body).count()
}

/// Returns everything that the drawing paints now.
fn painted(app: &TestApp) -> Vec<DrawCall> {
    let mut canvas = RecordingCanvas::new();
    let theme = app.program.theme();
    let drawing = drawing(app.program.root());
    assert!(drawing.rect().height > 100.0, "there is one");
    drawing.paint(&mut canvas, theme, &Interaction::default());
    canvas.calls().to_vec()
}

/// Returns the sample K100 as MyGearPanel lights it with `effect`, on its last tab, "Device".
fn on_another_tab(effect: EffectKind) -> TestApp {
    let (mut app, _) = app_with_effect(effect);
    app.click(app.strings().device);
    app.effects();
    app
}

#[test]
fn every_tab_of_a_device_with_a_layout_has_one_drawing_and_no_other_page_has_one() {
    let mut seen = [0, 0];
    for (name, model) in device_pages() {
        let expected = usize::from(model.device_views[model.selected_device].layout.is_some());
        let program = shown_in(model, WINDOW_SIZE);
        let root = program.root();

        assert_eq!(drawings(root, program.theme()), expected, "{name}");
        let has_place = drawing(root).rect().height > 0.0;
        assert_eq!(has_place, expected == 1, "{name}: where it belongs");
        seen[expected] += 1;
    }
    assert!(seen.iter().all(|&count| count > 10), "{seen:?}");
}

#[test]
fn drawing_beside_other_settings_takes_no_picks_and_is_no_stop() {
    for (state, tabs) in [
        // Not controlled: the keys and the tab "Device".
        (SampleState::Keyboard, &[1, 2][..]),
        (SampleState::KeyboardControlled, &[2]),
        (SampleState::KeyboardOneColor, &[0, 1, 2]),
        // Pairs, the battery and the tab "Device".
        (SampleState::KeyboardLight, &[2, 3, 4]),
    ] {
        for &tab in tabs {
            let mut app = app_in(WINDOW_MIN_SIZE, &devices_in(state)[0], false);
            app.worker(Msg::SelectTab(tab));
            if state == SampleState::KeyboardControlled {
                let key = app.model().device_views[0].key;
                app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
            }
            assert_eq!(app.model().selected_tab, tab, "{state:?}");
            let drawing = drawing(app.program.root());
            assert!(drawing.rect().height > 100.0, "{state:?}, tab {tab}");
            let ids = drawing.clickable_ids();
            assert_eq!(ids, [], "{state:?}, tab {tab}");
        }
    }
}

#[test]
fn lights_beside_other_settings_follow_nothing_that_the_user_types() {
    for kind in EffectKind::ALL {
        let mut app = on_another_tab(kind);
        let key = app.model().device_views[0].key;
        assert_eq!(app::lights_in_view(app.model()), None, "{kind:?}");
        let before = painted(&app);

        app.program.advance(Duration::from_millis(700));
        // Any message builds the page again.
        app.worker(Msg::LightsChanged(Some(green_lights(key, kind))));
        app.program.advance(Duration::from_secs(5));
        let caps_lock = IndicatorStates {
            caps_lock: true,
            shortcut_lock: true,
        };
        app.worker(Msg::IndicatorsChanged(key, caps_lock));

        assert_eq!(painted(&app), before, "{kind:?}");
        assert_eq!(app.program.next_picture(), None, "{kind:?}");
    }
}

#[test]
fn drawing_beside_other_settings_shows_the_effect_and_the_light_around_the_keys() {
    let plain = painted(&on_another_tab(EffectKind::Static));
    let wave = painted(&on_another_tab(EffectKind::Wave));
    assert_ne!(plain, wave);

    let mut app = on_another_tab(EffectKind::Static);
    let key = app.model().device_views[0].key;
    let edge = ControlChange::Edge(EdgeLight::Rainbow);
    app.worker(Msg::ChangeControl(key, edge));
    assert_ne!(painted(&app), plain);
    assert_eq!(app.program.next_picture(), None);
}

#[test]
fn drawing_of_a_keyboard_that_is_away_shows_its_last_lights() {
    for state in [
        SampleState::KeyboardOneColor,
        SampleState::KeyboardEffect,
        SampleState::KeyboardLightColor,
    ] {
        let mut app = app_with_wireless_keyboard(state, Language::English);
        app.click(app.strings().device);
        let before = painted(&app);
        let mut devices = app.model().device_views.clone();
        devices[0].connection = None;

        app.worker(Msg::DevicesChanged(devices));

        assert_eq!(painted(&app), before, "{state:?}");
    }
}

#[test]
fn drawing_of_a_light_that_is_off_shows_its_color_beside_other_settings() {
    let device = |light: &str| {
        let mut app = app_with_light(light);
        app.click(app.strings().device);
        painted(&app)
    };
    let on = device("on static 100 3 - ff0000");
    assert_eq!(device("off static 100 3 - ff0000"), on);
    // Of a light that is not known there is no color to show.
    assert_ne!(device("on - 100 3 - ff0000"), on);

    let mut app = TestApp::new(vec![apex_pro()]);
    let key = apex_pro().key;
    app.click(app.strings().device);
    app.worker(Msg::ApplySetting(
        key,
        Setting::Brightness(Brightness::new(0).unwrap()),
    ));
    let off = Setting::Lighting(Lighting::Onboard);
    let color = text_color(&app, "W");
    app.worker(Msg::ApplySetting(key, off));
    assert_ne!(text_color(&app, "W"), color, "that one is not known");
    assert_ne!(color, None);
}

#[test]
fn colors_have_their_switch_in_view_and_their_groups_in_one_line_in_the_smallest_window() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    for has_banner in [false, true] {
        let mut app = app_in(WINDOW_MIN_SIZE, &keyboard, true);
        app.worker(Msg::SetLanguage(Language::Polish));
        if has_banner {
            app.worker(Msg::FileProblem(FileProblem::Damaged));
        }
        assert_eq!(sends(&app, &Msg::DismissFileProblem), has_banner);
        let options = app.program.root().regions().pop().expect("the options");
        let view = options.scroll_view().expect("they scroll");
        let switch = sender(&app, &Msg::ShowLights(LightsView::Effect));
        assert!(
            switch.y >= view.y && switch.bottom() <= view.bottom(),
            "{switch:?} in {view:?}"
        );
    }
    let app = {
        let mut app = app_in(WINDOW_MIN_SIZE, &keyboard, true);
        app.worker(Msg::SetLanguage(Language::Polish));
        app
    };
    let strings = app.strings();
    let line = |name: &str| app.clickables(name)[0].1.y;
    let groups = [
        strings.group_letters,
        strings.group_arrows,
        strings.group_function_keys,
        strings.group_digits,
        strings.g_keys,
        strings.group_edge,
    ];
    for name in groups {
        assert_eq!(line(name), line("WASD"), "{name}");
    }
}

#[test]
fn colors_need_no_scrolling_in_client_areas_of_1720x960_and_2560x1400() {
    let [medium, large] = [WINDOWS[4], LARGE_WINDOW];
    assert_eq!(medium.width, 1720.0);
    let stored = keyboard_with_light("on key_colors 100 3 - rainbow");
    let controlled = devices_in(SampleState::Keyboard).remove(0);
    for (keyboard, is_controlled) in [(controlled, true), (stored, false)] {
        for window in [medium, large] {
            for language in Language::ALL {
                let mut app = app_in(window, &keyboard, is_controlled);
                app.worker(Msg::SetLanguage(language));
                let limit = |app: &TestApp| {
                    let options = app.program.root().regions().pop();
                    options.and_then(Element::scroll_limit)
                };
                assert_eq!(limit(&app), Some(0.0), "{window:?}, {language:?}");
                app.click(app.strings().theme_sunset);
                assert_eq!(limit(&app), Some(0.0), "blend, {window:?}, {language:?}");
            }
        }
    }
}

#[test]
fn text_for_what_a_color_is_moves_nothing_below_it() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    for window in WINDOWS {
        for language in Language::ALL {
            let mut app = app_in(window, &keyboard, true);
            app.worker(Msg::SetLanguage(language));
            let height = app.page_height();

            app.click("W");
            assert_eq!(app.page_height(), height, "{window:?}, {language:?}");
            let picked = app.model().selection.parts().clone();
            app.worker(Msg::ChangeControl(key, ControlChange::Paint(picked, RED)));
            app.deselect();
            assert!(app.shows(app.strings().several_colors));
            assert_eq!(app.page_height(), height, "{window:?}, {language:?}");
        }
    }
}

#[test]
fn keyboard_in_its_own_control_is_taken_over_beside_its_still_lights() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let keys_tab = 1;
    for tab in [0, keys_tab] {
        let mut app = app_in(WINDOW_MIN_SIZE, &keyboard, false);
        app.worker(Msg::SelectTab(tab));
        let place = drawing(app.program.root()).rect();
        assert_eq!(app.clickables("W"), []);

        app.scroll_and_click(app.strings().take_control);

        assert_eq!(app.model().selected_tab, tab);
        assert_eq!(drawing(app.program.root()).rect(), place, "tab {tab}");
        // The keys are picked for their colors, or the G keys for what they do.
        assert_ne!(drawing(app.program.root()).clickable_ids(), []);
    }
}

/// Tells whether something on the page sends `msg`.
fn sends(app: &TestApp, msg: &Msg) -> bool {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    ids.any(|id| root.message(id) == Some(msg))
}

#[test]
fn keyboard_without_a_known_layout_has_its_options_alone_on_every_tab() {
    for state in [
        SampleState::Keyboard,
        SampleState::KeyboardLight,
        SampleState::KeyboardOneColor,
    ] {
        let mut keyboard = devices_in(state).remove(0);
        keyboard.layout = None;
        let mut app = app_in(WINDOW_SIZE, &keyboard, false);
        for tab in 0..5 {
            app.worker(Msg::SelectTab(tab));
            let root = app.program.root();
            assert_eq!(drawings(root, app.program.theme()), 0, "{state:?}, {tab}");
            assert_eq!(drawing(root).rect().height, 0.0, "{state:?}, {tab}");
        }
    }
}

#[test]
fn groups_of_keys_keep_no_empty_line_below_them_in_the_smallest_window() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    for language in Language::ALL {
        let mut app = app_in(WINDOW_MIN_SIZE, &keyboard, true);
        app.worker(Msg::SetLanguage(language));
        let strings = app.strings();
        // The ring on the field beside the pictures needs a little more than the gap of a group.
        let spacing = app.program.theme().spacing;
        let gap = spacing.s + spacing.xs;
        let is_next = |app: &TestApp| {
            let root = app.program.root();
            let mut ids = root.clickable_ids().into_iter();
            let theme = ids.find(|&id| matches!(root.message(id), Some(Msg::Fill(_))));
            let tile = root.find(theme.expect("a theme")).unwrap().rect();
            // What is picked stands in the last line of the groups.
            let end = [strings.whole_keyboard.to_owned(), app.picked_name()];
            let painted = app.painted();
            let last = painted.calls().iter().find_map(|call| match call {
                DrawCall::Text { text, rect, .. } if end.contains(text) => Some(rect.center().y),
                _ => None,
            });
            (tile.y - last.expect("the end of the groups") - 16.0 - gap).abs() < 2.0
        };
        assert!(is_next(&app), "{language:?}");

        // Every text that says what a color is for.
        for part in 0..keyboard.layout.unwrap().parts().count() {
            for pick in [MapPick::Clear, MapPick::Part(part)] {
                app.worker(Msg::Drawing(DrawingMsg::Pick(pick)));
            }
            assert!(is_next(&app), "{language:?}, {part}");
        }
        app.scroll_and_click(strings.take_color);
        assert!(app.shows(strings.take_color_hint));
        assert!(is_next(&app), "{language:?}");
    }
}

#[test]
fn keyboard_at_brightness_0_has_its_least_light_beside_other_settings() {
    let mut app = TestApp::new(vec![apex_pro()]);
    app.click(app.strings().device);
    let mut key_at = |percent| {
        let brightness = Setting::Brightness(Brightness::new(percent).unwrap());
        app.worker(Msg::ApplySetting(apex_pro().key, brightness));
        painted(&app)
    };
    let least = key_at(1);
    assert_eq!(key_at(0), least);
    assert_ne!(key_at(2), least);
}

/// Returns where `text` is painted first.
pub(super) fn text_place(app: &TestApp, text: &str) -> Rect {
    let painted = app.painted();
    let mut calls = painted.calls().iter();
    let place = calls.find_map(|call| match call {
        DrawCall::Text {
            text: shown, rect, ..
        } if shown == text => Some(*rect),
        _ => None,
    });
    place.expect("the text is painted")
}

/// Returns where the element is that shows `name`.
pub(super) fn place_of(app: &TestApp, name: &str) -> Rect {
    let id = app.clickables(name)[0].0;
    app.program.root().find(id).unwrap().rect()
}

#[test]
fn brightness_stands_in_the_first_row_of_every_view() {
    let controlled = devices_in(SampleState::Keyboard).remove(0);
    let stored = keyboard_with_light("on key_colors 100 3 - rainbow");
    let effect = Msg::ShowLights(LightsView::Effect);
    let colors = Msg::ShowLights(LightsView::Colors);
    let indicators = Msg::ShowLights(LightsView::Indicators);
    let plain = Msg::ApplySetting(apex_pro().key, Setting::Lighting(Lighting::Onboard));
    for (keyboard, is_controlled, views, beside) in [
        (
            controlled,
            true,
            vec![colors.clone(), effect.clone(), indicators],
            None,
        ),
        (stored, false, vec![colors, effect], None),
        (apex_pro(), false, vec![plain.clone()], Some(plain)),
    ] {
        let mut app = app_in(WINDOW_MIN_SIZE, &keyboard, is_controlled);
        // Another value in each view, as the same one is sent only once.
        for (view, percent) in views.into_iter().zip([30_u8, 60, 90]) {
            if beside.is_none() {
                app.worker(view.clone());
            }
            let first_row = sender(&app, &view);
            let painted = app.painted();
            let suns = painted.calls().iter().filter(
                |call| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::BRIGHTER),
            );
            assert_eq!(suns.count(), 1, "{view:?}");
            assert!(!app.shows("Brightness (%)"), "{view:?}");
            let root = app.program.root();
            let in_row = |id: &WidgetId| {
                let rect = root.find(*id).unwrap().rect();
                (rect.center().y - first_row.center().y).abs() <= 1.0
            };
            let sliders: Vec<_> = app.sliders().into_iter().enumerate().collect();
            let row: Vec<_> = sliders.iter().filter(|(_, id)| in_row(id)).collect();
            assert_eq!(row.len(), 1, "{view:?}: {sliders:?}");
            let (index, id) = *row[0];
            assert!(root.find(id).unwrap().rect().width <= 160.0, "{view:?}");

            app.effects();
            let fraction = f32::from(percent) / 100.0;
            app.press_slider(index, fraction);
            app.release_slider(index, fraction);
            if is_controlled || beside.is_some() {
                let asked = Setting::Brightness(Brightness::new(percent).unwrap());
                assert_eq!(
                    app.effects(),
                    [Effect::ApplySetting(keyboard.key, asked)],
                    "{view:?}"
                );
            } else {
                let level = percent / 25 * 25;
                let asked = format!("on key_colors {level} 3 - rainbow");
                assert_eq!(asked_light(&mut app), Some(asked), "{view:?}");
            }
        }
    }
}

#[test]
fn group_is_marked_only_for_exactly_its_keys() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let mut app = app_in(WINDOW_SIZE, &keyboard, true);
    let colors = Theme::dark().colors;
    let fill = |app: &mut TestApp| {
        app.event(InputEvent::PointerLeft);
        app.fill_below("WASD")
    };
    assert_eq!(fill(&mut app), colors.control);

    app.click("WASD");
    assert_eq!(fill(&mut app), colors.accent);

    let wasd = app.model().selection.parts().clone();
    app.click("Q");
    assert_eq!(fill(&mut app), colors.control);

    app.click("WASD");
    assert_eq!(app.model().selection.parts(), &wasd);
    app.click("WASD");
    assert!(app.model().selection.parts().is_empty());
}

#[test]
fn another_group_replaces_the_pick() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let mut app = app_in(WINDOW_SIZE, &keyboard, true);
    app.click("WASD");
    app.click(app.strings().group_arrows);
    let picked: Vec<u8> = app
        .model()
        .selection
        .parts()
        .iter()
        .map(|part| part.0)
        .collect();
    assert_eq!(picked, [79, 80, 81, 82]);
}

#[test]
fn second_click_on_deselect_changes_nothing() {
    let controlled = devices_in(SampleState::Keyboard).remove(0);
    let stored = keyboard_with_light("on key_colors 100 3 - rainbow");
    for (keyboard, is_controlled) in [(controlled, true), (stored, false)] {
        let mut app = app_in(WINDOW_SIZE, &keyboard, is_controlled);
        app.worker(Msg::Drawing(DrawingMsg::Pick(MapPick::Part(3))));
        click_color(&mut app, RED);
        app.effects();
        let colors = app.model().preferences.control_configs();
        let button = place_of(&app, &(app.strings().parts_selected)(1)).center();

        app.click_at(button);
        app.click_at(button);

        assert!(app.model().selection.parts().is_empty());
        assert_eq!(app.effects(), [], "{is_controlled}");
        assert_eq!(app.model().preferences.control_configs(), colors);
        // The red key is an own one, and the button for that is elsewhere.
        let clear = place_of(&app, app.strings().clear_own_keys);
        assert!(!clear.contains(button), "{is_controlled}");
    }
}

#[test]
fn group_of_keys_is_picked_once_while_enter_or_space_is_held() {
    for key in [Key::Activate, Key::Space] {
        for repeats in [1, 2] {
            let mut app = app_in(
                LARGE_WINDOW,
                &devices_in(SampleState::KeyboardControlled)[0],
                true,
            );
            app.focus(|msg| *msg == Msg::Drawing(DrawingMsg::PickGroup(PartGroup::Wasd)));

            app.key(key);
            for _ in 0..repeats {
                app.event(InputEvent::KeyRepeat(key));
            }
            assert_eq!(app.model().selection.parts().len(), 4, "{repeats}");

            app.focus(|msg| *msg == Msg::Drawing(DrawingMsg::Pick(MapPick::Clear)));
            app.key(key);
            for _ in 0..repeats {
                app.event(InputEvent::KeyRepeat(key));
            }
            assert!(app.model().selection.parts().is_empty(), "{repeats}");
        }
    }
}

#[test]
fn nothing_moves_with_a_pick() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let parts = keyboard.layout.unwrap().parts().count();
    for window in WINDOWS {
        for language in Language::ALL {
            let mut app = app_in(window, &keyboard, true);
            app.worker(Msg::SetLanguage(language));
            app.worker(Msg::ChangeControl(key, ControlChange::Color(RED)));
            let strings = app.strings();
            let places = |app: &TestApp| {
                let groups = [
                    "WASD",
                    strings.group_letters,
                    strings.group_arrows,
                    strings.group_function_keys,
                    strings.group_digits,
                    strings.g_keys,
                    strings.group_edge,
                ]
                .map(|name| place_of(app, name));
                let first_row = sender(app, &Msg::ShowLights(LightsView::Effect));
                let undo = sender(app, &Msg::Drawing(DrawingMsg::UndoColor));
                let root = app.program.root();
                let mut ids = root.clickable_ids().into_iter();
                let picture = ids.find(|&id| matches!(root.message(id), Some(Msg::Fill(_))));
                let picture = root.find(picture.expect("a picture")).unwrap().rect();
                (groups, first_row, undo, picture, app.page_height())
            };
            let before = places(&app);
            let purpose = text_place(&app, strings.whole_keyboard);

            app.worker(Msg::Drawing(DrawingMsg::Pick(MapPick::Part(0))));
            assert_eq!(places(&app), before, "{window:?}, {language:?}, one");
            let button = place_of(&app, &app.picked_name());
            assert!(purpose.width < button.width, "{window:?}, {language:?}");
            let off = purpose.center().x - button.center().x;
            assert!(off.abs() <= 1.0, "{window:?}, {language:?}");

            for part in 1..parts {
                app.worker(Msg::Drawing(DrawingMsg::Pick(MapPick::Part(part))));
            }
            assert_eq!(app.model().selection.parts().len(), parts);
            assert_eq!(places(&app), before, "{window:?}, {language:?}, all");
        }
    }
}
