//! The surface mode of a mouse, how its main buttons work and the filter for a single
//! scroll step: a group on the tab "Sensor" and the tab "Buttons".

use mygearpanel_core::{ScrollGuard, SurfaceMode, SwitchMode};

use super::*;
use crate::states::mouse_with_scroll_guard;

/// Returns the filter with this time.
fn guard(ms: u16) -> ScrollGuard {
    ScrollGuard::after_ms(ms).unwrap()
}

/// Returns the work that sets the filter to `guard`.
fn set_guard(guard: ScrollGuard) -> Vec<Effect> {
    vec![Effect::ApplySetting(
        mouse().key,
        Setting::ScrollGuard(guard),
    )]
}

/// Starts the app on the tab "Buttons" of the mouse `view`.
fn app_on_buttons(view: DeviceView) -> TestApp {
    let mut app = TestApp::new(vec![view]);
    app.click(app.strings().buttons);
    app.effects();
    app
}

#[test]
fn surface_choice_sends_the_setting() {
    let mut app = app_with_mouse();
    let strings = app.strings();

    for (name, mode) in [
        (strings.surface_gaming, SurfaceMode::Gaming),
        (strings.surface_standard, SurfaceMode::Standard),
    ] {
        app.click(name);

        let setting = Setting::Surface(mode);
        assert_eq!(
            app.effects(),
            [Effect::ApplySetting(mouse().key, setting)],
            "{name}"
        );
    }
}

#[test]
fn switch_mode_choice_sends_the_setting() {
    let mut app = app_on_buttons(mouse());

    app.click(app.strings().switches_optical);

    let setting = Setting::Switches(SwitchMode::Optical);
    assert_eq!(app.effects(), [Effect::ApplySetting(mouse().key, setting)]);
}

#[test]
fn stored_choice_moves_once_while_a_key_is_held() {
    let mut app = app_with_mouse();

    let gaming = Setting::Surface(SurfaceMode::Gaming);
    app.focus(|msg| *msg == Msg::ApplySetting(mouse().key, gaming));
    app.key(Key::Space);
    for _ in 0..5 {
        app.event(InputEvent::KeyRepeat(Key::Space));
    }

    assert_eq!(app.effects(), [Effect::ApplySetting(mouse().key, gaming)]);
}

#[test]
fn scroll_guard_switch_comes_back_with_its_last_time() {
    let mut app = app_on_buttons(mouse_with_scroll_guard(Some(guard(300))));
    let name = app.strings().scroll_guard;

    app.click(name);
    assert_eq!(app.effects(), set_guard(ScrollGuard::OFF));
    app.worker(Msg::DevicesChanged(vec![mouse_with_scroll_guard(Some(
        ScrollGuard::OFF,
    ))]));
    app.click(name);

    assert_eq!(app.effects(), set_guard(guard(300)));
}

#[test]
fn scroll_guard_without_a_saved_value_is_shown_off() {
    let mut app = app_on_buttons(mouse_with_scroll_guard(None));
    assert_eq!(app.sliders(), Vec::new());

    app.click(app.strings().scroll_guard);

    assert_eq!(app.effects(), set_guard(ScrollGuard::DEFAULT));
    assert_eq!(app.sliders().len(), 1);
}

#[test]
fn scroll_guard_slider_takes_steps_of_10_ms() {
    let mut app = app_on_buttons(mouse_with_scroll_guard(Some(guard(300))));

    app.focus_element(app.sliders()[0]);
    app.key(Key::Right);
    assert_eq!(app.effects(), set_guard(guard(310)));
    app.press_slider(0, 1.0);
    app.release_slider(0, 1.0);
    assert_eq!(app.effects(), set_guard(guard(1000)));
    app.press_slider(0, 0.0);
    app.release_slider(0, 0.0);
    assert_eq!(app.effects(), set_guard(guard(100)));
}

#[test]
fn scroll_guard_field_takes_the_nearest_step_in_the_range() {
    for (typed, sent) in [
        ("456", 460),
        ("454", 450),
        ("0", 100),
        ("104", 100),
        ("9999", 1000),
    ] {
        let mut app = app_on_buttons(mouse_with_scroll_guard(Some(guard(300))));

        app.click_field(0);
        app.type_text(typed);
        app.key(Key::Activate);

        assert_eq!(app.effects(), set_guard(guard(sent)), "{typed}");
    }
}

#[test]
fn scroll_guard_that_failed_shows_the_old_value_again() {
    let mut app = app_on_buttons(mouse_with_scroll_guard(Some(guard(300))));
    app.click(app.strings().scroll_guard);
    assert_eq!(app.sliders(), Vec::new());

    app.worker(Msg::ApplyFailed(DeviceFailure {
        setting: Some(SettingKind::ScrollGuard),
        ..timed_out()
    }));

    assert_eq!(app.sliders().len(), 1);
    assert!(app.shows("300"));
}

#[test]
fn scroll_guard_group_keeps_its_height_when_it_is_switched() {
    for window in WINDOWS {
        for language in Language::ALL {
            let height = |guard| {
                let mut app = app_in(window, &mouse_with_scroll_guard(Some(guard)), false);
                app.worker(Msg::SelectTab(1));
                app.worker(Msg::SetLanguage(language));
                app.page_height()
            };

            assert_eq!(
                height(guard(300)),
                height(ScrollGuard::OFF),
                "{language:?}, {window:?}"
            );
        }
    }
}

#[test]
fn mouse_that_is_away_takes_no_surface_switches_or_scroll_guard() {
    let mut app = TestApp::new(devices_in(SampleState::NotConnected));
    let strings = app.strings();
    assert!(app.shows(strings.surface));
    assert_eq!(app.clickables(strings.surface_gaming), []);

    app.click(strings.buttons);

    assert!(app.shows(strings.not_connected_hint) && app.shows(strings.scroll_guard));
    assert_eq!(app.clickables(strings.switches_optical), []);
    assert_eq!(app.clickables(strings.scroll_guard), []);
    assert_eq!(app.sliders(), Vec::new());
}
