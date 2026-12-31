//! The blend of colors over the keys: on every keyboard that has colors of its own for
//! each key, whoever keeps them.

use std::collections::BTreeMap;

use mygearpanel_app::blend_picker::KeysFill;
use mygearpanel_app::gradient::{Gradient, GradientDirection, GradientTheme};
use mygearpanel_app::selection::DrawingMsg;
use mygearpanel_ui::widget::MapPick;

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

/// Starts it with the blend chosen on the picker.
fn app_with_blend(is_controlled: bool) -> TestApp {
    let mut app = app(is_controlled);
    let blend = app.strings().blend;
    app.click(blend);
    assert_eq!(app.effects(), [], "looking at it changes nothing");
    app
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

fn is_enabled(app: &TestApp, name: &str) -> bool {
    !app.clickables(name).is_empty()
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

        app.click(strings.blend_from_middle);
        let ocean = ocean.directed(GradientDirection::FromMiddle);
        let expected = colors_of(&app, &ocean, &[]);
        assert_eq!(asked(&mut app), Some(expected), "{is_controlled}");
        // Nothing left to do.
        app.click(strings.blend_from_middle);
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
fn undo_brings_the_colors_back_and_leaves_the_bar() {
    for is_controlled in KEYBOARDS {
        let mut app = app(is_controlled);
        let start = drawn(&app);
        let strings = app.strings();
        app.click(strings.blend);
        app.click(strings.theme_neon);
        app.click(strings.blend_down);
        app.click_undo();
        app.click_undo();
        app.click(strings.stored_one_color);
        app.effects();

        assert_eq!(drawn(&app), start, "{is_controlled}");
        let neon = GradientTheme::Neon.gradient(GradientDirection::Down);
        assert_eq!(gradient(&app), &neon);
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
        let strings = app.strings();
        for count in [4, 5] {
            app.click(strings.blend_add);
            assert_eq!(gradient(&app).stops().len(), count);
        }
        assert!(!is_enabled(&app, strings.blend_add));
        for count in [4, 3, 2] {
            app.click(strings.blend_remove);
            assert_eq!(gradient(&app).stops().len(), count);
        }
        assert!(!is_enabled(&app, strings.blend_remove));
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
        let strings = app.strings();
        for (name, count) in [
            (strings.blend_add, 4),
            (strings.blend_remove, 3),
            (strings.blend_remove, 2),
        ] {
            let button = app.clickables(name)[0].0;
            app.focus_element(button);
            app.key(Key::Activate);
            app.event(InputEvent::KeyRepeat(Key::Activate));
            assert_eq!(gradient(&app).stops().len(), count, "{is_controlled}");
        }
        // The button is off now.
        let add = app.clickables(strings.blend_add)[0].0;
        assert!(app.has_focus(add), "{is_controlled}");
    }
}

#[test]
fn color_that_the_blend_has_gives_it_to_keys_that_show_something_else() {
    for is_controlled in KEYBOARDS {
        let mut app = app_with_blend(is_controlled);
        let red = RgbColor::new(0xFF, 0, 0);
        click_color(&mut app, red);
        app.click_undo();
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
        assert!(app.shows(strings.theme_forest), "{is_controlled}");
        app.click(strings.theme_forest);
        app.click(strings.stored_one_color);
        assert!(!app.shows(strings.theme_forest), "{is_controlled}");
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
        for name in [strings.theme_ocean, strings.blend_down, strings.blend_add] {
            if app.shows(name) {
                assert!(!is_enabled(&app, name), "{name}");
            }
        }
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

        // The chosen color of a blend.
        app.click(strings.blend);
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
        |app| app.click(app.strings().blend),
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
