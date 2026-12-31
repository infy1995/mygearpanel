//! The effects of a keyboard: three rows, a button that shows all, a filter and a search.

use mygearpanel_app::effects_box::{EffectGroup, EffectsMsg};
use mygearpanel_ui::Typing;

use super::*;

/// Every effect of the keyboards, controlled by the app or not, with its last effect
/// chosen, in a window of `size`.
fn apps(size: Size) -> [TestApp; 2] {
    let (mut controlled, _) = app_with_effect(EffectKind::HeatMap);
    controlled.program.resize(size, &mut controlled.canvas);
    let last = ONIONITE_LIGHT.effects.last().unwrap().effect;
    let stored = app_in(size, &keyboard_with_effect(last), false);
    [controlled, stored].map(|mut app| {
        app.effects();
        app
    })
}

/// Returns the keyboard that runs `effect` itself.
fn keyboard_with_effect(effect: StoredEffect) -> DeviceView {
    let mut keyboard = keyboard_with_light("on static 100 3 - 00ccff");
    let options = ONIONITE_LIGHT.effects.iter();
    let options = options.clone().find(|options| options.effect == effect);
    let light = StoredLight {
        effect: Some(effect),
        direction: options.unwrap().directions.first().copied(),
        ..stored_light(&keyboard)
    };
    keyboard.settings = vec![Setting::StoredLight(light)];
    keyboard
}

fn stored_light(keyboard: &DeviceView) -> StoredLight {
    let mut settings = keyboard.settings.iter();
    let light = settings.find_map(|setting| match setting {
        Setting::StoredLight(light) => Some(*light),
        _ => None,
    });
    light.unwrap()
}

fn show(group: Option<EffectGroup>) -> Msg {
    Msg::Effects(EffectsMsg::Show(group))
}

fn search(app: &mut TestApp, text: &str) {
    for character in text.chars() {
        app.worker(Msg::Effects(EffectsMsg::Type(Typing::Character(character))));
    }
}

pub(super) fn show_all(on: bool) -> Msg {
    Msg::Effects(EffectsMsg::ShowAll(on))
}

/// Returns which effects have a tile, in their order.
fn shown(app: &TestApp) -> Vec<HelpTopic> {
    let root = app.program.root();
    let ids = root.clickable_ids().into_iter();
    ids.filter_map(|id| match root.message(id) {
        Some(Msg::ToggleHelp(topic @ (HelpTopic::Effect(_) | HelpTopic::StoredEffect(_)))) => {
            Some(*topic)
        }
        _ => None,
    })
    .collect()
}

/// Returns the places of all that can be clicked below the tiles and their button.
fn below(app: &TestApp, end: f32) -> Vec<Rect> {
    let root = app.program.root();
    let ids = root.clickable_ids().into_iter();
    let rects = ids.map(|id| root.find(id).unwrap().rect());
    rects.filter(|rect| rect.y >= end).collect()
}

/// Returns where the button that sends `show_all(on)` ends.
fn end_of_button(app: &TestApp, on: bool) -> f32 {
    sender(app, &show_all(on)).bottom()
}

const RIPPLE: HelpTopic = HelpTopic::Effect(EffectKind::Ripple);
const RAIN: HelpTopic = HelpTopic::Effect(EffectKind::Rain);

#[test]
fn first_rows_have_the_chosen_effect_and_a_button_shows_all() {
    for size in WINDOWS {
        for mut app in apps(size) {
            app.worker(show_all(true));
            let all = shown(&app);
            assert!(all.len() > 12);
            app.worker(show_all(false));

            let first = shown(&app);

            assert_eq!(first.len(), 12);
            assert_eq!(first[..11], all[..11]);
            assert_eq!(
                first.last(),
                all.last(),
                "the chosen one is the last of all"
            );
        }
    }
}

#[test]
fn button_shows_all_effects_and_fewer_again() {
    let [mut app, _] = apps(LARGE_WINDOW);
    let strings = app.strings();
    let count = EffectKind::ALL.len();

    app.click(&(strings.effects_show_all)(count));
    assert_eq!(shown(&app).len(), count);
    assert_eq!(app.effects(), Vec::new(), "the device hears nothing of it");

    app.click(strings.effects_show_fewer);
    assert_eq!(shown(&app).len(), 12);
}

#[test]
fn button_works_once_per_press_of_a_key_and_stays_in_view() {
    for mut app in apps(WINDOW_MIN_SIZE) {
        app.focus(|msg| *msg == show_all(true));
        for (on, count) in [(true, 13), (false, 12)] {
            app.key(Key::Space);
            app.event(InputEvent::KeyRepeat(Key::Space));

            let shown = shown(&app).len();
            assert!(shown >= count && (shown == 12) != on, "{shown}");
            let button = sender(&app, &show_all(!on));
            let page = app.program.root().regions().pop().unwrap();
            let view = page.scroll_view().unwrap();
            assert!(button.y >= view.y && button.bottom() <= view.bottom());
        }
    }
}

#[test]
fn effects_never_scroll_by_themselves() {
    for size in WINDOWS {
        for mut app in apps(size) {
            let regions = app.program.root().regions().len();
            app.worker(show_all(true));
            assert_eq!(regions, 2, "the page and the list of devices");
            assert_eq!(app.program.root().regions().len(), regions);
        }
    }
}

#[test]
fn first_rows_are_full_and_never_more_than_three() {
    for size in WINDOWS {
        for app in apps(size) {
            let mut rows: Vec<(f32, usize)> = Vec::new();
            for topic in shown(&app) {
                let top = sender(&app, &Msg::ToggleHelp(topic)).y;
                match rows.last_mut() {
                    Some((row, count)) if (*row - top).abs() < 1.0 => *count += 1,
                    _ => rows.push((top, 1)),
                }
            }
            let counts: Vec<usize> = rows.iter().map(|(_, count)| *count).collect();
            assert!(
                counts == [4, 4, 4] || counts == [6, 6],
                "{size:?}: {counts:?}"
            );
        }
    }
}

#[test]
fn filter_offers_only_the_groups_that_the_keyboard_has() {
    let has_sound = apps(LARGE_WINDOW).map(|app| {
        assert!(app.shows(app.strings().effects_own));
        app.shows(app.strings().effects_sound)
    });

    assert_eq!(has_sound, [true, false]);
}

#[test]
fn filter_and_search_find_effects_of_all_rows() {
    let [mut app, _] = apps(LARGE_WINDOW);
    let strings = app.strings();

    app.worker(show(Some(EffectGroup::Keys)));
    let keys = shown(&app);
    assert!(keys.contains(&RIPPLE) && !keys.contains(&RAIN));

    search(&mut app, "RIP");
    assert_eq!(shown(&app), [RIPPLE]);

    app.worker(show(Some(EffectGroup::Sound)));
    assert_eq!(shown(&app), []);
    assert!(app.shows(strings.effects_none));
}

#[test]
fn typing_in_the_search_finds_an_effect_that_a_click_then_chooses() {
    let [mut app, _] = apps(LARGE_WINDOW);
    let strings = app.strings();

    app.click(strings.effects_search);
    for character in "rain".chars() {
        app.event(InputEvent::Text(character));
    }
    assert!(shown(&app).contains(&RAIN));
    assert_eq!(app.effects(), Vec::new(), "the device hears nothing of it");
    app.click(strings.effect_rain);

    assert_eq!(app.effects().len(), 1);
}

#[test]
fn filtering_moves_nothing_below_the_first_rows() {
    for size in WINDOWS {
        for mut app in apps(size) {
            let end = end_of_button(&app, true);
            let (height, controls) = (app.page_height(), below(&app, end));
            assert_ne!(controls, [], "there are controls below");
            for group in [Some(EffectGroup::Keys), Some(EffectGroup::Own), None] {
                app.worker(show(group));

                assert_eq!(app.page_height(), height, "{group:?}, {size:?}");
                assert_eq!(below(&app, end), controls, "{group:?}, {size:?}");
            }

            search(&mut app, "xyz");

            assert_eq!(shown(&app), []);
            assert_eq!(app.page_height(), height, "nothing found, {size:?}");
            assert_eq!(below(&app, end), controls, "nothing found, {size:?}");
        }
    }
}

#[test]
fn filter_that_hides_the_chosen_effect_keeps_its_options() {
    for mut app in apps(LARGE_WINDOW) {
        let end = end_of_button(&app, true);
        let controls = below(&app, end);
        let chosen = *shown(&app).last().unwrap();
        app.worker(show(Some(EffectGroup::Own)));

        assert!(!shown(&app).contains(&chosen));
        assert_eq!(below(&app, end), controls);
        assert_eq!(app.effects(), Vec::new(), "it stays chosen");
    }
}

#[test]
fn filter_ends_with_the_view_the_tab_and_the_window() {
    let ways = [
        vec![
            Msg::ShowLights(LightsView::Colors),
            Msg::ShowLights(LightsView::Effect),
        ],
        vec![Msg::SelectTab(1), Msg::SelectTab(0)],
        vec![Msg::ShowPage(Page::Settings), Msg::ShowPage(Page::Main)],
        vec![Msg::WindowVisible(false), Msg::WindowVisible(true)],
    ];
    for way in ways {
        let [mut app, _] = apps(LARGE_WINDOW);
        let first = shown(&app);
        app.worker(show_all(true));
        app.worker(show(Some(EffectGroup::Keys)));
        search(&mut app, "xyz");
        assert_eq!(shown(&app), []);

        for msg in way.clone() {
            app.worker(msg);
        }

        assert_eq!(shown(&app), first, "{way:?}");
    }
}

#[test]
fn another_keyboard_starts_with_its_first_rows_and_without_a_filter() {
    let mut other = keyboard_with_effect(ONIONITE_LIGHT.effects[0].effect);
    other.key = devices_in(SampleState::Keyboard).remove(0).key;
    let last = ONIONITE_LIGHT.effects.last().unwrap().effect;
    let mut app = TestApp::new(vec![keyboard_with_effect(last), other]);
    app.worker(show_all(true));
    search(&mut app, "xyz");

    app.worker(Msg::SelectDevice(1));

    let first = shown(&app);
    assert_eq!(first.len(), 12);
    assert!(!first.contains(&HelpTopic::StoredEffect(last)));
}

#[test]
fn filter_closes_the_help_of_a_tile() {
    let [mut app, _] = apps(LARGE_WINDOW);
    app.worker(Msg::ToggleHelp(RAIN));

    search(&mut app, "r");

    assert_eq!(app.model().open_help, None);
}

#[test]
fn filter_and_search_stand_in_one_line_in_the_smallest_window() {
    for language in Language::ALL {
        for mut app in apps(WINDOW_MIN_SIZE) {
            app.worker(Msg::SetLanguage(language));
            let all = sender(&app, &show(None));
            let keys = sender(&app, &show(Some(EffectGroup::Keys)));
            assert!((all.y - keys.y).abs() < 0.1, "{language:?}");
            let strings = app.strings();
            let hint = app.painted();
            let hint = hint.calls().iter().find_map(|call| match call {
                DrawCall::Text {
                    text, rect, style, ..
                } if text == strings.effects_search => Some((*rect, *style)),
                _ => None,
            });
            let (place, style) = hint.expect("the search shows its hint");
            assert!((place.center().y - all.center().y).abs() < 0.1);
            let text = strings.effects_search;
            let whole = app.canvas.measure_text(text, &style, f32::INFINITY);
            assert!(whole.width <= place.width, "{language:?}: {place:?}");
        }
    }
}

#[test]
fn filter_works_while_the_keyboard_is_away() {
    let mut keyboard = keyboard_with_light("on wave 100 3 right rainbow");
    keyboard.connection = None;
    let mut app = app_in(LARGE_WINDOW, &keyboard, false);
    app.worker(show_all(true));
    let all = shown(&app).len();

    app.click(app.strings().effects_own);

    assert!((1..all).contains(&shown(&app).len()));
}

#[test]
fn search_has_room_for_a_word_in_every_window() {
    for size in WINDOWS {
        for language in Language::ALL {
            for mut app in apps(size) {
                app.worker(Msg::SetLanguage(language));
                let search = |app: &TestApp| app.clickables(app.strings().effects_search)[0].0;
                let id = search(&app);
                let place = |app: &TestApp| app.program.root().find(id).unwrap().rect();
                let before = place(&app);
                assert!(before.width >= 120.0, "{size:?}, {language:?}: {before:?}");

                app.worker(Msg::Effects(EffectsMsg::Type(Typing::Character('a'))));
                assert_eq!(place(&app), before, "{size:?}, {language:?}: typed in");
            }
        }
    }
}
