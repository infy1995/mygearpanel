//! A mouse that the user lets work with the settings in its own memory.

use mygearpanel_app::data_file::{DataFile, Loaded};
use mygearpanel_app::settings_store::SettingsStore;

use super::*;

/// Returns the sample mouse as the worker tells of it while it works with its own memory.
fn mouse_with_its_values() -> DeviceView {
    devices_in(SampleState::MouseMemory).remove(0)
}

/// Returns the message that takes the settings of the mouse from `source`.
fn choose(source: Source) -> Msg {
    Msg::ChangeControl(mouse().key, ControlChange::Source(source))
}

/// Starts the app with the `device`, for which its own memory is chosen.
fn app_on_memory(device: DeviceView) -> TestApp {
    let mut app = TestApp::new(vec![device]);
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    app.worker(choose(Source::Device));
    app.effects();
    app
}

fn chosen(app: &TestApp) -> Source {
    app.model().preferences.control_source(mouse().key)
}

/// Returns whether the page says `text` by itself. An end ([`Tone::Over`]) does not count: it
/// is heard only after news of the same place.
fn tells(app: &TestApp, text: &str) -> bool {
    let page = app.program.describe();
    let mut news = page.nodes.into_iter().filter_map(|node| node.news);
    news.any(|news| news.text == text && news.tone == Tone::Polite)
}

/// Returns whether any place of the page has news of the source, in whatever tone.
fn has_source_news(app: &TestApp) -> bool {
    let page = app.program.describe();
    let mut news = page.nodes.into_iter().filter_map(|node| node.news);
    news.any(|news| news.text.starts_with(app.strings().settings_source))
}

/// Returns how often the page shows `text`.
fn count(app: &TestApp, text: &str) -> usize {
    let texts = app.texts();
    texts.iter().filter(|shown| *shown == text).count()
}

#[test]
fn mouse_offers_its_memory() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    app.click(strings.device);
    assert!(app.shows(strings.settings_source));
    assert!(!app.shows(strings.keyboard_memory));
    assert_eq!(chosen(&app), Source::Unchosen);

    app.click(strings.mouse_memory);

    assert_eq!(chosen(&app), Source::Device);
    let config = app.model().preferences.control_config(mouse().key);
    assert_eq!(app.effects(), [Effect::UpdateControl(mouse().key, config)]);
    assert!(tells(&app, "Settings source: Mouse memory"));

    app.worker(Msg::DevicesChanged(vec![mouse_with_its_values()]));
    app.click(strings.controlled_by_app);

    assert_eq!(chosen(&app), Source::App);
    assert!(tells(&app, "Settings source: MyGearPanel"));
}

/// Only the choice is told, not each look at a page of a mouse that was chosen before.
#[test]
fn source_of_the_mouse_is_told_only_when_it_is_chosen() {
    let mut app = app_on_memory(mouse_with_its_values());
    assert!(tells(&app, "Settings source: Mouse memory"));

    app.worker(Msg::SelectTab(1));
    assert!(!has_source_news(&app), "another tab");

    app.click(app.strings().control_from_app);
    assert!(tells(&app, "Settings source: MyGearPanel"));

    app.worker(Msg::ShowPage(Page::Settings));
    app.worker(Msg::OpenDevice(mouse().key));
    assert!(!has_source_news(&app), "another page");
}

/// A lost choice may have been the memory, but only a click sends the mouse there.
#[test]
fn mouse_whose_choices_were_lost_is_controlled_until_the_user_chooses() {
    let mut preferences = Preferences::default();
    preferences.start_sources(&Loaded {
        content: SettingsStore::default(),
        file: DataFile::new("never written"),
        problem: Some(FileProblem::Unreadable),
    });
    let mut app = TestApp::with_preferences(preferences, vec![mouse()]);
    let strings = app.strings();
    assert!(!app.shows(strings.memory_mouse));
    assert!(!has_source_news(&app), "nobody chose");
    app.click(strings.device);

    app.click(strings.mouse_memory);

    let effects = app.effects();
    let [Effect::UpdateControl(_, config)] = &effects[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(config.source, Source::Device);
    assert!(tells(&app, "Settings source: Mouse memory"));
}

#[test]
fn mouse_without_a_memory_has_no_choice() {
    let mut app = TestApp::new(vec![DeviceView {
        has_memory: false,
        ..mouse()
    }]);
    let strings = app.strings();

    app.click(strings.device);

    assert!(!app.shows(strings.settings_source));
}

/// A mouse never chosen is as it was, also while the program of its vendor runs.
#[test]
fn mouse_never_chosen_has_no_note_and_no_bar() {
    for apps in [vec![], vec![VendorApp::LogitechGHub]] {
        let mut app = app_with_mouse();
        let strings = app.strings();
        app.worker(Msg::VendorAppsRunning(apps.clone()));

        for tab in 0..4 {
            app.worker(Msg::SelectTab(tab));
            assert!(!app.shows(strings.control_from_app), "{tab} {apps:?}");
            assert!(!app.shows(strings.use_mouse_memory), "{tab} {apps:?}");
            assert!(!app.shows(strings.memory_mouse), "{tab} {apps:?}");
            assert!(!app.shows(&(strings.held_back)("Logitech G HUB")));
        }
        app.worker(Msg::SelectTab(0));
        assert!(!app.sliders().is_empty(), "{apps:?}");
        app.click(strings.device);
        app.effects();
        app.click("125");
        assert_eq!(app.effects().len(), 1, "{apps:?}");
    }
}

/// Clicks every control of every page and presses its keys; each on a fresh page, because a
/// click may choose the other source.
#[test]
fn mouse_on_its_memory_shows_values_and_sends_nothing() {
    let pages = [None, Some(0), Some(1), Some(2), Some(3)];
    for page in pages {
        let start = || {
            let mut app = app_on_memory(mouse_with_its_values());
            app.worker(page.map_or(Msg::ShowPage(Page::Home), Msg::SelectTab));
            app.effects();
            app
        };
        let app = start();
        assert_eq!(app.sliders().len(), 0, "{page:?}");
        let root = app.program.root();
        let ids = root.clickable_ids();
        let places: Vec<Point> = ids
            .iter()
            .filter_map(|&id| Some(root.find(id)?.rect().center()))
            .collect();
        for at in places {
            let mut app = start();
            app.click_at(at);
            app.key(Key::Right);
            app.key(Key::Left);
            app.type_text("1");
            app.key(Key::Activate);

            for effect in app.effects() {
                let sent = matches!(effect, Effect::ApplySetting(..) | Effect::SaveAndApply(..));
                assert!(!sent, "{page:?} {at:?}: {effect:?}");
            }
        }
    }
    let app = app_on_memory(mouse_with_its_values());
    for value in ["800", "1200", "2400"] {
        assert!(app.shows(value), "{value}");
    }
    assert!(!app.shows_undo());
}

/// The levels of MyGearPanel are not those of the mouse.
#[test]
fn memory_without_levels_shows_the_sensitivity_alone() {
    let mut device = mouse_with_its_values();
    let is_level = |setting: &Setting| setting.kind() == SettingKind::DpiLevels;
    device.settings.retain(|setting| !is_level(setting));
    let app = app_on_memory(device);

    assert!(app.shows("2400"));
    for value in ["400", "800", "1600", "3200"] {
        assert!(!app.shows(value), "{value}");
    }
}

#[test]
fn value_that_the_memory_does_not_tell_is_left_out() {
    let mut device = mouse_with_its_values();
    let is_guard = |setting: &Setting| setting.kind() == SettingKind::ScrollGuard;
    let mut app = app_on_memory(device.clone());
    let strings = app.strings();
    app.click(strings.buttons);
    assert!(app.shows(strings.scroll_guard), "a valid profile tells it");

    device.settings.retain(|setting| !is_guard(setting));
    app.worker(Msg::DevicesChanged(vec![device]));

    assert!(app.shows(strings.main_buttons));
    assert!(!app.shows(strings.scroll_guard));
}

#[test]
fn bar_of_the_mouse_takes_control() {
    for tab in 0..2 {
        let mut app = app_on_memory(mouse_with_its_values());
        let strings = app.strings();
        app.worker(Msg::SelectTab(tab));
        assert_eq!(count(&app, strings.memory_mouse), 1, "{tab}");

        app.click(strings.control_from_app);

        assert_eq!(chosen(&app), Source::App);
        assert!(!app.shows(strings.memory_mouse));
        assert!(tells(&app, "Settings source: MyGearPanel"));
    }
    let mut app = app_on_memory(mouse_with_its_values());
    for tab in 2..4 {
        app.worker(Msg::SelectTab(tab));
        assert!(!app.shows(app.strings().memory_mouse), "{tab}");
    }
}

#[test]
fn bar_goes_while_the_vendor_app_runs_or_the_mouse_is_away() {
    let mut app = app_on_memory(mouse_with_its_values());
    let strings = app.strings();

    app.worker(Msg::VendorAppsRunning(vec![VendorApp::LogitechGHub]));
    assert!(!app.shows(strings.memory_mouse));
    assert!(!app.shows(strings.g_hub_running));
    for tab in 0..4 {
        app.worker(Msg::SelectTab(tab));
        assert_eq!(count(&app, strings.g_hub_keeps_mouse), 1, "{tab}");
        assert_eq!(count(&app, strings.control_from_app), 1, "{tab}");
    }
    app.worker(Msg::ShowPage(Page::Home));
    assert!(!app.shows(strings.g_hub_keeps_mouse), "only on its page");
    assert!(app.shows(strings.g_hub_running));
    app.worker(Msg::SelectDevice(0));
    app.worker(Msg::SelectTab(0));

    app.worker(Msg::VendorAppsRunning(Vec::new()));
    assert!(app.shows(strings.memory_mouse));
    app.worker(Msg::DevicesChanged(vec![DeviceView {
        connection: None,
        ..mouse_with_its_values()
    }]));
    assert!(!app.shows(strings.memory_mouse));
}

#[test]
fn button_beside_the_running_vendor_app_takes_control() {
    let mut app = app_on_memory(mouse_with_its_values());
    let strings = app.strings();
    app.worker(Msg::VendorAppsRunning(vec![VendorApp::LogitechGHub]));

    app.click(strings.control_from_app);

    assert_eq!(chosen(&app), Source::App);
    assert!(!app.shows(strings.g_hub_keeps_mouse));
    assert!(app.shows(strings.g_hub_running));
}

/// Both at once would contradict each other.
#[test]
fn failed_release_takes_the_place_of_the_bar() {
    let mut app = app_on_memory(mouse_with_its_values());
    let strings = app.strings();
    let failure = DeviceFailure {
        device: mouse().key,
        action: FailedAction::ReleaseControl,
        setting: None,
        reason: FailureReason::Protocol,
    };

    app.worker(Msg::ApplyFailed(failure));
    let shows = |app: &TestApp| {
        let text = app.texts().join(" ");
        text.contains(strings.failure_release_control)
    };
    assert!(shows(&app), "{:?}", app.texts());
    assert!(!app.shows(strings.memory_mouse));

    app.worker(Msg::FailureOver(failure));
    assert!(!shows(&app));
    assert!(app.shows(strings.memory_mouse));
}

#[test]
fn note_about_buttons_leads_to_the_memory() {
    let mut app = app_with_mouse();
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    let strings = app.strings();
    app.worker(Msg::ButtonsLeftOut(mouse().key, true));
    assert!(app.shows(strings.buttons_left_out));
    app.effects();

    app.click(strings.use_mouse_memory);

    assert_eq!(chosen(&app), Source::Device);
    assert!(!app.shows(strings.buttons_left_out), "they work again");
    let effects = app.effects();
    assert!(matches!(effects[..], [Effect::UpdateControl(..)]));
}

#[test]
fn note_about_buttons_can_still_be_hidden() {
    for has_memory in [false, true] {
        let mut app = TestApp::new(vec![DeviceView {
            has_memory,
            ..mouse()
        }]);
        app.program.resize(LARGE_WINDOW, &mut app.canvas);
        let strings = app.strings();
        app.worker(Msg::ButtonsLeftOut(mouse().key, true));
        assert_eq!(app.shows(strings.use_mouse_memory), has_memory);

        app.click(strings.dismiss);

        assert!(!app.shows(strings.buttons_left_out));
        assert_eq!(chosen(&app), Source::Unchosen);
    }
}

#[test]
fn step_back_goes_when_the_mouse_gets_its_memory() {
    let mut app = app_with_mouse();
    app.click("800");
    assert!(app.shows_undo());

    app.worker(choose(Source::Device));
    assert!(!app.shows_undo());

    app.worker(Msg::DevicesChanged(vec![mouse_with_its_values()]));
    app.worker(choose(Source::App));
    app.worker(Msg::DevicesChanged(vec![mouse()]));
    assert!(!app.shows_undo());
}

/// A change that waits never comes back from the mouse, which got the other source meanwhile.
#[test]
fn change_asked_before_the_memory_is_not_shown_any_more() {
    let mut app = app_with_mouse();
    app.click("3200");

    app.worker(choose(Source::Device));
    app.worker(Msg::DevicesChanged(vec![mouse_with_its_values()]));

    assert!(app.shows("2400"), "{:?}", app.texts());
    assert!(!app.shows("3200"));
}
