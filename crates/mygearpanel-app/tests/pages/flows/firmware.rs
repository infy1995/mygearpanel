//! How a device is connected and the version of its firmware: the last group on the tab
//! "Device".

use mygearpanel_app::devices::VendorApp;
use mygearpanel_app::sample::BackupSample;
use mygearpanel_core::Connection;

use super::*;

/// Starts the app on the tab "Device" of `view`, in a window where nothing has to be
/// scrolled.
fn app_with(view: &DeviceView, language: Language) -> TestApp {
    let mut app = app_in(LARGE_WINDOW, view, false);
    app.worker(Msg::SetLanguage(language));
    let last = (0..).take_while(|&tab| app.can_send(&Msg::SelectTab(tab)));
    // A device with this tab alone has no row of tabs.
    if let Some(tab) = last.last() {
        app.worker(Msg::SelectTab(tab));
    }
    app.effects();
    app
}

fn sample(state: SampleState) -> DeviceView {
    devices_in(state).remove(0)
}

/// Returns a headset that tells no version and keeps no settings.
fn keeps_nothing() -> DeviceView {
    DeviceView {
        keeps_settings: false,
        ..sample(SampleState::HeadsetSimple)
    }
}

/// Returns every text on the page with its place and color, in the order of
/// the page.
fn painted_texts(app: &TestApp) -> Vec<(String, Rect, Color)> {
    let canvas = app.painted();
    let texts = canvas.calls().iter().filter_map(|call| match call {
        DrawCall::Text {
            text, rect, style, ..
        } => Some((text.clone(), *rect, style.color)),
        _ => None,
    });
    let bar = Theme::dark().metrics.sidebar_width;
    texts.filter(|(_, rect, _)| rect.x > bar).collect()
}

/// Returns the title of the last group and its other texts, in the order of the
/// page.
fn last_group(app: &TestApp) -> (String, Vec<String>) {
    let strings = app.strings();
    let titles = [
        strings.firmware_and_connection,
        strings.connection_and_settings,
        strings.connection,
    ];
    let texts: Vec<_> = painted_texts(app).into_iter().map(|it| it.0).collect();
    let title = texts
        .iter()
        .position(|text| titles.contains(&text.as_str()));
    let title = title.expect("the group is there");
    (texts[title].clone(), texts[title + 1..].to_vec())
}

fn row(name: &str, value: &str) -> [String; 2] {
    [name.to_owned(), value.to_owned()]
}

#[test]
fn last_group_has_the_connection_and_the_versions_the_device_tells() {
    for language in Language::ALL {
        let strings = language.strings();
        let (cable, radio) = (strings.connection_cable, strings.connection_wireless);
        let keyboard = strings.key_keyboard;
        let receiver = Some((strings.receiver, "7.2.11"));
        for (state, connection, own, receiver) in [
            (
                SampleState::Connected,
                radio,
                (strings.key_mouse, "32.5.29"),
                receiver,
            ),
            (
                SampleState::Headset,
                radio,
                (strings.headset, "4.107.703"),
                Some((strings.receiver, "4.107.703")),
            ),
            (SampleState::Keyboard, cable, (keyboard, "0.32.262"), None),
            (
                SampleState::KeyboardOneColor,
                cable,
                (keyboard, "4.16.8"),
                None,
            ),
            // Below the group with the backup.
            (
                SampleState::KeyboardBackup(BackupSample::Differs),
                radio,
                (keyboard, "1.25"),
                None,
            ),
            (
                SampleState::KeyboardLightBluetooth,
                strings.connection_bluetooth,
                (keyboard, "1.25"),
                None,
            ),
        ] {
            let app = app_with(&sample(state), language);
            let mut rows = row(strings.connection, connection).to_vec();
            // Which samples keep their settings is up to them.
            let kept = match state {
                SampleState::Connected | SampleState::KeyboardOneColor => None,
                SampleState::Headset => Some(strings.values_kept_by_headset),
                _ => Some(strings.values_kept_by_keyboard),
            };
            rows.extend(
                kept.into_iter()
                    .flat_map(|kept| row(strings.settings, kept)),
            );
            for (name, value) in std::iter::once(own).chain(receiver) {
                rows.extend(row(name, value));
            }

            let expected = (strings.firmware_and_connection.to_owned(), rows);
            assert_eq!(last_group(&app), expected, "{state:?}");
        }
    }
}

#[test]
fn device_that_tells_no_version_has_rows_only_if_it_keeps_its_settings() {
    for language in Language::ALL {
        let strings = language.strings();
        let keeps = sample(SampleState::HeadsetSimple);
        let app = app_with(&keeps, language);
        let rows = [
            row(strings.connection, strings.connection_wireless),
            row(strings.settings, strings.values_kept_by_headset),
        ];
        let expected = (strings.connection_and_settings.to_owned(), rows.concat());
        assert_eq!(last_group(&app), expected);

        let app = app_with(&keeps_nothing(), language);
        let value = vec![strings.connection_wireless.to_owned()];
        let expected = (strings.connection.to_owned(), value);
        assert_eq!(last_group(&app), expected);
    }
}

#[test]
fn version_not_read_yet_leaves_no_trace_and_does_not_change_the_title_when_it_comes() {
    let strings = Language::English.strings();
    let title = strings.firmware_and_connection.to_owned();
    let connection = row(strings.connection, strings.connection_wireless);
    let known = mouse();
    let unread = DeviceView {
        firmware: Vec::new(),
        ..mouse()
    };
    let mut app = app_with(&unread, Language::English);

    assert_eq!(last_group(&app), (title.clone(), connection.to_vec()));

    // Of a mouse that told only the version of its receiver.
    let only_receiver = known.firmware[1..].to_vec();
    app.worker(Msg::DevicesChanged(vec![DeviceView {
        firmware: only_receiver,
        ..mouse()
    }]));
    let receiver = row(strings.receiver, "7.2.11");
    let rows = [connection.clone(), receiver.clone()].concat();
    assert_eq!(last_group(&app), (title.clone(), rows));

    app.worker(Msg::DevicesChanged(vec![known]));
    let rows = [connection, row(strings.key_mouse, "32.5.29"), receiver].concat();
    assert_eq!(last_group(&app), (title, rows));
}

#[test]
fn connection_row_says_the_same_as_the_header_also_while_the_device_is_away() {
    for language in Language::ALL {
        let strings = language.strings();
        let keyboard = sample(SampleState::Keyboard);
        let away = |view: DeviceView| DeviceView {
            connection: None,
            ..view
        };
        // Without a battery: the head of another one says what helps, not its connection.
        let mut wired = away(mouse());
        wired.battery = None;
        wired.capabilities.battery = false;
        let icue = Msg::VendorAppsRunning(vec![VendorApp::CorsairIcue]);
        for (view, msg, words) in [
            (wired, None, strings.not_connected),
            (away(keyboard.clone()), None, strings.not_connected),
            (
                DeviceView {
                    restarts: true,
                    ..away(keyboard.clone())
                },
                None,
                strings.restarting,
            ),
            (away(keyboard), Some(icue), strings.in_use),
        ] {
            let mut app = app_with(&view, language);
            if let Some(msg) = msg {
                app.worker(msg);
            }

            let (title, rows) = last_group(&app);

            let texts = app.texts();
            let name = texts.iter().rposition(|text| *text == view.info.name);
            let header = &texts[name.unwrap() + 1];
            assert!(header.starts_with(words), "{header}");
            assert_eq!(title, strings.firmware_and_connection);
            assert_eq!(rows[..2], row(strings.connection, words));
            assert!(rows.contains(&view.firmware[0].version), "{rows:?}");
        }
    }
}

#[test]
fn row_of_the_settings_is_there_only_while_the_keyboard_controls_itself() {
    let silent = DeviceView {
        tells_firmware: false,
        firmware: Vec::new(),
        ..sample(SampleState::Keyboard)
    };
    for language in Language::ALL {
        let strings = language.strings();
        for (view, title, alone) in [
            (
                sample(SampleState::Keyboard),
                strings.firmware_and_connection,
                strings.firmware_and_connection,
            ),
            // Nothing but the connection is left for the title.
            (
                silent.clone(),
                strings.connection_and_settings,
                strings.connection,
            ),
        ] {
            let mut app = app_with(&view, language);
            for (is_controlled, title) in [(false, title), (true, alone), (false, title)] {
                let source = if is_controlled {
                    Source::App
                } else {
                    Source::Device
                };
                let change = ControlChange::Source(source);
                app.worker(Msg::ChangeControl(view.key, change));
                // Control changes which tabs there are; this one is always the last.
                let tabs = (0..).take_while(|&tab| app.can_send(&Msg::SelectTab(tab)));
                if let Some(tab) = tabs.last() {
                    app.worker(Msg::SelectTab(tab));
                }

                let (shown, rows) = last_group(&app);

                let has_row = rows
                    .iter()
                    .any(|text| text == strings.values_kept_by_keyboard);
                assert_eq!(has_row, !is_controlled, "{rows:?}");
                assert_eq!(shown, title, "controlled: {is_controlled}");
            }
        }
    }
}

#[test]
fn versions_are_as_easy_to_read_while_the_device_is_away() {
    let color = |connection| {
        let view = DeviceView {
            connection,
            ..mouse()
        };
        text_color(&app_with(&view, Language::English), "32.5.29")
    };

    assert!(color(None).is_some());
    assert_eq!(color(None), color(Some(Connection::Wireless)));
}

#[test]
fn values_of_the_group_start_in_one_line() {
    for language in Language::ALL {
        // A mouse that would keep its settings, for the row of them.
        let view = DeviceView {
            keeps_settings: true,
            has_memory: false,
            ..mouse()
        };
        let app = app_with(&view, language);
        let strings = app.strings();
        let texts = painted_texts(&app);
        let kept = strings.values_kept_by_keyboard;
        let values = [strings.connection_wireless, kept, "32.5.29", "7.2.11"];
        let starts = texts.iter().filter(|it| values.contains(&it.0.as_str()));
        let starts: Vec<f32> = starts.map(|it| it.1.x).collect();

        assert_eq!(starts.len(), 4);
        assert!(
            starts.iter().all(|&x| (x - starts[0]).abs() < 0.5),
            "{starts:?}"
        );
    }
}

#[test]
fn page_with_the_tab_device_alone_shows_the_group_without_a_row_of_tabs() {
    let keyboard = devices_in(SampleState::Several).remove(1);
    let app = app_with(&keyboard, Language::English);
    let strings = app.strings();

    let expected = [
        "K100 RGB",
        strings.connection_cable,
        strings.firmware_and_connection,
        strings.connection,
        strings.connection_cable,
        strings.key_keyboard,
        "0.32.262",
    ];
    let texts: Vec<_> = painted_texts(&app).into_iter().map(|it| it.0).collect();
    assert_eq!(texts, expected);
}

#[test]
fn connection_alone_stands_under_the_title_in_every_window() {
    for language in Language::ALL {
        let view = keeps_nothing();
        let strings = language.strings();
        for size in [Size::new(880.0, 1400.0), LARGE_WINDOW] {
            let mut app = app_in(size, &view, false);
            app.worker(Msg::SetLanguage(language));
            app.worker(Msg::SelectTab(3));
            let texts = painted_texts(&app);
            let [.., (title, title_rect, _), (value, value_rect, color)] = texts.as_slice() else {
                panic!("{texts:?}");
            };

            assert_eq!(title, strings.connection);
            assert_eq!(value, strings.connection_wireless);
            assert_eq!(*color, Theme::dark().colors.text_muted);
            assert_eq!(value_rect.x, title_rect.x, "{size:?}");
            assert!(value_rect.y >= title_rect.bottom(), "{size:?}");
        }
    }
}
