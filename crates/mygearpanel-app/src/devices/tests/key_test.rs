//! Tests of a test of the keys of a keyboard that MyGearPanel controls: what the page hears, and
//! that the keys do nothing else.

use super::*;
use crate::key_test::KeyTestMsg;

const WHEEL_BUTTON: PartId = PartId(137);
const LOCK: PartId = PartId(114);

impl Harness {
    /// Tells the worker whether the keys of the keyboard are tested now, from its next turn on.
    fn test_keys(&self, is_tested: bool) {
        let command = Command::SetKeyTest(is_tested.then_some(KEPT_KEY));
        self.commands.send(command).unwrap();
    }

    /// Takes what the page heard of the keys since the last call, and expects no other message.
    fn take_heard(&self) -> Vec<InputEvent> {
        let heard = self.take_messages().into_iter().map(|msg| match msg {
            Msg::KeyTest(KeyTestMsg::Heard(KEPT_KEY, input, _)) => input,
            other => panic!("{other:?}"),
        });
        heard.collect()
    }
}

/// Starts a worker whose Caps Lock plays a macro, whose G2 presses Ctrl + C and whose G3 makes the
/// lights darker, as the wheel does. The keys are tested from two and a half seconds on.
fn tested_harness(dir: &TempDir) -> (Harness, Arc<Mutex<KeptState>>) {
    let (mut harness, state) = macro_harness(dir, &[]);
    let mut config = with_macros(&[(CAPS_LOCK, &format!("once {COPY}"))]);
    config.wheel = WheelAction::KeyBrightness;
    for (part, action) in [(G2, "key:ctrl+43"), (PartId(133), "dimmer_keys")] {
        config.keys.insert(part, parse_action(action).unwrap());
    }
    config.shortcuts = [Shortcut::WindowsKey].into();
    harness.send_control(config);
    harness.turn_at(Duration::from_millis(2200));
    harness.test_keys(true);
    harness.turn_at(Duration::from_millis(2500));
    harness.take_messages();
    harness.take_outputs();
    take_control_calls(&state);
    (harness, state)
}

/// Everything that only the driver hears of.
fn all_inputs() -> Vec<InputEvent> {
    let parts = [CAPS_LOCK, G1, G2, PartId(133), PROFILE, LOCK, WHEEL_BUTTON];
    let presses = parts.map(|part| [InputEvent::Down(part), InputEvent::Up(part)]);
    let mut inputs = presses.concat();
    inputs.extend([InputEvent::Wheel(2), InputEvent::Wheel(-1)]);
    inputs
}

#[test]
fn tested_keyboard_tells_the_page_and_does_nothing_else() {
    let dir = TempDir::new("key-test");
    let (mut harness, state) = tested_harness(&dir);
    let log = dir.0.join("log.txt");
    harness.worker.log_to(&log, LOG_LIMIT).unwrap();
    let log_before = fs::read_to_string(&log).unwrap();
    let inputs = all_inputs();
    let applied = state.lock().unwrap().applied.len();
    let locked_before = locked(&state);

    play(&mut harness, &state, &inputs, Duration::from_secs(3));
    for second in 4..8 {
        harness.turn_at(Duration::from_secs(second));
    }

    assert_eq!(harness.take_heard(), inputs, "the page hears all of it");
    assert_eq!(harness.take_outputs(), []);
    assert_eq!(take_control_calls(&state), [""; 0], "nothing is asked");
    assert_eq!(state.lock().unwrap().applied.len(), applied);
    assert_eq!(locked(&state), locked_before);
    assert_eq!(fs::read_to_string(&log).unwrap(), log_before);
}

#[test]
fn key_that_types_is_never_passed_on() {
    let dir = TempDir::new("key-test-typed");
    let (mut harness, state) = tested_harness(&dir);
    let inputs = [
        InputEvent::Typed(A),
        InputEvent::Released(A),
        InputEvent::Down(G1),
    ];

    play(&mut harness, &state, &inputs, Duration::from_secs(3));

    assert_eq!(harness.take_heard(), [InputEvent::Down(G1)]);
    assert!(!state.lock().unwrap().is_watched);
}

#[test]
fn press_elsewhere_or_late_is_not_passed_on() {
    type Prepare = fn(&mut Harness);
    let ways: [(&str, Prepare); 4] = [
        ("the focus is lost, but not yet reported", |harness| {
            harness.worker.environment.is_behind = true;
        }),
        ("the worker was busy", |harness| {
            harness.worker.environment.turn_time = LATE_EVENTS + Duration::from_millis(1);
        }),
        ("locked", |harness| {
            let command = Command::SetSession(SessionState::Locked);
            harness.commands.send(command).unwrap();
        }),
        ("from before the test", |harness| {
            harness.test_keys(false);
            harness.test_keys(true);
        }),
    ];
    for (way, prepare) in ways {
        let dir = TempDir::new("key-test-elsewhere");
        let (mut harness, state) = tested_harness(&dir);
        prepare(&mut harness);

        play(&mut harness, &state, &all_inputs(), Duration::from_secs(3));

        let messages = harness.take_messages().into_iter();
        // Only that the keys came up, without a time.
        let heard: Vec<Msg> = messages
            .filter(|msg| matches!(msg, Msg::KeyTest(_)))
            .collect();
        let is_up = |msg: &Msg| {
            let Msg::KeyTest(KeyTestMsg::Heard(KEPT_KEY, input, None)) = msg else {
                return false;
            };
            matches!(input, InputEvent::Up(_))
        };
        assert_eq!(heard.iter().filter(|msg| is_up(msg)).count(), 7, "{way}");
        assert_eq!(heard.len(), 7, "{way}");
        assert_eq!(harness.take_outputs(), [], "{way}");

        harness.worker.environment.is_behind = false;
        harness.worker.environment.turn_time = Duration::ZERO;
        let command = Command::SetSession(SessionState::Active);
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_secs(4));
        harness.take_messages();
        let press = [InputEvent::Down(G1)];
        play(&mut harness, &state, &press, Duration::from_secs(5));
        assert_eq!(harness.take_heard(), press, "{way}");
    }
}

#[test]
fn start_of_a_test_lets_go_of_held_keys_and_macros() {
    let dir = TempDir::new("key-test-start");
    let (mut harness, state) = tested_harness(&dir);
    harness.test_keys(false);
    harness.turn_at(Duration::from_millis(2600));
    let inputs = [
        InputEvent::Down(CAPS_LOCK),
        InputEvent::Down(G2),
        InputEvent::Wheel(1),
    ];
    play(&mut harness, &state, &inputs, Duration::from_secs(3));
    let mut outputs = harness.take_outputs();
    assert_ne!(keys_down(&outputs), [0_u16; 0]);
    let applied = state.lock().unwrap().applied.len();

    harness.test_keys(true);
    harness.turn_at(Duration::from_millis(3010));
    for second in 4..8 {
        harness.turn_at(Duration::from_secs(second));
    }

    let after = harness.take_outputs();
    let is_up = |output: &Output| matches!(output, Output::KeyUp(_));
    assert!(after.iter().all(is_up), "{after:?}");
    outputs.extend(after);
    assert_eq!(keys_down(&outputs), [0_u16; 0], "no key stays pressed");
    assert_eq!(state.lock().unwrap().applied.len(), applied, "the wheel");
    assert_eq!(harness.take_heard(), []);
}

#[test]
fn press_made_during_the_test_does_nothing_after_it() {
    // The last ones are more than one turn takes.
    for presses in [1, DRAIN_LIMIT] {
        for next in [None, Some(KEY)] {
            let dir = TempDir::new("key-test-queue");
            let (mut harness, state) = tested_harness(&dir);
            let applied = state.lock().unwrap().applied.len();
            let press = [
                InputEvent::Down(G2),
                InputEvent::Up(G2),
                InputEvent::Wheel(1),
            ];

            harness.commands.send(Command::SetKeyTest(next)).unwrap();
            let waiting = press.repeat(presses);
            play(&mut harness, &state, &waiting, Duration::from_secs(3));
            for second in 4..12 {
                harness.turn_at(Duration::from_secs(second));
            }

            assert_eq!(harness.take_outputs(), [], "{presses}, {next:?}");
            assert_eq!(state.lock().unwrap().applied.len(), applied);
            let heard = harness.take_messages().into_iter();
            let ups = heard.filter(|msg| matches!(msg, Msg::KeyTest(_)));
            assert_eq!(ups.count(), presses, "each key came up");

            let held = [InputEvent::Down(G2)];
            play(&mut harness, &state, &held, Duration::from_secs(20));
            assert_eq!(keys_down(&harness.take_outputs()), [0xA2, 0x43]);
        }
    }
}

#[test]
fn end_of_a_test_late_in_a_turn_keeps_no_later_press_from_its_work() {
    let dir = TempDir::new("key-test-late-end");
    let (mut harness, state) = tested_harness(&dir);
    harness.turn_at(Duration::from_secs(3));
    assert!(!harness.worker.looks_again());

    // As if the command came after the turn had read the events.
    harness.worker.set_key_test(None);
    assert!(harness.worker.looks_again());
    harness.turn_at(Duration::from_secs(4));
    assert!(!harness.worker.looks_again());

    let held = [InputEvent::Down(G2)];
    play(&mut harness, &state, &held, Duration::from_secs(5));
    assert_eq!(keys_down(&harness.take_outputs()), [0xA2, 0x43]);
}

#[test]
fn work_is_back_after_the_test() {
    let dir = TempDir::new("key-test-end");
    let (mut harness, state) = tested_harness(&dir);
    let held = [InputEvent::Down(G2)];
    play(&mut harness, &state, &held, Duration::from_secs(3));

    // The end of a test, a pause and a keyboard that is gone are the same for the worker.
    harness.test_keys(false);
    harness.turn_at(Duration::from_secs(4));
    harness.turn_at(Duration::from_secs(5));
    assert_eq!(harness.take_outputs(), [], "a held key waits for its press");
    let up = [InputEvent::Up(G2)];
    play(&mut harness, &state, &up, Duration::from_secs(6));
    assert_eq!(harness.take_outputs(), []);
    harness.take_messages();

    play(&mut harness, &state, &held, Duration::from_secs(7));
    assert_eq!(keys_down(&harness.take_outputs()), [0xA2, 0x43]);
    play(&mut harness, &state, &up, Duration::from_secs(8));
    assert_eq!(harness.take_outputs().len(), 2);
    assert_eq!(harness.take_heard(), []);

    // A test that waits for a keyboard that was away goes on with it.
    harness.test_keys(true);
    WayOut::ControlLost.take(&mut harness, &state);
    harness.take_messages();
    play(&mut harness, &state, &held, Duration::from_secs(60));
    assert_eq!(harness.take_heard(), held);
    assert_eq!(harness.take_outputs(), []);
}
