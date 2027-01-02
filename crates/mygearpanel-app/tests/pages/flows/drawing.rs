//! The drawing of a device, which stands beside or above the options on every tab.

use mygearpanel_app::effects::EdgeLight;
use mygearpanel_app::selection::{DrawingMsg, PartGroup};
use mygearpanel_core::{DeviceKind, HeadsetSettingKind, ScrollGuard};
use mygearpanel_ui::widget::MapPick;
use mygearpanel_ui::{Cursor, Step};

use super::frame::{device_pages, pages_without_a_drawing, shown_in};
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
fn every_tab_of_a_device_but_an_unknown_keyboard_has_one_drawing_and_no_other_page_has_one() {
    let mut seen = [0, 0];
    for (name, model) in device_pages().chain(pages_without_a_drawing()) {
        let view = &model.device_views[model.selected_device];
        let has_layout = view.layout.is_some();
        let is_drawn = has_layout || view.info.kind != DeviceKind::Keyboard;
        let program = shown_in(model, WINDOW_SIZE);
        let root = program.root();

        assert_eq!(
            drawings(root, program.theme()),
            usize::from(has_layout),
            "{name}"
        );
        let has_place = drawing(root).rect().height > 0.0;
        assert_eq!(has_place, is_drawn, "{name}: where it belongs");
        seen[usize::from(has_place)] += 1;
    }
    assert!(seen.iter().all(|&count| count > 10), "{seen:?}");
}

#[test]
fn drawing_beside_other_settings_takes_no_picks_and_is_no_stop() {
    for (state, tabs) in [
        // Not controlled: the keys and the tab "Device".
        (SampleState::Keyboard, &[1, 2][..]),
        (SampleState::KeyboardControlled, &[2]),
        (SampleState::KeyboardOneColor, &[0, 1, 2, 3]),
        // Pairs, the battery and the tab "Device".
        (SampleState::KeyboardLight, &[2, 3, 4]),
    ] {
        for &tab in tabs {
            let mut app = app_in(WINDOW_MIN_SIZE, &devices_in(state)[0], false);
            app.worker(Msg::SelectTab(tab));
            if state == SampleState::KeyboardControlled {
                let key = app.model().device_views[0].key;
                app.worker(Msg::ChangeControl(key, ControlChange::Source(Source::App)));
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

        app.scroll_and_click(app.strings().control_from_app);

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

/// Returns the texts on the drawing of the device and beside it, with their places.
fn texts_of(app: &TestApp) -> Vec<(String, Rect)> {
    let calls = painted(app).into_iter();
    let texts = calls.filter_map(|call| match call {
        DrawCall::Text { text, rect, .. } => Some((text, rect)),
        _ => None,
    });
    texts.collect()
}

/// Returns where `text` stands on the drawing of the device.
fn drawn_at(app: &TestApp, text: &str) -> Rect {
    let found = texts_of(app).into_iter().find(|(shown, _)| shown == text);
    found.unwrap_or_else(|| panic!("no {text}")).1
}

/// Tells whether `text` stands on the drawing of the device.
fn draws(app: &TestApp, text: &str) -> bool {
    texts_of(app).iter().any(|(shown, _)| shown == text)
}

/// Returns the point of the drawing where the line to the text `name` begins.
fn beginning_of(app: &TestApp, name: &str) -> Point {
    let below = drawn_at(app, name).bottom();
    let lines = painted(app).into_iter().filter_map(|call| match call {
        DrawCall::Line { from, .. } => Some(from),
        _ => None,
    });
    let found = lines.into_iter().find(|from| (from.y - below).abs() < 0.1);
    found.expect("a line to the text")
}

/// Counts the shapes of the drawing that are outlined as under the mouse.
fn lit(app: &TestApp) -> usize {
    let color = app.program.theme().colors.text_muted;
    let place = drawing(app.program.root()).rect();
    let painted = app.painted();
    let is_lit = |call: &&DrawCall| match call {
        DrawCall::Path {
            stroke: Some(stroke),
            ..
        } => stroke.color == color,
        DrawCall::StrokeRect { rect, stroke, .. } => {
            stroke.color == color && place.contains(rect.center())
        }
        _ => false,
    };
    painted.calls().iter().filter(is_lit).count()
}

/// Returns every tab of `app` by its number.
fn tabs_in(app: &TestApp) -> std::ops::Range<usize> {
    let page = app.program.root().children().last().expect("the page");
    0..page.children()[2].clickable_ids().len()
}

/// Returns the middle of every shape of the mouse that cannot be set.
fn middles_of_quiet_buttons(app: &TestApp) -> Vec<Point> {
    let raised = app.program.theme().colors.drawing_raised;
    let calls = painted(app).into_iter();
    let middles = calls.filter_map(|call| match call {
        DrawCall::Path {
            steps,
            fill: Some(Fill::Gradient(gradient)),
            ..
        } if gradient.from == raised => {
            let ends = steps.iter().map(|step| match *step {
                Step::Move(x, y) | Step::Line(x, y) | Step::Curve([.., x, y]) => (x, y),
            });
            let (xs, ys): (Vec<f32>, Vec<f32>) = ends.unzip();
            let middle = |all: &[f32]| {
                let most = all.iter().copied().fold(f32::MIN, f32::max);
                all.iter().copied().fold(f32::MAX, f32::min).midpoint(most)
            };
            Some(Point::new(middle(&xs), middle(&ys)))
        }
        DrawCall::FillRect {
            rect,
            fill: Fill::Gradient(gradient),
            ..
        } if gradient.from == raised => Some(rect.center()),
        _ => None,
    });
    middles.collect()
}

#[test]
fn dpi_on_the_palm_is_on_every_tab_of_a_mouse_and_opens_sensor() {
    let mut app = app_with_mouse();
    let tabs = tabs_in(&app);
    assert_eq!(tabs, 0..4);
    for tab in tabs {
        app.worker(Msg::SelectTab(tab));
        assert!(draws(&app, "DPI"), "{tab}");

        let at = drawn_at(&app, "1600").center();
        app.click_at(at);

        assert_eq!(app.model().selected_tab, 0, "{tab}");
        assert_eq!(app.effects(), [], "{tab}");
    }
}

#[test]
fn dpi_on_the_palm_follows_the_slider() {
    let mut app = app_with_mouse();

    app.press_slider(0, 1.0);
    assert!(draws(&app, "44000"), "while the button is held");
    app.release_slider(0, 1.0);

    assert!(draws(&app, "44000"), "the mouse has not reported it yet");
    assert!(!draws(&app, "1600"));
}

#[test]
fn drag_that_is_given_up_leaves_the_palm_as_it_was() {
    let mut app = app_with_mouse();

    app.press_slider(0, 1.0);
    app.key(Key::Escape);

    assert!(draws(&app, "1600"));
}

#[test]
fn drag_of_a_mouse_that_goes_away_does_not_carry_on_for_the_other() {
    let second = mouse();
    let mut first = second.clone();
    first.key = "046d:0001".parse().unwrap();
    let mut app = TestApp::new(vec![first.clone(), second]);
    app.worker(Msg::SelectDevice(1));
    app.effects();

    app.press_slider(0, 0.8);
    app.worker(Msg::DevicesChanged(vec![first]));
    app.move_slider(0, 1.0);
    let is_palm_kept = draws(&app, "1600");
    app.release_slider(0, 1.0);

    let sent = app.effects();
    let is_setting = |effect: &Effect| matches!(effect, Effect::ApplySetting(..));
    assert!(!sent.iter().any(is_setting), "{sent:?}");
    assert!(is_palm_kept, "the palm of the first one");
}

#[test]
fn different_axes_show_two_lines_on_the_palm() {
    let mut mouse = mouse();
    let (x, y) = (Dpi::new(1600).unwrap(), Dpi::new(800).unwrap());
    mouse.settings = vec![Setting::DpiXy { x, y }];
    let app = TestApp::new(vec![mouse]);

    let [x, y, unit] = ["X 1600", "Y 800", "DPI"].map(|text| drawn_at(&app, text));

    assert!(x.bottom() <= y.y && y.bottom() <= unit.y);
    assert!(!draws(&app, "1600"));
}

#[test]
fn mouse_that_told_no_sensitivity_has_nothing_on_its_palm() {
    let mut mouse = mouse();
    mouse.settings = Vec::new();
    let app = TestApp::new(vec![mouse]);

    assert!(!draws(&app, "DPI"));
}

#[test]
fn both_main_buttons_light_together_and_open_buttons() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    assert_eq!(
        drawn_at(&app, strings.switches_hybrid).y,
        drawn_at(&app, strings.main_buttons_short).bottom()
    );
    let at = beginning_of(&app, strings.main_buttons_short);
    assert_eq!(lit(&app), 0);

    app.event(InputEvent::PointerMoved(at));
    assert_eq!(lit(&app), 2);
    app.click_at(at);

    assert_eq!(app.model().selected_tab, 1);
}

#[test]
fn wheel_opens_buttons() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    assert!(draws(&app, "300 ms"));
    let at = beginning_of(&app, strings.wheel_bhop);

    app.event(InputEvent::PointerMoved(at));
    assert_eq!(lit(&app), 1);
    app.click_at(at);

    assert_eq!(app.model().selected_tab, 1);
}

#[test]
fn text_beside_the_mouse_lights_its_part_and_opens_buttons() {
    let strings = Language::English.strings();
    for (text, shapes) in [
        (strings.wheel_bhop, 1),
        ("300 ms", 1),
        (strings.main_buttons_short, 2),
        (strings.switches_hybrid, 2),
    ] {
        let mut app = app_with_mouse();
        let at = drawn_at(&app, text).center();

        app.event(InputEvent::PointerMoved(at));
        assert_eq!(lit(&app), shapes, "{text}");
        app.click_at(at);

        assert_eq!(app.model().selected_tab, 1, "{text}");
    }
}

#[test]
fn wheel_says_at_once_that_its_filter_is_switched_off() {
    let mut app = app_with_mouse();
    let key = mouse().key;

    app.worker(Msg::ApplySetting(
        key,
        Setting::ScrollGuard(ScrollGuard::OFF),
    ));

    assert!(draws(&app, app.strings().wheel_bhop));
    assert!(draws(&app, app.strings().snap_tap_off));
}

#[test]
fn side_buttons_and_dpi_button_take_no_click() {
    let mut mouse = mouse();
    mouse.parts.right_buttons = 2;
    mouse.parts.dpi_button = true;
    let mut app = TestApp::new(vec![mouse]);
    app.click(app.strings().device);
    let tab = app.model().selected_tab;
    let buttons = middles_of_quiet_buttons(&app);
    assert_eq!(buttons.len(), 5);

    for at in buttons {
        // Of the button for the sensitivity, beside the main buttons as well.
        app.event(InputEvent::PointerMoved(at));
        assert_eq!(lit(&app), 0, "{at:?}");
        assert_eq!(app.program.cursor(), Cursor::Arrow, "{at:?}");
        app.click_at(at);
        assert_eq!(app.model().selected_tab, tab, "{at:?}");
    }
}

#[test]
fn mouse_without_switches_and_scroll_guard_has_no_callouts() {
    let mut plain = mouse();
    let has_none = |kind| matches!(kind, SettingKind::Switches | SettingKind::ScrollGuard);
    plain.supported.retain(|&kind| !has_none(kind));
    plain.settings.retain(|it| !has_none(it.kind()));
    for window in WINDOWS {
        let full = app_in(window, &mouse(), false);
        let on_buttons = beginning_of(&full, full.strings().main_buttons_short);
        let mut app = app_in(window, &plain, false);

        assert!(!draws(&app, app.strings().wheel_bhop));
        assert!(!draws(&app, app.strings().main_buttons_short));
        // As large and at the same place as the other one.
        let shapes = |app: &TestApp| {
            let mut calls = painted(app);
            calls.retain(|call| matches!(call, DrawCall::Path { .. }));
            calls
        };
        assert_eq!(shapes(&app), shapes(&full), "{window:?}");
        app.event(InputEvent::PointerMoved(on_buttons));
        assert_eq!(app.program.cursor(), Cursor::Arrow, "{window:?}");
    }
}

#[test]
fn drawing_of_a_mouse_stays_where_it_is_on_every_tab() {
    for window in WINDOWS {
        let mut app = app_in(window, &mouse(), false);
        let first = painted(&app);
        for tab in tabs_in(&app) {
            app.worker(Msg::SelectTab(tab));
            assert_eq!(painted(&app), first, "{window:?}, {tab}");
        }
    }
}

#[test]
fn drawing_of_a_mouse_that_is_away_has_no_targets() {
    let mut app = TestApp::new(devices_in(SampleState::NotConnected));
    assert!(
        draws(&app, "1600") && draws(&app, "300 ms"),
        "the last values"
    );
    let points = [
        drawn_at(&app, "1600").center(),
        beginning_of(&app, app.strings().wheel_bhop),
        beginning_of(&app, app.strings().main_buttons_short),
    ];
    app.click(app.strings().device);
    let tab = app.model().selected_tab;

    assert_eq!(drawing(app.program.root()).clickable_ids(), []);
    for at in points {
        app.click_at(at);
        assert_eq!(app.model().selected_tab, tab);
        assert_eq!(lit(&app), 0);
    }
}

/// Returns the point of the headset at `x` and `y` of the units of its drawing.
fn on_headset(app: &TestApp, x: f32, y: f32) -> Point {
    let calls = painted(app).into_iter();
    let mut paths = calls.filter_map(|call| match call {
        DrawCall::Path { steps, .. } => Some(steps),
        _ => None,
    });
    // The band, above the pad. It is 384 wide.
    let band = paths.nth(1).expect("the band");
    let (Step::Move(left, side), Step::Curve([.., right, _])) = (band[0], band[2]) else {
        panic!("not the band: {band:?}");
    };
    let scale = (right - left) / 384.0;
    Point::new(left.midpoint(right) + x * scale, side + (y - 192.0) * scale)
}

/// The tabs of a headset that its drawing opens, by their number.
const SOUND: usize = 0;
const MICROPHONE: usize = 1;
const CONTROLS: usize = 2;

/// A point of each part of the headset that no other one covers, and the tab that it opens.
const ON_PARTS: [(usize, f32, f32); 5] = [
    (SOUND, 225.0, 300.0),
    (SOUND, -225.0, 300.0),
    (CONTROLS, 237.0, 350.0),
    (CONTROLS, 244.5, 296.0),
    (MICROPHONE, 73.0, 435.0),
];

/// Returns the names of the rows of the headset with all parts, from top to bottom.
fn names_of_rows(strings: &Strings) -> [&'static str; 4] {
    [
        strings.noise_cancellation,
        strings.wheel,
        strings.button,
        strings.microphone,
    ]
}

/// Returns the headset of `state` in the window `window`.
fn headset_in(window: Size, state: SampleState) -> TestApp {
    app_in(window, &devices_in(state)[0], false)
}

/// Returns the middle of the row on the drawing whose ground tells that it is under the mouse.
fn lit_row(app: &TestApp) -> Option<Point> {
    let color = app.program.theme().colors.control_hover;
    let place = drawing(app.program.root()).rect();
    let painted = app.painted();
    painted.calls().iter().find_map(|call| match call {
        DrawCall::FillRect { rect, fill, .. }
            if *fill == Fill::Solid(color) && place.contains(rect.center()) =>
        {
            Some(rect.center())
        }
        _ => None,
    })
}

/// Returns the texts of the drawing from top to bottom.
fn rows_of(app: &TestApp) -> Vec<String> {
    texts_of(app).into_iter().map(|(text, _)| text).collect()
}

#[test]
fn row_and_part_of_the_headset_light_together() {
    let mut app = TestApp::new(devices_in(SampleState::Headset));
    let names = names_of_rows(app.strings());
    let rows = [0, 0, 1, 2, 3].map(|row| names[row]);
    for ((_, x, y), name) in ON_PARTS.into_iter().zip(rows) {
        let row = drawn_at(&app, name);
        // Both plates of the cups are one part.
        let shapes = if name == names[0] { 2 } else { 1 };
        for at in [on_headset(&app, x, y), row.center()] {
            app.event(InputEvent::PointerMoved(at));

            let ground = lit_row(&app).expect(name);
            assert!((ground.y - row.bottom()).abs() < 5.0, "{name}: {ground:?}");
            assert_eq!(lit(&app), shapes, "{name}");
        }
    }
}

#[test]
fn each_row_and_part_opens_its_tab() {
    let mut app = TestApp::new(devices_in(SampleState::Headset));
    let names = names_of_rows(app.strings());
    let on_parts = ON_PARTS.map(|(tab, x, y)| (tab, on_headset(&app, x, y)));
    let on_rows = [SOUND, CONTROLS, CONTROLS, MICROPHONE];
    let on_rows = on_rows.into_iter().zip(names);
    let on_rows = on_rows.map(|(tab, name)| (tab, drawn_at(&app, name).center()));
    let points: Vec<(usize, Point)> = on_rows.chain(on_parts).collect();
    for (tab, at) in points {
        app.click(app.strings().device);

        app.click_at(at);

        assert_eq!(app.model().selected_tab, tab, "{at:?}");
        assert_eq!(app.effects(), [], "{at:?}");
    }
}

#[test]
fn headset_without_noise_cancellation_starts_with_equalizer_and_limiter() {
    let app = TestApp::new(devices_in(SampleState::HeadsetSimple));
    let strings = app.strings();

    let expected = [
        strings.equalizer_short,
        strings.preset_bass,
        strings.volume_limiter,
        strings.snap_tap_on,
        strings.microphone,
        strings.snap_tap_on,
    ];

    assert_eq!(rows_of(&app), expected);
}

#[test]
fn headset_tells_that_its_noise_cancellation_is_off() {
    let mut headset = devices_in(SampleState::Headset).remove(0);
    for setting in &mut headset.settings {
        if let Setting::Headset(HeadsetSetting::NoiseCancellation(on)) = setting {
            *on = false;
        }
    }
    let app = TestApp::new(vec![headset]);

    let first = &rows_of(&app)[..2];

    let strings = app.strings();
    assert_eq!(first, [strings.noise_cancellation, strings.mute_led_off]);
}

#[test]
fn headset_shows_no_value_that_it_has_not_told() {
    let mut headset = devices_in(SampleState::Headset).remove(0);
    headset.settings.clear();
    let mut app = TestApp::new(vec![headset]);
    assert_eq!(rows_of(&app), [""; 0]);
    let tab = app.model().selected_tab;

    for (_, x, y) in ON_PARTS {
        let at = on_headset(&app, x, y);
        app.event(InputEvent::PointerMoved(at));
        assert_eq!(app.program.cursor(), Cursor::Arrow);
        app.click_at(at);
        assert_eq!(app.model().selected_tab, tab);
    }
}

#[test]
fn headset_never_has_more_than_four_rows() {
    let full = devices_in(SampleState::Headset).remove(0);
    let optional = [
        SettingKind::Headset(HeadsetSettingKind::NoiseCancellation),
        SettingKind::Headset(HeadsetSettingKind::Wheel),
        SettingKind::Headset(HeadsetSettingKind::Button),
        SettingKind::Headset(HeadsetSettingKind::MicMuted),
    ];
    for without in 0..16_u8 {
        let mut headset = full.clone();
        let is_out = |kind: SettingKind| {
            let index = optional.iter().position(|&it| it == kind);
            index.is_some_and(|index| without & (1 << index) != 0)
        };
        headset.supported.retain(|&kind| !is_out(kind));
        headset.settings.retain(|setting| !is_out(setting.kind()));
        let app = TestApp::new(vec![headset]);

        let rows = rows_of(&app);

        assert!((2..=8).contains(&rows.len()), "{without}: {rows:?}");
        let limiter = app.strings().volume_limiter;
        // It gives way to the wheel and the button.
        let has_room = without & 0b111 == 0b111;
        assert_eq!(draws(&app, limiter), has_room, "{without}");
    }
}

#[test]
fn fourth_row_with_a_microphone_that_is_on_is_left_out_in_a_low_drawing() {
    let (low, high) = (WINDOW_MIN_SIZE, Size::new(1280.0, 680.0));
    for (state, in_low) in [
        (SampleState::Headset, false),
        (SampleState::HeadsetAttention, true),
        // As the third row it always has room.
        (SampleState::HeadsetSimple, true),
    ] {
        for (window, expected) in [(low, in_low), (high, true)] {
            let app = headset_in(window, state);
            let has_row = draws(&app, app.strings().microphone);
            assert_eq!(has_row, expected, "{state:?}, {window:?}");
        }
    }
}

#[test]
fn muted_microphone_carries_the_sign_of_the_bar() {
    let signs = |state| {
        let app = TestApp::new(devices_in(state));
        let warning = app.program.theme().colors.warning;
        let calls = painted(&app).into_iter();
        let signs = calls.filter(move |call| match call {
            DrawCall::Icon { glyph, color, .. } => (*glyph, *color) == (Glyph::MIC_OFF, warning),
            _ => false,
        });
        let is_warning = app.strings().mic_muted;
        (signs.count(), draws(&app, is_warning))
    };

    assert_eq!(signs(SampleState::HeadsetAttention), (1, true));
    assert_eq!(signs(SampleState::Headset), (0, false));
}

#[test]
fn muting_moves_nothing_else_on_the_drawing() {
    for window in WINDOWS {
        let app = |muted| {
            let mut headset = devices_in(SampleState::Headset).remove(0);
            for setting in &mut headset.settings {
                if let Setting::Headset(HeadsetSetting::MicMuted(is_muted)) = setting {
                    *is_muted = muted;
                }
            }
            app_in(window, &headset, false)
        };
        let others = |app: &TestApp| {
            let mut texts = texts_of(app);
            // The row of the microphone is the last one.
            texts.truncate(6);
            let calls = painted(app).into_iter();
            let paths = calls.filter(|call| matches!(call, DrawCall::Path { .. }));
            (texts, paths.collect::<Vec<DrawCall>>())
        };

        assert_eq!(others(&app(true)), others(&app(false)), "{window:?}");
    }
}

#[test]
fn headset_that_is_off_keeps_its_values_and_has_no_targets_and_no_microphone_row() {
    let on = TestApp::new(devices_in(SampleState::Headset));
    let mut muted = devices_in(SampleState::HeadsetAttention);
    muted[0].connection = None;
    for devices in [devices_in(SampleState::HeadsetOff), muted] {
        let mut app = TestApp::new(devices);
        assert_eq!(rows_of(&app), rows_of(&on)[..6]);
        let is_icon = |call: &DrawCall| matches!(call, DrawCall::Icon { .. });
        assert!(!painted(&app).iter().any(is_icon), "no sign");
        app.click(app.strings().device);
        let tab = app.model().selected_tab;

        assert_eq!(drawing(app.program.root()).clickable_ids(), []);
        for (_, x, y) in ON_PARTS {
            app.click_at(on_headset(&app, x, y));
            assert_eq!(app.model().selected_tab, tab);
            assert_eq!(lit(&app), 0);
        }
    }
}

#[test]
fn drawing_of_a_headset_stays_where_it_is_on_every_tab() {
    for state in [SampleState::Headset, SampleState::HeadsetSimple] {
        for window in WINDOWS {
            let mut app = headset_in(window, state);
            let first = painted(&app);
            for tab in tabs_in(&app) {
                app.worker(Msg::SelectTab(tab));
                assert_eq!(painted(&app), first, "{state:?}, {window:?}, {tab}");
            }
        }
    }
}

#[test]
fn rows_of_the_headset_do_not_touch_its_cups() {
    for state in [SampleState::HeadsetAttention, SampleState::HeadsetSimple] {
        for window in WINDOWS {
            let app = headset_in(window, state);
            // The cushions come closer to the middle than anything else of a cup.
            let (left, right) = (
                on_headset(&app, -116.0, 371.0).x,
                on_headset(&app, 116.0, 371.0).x,
            );
            let microphone = on_headset(&app, 73.0, 418.0).y;
            for (text, place) in texts_of(&app) {
                let is_between = left < place.x && place.right() < right;
                assert!(is_between, "{text}, {state:?}, {window:?}: {place:?}");
                assert!(
                    place.bottom() <= microphone,
                    "{text}, {state:?}, {window:?}: {place:?}"
                );
            }
        }
    }
}

#[test]
fn wheel_and_button_explain_their_less_clear_choices() {
    for language in Language::ALL {
        let strings = language.strings();
        for (topic, names) in [
            (
                HelpTopic::Wheel,
                [strings.mic_monitoring_short, strings.noise_gate_short],
            ),
            (
                HelpTopic::Button,
                [strings.equalizer_short, strings.noise_gate_short],
            ),
        ] {
            let mut app = app_in(WINDOW_SIZE, &devices_in(SampleState::Headset)[0], false);
            app.worker(Msg::SetLanguage(language));
            app.worker(Msg::SelectTab(2));

            click_help(&mut app, topic);

            let text = explanation(&app).expect("it is open");
            for name in names {
                assert!(text.contains(name), "{name}: {text}");
            }
        }
    }
}
