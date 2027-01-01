//! A test of the keys of a keyboard: when it takes the keys of the window.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use mygearpanel_app::key_test::{KeyTest, KeyTestMsg};
use mygearpanel_core::DebounceLevel;
use mygearpanel_ui::{RawKey, RawKeyChange, ScanCode};

use mygearpanel_app::key_actions::key_parts;
use mygearpanel_devices::ALU104_LAYOUT;
use mygearpanel_ui::widget::MapPick;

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
    /// One for all: on a busy computer the time between two taps would be a long one.
    static AT: LazyLock<Instant> = LazyLock::new(Instant::now);
    let at = *AT;
    for change in [RawKeyChange::Down, RawKeyChange::Up] {
        let key = KEY_A;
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
