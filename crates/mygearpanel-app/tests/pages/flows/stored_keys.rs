//! The colors of single keys that a keyboard stores: the view "Colors" of the page of
//! a keyboard that computes its light itself.

use mygearpanel_app::selection::DrawingMsg;
use mygearpanel_core::KeyColors;
use mygearpanel_devices::ALU104_LAYOUT;
use mygearpanel_ui::widget::{MapPick, Picking};

use super::colors::{field, point_on, press, release};
use super::*;

const BLUE: RgbColor = RgbColor::new(0x00, 0x55, 0xFF);
const GREEN: RgbColor = RgbColor::new(0x00, 0xCC, 0x44);
const DARK: RgbColor = RgbColor::new(0, 0, 0);

/// The numbers of A, D, S and W.
const WASD: [u8; 4] = [4, 7, 22, 26];

/// A light with the key colors on.
const SHOWN: &str = "on key_colors 50 4 - rainbow";
/// A light with an effect that is not in its usual direction.
const WAVE_LEFT: &str = "on wave 50 4 left rainbow";

/// Returns the keyboard with `light`, on which every key has the color `color_of` its
/// number.
fn keyboard(light: &str, color_of: impl Fn(u8) -> RgbColor) -> DeviceView {
    let parts = ALU104_LAYOUT.parts();
    DeviceView {
        key_colors: Some(parts.map(|part| (part.id, color_of(part.id.0))).collect()),
        ..keyboard_with_light(light)
    }
}

/// Starts the app with `light` and blue keys, in a window where nothing has to be
/// scrolled.
fn blue_app(light: &str) -> TestApp {
    app_in(LARGE_WINDOW, &keyboard(light, |_| BLUE), false)
}

/// Starts [`blue_app`] in the view "Colors".
fn blue_colors(light: &str) -> TestApp {
    let mut app = blue_app(light);
    app.worker(Msg::ShowLights(LightsView::Colors));
    app
}

/// Returns `parts` with `color`.
fn all(parts: impl IntoIterator<Item = u8>, color: RgbColor) -> KeyColors {
    parts.into_iter().map(|id| (PartId(id), color)).collect()
}

/// Returns every part of the keyboard with `color`.
fn whole(color: RgbColor) -> KeyColors {
    all(ALU104_LAYOUT.parts().map(|part| part.id.0), color)
}

/// Returns the key colors that the app asked for since the last call, and whether it
/// wants them turned on; `None` if it asked for nothing.
fn asked(app: &mut TestApp) -> Option<(KeyColors, bool)> {
    let effects = app.effects();
    assert!(effects.len() <= 1, "more than one change: {effects:?}");
    match effects.into_iter().next()? {
        Effect::ChangeKeyColors {
            colors, turns_on, ..
        } => Some((colors, turns_on)),
        other => panic!("unexpected work: {other:?}"),
    }
}

/// Answers a change like the device worker: the devices, the colors, then the light.
fn take(app: &mut TestApp, (colors, turns_on): (KeyColors, bool)) {
    let mut view = app.model().device_views[0].clone();
    let key = view.key;
    if colors != all([], DARK) {
        let stored = view.key_colors.as_mut().unwrap();
        stored.merge(colors.clone());
        app.worker(Msg::DevicesChanged(vec![view.clone()]));
        app.worker(Msg::KeyColorsTaken(key, colors));
    }
    if turns_on {
        let light = Setting::StoredLight(SHOWN.parse().unwrap());
        view.settings = vec![light];
        app.worker(Msg::DevicesChanged(vec![view]));
        app.worker(Msg::SettingTaken(key, light));
    }
}

/// Returns the message that the keyboard did not take key colors.
fn refused_colors() -> Msg {
    Msg::ApplyFailed(DeviceFailure {
        device: keyboard_with_light(SHOWN).key,
        action: FailedAction::ChangeKeyColors,
        setting: None,
        reason: FailureReason::TimedOut,
    })
}

/// Refuses `colors` like the device worker: which ones, then why.
fn refuse(app: &mut TestApp, colors: KeyColors) {
    let key = app.model().device_views[0].key;
    app.worker(Msg::KeyColorsRefused(key, colors));
    app.worker(refused_colors());
}

/// Tells whether the page shows the colors of the keys, not the effects.
fn shows_colors(app: &TestApp) -> bool {
    let strings = app.strings();
    let is_colors = app.shows(strings.lighting_presets) && !app.shows(strings.effect_wave);
    assert_ne!(is_colors, app.shows(strings.effect_wave));
    is_colors
}

/// Returns the color of the text on the key W, which follows the light of the key.
fn w(app: &TestApp) -> Option<Color> {
    text_color(app, "W")
}

fn pick_wasd(app: &mut TestApp) {
    app.click("WASD");
    let picked = app.model().selection.parts().iter().map(|part| part.0);
    assert_eq!(picked.collect::<Vec<_>>(), WASD);
}

fn is_noted(app: &TestApp, part: &str) -> bool {
    app.texts().iter().any(|text| text.contains(part))
}

#[test]
fn view_follows_the_stored_effect_until_the_user_chooses() {
    for (light, expected) in [
        (SHOWN, true),
        ("off key_colors 50 4 - rainbow", true),
        (WAVE_LEFT, false),
        ("off wave 50 4 left rainbow", false),
        ("on - 50 4 - rainbow", false),
        ("off - 50 4 - rainbow", false),
    ] {
        assert_eq!(shows_colors(&blue_app(light)), expected, "{light}");
    }

    let mut app = blue_app(WAVE_LEFT);
    let report = |light| Msg::DevicesChanged(vec![keyboard(light, |_| BLUE)]);
    app.worker(report(SHOWN));
    assert!(shows_colors(&app), "Fn has turned them on");
    let strings = app.strings();
    app.click(strings.effect);
    app.worker(report(WAVE_LEFT));
    app.worker(report(SHOWN));
    assert!(!shows_colors(&app));
    app.click(strings.effect_colors);
    app.worker(report(WAVE_LEFT));
    assert!(shows_colors(&app));
    assert_eq!(app.effects(), [], "looking changes nothing");
}

#[test]
fn brightness_of_key_colors_goes_to_0_and_back_in_their_view() {
    let mut app = blue_app(SHOWN);

    app.press_slider(0, 0.0);
    app.release_slider(0, 0.0);
    let off = "off key_colors 50 4 - rainbow";
    assert_eq!(asked_light(&mut app).as_deref(), Some(off));
    assert!(shows_colors(&app));
    app.worker(Msg::DevicesChanged(vec![keyboard(off, |_| BLUE)]));
    assert!(shows_colors(&app));

    app.focus_element(app.sliders()[0]);
    app.key(Key::Right);
    for _ in 0..5 {
        app.event(InputEvent::KeyRepeat(Key::Right));
    }
    let on = Some("on key_colors 25 4 - rainbow".to_owned());
    assert_eq!(asked_light(&mut app), on);
}

#[test]
fn brightness_beside_the_colors_changes_the_light_that_is_shown() {
    let mut app = blue_colors(WAVE_LEFT);
    app.press_slider(0, 1.0);
    app.release_slider(0, 1.0);
    let brighter = Some("on wave 100 4 left rainbow".to_owned());
    assert_eq!(asked_light(&mut app), brighter);

    for light in ["on breathing 50 4 - unknown", "on - 50 4 - rainbow"] {
        assert_eq!(blue_colors(light).sliders(), [], "{light}");
    }
}

#[test]
fn picking_opens_the_colors_and_sends_nothing() {
    let mut app = blue_app(WAVE_LEFT);
    let strings = app.strings();
    let map = app.clickables("W")[0].0;
    app.focus_element(map);
    app.key(Key::Right);
    assert!(!shows_colors(&app), "the arrow keys only look around");
    app.key(Key::Space);
    assert!(shows_colors(&app));
    assert_eq!(app.model().selection.parts().len(), 1);
    app.click(strings.deselect);
    assert!(app.shows(strings.whole_keyboard));

    app.click(strings.effect);
    app.click("W");
    assert!(shows_colors(&app));
    app.click(strings.effect);
    let (from, to) = (app.clickables("U")[0].1, app.clickables("K")[0].1);
    app.event(InputEvent::PointerMoved(from));
    app.event(InputEvent::PointerPressed(from));
    app.event(InputEvent::PointerMoved(to));
    app.event(InputEvent::PointerReleased(to));
    assert!(shows_colors(&app));
    let picked = &app.model().selection;
    assert!(
        [24, 12, 13, 14]
            .iter()
            .all(|&id| picked.parts().contains(&PartId(id)))
    );
    assert_eq!(app.effects(), []);
}

#[test]
fn color_is_for_the_picked_keys_or_for_all() {
    let mut app = blue_app(SHOWN);
    let strings = app.strings();
    let before = w(&app);

    click_color(&mut app, GREEN);
    assert_eq!(asked(&mut app), Some((whole(GREEN), true)));
    assert_ne!(w(&app), before);

    pick_wasd(&mut app);
    click_color(&mut app, RED);
    assert_eq!(asked(&mut app), Some((all(WASD, RED), true)));
    app.click(strings.deselect);
    let mixed = strings.several_colors;
    assert!(app.shows(mixed));
}

#[test]
fn several_colors_are_named_only_when_the_keys_have_them() {
    let strings = Language::English.strings();
    for light in [SHOWN, WAVE_LEFT] {
        let mut app = blue_colors(light);
        assert!(app.shows(strings.whole_keyboard), "{light}: one color");
        let mixed = keyboard(light, |id| if WASD.contains(&id) { RED } else { BLUE });
        app.worker(Msg::DevicesChanged(vec![mixed]));
        assert!(is_noted(&app, strings.several_colors), "{light}");
    }
}

#[test]
fn color_the_keys_have_is_sent_only_to_turn_them_on() {
    let mut app = blue_app(SHOWN);
    click_color(&mut app, BLUE);
    assert_eq!(asked(&mut app), None);

    let mut app = blue_colors(WAVE_LEFT);
    click_color(&mut app, BLUE);
    let only_on = Some((all([], BLUE), true));
    assert_eq!(asked(&mut app), only_on, "no table");
    assert!(!app.shows(app.strings().undo), "no color to take back");
    // The page counts on it now.
    click_color(&mut app, BLUE);
    assert_eq!(asked(&mut app), None);
}

#[test]
fn turning_the_colors_on_keeps_the_rest_of_the_light() {
    let mut app = blue_colors(WAVE_LEFT);
    let strings = app.strings();
    let wave = (strings.stored_shows_effect)(strings.effect_wave);
    assert!(is_noted(&app, &wave));

    app.click(strings.turn_on);

    let change = asked(&mut app).unwrap();
    assert_eq!(change, (all([], DARK), true));
    assert!(!is_noted(&app, &wave) && !app.shows(strings.turn_on));
    take(&mut app, change);
    assert!(shows_colors(&app) && !app.shows(strings.turn_on));
    assert_eq!(app.model().pending_key_colors, []);

    // Before the answer the page knows the light too: no direction, the same speed.
    let mut app = blue_colors(WAVE_LEFT);
    app.click(strings.turn_on);
    app.effects();
    app.press_slider(0, 1.0);
    app.release_slider(0, 1.0);
    let light = Some("on key_colors 100 4 - rainbow".to_owned());
    assert_eq!(asked_light(&mut app), light);
}

#[test]
fn light_that_waits_gives_way_to_the_key_colors() {
    let mut app = blue_app(WAVE_LEFT);
    let strings = app.strings();
    app.press_slider(0, 1.0);
    app.release_slider(0, 1.0);
    app.click(strings.effect_snow);
    assert!(asked_two(&mut app));
    app.click(strings.effect_colors);

    click_color(&mut app, RED);

    assert_eq!(asked(&mut app), Some((whole(RED), true)));
    assert_eq!(app.model().pending_stored_light, []);
    assert!(app.shows("100"), "the brightness goes along");
    // Without the table there is no light either: what the keyboard has is back.
    refuse(&mut app, whole(RED));
    assert!(is_noted(
        &app,
        &(strings.stored_shows_effect)(strings.effect_wave)
    ));
    assert!(app.shows("50"));
}

/// Tells whether two lights were asked for since the last call.
fn asked_two(app: &mut TestApp) -> bool {
    matches!(
        app.effects()[..],
        [
            Effect::ApplySetting(_, Setting::StoredLight(_)),
            Effect::ApplySetting(_, Setting::StoredLight(_)),
        ]
    )
}

#[test]
fn effect_takes_the_place_of_the_key_colors_that_stay_stored() {
    let mut app = blue_app(SHOWN);
    let strings = app.strings();
    app.click(strings.effect);
    assert!(app.shows(strings.stored_key_colors));
    let lit = w(&app);
    app.click(strings.effect_colors);
    assert_eq!(w(&app), lit, "the drawing shows them in both views");
    app.click(strings.effect);

    app.click(strings.effect_wave);

    let wave = Some("on wave 50 4 right rainbow".to_owned());
    assert_eq!(asked_light(&mut app), wave);
    assert!(!app.shows(strings.stored_key_colors));
    app.click(strings.effect_colors);
    assert_eq!(w(&app), lit);
    assert!(app.shows(strings.turn_on));
}

#[test]
fn effect_chosen_after_a_color_ends_the_wish_to_turn_them_on() {
    let mut app = blue_colors(WAVE_LEFT);
    let strings = app.strings();
    click_color(&mut app, RED);
    let (colors, _) = asked(&mut app).unwrap();
    app.click(strings.effect);
    app.click(strings.effect_snow);
    app.effects();

    app.click(strings.effect_colors);

    let snow = (strings.stored_shows_effect)(strings.effect_snow);
    assert!(is_noted(&app, &snow));
    take(&mut app, (colors, false));
    assert_eq!(app.model().pending_key_colors, []);
    assert!(is_noted(&app, &snow));
}

#[test]
fn undo_goes_back_over_several_changes_and_switches_nothing() {
    let mut app = blue_app(SHOWN);
    let strings = app.strings();
    assert!(!app.shows(strings.undo));
    pick_wasd(&mut app);
    for color in [RED, GREEN] {
        click_color(&mut app, color);
        let change = asked(&mut app).unwrap();
        take(&mut app, change);
    }
    app.click(strings.deselect);
    click_color(&mut app, RED);
    let change = asked(&mut app).unwrap();
    take(&mut app, change);
    // Fn shows an effect now.
    let mut view = app.model().device_views[0].clone();
    view.settings = vec![Setting::StoredLight(WAVE_LEFT.parse().unwrap())];
    app.worker(Msg::DevicesChanged(vec![view]));
    app.click(strings.effect);
    assert!(!app.shows(strings.undo), "it is for the colors");
    app.click(strings.effect_colors);

    app.click(strings.undo);
    let (colors, turns_on) = asked(&mut app).unwrap();
    assert!(!turns_on);
    let is_right = |(part, color): (PartId, RgbColor)| {
        color == if WASD.contains(&part.0) { GREEN } else { BLUE }
    };
    assert!(colors.iter().count() == 108 && colors.iter().all(is_right));
    assert!(app.shows(strings.turn_on), "the effect stays");
    take(&mut app, (colors, false));

    app.click(strings.undo);
    assert_eq!(asked(&mut app), Some((all(WASD, RED), false)));
    app.click(strings.undo);
    assert_eq!(asked(&mut app), Some((all(WASD, BLUE), false)));
    assert!(!app.shows(strings.undo));
}

#[test]
fn undo_leaves_the_keys_that_were_changed_elsewhere() {
    let mut app = blue_app(SHOWN);
    pick_wasd(&mut app);
    click_color(&mut app, RED);
    let change = asked(&mut app).unwrap();
    take(&mut app, change);
    let elsewhere = keyboard(SHOWN, |id| if WASD.contains(&id) { RED } else { GREEN });
    app.worker(Msg::DevicesChanged(vec![elsewhere]));

    app.click(app.strings().undo);

    assert_eq!(asked(&mut app), Some((all(WASD, BLUE), false)));
}

#[test]
fn steps_with_the_keys_are_taken_back_at_once() {
    let mut app = blue_app(SHOWN);
    pick_wasd(&mut app);
    // The number of the red part.
    let red = |app: &TestApp| app.model().color_pick.clone();
    app.click_field(1);
    for _ in 0..3 {
        app.key(Key::Up);
        app.event(InputEvent::KeyRepeat(Key::Up));
        let change = asked(&mut app).expect("one change for each press");
        take(&mut app, change);
    }
    assert!(red(&app).is_some());

    app.click(app.strings().undo);

    assert_eq!(asked(&mut app), Some((all(WASD, BLUE), false)));
    assert!(!app.shows(app.strings().undo));
}

#[test]
fn colors_that_were_refused_go_back_with_their_undo() {
    let mut app = blue_app(SHOWN);
    let strings = app.strings();
    let key = app.model().device_views[0].key;
    let before = w(&app);
    pick_wasd(&mut app);
    click_color(&mut app, RED);
    let change = asked(&mut app).unwrap();
    take(&mut app, change);
    let red = w(&app);
    app.worker(Msg::ApplySetting(
        key,
        Setting::Sleep(SleepTime::after_minutes(7).unwrap()),
    ));
    app.effects();
    click_color(&mut app, GREEN);
    assert_ne!(w(&app), red);

    refuse(&mut app, all(WASD, GREEN));

    assert_eq!(w(&app), red);
    assert!(app.shows(strings.dismiss));
    assert_eq!(app.model().pending_sleep.len(), 1, "it still waits");
    assert_eq!(app.model().pending_key_colors, []);
    app.effects();
    app.click(strings.undo);
    assert_eq!(asked(&mut app), Some((all(WASD, BLUE), false)));
    assert_eq!(w(&app), before);
    assert!(!app.shows(strings.undo), "the refused change has none");
}

#[test]
fn refused_first_color_cannot_be_taken_back() {
    let mut app = blue_app(SHOWN);
    click_color(&mut app, RED);
    app.effects();
    assert!(app.shows(app.strings().undo));

    refuse(&mut app, whole(RED));

    assert!(!app.shows(app.strings().undo));
}

#[test]
fn refused_step_does_not_join_the_next_one_to_another_change() {
    let mut app = blue_app(SHOWN);
    let strings = app.strings();
    click_color(&mut app, RED);
    let change = asked(&mut app).unwrap();
    take(&mut app, change);
    app.click_field(1);
    app.key(Key::Down);
    let step = asked(&mut app).unwrap().0;
    refuse(&mut app, step);

    app.key(Key::Down);
    let change = asked(&mut app).unwrap();
    take(&mut app, change);

    app.click(strings.undo);
    assert_eq!(asked(&mut app), Some((whole(RED), false)));
    app.click(strings.undo);
    assert_eq!(asked(&mut app), Some((whole(BLUE), false)));
}

#[test]
fn light_that_was_refused_after_the_colors_leaves_them() {
    let mut app = blue_colors(WAVE_LEFT);
    let strings = app.strings();
    click_color(&mut app, RED);
    let (colors, _) = asked(&mut app).unwrap();
    take(&mut app, (colors, false));
    let red = w(&app);
    assert!(!app.shows(strings.turn_on), "the light still waits");

    app.worker(refused_light());

    assert!(app.shows(strings.turn_on));
    assert_eq!(w(&app), red);
    assert!(app.shows(strings.undo));
    assert_eq!(app.model().pending_key_colors, []);
}

#[test]
fn second_of_two_quick_colors_is_shown_while_the_first_is_answered() {
    let mut app = blue_app(SHOWN);
    pick_wasd(&mut app);
    click_color(&mut app, RED);
    let first = asked(&mut app).unwrap();
    click_color(&mut app, GREEN);
    let second = asked(&mut app).unwrap();
    let green = w(&app);

    take(&mut app, first);
    assert_eq!(w(&app), green);
    // The first one is stored, so only the second one goes.
    refuse(&mut app, second.0.clone());
    assert_ne!(w(&app), green);
    app.click(app.strings().undo);
    assert_eq!(asked(&mut app), Some((all(WASD, BLUE), false)));

    // It was sent all the same.
    take(&mut app, second);
}

#[test]
fn another_device_drops_the_picked_keys_and_the_undo() {
    let mut devices = vec![keyboard(SHOWN, |_| BLUE), mouse()];
    let mut app = TestApp::new(devices.clone());
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    pick_wasd(&mut app);
    click_color(&mut app, RED);
    app.effects();

    app.worker(Msg::SelectDevice(1));
    app.worker(Msg::SelectDevice(0));

    assert_eq!(app.model().selection, Selection::default());
    assert!(!app.shows(app.strings().undo));
    pick_wasd(&mut app);
    devices.remove(0);
    app.worker(Msg::DevicesChanged(devices));
    assert_eq!(app.model().selection, Selection::default());
}

#[test]
fn note_says_what_is_shown_in_place_of_the_colors() {
    for language in Language::ALL {
        let strings = language.strings();
        let effect = |name| (strings.stored_shows_effect)(name);
        let off = strings.stored_shows_nothing.to_owned();
        let lost = strings.stored_color_lost;
        for (light, shown, is_lost) in [
            (WAVE_LEFT, effect(strings.effect_wave), false),
            (
                "on breathing 50 4 - ff0000",
                effect(strings.effect_breathing),
                false,
            ),
            (
                "on breathing 50 4 - unknown",
                effect(strings.effect_breathing),
                true,
            ),
            // It has no color to lose.
            (
                "on color_cycle 50 4 - unknown",
                effect(strings.effect_color_cycle),
                false,
            ),
            ("off wave 50 4 left rainbow", off.clone(), false),
            ("off wave 50 4 left unknown", off.clone(), true),
            ("off key_colors 50 4 - unknown", off.clone(), false),
            (
                "on - 50 4 - unknown",
                strings.stored_shows_unknown.to_owned(),
                false,
            ),
        ] {
            let mut app = blue_colors(light);
            app.worker(Msg::SetLanguage(language));

            let turn_on = strings.stored_colors_wait;
            let expected = if is_lost {
                format!("{shown} {turn_on} {lost}")
            } else {
                format!("{shown} {turn_on}")
            };
            assert!(app.shows(&expected), "{light}: {:?}", app.texts());
            assert!(app.shows(strings.turn_on), "{light}");
            for other in [strings.stored_color_unknown, strings.stored_light_unknown] {
                assert!(!app.shows(other), "{light}");
            }

            // Without a color the keyboard would go dark.
            app.worker(Msg::DevicesChanged(vec![keyboard(light, |_| DARK)]));
            assert!(is_noted(&app, strings.stored_no_colors), "{light}");
            assert!(!app.shows(strings.turn_on), "{light}");
        }
        let app = blue_app("on key_colors 50 4 - unknown");
        for text in [strings.stored_colors_wait, strings.stored_key_colors] {
            assert!(!is_noted(&app, text));
        }
    }
}

#[test]
fn first_color_of_a_keyboard_without_any_turns_it_on() {
    let mut app = blue_colors(WAVE_LEFT);
    app.worker(Msg::DevicesChanged(vec![keyboard(WAVE_LEFT, |_| DARK)]));
    app.click("W");
    click_color(&mut app, RED);
    assert_eq!(asked(&mut app), Some((all([26], RED), true)));
}

#[test]
fn key_colors_that_cannot_be_changed_are_only_shown() {
    let asleep = DeviceView {
        connection: None,
        ..keyboard(SHOWN, |_| BLUE)
    };
    let on_bluetooth = DeviceView {
        takes_settings: false,
        ..keyboard(SHOWN, |_| BLUE)
    };
    let not_read = DeviceView {
        key_colors: None,
        ..keyboard(SHOWN, |_| BLUE)
    };
    let strings = Language::English.strings();
    for (view, notice, has_groups) in [
        (asleep, Some(strings.keyboard_asleep), true),
        (on_bluetooth, Some(strings.keyboard_on_bluetooth), false),
        (not_read, None, true),
    ] {
        // Something was picked and colored before.
        let mut app = blue_app(SHOWN);
        pick_wasd(&mut app);
        click_color(&mut app, RED);
        app.effects();
        app.worker(Msg::DevicesChanged(vec![view.clone()]));

        assert!(shows_colors(&app));
        assert_eq!(app.shows(strings.group_arrows), has_groups);
        if let Some(notice) = notice {
            assert!(app.shows(notice));
        }
        let root = app.program.root();
        let is_idle = |id| {
            let msg = root.message(id);
            !root.is_pickable(id) && !matches!(msg, Some(Msg::PickColor { .. } | Msg::Drawing(_)))
        };
        assert!(root.clickable_ids().into_iter().all(is_idle), "{notice:?}");

        // Nor does what was on its way.
        for msg in [
            Msg::Drawing(DrawingMsg::UndoColor),
            Msg::TurnKeyColorsOn(view.key),
        ] {
            app.worker(msg);
            assert_eq!(app.effects(), [], "{notice:?}");
        }
        // Looking around works.
        app.click(strings.effect);
        assert!(!shows_colors(&app));
        assert_eq!(app.effects(), []);
    }
}

#[test]
fn keyboard_without_key_colors_has_only_its_effects() {
    let mut view = keyboard(WAVE_LEFT, |_| BLUE);
    let lighting = view.capabilities.lighting.as_mut().unwrap();
    lighting.stored.as_mut().unwrap().key_colors = false;
    let mut app = app_in(LARGE_WINDOW, &view, false);
    let strings = app.strings();
    assert_eq!(app.clickables(strings.effect), []);
    assert!(!app.shows(strings.group_arrows));

    app.worker(Msg::Drawing(DrawingMsg::Pick(MapPick::Part(0))));
    assert_eq!(app.model().selection, Selection::default());
}

#[test]
fn drag_is_drawn_on_the_picked_keys_alone() {
    let mut app = blue_app(SHOWN);
    pick_wasd(&mut app);
    let (picked, other) = (w(&app), text_color(&app, "K"));
    let target = app.program.root().clickable_ids().into_iter();
    let target = target.filter_map(|id| match app.program.root().message(id) {
        Some(Msg::PickColor { target, .. }) => Some(target.clone()),
        _ => None,
    });
    let target = target.into_iter().next().unwrap();

    app.worker(Msg::PickColor {
        target,
        color: Picked::Hsv(mygearpanel_ui::Hsv::of(Color::rgba(255, 0, 0, 255))),
        how: Picking::Preview,
    });

    assert_ne!(w(&app), picked);
    assert_eq!(text_color(&app, "K"), other);
    assert_eq!(app.effects(), []);
}

/// Clicks the hue of pure blue at the lower edge of the color field.
fn click_blue_on_the_field(app: &mut TestApp) {
    let at = point_on(app, field(app), 240.0 / 359.0, 1.0);
    press(app, at);
    release(app, at);
}

/// Returns the first color of a change.
fn first_color(change: Option<(KeyColors, bool)>) -> Option<RgbColor> {
    let (colors, _) = change?;
    colors.iter().next().map(|(_, color)| color)
}

#[test]
fn field_never_starts_from_dark_keys() {
    // The number of Esc, the first key.
    let is_esc = |id| id == 41;
    let dark = keyboard(WAVE_LEFT, |_| DARK);
    let mixed = |light| keyboard(light, |id| if is_esc(id) { DARK } else { RED });
    let strings = Language::English.strings();
    for (name, view) in [
        ("all dark", dark),
        ("Esc dark, effect", mixed(WAVE_LEFT)),
        ("Esc dark, shown", mixed(SHOWN)),
    ] {
        let start = || {
            let mut app = app_in(LARGE_WINDOW, &view, false);
            app.click(strings.effect_colors);
            app
        };
        let mut app = start();
        assert!(!app.shows("#000000"), "{name}");
        click_blue_on_the_field(&mut app);
        let blue = RgbColor::new(0, 0, 0xFF);
        assert_eq!(asked(&mut app), Some((whole(blue), true)), "{name}");

        for key in [Key::Left, Key::Right, Key::Up, Key::Down] {
            let mut app = start();
            app.focus_element(field(&app));
            app.key(key);
            if let Some(color) = first_color(asked(&mut app)) {
                assert_ne!(color, DARK, "{name}, {key:?}");
            }
        }
    }
}

#[test]
fn field_starts_from_a_lit_color_after_a_dark_one_was_used_last() {
    let mut app = blue_colors("on static 50 4 - 000000");
    app.worker(Msg::DevicesChanged(vec![keyboard(
        "on static 50 4 - 000000",
        |_| DARK,
    )]));
    assert!(!app.shows("#000000"));
}

#[test]
fn dark_keys_that_are_shown_keep_their_color_on_the_card() {
    let app = app_in(LARGE_WINDOW, &keyboard(SHOWN, |_| DARK), false);
    assert!(app.shows("#000000"));
}

#[test]
fn no_light_for_dark_keys_does_not_end_the_effect() {
    let view = keyboard(WAVE_LEFT, |_| DARK);
    let mut app = app_in(LARGE_WINDOW, &view, false);
    app.click(app.strings().effect_colors);
    for picks in [false, true] {
        if picks {
            pick_wasd(&mut app);
        }
        click_color(&mut app, DARK);
        assert_eq!(asked(&mut app), None);
    }
    assert!(is_noted(&app, app.strings().stored_no_colors));
}

/// Gives W, A, S and D `color` and lets the keyboard take it.
fn color_wasd(app: &mut TestApp, color: RgbColor) {
    click_color(app, color);
    let change = asked(app).unwrap();
    assert_eq!(change.0, all(WASD, color));
    take(app, change);
}

/// Clicks "Undo" and returns the colors sent.
fn undo(app: &mut TestApp) -> KeyColors {
    app.click(app.strings().undo);
    let (colors, turns_on) = asked(app).unwrap();
    assert!(!turns_on);
    colors
}

#[test]
fn undo_that_was_refused_can_be_done_again() {
    let mut app = blue_app(SHOWN);
    pick_wasd(&mut app);
    color_wasd(&mut app, RED);
    let red = w(&app);

    let colors = undo(&mut app);
    assert_eq!(colors, all(WASD, BLUE));
    refuse(&mut app, colors);

    assert_eq!(w(&app), red);
    assert_eq!(undo(&mut app), all(WASD, BLUE));
    take(&mut app, (all(WASD, BLUE), false));
    assert!(!app.shows(app.strings().undo), "it is done now");
}

#[test]
fn second_undo_does_not_lose_the_first_one_that_is_refused() {
    let mut app = blue_app(SHOWN);
    pick_wasd(&mut app);
    color_wasd(&mut app, RED);
    color_wasd(&mut app, GREEN);
    let first = undo(&mut app);
    let second = undo(&mut app);
    assert_eq!((&first, &second), (&all(WASD, RED), &all(WASD, BLUE)));
    assert!(!app.shows(app.strings().undo));

    // Only the first one was sent when it failed.
    refuse(&mut app, first);
    refuse(&mut app, second);

    assert_eq!(undo(&mut app), all(WASD, RED));
    take(&mut app, (all(WASD, RED), false));
    assert_eq!(undo(&mut app), all(WASD, BLUE));

    // Both together: the worker sends what came last.
    let mut app = blue_app(SHOWN);
    pick_wasd(&mut app);
    color_wasd(&mut app, RED);
    color_wasd(&mut app, GREEN);
    undo(&mut app);
    let second = undo(&mut app);
    refuse(&mut app, second);
    assert_eq!(undo(&mut app), all(WASD, RED));
    take(&mut app, (all(WASD, RED), false));
    assert_eq!(undo(&mut app), all(WASD, BLUE));
}

#[test]
fn color_chosen_after_an_undo_that_is_refused_is_taken_back_first() {
    let mut app = blue_app(SHOWN);
    pick_wasd(&mut app);
    color_wasd(&mut app, RED);
    let undone = undo(&mut app);
    click_color(&mut app, GREEN);
    let green = asked(&mut app).unwrap();

    refuse(&mut app, undone);
    take(&mut app, green);

    // Red is what the keyboard had before green.
    assert_eq!(undo(&mut app), all(WASD, RED));
    take(&mut app, (all(WASD, RED), false));
    assert_eq!(undo(&mut app), all(WASD, BLUE));
}

#[test]
fn undo_of_a_color_that_was_refused_itself_is_no_step() {
    let mut app = blue_app(SHOWN);
    pick_wasd(&mut app);
    click_color(&mut app, RED);
    let red = asked(&mut app).unwrap().0;
    let blue = undo(&mut app);
    refuse(&mut app, red);
    refuse(&mut app, blue);
    assert!(!app.shows(app.strings().undo));
}

#[test]
fn refused_color_leaves_the_next_one_that_waits() {
    let mut app = blue_colors(WAVE_LEFT);
    let strings = app.strings();
    pick_wasd(&mut app);
    click_color(&mut app, RED);
    let red = asked(&mut app).unwrap().0;
    click_color(&mut app, GREEN);
    let change = asked(&mut app).unwrap();
    let green = w(&app);

    refuse(&mut app, red);

    assert_eq!(w(&app), green);
    assert!(app.shows(strings.dismiss));
    assert!(!app.shows(strings.turn_on), "it still turns them on");
    take(&mut app, change);
    assert_eq!(app.model().pending_key_colors, []);
    // The keyboard never had the red one.
    assert_eq!(undo(&mut app), all(WASD, BLUE));
    take(&mut app, (all(WASD, BLUE), false));
    assert!(!app.shows(strings.undo));
}

#[test]
fn refused_color_leaves_no_light_that_only_it_would_turn_on() {
    let mut app = blue_colors(WAVE_LEFT);
    let strings = app.strings();
    click_color(&mut app, RED);
    let red = asked(&mut app).unwrap().0;
    undo(&mut app);

    refuse(&mut app, red);

    assert!(app.shows(strings.turn_on));
}

#[test]
fn colors_on_bluetooth_do_not_explain_how_to_pick_keys() {
    let help = Msg::ToggleHelp(HelpTopic::KeyColors);
    let has_help = |state| {
        let mut app = app_in(WINDOW_SIZE, &devices_in(state)[0], false);
        app.worker(Msg::ShowLights(LightsView::Colors));
        let root = app.program.root();
        let mut ids = root.clickable_ids().into_iter();
        ids.any(|id| root.message(id) == Some(&help))
    };
    assert!(has_help(SampleState::KeyboardLight));
    assert!(!has_help(SampleState::KeyboardLightBluetooth));
}
