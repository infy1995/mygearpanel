//! What a device page says while its device does not answer. A keyboard or a mouse that
//! sleeps and a headset that is off say it in the head, so nothing below it moves; any other reason
//! stands in one line above the settings.

use super::*;

/// The devices that do not answer often, and by themselves.
const SILENT: [SampleState; 4] = [
    SampleState::NotConnected,
    SampleState::KeyboardAsleep,
    SampleState::HeadsetOff,
    SampleState::HeadsetSimple,
];

/// Starts the app with the devices of `state` in the smallest window.
fn small(state: SampleState, language: Language) -> TestApp {
    let mut app = app_with_wireless_keyboard(state, language);
    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
    app
}

/// Returns the devices of `state`, the first of which does not answer.
fn silent(state: SampleState) -> Vec<DeviceView> {
    let mut devices = devices_in(state);
    devices[0].connection = None;
    devices
}

/// Returns what helps with the device of `state`, and the whole reason why it is silent.
fn said_about(state: SampleState, strings: &Strings) -> (&'static str, &'static str) {
    match state {
        SampleState::NotConnected => (strings.move_mouse, strings.not_connected_hint),
        SampleState::HeadsetOff => (strings.switch_on_headset, strings.headset_silent),
        SampleState::HeadsetSimple => (strings.switch_on_headset, strings.turn_on_headset),
        _ => (strings.press_any_key, strings.keyboard_asleep),
    }
}

/// Returns how many tabs the page has.
fn tab_count(app: &TestApp) -> usize {
    (0..9)
        .take_while(|&tab| app.can_send(&Msg::SelectTab(tab)))
        .count()
}

#[test]
fn whole_reason_of_a_silent_device_opens_by_mouse_and_by_keyboard_on_every_tab() {
    for (state, language) in SILENT
        .into_iter()
        .flat_map(|state| Language::ALL.map(|language| (state, language)))
    {
        let mut app = small(state, language);
        app.worker(Msg::DevicesChanged(silent(state)));
        let (helps, whole) = said_about(state, app.strings());
        for tab in 0..tab_count(&app) {
            app.worker(Msg::SelectTab(tab));
            let place = format!("{state:?}, {language:?}, tab {tab}");
            assert!(says_silent(&app, helps) && !app.shows(whole), "{place}");

            click_help(&mut app, HelpTopic::Away);
            assert_eq!(explanation(&app).as_deref(), Some(whole), "{place}");
            app.key(Key::Escape);
            assert_eq!(explanation(&app), None, "{place}");

            app.focus(|msg| *msg == Msg::ToggleHelp(HelpTopic::Away));
            app.key(Key::Activate);
            assert_eq!(explanation(&app).as_deref(), Some(whole), "{place}");
        }
    }
}

#[test]
fn nothing_below_the_head_moves_when_a_device_falls_silent_and_answers_again() {
    for state in SILENT {
        let silent = silent(state);
        let mut back = silent.clone();
        back[0].connection = Some(back[0].last_connection);
        let mut app = small(state, Language::Polish);
        // Returns where the parts of the page below the head stand, and its groups.
        let places = |app: &TestApp| {
            let page = app.program.root().children().last().expect("a page");
            let options = page.children().last().expect("options");
            let content = options.children().last().expect("what the tab shows");
            let groups = content.children().last().expect("groups");
            let parts = page.children()[1..].iter().chain(content.children());
            let parts = parts.chain(groups.children()).map(Element::rect);
            parts.collect::<Vec<_>>()
        };
        app.worker(Msg::DevicesChanged(silent.clone()));
        for tab in 0..tab_count(&app) {
            app.worker(Msg::SelectTab(tab));
            let before = places(&app);
            app.worker(Msg::DevicesChanged(back.clone()));
            assert_eq!(places(&app), before, "{state:?}, tab {tab}, awake");
            app.worker(Msg::DevicesChanged(silent.clone()));
            assert_eq!(places(&app), before, "{state:?}, tab {tab}, asleep");
        }
    }
}

#[test]
fn open_reason_does_not_come_back_with_the_next_silence() {
    for state in SILENT {
        let mut away = silent(state);
        // A headset that is off keeps the page only beside another device.
        away.push(devices_in(SampleState::Keyboard).remove(0));
        let mut back = away.clone();
        back[0].connection = Some(back[0].last_connection);
        let is_away = Msg::DevicesChanged(away.clone());
        let is_back = Msg::DevicesChanged(back);
        // A headset that is left alone is in use.
        let app_runs = Msg::VendorAppsRunning(vec![VendorApp::TurtleBeachSwarm]);
        for (what, goes, comes) in [
            ("back", is_back, is_away.clone()),
            ("app", app_runs, Msg::VendorAppsRunning(Vec::new())),
        ] {
            let mut app = TestApp::new(away.clone());
            app.click_device(0);
            click_help(&mut app, HelpTopic::Away);
            // A report that changes nothing about it leaves it open.
            app.worker(is_away.clone());
            assert!(explanation(&app).is_some(), "{state:?}, {what}");

            app.worker(goes);
            app.worker(comes);

            let (helps, _) = said_about(state, app.strings());
            assert!(says_silent(&app, helps), "{state:?}, {what}");
            assert_eq!(explanation(&app), None, "{state:?}, {what}");
        }
    }
}

#[test]
fn first_control_is_in_view_below_a_failure_and_a_notice() {
    // Not on Bluetooth: the test canvas makes that notice two lines, which it never takes.
    // The test of the notices in `mygearpanel-win` measures it.
    let states = [
        SampleState::NotConnected,
        SampleState::KeyboardAsleep,
        SampleState::KeyboardAway,
        SampleState::KeyboardOneColor,
        SampleState::HeadsetOff,
    ];
    for (state, language) in states
        .into_iter()
        .flat_map(|state| Language::ALL.map(|language| (state, language)))
    {
        let mut devices = devices_in(state);
        let mut app = small(state, language);
        let tab = Msg::SelectTab(0);
        let tabs = sender(&app, &tab);
        if state == SampleState::KeyboardOneColor {
            devices[0].connection = None;
            app.worker(Msg::DevicesChanged(devices.clone()));
        }
        app.worker(Msg::ApplyFailed(DeviceFailure {
            device: devices[0].key,
            ..timed_out()
        }));

        let place = format!("{state:?}, {language:?}");
        assert!(app.shows(app.strings().dismiss), "{place}");
        assert_eq!(sender(&app, &tab), tabs, "{place}");
        let options = app.program.root().regions().pop().expect("options");
        let content = options.children().last().expect("what the tab shows");
        let groups = content.children().last().expect("groups");
        // The titles have no fill, so the first one is that of the first control.
        let mut canvas = RecordingCanvas::new();
        groups.paint(&mut canvas, app.program.theme(), &Interaction::default());
        let first = canvas.calls().iter().find_map(|call| match call {
            DrawCall::FillRect { rect, .. } => Some(rect.bottom()),
            _ => None,
        });
        let end = first.expect("a control");
        assert!(end <= WINDOW_MIN_SIZE.height, "{place}: ends at {end}");
    }
}

/// Returns the mouse, away.
fn mouse_away() -> DeviceView {
    devices_in(SampleState::NotConnected).remove(0)
}

#[test]
fn mouse_that_is_away_says_so_in_the_head_on_every_tab() {
    let mut app = TestApp::new(vec![mouse_away()]);
    let strings = app.strings();
    for tab in 0..tab_count(&app) {
        app.worker(Msg::SelectTab(tab));
        assert!(says_silent(&app, strings.move_mouse), "{tab}");
        assert!(!app.shows(strings.not_connected_hint), "{tab}");
    }
    let setting = Setting::PollingRate(PollingRate::Hz1000);
    assert!(!app.can_send(&Msg::ApplySetting(mouse().key, setting)));
}

#[test]
fn mouse_without_a_battery_that_is_away_keeps_its_notice() {
    let mut wired = mouse_away();
    wired.capabilities.battery = false;
    wired.battery = None;
    let mut app = TestApp::new(vec![wired]);
    let strings = app.strings();
    for tab in 0..tab_count(&app) {
        app.worker(Msg::SelectTab(tab));
        assert!(app.shows(strings.not_connected_hint), "{tab}");
        assert!(!says_silent(&app, strings.move_mouse), "{tab}");
    }
}

#[test]
fn nothing_moves_when_a_mouse_falls_asleep_and_wakes() {
    let asleep = mouse_away();
    let mut awake = asleep.clone();
    awake.connection = Some(awake.last_connection);
    for window in WINDOWS {
        let mut app = app_in(window, &awake, false);
        let places = |app: &TestApp| {
            let texts = app.painted().calls().to_vec().into_iter();
            let texts = texts.filter_map(|call| match call {
                DrawCall::Text { rect, .. } => Some(rect),
                _ => None,
            });
            // The head, in the first line, and the bar with the devices say it. What the tab
            // "Battery" says instead of the time left takes the same line, as the connection on the
            // tab "Device" does.
            let bar = app.program.theme().metrics.sidebar_width;
            let below = texts.filter(|rect| rect.x > bar && rect.y > 56.0);
            below
                .map(|rect| (rect.y, rect.height))
                .collect::<Vec<(f32, f32)>>()
        };
        for tab in 0..tab_count(&app) {
            app.worker(Msg::SelectTab(tab));
            let before = places(&app);
            assert!(before.len() > 5, "{tab}");
            for view in [&asleep, &awake] {
                app.worker(Msg::DevicesChanged(vec![view.clone()]));
                assert_eq!(places(&app), before, "{window:?}, {tab}");
            }
        }
    }
}

#[test]
fn names_of_sliders_are_muted_while_the_device_is_away() {
    let strings = Language::English.strings();
    let percent = |name: &str| format!("{name} (%)");
    let [mouse, headset] = [
        vec![strings.exact_value.to_owned()],
        vec![
            percent(strings.noise_cancellation_level),
            percent(strings.hearing_boost_level),
        ],
    ];
    for (on, off, names) in [
        (SampleState::Connected, SampleState::NotConnected, mouse),
        (SampleState::Headset, SampleState::HeadsetOff, headset),
    ] {
        let colors = Theme::dark().colors;
        for (state, expected) in [(on, colors.text), (off, colors.text_muted)] {
            let app = TestApp::new(devices_in(state));
            for name in &names {
                let shown = app.painted().calls().iter().find_map(|call| match call {
                    DrawCall::Text { text, style, .. } if text == name => Some(style.color),
                    _ => None,
                });
                assert_eq!(shown, Some(expected), "{state:?}, {name}");
            }
        }
    }
}

#[test]
fn every_sample_state_with_a_failed_change_shows_its_banner() {
    let mut seen = 0;
    for state in SampleState::ALL {
        let mut app = TestApp::new(devices_in(state));
        let mut failed = Vec::new();
        for msg in steps_in(state) {
            if let Msg::ApplyFailed(failure) = &msg {
                failed.push(failure.device);
            }
            app.worker(msg);
        }

        for device in failed {
            app.worker(Msg::OpenDevice(device));
            assert!(app.can_send(&Msg::DismissFailure(device)), "{state:?}");
            seen += 1;
        }
    }
    assert!(seen > 0, "no sample state has a failed change");
}

#[test]
fn note_about_the_buttons_stays_on_every_tab_of_its_mouse_until_it_is_dismissed() {
    for language in Language::ALL {
        let mut devices = devices_in(SampleState::Several);
        let mut app = app_with_wireless_keyboard(SampleState::Several, language);
        let note = app.strings().buttons_left_out;
        let dismiss = Msg::ButtonsLeftOut(mouse().key, false);
        app.worker(Msg::OpenDevice(mouse().key));
        app.worker(Msg::ButtonsLeftOut(mouse().key, true));
        for is_away in [false, true] {
            if is_away {
                devices[0].connection = None;
                app.worker(Msg::DevicesChanged(devices.clone()));
            }
            for tab in 0..tab_count(&app) {
                app.worker(Msg::SelectTab(tab));
                assert!(app.shows(note) && app.can_send(&dismiss), "{tab}");
            }
        }
        app.worker(Msg::OpenDevice(devices[1].key));
        assert!(!app.shows(note));
        app.worker(Msg::OpenDevice(mouse().key));
        app.effects();

        app.focus(|msg| *msg == dismiss);
        app.key(Key::Activate);

        assert!(!app.shows(note));
        assert_eq!(app.effects(), Vec::new());
    }
}
