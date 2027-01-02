//! The start page: when it is shown, and that everything on it belongs to the device it
//! stands at, never to the selected one.

use mygearpanel_app::devices::Shown;
use mygearpanel_core::{Connection, DeviceKind};

use super::head::head_element;
use super::*;

/// Returns `view` as another model with the same name.
fn twin(mut view: DeviceView) -> DeviceView {
    view.info.product_id += 1;
    view.key = DeviceKey::new(view.info.vendor_id, view.info.product_id);
    view
}

/// Returns a mouse, a keyboard and a headset, each with a setting for the page.
fn several() -> Vec<DeviceView> {
    let states = [
        SampleState::Connected,
        SampleState::Keyboard,
        SampleState::Headset,
    ];
    states.map(|state| devices_in(state).remove(0)).into()
}

/// Returns the app with `devices` on the start page, in the largest window, with no work asked
/// for yet.
fn app_on_desk(devices: Vec<DeviceView>) -> TestApp {
    let mut app = TestApp::new(devices);
    app.program.resize(LARGEST_WINDOW, &mut app.canvas);
    app.worker(Msg::WindowVisible(true));
    app.worker(Msg::WindowFocused(true));
    app.worker(Msg::ShowPage(Page::Home));
    app.effects();
    app
}

/// Returns the drawing and what is below it of each device on the page, keyboards first.
fn devices_on(app: &TestApp) -> Vec<&[Element<Msg>]> {
    let page = app.program.root().children().last().expect("a page");
    let desk = page.children()[1].children().last().expect("the devices");
    desk.children()[0].children().chunks(2).collect()
}

/// Returns what is painted in `part` of the page.
fn painted_in(app: &TestApp, part: &Element<Msg>) -> Vec<DrawCall> {
    let mut canvas = RecordingCanvas::new();
    part.paint(&mut canvas, app.program.theme(), &Interaction::default());
    canvas.calls().to_vec()
}

/// Returns the texts below the drawing at `index`.
fn caption(app: &TestApp, index: usize) -> Vec<String> {
    let calls = painted_in(app, &devices_on(app)[index][1]).into_iter();
    let texts = calls.filter_map(|call| match call {
        DrawCall::Text { text, .. } => Some(text),
        _ => None,
    });
    texts.collect()
}

/// Returns what can be used below the drawing at `index`.
fn controls(app: &TestApp, index: usize) -> Vec<WidgetId> {
    devices_on(app)[index][1].clickable_ids()
}

/// Clicks the drawing at `index`.
fn click_drawing(app: &mut TestApp, index: usize) {
    let at = devices_on(app)[index][0].rect().center();
    app.click_at(at);
}

/// Clicks `text` below the drawing at `index`.
fn click_below(app: &mut TestApp, index: usize, text: &str) {
    let calls = painted_in(app, &devices_on(app)[index][1]).into_iter();
    let mut places = calls.filter_map(|call| match call {
        DrawCall::Text {
            text: shown, rect, ..
        } if shown == text => Some(rect.center()),
        _ => None,
    });
    let at = places.next().expect("the text is there");
    app.click_at(at);
}

#[test]
fn mouse_with_one_level_has_as_much_room_for_its_name_as_another_device() {
    let mut mouse = several().remove(0);
    for setting in &mut mouse.settings {
        if let Setting::DpiLevels(levels) = setting {
            *levels = "[1600]".parse().unwrap();
        }
    }
    let mut app = app_on_desk(vec![mouse, several().remove(2)]);
    app.program.resize(WINDOWS[0], &mut app.canvas);

    let widths: Vec<_> = devices_on(&app)
        .iter()
        .map(|it| it[1].rect().width)
        .collect();

    assert!(widths.iter().all(|&width| width >= 216.0), "{widths:?}");
}

#[test]
fn first_list_opens_the_desk_only_with_several_devices() {
    for (count, page) in [(0, Page::Main), (1, Page::Main), (2, Page::Home)] {
        let mut app = TestApp::new(Vec::new());
        app.worker(Msg::SearchingDevices);

        app.worker(Msg::DevicesChanged(several()[..count].to_vec()));

        assert_eq!(app.model().page, page, "{count} devices");
    }
}

#[test]
fn page_chosen_while_the_devices_are_looked_for_stays() {
    for page in [Page::Settings, Page::Home] {
        for count in 1..=3 {
            let mut app = TestApp::new(Vec::new());
            app.worker(Msg::SearchingDevices);
            app.worker(Msg::ShowPage(page));

            app.worker(Msg::DevicesChanged(several()[..count].to_vec()));

            assert_eq!(app.model().page, page, "{count} devices");
        }
    }
}

#[test]
fn devices_that_come_and_go_later_leave_the_page() {
    let devices = several();
    for page in [Page::Main, Page::Home] {
        let mut app = TestApp::new(devices[..1].to_vec());
        app.worker(Msg::ShowPage(page));
        for count in [2, 3, 2, 1] {
            app.worker(Msg::DevicesChanged(devices[..count].to_vec()));

            assert_eq!(app.model().page, page, "{count} devices");
            assert_eq!(app.model().selected_device, 0);
        }
    }
}

#[test]
fn page_of_a_device_that_left_gives_way_to_the_desk_or_to_the_only_one_left() {
    let devices = several();
    let mut app = TestApp::new(devices.clone());
    app.worker(Msg::SelectDevice(1));

    app.worker(Msg::DevicesChanged(vec![
        devices[0].clone(),
        devices[2].clone(),
    ]));

    assert_eq!(app.model().page, Page::Home);

    app.worker(Msg::SelectDevice(1));
    app.worker(Msg::DevicesChanged(devices[..1].to_vec()));

    assert_eq!(app.model().page, Page::Main);
    assert_eq!(app.model().selected_device, 0);
}

#[test]
fn headset_that_is_off_gives_way_to_a_device_and_not_to_the_desk() {
    let headset = devices_in(SampleState::HeadsetOff).remove(0);
    let mut app = TestApp::new(vec![headset.clone()]);

    let mut devices = several();
    devices[2] = headset;
    app.worker(Msg::DevicesChanged(devices));

    assert_eq!(app.model().page, Page::Main);
    assert_eq!(app.model().selected_device, 0);
}

#[test]
fn desk_leads_the_bar_with_and_without_devices() {
    for devices in [Vec::new(), several()] {
        let count = devices.len();
        let mut app = TestApp::new(devices);
        go_to_settings(&mut app);
        let list = app.program.root().regions()[0].children();
        assert_eq!(list.len(), count + 1);
        let at = list[0].rect().center();

        app.click_at(at);

        assert_eq!(app.model().page, Page::Home);
        assert!(
            app.painted()
                .calls()
                .iter()
                .any(|call| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::HOME))
        );
    }
}

#[test]
fn second_of_two_equal_mice_opens_and_changes_itself() {
    let mut app = app_on_desk(vec![mouse(), twin(mouse())]);
    let second = app.model().device_views[1].key;
    assert_eq!(app.model().selected_device, 0);

    click_below(&mut app, 1, "400");

    let asked = Setting::DpiLevels("[400] 800 1600 3200".parse().unwrap());
    assert_eq!(app.effects(), [Effect::ApplySetting(second, asked)]);
    assert_eq!(app.model().page, Page::Home);

    click_drawing(&mut app, 1);

    assert_eq!(app.model().page, Page::Main);
    assert_eq!(app.model().selected_device, 1);
}

#[test]
fn equal_names_have_the_numbers_of_the_bar() {
    let mut app = app_on_desk(vec![mouse(), twin(mouse())]);

    let names = [0, 1].map(|index| caption(&app, index)[0].clone());
    assert_eq!(
        names,
        [1, 2].map(|number| format!("Superlight 2 ({number})"))
    );

    let at = devices_on(&app)[1][0].rect().center();
    app.event(InputEvent::PointerMoved(at));
    app.program.open_hint(&mut app.canvas);
    let hint = app.program.root().open_popup().expect("a hint");
    let texts = painted_in(&app, hint)
        .into_iter()
        .filter_map(|call| match call {
            DrawCall::Text { text, .. } => Some(text),
            _ => None,
        });
    assert_eq!(texts.collect::<Vec<_>>(), ["Open PRO X SUPERLIGHT 2 (2)"]);
}

#[test]
fn every_control_changes_the_device_it_stands_at() {
    let mut app = app_on_desk(several());
    let [mouse, keyboard, headset] = [0, 1, 2].map(|index| app.model().device_views[index].key);
    // The keyboard is first, and its brightness is a slider.
    let device_of = |app: &mut TestApp| match app.effects()[..] {
        [Effect::ApplySetting(device, setting)] => (device, setting.kind()),
        ref other => panic!("{other:?}"),
    };

    let slider = controls(&app, 0)[0];
    app.focus_element(slider);
    app.key(Key::Left);
    assert_eq!(device_of(&mut app), (keyboard, SettingKind::Brightness));

    click_below(&mut app, 1, "400");
    assert_eq!(device_of(&mut app).0, mouse);

    let name = app.strings().noise_cancellation;
    click_below(&mut app, 2, name);
    let noise_cancellation = HeadsetSetting::NoiseCancellation(false).kind();
    assert_eq!(
        device_of(&mut app),
        (headset, SettingKind::Headset(noise_cancellation))
    );
}

#[test]
fn headset_has_noise_cancellation_or_else_the_volume_limiter_or_nothing() {
    let strings = Language::English.strings();
    let with = |settings: &[HeadsetSetting]| {
        let mut headset = several().remove(2);
        headset.settings = settings.iter().copied().map(Setting::Headset).collect();
        let app = app_on_desk(vec![headset]);
        caption(&app, 0).split_off(2)
    };
    let noise_cancellation = HeadsetSetting::NoiseCancellation(true);
    let limiter = HeadsetSetting::VolumeLimiter(true);

    assert_eq!(
        with(&[limiter, noise_cancellation]),
        [strings.noise_cancellation]
    );
    assert_eq!(with(&[limiter]), [strings.volume_limiter]);
    assert_eq!(with(&[]), Vec::<String>::new());
}

#[test]
fn device_that_cannot_be_changed_keeps_its_value_and_still_opens() {
    let away = |mut view: DeviceView| {
        view.connection = None;
        view
    };
    let fixed = |mut view: DeviceView| {
        view.connection = Some(Connection::Bluetooth);
        view.takes_settings = false;
        view
    };
    for change in [away, fixed] {
        let on = app_on_desk(several());
        let mut app = app_on_desk(several().into_iter().map(change).collect());
        for index in 0..3 {
            assert_eq!(controls(&app, index), [], "{index}");
            assert!(!controls(&on, index).is_empty(), "{index}");
            let values = |app: &TestApp| caption(app, index).split_off(2);
            assert_eq!(values(&app), values(&on), "{index}");
        }

        click_drawing(&mut app, 2);

        assert_eq!(app.model().page, Page::Main);
        assert_eq!(app.model().selected_device, 2);
    }
}

#[test]
fn device_with_a_failure_stays_on_and_says_so() {
    let mut app = app_on_desk(several());
    let drawn = painted_in(&app, &devices_on(&app)[1][0]);
    let usable = controls(&app, 1).len();
    let failed = DeviceFailure {
        device: mouse().key,
        ..timed_out()
    };
    app.worker(Msg::ApplyFailed(failed));

    assert_eq!(painted_in(&app, &devices_on(&app)[1][0]), drawn);
    assert_eq!(controls(&app, 1).len(), usable);
    let texts = caption(&app, 1);
    assert_eq!(texts[1], app.strings().bar_error);
    // What failed is said on its page.
    assert!(!app.can_send(&Msg::DismissFailure(mouse().key)));

    click_drawing(&mut app, 1);

    assert!(app.can_send(&Msg::DismissFailure(mouse().key)));
}

#[test]
fn state_of_every_device_is_the_one_of_the_bar() {
    let state = SampleState::Bar(BarSample::AllStates);
    let mut app = app_on_desk(devices_in(state));
    for step in steps_in(state) {
        app.worker(step);
    }
    let views = app.model().device_views.iter().enumerate();
    let of_kind = |kind| {
        let views = views.clone();
        views.filter(move |(_, view)| view.info.kind == kind)
    };
    let shown = of_kind(DeviceKind::Keyboard)
        .chain(of_kind(DeviceKind::Mouse))
        .chain(of_kind(DeviceKind::Headset));
    // The words and the signs in their order, with their colors.
    let marks = |part| {
        let marks = painted_in(&app, part)
            .into_iter()
            .filter_map(|call| match call {
                DrawCall::Text { text, style, .. } => Some((text, style.color)),
                DrawCall::Icon { glyph, color, .. } => Some((format!("{glyph:?}"), color)),
                _ => None,
            });
        marks.collect::<Vec<_>>()
    };
    let bar = app.program.root().regions()[0];
    for (place, (index, view)) in shown.enumerate() {
        let in_bar = marks(&bar.children()[index + 1]);
        let line = marks(&devices_on(&app)[place][1].children()[0]);

        // The name alone is brighter here. In the bar its number can be a text of its own.
        let state = &line[1..];
        assert!(in_bar.ends_with(state), "{}: {line:?}", view.info.name);
        let name: Vec<_> = in_bar[..in_bar.len() - state.len()]
            .iter()
            .map(|(text, _)| text.as_str())
            .collect();
        assert_eq!(name.join(" "), line[0].0);
    }
}

#[test]
fn nothing_is_in_view_on_the_desk() {
    let light = devices_in(SampleState::KeyboardLight);
    let controlled = devices_in(SampleState::KeyboardControlled);
    for devices in [several(), controlled, light] {
        let app = app_on_desk(devices);
        let model = app.model();

        assert_eq!(app::shown(model), Shown::Window);
        assert_eq!(app::oled_in_view(model), None);
        assert_eq!(app::battery_in_view(model), None);
        assert_eq!(app::lights_in_view(model), None);
        assert_eq!(app::stored_light_in_view(model), None);
        assert_eq!(app::key_pairs_in_view(model), None);
        assert_eq!(app::stored_keys_in_view(model), None);
    }
}

#[test]
fn badge_opens_its_device_from_the_desk() {
    for index in [0, 2] {
        let mut app = app_on_desk(several());
        let key = app.model().device_views[index].key;

        app.worker(Msg::OpenDevice(key));

        assert_eq!(app.effects(), [Effect::ShowWindow]);
        assert_eq!(app.model().page, Page::Main);
        assert_eq!(app.model().selected_device, index);
    }
}

#[test]
fn undo_on_the_desk_names_the_device_and_goes_with_the_page() {
    let mut app = app_on_desk(several());
    let undo = Msg::UndoSetting(app.model().device_views[0].key);
    assert!(!app.can_send(&undo));
    click_below(&mut app, 1, "400");
    app.effects();

    let button = sender(&app, &undo);
    assert!(head_element(&app).rect().contains(button.center()));
    app.event(InputEvent::PointerMoved(button.center()));
    app.program.open_hint(&mut app.canvas);
    let hint = app.program.root().open_popup().expect("a hint");
    let texts = painted_in(&app, hint)
        .into_iter()
        .filter_map(|call| match call {
            DrawCall::Text { text, .. } => Some(text),
            _ => None,
        });
    let texts: Vec<_> = texts.collect();
    assert_eq!(texts[0], "PRO X SUPERLIGHT 2");
    assert!(texts[1].starts_with("Back to: "), "{texts:?}");

    // The selected device: its index does not change.
    click_drawing(&mut app, 1);

    assert_eq!(app.model().page, Page::Main);
    assert!(!app.can_send(&undo));
}

#[test]
fn undo_on_the_desk_gives_the_old_value_back() {
    let mut app = app_on_desk(several());
    click_below(&mut app, 2, Language::English.strings().noise_cancellation);
    app.effects();

    app.click_undo();

    let headset = app.model().device_views[2].key;
    let old = Setting::Headset(HeadsetSetting::NoiseCancellation(true));
    assert_eq!(app.effects(), [Effect::ApplySetting(headset, old)]);
    assert!(!app.shows_undo());
}

#[test]
fn escape_in_the_settings_goes_back_to_the_page_they_were_opened_from() {
    for page in [Page::Home, Page::Main] {
        let mut app = app_on_desk(several());
        app.worker(Msg::ShowPage(page));
        go_to_settings(&mut app);
        // Their item in the bar can be clicked again.
        go_to_settings(&mut app);

        app.key(Key::Escape);

        assert_eq!(app.model().page, page);
    }
}

#[test]
fn escape_in_the_settings_opened_from_a_device_that_left_shows_the_desk() {
    let devices = several();
    let mut app = app_on_desk(devices.clone());
    app.worker(Msg::SelectDevice(0));
    go_to_settings(&mut app);

    app.worker(Msg::DevicesChanged(devices[1..].to_vec()));
    assert_eq!(app.model().page, Page::Settings);
    app.key(Key::Escape);

    assert_eq!(app.model().page, Page::Home);
}

#[test]
fn title_of_the_desk_stands_where_the_name_of_a_device_does() {
    let mut app = app_on_desk(several());
    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
    let title_at = |app: &TestApp| {
        let calls = painted_in(app, head_element(app)).into_iter();
        let mut places = calls.filter_map(|call| match call {
            DrawCall::Text { rect, .. } => Some(rect.x),
            _ => None,
        });
        places.next().expect("a title")
    };
    let on_desk = title_at(&app);

    app.worker(Msg::SelectDevice(1));

    assert_eq!(on_desk, title_at(&app));

    let mut empty = app_on_desk(Vec::new());
    empty
        .program
        .resize(Size::new(2560.0, 1360.0), &mut empty.canvas);
    assert_eq!(on_desk, title_at(&empty), "the page without devices");
}

#[test]
fn desk_shows_keyboards_then_mice_then_headsets_each_as_in_the_bar() {
    let [mouse, keyboard, headset] = several().try_into().expect("three");
    let mut app = app_on_desk(vec![
        headset.clone(),
        mouse.clone(),
        keyboard.clone(),
        twin(mouse),
        twin(keyboard),
    ]);

    let in_bar = [0, 1, 2, 3, 4].map(|place| {
        app.worker(Msg::ShowPage(Page::Home));
        click_drawing(&mut app, place);
        app.model().selected_device
    });

    assert_eq!(in_bar, [2, 4, 1, 3, 0]);
}

#[test]
fn undo_on_the_desk_outlives_another_device_that_leaves() {
    let devices = several();
    let mut app = app_on_desk(devices.clone());
    click_below(&mut app, 2, Language::English.strings().noise_cancellation);
    assert_eq!(app.model().selected_device, 0);
    let changed = app.model().device_views.clone();

    app.worker(Msg::DevicesChanged(changed[1..].to_vec()));

    assert!(app.shows_undo());

    app.worker(Msg::DevicesChanged(changed[1..2].to_vec()));
    app.worker(Msg::DevicesChanged(changed));

    assert!(!app.shows_undo());
}

#[test]
fn tab_goes_from_a_drawing_to_its_control_and_on() {
    let mut app = app_on_desk(several());
    let drawing = |app: &TestApp, index: usize| {
        let ids = devices_on(app)[index][0].clickable_ids();
        assert_eq!(ids.len(), 1, "{index}");
        ids[0]
    };
    for index in 0..3 {
        let first = drawing(&app, index);
        app.focus_element(first);

        app.key(Key::Tab);

        let control = controls(&app, index)[0];
        assert!(app.has_focus(control), "{index}");
    }
    let last = *controls(&app, 1).last().expect("presets");
    app.focus_element(last);

    app.key(Key::Tab);

    let next = drawing(&app, 2);
    assert!(app.has_focus(next));
}

#[test]
fn keyboard_with_an_unknown_layout_has_a_glyph_and_opens() {
    let mut devices = several();
    devices[1].layout = None;
    let mut app = app_on_desk(devices);

    let calls = painted_in(&app, &devices_on(&app)[0][0]).into_iter();
    let mut sizes = calls.filter_map(|call| match call {
        DrawCall::Icon { glyph, size, .. } if glyph == Glyph::KEYBOARD => Some(size),
        _ => None,
    });

    let usual = app.program.theme().metrics.icon_size;
    let size = sizes.next().expect("a glyph");
    assert!(size > 2.0 * usual, "{size}");
    click_drawing(&mut app, 0);
    assert_eq!(app.model().selected_device, 1);
}

#[test]
fn smaller_window_keeps_a_control_that_is_being_used() {
    let mut app = app_on_desk(several());
    let slider = controls(&app, 0)[0];
    app.focus_element(slider);

    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);

    let slider = controls(&app, 0)[0];
    assert!(app.has_focus(slider));
}

/// Returns where `text` is painted in the window.
fn place_of(app: &TestApp, text: &str) -> Option<Rect> {
    let calls = painted_in(app, app.program.root()).into_iter();
    let mut places = calls.filter_map(|call| match call {
        DrawCall::Text {
            text: shown, rect, ..
        } if shown == text => Some(rect),
        _ => None,
    });
    places.next()
}

/// Returns the paths that are painted in the window: the plug, on a page without a device.
fn paths(app: &TestApp) -> Vec<DrawCall> {
    let calls = painted_in(app, app.program.root()).into_iter();
    let paths = calls.filter(|call| matches!(call, DrawCall::Path { .. }));
    paths.collect()
}

#[test]
fn search_that_finds_nothing_says_to_connect_one_and_moves_nothing() {
    for (page, size) in [
        (Page::Main, LARGEST_WINDOW),
        (Page::Home, app::WINDOW_MIN_SIZE),
    ] {
        let mut app = TestApp::new(Vec::new());
        app.program.resize(size, &mut app.canvas);
        app.worker(Msg::ShowPage(page));
        let strings = app.strings();
        app.worker(Msg::SearchingDevices);
        let searching = place_of(&app, strings.searching_devices).expect("the search");
        let plug = paths(&app);
        for missing in [strings.connect_device, strings.supported_devices] {
            assert_eq!(place_of(&app, missing), None);
        }

        app.worker(Msg::DevicesChanged(Vec::new()));

        let title = place_of(&app, strings.connect_device).expect("what to do");
        assert_eq!(paths(&app), plug);
        assert_eq!(plug.len(), 1);
        assert_eq!(title.y, searching.y);
        assert!(title.y > size.height / 3.0, "{title:?}");
        assert!((title.center().x - searching.center().x).abs() < 1.0);
        let hint = place_of(&app, strings.no_devices_hint).expect("the hint");
        assert!((hint.center().x - title.center().x).abs() < 1.0);
        assert_eq!(place_of(&app, strings.searching_devices), None);
        assert!(place_of(&app, strings.supported_devices).is_some());
    }
}

#[test]
fn undo_on_the_desk_outlives_the_profile_of_another_device() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let (key, mouse) = (keyboard.key, several().remove(0));
    let mut app = app_on_desk(vec![keyboard, mouse]);
    app.worker(Msg::ChangeControl(key, ControlChange::Source(Source::App)));
    app.worker(Msg::Profile(key, ProfileMsg::Add));
    click_below(&mut app, 1, "400");
    assert!(app.shows_undo());

    app.worker(Msg::Profile(key, ProfileMsg::Next));

    assert!(app.shows_undo());
}

#[test]
fn desk_warns_of_the_programs_that_may_overwrite_what_it_changes() {
    let strings = Language::English.strings();
    let mut devices = several();
    let mut keyboard = twin(devices[1].clone());
    keyboard.info.vendor_id = 0x1038;
    devices.push(keyboard);
    let mut app = app_on_desk(devices);

    app.worker(Msg::VendorAppsRunning(vec![
        VendorApp::CorsairIcue,
        VendorApp::LogitechGHub,
        VendorApp::SteelSeriesGg,
        VendorApp::TurtleBeachSwarm,
    ]));

    assert!(app.shows(strings.g_hub_running));
    assert!(app.shows(strings.steelseries_gg_running));
    // Their devices are left alone: the state of the device says so.
    assert!(!app.shows(strings.icue_running));
    assert!(!app.shows(strings.turtle_beach_swarm_running));
}

/// Returns the page with all devices with the sample mouse and `keyboards`, while SteelSeries
/// GG runs.
fn desk_with_gg(keyboards: Vec<DeviceView>) -> TestApp {
    let mut devices = vec![several().remove(0)];
    devices.extend(keyboards);
    let mut app = app_on_desk(devices);
    app.worker(Msg::VendorAppsRunning(vec![VendorApp::SteelSeriesGg]));
    app
}

#[test]
fn desk_says_that_a_keyboard_waits_for_its_vendor_app() {
    let keyboard = apex_pro_controlled();
    let strings = Language::English.strings();
    let held = (strings.held_back)("SteelSeries GG");

    let mut app = desk_with_gg(vec![keyboard.clone()]);

    assert!(app.shows(&held), "{:?}", app.texts());
    assert!(!app.shows(strings.steelseries_gg_running));
    assert!(!app.shows(strings.control_from_app));

    let memory = ControlChange::Source(Source::Device);
    app.worker(Msg::ChangeControl(keyboard.key, memory));

    assert!(!app.shows(&held));
    assert!(app.shows(strings.steelseries_gg_running));
}

#[test]
fn desk_warns_when_only_one_of_two_keyboards_waits() {
    let keyboard = apex_pro_controlled();
    let mut other = twin(keyboard.clone());
    other.control = None;

    let app = desk_with_gg(vec![keyboard, other]);

    let strings = app.strings();
    assert!(app.shows(strings.steelseries_gg_running));
    assert!(!app.shows(&(strings.held_back)("SteelSeries GG")));
}
