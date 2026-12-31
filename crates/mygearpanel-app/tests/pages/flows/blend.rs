//! The blend of colors over the keys: on every keyboard that has colors of its own for
//! each key, whoever keeps them.

use std::collections::BTreeMap;

use mygearpanel_app::blend_picker::{BlendChange, FillMsg, KeysFill};
use mygearpanel_app::color_picker::ColorTarget;
use mygearpanel_app::gradient::{Gradient, GradientDirection, GradientTheme};
use mygearpanel_app::selection::DrawingMsg;
use mygearpanel_ui::canvas::FontWeight;
use mygearpanel_ui::widget::{BarChange, MapPick, Picking};

use super::colors::{field, point_on, press, release};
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
        app.deselect();
        app.effects();
        assert_eq!(gradient(&app).stops()[0].1, red);

        click_color(&mut app, red);
        let expected = colors_of(&app, gradient(&app), &[]);
        assert_eq!(asked(&mut app), Some(expected), "{is_controlled}");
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
        assert_eq!(marked(&app), [""; 0], "{is_controlled}: it is no theme");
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
