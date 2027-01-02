//! Who controls a keyboard: the note about it until the user chose, and what counts as a choice.

use mygearpanel_core::Connection;
use mygearpanel_ui::tell::NodeId;

use super::*;

/// Returns the sample keyboard whose keys and lights can be controlled.
fn k100() -> DeviceView {
    devices_in(SampleState::Keyboard).remove(0)
}

fn app_with(device: &DeviceView) -> TestApp {
    let mut app = TestApp::new(vec![device.clone()]);
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    app.effects();
    app
}

/// Returns whether the page shows the note, of either kind.
fn has_note(app: &TestApp) -> bool {
    let strings = app.strings();
    app.shows(strings.first_control) || app.shows(strings.first_control_lights)
}

fn chosen(app: &TestApp, device: &DeviceView) -> Source {
    app.model().preferences.control_source(device.key)
}

fn blue_for(device: &DeviceView) -> Msg {
    let blue = RgbColor::new(0, 0, 0xFE);
    Msg::ChangeControl(device.key, ControlChange::Color(blue))
}

#[test]
fn note_is_shown_on_every_tab_until_chosen() {
    for (device, tabs) in [(k100(), 3), (apex_pro_controlled(), 4)] {
        let mut app = app_with(&device);
        let strings = app.strings();
        let text = if device.control.unwrap().keys {
            strings.first_control
        } else {
            strings.first_control_lights
        };
        for tab in 0..tabs {
            app.worker(Msg::SelectTab(tab));
            assert!(app.shows(text), "{tab}");
        }
        assert_eq!(chosen(&app, &device), Source::Unchosen);

        app.click(strings.keep_control);

        for tab in 0..tabs {
            app.worker(Msg::SelectTab(tab));
            assert!(!has_note(&app), "{tab}");
        }
    }
}

#[test]
fn its_links_store_either_choice() {
    let device = k100();
    for source in [Source::Device, Source::App] {
        let mut app = app_with(&device);
        let strings = app.strings();

        app.click(if source == Source::Device {
            strings.use_keyboard_memory
        } else {
            strings.keep_control
        });

        let config = app.model().preferences.control_config(device.key);
        assert_eq!(config.source, source);
        let effects = app.effects();
        assert_eq!(effects, [Effect::UpdateControl(device.key, config)]);
        assert!(!has_note(&app));
    }
}

#[test]
fn own_change_of_a_color_answers_the_note() {
    let device = k100();
    let mut app = app_with(&device);

    app.worker(blue_for(&device));

    assert_eq!(chosen(&app, &device), Source::App);
    assert!(has_note(&app), "nothing moves under the pointer");
    app.worker(Msg::SelectTab(0));
    assert!(has_note(&app), "the same tab");
    app.worker(Msg::SelectTab(1));
    assert!(!has_note(&app));
}

#[test]
fn links_of_an_answered_note_still_work() {
    let device = k100();
    for source in [Source::Device, Source::App] {
        let mut app = app_with(&device);
        app.worker(blue_for(&device));

        let strings = app.strings();
        app.click(if source == Source::Device {
            strings.use_keyboard_memory
        } else {
            strings.keep_control
        });

        assert_eq!(chosen(&app, &device), source);
        assert!(!has_note(&app));
    }
}

#[test]
fn new_profile_answers_the_note() {
    let device = k100();
    let mut app = app_with(&device);

    app.worker(Msg::Profile(device.key, ProfileMsg::Add));

    assert_eq!(chosen(&app, &device), Source::App);
}

#[test]
fn key_for_the_next_profile_does_not_answer_it() {
    let key = k100().key;
    let mut preferences = Preferences::default();
    let mut profiles = preferences.control_profiles(key);
    profiles.add();
    preferences.set_control_profiles(key, profiles);
    let mut model = Model::new(Page::Main, Language::English, Vec::new(), preferences);
    app::update(&mut model, Msg::DevicesChanged(vec![k100()]));

    let effect = app::update(&mut model, Msg::Profile(key, ProfileMsg::Next));

    let config = model.preferences.control_config(key);
    assert_eq!(config.source, Source::Unchosen);
    assert_eq!(effect, Effect::SwitchProfile(key, config));
}

#[test]
fn note_is_not_shown_for_a_mouse_a_headset_or_a_keyboard_that_stores_all() {
    for sample in [
        SampleState::Connected,
        SampleState::Headset,
        SampleState::HeadsetSimple,
        SampleState::KeyboardWireless,
    ] {
        let app = app_with(&devices_in(sample).remove(0));
        assert!(!has_note(&app), "{sample:?}");
    }
}

#[test]
fn note_waits_while_the_keyboard_is_away() {
    let mut device = k100();
    let mut app = app_with(&device);

    for is_there in [false, true] {
        device.connection = is_there.then_some(Connection::Wired);
        device.is_controlled = is_there;
        app.worker(Msg::DevicesChanged(vec![device.clone()]));
        assert_eq!(has_note(&app), is_there);
    }
}

/// The start of the control may fail, and then a message says so.
#[test]
fn note_waits_until_the_control_started() {
    let mut device = k100();
    device.is_controlled = false;

    let app = app_with(&device);

    assert!(!has_note(&app));
}

#[test]
fn held_back_keyboard_has_no_note_and_shows_its_memory() {
    let mut device = apex_pro_controlled();
    device.is_controlled = false;
    let mut app = app_with(&device);

    app.worker(Msg::VendorAppsRunning(vec![VendorApp::SteelSeriesGg]));

    assert!(!has_note(&app));
    let said = app.strings().keyboard_in_control;
    assert!(app.shows(said), "{:?}", app.texts());
}

#[test]
fn step_back_goes_when_the_source_changes() {
    let device = k100();
    let mut app = app_with(&device);
    app.worker(blue_for(&device));
    assert!(app.model().selection.can_undo());

    let memory = ControlChange::Source(Source::Device);
    app.worker(Msg::ChangeControl(device.key, memory));

    assert!(!app.model().selection.can_undo());
}

/// Returns what the place of the note says by itself, and how.
fn told(app: &TestApp) -> (NodeId, Tone, String) {
    let strings = app.strings();
    let page = app.program.describe();
    let mut news = page
        .nodes
        .into_iter()
        .filter_map(|node| Some((node.id, node.news?)));
    let found = news.find(|(_, news)| {
        news.text == strings.first_control || news.text.starts_with(strings.settings_source)
    });
    let (id, news) = found.expect("the place of the note");
    (id, news.tone, news.text)
}

/// The same place on every tab is told once; what follows the note there is told politely.
#[test]
fn note_is_told_once_and_its_answer_tells_the_source() {
    let device = k100();
    let mut app = app_with(&device);
    let strings = app.strings();
    let note = told(&app);
    assert_eq!(note.1, Tone::Polite);
    for tab in 1..3 {
        app.worker(Msg::SelectTab(tab));
        assert_eq!(told(&app), note, "{tab}");
    }

    app.click(strings.use_keyboard_memory);

    let answer = "Settings source: Keyboard memory".to_owned();
    assert_eq!(told(&app), (note.0, Tone::Over, answer));
}

#[test]
fn link_of_the_note_leaves_the_focus_to_what_follows() {
    let device = k100();
    for source in [Source::Device, Source::App] {
        let mut app = app_with(&device);
        let msg = Msg::ChangeControl(device.key, ControlChange::Source(source));
        app.focus(|it| *it == msg);

        app.key(Key::Activate);

        assert!(!has_note(&app));
        assert!(app.program.describe().focus.is_some(), "{source:?}");
    }
}

/// So the keyboard has that light too once it is controlled.
#[test]
fn light_picked_while_held_back_counts_for_the_control() {
    let device = apex_pro_controlled();
    let red = RgbColor::new(0xFF, 0, 0);
    for (light, source) in [
        (Lighting::Static(red), Source::Unchosen),
        (Lighting::Onboard, Source::Device),
    ] {
        let mut app = app_with(&device);
        app.worker(Msg::VendorAppsRunning(vec![VendorApp::SteelSeriesGg]));
        let setting = Setting::Lighting(light);

        app.worker(Msg::ApplySetting(device.key, setting));

        let config = app.model().preferences.control_config(device.key);
        assert_eq!(config.source, source);
        assert_eq!(config.color == red, source == Source::Unchosen);
        let expected = Effect::ApplyLight(device.key, setting, config);
        assert_eq!(app.effects(), [expected]);
    }
}
