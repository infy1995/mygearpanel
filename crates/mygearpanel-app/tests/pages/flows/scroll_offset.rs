//! How far the page is scrolled: another tab or device opens at its top, and everything
//! else leaves the page where the user scrolled it.

use super::*;

/// Starts the app with the devices of `state` in the smallest window.
fn small(state: SampleState) -> TestApp {
    let mut app = app_with_wireless_keyboard(state, Language::Polish);
    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
    app
}

/// Starts the app with many mice in a window so low that their pages scroll.
fn low_app_with_many_mice() -> TestApp {
    let mut app = app_with_many_mice();
    let low = Size::new(WINDOW_MIN_SIZE.width, 420.0);
    app.program.resize(low, &mut app.canvas);
    app
}

/// Returns how far the bar and the page are scrolled.
fn scrolls(app: &TestApp) -> [f32; 2] {
    let scrolls = app.program.scrolls().try_into();
    scrolls.expect("the bar and the page")
}

/// Turns the wheel over the page.
fn wheel(app: &mut TestApp, notches: f32) {
    let page = app.program.root().regions()[1];
    let middle = page.scroll_view().expect("it is a region").center();
    app.event(InputEvent::PointerMoved(middle));
    app.event(InputEvent::Wheel { notches });
}

/// Scrolls the page a little, so that its tabs stay in view with their rings.
fn scroll_a_little(app: &mut TestApp) {
    wheel(app, -0.25);
    assert!(scrolls(app)[1] > 0.0);
}

/// Tells whether an element that sends a message `matches` has the keyboard focus.
fn has_focus(app: &TestApp, matches: impl Fn(&Msg) -> bool) -> bool {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    ids.any(|id| root.message(id).is_some_and(&matches) && app.has_focus(id))
}

#[test]
fn another_device_opens_at_its_top_and_the_bar_stays() {
    let mut app = low_app_with_many_mice();
    app.click_device(3);
    app.event(InputEvent::PointerMoved(Point::new(40.0, 200.0)));
    app.event(InputEvent::Wheel { notches: -1.0 });
    wheel(&mut app, -100.0);
    let [bar, page] = scrolls(&app);
    assert!(bar > 0.0 && page > 0.0, "{bar} {page}");

    app.click_device(3);
    assert_eq!(scrolls(&app), [bar, page], "it is open already");
    app.click_device(4);

    assert_eq!(scrolls(&app), [bar, 0.0]);
}

#[test]
fn another_tab_opened_by_keyboard_begins_at_its_top_and_keeps_the_focus() {
    let mut app = small(SampleState::KeyboardControlled);
    let tabs = [Msg::SelectTab(1), Msg::SelectTab(0)];
    for tab in tabs {
        app.focus(|msg| *msg == tab);
        scroll_a_little(&mut app);

        app.key(Key::Activate);

        assert_eq!(scrolls(&app)[1], 0.0, "{tab:?}");
        assert!(has_focus(&app, |msg| *msg == tab), "{tab:?}");
    }

    // From there the focus scrolls the page as before.
    let last = *app.program.root().clickable_ids().last().unwrap();
    app.focus_element(last);
    assert!(scrolls(&app)[1] > 0.0);
}

#[test]
fn choice_on_the_page_keeps_the_offset_and_the_focus() {
    let mut app = small(SampleState::KeyboardEffect);
    let is_spiral = |msg: &Msg| {
        matches!(
            msg,
            Msg::ChangeControl(_, ControlChange::Effect(effect)) if effect.kind == EffectKind::Spiral
        )
    };
    app.focus(is_spiral);
    let before = scrolls(&app);
    assert!(before[1] > 0.0);

    app.key(Key::Activate);

    assert_eq!(app.effects().len(), 1, "the lights change");
    assert_eq!(scrolls(&app), before);
    assert!(has_focus(&app, is_spiral));
}

#[test]
fn settings_and_back_opens_each_at_its_top() {
    let mut app = small(SampleState::KeyboardControlled);
    wheel(&mut app, -100.0);
    assert!(scrolls(&app)[1] > 0.0);

    app.worker(Msg::ShowPage(Page::Settings));
    assert_eq!(scrolls(&app)[1], 0.0);
    wheel(&mut app, -100.0);
    let settings = scrolls(&app)[1];
    assert!(settings > 0.0);
    // What happens to a device does not concern Settings.
    app.worker(Msg::DevicesChanged(vec![mouse()]));
    assert_eq!(scrolls(&app)[1], settings);
    app.key(Key::Escape);

    assert_eq!(scrolls(&app)[1], 0.0);
}

#[test]
fn resized_window_keeps_the_offset() {
    let mut app = small(SampleState::KeyboardControlled);
    wheel(&mut app, -1.0);
    let before = scrolls(&app);
    assert!(before[1] > 0.0);

    for size in [Size::new(1100.0, 560.0), WINDOW_MIN_SIZE] {
        app.program.resize(size, &mut app.canvas);

        assert_eq!(scrolls(&app), before, "{size:?}");
    }
}

#[test]
fn tab_that_appears_before_the_open_one_keeps_the_offset() {
    let keyboard = |control| {
        let mut devices = devices_in(SampleState::KeyboardControlled);
        devices[0].control = Some(control);
        // With a drawing it has the tab "Keys" for the test alone.
        devices[0].layout = None;
        devices
    };
    let mut app = TestApp::new(keyboard(LIGHTS_ALONE));
    // So low that the tab "Device" does not fit.
    let low = Size::new(WINDOW_MIN_SIZE.width, 360.0);
    app.program.resize(low, &mut app.canvas);
    app.click(app.strings().device);
    let tab = app.model().selected_tab;
    wheel(&mut app, -1.0);
    let before = scrolls(&app);
    assert!(before[1] > 0.0);

    app.worker(Msg::DevicesChanged(keyboard(EVERYTHING)));

    assert!(app.model().selected_tab > tab, "a tab came before it");
    assert_eq!(scrolls(&app), before);
}

#[test]
fn page_of_another_device_begins_at_its_top_when_the_open_one_goes_away() {
    let mut app = low_app_with_many_mice();
    app.click_device(3);
    wheel(&mut app, -100.0);
    assert!(scrolls(&app)[1] > 0.0);

    let mut left = many_mice();
    left.remove(3);
    app.worker(Msg::DevicesChanged(left));

    assert_eq!(scrolls(&app)[1], 0.0);
    wheel(&mut app, -100.0);
    assert!(scrolls(&app)[1] > 0.0, "it could be scrolled too");
}

#[test]
fn keys_picked_for_their_colors_keep_the_offset() {
    for state in [
        SampleState::KeyboardControlled,
        SampleState::KeyboardLightKeys,
    ] {
        let mut app = small(state);
        wheel(&mut app, -2.0);
        let before = scrolls(&app);
        assert!(before[1] > 0.0, "{state:?}");

        for key in ["Q", "E", "Tab"] {
            app.click(key);
            assert_eq!(scrolls(&app), before, "{state:?}, {key}");
        }
    }
}
