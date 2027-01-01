//! Keys that the user holds on the keyboard go down on every drawing of one.

use std::time::Duration;

use mygearpanel_app::app::Msg;
use mygearpanel_app::sample::{SampleState, StoredMacroState, devices_in, steps_in};
use mygearpanel_ui::canvas::DrawCall;
use mygearpanel_ui::{HeldKey, InputEvent, ScanCode};

use super::TestApp;

const KEY_J: ScanCode = ScanCode::new(0x24);
const CAPS_LOCK: ScanCode = ScanCode::new(0x3A);

fn down(key: ScanCode) -> InputEvent {
    InputEvent::Held(HeldKey::Down(key))
}

fn up(key: ScanCode, after: Duration) -> InputEvent {
    InputEvent::Held(HeldKey::Up { key, after })
}

fn app_in(state: SampleState) -> TestApp {
    let mut app = TestApp::new(devices_in(state));
    for msg in steps_in(state) {
        app.worker(msg);
    }
    app.effects();
    app
}

/// Returns the top of every `label` that is painted.
fn tops(app: &TestApp, label: &str) -> Vec<f32> {
    let painted = app.painted();
    let calls = painted.calls().iter();
    let tops = calls.filter_map(|call| match call {
        DrawCall::Text { text, rect, .. } if &**text == label => Some(rect.y),
        _ => None,
    });
    tops.collect()
}

/// Tells whether the page has a drawing of a keyboard, also one that is scrolled away.
fn has_drawing(app: &TestApp) -> bool {
    app.shows("Caps") && app.shows("PgDn")
}

#[test]
fn held_key_is_down_on_every_drawing_of_a_keyboard() {
    let mut drawings = 0;
    // While a macro is recorded or the keys are tested, they go to that alone.
    let is_recording = SampleState::KeyboardStoredMacro(StoredMacroState::Recording);
    let states = SampleState::ALL.into_iter();
    let taken = [
        is_recording,
        SampleState::KeyboardKeyTest,
        SampleState::KeyboardKeyTestControlled,
    ];
    for state in states.filter(|state| !taken.contains(state)) {
        for tab in 0..6 {
            let mut app = app_in(state);
            if !app.can_send(&Msg::SelectTab(tab)) {
                continue;
            }
            app.worker(Msg::SelectTab(tab));
            app.effects();
            // A replay would end with the key.
            app.program.advance(Duration::from_secs(2));
            let before = tops(&app, "J");
            let is_drawn = has_drawing(&app);
            let next = app.program.next_picture();

            app.event(down(KEY_J));

            let by: Vec<f32> = tops(&app, "J")
                .iter()
                .zip(&before)
                .map(|(now, was)| now - was)
                .collect();
            let expected: &[f32] = if is_drawn { &[2.0] } else { &[] };
            assert_eq!(by, expected, "{state:?}, tab {tab}");
            assert_eq!(app.program.next_picture(), next, "no timer of its own");

            app.event(up(KEY_J, Duration::from_secs(1)));
            assert_eq!(tops(&app, "J"), before, "{state:?}, tab {tab}");
            assert_eq!(app.effects(), [], "the app hears of nothing");
            drawings += usize::from(is_drawn);
        }
    }
    assert!(drawings > 50, "{drawings}");
}

#[test]
fn held_key_is_down_on_the_drawing_but_not_on_its_sample_among_the_indicators() {
    let mut app = app_in(SampleState::KeyboardIndicators);
    let before = tops(&app, "Caps");
    assert_eq!(before.len(), 2);

    app.event(down(CAPS_LOCK));

    let after = tops(&app, "Caps");
    assert_eq!([after[0] - before[0], after[1] - before[1]], [2.0, 0.0]);
}

#[test]
fn held_key_stays_down_on_the_drawing_of_the_next_tab() {
    let mut app = app_in(SampleState::KeyboardControlled);
    app.event(down(KEY_J));

    app.worker(Msg::SelectTab(1));

    let held = tops(&app, "J");
    app.event(up(KEY_J, Duration::from_secs(1)));
    assert!(has_drawing(&app));
    assert_eq!(tops(&app, "J")[0] + 2.0, held[0]);
}
