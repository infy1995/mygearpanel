//! Tests of the worker with a keyboard that stores the colors of its keys.

use super::*;
use crate::devices::key_colors::KeyColorChange;

const A: PartId = PartId(4);
const B: PartId = PartId(5);
const C: PartId = PartId(6);
const DARK: RgbColor = RgbColor::new(0, 0, 0);
const RED: RgbColor = RgbColor::new(0xFF, 0, 0);
const BLUE: RgbColor = RgbColor::new(0, 0, 0xFF);

// What the keyboard is asked for. A light is read before it is sent, for its color or
// for the switch to the key colors, and after that.
const LIGHT: &[&str] = &["read", "apply", "read"];
const SWITCH: &[&str] = &["read", "apply", "read"];
const LIGHT_THEN_TABLE: &[&str] = &["read", "apply", "read", "change key colors"];
const TABLE_THEN_LIGHT: &[&str] = &["change key colors", "read", "apply", "read"];
// The brightness of the key colors, whose own color nobody sees.
const TABLE_THEN_BRIGHTNESS: &[&str] = &["change key colors", "apply", "read"];
const TABLE_THEN_SWITCH: &[&str] = &["change key colors", "read", "apply", "read"];

/// Commands that wait together, what they ask the keyboard for, each change of its
/// colors, and its light at the end.
type Merged<'a> = (
    Vec<Command>,
    &'a [&'a str],
    &'a [&'a [(PartId, RgbColor)]],
    &'a str,
);

/// Brings a worker and its keyboard into the state of a test.
type Prepare<'a> = &'a dyn Fn(&mut Harness, &Mutex<SleeperState>);

fn colors(pairs: &[(PartId, RgbColor)]) -> KeyColors {
    pairs.iter().copied().collect()
}

/// Returns the command that gives the keys in `pairs` their colors.
fn color(pairs: &[(PartId, RgbColor)], turns_on: bool) -> Command {
    Command::ChangeKeyColors {
        device: SLEEPER_KEY,
        colors: colors(pairs),
        turns_on,
    }
}

/// Returns what the button "Turn on" sends.
fn turn_on() -> Command {
    color(&[], true)
}

fn light(text: &str) -> Command {
    Command::Apply(SLEEPER_KEY, stored_light(text))
}

/// Starts a worker like [`light_harness`] with a keyboard whose keys are dark.
fn key_harness(dir: &TempDir, light: &str) -> (Harness, Arc<Mutex<SleeperState>>) {
    key_harness_on(Connection::Wireless, dir, light)
}

fn key_harness_on(
    connection: Connection,
    dir: &TempDir,
    light: &str,
) -> (Harness, Arc<Mutex<SleeperState>>) {
    let state = Arc::new(Mutex::new(SleeperState {
        percent: 80,
        light: Some(light.parse().unwrap()),
        key_colors: Some(colors(&[(A, DARK), (B, DARK), (C, DARK)])),
        schedule: Some(OFTEN),
        ..SleeperState::default()
    }));
    let mut harness = Harness::new(&dir.file(), SettingsStore::load(&dir.file()).content);
    harness.will_find(vec![FakeSleeper::boxed(connection, &state)]);
    harness.worker.start(harness.start);
    harness.turn_at(Duration::ZERO);
    take_requests(&state);
    (harness, state)
}

impl Harness {
    /// Sends all `commands` before the turn at `second`, so they wait together.
    pub(super) fn send_at(&mut self, commands: impl IntoIterator<Item = Command>, second: u64) {
        for command in commands {
            self.commands.send(command).unwrap();
        }
        self.turn_at_second(second);
    }

    /// Returns the answers to changes since the last call. The device lists stay.
    fn take_answers(&self) -> Vec<String> {
        let mut messages = self.messages.lock().unwrap();
        let answers = messages.iter().filter_map(answer).collect();
        messages.retain(|msg| answer(msg).is_none());
        answers
    }
}

/// Returns `msg` as a text if it answers a change.
fn answer(msg: &Msg) -> Option<String> {
    match msg {
        Msg::KeyColorsTaken(SLEEPER_KEY, colors) => {
            Some(format!("colors of {}", colors.iter().count()))
        }
        Msg::KeyColorsRefused(SLEEPER_KEY, colors) => {
            Some(format!("refused colors of {}", colors.iter().count()))
        }
        Msg::SettingTaken(SLEEPER_KEY, Setting::StoredLight(light)) => Some(light.to_string()),
        Msg::ApplyFailed(failure) => {
            assert_eq!(failure.device, SLEEPER_KEY);
            let what = match (failure.action, failure.setting) {
                (FailedAction::ChangeKeyColors, None) => "colors",
                (FailedAction::Apply, Some(SettingKind::StoredLight)) => "light",
                other => panic!("unexpected failure: {other:?}"),
            };
            Some(format!("{what} failed: {:?}", failure.reason))
        }
        _ => None,
    }
}

/// Returns at which of the `seconds` the key colors were read.
fn table_reads(
    harness: &mut Harness,
    state: &Mutex<SleeperState>,
    seconds: impl IntoIterator<Item = u64>,
) -> Vec<u64> {
    take_requests(state);
    let mut reads = Vec::new();
    for at in seconds {
        harness.turn_at_second(at);
        let requests = take_requests(state);
        reads.extend(
            requests
                .iter()
                .filter(|it| **it == "key colors")
                .map(|_| at),
        );
    }
    reads
}

#[test]
fn key_colors_are_read_once_each_time_their_page_comes_into_view() {
    let dir = TempDir::new("keys-view");
    let (mut harness, state) = key_harness(&dir, "on snow 100 3 - rainbow");
    // Neither on connect with a hidden window nor on another tab of the page.
    harness.show(Shown::Device(SLEEPER_KEY));
    assert_eq!(table_reads(&mut harness, &state, 1..=9), [0_u64; 0]);
    assert_eq!(harness.sleeper_view().key_colors, None);

    harness.look_at_light(true, 10);

    let stored = state.lock().unwrap().key_colors.clone();
    assert_eq!(harness.sleeper_view().key_colors, stored);
    let count = |requests: Vec<_>| requests.iter().filter(|it| **it == "key colors").count();
    assert_eq!(count(take_requests(&state)), 1);
    // The light is followed meanwhile, the key colors are not.
    assert_eq!(table_reads(&mut harness, &state, 11..=60), [0_u64; 0]);

    // Changed elsewhere while the user was at another window.
    harness.look_at_light(false, 61);
    state.lock().unwrap().key_colors = Some(colors(&[(A, RED)]));
    assert_eq!(table_reads(&mut harness, &state, 62..=70), [0_u64; 0]);
    harness.look_at_light(true, 71);
    assert_eq!(count(take_requests(&state)), 1);
    assert_eq!(harness.sleeper_view().key_colors, Some(colors(&[(A, RED)])));
}

#[test]
fn view_that_comes_and_goes_while_the_worker_is_busy_costs_one_read() {
    let dir = TempDir::new("keys-flicker");
    let (mut harness, state) = key_harness(&dir, "on snow 100 3 - rainbow");
    let look = |device| Command::SetStoredLightInView(device);

    harness.send_at(
        [look(Some(SLEEPER_KEY)), look(None), look(Some(SLEEPER_KEY))],
        1,
    );
    assert_eq!(take_requests(&state), ["key colors"]);
    harness.send_at([look(None), look(Some(SLEEPER_KEY)), look(None)], 2);
    assert_eq!(take_requests(&state), [""; 0]);
}

#[test]
fn key_colors_are_read_on_waking_only_in_view_and_kept_meanwhile() {
    for is_in_view in [true, false] {
        let dir = TempDir::new("keys-wake");
        let (mut harness, state) = key_harness(&dir, "on snow 100 3 - rainbow");
        harness.look_at_light(true, 1);
        harness.look_at_light(is_in_view, 2);
        let before = harness.sleeper_view().key_colors;
        assert!(before.is_some());
        fall_asleep_at(&mut harness, &state, Duration::from_secs(3));
        assert_eq!(harness.sleeper_view().key_colors, before);
        {
            let mut state = state.lock().unwrap();
            state.is_silent = false;
            state.key_colors = Some(colors(&[(A, BLUE)]));
        }
        report(&state, DeviceEvent::Connected);

        let reads = table_reads(&mut harness, &state, [20]);

        let expected = if is_in_view {
            (vec![20], Some(colors(&[(A, BLUE)])))
        } else {
            (vec![], before)
        };
        assert_eq!((reads, harness.sleeper_view().key_colors), expected);
    }
}

#[test]
fn key_colors_in_view_are_not_read_when_another_device_is_found() {
    let dir = TempDir::new("keys-other-found");
    let (mut harness, state) = key_harness(&dir, "on snow 100 3 - rainbow");
    harness.look_at_light(true, 1);
    take_requests(&state);

    harness.will_find(vec![kept_keyboard(&Arc::default())]);
    harness.device_arrives_at(Duration::from_secs(2));

    assert_eq!(harness.kept_view().connection, Some(Connection::Wired));
    assert!(!take_requests(&state).contains(&"key colors"));
}

#[test]
fn key_colors_are_read_when_a_keyboard_is_found_while_its_page_is_in_view() {
    let dir = TempDir::new("keys-found");
    let (mut harness, state) = key_harness(&dir, "on snow 100 3 - rainbow");
    state
        .lock()
        .unwrap()
        .events
        .push_back(Err(Error::Disconnected));
    harness.send_at([Command::SetStoredLightInView(Some(SLEEPER_KEY))], 1);
    assert_eq!(harness.sleeper_view().connection, None);
    take_requests(&state);

    harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);
    harness.device_arrives_at(Duration::from_secs(20));

    assert_eq!(
        harness.sleeper_view().connection,
        Some(Connection::Wireless)
    );
    let requests = take_requests(&state);
    assert_eq!(requests.iter().filter(|it| **it == "key colors").count(), 1);
    assert!(harness.sleeper_view().key_colors.is_some());
}

#[test]
fn key_colors_stay_on_bluetooth_and_are_not_asked_for() {
    let dir = TempDir::new("keys-bluetooth");
    let (mut harness, state) = key_harness(&dir, "on snow 100 3 - rainbow");
    harness.look_at_light(true, 1);
    let before = harness.sleeper_view().key_colors;
    assert!(before.is_some());
    take_requests(&state);

    harness.will_find(vec![FakeSleeper::boxed(Connection::Bluetooth, &state)]);
    harness.device_arrives_at(Duration::from_secs(2));
    harness.look_at_light(false, 3);
    harness.look_at_light(true, 4);

    let view = harness.sleeper_view();
    assert_eq!(view.connection, Some(Connection::Bluetooth));
    assert_eq!(view.key_colors, before);
    assert!(!take_requests(&state).contains(&"key colors"));
}

#[test]
fn silent_keyboard_counts_as_not_connected_when_its_key_colors_are_read() {
    let dir = TempDir::new("keys-silent");
    let (mut harness, state) = key_harness(&dir, "on snow 100 3 - rainbow");
    state.lock().unwrap().is_silent = true;

    harness.look_at_light(true, 1);

    assert_eq!(take_requests(&state), ["key colors"]);
    harness.assert_waits_for_sleeper(1);
}

#[test]
fn chosen_key_colors_are_backed_up_and_written_before_the_light() {
    let dir = TempDir::new("keys-change");
    let (mut harness, state) = key_harness(&dir, "on wave 60 4 left rainbow");
    state.lock().unwrap().stored = Some(STORED);
    harness.worker.set_backup_folder(dir.0.clone());

    harness.send_at([color(&[(A, RED), (B, BLUE)], true)], 1);

    // The light is read before the change of it, and what it became after that.
    assert_eq!(
        take_requests(&state),
        ["backup", "change key colors", "read", "apply", "read"]
    );
    let shown = "on key_colors 60 4 - rainbow";
    harness.assert_light(shown);
    assert_eq!(harness.take_answers(), ["colors of 2", shown]);
    let expected = colors(&[(A, RED), (B, BLUE), (C, DARK)]);
    assert_eq!(state.lock().unwrap().key_colors, Some(expected));

    // The next change needs no backup, and nothing of the light.
    harness.send_at([color(&[(C, RED)], true)], 2);
    assert_eq!(take_requests(&state), ["change key colors", "read"]);
    assert_eq!(harness.take_answers(), ["colors of 1", shown]);
}

#[test]
fn taken_key_colors_are_in_the_list_before_the_answer() {
    let dir = TempDir::new("keys-list");
    let (mut harness, _state) = key_harness(&dir, "on key_colors 60 4 - rainbow");
    harness.look_at_light(true, 1);
    harness.take_messages();

    harness.send_at([color(&[(B, RED)], true)], 2);

    let messages = harness.take_messages();
    let [Msg::DevicesChanged(views), Msg::KeyColorsTaken(..), ..] = &messages[..] else {
        panic!("unexpected messages: {messages:?}");
    };
    let expected = colors(&[(A, DARK), (B, RED), (C, DARK)]);
    assert_eq!(views[0].key_colors, Some(expected));
}

#[test]
fn light_is_sent_by_what_the_keyboard_shows_after_the_table() {
    let shown = "on key_colors 60 4 - rainbow";
    for (before, fn_light, is_sent) in [
        (shown, None, false),
        // Changed with Fn meanwhile, which nothing told.
        (shown, Some("on snow 60 4 - rainbow"), true),
        (shown, Some("off key_colors 60 4 - rainbow"), true),
        ("on snow 60 4 - rainbow", Some(shown), false),
    ] {
        let dir = TempDir::new("keys-fn");
        let (mut harness, state) = key_harness(&dir, before);
        state.lock().unwrap().fn_light = fn_light.map(|light| light.parse().unwrap());

        harness.send_at([color(&[(A, RED)], true)], 1);

        let requests = take_requests(&state);
        assert_eq!(
            requests.contains(&"apply"),
            is_sent,
            "{before} {fn_light:?}"
        );
        assert_eq!(harness.take_answers(), ["colors of 1", shown]);
        harness.assert_light(shown);
    }
}

#[test]
fn turning_on_alone_keeps_the_light_but_its_effect_and_touches_no_table() {
    let saved = "on wave 100 3 right 00ccff";
    for (before, saved, expected) in [
        (
            "on wave 40 5 left rainbow",
            "",
            "on key_colors 40 5 - rainbow",
        ),
        (
            "on wave 40 5 left 00ccff",
            saved,
            "on key_colors 40 5 - 00ccff",
        ),
        // Nobody knows the color.
        (
            "on wave 40 5 left 00ccff",
            "",
            "on key_colors 40 5 - rainbow",
        ),
        (
            "off wave 40 5 left 00ccff",
            saved,
            "on key_colors 40 5 - 00ccff",
        ),
        // It shows them already, so nothing is sent.
        (
            "on key_colors 40 5 - 00ccff",
            "",
            "on key_colors 40 5 - unknown",
        ),
    ] {
        let dir = TempDir::new("keys-turn-on");
        if !saved.is_empty() {
            let line = format!("0c45:80cc.stored_light = {saved}\n");
            fs::write(dir.file(), line).unwrap();
        }
        let (mut harness, state) = key_harness(&dir, before);

        harness.send_at([turn_on()], 1);

        let is_sent = !before.starts_with("on key_colors");
        let requests: &[_] = if is_sent {
            &["read", "apply", "read"]
        } else {
            &["read"]
        };
        assert_eq!(take_requests(&state), requests, "{before}");
        assert_eq!(harness.take_answers(), [expected]);
        harness.assert_light(expected);
        harness.worker.finish();
        assert_eq!(harness.light_on_disk(), Some(stored_light(expected)));
    }
}

#[test]
fn undo_changes_the_colors_and_never_the_light() {
    let dir = TempDir::new("keys-undo");
    let (mut harness, state) = key_harness(&dir, "on wave 60 4 left rainbow");

    harness.send_at([color(&[(A, RED)], false)], 1);

    assert_eq!(take_requests(&state), ["change key colors"]);
    assert_eq!(harness.take_answers(), ["colors of 1"]);
    harness.assert_light("on wave 60 4 left rainbow");
}

#[test]
fn failed_key_colors_send_no_light_and_are_read_again_in_view() {
    for is_in_view in [true, false] {
        let dir = TempDir::new("keys-failed");
        let (mut harness, state) = key_harness(&dir, "on wave 60 4 left rainbow");
        harness.look_at_light(true, 1);
        harness.look_at_light(is_in_view, 2);
        harness.take_messages();
        take_requests(&state);
        state.lock().unwrap().key_colors_error = Some(odd_reply());

        harness.send_at([color(&[(A, RED)], true)], 3);

        let expected: &[_] = if is_in_view {
            &["change key colors", "key colors"]
        } else {
            &["change key colors"]
        };
        assert_eq!(take_requests(&state), expected);
        // The keyboard may have taken them all the same.
        let shown = harness.last_view_for(SLEEPER_KEY);
        let shown = shown.and_then(|view| view.key_colors?.color(A));
        assert_eq!(shown, is_in_view.then_some(RED));
        assert_eq!(
            harness.take_answers(),
            ["refused colors of 1", "colors failed: Protocol"]
        );
    }
}

#[test]
fn failed_light_is_over_when_it_was_made_all_the_same() {
    let dir = TempDir::new("light-made");
    let (mut harness, state) = key_harness(&dir, "on wave 60 4 left rainbow");
    state.lock().unwrap().light_error = Some(odd_reply());

    harness.send_at([light("on wave 80 4 left rainbow")], 1);

    let messages = harness.take_messages();
    assert_eq!(failures(&messages).len(), 1);
    assert_eq!(ended(&messages), failures(&messages));
}

#[test]
fn failed_key_colors_and_light_are_over_once_they_work() {
    let dir = TempDir::new("keys-over");
    let (mut harness, state) = key_harness(&dir, "on wave 60 4 left rainbow");
    state.lock().unwrap().key_colors_error = Some(odd_reply());
    harness.send_at([color(&[(A, RED)], false)], 1);
    let colors_failed = failures(&harness.take_messages());
    state.lock().unwrap().is_silent = true;
    harness.send_at([light("on wave 80 4 left rainbow")], 2);
    let light_failed = failures(&harness.take_messages());
    state.lock().unwrap().is_silent = false;
    // Meanwhile somebody turned the colors on at the keyboard.
    let Setting::StoredLight(shown) = stored_light("on key_colors 60 4 - rainbow") else {
        unreachable!("it is a light");
    };
    state.lock().unwrap().light = Some(shown);
    report(&state, DeviceEvent::Connected);
    harness.turn_at_second(3);
    take_requests(&state);

    harness.send_at([turn_on()], 4);
    let after_light = ended(&harness.take_messages());
    let requests = take_requests(&state);
    harness.send_at([color(&[(A, RED)], false)], 5);
    let after_colors = ended(&harness.take_messages());

    assert_eq!((colors_failed.len(), light_failed.len()), (1, 1));
    assert_eq!(requests, ["read"], "nothing to change");
    assert_eq!(after_light, light_failed);
    assert_eq!(after_colors, colors_failed);
}

#[test]
fn keyboard_that_falls_asleep_during_a_change_is_asked_nothing_more() {
    let dir = TempDir::new("keys-asleep");
    let (mut harness, state) = key_harness(&dir, "on wave 60 4 left rainbow");
    harness.look_at_light(true, 1);
    harness.take_messages();
    take_requests(&state);
    {
        let mut state = state.lock().unwrap();
        state.key_colors_error = Some(Error::Timeout);
        state.sleeps_after_change = true;
    }

    harness.send_at([color(&[(A, RED)], true)], 2);

    // Not sent a second time either: the driver has done that.
    assert_eq!(take_requests(&state), ["change key colors"]);
    harness.assert_waits_for_sleeper(1);
    assert_eq!(
        harness.take_answers(),
        ["refused colors of 1", "colors failed: TimedOut"]
    );
}

#[test]
fn taken_key_colors_are_told_although_the_light_failed() {
    // The light is not taken, then the keyboard falls asleep before it is read.
    for (falls_asleep, requests, reason) in [
        (
            false,
            &["change key colors", "read", "apply", "read"][..],
            "Protocol",
        ),
        (true, &["change key colors", "read"], "TimedOut"),
    ] {
        let dir = TempDir::new("keys-light-failed");
        let (mut harness, state) = key_harness(&dir, "on wave 60 4 left rainbow");
        {
            let mut state = state.lock().unwrap();
            state.sleeps_after_change = falls_asleep;
            state.light_error = Some(odd_reply());
        }

        harness.send_at([color(&[(A, RED)], true)], 1);

        assert_eq!(take_requests(&state), requests);
        assert_eq!(
            harness.take_answers(),
            ["colors of 1".to_owned(), format!("light failed: {reason}")]
        );
        let is_connected = harness.worker.slots[0].connected;
        assert_eq!(is_connected, !falls_asleep);
    }
}

#[test]
fn change_of_key_colors_is_refused_before_anything_is_sent() {
    let light = "on wave 60 4 left rainbow";
    let sleeps = |harness: &mut Harness, state: &Mutex<SleeperState>| {
        fall_asleep_at(harness, state, Duration::from_secs(1));
    };
    let has_no_backup = |_: &mut Harness, state: &Mutex<SleeperState>| {
        state.lock().unwrap().stored = Some(STORED);
    };
    let cases: [(Connection, Prepare<'_>, &str); 3] = [
        (Connection::Wireless, &sleeps, "NotConnected"),
        (Connection::Bluetooth, &|_, _| {}, "Unsupported"),
        (Connection::Wireless, &has_no_backup, "NoBackup"),
    ];
    for (connection, prepare, reason) in cases {
        for (command, what) in [(color(&[(A, RED)], true), "colors"), (turn_on(), "light")] {
            let dir = TempDir::new("keys-refused");
            let (mut harness, state) = key_harness_on(connection, &dir, light);
            prepare(&mut harness, &state);
            take_requests(&state);
            harness.take_messages();

            harness.send_at([command], 2);

            let requests = take_requests(&state);
            let is_change = |it: &&str| ["change key colors", "apply"].contains(it);
            assert!(!requests.iter().any(is_change), "{requests:?}");
            let refused = (what == "colors").then(|| "refused colors of 1".to_owned());
            let failed = format!("{what} failed: {reason}");
            let expected: Vec<_> = refused.into_iter().chain([failed]).collect();
            assert_eq!(harness.take_answers(), expected);
            assert!(harness.worker.slots[0].device.is_some(), "handle kept");
        }
    }
}

#[test]
fn key_colors_of_a_keyboard_without_them_are_unsupported_and_never_read() {
    let dir = TempDir::new("keys-none");
    let (mut harness, state) = light_harness(&dir, "on snow 100 3 - rainbow");
    harness.look_at_light(true, 1);
    take_requests(&state);
    harness.take_messages();

    harness.send_at([color(&[(A, RED)], true)], 2);
    harness.send_at([turn_on()], 3);

    assert_eq!(take_requests(&state), [""; 0]);
    let expected = [
        "refused colors of 1",
        "colors failed: Unsupported",
        "light failed: Unsupported",
    ];
    assert_eq!(harness.take_answers(), expected);
}

#[test]
fn key_colors_of_a_device_that_is_not_known_are_not_connected() {
    let dir = TempDir::new("keys-unknown");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());

    harness.send_at([color(&[(A, RED)], true), turn_on()], 1);
    harness.send_at([turn_on()], 2);

    let expected = [
        "refused colors of 1",
        "colors failed: NotConnected",
        "light failed: NotConnected",
    ];
    assert_eq!(harness.take_answers(), expected);
}

/// Sends the `commands` of every case at once to a keyboard that shows
/// "on wave 60 4 left rainbow", and checks what it is asked for, which colors it gets
/// and its light at the end.
fn assert_merged(cases: &[Merged<'_>]) {
    for (commands, requests, changed, light) in cases {
        let dir = TempDir::new("keys-queue");
        let (mut harness, state) = key_harness(&dir, "on wave 60 4 left rainbow");

        harness.send_at(commands.clone(), 1);

        assert_eq!(take_requests(&state), *requests, "{commands:?}");
        let changed: Vec<_> = changed.iter().map(|pairs| colors(pairs)).collect();
        assert_eq!(
            state.lock().unwrap().changed_colors,
            changed,
            "{commands:?}"
        );
        harness.assert_light(light);
    }
}

#[test]
fn waiting_light_and_key_colors_become_what_was_asked_for_last() {
    let red = || color(&[(A, RED)], true);
    let snow = || light("on snow 80 2 - rainbow");
    let wave = || light("on wave 20 3 right rainbow");
    let bright = "on key_colors 80 4 - rainbow";
    let dim = "on key_colors 20 4 - rainbow";

    assert_merged(&[
        // An effect, or a brightness, after colors.
        (
            vec![red(), snow()],
            TABLE_THEN_LIGHT,
            &[&[(A, RED)]],
            "on snow 80 2 - rainbow",
        ),
        (
            vec![red(), light(dim)],
            TABLE_THEN_BRIGHTNESS,
            &[&[(A, RED)]],
            dim,
        ),
        // Colors after an effect: only its brightness is left of it.
        (
            vec![snow(), red()],
            TABLE_THEN_SWITCH,
            &[&[(A, RED)]],
            bright,
        ),
        (
            vec![red(), snow(), color(&[(B, BLUE)], true)],
            TABLE_THEN_SWITCH,
            &[&[(A, RED), (B, BLUE)]],
            bright,
        ),
        (
            vec![light(dim), red(), color(&[(A, BLUE)], true)],
            TABLE_THEN_SWITCH,
            &[&[(A, BLUE)]],
            dim,
        ),
        // The button "Turn on".
        (vec![snow(), turn_on()], SWITCH, &[], bright),
        (
            vec![turn_on(), snow()],
            LIGHT,
            &[],
            "on snow 80 2 - rainbow",
        ),
        (
            vec![snow(), red(), wave(), turn_on()],
            TABLE_THEN_SWITCH,
            &[&[(A, RED)]],
            dim,
        ),
    ]);
}

#[test]
fn waiting_key_colors_are_merged_and_undo_changes_no_wish() {
    let red = || color(&[(A, RED)], true);
    let undo = || color(&[(A, DARK)], false);
    let snow = || light("on snow 80 2 - rainbow");
    let shown = "on key_colors 60 4 - rainbow";

    assert_merged(&[
        (
            vec![
                color(&[(A, RED), (B, RED)], true),
                color(&[(B, BLUE), (C, BLUE)], true),
            ],
            TABLE_THEN_SWITCH,
            &[&[(A, RED), (B, BLUE), (C, BLUE)]],
            shown,
        ),
        (
            vec![red(), undo()],
            TABLE_THEN_SWITCH,
            &[&[(A, DARK)]],
            shown,
        ),
        (
            vec![undo(), red()],
            TABLE_THEN_SWITCH,
            &[&[(A, RED)]],
            shown,
        ),
        (
            vec![snow(), undo()],
            LIGHT_THEN_TABLE,
            &[&[(A, DARK)]],
            "on snow 80 2 - rainbow",
        ),
        (
            vec![red(), snow(), undo()],
            LIGHT_THEN_TABLE,
            &[&[(A, DARK)]],
            "on snow 80 2 - rainbow",
        ),
    ]);
}

#[test]
fn brightness_of_a_replaced_light_is_sent_although_the_key_colors_are_shown() {
    let dir = TempDir::new("keys-brightness");
    let (mut harness, state) = key_harness(&dir, "on key_colors 60 4 - rainbow");

    harness.send_at(
        [
            light("on key_colors 20 4 - rainbow"),
            color(&[(A, RED)], true),
        ],
        1,
    );

    assert!(take_requests(&state).contains(&"apply"));
    harness.assert_light("on key_colors 20 4 - rainbow");
}

#[test]
fn waiting_changes_of_other_devices_and_settings_stay() {
    let dir = TempDir::new("keys-others");
    let (mut harness, _state) = key_harness(&dir, "on wave 60 4 left rainbow");
    let sleep = Setting::Sleep(mygearpanel_core::SleepTime::NEVER);
    let snow = stored_light("on snow 80 2 - rainbow");
    let waiting = |pairs, turns_on| {
        Change::KeyColors(KeyColorChange {
            colors: colors(pairs),
            turns_on,
            brightness: None,
        })
    };

    // Another setting of the keyboard, then a light and colors of another device.
    harness.worker.queue(color(&[(A, RED)], true));
    harness.worker.queue(Command::Apply(SLEEPER_KEY, sleep));
    let expected = [
        (SLEEPER_KEY, waiting(&[(A, RED)], true)),
        (SLEEPER_KEY, Change::Setting(sleep)),
    ];
    assert_eq!(harness.worker.pending, expected);
    harness.worker.queue(color(&[(B, BLUE)], false));
    harness.worker.queue(Command::Apply(KEY, snow));
    harness.worker.queue(Command::ChangeKeyColors {
        device: KEY,
        colors: colors(&[(C, BLUE)]),
        turns_on: false,
    });
    let expected = [
        (SLEEPER_KEY, Change::Setting(sleep)),
        (SLEEPER_KEY, waiting(&[(A, RED), (B, BLUE)], true)),
        (KEY, Change::Setting(snow)),
        (KEY, waiting(&[(C, BLUE)], false)),
    ];
    assert_eq!(harness.worker.pending, expected);
    // Nor does the wish of one device take the light of another.
    harness.worker.queue(turn_on());
    assert_eq!(harness.worker.pending[1], (KEY, Change::Setting(snow)));
}

#[test]
fn turning_on_that_a_light_replaced_is_not_answered() {
    let dir = TempDir::new("keys-replaced");
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());

    harness.send_at([turn_on(), light("on snow 80 2 - rainbow")], 1);

    assert_eq!(harness.take_answers(), ["light failed: NotConnected"]);
}

#[test]
fn key_colors_of_a_keyboard_that_slept_unnoticed_are_read_once_it_is_awake() {
    for connection in [Connection::Wireless, Connection::Wired] {
        let dir = TempDir::new("keys-slept");
        let (mut harness, state) = key_harness_on(connection, &dir, "on snow 100 3 - rainbow");
        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at_second(1);
        state.lock().unwrap().is_silent = true;
        harness.look_at_light(true, 2);
        let view = harness.sleeper_view();
        assert_eq!((view.connection, view.key_colors), (None, None));

        // It wakes up, and only its answers tell that.
        state.lock().unwrap().is_silent = false;

        assert_eq!(table_reads(&mut harness, &state, 3..=90).len(), 1);
        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(connection));
        assert_eq!(view.key_colors, state.lock().unwrap().key_colors);
    }
}

#[test]
fn key_colors_that_get_no_answer_are_not_read_again_and_again() {
    for connection in [Connection::Wireless, Connection::Wired] {
        let dir = TempDir::new("keys-no-answer");
        let (mut harness, state) = key_harness_on(connection, &dir, "on snow 100 3 - rainbow");
        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at_second(1);
        state.lock().unwrap().has_silent_table = true;
        harness.look_at_light(true, 2);
        assert_eq!(harness.sleeper_view().connection, None);

        // It answers everything else, so it is soon found to be awake. It may have been
        // asleep, so it has one more try, and no third one.
        assert_eq!(table_reads(&mut harness, &state, 3..=90).len(), 1);
        assert_eq!(harness.sleeper_view().connection, Some(connection));

        // Each of these is a new chance: it says that it connects, the user comes back.
        report(&state, DeviceEvent::Connected);
        let reads = table_reads(&mut harness, &state, 91..=180);
        assert_eq!((reads[0], reads.len()), (91, 2));
        harness.look_at_light(false, 181);
        state.lock().unwrap().has_silent_table = false;
        harness.look_at_light(true, 182);
        assert!(harness.sleeper_view().key_colors.is_some());

        // Coming back counts too while the keyboard is silent after the second try.
        harness.look_at_light(false, 183);
        state.lock().unwrap().has_silent_table = true;
        harness.look_at_light(true, 184);
        let mut seconds = 185..=240;
        let second = seconds
            .find(|&at| !table_reads(&mut harness, &state, [at]).is_empty())
            .unwrap();
        state.lock().unwrap().has_silent_table = false;
        harness.look_at_light(false, second + 1);
        harness.look_at_light(true, second + 2);
        assert_eq!(harness.sleeper_view().connection, None);
        let later = second + 3..=250;
        assert_eq!(table_reads(&mut harness, &state, later).len(), 1);

        // After a read that worked, waking without that report counts again.
        fall_asleep_at(&mut harness, &state, Duration::from_secs(251));
        state.lock().unwrap().is_silent = false;
        assert_eq!(table_reads(&mut harness, &state, 252..=320).len(), 1);
    }
}

#[test]
fn turning_on_keeps_a_color_that_was_just_chosen_with_fn() {
    let dir = TempDir::new("keys-fn-color");
    let (mut harness, state) = key_harness(&dir, "on wave 60 4 right rainbow");
    {
        let mut state = state.lock().unwrap();
        state.light = Some("on wave 60 4 right ff8000".parse().unwrap());
        state.tells_color = true;
    }

    harness.send_at([color(&[(A, RED)], true)], 1);

    let expected = "on key_colors 60 4 - ff8000";
    assert_eq!(state.lock().unwrap().light, Some(expected.parse().unwrap()));
    harness.assert_light(expected);
}

#[test]
fn key_colors_that_were_turned_on_elsewhere_are_known_once_the_light_is_off() {
    let dir = TempDir::new("keys-elsewhere");
    let saved = "0c45:80cc.stored_light = on wave 100 3 right 00ccff\n";
    fs::write(dir.file(), saved).unwrap();
    let (mut harness, state) = key_harness(&dir, "on key_colors 60 4 - 00ccff");
    harness.send_at([color(&[(A, RED)], true)], 1);
    assert!(!take_requests(&state).contains(&"apply"));

    // Switched off with Fn: the keyboard does not tell what it showed.
    state.lock().unwrap().light = Some("off key_colors 60 4 - 00ccff".parse().unwrap());
    harness.show(Shown::Device(SLEEPER_KEY));
    harness.turn_at_second(2);

    harness.assert_light("off key_colors 60 4 - 00ccff");
    harness.worker.finish();
    let expected = stored_light("on key_colors 60 4 - 00ccff");
    assert_eq!(harness.light_on_disk(), Some(expected));
}

#[test]
fn key_colors_chosen_right_before_the_exit_are_sent_and_never_saved() {
    for has_backup in [true, false] {
        let dir = TempDir::new("key-colors-exit");
        let (mut harness, state) = key_harness(&dir, "on wave 60 4 left rainbow");
        if !has_backup {
            state.lock().unwrap().stored = Some(STORED);
            harness.worker.set_backup_folder(dir.0.clone());
        }
        harness.worker.queue(color(&[(A, RED)], true));

        harness.worker.finish();

        let requests: &[_] = if has_backup {
            &["change key colors", "read", "apply"]
        } else {
            // There is no time to make one.
            &[]
        };
        assert_eq!(take_requests(&state), requests);
        let saved = fs::read_to_string(dir.file()).unwrap();
        let expected = if has_backup {
            "0c45:80cc.stored_light = on key_colors 60 4 - rainbow\n"
        } else {
            ""
        };
        assert_eq!(saved, expected);
    }
}
