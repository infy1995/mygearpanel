//! How a keyboard filters double presses: the last group on the tab "Keys".

use mygearpanel_core::{DebounceLevel, KeyLayer};

use super::colors::{press, release};
use super::stored_macros::place;
use super::*;

/// The place of the tab "Keys".
const KEYS_TAB: usize = 1;

/// Returns a keyboard with levels.
fn keyboard() -> DeviceView {
    devices_in(SampleState::KeyboardKeys).remove(0)
}

/// Starts the app on the tab of `keyboard`, in a window where nothing has to be
/// scrolled.
fn app_with(keyboard: &DeviceView) -> TestApp {
    let mut app = app_in(LARGE_WINDOW, keyboard, false);
    app.worker(Msg::SelectTab(KEYS_TAB));
    app.effects();
    app
}

/// Returns the control with the debounce levels, if one can be chosen.
pub(super) fn levels(app: &TestApp) -> Option<WidgetId> {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    ids.find(|&id| {
        let changed = root.adjustment(id, Adjust::First);
        let changed = changed.or_else(|| root.adjustment(id, Adjust::Last));
        matches!(changed, Some(Msg::ApplySetting(_, Setting::Debounce(_))))
    })
}

/// Returns where the bar of `level` is.
pub(super) fn bar(app: &TestApp, level: u8) -> Point {
    let id = levels(app).unwrap();
    let rect = app.program.root().find(id).unwrap().rect();
    let theme = app.program.theme();
    let wanted = (f32::from(level) - 0.5) / 5.0;
    let points = (0..400_u16).map(|step| {
        let x = rect.x + rect.width * f32::from(step) / 400.0;
        Point::new(x, rect.bottom() - 2.0)
    });
    let root = app.program.root();
    let mut inside = points.filter(|&at| {
        let part = root.track_fraction(id, at, theme);
        part.is_some_and(|part| (part - wanted).abs() < 0.02)
    });
    inside.next().unwrap()
}

pub(super) fn debounce(level: u8) -> Effect {
    let level = DebounceLevel::new(level).unwrap();
    Effect::ApplySetting(keyboard().key, Setting::Debounce(level))
}

#[test]
fn debounce_is_sent_once_and_goes_back_when_it_failed() {
    let mut app = app_with(&keyboard());
    let (fourth, fifth) = (bar(&app, 4), bar(&app, 5));
    let shown = |app: &TestApp| app.model().pending_debounce.first().map(|it| it.1.get());

    press(&mut app, fourth);
    app.event(InputEvent::PointerMoved(fifth));
    assert_eq!(app.effects(), [], "while it is dragged");
    release(&mut app, fifth);
    assert_eq!(app.effects(), [debounce(5)]);
    assert_eq!(shown(&app), Some(5));
    app.click_at(fifth);
    assert_eq!(app.effects(), [], "it is chosen already");

    app.worker(Msg::ApplyFailed(DeviceFailure {
        device: keyboard().key,
        action: FailedAction::Apply,
        setting: Some(SettingKind::Debounce),
        reason: FailureReason::TimedOut,
    }));
    assert_eq!(shown(&app), None);
    // The message about it moved the group.
    let (second, fourth) = (bar(&app, 2), bar(&app, 4));
    app.click_at(second);
    assert_eq!(app.effects(), [], "the old level is back");
    app.click_at(fourth);
    assert_eq!(app.effects(), [debounce(4)]);

    let mut taken = keyboard();
    let level = DebounceLevel::new(4).unwrap();
    taken
        .settings
        .retain(|it| it.kind() != SettingKind::Debounce);
    taken.settings.push(Setting::Debounce(level));
    app.worker(Msg::DevicesChanged(vec![taken]));
    assert_eq!(shown(&app), None);
}

#[test]
fn unknown_debounce_level_can_be_replaced() {
    let mut keyboard = keyboard();
    keyboard
        .settings
        .retain(|it| it.kind() != SettingKind::Debounce);
    let mut app = app_with(&keyboard);

    let first = bar(&app, 1);
    app.click_at(first);

    assert_eq!(app.effects(), [debounce(1)]);
}

#[test]
fn debounce_of_a_keyboard_that_takes_no_settings_is_only_shown() {
    let mut asleep = keyboard();
    asleep.connection = None;
    let mut on_bluetooth = keyboard();
    on_bluetooth.takes_settings = false;

    for view in [asleep, on_bluetooth] {
        let app = app_with(&view);
        assert!(app.shows(app.strings().debounce_of_all_keys));
        assert_eq!(levels(&app), None);
    }
}

#[test]
fn levels_have_their_group_only_when_the_keyboard_has_them() {
    let shown = |levels| {
        let mut view = keyboard();
        view.capabilities.debounce_levels = levels;
        view.supported.clear();
        let mut app = app_with(&view);
        let strings = app.strings();
        app.click(strings.keys);
        app.shows(strings.debounce_of_all_keys)
    };

    assert!(shown(Some(5)) && !shown(None));
}

/// Tells whether nothing that can be used stands below the levels.
pub(super) fn is_last(app: &TestApp) -> bool {
    let options = app.program.root().regions().pop().expect("the options");
    let title = place(app, app.strings().debounce_of_all_keys);
    let ids = options.clickable_ids().into_iter();
    let below = ids.filter(|&id| options.find(id).unwrap().rect().y > title.bottom());
    below.eq(levels(app))
}

#[test]
fn debounce_stands_last_with_the_keys_whatever_is_open_there() {
    for state in SampleState::ALL {
        let devices = devices_in(state);
        let has_levels = |view: &&DeviceView| view.capabilities.debounce_levels.is_some();
        let Some(keyboard) = devices.first().filter(has_levels) else {
            continue;
        };
        let mut app = app_with(keyboard);
        for step in steps_in(state) {
            app.worker(step);
        }
        app.worker(Msg::SelectTab(KEYS_TAB));
        app.program.resize(LARGE_WINDOW, &mut app.canvas);
        let strings = app.strings();
        let has_fn = app.model().key_editor.layer() == KeyLayer::WithFn;
        let shown = app.shows(strings.debounce_of_all_keys);
        assert_eq!(shown, !has_fn, "{state:?}");
        assert!(!shown || is_last(&app), "{state:?}");

        app.click(strings.device);
        assert!(!app.shows(strings.debounce_of_all_keys), "{state:?}");
    }
}

#[test]
fn debounce_is_not_there_with_what_the_keys_do_with_fn() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    assert!(app.shows(strings.debounce_of_all_keys));

    app.click(strings.layer_with_fn);
    assert!(!app.shows(strings.debounce_of_all_keys));
    app.click(strings.layer_plain);
    assert!(app.shows(strings.debounce_of_all_keys));
}

#[test]
fn keyboard_with_debounce_alone_has_it_on_its_tab_with_the_keys() {
    let mut view = keyboard();
    view.capabilities.stored_keys = None;
    view.capabilities.key_pairs = None;
    let mut lights_alone = view.clone();
    lights_alone.control = Some(LIGHTS_ALONE);
    for view in [view, lights_alone] {
        let mut app = app_with(&view);
        let strings = app.strings();
        app.click(strings.keys);

        assert!(app.shows(strings.debounce_of_all_keys));
        assert!(!app.shows(strings.control_from_app), "nothing to take over");
        assert!(levels(&app).is_some() && is_last(&app));
    }
}

#[test]
fn keyboard_that_can_be_taken_over_offers_that_above_its_debounce() {
    let mut view = keyboard();
    view.capabilities.stored_keys = None;
    view.control = Some(EVERYTHING);
    let app = app_with(&view);
    let strings = app.strings();

    assert!(app.shows(strings.control_from_app));
    assert!(levels(&app).is_some() && is_last(&app));
}
