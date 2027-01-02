//! Tests of the keys of a controlled keyboard that work as a mouse: what Windows gets, and that
//! no button stays down without its key.

use super::*;

const LEFT_DOWN: Output = Output::ButtonDown(PointerButton::Left);
const LEFT_UP: Output = Output::ButtonUp(PointerButton::Left);
const PRESS: [InputEvent; 1] = [InputEvent::Down(G1)];
const RELEASE: [InputEvent; 1] = [InputEvent::Up(G1)];

/// Starts a worker whose G1 does `action` from two seconds on.
fn mouse_harness(dir: &TempDir, action: &str) -> (Harness, Arc<Mutex<KeptState>>) {
    let (mut harness, state) = controlled_harness(dir, WheelAction::Nothing);
    harness.send_control(with_key(G1, action));
    harness.turn_at(Duration::from_secs(2));
    (harness, state)
}

#[test]
fn k100_key_holds_a_mouse_button_until_it_comes_up() {
    for (action, button) in [
        ("mouse:left", PointerButton::Left),
        ("mouse:right", PointerButton::Right),
        ("mouse:middle", PointerButton::Middle),
        ("mouse:back", PointerButton::Back),
        ("mouse:forward", PointerButton::Forward),
    ] {
        let dir = TempDir::new("mouse-held");
        let (mut harness, state) = mouse_harness(&dir, action);

        play(&mut harness, &state, &PRESS, Duration::from_secs(3));
        assert_eq!(harness.take_outputs(), [Output::ButtonDown(button)]);
        harness.turn_at(Duration::from_secs(10));
        assert_eq!(harness.take_outputs(), [], "a drag goes on");
        play(&mut harness, &state, &RELEASE, Duration::from_secs(11));

        assert_eq!(harness.take_outputs(), [Output::ButtonUp(button)]);
    }
}

#[test]
fn mouse_button_is_let_go_on_lock_sleep_and_exit() {
    type End = fn(&mut Harness, &Mutex<KeptState>);
    let ends: [(&str, End); 9] = [
        ("lock", |harness, _| {
            harness.enter_session(SessionState::Locked, Duration::from_secs(4));
            assert_eq!(harness.take_outputs(), [], "Windows takes nothing then");
            harness.enter_session(SessionState::Active, Duration::from_secs(5));
        }),
        ("sleep", |harness, _| {
            harness.enter_session(SessionState::Asleep, Duration::from_secs(4));
            harness.enter_session(SessionState::Active, Duration::from_secs(5));
        }),
        ("exit", |harness, _| harness.worker.finish()),
        ("link", |harness, state| {
            state.lock().unwrap().gone = true;
            harness.turn_at(Duration::from_secs(4));
        }),
        ("lost control", |harness, state| {
            state.lock().unwrap().control_lost = true;
            harness.turn_at(Duration::from_secs(1) + SIGN_OF_LIFE);
        }),
        ("vendor app", |harness, _| {
            harness.icue().store(true, Ordering::SeqCst);
            harness.commands.send(Command::WindowShown).unwrap();
            harness.turn_at(Duration::from_secs(4));
        }),
        ("keyboard memory", |harness, _| {
            harness.set_control(false, WheelAction::Nothing);
            harness.turn_at(Duration::from_secs(4));
        }),
        ("profile", |harness, _| {
            let command = Command::SwitchProfile(KEPT_KEY, with_key(G1, "mute"));
            harness.commands.send(command).unwrap();
            harness.turn_at(Duration::from_secs(4));
        }),
        ("key test", |harness, _| {
            let command = Command::SetKeyTest(Some(KEPT_KEY));
            harness.commands.send(command).unwrap();
            harness.turn_at(Duration::from_secs(4));
        }),
    ];
    for (name, end) in ends {
        let dir = TempDir::new("mouse-ends");
        let (mut harness, state) = mouse_harness(&dir, "mouse:left");
        play(&mut harness, &state, &PRESS, Duration::from_secs(3));
        assert_eq!(harness.take_outputs(), [LEFT_DOWN]);

        end(&mut harness, &state);

        assert_eq!(harness.take_outputs(), [LEFT_UP], "{name}");
    }
}

#[test]
fn mouse_button_is_let_go_when_its_key_gets_other_work() {
    let dir = TempDir::new("mouse-other-work");
    let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
    harness.send_control(with_key(CAPS_LOCK, "mouse:left"));
    harness.turn_at(Duration::from_secs(2));
    let press = [InputEvent::Down(CAPS_LOCK)];
    play(&mut harness, &state, &press, Duration::from_secs(3));
    harness.take_outputs();

    harness.set_control(true, WheelAction::Nothing);
    harness.turn_at(Duration::from_secs(4));

    assert_eq!(harness.take_outputs(), [LEFT_UP]);
}

#[test]
fn held_mouse_button_follows_the_work_of_its_own_key_only() {
    for action in ["mouse:right", "mute"] {
        let dir = TempDir::new("mouse-changed-work");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let mut config = with_key(G1, "mouse:left");
        config.keys.extend(with_key(G2, "mouse:middle").keys);
        harness.send_control(config.clone());
        harness.turn_at(Duration::from_secs(2));
        for press in [InputEvent::Down(G1), InputEvent::Down(G2)] {
            play(&mut harness, &state, &[press], Duration::from_secs(3));
        }
        assert_eq!(
            harness.take_outputs(),
            [LEFT_DOWN, Output::ButtonDown(PointerButton::Middle)]
        );

        config.keys.extend(with_key(G1, action).keys);
        harness.send_control(config);
        harness.turn_at(Duration::from_secs(4));

        assert_eq!(harness.take_outputs(), [LEFT_UP], "{action}");
    }
}

#[test]
fn double_click_is_two_clicks() {
    let dir = TempDir::new("mouse-double");
    let (mut harness, state) = mouse_harness(&dir, "mouse:double_click");

    play(&mut harness, &state, &PRESS, Duration::from_secs(3));
    harness.turn_at(Duration::from_secs(10));
    play(&mut harness, &state, &RELEASE, Duration::from_secs(11));

    assert_eq!(
        harness.take_outputs(),
        [LEFT_DOWN, LEFT_UP, LEFT_DOWN, LEFT_UP]
    );
}

#[test]
fn double_click_is_one_of_the_main_button() {
    let dir = TempDir::new("mouse-double-swapped");
    let (mut harness, state) = mouse_harness(&dir, "mouse:double_click");
    harness.worker.environment.has_swapped_buttons = true;

    play(&mut harness, &state, &PRESS, Duration::from_secs(3));

    let right = PointerButton::Right;
    let click = [Output::ButtonDown(right), Output::ButtonUp(right)];
    assert_eq!(harness.take_outputs(), click.repeat(2));
}

#[test]
fn double_click_does_nothing_while_its_button_is_held() {
    let dir = TempDir::new("mouse-double-held");
    let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
    let mut config = with_key(G1, "mouse:left");
    let double_click = parse_action("mouse:double_click").unwrap();
    config.keys.insert(G2, double_click);
    harness.send_control(config);
    harness.turn_at(Duration::from_secs(2));
    play(&mut harness, &state, &PRESS, Duration::from_secs(3));
    assert_eq!(harness.take_outputs(), [LEFT_DOWN]);

    let other = [InputEvent::Down(G2), InputEvent::Up(G2)];
    play(&mut harness, &state, &other, Duration::from_secs(4));
    assert_eq!(harness.take_outputs(), [], "the drag goes on");
    play(&mut harness, &state, &RELEASE, Duration::from_secs(5));
    assert_eq!(harness.take_outputs(), [LEFT_UP]);
    play(&mut harness, &state, &other, Duration::from_secs(6));

    assert_eq!(harness.take_outputs(), [LEFT_DOWN, LEFT_UP].repeat(2));
}

#[test]
fn wheel_turns_one_step_for_a_press_however_long() {
    for (action, step) in [
        ("mouse:wheel_up", Output::Scroll(1)),
        ("mouse:wheel_down", Output::Scroll(-1)),
        ("mouse:wheel_left", Output::ScrollSideways(-1)),
        ("mouse:wheel_right", Output::ScrollSideways(1)),
    ] {
        let dir = TempDir::new("mouse-wheel");
        let (mut harness, state) = mouse_harness(&dir, action);

        play(&mut harness, &state, &PRESS, Duration::from_secs(3));
        harness.turn_at(Duration::from_secs(10));
        play(&mut harness, &state, &RELEASE, Duration::from_secs(11));

        assert_eq!(harness.take_outputs(), [step], "{action}");
    }
}
