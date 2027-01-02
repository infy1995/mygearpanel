//! The blend of colors over the keys: on every keyboard that has colors of its own for
//! each key, whoever keeps them.

use std::collections::BTreeMap;
use std::sync::Arc;

use mygearpanel_app::blend_picker::{BlendChange, FillMsg, KeysFill};
use mygearpanel_app::color_picker::ColorTarget;
use mygearpanel_app::gradient::{Gradient, GradientDirection, GradientTheme};
use mygearpanel_app::selection::DrawingMsg;
use mygearpanel_ui::canvas::FontWeight;
use mygearpanel_ui::widget::{BarChange, MapPick, Picking};

use super::colors::{field, point_on, press, release, strip};
use super::drawing::{place_of, text_place};
use super::*;

/// The color of every key at first on the keyboard that stores them.
const STORED: RgbColor = RgbColor::new(0xFF, 0xCC, 0x00);

/// The height of the bar in DIPs, more than this and less than the field.
const BAR_HEIGHTS: std::ops::Range<f32> = 20.0..60.0;

/// Whether MyGearPanel controls the keyboard; otherwise that stores the colors.
const KEYBOARDS: [bool; 2] = [true, false];

/// Starts the app on the colors of a keyboard.
fn app(is_controlled: bool) -> TestApp {
    let keyboard = if is_controlled {
        devices_in(SampleState::Keyboard).remove(0)
    } else {
        let mut keyboard = keyboard_with_light("on key_colors 100 3 - rainbow");
        let parts = keyboard.layout.unwrap().parts();
        keyboard.key_colors = Some(parts.map(|part| (part.id, STORED)).collect());
        keyboard
    };
    let mut app = app_in(LARGE_WINDOW, &keyboard, is_controlled);
    app.effects();
    app
}

/// Starts it with the first theme over all keys.
fn app_with_blend(is_controlled: bool) -> TestApp {
    let mut app = app(is_controlled);
    let sunset = app.strings().theme_sunset;
    app.click(sunset);
    app.effects();
    app
}

/// Returns the button that makes `change`; `None` while it is off or not there.
fn button(app: &TestApp, change: BlendChange) -> Option<WidgetId> {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    ids.find(|&id| {
        matches!(root.message(id), Some(Msg::Fill(FillMsg { change: made, .. })) if *made == change)
    })
}

/// Clicks the button that makes `change`.
fn click_change(app: &mut TestApp, change: BlendChange) {
    let button = button(app, change).expect("the button is on");
    let at = app.program.root().find(button).unwrap().rect().center();
    app.click_at(at);
}

/// Returns the names on the pictures, and where they are.
fn pictures(app: &TestApp) -> Vec<(&'static str, Rect, FontWeight)> {
    let strings = app.strings();
    let names = [
        strings.stored_one_color,
        strings.theme_sunset,
        strings.theme_ocean,
        strings.theme_forest,
        strings.theme_lava,
        strings.theme_neon,
        strings.theme_own,
    ];
    let painted = app.painted();
    let place = |name: &'static str| {
        painted.calls().iter().find_map(|call| match call {
            DrawCall::Text {
                text, rect, style, ..
            } if text == name => Some((name, *rect, style.weight)),
            _ => None,
        })
    };
    names.into_iter().filter_map(place).collect()
}

/// Returns the names of the pictures that are marked.
fn marked(app: &TestApp) -> Vec<&'static str> {
    let pictures = pictures(app).into_iter();
    let marked = pictures.filter(|(.., weight)| *weight == FontWeight::Semibold);
    marked.map(|(name, ..)| name).collect()
}

/// Returns the colors that the keyboard was asked for, and what the keyboard then has.
fn asked(app: &mut TestApp) -> Option<BTreeMap<PartId, RgbColor>> {
    let effects = app.effects();
    match &effects[..] {
        [] => None,
        [Effect::UpdateControl(_, config)] => {
            let parts = app.model().device_views[0].layout.unwrap().parts();
            Some(
                parts
                    .map(|part| (part.id, config.color_of(part.id)))
                    .collect(),
            )
        }
        [Effect::ChangeKeyColors { colors, .. }] => Some(colors.iter().collect()),
        other => panic!("unexpected work: {other:?}"),
    }
}

/// Returns the colors of `gradient` over the parts of `picked`, or over all.
fn colors_of(app: &TestApp, gradient: &Gradient, picked: &[u8]) -> BTreeMap<PartId, RgbColor> {
    let picked = picked.iter().map(|&id| PartId(id)).collect();
    gradient.colors(app.model().device_views[0].layout.unwrap(), &picked)
}

/// Returns the colors of the names on the drawing.
fn drawn(app: &TestApp) -> Vec<Color> {
    let painted = app.painted();
    // It stands beside the options.
    let page = app.program.root().children().last().expect("the page");
    let drawing = page.children()[1].rect();
    let keys = painted.calls().iter().filter_map(|call| match call {
        DrawCall::Text { rect, style, .. } if drawing.contains(rect.center()) => Some(style.color),
        _ => None,
    });
    keys.collect()
}

/// Returns the bar with the colors.
fn bar(app: &TestApp) -> WidgetId {
    let root = app.program.root();
    let theme = app.program.theme();
    let ids = root.clickable_ids().into_iter();
    let above = root.find(field(app)).unwrap().rect().y;
    let mut ids = ids.filter(|&id| {
        let rect = root.find(id).unwrap().rect();
        BAR_HEIGHTS.contains(&rect.height)
            && rect.y < above
            && root.is_pickable(id) | root.track_fraction(id, Point::default(), theme).is_some()
    });
    ids.next_back().expect("the bar is there")
}

fn gradient(app: &TestApp) -> &Gradient {
    &app.model().preferences.gradient
}

#[test]
fn theme_and_direction_give_all_keys_their_colors() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let strings = app.strings();

        app.click(strings.theme_ocean);
        let ocean = GradientTheme::Ocean.gradient(GradientDirection::Across);
        assert_eq!(gradient(&app), &ocean);
        let expected = colors_of(&app, &ocean, &[]);
        assert_eq!(asked(&mut app), Some(expected), "{is_controlled}");

        let from_middle = BlendChange::Direction(GradientDirection::FromMiddle);
        click_change(&mut app, from_middle);
        let ocean = ocean.directed(GradientDirection::FromMiddle);
        let expected = colors_of(&app, &ocean, &[]);
        assert_eq!(asked(&mut app), Some(expected), "{is_controlled}");
        // Nothing left to do.
        click_change(&mut app, from_middle);
        assert_eq!(app.effects(), [], "{is_controlled}");
    }
}

#[test]
fn blend_goes_over_the_picked_keys_only() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let layout = app.model().device_views[0].layout.unwrap();
        let picked: Vec<_> = layout.parts().take(5).map(|part| part.id.0).collect();
        for index in 0..5 {
            app.worker(Msg::Drawing(DrawingMsg::Pick(MapPick::Part(index))));
        }
        let lava = app.strings().theme_lava;

        app.click(lava);

        let theme = GradientTheme::Lava.gradient(GradientDirection::Across);
        let expected = colors_of(&app, &theme, &picked);
        assert_eq!(expected.len(), 5);
        let asked = asked(&mut app).unwrap();
        assert!(expected.iter().all(|(part, color)| asked[part] == *color));
        if !is_controlled {
            assert_eq!(asked, expected);
        }
    }
}

#[test]
fn undo_brings_the_colors_and_the_blend_back() {
    for is_controlled in KEYBOARDS {
        let mut app = app(is_controlled);
        let blend = gradient(&app).clone();
        let start = drawn(&app);
        let strings = app.strings();
        app.click(strings.theme_neon);
        click_change(&mut app, BlendChange::Direction(GradientDirection::Down));
        app.click_undo();
        app.click_undo();

        assert_eq!(drawn(&app), start, "{is_controlled}");
        assert_eq!(gradient(&app), &blend, "{is_controlled}");
    }
}

#[test]
fn color_that_is_dragged_on_the_bar_is_drawn_and_sent_once() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let sunset = app.strings().theme_sunset;
        app.click(sunset);
        app.effects();
        let before = drawn(&app);
        let (middle, right) = {
            let bar = bar(&app);
            (point_on(&app, bar, 0.5, 0.5), point_on(&app, bar, 0.8, 0.5))
        };

        press(&mut app, middle);
        assert_eq!(drawn(&app), before, "only grabbed");
        app.event(InputEvent::PointerMoved(right));
        assert_ne!(drawn(&app), before);
        assert_eq!(app.effects(), [], "sent before it is let go");
        app.key(Key::Escape);
        assert_eq!(drawn(&app), before, "given up");
        release(&mut app, right);
        assert_eq!(app.effects(), []);

        press(&mut app, middle);
        app.event(InputEvent::PointerMoved(right));
        let dragged = drawn(&app);
        release(&mut app, right);
        let at = gradient(&app).stops()[1].0;
        assert!((78..=82).contains(&at), "{at}");
        let expected = colors_of(&app, gradient(&app), &[]);
        assert_eq!(asked(&mut app), Some(expected), "{is_controlled}");
        assert_eq!(drawn(&app), dragged, "nothing jumps");
    }
}

#[test]
fn drag_on_the_bar_moves_nothing() {
    for is_controlled in KEYBOARDS {
        for window in WINDOWS {
            let mut app = app_with_blend(is_controlled);
            app.program.resize(window, &mut app.canvas);
            let options = app.program.root().regions().pop().unwrap();
            let view = options.scroll_view().unwrap();
            app.event(InputEvent::PointerMoved(view.center()));
            let places = |app: &TestApp| {
                [bar(app), field(app)].map(|id| app.program.root().find(id).unwrap().rect())
            };
            while places(&app)[0].bottom() > view.bottom() {
                app.event(InputEvent::Wheel { notches: -1.0 });
            }
            let before = places(&app);
            let blend = gradient(&app).clone();
            let first = f32::from(blend.stops()[0].0) / 100.0;

            let (from, to) = (first, first + 0.2);
            let [from, to] = [from, to].map(|at| point_on(&app, bar(&app), at, 0.5));
            press(&mut app, from);
            app.event(InputEvent::PointerMoved(to));
            assert_eq!(places(&app), before, "{window:?}: during");
            release(&mut app, to);

            assert_eq!(places(&app), before, "{window:?}: after");
            assert_ne!(gradient(&app), &blend, "{window:?}: it was a drag");
        }
    }
}

#[test]
fn chosen_color_of_the_blend_is_changed_on_the_field() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let last = point_on(&app, bar(&app), 1.0, 0.5);
        app.click_at(last);
        assert_eq!(app.effects(), [], "choosing it changes nothing");
        assert!(app.shows("#6e28c8"), "the picker shows the chosen color");

        let blue = point_on(&app, field(&app), 240.0 / 359.0, 1.0);
        let before = drawn(&app);
        press(&mut app, blue);
        assert_ne!(drawn(&app), before, "the drawing follows");
        assert_eq!(app.effects(), []);
        release(&mut app, blue);

        let (at, blue) = gradient(&app).stops()[2];
        // As bright as the color was.
        assert_eq!((at, blue), (100, RgbColor::new(0, 0, 0xC7)));
        let expected = colors_of(&app, gradient(&app), &[]);
        assert_eq!(asked(&mut app), Some(expected), "{is_controlled}");
        assert_eq!(app.model().preferences.last_colors[0], blue);
    }
}

#[test]
fn colors_are_added_and_removed_between_two_and_five() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        for count in [4, 5] {
            click_change(&mut app, BlendChange::Add);
            assert_eq!(gradient(&app).stops().len(), count);
        }
        assert_eq!(button(&app, BlendChange::Add), None);
        for count in [4, 3, 2] {
            click_change(&mut app, BlendChange::Remove);
            assert_eq!(gradient(&app).stops().len(), count);
        }
        assert_eq!(button(&app, BlendChange::Remove), None);
        app.effects();
    }
}

#[test]
fn held_arrow_on_the_bar_is_one_change_to_take_back() {
    let mut app = app_with_blend(true);
    let strings = app.strings();
    app.click(strings.theme_sunset);
    let start = app.model().preferences.control_configs();
    app.focus_element(bar(&app));
    app.key(Key::Right);
    for _ in 0..5 {
        app.event(InputEvent::KeyRepeat(Key::Right));
    }
    assert_ne!(app.model().preferences.control_configs(), start);

    app.click_undo();
    assert_eq!(app.model().preferences.control_configs(), start);

    // Each write blinks on a keyboard that stores them.
    let mut app = app_with_blend(false);
    app.focus_element(bar(&app));
    app.key(Key::Right);
    app.effects();
    for _ in 0..5 {
        app.event(InputEvent::KeyRepeat(Key::Right));
    }
    assert_eq!(app.effects(), []);
}

#[test]
fn held_enter_adds_or_removes_one_color() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        for (change, count) in [
            (BlendChange::Add, 4),
            (BlendChange::Remove, 3),
            (BlendChange::Remove, 2),
        ] {
            let button = button(&app, change).unwrap();
            app.focus_element(button);
            app.key(Key::Activate);
            app.event(InputEvent::KeyRepeat(Key::Activate));
            assert_eq!(gradient(&app).stops().len(), count, "{is_controlled}");
        }
        // The button is off now.
        let add = button(&app, BlendChange::Add).unwrap();
        assert!(app.has_focus(add), "{is_controlled}");
    }
}

#[test]
fn color_that_the_blend_has_gives_it_to_keys_that_show_something_else() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let red = RgbColor::new(0xFF, 0, 0);
        click_color(&mut app, red);
        // One key gets another color, the blend stays.
        click_key(&mut app, 3);
        click_color(&mut app, RgbColor::new(0xFF, 0xFF, 0xFF));
        click_key(&mut app, 4);
        app.effects();
        assert_eq!(gradient(&app).stops()[0].1, red);

        click_color(&mut app, red);
        let picked: Vec<_> = app
            .model()
            .selection
            .parts()
            .iter()
            .map(|part| part.0)
            .collect();
        assert_eq!(picked.len(), 2);
        let expected = colors_of(&app, gradient(&app), &picked);
        let asked = asked(&mut app).expect("the keys had other colors");
        assert!(expected.iter().all(|(part, color)| asked[part] == *color));
    }
}

#[test]
fn held_enter_takes_the_color_of_a_key_and_picks_nothing() {
    for is_controlled in KEYBOARDS {
        let mut app = app(is_controlled);
        click_key(&mut app, 3);
        let take = app.strings().take_color;
        app.click(take);
        let map = app.program.root().clickable_ids().into_iter();
        let map = map.max_by(|&one, &other| {
            let area = |id| {
                let rect = app.program.root().find(id).unwrap().rect();
                rect.width * rect.height
            };
            area(one).total_cmp(&area(other))
        });
        app.focus_element(map.unwrap());
        app.key(Key::Right);
        app.key(Key::Activate);
        assert_eq!(app.model().takes_color, None);
        let picked = app.model().selection.parts().clone();
        app.event(InputEvent::KeyRepeat(Key::Activate));
        assert_eq!(app.model().selection.parts(), &picked, "{is_controlled}");
    }
}

#[test]
fn view_stays_what_the_user_chose() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let strings = app.strings();
        app.click(strings.theme_forest);
        app.click_undo();
        assert_eq!(app.model().blend.fill, Some(KeysFill::Blend));
        assert!(button(&app, BlendChange::Add).is_some(), "{is_controlled}");
        for theme in [strings.theme_sunset, strings.theme_forest] {
            app.click(theme);
            app.click(strings.stored_one_color);
            assert_eq!(app.model().blend.fill, Some(KeysFill::OneColor));
            assert_eq!(button(&app, BlendChange::Add), None, "{is_controlled}");
            assert!(!app.shows(strings.effect_direction), "{is_controlled}");
        }
    }
}

#[test]
fn blend_that_comes_back_with_undo_has_its_bar() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let strings = app.strings();
        app.click(strings.stored_one_color);
        app.click_undo();
        assert_eq!(marked(&app), [strings.theme_sunset], "{is_controlled}");
        assert!(button(&app, BlendChange::Add).is_some(), "{is_controlled}");

        // One key of the blend can still get a color of its own.
        app.worker(Msg::Drawing(DrawingMsg::Pick(MapPick::Part(3))));
        app.click(strings.stored_one_color);
        assert_eq!(button(&app, BlendChange::Add), None, "{is_controlled}");
    }
}

/// Tells whether the last effects write the preferences.
fn saves(app: &mut TestApp) -> bool {
    matches!(
        app.effects().last(),
        Some(Effect::UpdateControl(..) | Effect::ChangeKeyColors { saves: true, .. })
    )
}

#[test]
fn undo_goes_back_to_a_theme_that_is_not_the_last_one() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let strings = app.strings();
        click_change(&mut app, BlendChange::Direction(GradientDirection::Down));
        let stop = BlendChange::Bar(BarChange::Choose(2));
        let target = target_of_blend(&app);
        app.worker(fill(&target, stop));
        let before = app.model().blend.clone();
        app.click(strings.theme_forest);
        app.effects();

        app.click_undo();

        assert!(saves(&mut app), "{is_controlled}");
        assert_eq!(marked(&app), [strings.theme_sunset], "{is_controlled}");
        let sunset = GradientTheme::Sunset.gradient(GradientDirection::Down);
        assert_eq!(gradient(&app), &sunset, "{is_controlled}");
        assert_eq!(app.model().blend, before, "{is_controlled}");
        assert!(button(&app, BlendChange::Add).is_some(), "{is_controlled}");
    }
}

#[test]
fn undo_takes_a_moved_color_of_the_blend_back() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let strings = app.strings();
        let sunset = gradient(&app).clone();
        let target = target_of_blend(&app);
        app.worker(fill(&target, BlendChange::Bar(BarChange::Move(1, 30))));
        let moved = gradient(&app).clone();
        assert_ne!(moved, sunset);
        app.click(strings.theme_forest);
        app.effects();

        app.click_undo();
        assert!(saves(&mut app), "{is_controlled}");
        assert_eq!(gradient(&app), &moved, "{is_controlled}");
        assert_eq!(marked(&app), [strings.theme_own], "{is_controlled}");
        assert!(button(&app, BlendChange::Add).is_some(), "{is_controlled}");

        app.click_undo();
        assert!(saves(&mut app), "{is_controlled}");
        assert_eq!(gradient(&app), &sunset, "{is_controlled}");
        assert_eq!(marked(&app), [strings.theme_sunset], "{is_controlled}");
    }
}

/// Returns the keys that the picker of the blend is for.
fn target_of_blend(app: &TestApp) -> ColorTarget {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    ids.find_map(|id| match root.message(id) {
        Some(Msg::Fill(fill)) => Some(fill.target.clone()),
        _ => None,
    })
    .expect("a picture")
}

/// Returns the message for `change`, done.
fn fill(target: &ColorTarget, change: BlendChange) -> Msg {
    Msg::Fill(FillMsg {
        target: target.clone(),
        change,
        how: Picking::Released,
    })
}

#[test]
fn picture_chosen_last_decides_for_the_next_keys_too() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let strings = app.strings();
        let blend = gradient(&app).clone();
        app.click("WASD");
        app.click(strings.stored_one_color);
        click_color(&mut app, RED);
        app.effects();
        let next = if is_controlled {
            strings.group_edge
        } else {
            strings.group_digits
        };
        app.click(next);
        assert_eq!(marked(&app), [""; 0], "{is_controlled}: several colors");

        click_color(&mut app, RED);

        let asked = asked(&mut app).expect("the keys had other colors");
        let picked = app.model().selection.parts();
        assert_eq!(picked.len(), if is_controlled { 44 } else { 10 });
        assert!(picked.iter().all(|part| asked[part] == RED));
        assert_eq!(gradient(&app), &blend, "{is_controlled}");
        assert_eq!(marked(&app), [strings.stored_one_color]);
    }
}

#[test]
fn one_key_always_gets_one_color() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let strings = app.strings();
        let blend = gradient(&app).clone();
        let mut expected = colors_of(&app, &blend, &[]);
        let part = app.model().device_views[0].layout.unwrap().parts().nth(3);
        let part = part.unwrap().id;
        click_key(&mut app, 3);
        assert_eq!(marked(&app), [strings.stored_one_color], "{is_controlled}");
        assert_eq!(button(&app, BlendChange::Add), None, "{is_controlled}");
        app.deselect();
        assert_eq!(marked(&app), [strings.theme_sunset], "{is_controlled}");
        assert!(button(&app, BlendChange::Add).is_some(), "{is_controlled}");

        click_key(&mut app, 3);
        click_color(&mut app, RED);

        expected.insert(part, RED);
        let asked = asked(&mut app).expect("the key had another color");
        for (part, color) in asked {
            assert_eq!(color, expected[&part], "{is_controlled}: {part:?}");
        }
        assert_eq!(gradient(&app), &blend, "{is_controlled}");
        app.deselect();
        assert!(button(&app, BlendChange::Add).is_some(), "{is_controlled}");
        app.click_undo();
        assert_eq!(marked(&app), [strings.theme_sunset], "{is_controlled}");
    }
}

/// What the user does, with its name.
type Step = (&'static str, fn(&mut TestApp));

#[test]
fn picture_and_picker_agree_after_every_step() {
    for is_controlled in KEYBOARDS {
        let mut app = app(is_controlled);
        let strings = app.strings();
        let steps: [Step; 8] = [
            ("theme", |app| app.click(app.strings().theme_ocean)),
            ("undo", TestApp::click_undo),
            ("theme again", |app| app.click(app.strings().theme_ocean)),
            ("group", |app| app.click("WASD")),
            ("theme on it", |app| app.click(app.strings().theme_lava)),
            ("one color", |app| app.click(app.strings().stored_one_color)),
            ("undo there", TestApp::click_undo),
            ("nothing", TestApp::deselect),
        ];
        for (name, step) in steps {
            step(&mut app);
            let has_bar = button(&app, BlendChange::Add).is_some();
            for picture in marked(&app) {
                let is_blend = picture != strings.stored_one_color;
                assert_eq!(is_blend, has_bar, "{is_controlled}, {name}: {picture}");
            }
        }
    }
}

#[test]
fn color_on_the_picture_is_no_color_used_last() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);

        app.click(app.strings().stored_one_color);

        assert!(asked(&mut app).is_some(), "it paints");
        assert_eq!(app.model().preferences.last_colors, [], "{is_controlled}");
    }
}

#[test]
fn picture_of_a_theme_fills_the_keys_with_one_click() {
    for is_controlled in KEYBOARDS {
        let mut app = app(is_controlled);
        let strings = app.strings();
        assert_eq!(marked(&app), [strings.stored_one_color], "{is_controlled}");

        app.click(strings.theme_ocean);

        let ocean = GradientTheme::Ocean.gradient(GradientDirection::Across);
        let expected = colors_of(&app, &ocean, &[]);
        // It panics unless that is the only work.
        assert_eq!(asked(&mut app), Some(expected), "{is_controlled}");
        assert_eq!(marked(&app), [strings.theme_ocean], "{is_controlled}");

        // A key alone has one color, and more of them show only a part of the theme.
        click_key(&mut app, 3);
        assert_eq!(marked(&app), [strings.stored_one_color], "{is_controlled}");
        click_key(&mut app, 40);
        assert_eq!(marked(&app), [""; 0], "{is_controlled}");
    }
}

#[test]
fn picture_of_one_color_paints_the_color_it_shows() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let one_color = app.strings().stored_one_color;
        let layout = app.model().device_views[0].layout.unwrap();
        let mut parts = layout.parts();
        let a = parts.position(|part| part.id == PartId(4)).unwrap();
        click_key(&mut app, a);
        let before = drawn(&app);
        app.click(one_color);
        assert_eq!(app.effects(), [], "a key alone has that color already");
        assert_eq!(drawn(&app), before, "{is_controlled}");

        click_key(&mut app, a + 5);
        let before = drawn(&app);
        let picture = picture_of_one_color(&app);

        app.click(one_color);

        let asked = asked(&mut app).expect("the keys had two colors");
        let picked = app.model().selection.parts();
        assert_eq!(picked.len(), 2);
        assert!(picked.iter().all(|part| asked[part] == picture));
        app.click_undo();
        assert_eq!(drawn(&app), before, "{is_controlled}");
    }
}

/// Returns the color of the picture "One color".
fn picture_of_one_color(app: &TestApp) -> RgbColor {
    let (_, name, _) = pictures(app)[0];
    let above = Point::new(name.center().x, name.y - 20.0);
    let painted = app.painted();
    let mut calls = painted.calls().iter().rev();
    let color = calls.find_map(|call| match call {
        DrawCall::FillRect {
            rect,
            fill: Fill::Solid(color),
            ..
        } if (rect.x - above.x).abs() < 10.0 && (rect.y - above.y).abs() < 10.0 => Some(*color),
        _ => None,
    });
    let color = color.expect("a key on the picture");
    RgbColor::new(color.r, color.g, color.b)
}

#[test]
fn equal_colors_of_a_blend_keep_the_bar() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        click_change(&mut app, BlendChange::Remove);
        assert_eq!(gradient(&app).stops().len(), 2);
        for index in [0, 1] {
            let at = f32::from(gradient(&app).stops()[index].0) / 100.0;
            let stop = point_on(&app, bar(&app), at, 0.5);
            app.click_at(stop);
            app.effects();
            click_color(&mut app, RED);
        }
        assert!(
            gradient(&app)
                .stops()
                .iter()
                .all(|&(_, color)| color == RED)
        );
        let asked = asked(&mut app).unwrap();
        assert!(asked.values().all(|&color| color == RED));

        // The slider of the brightness is above the pictures.
        let bar = app.program.root().find(bar(&app)).unwrap().rect();
        assert!(bar.y > pictures(&app)[0].1.bottom(), "{is_controlled}");
        assert!(button(&app, BlendChange::Add).is_some(), "{is_controlled}");
    }
}

#[test]
fn pictures_do_nothing_while_the_keyboard_is_away() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let mut asleep = app.model().device_views[0].clone();
        asleep.connection = None;
        app.worker(Msg::DevicesChanged(vec![asleep]));
        app.effects();
        let pictures = pictures(&app);
        assert_eq!(pictures.len(), 6, "{is_controlled}");
        for (name, place, _) in pictures {
            app.click_at(place.center());
            assert_eq!(app.effects(), [], "{name}");
        }
        let root = app.program.root();
        let mut ids = root.clickable_ids().into_iter();
        let is_off = |id| !matches!(root.message(id), Some(Msg::Fill(_) | Msg::PickColor { .. }));
        assert!(ids.all(is_off), "{is_controlled}");
    }
}

#[test]
fn keyboard_that_takes_nothing_gets_no_blend() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let strings = app.strings();
        let theme = app.clickables(strings.theme_ocean)[0].0;
        let theme = app.program.root().message(theme).cloned().unwrap();
        let mut asleep = app.model().device_views[0].clone();
        asleep.connection = None;
        app.worker(Msg::DevicesChanged(vec![asleep]));
        app.effects();
        let before = gradient(&app).clone();
        app.worker(theme);
        assert_eq!(app.effects(), [], "{is_controlled}");
        assert_eq!(gradient(&app), &before);
    }
}

#[test]
fn color_of_a_clicked_key_goes_to_what_is_colored_and_picks_nothing() {
    let red = RgbColor::new(0xFF, 0, 0);
    for is_controlled in KEYBOARDS {
        // Key 7 is red, and key 3 is picked.
        let mut app = app(is_controlled);
        let strings = app.strings();
        click_key(&mut app, 7);
        click_color(&mut app, red);
        click_key(&mut app, 7);
        click_key(&mut app, 3);
        app.effects();
        let picked = app.model().selection.parts().clone();

        let colors = Theme::dark().colors;
        assert_eq!(app.fill_below(strings.take_color), colors.control);
        let button = |app: &TestApp, name| {
            let id = app.clickables(name)[0].0;
            app.program.root().find(id).unwrap().rect()
        };
        let place = button(&app, strings.take_color);
        app.click(strings.take_color);
        app.event(InputEvent::PointerLeft);
        assert_eq!(button(&app, strings.take_color_hint), place);
        assert_eq!(app.fill_below(strings.take_color_hint), colors.accent);
        assert!(app.shows(strings.take_color_hint), "{is_controlled}");
        click_key(&mut app, 7);
        assert!(!app.shows(strings.take_color_hint), "only one click");
        assert_eq!(app.model().selection.parts(), &picked);
        let taken = asked(&mut app).unwrap();
        assert!(picked.iter().all(|part| taken[part] == red));

        // The chosen color of a blend, which needs several keys.
        click_key(&mut app, 4);
        let picked = app.model().selection.parts().clone();
        app.click(strings.theme_sunset);
        app.click(strings.take_color);
        click_key(&mut app, 7);
        assert_eq!(gradient(&app).stops()[0], (0, red), "{is_controlled}");
        assert_eq!(app.model().selection.parts(), &picked);
        app.click_undo();
        app.click_undo();
        app.effects();
    }
}

#[test]
fn taking_a_color_ends_without_one() {
    let ways: [fn(&mut TestApp); 7] = [
        |app| app.key(Key::Escape),
        |app| app.click(app.strings().take_color_hint),
        |app| app.deselect(),
        |app| app.click(app.strings().effect),
        |app| app.click(app.strings().stored_one_color),
        |app| app.worker(Msg::ShowPage(Page::Settings)),
        |app| {
            let mut asleep = app.model().device_views[0].clone();
            asleep.connection = None;
            app.worker(Msg::DevicesChanged(vec![asleep]));
        },
    ];
    for is_controlled in KEYBOARDS {
        for (number, end) in ways.into_iter().enumerate() {
            let mut app = app(is_controlled);
            click_key(&mut app, 3);
            let take = app.strings().take_color;
            app.click(take);
            app.effects();
            assert!(app.model().takes_color.is_some());

            end(&mut app);

            assert_eq!(app.model().takes_color, None, "{is_controlled}, {number}");
            let effects = app.effects();
            let writes = effects
                .iter()
                .filter(|effect| **effect != Effect::ReadStartBlock);
            assert_eq!(writes.count(), 0, "{is_controlled}, {number}: {effects:?}");
            let keeps_pick = number != 2;
            assert_eq!(!app.model().selection.parts().is_empty(), keeps_pick);
        }
    }
}

#[test]
fn frame_on_the_drawing_takes_no_color() {
    let mut app = app(true);
    let take = app.strings().take_color;
    app.click(take);
    let frame = MapPick::Frame {
        start: None,
        parts: vec![1, 2],
    };
    app.worker(Msg::Drawing(DrawingMsg::Pick(frame)));
    assert!(app.model().takes_color.is_some());
    assert!(app.model().selection.parts().is_empty());
}

/// Clicks the key with this number on the drawing.
fn click_key(app: &mut TestApp, index: usize) {
    app.worker(Msg::Drawing(DrawingMsg::Pick(MapPick::Part(index))));
}

/// The parts of W, A, S and D.
const WASD: [PartId; 4] = [PartId(26), PartId(4), PartId(22), PartId(7)];

/// The colors of all keys.
type Colors = BTreeMap<PartId, RgbColor>;

/// Starts the app with the first theme over all keys but W, A, S and D, which are red.
/// Returns the colors of the keys too.
fn app_with_own_keys(is_controlled: bool) -> (TestApp, Colors) {
    let mut app = app_with_blend(is_controlled);
    let mut colors = colors_of(&app, gradient(&app), &[]);
    paint_wasd(&mut app, is_controlled, RED);
    colors.extend(WASD.map(|part| (part, RED)));
    (app, colors)
}

/// Gives W, A, S and D `color` while nothing is picked.
fn paint_wasd(app: &mut TestApp, is_controlled: bool, color: RgbColor) {
    let target = target_of(app, is_controlled, &WASD);
    app.worker(Msg::PickColor {
        target,
        color: Picked::Exact(color),
        how: Picking::Released,
    });
    app.effects();
}

/// Returns what a color for `parts` is for, as if they were picked.
fn target_of(app: &TestApp, is_controlled: bool, parts: &[PartId]) -> ColorTarget {
    let device = app.model().device_views[0].key;
    let parts = Arc::new(parts.iter().copied().collect());
    let place = if is_controlled {
        let profiles = app.model().preferences.control_profiles(device);
        ColorPlace::Parts(profiles.active(), parts)
    } else {
        ColorPlace::StoredKeys(parts)
    };
    ColorTarget { device, place }
}

/// Clicks a ready color while nothing is picked, and notes what the keys of `colors` get.
fn fill_with(app: &mut TestApp, colors: &mut Colors, color: RgbColor) {
    click_color(app, color);
    colors.extend(asked(app).expect("the keys had another color"));
}

/// Returns the parts of the keyboard in the order of its drawing.
fn all_parts(app: &TestApp) -> Vec<PartId> {
    let layout = app.model().device_views[0].layout.unwrap();
    layout.parts().map(|part| part.id).collect()
}

/// Starts the app with one color on every key, and returns the colors too.
fn app_with_one_color(is_controlled: bool, color: RgbColor) -> (TestApp, Colors) {
    let mut app = app(is_controlled);
    click_color(&mut app, color);
    app.effects();
    let parts = all_parts(&app).into_iter();
    let colors = parts.map(|part| (part, color)).collect();
    (app, colors)
}

/// Tells whether exactly the keys of `own` have `color`, and the others have not.
fn only_have(colors: &Colors, own: &[PartId], color: RgbColor) -> bool {
    let mut all = colors.iter();
    all.all(|(part, &shown)| (shown == color) == own.contains(part))
}

/// Clicks the picture or button `name` and returns what the keyboard was asked for. The
/// colors on a keyboard that MyGearPanel controls are those of all keys.
fn asked_by(app: &mut TestApp, name: &str) -> Colors {
    app.click(name);
    asked(app).expect("the keys had other colors")
}

/// Returns the colors on the drawing of W, A, S and D.
fn drawn_wasd(app: &TestApp) -> [Color; 4] {
    ["W", "A", "S", "D"].map(|name| {
        let painted = app.painted();
        let color = painted.calls().iter().find_map(|call| match call {
            DrawCall::Text { text, style, .. } if text == name => Some(style.color),
            _ => None,
        });
        color.expect("the key is drawn")
    })
}

#[test]
fn theme_keeps_the_keys_with_an_own_color() {
    for is_controlled in KEYBOARDS {
        let (mut app, _) = app_with_own_keys(is_controlled);
        let strings = app.strings();
        assert_eq!(marked(&app), [strings.theme_sunset], "{is_controlled}");

        let asked = asked_by(&mut app, strings.theme_lava);

        let lava = GradientTheme::Lava.gradient(GradientDirection::Across);
        let mut expected = colors_of(&app, &lava, &[]);
        if is_controlled {
            expected.extend(WASD.map(|part| (part, RED)));
        } else {
            expected.retain(|part, _| !WASD.contains(part));
        }
        assert_eq!(asked, expected, "{is_controlled}");
        assert_eq!(marked(&app), [strings.theme_lava], "{is_controlled}");
        assert_eq!(gradient(&app), &lava, "{is_controlled}");
    }
}

#[test]
fn one_color_keeps_them_too() {
    let blue = RgbColor::new(0x00, 0x55, 0xFF);
    for is_controlled in KEYBOARDS {
        let (mut app, mut expected) = app_with_own_keys(is_controlled);
        app.click(app.strings().stored_one_color);
        app.effects();

        click_color(&mut app, blue);

        let asked = asked(&mut app).expect("the keys had another color");
        for (part, color) in &mut expected {
            *color = if WASD.contains(part) { RED } else { blue };
        }
        if !is_controlled {
            expected.retain(|part, _| !WASD.contains(part));
        }
        assert_eq!(asked, expected, "{is_controlled}");
        assert_eq!(marked(&app), [app.strings().stored_one_color]);
        click_color(&mut app, blue);
        assert_eq!(app.effects(), [], "{is_controlled}: they have it");

        if is_controlled {
            let text = app.model().preferences.to_text();
            let read = Preferences::parse(&text);
            let config = read.control_config(app.model().device_views[0].key);
            assert!(
                expected
                    .iter()
                    .all(|(&part, &color)| config.color_of(part) == color)
            );
        }
    }
}

#[test]
fn clear_own_keys_gives_them_the_fill() {
    for is_controlled in KEYBOARDS {
        let (mut app, with_own) = app_with_own_keys(is_controlled);
        let clear = app.strings().clear_own_keys;
        let before = drawn_wasd(&app);

        let asked = asked_by(&mut app, clear);

        let mut colors = with_own.clone();
        colors.extend(asked.clone());
        assert_eq!(colors, colors_of(&app, gradient(&app), &[]));
        assert_eq!(asked.len(), if is_controlled { colors.len() } else { 4 });
        assert!(!can_clear(&app), "{is_controlled}");

        app.click_undo();
        colors.extend(self::asked(&mut app).unwrap());
        assert_eq!(colors, with_own, "{is_controlled}");
        assert_eq!(drawn_wasd(&app), before, "{is_controlled}");
        assert!(can_clear(&app), "{is_controlled}");
    }
}

#[test]
fn clear_own_keys_gives_them_the_one_color_of_the_rest() {
    for is_controlled in KEYBOARDS {
        let mut app = app(is_controlled);
        click_color(&mut app, STORED);
        paint_wasd(&mut app, is_controlled, RED);
        let clear = app.strings().clear_own_keys;

        let asked = asked_by(&mut app, clear);

        assert!(WASD.iter().all(|part| asked[part] == STORED));
        assert!(!can_clear(&app), "{is_controlled}");
    }
}

#[test]
fn picked_keys_get_the_color_also_if_they_have_an_own_one() {
    let blue = RgbColor::new(0x00, 0x55, 0xFF);
    for is_controlled in KEYBOARDS {
        let (mut app, _) = app_with_own_keys(is_controlled);
        app.click("WASD");
        assert!(!can_clear(&app), "{is_controlled}");
        // The picture chosen last is a theme.
        app.click(app.strings().stored_one_color);
        app.effects();
        click_color(&mut app, blue);
        let asked = asked(&mut app).expect("they were red");
        assert!(WASD.iter().all(|part| asked[part] == blue));

        let theme = app.strings().theme_lava;
        let asked = asked_by(&mut app, theme);
        let lava = GradientTheme::Lava.gradient(GradientDirection::Across);
        let expected = colors_of(&app, &lava, &WASD.map(|part| part.0));
        assert!(expected.iter().all(|(part, color)| asked[part] == *color));
    }
}

#[test]
fn colors_without_a_common_fill_are_all_replaced() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let strings = app.strings();
        assert!(!app.shows(strings.changes_all_keys), "{is_controlled}");
        give_different_colors(&mut app, is_controlled);
        assert!(app.shows(strings.changes_all_keys), "{is_controlled}");
        assert!(!app.shows(strings.clear_own_keys), "{is_controlled}");

        let asked = asked_by(&mut app, strings.theme_lava);

        let lava = GradientTheme::Lava.gradient(GradientDirection::Across);
        assert_eq!(asked, colors_of(&app, &lava, &[]), "{is_controlled}");
        assert!(!app.shows(strings.changes_all_keys), "{is_controlled}");
    }
}

/// Gives every key another color, on a keyboard that shows the blend and stores the colors as
/// if another program did it.
fn give_different_colors(app: &mut TestApp, is_controlled: bool) {
    let mut keyboard = app.model().device_views[0].clone();
    let parts = keyboard.layout.unwrap().parts().zip(0..);
    let colors = parts.map(|(part, level)| (part.id, RgbColor::new(level, 1, 2)));
    if is_controlled {
        let change = ControlChange::PaintEach(colors.collect());
        app.worker(Msg::ChangeControl(keyboard.key, change));
    } else {
        keyboard.key_colors = Some(colors.collect());
        let blend = colors_of(app, gradient(app), &[]).into_iter().collect();
        app.worker(Msg::KeyColorsTaken(keyboard.key, blend));
        app.worker(Msg::DevicesChanged(vec![keyboard]));
    }
    app.effects();
}

#[test]
fn undo_after_painting_more_than_half_brings_back_the_exact_map() {
    let blue = RgbColor::new(0x00, 0x55, 0xFF);
    for is_controlled in KEYBOARDS {
        let mut app = app(is_controlled);
        click_color(&mut app, blue);
        app.effects();
        let layout = app.model().device_views[0].layout.unwrap();
        let count = layout.parts().count();
        for index in 0..=count / 2 {
            click_key(&mut app, index);
        }
        click_color(&mut app, RED);
        app.deselect();
        app.effects();
        let parts = layout.parts().map(|part| part.id).enumerate();
        let color = |index| if index <= count / 2 { RED } else { blue };
        let before: Colors = parts.map(|(index, part)| (part, color(index))).collect();

        let mut colors = before.clone();
        let lava = app.strings().theme_lava;
        colors.extend(asked_by(&mut app, lava));
        let kept = colors.values().filter(|&&color| color == RED).count();
        assert_eq!(kept, count / 2 + 1, "blue is still the fill");
        app.click_undo();

        colors.extend(asked(&mut app).unwrap());
        assert_eq!(colors, before, "{is_controlled}");
    }
}

#[test]
fn line_for_own_keys_keeps_its_room() {
    for is_controlled in KEYBOARDS {
        for window in WINDOWS {
            for language in Language::ALL {
                let start = || {
                    let mut app = app_with_blend(is_controlled);
                    app.worker(Msg::SetLanguage(language));
                    app.program.resize(window, &mut app.canvas);
                    app
                };
                let what = format!("{is_controlled}, {window:?}, {language:?}");
                let app = start();
                let nothing = fill_places(&app);
                let clear = app.strings().clear_own_keys;
                let place = text_place(&app, clear);
                assert!(!can_clear(&app), "{what}");

                let mut app = start();
                paint_wasd(&mut app, is_controlled, RED);
                assert_eq!(fill_places(&app), nothing, "{what}: own keys");
                assert_eq!(text_place(&app, clear), place, "{what}");
                assert!(can_clear(&app), "{what}");

                let mut app = start();
                give_different_colors(&mut app, is_controlled);
                assert_eq!(app.model().blend.fill, Some(KeysFill::Blend));
                assert_eq!(fill_places(&app), nothing, "{what}: no common fill");
            }
        }
    }
}

/// Returns where the pictures, the directions, the buttons beside the bar and the field are.
fn fill_places(app: &TestApp) -> Vec<Rect> {
    let root = app.program.root();
    let mut ids = root.clickable_ids();
    ids.retain(|&id| match root.message(id) {
        Some(Msg::Fill(fill)) => fill.change != BlendChange::ClearOwnKeys,
        _ => false,
    });
    ids.push(field(app));
    let place = |id| root.find(id).unwrap().rect();
    ids.into_iter().map(place).collect()
}

#[test]
fn line_for_own_keys_stands_below_the_pictures_at_the_left() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let below = pictures(&app)[4].1.bottom();
        paint_wasd(&mut app, is_controlled, RED);
        let button = place_of(&app, app.strings().clear_own_keys);
        assert!(button.y > below, "{is_controlled}");
        assert!(button.width < 240.0, "{is_controlled}: {button:?}");
        let direction = text_place(&app, app.strings().effect_direction);
        assert!(button.bottom() < direction.y, "{is_controlled}");

        let mut app = app_with_blend(is_controlled);
        give_different_colors(&mut app, is_controlled);
        let text = text_place(&app, app.strings().changes_all_keys);
        assert!((text.x - button.x).abs() < 1.0, "{is_controlled}: {text:?}");
        let off = text.center().y - button.center().y;
        assert!(off.abs() <= 1.0, "{is_controlled}: {off}");
    }
}

#[test]
fn preview_leaves_own_keys_alone() {
    for is_controlled in KEYBOARDS {
        let (mut app, _) = app_with_own_keys(is_controlled);
        let one_color = app.strings().stored_one_color;
        for picture in [None, Some(one_color)] {
            if let Some(picture) = picture {
                app.click(picture);
                app.effects();
            }
            let (own, all) = (drawn_wasd(&app), drawn(&app));
            let green = point_on(&app, field(&app), 120.0 / 359.0, 1.0);

            press(&mut app, green);

            assert_ne!(drawn(&app), all, "{is_controlled}: the others follow");
            assert_eq!(drawn_wasd(&app), own, "{is_controlled}, {picture:?}");
            app.key(Key::Escape);
            release(&mut app, green);
            app.effects();
        }
    }
}

#[test]
fn held_enter_clears_own_keys_and_clicks_nothing_else() {
    for is_controlled in KEYBOARDS {
        let (mut app, _) = app_with_own_keys(is_controlled);
        let clear = app.strings().clear_own_keys;
        let button = app.clickables(clear)[0].0;
        app.focus_element(button);
        app.key(Key::Activate);
        assert!(asked(&mut app).is_some(), "{is_controlled}");
        app.event(InputEvent::KeyRepeat(Key::Activate));
        assert_eq!(app.effects(), [], "{is_controlled}");
        assert!(!can_clear(&app), "{is_controlled}");
    }
}

#[test]
fn theme_of_the_keyboard_is_the_blend_that_changes() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        // The blend used last is another one than the keyboard shows.
        app.click("WASD");
        app.click(app.strings().theme_lava);
        app.deselect();
        app.effects();
        assert_eq!(marked(&app), [app.strings().theme_sunset]);

        click_change(&mut app, BlendChange::Direction(GradientDirection::Down));

        let sunset = GradientTheme::Sunset.gradient(GradientDirection::Down);
        assert_eq!(gradient(&app), &sunset, "{is_controlled}");
        assert_eq!(marked(&app), [app.strings().theme_sunset]);
    }
}

#[test]
fn theme_stays_marked_when_the_keyboard_refuses_to_take_it_back() {
    let mut app = app_with_blend(false);
    let key = app.model().device_views[0].key;
    let ocean = app.strings().theme_ocean;
    let taken = asked_by(&mut app, ocean).into_iter().collect();
    let mut keyboard = app.model().device_views[0].clone();
    keyboard.key_colors = Some(taken);
    app.worker(Msg::DevicesChanged(vec![keyboard.clone()]));
    app.worker(Msg::KeyColorsTaken(key, keyboard.key_colors.unwrap()));
    app.click_undo();
    let refused = asked(&mut app).unwrap().into_iter().collect();

    app.worker(Msg::KeyColorsRefused(key, refused));

    assert_eq!(marked(&app), [ocean]);
}

/// Starts the app with Ocean over all keys.
fn app_with_ocean(is_controlled: bool, window: Size) -> TestApp {
    let mut app = app_with_blend(is_controlled);
    app.program.resize(window, &mut app.canvas);
    let target = target_of_blend(&app);
    app.worker(fill(&target, BlendChange::Theme(GradientTheme::Ocean)));
    app.effects();
    app
}

/// Moves the second color of the blend like the mouse on the bar does. Returns the blend.
fn move_stop(app: &mut TestApp) -> Gradient {
    let target = target_of_blend(app);
    app.worker(fill(&target, BlendChange::Bar(BarChange::Move(1, 30))));
    gradient(app).clone()
}

#[test]
fn own_blend_comes_back_after_a_theme() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_ocean(is_controlled, LARGE_WINDOW);
        let strings = app.strings();
        assert!(!app.shows(strings.theme_own), "{is_controlled}");
        let moved = move_stop(&mut app);
        assert_eq!(marked(&app), [strings.theme_own], "{is_controlled}");
        app.click(strings.theme_lava);
        assert_eq!(marked(&app), [strings.theme_lava], "{is_controlled}");
        click_change(&mut app, BlendChange::Direction(GradientDirection::Down));
        app.effects();

        let asked = asked_by(&mut app, strings.theme_own);

        let moved = moved.directed(GradientDirection::Down);
        assert_eq!(asked, colors_of(&app, &moved, &[]), "{is_controlled}");
        assert_eq!(gradient(&app), &moved, "{is_controlled}");
        assert_eq!(marked(&app), [strings.theme_own], "{is_controlled}");
        assert_eq!(pictures(&app).last().unwrap().0, strings.theme_own);
    }
}

#[test]
fn own_picture_moves_neither_the_bar_nor_the_field() {
    for is_controlled in KEYBOARDS {
        for window in WINDOWS {
            let mut app = app_with_ocean(is_controlled, window);
            let places = |app: &TestApp| {
                [bar(app), field(app)].map(|id| app.program.root().find(id).unwrap().rect())
            };
            let before = places(&app);

            move_stop(&mut app);

            assert!(app.model().preferences.own_gradient.is_some());
            assert!(own_picture(&app).is_some(), "{is_controlled}, {window:?}");
            assert_eq!(places(&app), before, "{is_controlled}, {window:?}");
        }
    }
}

/// Returns the picture of the own blend.
fn own_picture(app: &TestApp) -> Option<WidgetId> {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    ids.find(
        |&id| matches!(root.message(id), Some(Msg::Fill(fill)) if fill.change == BlendChange::Own),
    )
}

#[test]
fn undo_takes_the_own_blend_back() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_ocean(is_controlled, LARGE_WINDOW);
        let strings = app.strings();
        let ocean = gradient(&app).clone();
        let first = move_stop(&mut app);
        let target = target_of_blend(&app);
        app.worker(fill(&target, BlendChange::Bar(BarChange::Move(1, 60))));
        app.effects();

        app.click_undo();
        assert_eq!(app.model().preferences.own_gradient, Some(first));
        app.click_undo();

        assert!(saves(&mut app), "{is_controlled}");
        assert!(!app.shows(strings.theme_own), "{is_controlled}");
        assert_eq!(marked(&app), [strings.theme_ocean], "{is_controlled}");
        assert_eq!(gradient(&app), &ocean, "{is_controlled}");
        let preferences = &app.model().preferences;
        assert_eq!(preferences.own_gradient, None, "{is_controlled}");
        assert_eq!(&Preferences::parse(&preferences.to_text()), preferences);
    }
}

#[test]
fn own_blend_on_the_keys_is_found_after_another_one_was_used() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_ocean(is_controlled, LARGE_WINDOW);
        let strings = app.strings();
        let moved = move_stop(&mut app);
        app.click("WASD");
        app.click(strings.theme_lava);
        app.deselect();

        assert_ne!(gradient(&app), &moved, "{is_controlled}");
        assert_eq!(marked(&app), [strings.theme_own], "{is_controlled}");
        assert!(can_clear(&app), "{is_controlled}");
    }
}

const BLUE: RgbColor = RgbColor::new(0x00, 0x55, 0xFF);
const DARK: RgbColor = RgbColor::new(0, 0, 0);
const WHITE: RgbColor = RgbColor::new(0xFF, 0xFF, 0xFF);

#[test]
fn step_through_the_color_of_own_keys_leaves_them() {
    for is_controlled in KEYBOARDS {
        let (mut app, mut colors) = app_with_one_color(is_controlled, BLUE);
        paint_wasd(&mut app, is_controlled, DARK);
        colors.extend(WASD.map(|part| (part, DARK)));

        // The strip goes from the full color to black and back.
        for key in [Key::Home, Key::End] {
            app.focus_element(strip(&app));
            app.key(key);
            colors.extend(asked(&mut app).unwrap_or_default());
            if colors.values().all(|&color| color == DARK) {
                assert!(app.shows(app.strings().whole_keyboard), "one color");
                assert!(can_clear(&app));
            }
        }
        assert!(only_have(&colors, &WASD, DARK), "{is_controlled}");

        // Also a ready color that is the one of the own keys.
        fill_with(&mut app, &mut colors, DARK);
        fill_with(&mut app, &mut colors, RED);
        assert!(only_have(&colors, &WASD, DARK), "{is_controlled}");
        app.click_undo();
        app.effects();
        colors.extend(colors.clone().into_keys().map(|part| (part, DARK)));
        fill_with(&mut app, &mut colors, WHITE);
        assert!(only_have(&colors, &WASD, DARK), "{is_controlled}: undo");
    }
}

#[test]
fn steps_on_the_field_and_the_bar_leave_own_keys() {
    for is_controlled in KEYBOARDS {
        let (mut app, mut colors) = app_with_own_keys(is_controlled);
        for element in [bar, field, strip] {
            for key in [Key::Right, Key::Right, Key::Left, Key::Down, Key::Up] {
                app.focus_element(element(&app));
                app.key(key);
                colors.extend(asked(&mut app).unwrap_or_default());
            }
        }
        assert!(only_have(&colors, &WASD, RED), "{is_controlled}");
        assert_ne!(gradient(&app), &Gradient::default(), "{is_controlled}");
    }
}

#[test]
fn many_own_keys_outlive_one_color_after_a_theme() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let mut colors = colors_of(&app, gradient(&app), &[]);
        let own = all_parts(&app);
        let own = &own[..own.len() * 6 / 10];
        app.worker(Msg::PickColor {
            target: target_of(&app, is_controlled, own),
            color: Picked::Exact(RED),
            how: Picking::Released,
        });
        colors.extend(asked(&mut app).unwrap());
        let one_color = app.strings().stored_one_color;
        colors.extend(asked_by(&mut app, one_color));

        fill_with(&mut app, &mut colors, BLUE);

        assert!(only_have(&colors, own, RED), "{is_controlled}");
        assert!(can_clear(&app), "{is_controlled}");
    }
}

#[test]
fn changed_theme_stays_the_fill_under_a_theme_on_a_few_keys() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        click_color(&mut app, RED);
        let mut colors = colors_of(&app, gradient(&app), &[]);
        app.click("WASD");
        app.effects();
        let lava = app.strings().theme_lava;
        colors.extend(asked_by(&mut app, lava));
        // Now neither the blend used last nor the own one is that of the whole keyboard.
        let picked = target_of(&app, is_controlled, &WASD);
        app.worker(fill(&picked, BlendChange::Bar(BarChange::Move(1, 30))));
        colors.extend(asked(&mut app).unwrap());
        app.deselect();
        let strings = app.strings();
        assert!(can_clear(&app), "{is_controlled}");
        let before = colors.clone();

        colors.extend(asked_by(&mut app, strings.theme_neon));

        let neon = GradientTheme::Neon.gradient(GradientDirection::Across);
        let mut expected = colors_of(&app, &neon, &[]);
        expected.extend(WASD.map(|part| (part, before[&part])));
        assert_eq!(colors, expected, "{is_controlled}");
    }
}

#[test]
fn theme_on_many_picked_keys_is_not_the_fill() {
    for is_controlled in KEYBOARDS {
        let (mut app, mut colors) = app_with_one_color(is_controlled, BLUE);
        let own = &all_parts(&app)[..43];
        let target = target_of(&app, is_controlled, own);
        app.worker(fill(&target, BlendChange::Theme(GradientTheme::Lava)));
        colors.extend(asked(&mut app).unwrap());
        assert_eq!(marked(&app), [app.strings().stored_one_color]);

        fill_with(&mut app, &mut colors, WHITE);

        let mut all = colors.iter();
        assert!(all.all(|(part, &color)| (color == WHITE) != own.contains(part)));
    }
}

#[test]
fn key_in_the_color_of_the_fill_is_no_own_key_any_more() {
    for is_controlled in KEYBOARDS {
        let (mut app, mut colors) = app_with_one_color(is_controlled, BLUE);
        paint_wasd(&mut app, is_controlled, RED);
        colors.extend(WASD.map(|part| (part, RED)));
        app.click("W");
        fill_with(&mut app, &mut colors, BLUE);
        app.deselect();

        fill_with(&mut app, &mut colors, WHITE);

        assert!(only_have(&colors, &WASD[1..], RED), "{is_controlled}");
        assert_eq!(colors[&WASD[0]], WHITE, "{is_controlled}");
    }
}

#[test]
fn cleared_own_keys_follow_the_next_fill() {
    for is_controlled in KEYBOARDS {
        let (mut app, mut colors) = app_with_one_color(is_controlled, BLUE);
        paint_wasd(&mut app, is_controlled, RED);
        colors.extend(WASD.map(|part| (part, RED)));
        // Now they have the color of the others.
        fill_with(&mut app, &mut colors, RED);
        let clear = app.strings().clear_own_keys;
        app.click(clear);
        app.effects();
        assert!(!can_clear(&app), "{is_controlled}");

        fill_with(&mut app, &mut colors, WHITE);
        assert!(colors.values().all(|&color| color == WHITE));
    }
}

#[test]
fn colors_changed_elsewhere_are_told_anew() {
    for is_controlled in KEYBOARDS {
        let (mut app, _) = app_with_own_keys(is_controlled);
        // The keyboard has taken the red keys too.
        let key = app.model().device_views[0].key;
        let red = WASD.map(|part| (part, RED)).into_iter().collect();
        app.worker(Msg::KeyColorsTaken(key, red));

        give_different_colors(&mut app, is_controlled);

        let strings = app.strings();
        assert!(app.shows(strings.changes_all_keys), "{is_controlled}");
        assert!(!app.shows(strings.clear_own_keys), "{is_controlled}");
    }
}

#[test]
fn own_keys_belong_to_the_profile_and_outlive_a_look_at_another() {
    let (mut app, mut colors) = app_with_one_color(true, BLUE);
    let key = app.model().device_views[0].key;
    app.worker(Msg::Profile(key, ProfileMsg::Add));
    click_color(&mut app, BLUE);
    paint_wasd(&mut app, true, DARK);
    let (first, second) = (ProfileMsg::Choose(0), ProfileMsg::Choose(1));
    app.worker(Msg::Profile(key, first));
    app.worker(Msg::Profile(key, second));
    app.effects();
    colors.extend(WASD.map(|part| (part, DARK)));
    fill_with(&mut app, &mut colors, DARK);
    assert!(can_clear(&app));

    app.worker(Msg::Profile(key, first));
    assert!(!can_clear(&app), "not of this profile");
    app.worker(Msg::Profile(key, second));
    app.effects();
    fill_with(&mut app, &mut colors, WHITE);

    assert!(only_have(&colors, &WASD, DARK));
}

/// Tells whether the button for the own keys is on.
fn can_clear(app: &TestApp) -> bool {
    button(app, BlendChange::ClearOwnKeys).is_some()
}

#[test]
fn button_for_own_keys_is_off_while_there_is_nothing_to_clear() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let at = text_place(&app, app.strings().clear_own_keys).center();
        app.click_at(at);
        assert_eq!(app.effects(), [], "{is_controlled}: no own keys");

        // A new start: right after the first click this one would be half of a double click.
        let mut app = app_with_blend(is_controlled);
        paint_wasd(&mut app, is_controlled, RED);
        app.click_at(at);
        assert!(asked(&mut app).is_some(), "{is_controlled}");
        app.click_at(at);
        assert_eq!(app.effects(), [], "{is_controlled}: second click");
        assert!(!can_clear(&app), "{is_controlled}: cleared");

        paint_wasd(&mut app, is_controlled, RED);
        app.click("WASD");
        app.click_at(at);
        assert_eq!(app.effects(), [], "{is_controlled}: picked keys");
        app.deselect();
        assert!(can_clear(&app), "{is_controlled}");

        let mut away = app.model().device_views[0].clone();
        away.connection = None;
        app.worker(Msg::DevicesChanged(vec![away]));
        assert!(app.shows(app.strings().clear_own_keys), "{is_controlled}");
        assert!(!can_clear(&app), "{is_controlled}: away");
    }
}

/// Reports that the keyboard has `colors` now.
fn report_colors(app: &mut TestApp, colors: &Colors) {
    let mut view = app.model().device_views[0].clone();
    view.key_colors = Some(colors.iter().map(|(&part, &color)| (part, color)).collect());
    app.worker(Msg::DevicesChanged(vec![view]));
}

/// Answers what was asked of the keyboard, like the device worker: `colors` are all it has now.
fn take_colors(app: &mut TestApp, colors: &Colors) {
    report_colors(app, colors);
    let key = app.model().device_views[0].key;
    let taken = colors.iter().map(|(&part, &color)| (part, color)).collect();
    app.worker(Msg::KeyColorsTaken(key, taken));
}

/// Returns `colors` with `color` on W, A, S and D.
fn with_wasd(colors: &Colors, color: RgbColor) -> Colors {
    let mut colors = colors.clone();
    colors.extend(WASD.map(|part| (part, color)));
    colors
}

/// Returns `colors` with `color` on every key.
fn plain(colors: &Colors, color: RgbColor) -> Colors {
    colors.keys().map(|&part| (part, color)).collect()
}

/// Starts the app on a keyboard that stores its colors and has taken `color` for all keys.
fn app_with_taken_color(color: RgbColor) -> (TestApp, Colors) {
    let (mut app, colors) = app_with_one_color(false, color);
    take_colors(&mut app, &colors);
    (app, colors)
}

#[test]
fn few_keys_left_in_the_old_color_from_outside_are_not_the_fill() {
    let (mut app, colors) = app_with_taken_color(BLUE);
    let mut colors = with_wasd(&plain(&colors, WHITE), BLUE);

    report_colors(&mut app, &colors);
    fill_with(&mut app, &mut colors, RED);

    assert!(only_have(&colors, &WASD, BLUE), "{colors:?}");
}

#[test]
fn own_keys_that_got_the_color_of_the_others_from_outside_are_none() {
    let (mut app, blue) = app_with_taken_color(BLUE);
    paint_wasd(&mut app, false, DARK);
    take_colors(&mut app, &with_wasd(&blue, DARK));
    assert!(can_clear(&app));

    report_colors(&mut app, &blue);

    // Painting them noted nothing, as they differed; a fill does.
    assert!(!can_clear(&app));
    fill_with(&mut app, &mut plain(&blue, BLUE), WHITE);
    take_colors(&mut app, &plain(&blue, WHITE));
    paint_wasd(&mut app, false, DARK);
    take_colors(&mut app, &with_wasd(&plain(&blue, WHITE), DARK));
    fill_with(&mut app, &mut plain(&blue, WHITE), BLUE);
    take_colors(&mut app, &with_wasd(&blue, DARK));

    report_colors(&mut app, &blue);

    assert!(!can_clear(&app));
    let mut colors = blue;
    fill_with(&mut app, &mut colors, WHITE);
    assert!(colors.values().all(|&color| color == WHITE));
}

#[test]
fn undo_after_a_change_from_outside_brings_no_old_fill_back() {
    let (mut app, blue) = app_with_taken_color(BLUE);
    paint_wasd(&mut app, false, RED);
    take_colors(&mut app, &with_wasd(&blue, RED));
    paint_wasd(&mut app, false, DARK);
    take_colors(&mut app, &with_wasd(&blue, DARK));
    let mut colors = plain(&blue, WHITE);
    report_colors(&mut app, &colors);

    for _ in 0..2 {
        app.click_undo();
        colors.extend(asked(&mut app).unwrap());
    }
    assert!(only_have(&colors, &WASD, BLUE), "{colors:?}");
    fill_with(&mut app, &mut colors, RED);

    assert!(only_have(&colors, &WASD, BLUE), "{colors:?}");
}

#[test]
fn answers_to_own_changes_forget_no_own_keys() {
    let (mut app, blue) = app_with_taken_color(BLUE);
    paint_wasd(&mut app, false, DARK);
    take_colors(&mut app, &with_wasd(&blue, DARK));

    // The first answer comes when the second change waits already.
    click_color(&mut app, WHITE);
    click_color(&mut app, DARK);
    take_colors(&mut app, &with_wasd(&plain(&blue, WHITE), DARK));
    assert!(can_clear(&app), "late");
    let dark = plain(&blue, DARK);
    take_colors(&mut app, &dark);
    assert!(can_clear(&app), "answered");
    report_colors(&mut app, &dark);
    assert!(can_clear(&app), "nothing new");
}

/// Asks a keyboard that stores its colors for `change`, and lets it refuse that.
fn refuse(app: &mut TestApp, change: impl FnOnce(&mut TestApp)) {
    change(app);
    let refused = asked(app).unwrap().into_iter().collect();
    let key = app.model().device_views[0].key;
    app.worker(Msg::KeyColorsRefused(key, refused));
}

#[test]
fn refused_change_leaves_no_fill_that_never_happened() {
    let start = || {
        let mut app = app_with_ocean(false, LARGE_WINDOW);
        let colors = colors_of(&app, gradient(&app), &[]);
        take_colors(&mut app, &colors);
        app
    };
    let assert_lava_changes_all = |app: &mut TestApp| {
        let lava = app.strings().theme_lava;
        let asked = asked_by(app, lava);
        assert_eq!(asked, colors_of(app, gradient(app), &[]));
    };
    for change in [
        BlendChange::Bar(BarChange::Move(1, 30)),
        BlendChange::Direction(GradientDirection::Diagonal),
    ] {
        let mut app = start();
        refuse(&mut app, |app| {
            let target = target_of_blend(app);
            app.worker(fill(&target, change));
        });
        assert_eq!(marked(&app), [app.strings().theme_ocean], "{change:?}");
        assert!(!can_clear(&app), "{change:?}");
        assert_lava_changes_all(&mut app);
    }

    let mut app = start();
    let moved = move_stop(&mut app);
    let colors = colors_of(&app, &moved, &[]);
    take_colors(&mut app, &colors);
    app.effects();
    refuse(&mut app, TestApp::click_undo);
    assert!(!can_clear(&app), "refused undo");
    assert_lava_changes_all(&mut app);
}

#[test]
fn undo_after_a_refused_change_brings_no_fill_that_never_happened() {
    let mut app = app_with_ocean(false, LARGE_WINDOW);
    let ocean = colors_of(&app, gradient(&app), &[]);
    take_colors(&mut app, &ocean);
    // The second change waits while the first one is refused.
    let moved = move_stop(&mut app);
    app.click(app.strings().theme_neon);
    app.effects();
    let key = app.model().device_views[0].key;
    let refused = colors_of(&app, &moved, &[]).into_iter().collect();
    app.worker(Msg::KeyColorsRefused(key, refused));

    app.click_undo();

    assert!(!can_clear(&app));
    assert_eq!(marked(&app), [app.strings().theme_ocean]);
}

#[test]
fn restored_colors_forget_the_fill() {
    let (mut app, blue) = app_with_taken_color(BLUE);
    let mut colors = with_wasd(&plain(&blue, WHITE), BLUE);
    // The page did not ask for them, and the answer comes before the list.
    let key = app.model().device_views[0].key;
    app.worker(Msg::KeyColorsTaken(
        key,
        colors.clone().into_iter().collect(),
    ));
    report_colors(&mut app, &colors);

    fill_with(&mut app, &mut colors, RED);

    assert!(only_have(&colors, &WASD, BLUE), "{colors:?}");
}

#[test]
fn fill_in_another_profile_forgets_no_own_keys() {
    let (mut app, mut colors) = app_with_one_color(true, BLUE);
    let key = app.model().device_views[0].key;
    app.worker(Msg::Profile(key, ProfileMsg::Add));
    let strings = app.strings();
    app.click(strings.theme_sunset);
    let own = all_parts(&app);
    let own = &own[..98];
    app.worker(Msg::PickColor {
        target: target_of(&app, true, own),
        color: Picked::Exact(RED),
        how: Picking::Released,
    });
    app.click(strings.stored_one_color);
    app.worker(Msg::Profile(key, ProfileMsg::Choose(0)));
    app.click(strings.theme_ocean);
    app.worker(Msg::Profile(key, ProfileMsg::Choose(1)));
    app.effects();

    fill_with(&mut app, &mut colors, WHITE);

    assert!(only_have(&colors, own, RED));
}

/// Starts the app on a keyboard whose dark keys W, A, S and D are own ones among dark keys.
fn app_with_dark_own_keys(is_controlled: bool) -> TestApp {
    let (mut app, mut colors) = app_with_one_color(is_controlled, BLUE);
    paint_wasd(&mut app, is_controlled, DARK);
    fill_with(&mut app, &mut colors, DARK);
    assert!(can_clear(&app));
    app
}

#[test]
fn fill_of_another_keyboard_forgets_no_own_keys() {
    let mut app = app_with_dark_own_keys(false);
    let stored = app.model().device_views[0].clone();
    let controlled = devices_in(SampleState::Keyboard).remove(0);
    let key = controlled.key;
    app.worker(Msg::DevicesChanged(vec![stored, controlled]));
    app.worker(Msg::ChangeControl(key, ControlChange::Source(Source::App)));
    for parts in [Vec::new(), WASD.to_vec()] {
        let place = ColorPlace::Parts(0, Arc::new(parts.into_iter().collect()));
        app.worker(Msg::PickColor {
            target: ColorTarget { device: key, place },
            color: Picked::Exact(RED),
            how: Picking::Released,
        });
        assert!(can_clear(&app));
    }
    let config = app.model().preferences.control_config(key);
    assert_eq!(config.color_of(WASD[0]), RED, "it was colored");
}

#[test]
fn new_profile_has_the_own_keys_of_the_copied_one_and_a_deleted_one_leaves_none() {
    let mut app = app_with_dark_own_keys(true);
    let key = app.model().device_views[0].key;
    app.worker(Msg::Profile(key, ProfileMsg::Add));
    assert!(can_clear(&app), "copied");

    app.click(app.strings().clear_own_keys);
    app.worker(Msg::Profile(key, ProfileMsg::Choose(0)));
    assert!(can_clear(&app), "of the first one");
    app.worker(Msg::Profile(key, ProfileMsg::AskDelete(true)));
    app.worker(Msg::Profile(key, ProfileMsg::Delete(0)));

    assert_eq!(app.model().preferences.control_profiles(key).active(), 0);
    assert!(!can_clear(&app), "the second one has this number now");
}

#[test]
fn one_color_can_be_chosen_on_a_blend_of_equal_colors() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let strings = app.strings();
        click_change(&mut app, BlendChange::Remove);
        for index in 0..2 {
            let target = target_of_blend(&app);
            app.worker(fill(&target, BlendChange::Bar(BarChange::Choose(index))));
            click_color(&mut app, RED);
        }
        app.effects();
        assert!(button(&app, BlendChange::Add).is_some(), "still a blend");

        app.click(strings.stored_one_color);

        assert_eq!(app.effects(), [], "{is_controlled}: they are red already");
        assert_eq!(marked(&app), [strings.stored_one_color], "{is_controlled}");
        assert_eq!(button(&app, BlendChange::Add), None, "{is_controlled}");
        // A real blend is not one color by itself.
        app.click(strings.theme_ocean);
        assert_eq!(marked(&app), [strings.theme_ocean], "{is_controlled}");
    }
}

#[test]
fn clearing_own_keys_in_the_color_of_the_others_can_be_taken_back() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_dark_own_keys(is_controlled);
        app.click(app.strings().clear_own_keys);
        assert_eq!(app.effects(), [], "{is_controlled}: they are dark already");
        assert!(!can_clear(&app), "{is_controlled}");

        app.click_undo();

        assert_eq!(app.effects(), [], "{is_controlled}: nothing to write");
        assert!(can_clear(&app), "{is_controlled}");
        app.click_undo();
        let asked = asked(&mut app).expect("the color before");
        assert_eq!(asked[&all_parts(&app)[0]], BLUE, "{is_controlled}");
    }
}
