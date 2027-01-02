//! A test of the keys of a keyboard: when it takes the keys of the window, and what its page
//! shows.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use mygearpanel_app::key_test::{KeyTest, KeyTestMsg};
use mygearpanel_core::{
    DebounceLevel, InputEvent as Heard, KeyLayer, KeyboardFunction, StoredWork,
};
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
    // Three keys do other work, and another four are sent by one of them too, so they cannot type
    // twice. Ten are told only while MyGearPanel controls the keyboard, and its roller never types
    // twice.
    let k100 = devices_in(SampleState::Keyboard).remove(0);
    for (view, silent, shared) in [(keyboard(), 3, 4), (k100, 10, 1)] {
        for size in WINDOWS {
            let mut app = app_testing_in(size, &view);
            let end = Msg::KeyTest(KeyTestMsg::Stop);
            let places = |app: &TestApp| (sender(app, &end), app.page_height());
            let before = places(&app);

            tap(&mut app);
            assert_eq!(places(&app), before, "{size:?}");
            bounce_all(&mut app);
            let heard = test_of(&app).total() - silent;
            assert_eq!(test_of(&app).tested().len(), heard);
            assert_eq!(test_of(&app).twice().len(), heard - shared);
            assert_eq!(places(&app), before, "{size:?}");
            app.worker(Msg::WindowFocused(false));
            assert!(app.shows(app.strings().key_test_paused));
            assert_eq!(places(&app), before, "{size:?}");
        }
    }
}

#[test]
fn lines_of_the_test_stand_at_the_same_place_whatever_they_say() {
    let k100 = devices_in(SampleState::Keyboard).remove(0);
    for language in Language::ALL {
        for (view, size) in WINDOWS.iter().flat_map(|&size| {
            let views = [keyboard(), k100.clone()];
            views.map(|view| (view, size))
        }) {
            let mut app = app_in(size, &view, false);
            app.worker(Msg::SetLanguage(language));
            for msg in [
                Msg::WindowVisible(true),
                Msg::WindowFocused(true),
                Msg::SelectTab(KEYS_TAB),
                Msg::KeyTest(KeyTestMsg::Start),
            ] {
                app.worker(msg);
            }
            let strings = app.strings();
            let height = app.page_height();
            let mut how = app.texts().into_iter();
            let how = how.rfind(|text| text.contains("Esc") && text.len() > 20);
            let how = place(&app, &how.unwrap()).y;
            let none = place(&app, strings.no_double_presses);

            tap(&mut app);
            tap(&mut app);
            let fault = (strings.double_presses)("A (1×)");
            let fault = place(&app, &fault);
            // A text is drawn in the middle of its place, so that is one line high too.
            assert!((fault.y - none.y).abs() < 0.5, "{size:?}");
            assert!((fault.height - none.height).abs() < 0.5, "{size:?}");
            app.worker(Msg::WindowFocused(false));
            let paused = place(&app, strings.key_test_paused);
            assert!((paused.y - how).abs() < 0.5, "{size:?}");
            assert!((paused.height - fault.height).abs() < 0.5, "{size:?}");
            assert_eq!(app.page_height(), height);
        }
    }
}

#[test]
fn page_names_the_keys_that_typed_twice_and_those_without_an_answer() {
    let mut app = app_testing_in(LARGE_WINDOW, &keyboard());
    let strings = app.strings();
    let all = test_of(&app).total();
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
    let more = (strings.more_keys_without_dot)(all - 3 - 2 - 6);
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
        let all = test_of(&app).total();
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

/// Starts a test of a K100 that MyGearPanel controls, or not, with A as the lock.
fn app_testing_k100(is_controlled: bool) -> (TestApp, DeviceKey) {
    let view = devices_in(SampleState::Keyboard).remove(0);
    let mut app = app_in(LARGE_WINDOW, &view, is_controlled);
    let lock = KeyAction::Keyboard(KeyboardFunction::ShortcutLock);
    for msg in [
        Msg::ChangeControl(view.key, ControlChange::Key(PartId(4), Some(lock))),
        Msg::WindowVisible(true),
        Msg::WindowFocused(true),
        Msg::SelectTab(KEYS_TAB),
        Msg::KeyTest(KeyTestMsg::Start),
    ] {
        app.worker(msg);
    }
    app.effects();
    (app, view.key)
}

fn hear(app: &mut TestApp, device: DeviceKey, inputs: &[Heard]) {
    for &input in inputs {
        send(app, KeyTestMsg::Heard(device, input, Some(Instant::now())));
    }
}

const G1: PartId = PartId(131);
const WHEEL: PartId = PartId(137);
const LOUDER: ScanCode = ScanCode::extended(0x30);
const QUIETER: ScanCode = ScanCode::extended(0x2E);
const HOW_WITH_ROLLER: &str = "Press each key a few times. Turn the roller down first. \
                               Hold Esc for 2 seconds and let go to end.";
const UNTRIED: &str = "Nobody has tried the roller and the media key on a real keyboard yet. \
                       No reaction does not have to mean a fault.";
const QUIET_FIRST: &str = "The roller changes the volume: turn it down first, then up.";

/// Tells whether the drawing says that the key `name` cannot be tested.
fn is_dim(app: &TestApp, name: &str) -> bool {
    let told = format!("{name}, {}", app.strings().key_cannot_be_tested);
    let page = app.program.describe();
    page.nodes.iter().any(|node| node.telling.name == told)
}

#[test]
fn g_keys_are_dimmed_only_while_the_keyboard_controls_itself() {
    let names = ["Profile", "Wheel", "Lock", "G1", "G6", "Fn"];
    let reason = "Only while MyGearPanel controls the keyboard: \
                  Profile, Wheel, Lock, G1, G2, G3 and 4 more.";
    for is_controlled in [true, false] {
        let (mut app, _) = app_testing_k100(is_controlled);
        let strings = app.strings();
        for name in names {
            assert_eq!(is_dim(&app, name), !is_controlled, "{name}");
        }
        assert_eq!(test_of(&app).total(), 119, "all of them");

        app.click(strings.end_key_test);
        assert_eq!(app.shows(reason), !is_controlled);
        assert!(
            !app.texts()
                .iter()
                .any(|text| text.contains("Cannot be tested"))
        );
    }
}

#[test]
fn keys_that_only_the_driver_hears_count_while_the_window_is_active() {
    let (mut app, device) = app_testing_k100(true);
    let press = [Heard::Down(G1), Heard::Up(G1)];
    assert_eq!(app::key_test_in_view(app.model()), Some(device));

    app.worker(Msg::WindowFocused(false));
    assert_eq!(app::key_test_in_view(app.model()), None);
    hear(&mut app, device, &press);
    assert!(test_of(&app).tested().is_empty());

    app.worker(Msg::WindowFocused(true));
    hear(&mut app, keyboard().key, &press);
    assert!(test_of(&app).tested().is_empty(), "another keyboard");
    hear(&mut app, device, &press);
    assert_eq!(test_of(&app).tested().len(), 1);
    assert_eq!(app.effects(), [], "nothing is asked of a device");

    send(&mut app, KeyTestMsg::Stop);
    assert_eq!(app::key_test_in_view(app.model()), None);
    hear(&mut app, device, &[Heard::Down(PartId(132))]);
    assert_eq!(test_of(&app).tested().len(), 1);
}

#[test]
fn wheel_says_what_is_missing_until_the_next_key_and_in_the_result() {
    let (mut app, device) = app_testing_k100(true);
    let strings = app.strings();
    let height = app.page_height();

    for (input, line) in [
        (
            Heard::Down(WHEEL),
            "Wheel, seen: press. Missing: right, left. Turn slowly and stop between the ways.",
        ),
        (
            Heard::Wheel(1),
            "Wheel, seen: right, press. Missing: left. Turn slowly and stop between the ways.",
        ),
    ] {
        hear(&mut app, device, &[input]);
        assert!(app.shows(line) && !app.shows(HOW_WITH_ROLLER));
        assert_eq!(app.page_height(), height);
    }
    assert!(tells(&app, "Wheel, missing: left"));
    hear(&mut app, device, &[Heard::Down(G1)]);
    assert!(app.shows(HOW_WITH_ROLLER));

    app.click(strings.end_key_test);
    let unseen = "No press seen: Profile, Wheel (left), Lock, ";
    let texts = app.texts();
    assert!(
        texts.iter().any(|text| text.starts_with(unseen)),
        "{texts:?}"
    );
}

#[test]
fn line_of_a_wheel_that_did_everything_stays_until_the_next_key() {
    let (mut app, device) = app_testing_k100(true);
    let turns = [Heard::Wheel(1), Heard::Wheel(-1)];
    hear(&mut app, device, &turns);
    assert!(app.shows("Wheel, seen: right, left. Missing: press."));
    hear(&mut app, device, &[Heard::Down(WHEEL), Heard::Up(WHEEL)]);
    let all = "Wheel, seen: right, left, press.";
    assert!(app.shows(all));
    hear(&mut app, device, &turns);
    assert!(app.shows(all), "the way of the last step is not told");

    tap_key(&mut app, ScanCode::new(0x1F));
    assert!(app.shows(HOW_WITH_ROLLER));
}

#[test]
fn volume_roller_is_tested_with_and_without_the_control() {
    for is_controlled in [true, false] {
        let (mut app, _) = app_testing_k100(is_controlled);
        let height = app.page_height();
        tap_key(&mut app, LOUDER);
        assert!(app.shows(
            "Volume roller, seen: louder. Missing: quieter. \
             Turn slowly and stop between the ways."
        ));
        assert!(tells(&app, "Volume roller, missing: quieter"));
        assert!(test_of(&app).tested().is_empty());

        tap_key(&mut app, QUIETER);
        assert!(app.shows("Volume roller, seen: quieter, louder."));
        assert!(tells(&app, "Volume roller, tested"));
        assert_eq!(app.page_height(), height);
        assert_eq!(test_of(&app).tested().len(), 1);
        assert!(test_of(&app).twice().is_empty());
    }
}

#[test]
fn roller_turned_one_way_is_named_in_the_result() {
    let (mut app, _) = app_testing_k100(false);
    tap_key(&mut app, QUIETER);
    send(&mut app, KeyTestMsg::Stop);
    assert!(tells(&app, "Volume roller, missing: louder"));
}

#[test]
fn test_says_quiet_first_once_only_the_roller_is_left() {
    let view = devices_in(SampleState::Keyboard).remove(0);
    for size in WINDOWS {
        let mut app = app_testing_in(size, &view);
        let height = app.page_height();
        for code in 1..=0x5D {
            for key in [ScanCode::new(code), ScanCode::extended(code)] {
                assert!(!app.shows(QUIET_FIRST) || test_of(&app).tested().len() == 108);
                if key != LOUDER && key != QUIETER {
                    tap_key(&mut app, key);
                }
            }
        }
        assert!(app.shows(QUIET_FIRST), "{size:?}");
        assert_eq!(app.page_height(), height);

        tap_key(&mut app, QUIETER);
        assert!(!app.shows(QUIET_FIRST));
        app.click(app.strings().end_key_test);
        assert!(app.shows("No press seen: Volume roller (louder)"));
    }
}

#[test]
fn keys_without_their_usual_work_stay_in_the_total_and_are_named() {
    let mut app = app_testing_in(LARGE_WINDOW, &keyboard());
    let strings = app.strings();
    bounce_all(&mut app);
    // Fn is the only key that never tells anything.
    let all = key_parts(&ALU104_LAYOUT).count() - 1;
    assert!(app.shows(&(strings.tested_keys)(all - 3, all)));
    assert!(is_dim(&app, "Caps Lock"));

    app.click(strings.end_key_test);
    let named = "Not tested: F9, Pause, Caps Lock. Choose \"Default\" to test.";
    assert!(app.shows(named));
    assert!(app.shows("Cannot be tested: Fn."));
}

#[test]
fn explanation_of_the_test_fits_the_smallest_window() {
    let states = [
        (SampleState::KeyboardKeyTestControlled, true),
        (SampleState::KeyboardKeyTestControlled, false),
        (SampleState::KeyboardKeyTest, false),
        (SampleState::KeyboardOneColor, false),
    ];
    for language in Language::ALL {
        for (state, is_controlled) in states {
            let mut device = devices_in(state).remove(0);
            // The arrows have the longest names.
            if let Some(stored) = device.stored_keys.get_mut(&KeyLayer::Plain) {
                let changed = [79, 80, 81, 82, 98, 99].map(PartId);
                stored.works = changed.map(|part| (part, StoredWork::Reset)).into();
            }
            let mut app = app_in(WINDOW_MIN_SIZE, &device, false);
            app.worker(Msg::SetLanguage(language));
            for msg in steps_in(state) {
                app.worker(msg);
            }
            if !is_controlled {
                app.worker(Msg::ChangeControl(
                    device.key,
                    ControlChange::Source(Source::Device),
                ));
            }
            app.worker(Msg::SelectTab(KEYS_TAB));
            app.worker(Msg::ToggleHelp(HelpTopic::KeyTest));
            app.painted();
            let strings = app.strings();
            let has_roller = device.layout.is_some_and(|layout| !layout.unlit.is_empty());
            let says = |text: &str| app.texts().iter().any(|it| it.contains(text));
            assert_eq!(says(strings.key_test_roller_help), has_roller);
            assert_eq!(says(strings.key_test_play_help), has_roller);
            if language == Language::English {
                assert_eq!(says(UNTRIED), state == SampleState::KeyboardOneColor);
            }
            let names_more = app.texts().iter().any(|text| text.contains(", G1"));
            assert!(
                !names_more,
                "{language:?}, {state:?}: three names of a list"
            );
            let popup = app.program.root().open_popup().unwrap().rect();
            // With the real font it is higher than here by up to a sixteenth.
            let is_inside =
                popup.y >= popup.height / 16.0 && popup.bottom() <= WINDOW_MIN_SIZE.height;
            assert!(is_inside, "{language:?}, {state:?}: {popup:?}");
        }
    }
}

#[test]
fn profile_chosen_during_the_test_changes_who_tells_of_a_key() {
    let view = devices_in(SampleState::Keyboard).remove(0);
    let (a, key) = (PartId(4), view.key);
    let mut app = app_in(LARGE_WINDOW, &view, true);
    let lock = KeyAction::Keyboard(KeyboardFunction::ShortcutLock);
    for msg in [
        Msg::WindowVisible(true),
        Msg::WindowFocused(true),
        Msg::Profile(key, ProfileMsg::Add),
        Msg::ChangeControl(key, ControlChange::Key(a, Some(lock))),
        Msg::Profile(key, ProfileMsg::Choose(0)),
        Msg::SelectTab(KEYS_TAB),
        Msg::KeyTest(KeyTestMsg::Start),
    ] {
        app.worker(msg);
    }
    hear(&mut app, key, &[Heard::Down(G1), Heard::Up(G1)]);
    hear(&mut app, key, &[Heard::Down(a)]);
    assert_eq!(test_of(&app).tested().len(), 1, "Windows tells of A");

    app.worker(Msg::Profile(key, ProfileMsg::Choose(1)));
    hear(&mut app, key, &[Heard::Down(a), Heard::Up(a)]);
    assert_eq!(test_of(&app).tested().len(), 2, "G1 stays tested");

    // Nobody tells of G1 any more, but it was tested.
    app.worker(Msg::ChangeControl(
        key,
        ControlChange::Source(Source::Device),
    ));
    assert!(!is_dim(&app, "G1") && is_dim(&app, "G2"));
    send(&mut app, KeyTestMsg::Stop);
    let reason = "Only while MyGearPanel controls the keyboard: \
                  Profile, Wheel, Lock, G2, G3, G4 and 3 more.";
    assert!(app.shows(reason), "{:?}", app.texts());
}

#[test]
fn keys_read_after_the_start_of_the_test_count_by_their_work() {
    let view = keyboard();
    let mut unread = view.clone();
    unread.stored_keys.clear();
    let mut app = app_testing_in(LARGE_WINDOW, &unread);
    assert!(!is_dim(&app, "Caps Lock"));

    app.worker(Msg::DevicesChanged(vec![view]));

    assert!(is_dim(&app, "Caps Lock"));
}

#[test]
fn wheel_that_jumps_is_named_in_the_test_and_in_the_result() {
    let (mut app, device) = app_testing_k100(true);
    let strings = app.strings();
    let height = app.page_height();
    let told = |app: &TestApp| {
        let nodes = app.program.describe().nodes;
        nodes
            .iter()
            .any(|node| node.telling.name.starts_with("Wheel, jumps"))
    };

    hear(&mut app, device, &[1, -1, 1].map(Heard::Wheel));
    assert!(app.shows(strings.no_double_presses), "once is chance");
    hear(&mut app, device, &[-1, 1].map(Heard::Wheel));
    assert!(app.shows("Wheel jumps: right and left (2×)") && told(&app));
    assert_eq!(app.page_height(), height);
    hear(&mut app, device, &[Heard::Down(WHEEL), Heard::Up(WHEEL)]);
    assert!(told(&app), "also once it did everything");

    for key in [LOUDER, QUIETER, LOUDER, QUIETER, LOUDER] {
        tap_key(&mut app, key);
    }
    let both = "Wheel jumps: right and left (2×). \
                Volume roller jumps: quieter and louder (2×)";
    assert!(app.shows(both) && tells(&app, "Volume roller, jumps"));
    assert_eq!(app.page_height(), height);
    let urgent = app.program.describe().nodes.into_iter();
    let urgent = urgent.filter_map(|node| node.news);
    let urgent = urgent.filter(|news| news.tone == Tone::Urgent);
    let urgent: Vec<_> = urgent.map(|news| news.text).collect();
    let without_count = "Wheel jumps: right and left. \
                         Volume roller jumps: quieter and louder";
    assert_eq!(urgent, [without_count]);

    app.click(strings.end_key_test);
    assert!(app.shows(both));
    assert!(!app.shows(strings.no_key_typed_twice));
}

/// Tells whether the drawing says `told` of a key.
fn tells(app: &TestApp, told: &str) -> bool {
    let page = app.program.describe();
    let mut names = page.nodes.iter().map(|node| &node.telling.name);
    names.any(|name| name == told) || {
        let mut parts = page.nodes.iter().flat_map(|node| &node.telling.parts);
        parts.any(|part| part.name == told)
    }
}

#[test]
fn drawing_keeps_the_looks_of_the_test_until_a_key_is_picked() {
    let mut app = app_testing_in(LARGE_WINDOW, &keyboard());
    let strings = app.strings();
    tap(&mut app);
    tap(&mut app);
    let count = test_of(&app).total() - 3 - 1 - 6;
    let twice = format!("A, {}", strings.key_typed_twice);
    let unseen = format!("S, {}", strings.key_not_seen);
    assert!(tells(&app, &twice) && tells(&app, &unseen));
    let ends = |app: &TestApp, more: &str| {
        let texts = app.texts();
        let mut lines = texts.iter().filter(|it| it.starts_with("No press seen: "));
        lines.any(|line| line.ends_with(&format!("{more}.")) || line.ends_with(more))
    };

    app.click(strings.end_key_test);
    assert!(tells(&app, &twice) && tells(&app, &unseen));
    assert!(ends(&app, &(strings.more_keys_without_dot)(count)));

    let s = key_parts(&ALU104_LAYOUT).position(|key| key.id == PartId(22));
    app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Part(s.unwrap()))));
    assert!(!tells(&app, &twice) && !tells(&app, &unseen));
    assert!(ends(&app, &(strings.more_keys)(count)), "the result stays");
    app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Clear)));
    assert!(!tells(&app, &twice), "the looks do not come back");
}

/// Returns where the dots on the drawing are.
fn dots(app: &TestApp) -> Vec<Rect> {
    let painted = app.painted();
    let rects = painted.calls().iter().filter_map(|call| match call {
        DrawCall::FillRect { rect, .. } => Some(*rect),
        _ => None,
    });
    rects
        .filter(|rect| rect.width < 8.0 && (rect.width - rect.height).abs() < 0.1)
        .collect()
}

#[test]
fn key_with_other_work_has_a_dot_in_the_result_only_if_it_was_pressed() {
    // A does other work on the one, three keys on the other.
    let (k100, _) = app_testing_k100(true);
    for (mut app, changed) in [(k100, 1), (app_testing_in(LARGE_WINDOW, &keyboard()), 3)] {
        let strings = app.strings();
        assert_eq!(dots(&app), []);
        tap_key(&mut app, ScanCode::new(0x1F));
        let during = dots(&app);
        assert_eq!(during.len(), 1);

        app.click(strings.end_key_test);
        assert_eq!(dots(&app), during);

        app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Part(0))));
        assert_eq!(dots(&app).len(), changed);
    }
}

#[test]
fn drawing_says_the_same_of_every_key_after_the_end() {
    let all = |app: &TestApp| {
        let page = app.program.describe();
        let nodes = page.nodes.into_iter().map(|node| node.telling);
        let names = nodes.flat_map(|it| {
            let parts = it.parts.iter().map(|part| part.name.clone());
            parts.chain([it.name.clone()]).collect::<Vec<_>>()
        });
        let strings = app.strings();
        let found = [strings.key_not_seen, strings.key_cannot_be_tested];
        let mut names: Vec<_> = names
            .filter(|name| found.iter().any(|found| name.ends_with(found)))
            .collect();
        names.sort();
        names
    };
    let (k100, _) = app_testing_k100(true);
    for mut app in [k100, app_testing_in(LARGE_WINDOW, &keyboard())] {
        let during = all(&app);
        assert!(during.len() > 50);
        app.click(app.strings().end_key_test);
        assert_eq!(all(&app), during, "what the keys do is not told");
    }
}

#[test]
fn whole_result_is_in_view_below_the_drawing_that_stays() {
    let k100 = devices_in(SampleState::Keyboard).remove(0);
    for size in WINDOWS {
        let mut app = app_testing_in(size, &k100);
        app.click(app.strings().end_key_test);
        let mut last = app.texts().into_iter();
        let last = last.rfind(|text| text.starts_with("Only while MyGearPanel"));
        let line = place(&app, &last.unwrap());
        let view = app.program.root().regions().pop().unwrap();
        let view = view.scroll_view().unwrap();
        assert!(line.bottom() <= view.bottom(), "{size:?}");
    }
}

#[test]
fn keyboard_without_a_drawing_keeps_that_of_the_test_with_its_result() {
    let (mut app, device) = app_testing_k100(false);
    let strings = app.strings();
    let unseen = format!("S, {}", strings.key_not_seen);
    app.click(strings.end_key_test);
    assert!(tells(&app, &unseen));

    app.worker(Msg::ChangeControl(
        device,
        ControlChange::Source(Source::App),
    ));
    assert!(tells(&app, &unseen), "on the one where keys are picked too");
    let g = key_parts(&mygearpanel_devices::K100_LAYOUT).position(|key| key.id == PartId(4));
    app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Part(g.unwrap()))));
    assert!(!tells(&app, &unseen));
}

#[test]
fn result_names_every_key_that_typed_twice_with_its_count() {
    let mut app = app_testing_in(LARGE_WINDOW, &keyboard());
    // A to L: more keys than the line of a running test names.
    for key in (0x1E..=0x26).map(ScanCode::new) {
        tap_key(&mut app, key);
        tap_key(&mut app, key);
    }
    let names_last = |app: &TestApp| app.texts().iter().any(|text| text.contains("L (1×)"));
    assert!(!names_last(&app));

    app.click(app.strings().end_key_test);
    assert!(names_last(&app));
}
