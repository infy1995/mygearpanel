//! Choosing a color on every page that has one: the drawing follows a drag, and the
//! device gets one change at its end.

use mygearpanel_app::color_picker::ColorTarget;
use mygearpanel_app::effects::Speed;
use mygearpanel_app::selection::DrawingMsg;
use mygearpanel_ui::canvas::Fill;
use mygearpanel_ui::widget::{MapPick, Picking};

use super::*;

const BLUE: RgbColor = RgbColor::new(0x00, 0x00, 0xFF);
/// The color of every key at first on a keyboard that stores them.
const STORED: RgbColor = RgbColor::new(0xFF, 0xCC, 0x00);

/// How far inside its edges the ends of a field are.
const END: f32 = 1.0;

/// The pages with a color.
const PLACES: [Place; 8] = [
    Place::Keys,
    Place::Effect("glow"),
    Place::Effect("gradient"),
    Place::Effect("wave two"),
    Place::OneColor,
    Place::Plain,
    Place::Stored,
    Place::StoredKeys,
];

/// A page that asks for a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The keys of a keyboard that MyGearPanel controls.
    Keys,
    /// This effect on such a keyboard.
    Effect(&'static str),
    /// A keyboard with one color for all keys.
    OneColor,
    /// Such a keyboard without a drawing.
    Plain,
    /// The light that a keyboard stores.
    Stored,
    /// The colors of single keys that such a keyboard stores.
    StoredKeys,
}

impl Place {
    /// Returns its keyboard.
    fn keyboard(self) -> DeviceView {
        match self {
            Self::Keys | Self::Effect(_) => devices_in(SampleState::Keyboard).remove(0),
            Self::OneColor => apex_pro(),
            Self::Plain => DeviceView {
                layout: None,
                ..apex_pro()
            },
            Self::Stored => keyboard_with_light("on static 100 3 - ff0000"),
            Self::StoredKeys => {
                let mut keyboard = keyboard_with_light("on key_colors 100 3 - rainbow");
                let parts = keyboard.layout.unwrap().parts();
                keyboard.key_colors = Some(parts.map(|part| (part.id, STORED)).collect());
                keyboard
            }
        }
    }

    /// Starts the app on the page, in a window where nothing has to be scrolled, with
    /// the color red.
    fn app(self) -> TestApp {
        let keyboard = self.keyboard();
        let key = keyboard.key;
        let is_controlled = matches!(self, Self::Keys | Self::Effect(_));
        let mut app = app_in(LARGEST_WINDOW, &keyboard, is_controlled);
        if let Self::Effect(effect) = self {
            let effect = effect.parse().unwrap();
            app.worker(Msg::ChangeControl(key, ControlChange::Effect(effect)));
        }
        click_color(&mut app, RED);
        app.effects();
        app
    }
}

/// Returns the fields for the code of the color and for its red, green and blue part.
fn numbers(app: &TestApp) -> Vec<Rect> {
    let root = app.program.root();
    let field = root.find(field(app)).unwrap().rect();
    let ids = root.clickable_ids().into_iter();
    let rects = ids
        .filter(|&id| root.is_editable(id))
        .map(|id| root.find(id).unwrap().rect());
    // Beside the field, not one of a slider above or below it.
    rects
        .filter(|rect| {
            let center = rect.center();
            center.y > field.y && center.y < field.bottom() && center.x > field.right()
        })
        .collect()
}

/// Clicks the field for the code of the color (0) or for its red (1), green or blue
/// part.
fn click_number(app: &mut TestApp, index: usize) {
    let at = numbers(app)[index].center();
    app.click_at(at);
}

/// Returns the field to choose a color on.
pub(super) fn field(app: &TestApp) -> WidgetId {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    // The drawing of the keys is above it.
    let field = ids.rfind(|&id| root.is_pickable(id));
    field.expect("the field is there")
}

/// Returns the strip beside the field.
pub(super) fn strip(app: &TestApp) -> WidgetId {
    let root = app.program.root();
    let theme = app.program.theme();
    let mut ids = root.clickable_ids().into_iter();
    let strip = ids.find(|&id| {
        let rect = root.find(id).unwrap().rect();
        rect.height > rect.width && root.track_fraction(id, Point::default(), theme).is_some()
    });
    strip.expect("the strip is there")
}

/// Returns where `across` and `down`, parts of 1, are on element `id`.
pub(super) fn point_on(app: &TestApp, id: WidgetId, across: f32, down: f32) -> Point {
    let rect = app.program.root().find(id).unwrap().rect().inset(END, END);
    Point::new(rect.x + rect.width * across, rect.y + rect.height * down)
}

/// Returns where the color with this hue in degrees and full saturation is.
fn hue(app: &TestApp, degrees: f32) -> Point {
    point_on(app, field(app), degrees / 359.0, 1.0)
}

pub(super) fn press(app: &mut TestApp, at: Point) {
    app.event(InputEvent::PointerMoved(at));
    app.event(InputEvent::PointerPressed(at));
}

fn drag_to(app: &mut TestApp, at: Point) {
    app.event(InputEvent::PointerMoved(at));
}

/// Presses the mouse button on the hue with these degrees.
fn press_hue(app: &mut TestApp, degrees: f32) {
    let at = hue(app, degrees);
    press(app, at);
}

fn drag_to_hue(app: &mut TestApp, degrees: f32) {
    let at = hue(app, degrees);
    drag_to(app, at);
}

pub(super) fn release(app: &mut TestApp, at: Point) {
    app.event(InputEvent::PointerReleased(at));
}

/// Returns the colors of all texts, which are those of the keys on the drawing too.
/// Without a drawing only the sample beside the field shows the color. The name of
/// the colors used last is left out: that row comes with the first of them.
fn drawn(app: &TestApp) -> Vec<Color> {
    let canvas = app.painted();
    if app.model().device_views[0].layout.is_none() {
        return vec![sample(app)];
    }
    let name = app.strings().lighting_last_colors;
    let calls = canvas.calls().iter();
    let colors = calls.filter_map(|call| match call {
        DrawCall::Text { text, style, .. } if text != name => Some(style.color),
        _ => None,
    });
    colors.collect()
}

/// Returns the color of the sample beside the field.
fn sample(app: &TestApp) -> Color {
    let theme = app.program.theme();
    let strip = app.program.root().find(strip(app)).unwrap().rect();
    // The gap, then the middle of the swatch in the first line.
    let half = theme.metrics.control_height / 2.0;
    let at = Point::new(strip.right() + theme.spacing.m + half, strip.y + half);
    let painted = app.painted();
    let mut fills = painted.calls().iter().rev().filter_map(|call| match call {
        DrawCall::FillRect {
            rect,
            fill: Fill::Solid(color),
            ..
        } if rect.contains(at) => Some(*color),
        _ => None,
    });
    fills.next().expect("the sample is there")
}

/// Tells whether a ready color is marked as the chosen one.
fn is_marked(app: &TestApp) -> bool {
    let painted = app.painted();
    let mut calls = painted.calls().iter();
    calls.any(|call| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::CHECK))
}

/// Returns the color that `effect` gives a device: that of the light or the first of
/// an effect that is not `RED`.
fn sent_color(effect: &Effect) -> RgbColor {
    match effect {
        Effect::ApplySetting(_, Setting::Lighting(Lighting::Static(color)))
        | Effect::SaveAndApply(_, Setting::Lighting(Lighting::Static(color))) => *color,
        Effect::ApplySetting(_, Setting::StoredLight(light))
        | Effect::SaveAndApply(_, Setting::StoredLight(light)) => match light.color {
            StoredColor::One(color) => color,
            other => panic!("no color: {other:?}"),
        },
        Effect::UpdateControl(_, config) if config.effect.color_count() > 0 => {
            config.effect.shown_colors()[0]
        }
        Effect::UpdateControl(_, config) => config.color,
        Effect::ChangeKeyColors { colors, .. } => {
            let mut colors = colors.iter().map(|(_, color)| color);
            let first = colors.next().expect("a color");
            assert!(colors.all(|color| color == first));
            first
        }
        other => panic!("unexpected work: {other:?}"),
    }
}

/// Returns the one color that the app sent since the last call, if it did.
fn sent(app: &mut TestApp) -> Option<RgbColor> {
    let effects = app.effects();
    assert!(effects.len() <= 1, "more than one change: {effects:?}");
    effects.first().map(sent_color)
}

/// Returns every message that a control which is no field or strip can send now.
fn offered(app: &TestApp) -> Vec<Msg> {
    let root = app.program.root();
    let of_the_picker = [field(app), strip(app)];
    let ids = root.clickable_ids().into_iter();
    let ids = ids.filter(|id| !of_the_picker.contains(id));
    let sent = ids.flat_map(|id| {
        let steps = [Adjust::Step(1), Adjust::Step(-1)].map(|step| root.adjustment(id, step));
        root.message(id)
            .cloned()
            .into_iter()
            .chain(steps.into_iter().flatten())
    });
    sent.collect()
}

#[test]
fn dragged_color_is_drawn_and_sent_once_at_the_end() {
    for place in PLACES {
        let mut app = place.app();
        let before = drawn(&app);
        let blue = hue(&app, 240.0);
        press_hue(&mut app, 120.0);
        let green = drawn(&app);
        assert_ne!(green, before, "{place:?}");
        assert!(app.shows("#00ff00"), "{place:?}: the code follows");

        drag_to_hue(&mut app, 200.0);
        drag_to(&mut app, blue);
        let shown = drawn(&app);
        assert_ne!(shown, green, "{place:?}");
        assert_eq!(app.effects(), [], "{place:?}: sent before it is let go");

        release(&mut app, blue);
        assert_eq!(sent(&mut app), Some(BLUE), "{place:?}");
        assert_eq!(drawn(&app), shown, "{place:?}: nothing jumps");
        assert!(app.shows("#0000ff"), "{place:?}");
    }
}

#[test]
fn drag_that_is_given_up_brings_the_color_back_and_sends_nothing() {
    for place in PLACES {
        for end in [
            InputEvent::Key(Key::Escape),
            InputEvent::PointerCancelled,
            InputEvent::FocusLost,
        ] {
            let mut app = place.app();
            let before = drawn(&app);
            let blue = hue(&app, 240.0);
            press(&mut app, blue);
            assert_ne!(drawn(&app), before, "{place:?}");

            app.event(end);
            assert_eq!(drawn(&app), before, "{place:?}, {end:?}");
            release(&mut app, blue);
            assert_eq!(app.effects(), [], "{place:?}, {end:?}");
        }
    }
}

#[test]
fn drag_ends_without_a_change_when_the_keyboard_goes_away() {
    for place in PLACES {
        let mut app = place.app();
        let connected = app.model().device_views[0].clone();
        let mut asleep = connected.clone();
        asleep.connection = None;
        // What was asked of the keyboard, but not reported yet, is gone then too.
        let mut without_a_drag = place.app();
        for view in [&asleep, &connected] {
            without_a_drag.worker(Msg::DevicesChanged(vec![view.clone()]));
        }
        let before = drawn(&without_a_drag);
        let blue = hue(&app, 240.0);
        press(&mut app, blue);

        app.worker(Msg::DevicesChanged(vec![asleep]));
        release(&mut app, blue);

        assert_eq!(app.effects(), [], "{place:?}");
        assert!(!app.shows("#0000ff"), "{place:?}");
        app.worker(Msg::DevicesChanged(vec![connected]));
        assert_eq!(drawn(&app), before, "{place:?}: it is back");
    }
}

#[test]
fn drag_does_not_go_on_for_another_keyboard_or_profile() {
    let one = Place::OneColor.keyboard();
    let mut other = one.clone();
    other.key = DeviceKey::new(1, 1);
    let mut app = app_in(LARGE_WINDOW, &one, false);
    let blue = hue(&app, 240.0);
    press(&mut app, blue);
    app.worker(Msg::DevicesChanged(vec![other]));
    release(&mut app, blue);
    assert_eq!(app.effects(), [], "another keyboard");

    let mut app = Place::Keys.app();
    let key = app.model().device_views[0].key;
    app.worker(Msg::Profile(key, ProfileMsg::Add));
    app.effects();
    let blue = hue(&app, 240.0);
    press(&mut app, blue);
    // A key of the keyboard does that.
    app.worker(Msg::Profile(key, ProfileMsg::Next));
    app.effects();
    release(&mut app, blue);
    assert_eq!(app.effects(), [], "another profile");
}

#[test]
fn color_of_a_keyboard_that_takes_none_cannot_be_chosen() {
    for place in PLACES {
        let mut asleep = place.app();
        let mut keyboard = asleep.model().device_views[0].clone();
        let target = asleep
            .program
            .root()
            .clickable_ids()
            .into_iter()
            .find_map(|id| match asleep.program.root().message(id) {
                Some(Msg::PickColor { target, .. }) => Some(target.clone()),
                _ => None,
            });
        keyboard.connection = None;
        asleep.worker(Msg::DevicesChanged(vec![keyboard]));
        cannot_choose(&mut asleep, target.unwrap(), place);
    }
    let mut keyboard = keyboard_with_light("on static 100 3 - ff0000");
    keyboard.takes_settings = false;
    let target = ColorTarget {
        device: keyboard.key,
        place: ColorPlace::StoredLight,
    };
    let mut on_bluetooth = app_in(LARGE_WINDOW, &keyboard, false);
    cannot_choose(&mut on_bluetooth, target, Place::Stored);
}

/// Checks that nothing on the page of `app` chooses a color, and that one that is
/// chosen all the same goes nowhere.
fn cannot_choose(app: &mut TestApp, target: ColorTarget, place: Place) {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    assert!(
        ids.all(|id| !root.is_pickable(id)
            && !root.is_editable(id)
            && !matches!(root.message(id), Some(Msg::PickColor { .. }))),
        "{place:?}"
    );
    app.worker(Msg::PickColor {
        target,
        color: Picked::Exact(BLUE),
        how: Picking::Released,
    });
    assert_eq!(app.effects(), [], "{place:?}");
}

#[test]
fn hue_outlives_black_by_mouse_and_by_keys() {
    for place in PLACES {
        let mut app = place.app();
        let blue = hue(&app, 240.0);
        app.click_at(blue);
        assert_eq!(sent(&mut app), Some(BLUE), "{place:?}");

        // Down to black and up again on the strip.
        let (top, bottom) = {
            let strip = strip(&app);
            (
                point_on(&app, strip, 0.5, 0.0),
                point_on(&app, strip, 0.5, 1.0),
            )
        };
        press(&mut app, top);
        drag_to(&mut app, bottom);
        release(&mut app, bottom);
        assert_eq!(sent(&mut app), Some(RgbColor::new(0, 0, 0)), "{place:?}");
        app.click_at(top);
        assert_eq!(sent(&mut app), Some(BLUE), "{place:?}, mouse");

        app.focus_element(strip(&app));
        app.key(Key::Home);
        assert_eq!(sent(&mut app), Some(RgbColor::new(0, 0, 0)), "{place:?}");
        app.key(Key::Up);
        assert_eq!(sent(&mut app), Some(RgbColor::new(0, 0, 5)), "{place:?}");
        app.key(Key::End);
        assert_eq!(sent(&mut app), Some(BLUE), "{place:?}, keys");
    }
}

#[test]
fn hue_moves_while_the_color_is_black_and_sends_nothing() {
    for place in PLACES {
        let mut app = place.app();
        app.focus_element(strip(&app));
        app.key(Key::Home);
        app.effects();

        let blue = hue(&app, 240.0);
        app.click_at(blue);
        assert_eq!(app.effects(), [], "{place:?}");
        app.focus_element(field(&app));
        app.key(Key::Right);
        app.key(Key::Left);
        assert_eq!(app.effects(), [], "{place:?}");

        app.focus_element(strip(&app));
        app.key(Key::End);
        assert_eq!(sent(&mut app), Some(BLUE), "{place:?}");
    }
}

#[test]
fn color_that_comes_from_the_keyboard_is_shown_after_a_drag() {
    let report = |color: &str| {
        let light = format!("on static 100 3 - {color}");
        Msg::DevicesChanged(vec![keyboard_with_light(&light)])
    };
    let mut app = app_with_light("on static 100 3 - ff0000");
    let blue = hue(&app, 240.0);
    press(&mut app, blue);
    app.worker(report("00ff00"));
    assert!(app.shows("#0000ff"), "the drag goes on");
    app.key(Key::Escape);
    assert!(app.shows("#00ff00"), "the color of the keyboard");

    app.click_at(blue);
    assert_eq!(sent(&mut app), Some(BLUE));
    app.worker(report("0000ff"));
    app.worker(report("ffcc00"));
    assert!(app.shows("#ffcc00"));
    // The arrows go on from there: 48 degrees.
    app.focus_element(field(&app));
    app.key(Key::Right);
    assert_eq!(sent(&mut app), Some(RgbColor::new(0xFF, 0xD5, 0x00)));
}

#[test]
fn color_of_the_first_of_several_keys_is_sent_for_all() {
    let mut app = Place::Keys.app();
    let key = app.model().device_views[0].key;
    // Only a part of its colors has a place of its own on the field.
    let odd = RgbColor::new(0x1E, 0xC8, 0xFE);
    let paint = |id, color| ControlChange::Paint([PartId(id)].into(), color);
    app.worker(Msg::ChangeControl(key, paint(4, odd)));
    app.worker(Msg::ChangeControl(key, paint(5, BLUE)));
    app.click("A");
    app.click("B");
    app.effects();
    assert!(app.shows("#1ec8fe") && !is_marked(&app));

    // A click on the ring: the color there is the one the picker starts from.
    let middle = ring_center(&app);
    app.click_at(middle);

    let effects = app.effects();
    let [Effect::UpdateControl(_, config)] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(config.color_of(PartId(4)), odd);
    assert_eq!(config.color_of(PartId(5)), odd);
    // Now it is the color of both.
    app.click_at(middle);
    assert_eq!(app.effects(), []);
}

/// Returns where the ring on the field is.
fn ring_center(app: &TestApp) -> Point {
    let field = app.program.root().find(field(app)).unwrap().rect();
    let thumb = app.program.theme().metrics.slider_thumb;
    let painted = app.painted();
    let rings = painted.calls().iter().filter_map(|call| match call {
        DrawCall::StrokeRect { rect, .. }
            if rect.width < thumb
                && (rect.width - rect.height).abs() < 0.1
                && field.inset(-thumb, -thumb).contains(rect.center()) =>
        {
            Some(rect.center())
        }
        _ => None,
    });
    let inside = Rect::new(
        field.x + END,
        field.y + END,
        field.width - 2.0 * END,
        field.height - 2.0 * END,
    );
    let center = rings.into_iter().next().expect("a ring");
    Point::new(
        center.x.clamp(inside.x, inside.right() - 0.1),
        center.y.clamp(inside.y, inside.bottom() - 0.1),
    )
}

#[test]
fn unknown_color_that_is_confirmed_is_sent() {
    let mut app = app_with_light("on breathing 100 3 - unknown");
    let ring = ring_center(&app);

    app.click_at(ring);

    let expected = Some("on breathing 100 3 - 00ccff".to_owned());
    assert_eq!(asked_light(&mut app), expected);
    app.click_at(ring_center(&app));
    assert_eq!(asked_light(&mut app), None);
}

#[test]
fn typed_parts_and_codes_are_sent_as_they_are() {
    for place in PLACES {
        let mut app = place.app();
        // The code, red, green, blue.
        click_number(&mut app, 0);
        app.type_text("1EC8fe");
        assert_eq!(app.effects(), [], "{place:?}: sent while it is typed");
        app.key(Key::Activate);
        assert_eq!(
            sent(&mut app),
            Some(RgbColor::new(0x1E, 0xC8, 0xFE)),
            "{place:?}"
        );

        click_number(&mut app, 1);
        app.type_text("300");
        app.key(Key::Activate);
        assert_eq!(
            sent(&mut app),
            Some(RgbColor::new(0xFF, 0xC8, 0xFE)),
            "{place:?}"
        );
        click_number(&mut app, 3);
        app.key(Key::Up);
        assert_eq!(
            sent(&mut app),
            Some(RgbColor::new(0xFF, 0xC8, 0xFF)),
            "{place:?}"
        );
        app.key(Key::Up);
        assert_eq!(app.effects(), [], "{place:?}: past the end");

        click_number(&mut app, 0);
        app.type_text("12345");
        app.key(Key::Activate);
        assert_eq!(app.effects(), [], "{place:?}: too short");
        assert!(app.shows("#ffc8ff"), "{place:?}");
    }
}

#[test]
fn part_that_is_typed_while_the_color_changes_keeps_the_new_others() {
    let mut app = app_with_light("on static 100 3 - ff0000");
    click_number(&mut app, 3);
    app.type_text("7");

    let green = keyboard_with_light("on static 100 3 - 00ff00");
    app.worker(Msg::DevicesChanged(vec![green]));
    app.key(Key::Activate);

    assert_eq!(sent(&mut app), Some(RgbColor::new(0x00, 0xFF, 0x07)));
}

#[test]
fn no_other_control_knows_the_color_of_a_drag() {
    for place in PLACES {
        let mut app = place.app();
        let before = offered(&app);
        press_hue(&mut app, 240.0);
        drag_to_hue(&mut app, 300.0);

        // The parts of a color have no message until something is typed.
        assert_eq!(offered(&app), before, "{place:?}");
        assert_eq!(app.model().preferences, place.app().model().preferences);
    }
}

#[test]
fn drag_is_drawn_over_what_the_keyboard_shows() {
    let mut app = Place::Effect("glow").app();
    let key = app.model().device_views[0].key;
    app.worker(Msg::WindowVisible(true));
    app.worker(Msg::WindowFocused(true));
    let lights = green_lights(key, EffectKind::KeyGlow);
    app.worker(Msg::LightsChanged(Some(lights)));
    let from_the_keyboard = drawn(&app);
    let blue = hue(&app, 240.0);

    press(&mut app, blue);
    let dragged = drawn(&app);
    assert_ne!(dragged, from_the_keyboard);
    drag_to_hue(&mut app, 0.0);
    assert_ne!(drawn(&app), dragged, "the color is seen on it");

    app.key(Key::Escape);
    assert_eq!(drawn(&app), from_the_keyboard);
}

#[test]
fn color_changes_once_while_a_key_is_held_where_each_change_blinks() {
    for (place, count) in [
        (Place::Keys, 6),
        (Place::OneColor, 6),
        (Place::Stored, 1),
        (Place::StoredKeys, 1),
    ] {
        for key in [Key::Left, Key::Up] {
            let mut app = place.app();
            app.click_at(point_on(&app, field(&app), 0.5, 0.5));
            app.effects();
            app.key(key);
            for _ in 0..5 {
                app.event(InputEvent::KeyRepeat(key));
            }
            assert_eq!(app.effects().len(), count, "{place:?}, {key:?}");

            app.focus_element(strip(&app));
            app.key(Key::Down);
            for _ in 0..5 {
                app.event(InputEvent::KeyRepeat(Key::Down));
            }
            assert_eq!(app.effects().len(), count, "{place:?}, strip");
        }
    }
}

#[test]
fn held_arrow_is_taken_back_at_once() {
    let mut app = Place::Keys.app();
    // Not all preferences: a color taken back stays among those used last.
    let choices = |app: &TestApp| app.model().preferences.control_configs();
    let start = choices(&app);
    app.focus_element(field(&app));
    app.key(Key::Right);
    for _ in 0..20 {
        app.event(InputEvent::KeyRepeat(Key::Right));
    }
    app.focus_element(strip(&app));
    app.key(Key::Down);
    assert_ne!(choices(&app), start);

    app.click_undo();
    assert_eq!(choices(&app), start);

    // Two colors chosen with the mouse are two changes, however close they are.
    app.click_at(hue(&app, 100.0));
    let first = choices(&app);
    app.click_at(hue(&app, 102.0));
    app.click_undo();
    assert_eq!(choices(&app), first);
}

#[test]
fn each_color_of_an_effect_is_chosen_in_the_same_picker() {
    let mut app = Place::Effect("gradient").app();
    app.worker(effects_box::show_all(true));
    let strings = app.strings();
    let of_the_effect = |app: &TestApp| {
        let key = app.model().device_views[0].key;
        app.model().preferences.control_config(key).effect
    };
    let first = of_the_effect(&app).shown_colors()[0];
    app.click(strings.effect_second_color);
    assert_eq!(app.effects(), []);
    let blue = hue(&app, 240.0);
    app.click_at(blue);
    assert_eq!(of_the_effect(&app).shown_colors(), [first, BLUE]);

    // An effect starts with its first color, and one with a single color has no
    // choice.
    app.click(strings.effect_fire);
    assert_eq!(app.model().color_slot, 0);
    app.worker(Msg::ChooseColorSlot(1));
    app.effects();
    app.click(strings.effect_key_glow);
    assert!(!app.shows(strings.effect_second_color));
    click_color(&mut app, RED);
    assert_eq!(of_the_effect(&app).shown_colors()[0], RED);
}

#[test]
fn second_color_is_not_kept_for_another_profile_or_keyboard() {
    let mut app = Place::Effect("gradient").app();
    let key = app.model().device_views[0].key;
    app.worker(Msg::ChooseColorSlot(1));
    app.worker(Msg::Profile(key, ProfileMsg::Add));
    assert_eq!(app.model().color_slot, 0);

    let mut devices = devices_in(SampleState::Several);
    app.worker(Msg::DevicesChanged(devices.clone()));
    app.worker(Msg::ChooseColorSlot(1));
    app.worker(Msg::SelectDevice(0));
    assert_eq!(app.model().color_slot, 0);
    app.worker(Msg::ChooseColorSlot(1));
    devices.remove(0);
    app.worker(Msg::DevicesChanged(devices));
    assert_eq!(app.model().color_slot, 0);
}

#[test]
fn light_that_is_off_goes_on_with_a_color_and_is_drawn_so() {
    let mut app = app_with_light("off static 50 3 - ff0000");
    let dark = drawn(&app);
    let blue = hue(&app, 240.0);
    press(&mut app, blue);
    assert_ne!(drawn(&app), dark);
    release(&mut app, blue);
    let expected = Some("on static 50 3 - 0000ff".to_owned());
    assert_eq!(asked_light(&mut app), expected);

    // Like the speed, also with the one it had.
    let mut app = app_with_light("off static 50 3 - ff0000");
    click_color(&mut app, RED);
    let expected = Some("on static 50 3 - ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);
}

#[test]
fn rings_have_room_around_the_field_and_the_strip() {
    for place in PLACES {
        for window in WINDOWS {
            let mut app = place.app();
            app.program.resize(window, &mut app.canvas);
            let root = app.program.root();
            let rect = |id| root.find(id).unwrap().rect();
            let (field, strip) = (rect(field(&app)), rect(strip(&app)));
            let around = Rect::new(field.x, field.y, strip.right() - field.x, field.height)
                .inset(-9.0, -9.0);
            let others = root.clickable_ids().into_iter().map(rect);
            for other in others.filter(|&other| other != field && other != strip) {
                let is_picker = other.height > field.height;
                let covered = around.intersection(other);
                assert!(
                    is_picker || covered.is_none_or(|part| part.width <= 0.0 || part.height <= 0.0),
                    "{place:?}, {window:?}: {other:?} at {around:?}"
                );
            }
            // In a half; beside the drawing the options have 452 or 512 inside.
            assert!(field.width >= 159.0, "{place:?}, {window:?}: {field:?}");
        }
    }
}

#[test]
fn drag_leaves_nothing_behind_when_something_else_comes_into_view() {
    for place in PLACES {
        // The settings and another tab.
        for (there, back) in [
            (Msg::ShowPage(Page::Settings), Msg::ShowPage(Page::Main)),
            (Msg::SelectTab(1), Msg::SelectTab(0)),
        ] {
            if place == Place::Plain && matches!(there, Msg::SelectTab(_)) {
                continue;
            }
            let mut app = place.app();
            let before = drawn(&app);
            press_hue(&mut app, 240.0);
            app.worker(there.clone());
            let on_the_way: &[Effect] = match there {
                Msg::ShowPage(_) => &[Effect::ReadStartBlock],
                _ => &[],
            };
            assert_eq!(app.effects(), on_the_way);
            app.worker(back);
            // Another tab closes what was open on the first one.
            if matches!(place, Place::Effect(_)) {
                app.worker(Msg::ShowLights(LightsView::Effect));
            }
            assert_eq!(drawn(&app), before, "{place:?}, {there:?}");
            release(&mut app, Point::default());
            assert_eq!(app.effects(), [], "{place:?}, {there:?}");
        }
    }
}

#[test]
fn drag_leaves_nothing_behind_when_other_keys_are_picked() {
    let mut app = Place::Keys.app();
    app.click("A");
    // Or its name would be on the drawing while the mouse is on the key.
    app.event(InputEvent::PointerLeft);
    let before = drawn(&app);
    press_hue(&mut app, 240.0);
    let pick = |id| Msg::Drawing(DrawingMsg::Pick(MapPick::Part(id)));
    let picked = app.model().selection.parts().clone();
    app.worker(pick(5));
    assert_ne!(app.model().selection.parts(), &picked);
    app.worker(pick(5));
    assert_eq!(app.model().selection.parts(), &picked);
    assert_eq!(drawn(&app), before);
    release(&mut app, Point::default());
    assert_eq!(app.effects(), []);
}

#[test]
fn second_color_of_an_effect_is_dragged_like_the_first() {
    let mut app = Place::Effect("gradient").app();
    let key = app.model().device_views[0].key;
    app.click(app.strings().effect_second_color);
    let before = drawn(&app);
    let blue = hue(&app, 240.0);
    press(&mut app, blue);
    let dragged = drawn(&app);
    assert_ne!(dragged, before);
    assert_eq!(app.effects(), []);
    app.key(Key::Escape);
    assert_eq!(drawn(&app), before);

    app.event(InputEvent::PointerReleased(blue));
    press(&mut app, blue);
    release(&mut app, blue);
    assert_eq!(drawn(&app), dragged);
    let effect = app.model().preferences.control_config(key).effect;
    assert_eq!(effect.shown_colors(), [RED, BLUE]);
    assert_eq!(app.effects().len(), 1);
}

#[test]
fn color_of_all_keys_is_the_one_they_have() {
    let mut app = Place::Keys.app();
    let (key, layout) = {
        let view = &app.model().device_views[0];
        (view.key, view.layout.unwrap())
    };
    let base = RgbColor::new(0x00, 0xCC, 0xFF);
    app.worker(Msg::ChangeControl(key, ControlChange::Color(base)));
    let all = layout.parts().map(|part| part.id).collect();
    app.worker(Msg::ChangeControl(key, ControlChange::Paint(all, RED)));
    app.effects();
    assert!(app.shows("#ff0000") && is_marked(&app));

    click_color(&mut app, base);
    assert_eq!(sent(&mut app), Some(base));
    assert!(app.shows("#00ccff"));

    // One key with a color of its own changes nothing about the others.
    app.worker(Msg::ChangeControl(
        key,
        ControlChange::Paint([PartId(4)].into(), RED),
    ));
    assert!(app.shows("#00ccff") && is_marked(&app));
}

#[test]
fn color_that_the_keyboard_does_not_show_is_not_marked() {
    let mut app = Place::Plain.app();
    let key = app.model().device_views[0].key;
    assert!(is_marked(&app));
    app.worker(Msg::ApplySetting(key, Setting::Lighting(Lighting::Onboard)));
    assert!(!is_marked(&app));
}

#[test]
fn color_of_a_light_with_an_unknown_effect_is_sent() {
    let mut app = app_with_light("on - 50 3 - ff0000");
    assert!(!is_marked(&app));
    click_color(&mut app, RED);
    let expected = Some("on static 50 3 - ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);
}

#[test]
fn sent_color_is_not_replaced_by_the_last_lights_of_the_keyboard() {
    let mut app = Place::Effect("glow").app();
    let key = app.model().device_views[0].key;
    app.worker(Msg::WindowVisible(true));
    app.worker(Msg::WindowFocused(true));
    let lights = green_lights(key, EffectKind::KeyGlow);
    app.worker(Msg::LightsChanged(Some(lights.clone())));
    let old = drawn(&app);

    let blue = hue(&app, 240.0);
    press(&mut app, blue);
    release(&mut app, blue);
    assert_eq!(sent(&mut app), Some(BLUE));
    assert_ne!(drawn(&app), old, "the lights had the color from before");

    // The next ones have the new color.
    app.worker(Msg::LightsChanged(Some(lights)));
    assert_eq!(drawn(&app), old);
}

#[test]
fn color_of_a_keyboard_that_takes_no_settings_cannot_be_chosen() {
    for place in [Place::OneColor, Place::Plain] {
        let mut app = place.app();
        let mut keyboard = app.model().device_views[0].clone();
        keyboard.takes_settings = false;
        let target = ColorTarget {
            device: keyboard.key,
            place: ColorPlace::Static,
        };
        app.worker(Msg::DevicesChanged(vec![keyboard]));
        cannot_choose(&mut app, target, place);
    }
}

/// Returns the colors used last.
fn last_colors(app: &TestApp) -> Vec<RgbColor> {
    app.model().preferences.last_colors.clone()
}

/// Returns whether the work asked for since the last call writes the preferences.
fn saves(app: &mut TestApp) -> bool {
    let effects = app.effects();
    let [effect] = &effects[..] else {
        panic!("one change: {effects:?}");
    };
    match effect {
        Effect::SaveAndApply(..) | Effect::UpdateControl(..) => true,
        Effect::ChangeKeyColors { saves, .. } => *saves,
        Effect::ApplySetting(..) => false,
        other => panic!("unexpected work: {other:?}"),
    }
}

/// Tells whether a ready color or one used last can be clicked for `color`.
fn offers_swatch(app: &TestApp, color: RgbColor) -> bool {
    swatches(app, color).next().is_some()
}

/// Returns where the swatches are that choose `color`.
fn swatches(app: &TestApp, color: RgbColor) -> impl Iterator<Item = Rect> {
    let root = app.program.root();
    let ids = root.clickable_ids().into_iter().filter(move |&id| {
        matches!(root.message(id), Some(Msg::PickColor { color: Picked::Exact(offered), .. })
            if *offered == color)
    });
    ids.map(|id| root.find(id).unwrap().rect())
}

/// Returns where the swatch is that chooses `color`.
fn swatch(app: &TestApp, color: RgbColor) -> Rect {
    swatches(app, color).next().expect("the swatch is there")
}

/// Returns where the slider of the brightness is, if the page has one beside the
/// color.
fn brightness(app: &TestApp) -> Option<Rect> {
    let root = app.program.root();
    let theme = app.program.theme();
    let sliders = root.clickable_ids().into_iter().filter(|&id| {
        id != strip(app) && root.track_fraction(id, Point::default(), theme).is_some()
    });
    let sliders: Vec<_> = sliders.map(|id| root.find(id).unwrap().rect()).collect();
    assert!(sliders.len() <= 1, "{sliders:?}");
    sliders.first().copied()
}

/// Tells whether the swatch that chooses `color` has the mark of the chosen one.
fn is_swatch_marked(app: &TestApp, color: RgbColor) -> bool {
    let swatch = swatch(app, color);
    let painted = app.painted();
    let mut calls = painted.calls().iter();
    calls.any(|call| {
        matches!(call, DrawCall::Icon { glyph, rect, .. }
            if *glyph == Glyph::CHECK && *rect == swatch)
    })
}

#[test]
fn name_of_the_last_colors_is_muted_while_the_device_is_away() {
    for place in PLACES {
        let mut app = place.app();
        let name = app.strings().lighting_last_colors;
        let blue = hue(&app, 240.0);
        press(&mut app, blue);
        release(&mut app, blue);
        let colors = Theme::dark().colors;
        assert_eq!(text_color(&app, name), Some(colors.text), "{place:?}");

        let mut keyboard = app.model().device_views[0].clone();
        keyboard.connection = None;
        app.worker(Msg::DevicesChanged(vec![keyboard]));

        let muted = Some(colors.text_muted);
        assert_eq!(text_color(&app, name), muted, "{place:?}");
    }
}

#[test]
fn color_used_last_is_offered_on_every_page_and_saved() {
    for place in PLACES {
        let mut app = place.app();
        let name = app.strings().lighting_last_colors;
        assert!(!app.shows(name), "{place:?}: no row while there is none");
        assert_eq!(last_colors(&app), [], "{place:?}: red is a ready color");
        let at = |app: &TestApp, id| app.program.root().find(id).unwrap().rect();
        let others = |app: &TestApp| {
            let color = (at(app, field(app)), at(app, strip(app)));
            (color, brightness(app), swatch(app, RED))
        };
        let above = others(&app);
        assert!(above.1.is_some(), "{place:?}");
        let blue = hue(&app, 240.0);
        press_hue(&mut app, 120.0);
        drag_to(&mut app, blue);
        assert_eq!(last_colors(&app), [], "{place:?}: not while dragging");

        release(&mut app, blue);

        assert!(saves(&mut app), "{place:?}");
        assert_eq!(last_colors(&app), [BLUE], "{place:?}");
        assert!(app.shows(name), "{place:?}");
        assert!(offers_swatch(&app, BLUE), "{place:?}");
        assert!(is_swatch_marked(&app, BLUE), "{place:?}");
        assert_eq!(others(&app), above, "{place:?}: nothing else moves");
    }
}

#[test]
fn color_picker_ends_with_the_colors_used_last() {
    for place in PLACES {
        let mut app = place.app();
        app.click_at(hue(&app, 240.0));
        for window in WINDOWS {
            app.program.resize(window, &mut app.canvas);
            let last = swatch(&app, BLUE);
            let ready = swatch(&app, RED);
            assert!(ready.bottom() < last.y, "{place:?}, {window:?}");
            let root = app.program.root();
            let ids = root.clickable_ids().into_iter();
            let below = ids.map(|id| root.find(id).unwrap().rect()).find(|other| {
                // On a wide page other rows stand beside the color.
                let is_in_column = other.x < last.right() && last.x < other.right();
                is_in_column && other.y >= last.bottom()
            });
            assert_eq!(below, None, "{place:?}, {window:?}");
            let brightness = brightness(&app).expect("the brightness");
            let field = root.find(field(&app)).unwrap().rect();
            assert!(brightness.bottom() < field.y, "{place:?}, {window:?}");
        }
    }
}

/// Returns the keyboards that have colors of single keys, on those, in a window of `size`.
fn key_colors_in(size: Size) -> [TestApp; 2] {
    [Place::Keys, Place::StoredKeys].map(|place| {
        let mut app = place.app();
        app.program.resize(size, &mut app.canvas);
        app
    })
}

#[test]
fn field_is_as_wide_as_high_in_a_half() {
    for app in key_colors_in(WINDOW_MIN_SIZE) {
        let root = app.program.root();
        let field = root.find(field(&app)).unwrap().rect();
        assert!((field.width - 160.0).abs() <= 1.0, "{field:?}");
        assert!((field.height - 160.0).abs() <= 1.0, "{field:?}");

        let mut numbers = numbers(&app);
        assert_eq!(numbers.len(), 4, "the code, red, green and blue");
        let mut ids = root.clickable_ids().into_iter();
        let from_key = ids.find(|&id| matches!(root.message(id), Some(Msg::TakeColor(_))));
        numbers.push(root.find(from_key.unwrap()).unwrap().rect());
        // The gap between the halves.
        let half = (744.0 - 32.0) / 2.0;
        for number in numbers {
            assert!(number.right() <= field.x + half + 0.1, "{number:?}");
            assert!(number.bottom() <= field.bottom(), "{number:?}");
        }
    }
}

#[test]
fn field_stands_beside_the_pictures_only_where_both_have_room() {
    for (window, is_beside) in [
        (WINDOWS[0], true),
        (WINDOWS[3], true),
        (WINDOWS[2], false),
        (WINDOWS[4], false),
    ] {
        for app in key_colors_in(window) {
            let root = app.program.root();
            let field = root.find(field(&app)).unwrap().rect();
            let themes = root.clickable_ids().into_iter();
            let mut themes = themes.filter(|&id| matches!(root.message(id), Some(Msg::Fill(_))));
            let last = themes.next_back().expect("the last theme");
            let last = root.find(last).unwrap().rect();
            assert_eq!(field.y < last.bottom(), is_beside, "{window:?}: {field:?}");
            assert_eq!(field.x > last.right(), is_beside, "{window:?}: {field:?}");
        }
    }
}

#[test]
fn color_of_an_effect_stands_beside_how_it_moves_only_where_both_have_room() {
    for (window, is_beside) in [(WINDOW_MIN_SIZE, true), (WINDOWS[4], false)] {
        let mut app = Place::Effect("wave two").app();
        app.program.resize(window, &mut app.canvas);
        let field = app.program.root().find(field(&app)).unwrap().rect();
        let key = app.model().device_views[0].key;
        let effect = app.model().preferences.control_config(key).effect;
        let slow = LightEffect {
            speed: Speed::Slow,
            ..effect
        };
        let speed = sender(&app, &Msg::ChangeControl(key, ControlChange::Effect(slow)));
        assert_eq!(field.x > speed.right(), is_beside, "{window:?}: {field:?}");
    }
}

#[test]
fn color_of_an_effect_that_does_not_move_has_the_whole_width() {
    for window in WINDOWS {
        let mut app = Place::Stored.app();
        app.program.resize(window, &mut app.canvas);
        let field = app.program.root().find(field(&app)).unwrap().rect();
        let sign = Msg::ToggleHelp(HelpTopic::StoredEffect(StoredEffect::Static));
        let tile = sender(&app, &sign);
        // The sign is at the right end of the first tile.
        assert!(field.x < tile.x, "{window:?}: {field:?}");
        assert!(field.width >= 250.0, "{window:?}: {field:?}");
    }
}

#[test]
fn most_of_the_field_is_in_view_in_the_smallest_window() {
    for language in Language::ALL {
        let [mut app, _] = key_colors_in(WINDOW_MIN_SIZE);
        app.worker(Msg::SetLanguage(language));
        let root = app.program.root();
        let field = root.find(field(&app)).unwrap().rect();
        let options = root.regions().pop().unwrap();
        let view = options.scroll_view().unwrap();
        let seen = field.intersection(view).expect("some of it").height;
        // With the made-up widths of letters here the end of the Polish groups goes to a line of
        // its own. In the real font it does not; a test of `mygearpanel-win` checks that.
        let groups = app.program.root().find(app.clickables("WASD")[0].0);
        let end = sender(&app, &Msg::Drawing(DrawingMsg::UndoColor));
        let seen = seen + end.y - groups.unwrap().rect().y;
        assert!(seen >= 100.0, "{language:?}: {seen}");
    }
}

#[test]
fn color_of_an_effect_and_a_ready_one_are_in_view_at_2560x1400() {
    let keyboard = Place::Keys.keyboard();
    let view = |app: &TestApp| {
        let regions = app.program.root().regions();
        regions.last().unwrap().scroll_view().unwrap()
    };
    for language in Language::ALL {
        let mut app = app_in(LARGE_WINDOW, &keyboard, true);
        app.worker(Msg::SetLanguage(language));
        let effect = ControlChange::Effect("wave two".parse().unwrap());
        app.worker(Msg::ChangeControl(keyboard.key, effect));
        app.click(app.strings().effect);
        app.effects();
        // Above the fade of what goes on below.
        let bottom = view(&app).bottom() - app.program.theme().spacing.xl;
        let field = app.program.root().find(field(&app)).unwrap().rect();
        assert!(field.bottom() <= bottom, "{language:?}: {field:?}");
        let numbers = numbers(&app);
        assert_eq!(numbers.len(), 4, "the code, red, green and blue");
        for number in numbers {
            assert!(number.bottom() <= bottom, "{language:?}: {number:?}");
        }

        let ready = swatch(&app, RED);
        assert!(ready.bottom() <= bottom, "{language:?}: {ready:?}");
        app.click_at(ready.center());
        assert_eq!(sent(&mut app), Some(RED), "{language:?}");
    }
}

#[test]
fn click_after_typing_chooses_the_color_that_was_under_the_mouse() {
    let old = [0x10, 0x20, 0x30].map(|level| RgbColor::new(level, 0x80, 0xC0));
    // The code, and the red part of red.
    let typed = [
        (0, "1ec8fe", RgbColor::new(0x1E, 0xC8, 0xFE)),
        (1, "7", RgbColor::new(0x07, 0x00, 0x00)),
    ];
    for place in PLACES {
        for (number, text, typed) in typed {
            for clicked in old {
                let mut app = place.app();
                let targets = offered(&app).into_iter().find_map(|msg| match msg {
                    Msg::PickColor { target, .. } => Some(target),
                    _ => None,
                });
                let target = targets.expect("a ready color");
                for color in old {
                    app.worker(Msg::PickColor {
                        target: target.clone(),
                        color: Picked::Exact(color),
                        how: Picking::Released,
                    });
                }
                click_color(&mut app, RED);
                app.effects();
                click_number(&mut app, number);
                app.type_text(text);
                let at = swatch(&app, clicked).center();

                app.click_at(at);

                let sent: Vec<_> = app.effects().iter().map(sent_color).collect();
                assert_eq!(sent, [typed, clicked], "{place:?}, {text}");
                assert_eq!(last_colors(&app)[0], typed, "{place:?}, {text}");
            }
        }
    }
}

#[test]
fn color_from_a_typed_value_is_used_last() {
    for place in PLACES {
        let mut app = place.app();
        click_number(&mut app, 3);
        app.type_text("9");
        app.key(Key::Activate);

        assert!(saves(&mut app), "{place:?}");
        assert_eq!(last_colors(&app), [RgbColor::new(0xFF, 0x00, 0x09)]);
    }
}

#[test]
fn preview_arrow_and_cancel_add_no_color() {
    for place in PLACES {
        let mut app = place.app();
        let blue = hue(&app, 240.0);
        press(&mut app, blue);
        app.key(Key::Escape);
        release(&mut app, blue);
        assert_eq!(app.effects(), [], "{place:?}");

        app.focus_element(field(&app));
        app.key(Key::Right);
        let effects = app.effects();

        assert_eq!(last_colors(&app), [], "{place:?}");
        assert!(
            !matches!(
                effects[..],
                [Effect::SaveAndApply(..) | Effect::ChangeKeyColors { saves: true, .. }]
            ),
            "{place:?}: {effects:?}"
        );
    }
}

#[test]
fn choice_that_leaves_the_list_as_it_is_writes_nothing_new() {
    let mut app = Place::Stored.app();
    let blue = hue(&app, 240.0);
    let green = hue(&app, 120.0);
    for at in [blue, green] {
        app.click_at(at);
        assert!(saves(&mut app));
    }
    let used = last_colors(&app);
    assert_eq!(used, [RgbColor::new(0x00, 0xFF, 0x00), BLUE]);

    // Used again: it keeps its place, so none moves under the pointer.
    app.click_at(blue);
    assert!(!saves(&mut app));
    assert_eq!(last_colors(&app), used);

    // A ready color.
    click_color(&mut app, RED);
    assert!(!saves(&mut app));
    assert_eq!(last_colors(&app), used);

    // The color it has already.
    click_color(&mut app, RED);
    assert_eq!(app.effects(), []);
}
