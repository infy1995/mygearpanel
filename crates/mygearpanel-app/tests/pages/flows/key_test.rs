//! A test of the keys of a keyboard: when it takes the keys of the window, and what its page
//! shows.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use mygearpanel_app::key_test::{KeyTest, KeyTestMsg};
use mygearpanel_core::{DebounceLevel, KeyLayer};
use mygearpanel_ui::{RawKey, RawKeyChange, ScanCode};

use mygearpanel_app::key_actions::key_parts;
use mygearpanel_devices::{ALU104_LAYOUT, K100_LAYOUT};
use mygearpanel_ui::widget::MapPick;

use super::debounce::{bar, debounce, is_last, levels};
use super::snap_tap::double_click;
use super::stored_macros::place;
use super::*;

const KEYS_TAB: usize = 1;
const KEY_A: ScanCode = ScanCode::new(0x1E);
const TEN_MINUTES: Duration = Duration::from_secs(600);

fn keyboard() -> DeviceView {
    devices_in(SampleState::KeyboardKeys).remove(0)
}

fn send(app: &mut TestApp, msg: KeyTestMsg) {
    app.worker(Msg::KeyTest(msg));
}

/// Starts the app on the tab "Keys" of the keyboard, with a mouse beside it, and a test.
fn app_testing() -> TestApp {
    let mut app = app_in(LARGE_WINDOW, &keyboard(), false);
    for msg in [
        Msg::DevicesChanged(vec![keyboard(), mouse()]),
        Msg::WindowVisible(true),
        Msg::WindowFocused(true),
        Msg::SelectTab(KEYS_TAB),
    ] {
        app.worker(msg);
    }
    send(&mut app, KeyTestMsg::Start);
    app.effects();
    app
}

fn tap(app: &mut TestApp) {
    tap_key(app, KEY_A);
}

fn tap_key(app: &mut TestApp, key: ScanCode) {
    /// One for all: on a busy computer the time between two taps would be a long one.
    static AT: LazyLock<Instant> = LazyLock::new(Instant::now);
    let at = *AT;
    for change in [RawKeyChange::Down, RawKeyChange::Up] {
        app.event(InputEvent::RawKey(RawKey { key, change, at }));
    }
}

fn test_of(app: &TestApp) -> &KeyTest {
    app.model().key_test.as_ref().expect("a test")
}

#[test]
fn test_listens_only_while_the_window_is_active_and_goes_on_after_it() {
    for (away, back) in [
        (Msg::WindowFocused(false), Msg::WindowFocused(true)),
        (Msg::WindowVisible(false), Msg::WindowVisible(true)),
        (
            Msg::SessionChanged(SessionState::Locked),
            Msg::SessionChanged(SessionState::Active),
        ),
    ] {
        let mut app = app_testing();
        assert_eq!(app.program.longest_raw_keys(), Some(TEN_MINUTES));
        tap(&mut app);

        app.worker(away.clone());
        assert!(!app.program.takes_raw_keys(), "{away:?}");
        app.worker(back);
        app.effects();

        assert!(app.program.takes_raw_keys(), "{away:?}");
        assert_eq!(test_of(&app).tested().len(), 1);
        // The tap right after the time away is no bounce.
        tap(&mut app);
        assert!(test_of(&app).twice().is_empty(), "{away:?}");
        tap(&mut app);
        assert_eq!(test_of(&app).twice().len(), 1);
        assert_eq!(app.effects(), []);
    }
}

#[test]
fn test_ends_with_another_tab_device_or_page_and_after_its_longest_time() {
    for msg in [
        Msg::SelectTab(0),
        Msg::SelectDevice(1),
        Msg::ShowPage(Page::Settings),
        Msg::DevicesChanged(vec![mouse()]),
    ] {
        let mut app = app_testing();
        app.worker(msg.clone());
        assert_eq!(app.model().key_test, None, "{msg:?}");
        assert!(!app.program.takes_raw_keys());
    }

    // The result is kept.
    let mut gone = keyboard();
    gone.connection = None;
    let stop = Msg::KeyTest(KeyTestMsg::Stop);
    for msg in [Some(stop), Some(Msg::DevicesChanged(vec![gone])), None] {
        let mut app = app_testing();
        tap(&mut app);
        match msg.clone() {
            Some(msg) => app.worker(msg),
            None => app.event(InputEvent::RawKeysOver),
        }
        assert!(test_of(&app).is_over(), "{msg:?}");
        assert_eq!(test_of(&app).tested().len(), 1);
        assert!(!app.program.takes_raw_keys());
        app.worker(Msg::SelectTab(0));
        assert_eq!(app.model().key_test, None);
    }
}

#[test]
fn test_and_recording_never_run_together() {
    let mut app = app_testing();
    let index = key_parts(&ALU104_LAYOUT).position(|key| key.id == PartId(10));
    app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Part(index.unwrap()))));
    app.worker(Msg::Keys(KeysMsg::Record));
    assert!(app.model().key_recording.is_none());

    send(&mut app, KeyTestMsg::Stop);
    app.worker(Msg::Keys(KeysMsg::Record));
    assert!(app.model().key_recording.is_some());
    send(&mut app, KeyTestMsg::Start);
    assert!(test_of(&app).is_over());
}

#[test]
fn change_of_debounce_forgets_double_presses() {
    let mut app = app_testing();
    tap(&mut app);
    tap(&mut app);
    assert_eq!(test_of(&app).twice().len(), 1);

    let level = DebounceLevel::new(5).unwrap();
    app.worker(Msg::ApplySetting(keyboard().key, Setting::Debounce(level)));

    assert!(test_of(&app).twice().is_empty());
    assert_eq!(test_of(&app).tested().len(), 1);
}

/// Starts a test of `view` in a window of `size`.
fn app_testing_in(size: Size, view: &DeviceView) -> TestApp {
    let mut app = app_in(size, view, false);
    app.worker(Msg::WindowVisible(true));
    app.worker(Msg::WindowFocused(true));
    app.worker(Msg::SelectTab(KEYS_TAB));
    let strings = app.strings();
    app.scroll_and_click(strings.start_key_test);
    app
}

/// Presses every key of a keyboard twice, each time too soon.
fn bounce_all(app: &mut TestApp) {
    for code in 1..=0x5D {
        for key in [ScanCode::new(code), ScanCode::extended(code)] {
            tap_key(app, key);
            tap_key(app, key);
        }
    }
}

#[test]
fn every_keyboard_with_a_drawing_has_the_test_on_its_tab_keys() {
    for state in [
        SampleState::KeyboardKeys,
        SampleState::KeyboardLightBluetooth,
        SampleState::Keyboard,
        SampleState::KeyboardOneColor,
    ] {
        let app = app_testing_in(WINDOWS[0], &devices_in(state)[0]);
        assert!(app.program.takes_raw_keys(), "{state:?}");
        assert!(app.shows(app.strings().key_test), "{state:?}");
    }

    let mut controlled = app_in(LARGE_WINDOW, &devices_in(SampleState::Keyboard)[0], true);
    controlled.worker(Msg::SelectTab(KEYS_TAB));
    assert!(controlled.shows(controlled.strings().start_key_test));
}

#[test]
fn keyboard_with_nothing_else_gets_the_tab_for_it() {
    let mut view = keyboard();
    view.capabilities.stored_keys = None;
    view.capabilities.debounce_levels = None;
    view.supported.clear();
    let mut app = app_in(LARGE_WINDOW, &view, false);
    let strings = app.strings();
    assert!(app.shows(strings.keys));
    app.click(strings.keys);
    assert!(app.shows(strings.start_key_test));

    view.layout = None;
    let app = app_in(LARGE_WINDOW, &view, false);
    assert!(!app.shows(strings.keys));
}

#[test]
fn test_cannot_start_while_a_macro_is_recorded_or_the_keyboard_is_away_or_with_fn_in_view() {
    let mut app = app_in(LARGE_WINDOW, &keyboard(), false);
    app.worker(Msg::SelectTab(KEYS_TAB));
    let strings = app.strings();
    let starts = |app: &TestApp| app.clickables(strings.start_key_test).len();
    assert_eq!(starts(&app), 1);

    let mut away = keyboard();
    away.connection = None;
    app.worker(Msg::DevicesChanged(vec![away]));
    assert!(app.shows(strings.start_key_test));
    assert_eq!(starts(&app), 0);

    app.worker(Msg::DevicesChanged(vec![keyboard()]));
    app.click(strings.layer_with_fn);
    assert!(!app.shows(strings.key_test));

    let index = key_parts(&K100_LAYOUT).position(|key| key.id == PartId(131));
    let view = devices_in(SampleState::Keyboard).remove(0);
    let mut app = app_in(LARGE_WINDOW, &view, true);
    for msg in [
        Msg::WindowVisible(true),
        Msg::WindowFocused(true),
        Msg::SelectTab(KEYS_TAB),
        Msg::Keys(KeysMsg::Pick(MapPick::Part(index.unwrap()))),
        Msg::ChangeControl(
            view.key,
            ControlChange::Key(PartId(131), Some(KeyAction::Macro(()))),
        ),
        Msg::Keys(KeysMsg::Record),
    ] {
        app.worker(msg);
    }
    assert!(app.shows(strings.start_key_test));
    assert_eq!(starts(&app), 0);
}

#[test]
fn debounce_stays_last_and_works_during_the_test() {
    let mut app = app_testing_in(LARGE_WINDOW, &keyboard());
    let strings = app.strings();
    assert!(!app.shows(strings.layer_plain), "the options are gone");
    assert!(levels(&app).is_some() && is_last(&app));

    app.effects();
    let fourth = bar(&app, 4);
    app.click_at(fourth);
    assert_eq!(app.effects(), [debounce(4)]);
    assert!(app.program.takes_raw_keys());

    app.click(strings.end_key_test);
    assert!(app.shows(strings.layer_plain));
    let title = |text| place(&app, text).y;
    assert!(title(strings.key_test) < title(strings.debounce_of_all_keys));
}

#[test]
fn nothing_moves_while_keys_are_pressed() {
    for view in [keyboard(), devices_in(SampleState::Keyboard).remove(0)] {
        for size in WINDOWS {
            let mut app = app_testing_in(size, &view);
            let end = Msg::KeyTest(KeyTestMsg::Stop);
            let places = |app: &TestApp| (sender(app, &end), app.page_height());
            let before = places(&app);

            tap(&mut app);
            assert_eq!(places(&app), before, "{size:?}");
            bounce_all(&mut app);
            assert_eq!(test_of(&app).twice().len(), test_of(&app).testable().len());
            assert_eq!(places(&app), before, "{size:?}");
            app.worker(Msg::WindowFocused(false));
            assert!(app.shows(app.strings().key_test_paused));
            assert_eq!(places(&app), before, "{size:?}");
        }
    }
}

#[test]
fn page_names_the_keys_that_typed_twice_and_those_without_an_answer() {
    let mut app = app_testing_in(LARGE_WINDOW, &keyboard());
    let strings = app.strings();
    let all = test_of(&app).testable().len();
    assert!(app.shows(&(strings.tested_keys)(0, all)));
    assert!(app.shows(strings.no_double_presses));
    assert!(app.shows(strings.key_test_how));

    tap(&mut app);
    tap(&mut app);
    tap(&mut app);
    tap_key(&mut app, ScanCode::new(0x4C));
    tap_key(&mut app, ScanCode::new(0x4C));
    assert!(app.shows(&(strings.tested_keys)(2, all)));
    assert!(app.shows("Double presses: A (2×), Num 5 (1×)"));

    app.click(strings.end_key_test);
    assert!(app.shows("Double presses: A (2×), Num 5 (1×)"));
    let missing = app.texts().into_iter();
    let mut missing = missing.filter(|text| text.starts_with("No press seen: Esc, F1, F2, "));
    let more = (strings.more_keys)(all - 2 - 6);
    assert!(missing.next_back().unwrap().ends_with(&more));

    app.scroll_and_click(strings.start_key_test);
    bounce_all(&mut app);
    app.click(strings.end_key_test);
    assert!(
        !app.texts()
            .iter()
            .any(|text| text.starts_with("No press seen"))
    );
}

#[test]
fn result_stays_until_the_tab_is_left() {
    for size in WINDOWS {
        let mut app = app_testing_in(size, &keyboard());
        let strings = app.strings();
        tap(&mut app);
        // Neither has to be scrolled to.
        app.click(strings.end_key_test);
        let all = test_of(&app).testable().len();
        let result = (strings.tested_keys)(1, all);
        assert!(app.shows(&result), "{size:?}");
        assert!(app.shows(strings.no_key_typed_twice), "{size:?}");
        assert!(!app.shows(strings.key_test_hint));
        let last = app
            .texts()
            .into_iter()
            .rfind(|text| text.starts_with("No press seen"));
        let line = place(&app, &last.unwrap());
        let view = app.program.root().regions().pop().unwrap();
        let view = view.scroll_view().unwrap();
        assert!(
            line.y >= view.y && line.bottom() <= view.bottom(),
            "{size:?}"
        );

        app.click(strings.device);
        app.click(strings.keys);
        assert!(!app.shows(&result));
    }
}

#[test]
fn double_click_on_start_or_end_works_once() {
    let apex_pro = devices_in(SampleState::KeyboardOneColor).remove(0);
    for size in WINDOWS {
        let mut app = app_in(size, &apex_pro, false);
        for msg in [
            Msg::WindowVisible(true),
            Msg::WindowFocused(true),
            Msg::SelectTab(KEYS_TAB),
        ] {
            app.worker(msg);
        }
        let strings = app.strings();
        double_click(&mut app, strings.start_key_test);
        assert!(!test_of(&app).is_over(), "{size:?}");

        tap(&mut app);
        app.program.advance(Duration::from_secs(1));
        double_click(&mut app, strings.end_key_test);
        assert!(test_of(&app).is_over(), "{size:?}");
        assert_eq!(test_of(&app).tested().len(), 1, "{size:?}");
    }
}

#[test]
fn start_by_keyboard_leaves_the_focus_on_the_page() {
    let mut app = app_testing();
    send(&mut app, KeyTestMsg::Stop);
    app.focus(|it| *it == Msg::KeyTest(KeyTestMsg::Start));
    app.key(Key::Activate);

    assert!(!test_of(&app).is_over());
    let ids = app.program.root().clickable_ids();
    assert!(ids.into_iter().any(|id| app.has_focus(id)));
}

#[test]
fn page_stays_where_it_is_once_the_user_goes_on_after_the_result() {
    for size in WINDOWS {
        let mut app = app_testing_in(size, &keyboard());
        let mut other = app_in(size, &keyboard(), false);
        other.worker(Msg::SelectTab(KEYS_TAB));
        app.click(app.strings().end_key_test);
        let g = key_parts(&ALU104_LAYOUT).position(|key| key.id == PartId(10));
        let pick = KeysMsg::Pick(MapPick::Part(g.unwrap()));
        let show = KeysMsg::ShowLayer;
        for msg in [
            pick.clone(),
            KeysMsg::Open(ActionKind::Press),
            KeysMsg::Choose(true),
            KeysMsg::Choose(false),
            show(KeyLayer::WithFn),
            show(KeyLayer::Plain),
        ] {
            for app in [&mut app, &mut other] {
                app.worker(Msg::Keys(msg.clone()));
            }
            // The title of the drawing's row of layers stands above all of it.
            let top = |app: &TestApp| place(app, app.strings().layer_plain).y;
            assert_eq!(top(&app), top(&other), "{msg:?}, {size:?}");
        }
    }
}
