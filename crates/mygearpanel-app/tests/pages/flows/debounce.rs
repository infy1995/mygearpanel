//! How a keyboard filters double presses: a card on the tab "Device".

use mygearpanel_core::DebounceLevel;

use super::colors::{press, release};
use super::*;

/// The place of the tab "Device".
const DEVICE_TAB: usize = 4;

/// Returns a keyboard with levels.
fn keyboard() -> DeviceView {
    devices_in(SampleState::KeyboardSnapTap).remove(0)
}

/// Starts the app on the tab of `keyboard`, in a window where nothing has to be
/// scrolled.
fn app_with(keyboard: &DeviceView) -> TestApp {
    let mut app = app_in(LARGE_WINDOW, keyboard, false);
    app.worker(Msg::SelectTab(DEVICE_TAB));
    app.effects();
    app
}

/// Returns the control with the debounce levels, if one can be chosen.
fn levels(app: &TestApp) -> Option<WidgetId> {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    ids.find(|&id| {
        let changed = root.adjustment(id, Adjust::First);
        let changed = changed.or_else(|| root.adjustment(id, Adjust::Last));
        matches!(changed, Some(Msg::ApplySetting(_, Setting::Debounce(_))))
    })
}

/// Returns where the bar of `level` is.
fn bar(app: &TestApp, level: u8) -> Point {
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

fn debounce(level: u8) -> Effect {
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
    // The message about it moved the card.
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
        assert!(app.shows(app.strings().debounce));
        assert_eq!(levels(&app), None);
    }
}

#[test]
fn tab_of_the_device_is_there_for_the_levels_alone() {
    let shown = |levels| {
        let mut view = keyboard();
        view.capabilities.debounce_levels = levels;
        view.supported.clear();
        let mut app = app_with(&view);
        let strings = app.strings();
        let has_tab = !app.clickables(strings.device).is_empty();
        if has_tab {
            app.click(strings.device);
        }
        [strings.device, strings.debounce].map(|text| app.shows(text))
    };

    assert_eq!(shown(Some(5)), [true, true]);
    assert_eq!(shown(None), [false, false]);
}
