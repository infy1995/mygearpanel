//! Tests of the worker with a keyboard that stores pairs of keys.

use mygearpanel_core::{KeyPairs, PairRule};

use super::*;

const A: PartId = PartId(4);
const D: PartId = PartId(7);
const F: PartId = PartId(9);
const S: PartId = PartId(22);
const W: PartId = PartId(26);

/// Brings a worker and its keyboard into the state of a test.
type Prepare<'a> = &'a dyn Fn(&mut Harness, &Mutex<SleeperState>);

/// Lets something go wrong at the keyboard.
type Fault = fn(&mut SleeperState);

/// How a change goes wrong, the reason that is told, and the pairs that are stored then.
type Failure<'a> = (Fault, &'a str, &'a [KeyPair]);

const fn pair(first: PartId, second: PartId, rule: PairRule) -> KeyPair {
    KeyPair {
        first,
        second,
        rule,
    }
}

const fn latest(first: PartId, second: PartId) -> KeyPair {
    pair(first, second, PairRule::Latest)
}

const fn set(first: PartId, second: PartId) -> PairChange {
    PairChange::Set(latest(first, second))
}

const fn separate(first: PartId, second: PartId) -> PairChange {
    PairChange::Separate(first, second)
}

const fn command(change: PairChange) -> Command {
    Command::ChangeKeyPair {
        device: SLEEPER_KEY,
        change,
    }
}

/// Returns what a keyboard gives that stores only `pairs`.
fn stored(pairs: &[KeyPair]) -> KeyPairs {
    KeyPairs {
        pairs: pairs.to_vec(),
        ..KeyPairs::default()
    }
}

/// Starts a worker with an awake keyboard on `connection` that stores `pairs`, and
/// forgets what it was asked until then.
fn pair_harness(
    dir: &TempDir,
    connection: Connection,
    pairs: &[KeyPair],
) -> (Harness, Arc<Mutex<SleeperState>>) {
    let state = Arc::new(Mutex::new(SleeperState {
        brightness: 92,
        percent: 80,
        key_pairs: Some(stored(pairs)),
        schedule: Some(OFTEN),
        ..SleeperState::default()
    }));
    let mut harness = Harness::new(&dir.file(), SettingsStore::default());
    harness.will_find(vec![FakeSleeper::boxed(connection, &state)]);
    harness.worker.start(harness.start);
    harness.turn_at(Duration::ZERO);
    take_requests(&state);
    (harness, state)
}

impl Harness {
    /// Lets the page show the pairs of the keyboard at `second`, or not any more.
    fn look_at_pairs(&mut self, is_in_view: bool, second: u64) {
        let device = is_in_view.then_some(SLEEPER_KEY);
        self.send_at([Command::SetKeyPairsInView(device)], second);
    }

    /// Returns the answers to changes of pairs since the last call. The device lists
    /// stay.
    fn take_pair_answers(&self) -> Vec<String> {
        let mut messages = self.messages.lock().unwrap();
        let answers = messages.iter().filter_map(answer).collect();
        messages.retain(|msg| answer(msg).is_none());
        answers
    }

    /// Returns at which of the `seconds` the pairs were read.
    fn pair_reads(
        &mut self,
        state: &Mutex<SleeperState>,
        seconds: impl IntoIterator<Item = u64>,
    ) -> Vec<u64> {
        take_requests(state);
        let mut reads = Vec::new();
        for at in seconds {
            self.turn_at_second(at);
            let requests = take_requests(state);
            reads.extend(requests.iter().filter(|it| **it == "key pairs").map(|_| at));
        }
        reads
    }
}

/// Returns `msg` as a text if it answers a change of pairs.
fn answer(msg: &Msg) -> Option<String> {
    let about = |change: &PairChange| {
        let [first, second] = change.keys().map(|key| key.0);
        let what = match change {
            PairChange::Set(_) => "set",
            PairChange::Separate(..) => "separate",
        };
        format!("{what} {first} {second}")
    };
    match msg {
        Msg::KeyPairTaken(SLEEPER_KEY, change) => Some(about(change)),
        Msg::KeyPairRefused(SLEEPER_KEY, change) => Some(format!("refused {}", about(change))),
        Msg::ApplyFailed(failure) => {
            let asked = (failure.device, failure.action, failure.setting);
            assert_eq!(asked, (SLEEPER_KEY, FailedAction::ChangeKeyPair, None));
            Some(format!("failed: {:?}", failure.reason))
        }
        _ => None,
    }
}

#[test]
fn key_pairs_are_read_once_each_time_their_page_comes_into_view() {
    let dir = TempDir::new("pairs-view");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
    // Neither on connect with a hidden window nor on another tab of the page.
    harness.show(Shown::Device(SLEEPER_KEY));
    assert_eq!(harness.pair_reads(&state, 1..=9), [0_u64; 0]);
    assert_eq!(harness.sleeper_view().key_pairs, None);

    harness.look_at_pairs(true, 10);

    assert_eq!(take_requests(&state), ["key pairs"]);
    // It stores none, which is known now.
    assert_eq!(harness.sleeper_view().key_pairs, Some(stored(&[])));
    assert_eq!(harness.pair_reads(&state, 11..=60), [0_u64; 0]);

    // Changed elsewhere while the user was at another window.
    harness.look_at_pairs(false, 61);
    let changed = stored(&[latest(A, D)]);
    state.lock().unwrap().key_pairs = Some(changed.clone());
    assert_eq!(harness.pair_reads(&state, 62..=70), [0_u64; 0]);
    harness.look_at_pairs(true, 71);
    assert_eq!(harness.sleeper_view().key_pairs, Some(changed));
}

#[test]
fn key_pairs_are_read_on_waking_only_in_view_and_kept_meanwhile() {
    for is_in_view in [true, false] {
        let dir = TempDir::new("pairs-wake");
        let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[latest(A, D)]);
        harness.look_at_pairs(true, 1);
        harness.look_at_pairs(is_in_view, 2);
        let before = harness.sleeper_view().key_pairs;
        assert!(before.is_some());
        fall_asleep_at(&mut harness, &state, Duration::from_secs(3));
        assert_eq!(harness.sleeper_view().key_pairs, before);
        {
            let mut state = state.lock().unwrap();
            state.is_silent = false;
            state.key_pairs = Some(stored(&[]));
        }
        report(&state, DeviceEvent::Connected);

        let reads = harness.pair_reads(&state, [20]);

        let expected = if is_in_view {
            (vec![20], Some(stored(&[])))
        } else {
            (vec![], before)
        };
        assert_eq!((reads, harness.sleeper_view().key_pairs), expected);
    }
}

#[test]
fn key_pairs_that_get_no_answer_are_tried_twice() {
    let dir = TempDir::new("pairs-no-answer");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
    harness.show(Shown::Device(SLEEPER_KEY));
    harness.turn_at_second(1);
    state.lock().unwrap().has_silent_table = true;

    harness.look_at_pairs(true, 2);

    // It answers everything else, so it is soon found to be awake.
    assert_eq!(harness.sleeper_view().connection, None);
    assert_eq!(harness.pair_reads(&state, 3..=90).len(), 1);
    let view = harness.sleeper_view();
    let expected = (Some(Connection::Wireless), None);
    assert_eq!((view.connection, view.key_pairs), expected);

    // The user comes back.
    harness.look_at_pairs(false, 91);
    state.lock().unwrap().has_silent_table = false;
    harness.look_at_pairs(true, 92);
    assert!(harness.sleeper_view().key_pairs.is_some());
}

#[test]
fn key_pairs_stay_on_bluetooth_and_are_neither_read_nor_changed() {
    let dir = TempDir::new("pairs-bluetooth");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[latest(A, D)]);
    harness.look_at_pairs(true, 1);
    harness.will_find(vec![FakeSleeper::boxed(Connection::Bluetooth, &state)]);
    harness.device_arrives_at(Duration::from_secs(2));
    harness.take_messages();
    take_requests(&state);

    harness.look_at_pairs(false, 3);
    harness.look_at_pairs(true, 4);
    harness.send_at([command(separate(A, D))], 5);

    let is_about_pairs = |it: &&str| it.ends_with("key pair") || it.ends_with("key pairs");
    let requests = take_requests(&state);
    assert!(!requests.iter().any(is_about_pairs), "{requests:?}");
    assert_eq!(
        harness.take_pair_answers(),
        ["refused separate 4 7", "failed: Unsupported"]
    );
    let slot = &harness.worker.slots[0];
    assert_eq!(slot.connection, Connection::Bluetooth);
    assert_eq!(slot.key_pairs, Some(stored(&[latest(A, D)])));
}

#[test]
fn chosen_pair_is_backed_up_stored_and_read_before_the_answer() {
    let dir = TempDir::new("pairs-change");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[latest(W, S)]);
    state.lock().unwrap().stored = Some(STORED);
    harness.worker.set_backup_folder(dir.0.clone());
    harness.look_at_pairs(true, 1);
    take_requests(&state);
    harness.take_messages();

    harness.send_at([command(set(A, D))], 2);

    assert_eq!(
        take_requests(&state),
        ["backup", "change key pair", "key pairs"]
    );
    let messages = harness.take_messages();
    let [Msg::DevicesChanged(views), Msg::KeyPairTaken(key, change)] = &messages[..] else {
        panic!("unexpected messages: {messages:?}");
    };
    assert_eq!((*key, *change), (SLEEPER_KEY, set(A, D)));
    // In the order of the keyboard.
    let expected = stored(&[latest(A, D), latest(W, S)]);
    assert_eq!(views[0].key_pairs, Some(expected));

    // The next change needs no backup.
    harness.send_at([command(separate(W, S))], 3);
    assert_eq!(take_requests(&state), ["change key pair", "key pairs"]);
    assert_eq!(
        harness.sleeper_view().key_pairs,
        Some(stored(&[latest(A, D)]))
    );
}

#[test]
fn pairs_are_not_known_when_they_cannot_be_read_after_a_taken_change() {
    let dir = TempDir::new("pairs-not-read");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
    harness.look_at_pairs(true, 1);
    harness.take_messages();
    state.lock().unwrap().sleeps_after_change = true;

    harness.send_at([command(set(A, D))], 2);

    // Not the pairs from before: they are not true any more.
    let view = harness.sleeper_view();
    assert_eq!((view.connection, view.key_pairs), (None, None));
    assert_eq!(harness.take_pair_answers(), ["set 4 7"]);
}

#[test]
fn refused_pair_is_told_and_the_pairs_are_read_again_in_view() {
    let meanwhile = |state: &mut SleeperState| state.has_other_pairs = true;
    let fails = |state: &mut SleeperState| state.key_pair_error = Some(odd_reply());
    let cases: [Failure<'_>; 2] = [
        (meanwhile, "ChangedMeanwhile", &[latest(W, S)]),
        // The keyboard has taken it all the same.
        (fails, "Protocol", &[latest(A, D), latest(W, S)]),
    ];
    for (prepare, reason, pairs) in cases {
        for is_in_view in [true, false] {
            let dir = TempDir::new("pairs-refused");
            let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[latest(W, S)]);
            harness.look_at_pairs(true, 0);
            harness.look_at_pairs(is_in_view, 1);
            assert!(harness.sleeper_view().key_pairs.is_some());
            take_requests(&state);
            prepare(&mut state.lock().unwrap());

            harness.send_at([command(set(A, D))], 2);

            let requests: &[_] = if is_in_view {
                &["change key pair", "key pairs"]
            } else {
                &["change key pair"]
            };
            assert_eq!(take_requests(&state), requests, "{reason}");
            let failed = format!("failed: {reason}");
            assert_eq!(
                harness.take_pair_answers(),
                ["refused set 4 7".to_owned(), failed]
            );
            let view = harness.sleeper_view();
            assert!(view.connection.is_some());
            // Hidden, they are not known any more until the page comes back.
            assert_eq!(view.key_pairs, is_in_view.then(|| stored(pairs)));
        }
    }
}

#[test]
fn keyboard_that_falls_asleep_during_a_change_of_a_pair_keeps_its_pairs_until_it_is_back() {
    let dir = TempDir::new("pairs-asleep");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[latest(W, S)]);
    harness.look_at_pairs(true, 1);
    take_requests(&state);
    {
        let mut state = state.lock().unwrap();
        state.key_pair_error = Some(Error::Timeout);
        state.sleeps_after_change = true;
    }

    harness.send_at([command(set(A, D))], 2);

    assert_eq!(take_requests(&state), ["change key pair"]);
    harness.assert_waits_for_sleeper(1);
    assert_eq!(
        harness.take_pair_answers(),
        ["refused set 4 7", "failed: TimedOut"]
    );
    // As they were read last, like those of every keyboard that sleeps.
    let view = harness.sleeper_view();
    let before = Some(stored(&[latest(W, S)]));
    assert_eq!((view.connection, view.key_pairs), (None, before));

    // It has taken the change all the same.
    state.lock().unwrap().is_silent = false;
    report(&state, DeviceEvent::Connected);
    assert_eq!(harness.pair_reads(&state, [20]), [20]);
    let expected = stored(&[latest(A, D), latest(W, S)]);
    assert_eq!(harness.sleeper_view().key_pairs, Some(expected));
}

#[test]
fn pairs_stay_when_the_keyboard_is_gone_before_anything_of_a_change_is_written() {
    let dir = TempDir::new("pairs-gone");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[latest(W, S)]);
    harness.worker.set_backup_folder(dir.0.clone());
    harness.look_at_pairs(true, 1);
    take_requests(&state);
    {
        let mut state = state.lock().unwrap();
        state.stored = Some(STORED);
        state.is_silent = true;
    }

    harness.send_at([command(set(A, D))], 2);

    assert_eq!(take_requests(&state), ["backup"]);
    assert_eq!(
        harness.take_pair_answers(),
        ["refused set 4 7", "failed: TimedOut"]
    );
    let view = harness.sleeper_view();
    let before = Some(stored(&[latest(W, S)]));
    assert_eq!((view.connection, view.key_pairs), (None, before));
}

#[test]
fn pairs_are_read_after_a_taken_change_although_their_page_was_left() {
    let dir = TempDir::new("pairs-left");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
    harness.look_at_pairs(true, 1);
    take_requests(&state);

    harness.send_at([command(set(A, D)), Command::SetKeyPairsInView(None)], 2);

    assert_eq!(take_requests(&state), ["change key pair", "key pairs"]);
    let expected = Some(stored(&[latest(A, D)]));
    assert_eq!(harness.sleeper_view().key_pairs, expected);
}

#[test]
fn pairs_that_were_read_after_a_change_are_not_read_again_in_the_same_turn() {
    let dir = TempDir::new("pairs-one-read");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
    let look = Command::SetKeyPairsInView(Some(SLEEPER_KEY));

    harness.send_at([look, command(set(A, D))], 1);

    assert_eq!(take_requests(&state), ["change key pair", "key pairs"]);
}

#[test]
fn unreadable_pairs_after_a_change_are_tried_once_more_and_then_left() {
    let silent = |state: &mut SleeperState| state.has_silent_table = true;
    let odd = |state: &mut SleeperState| state.has_odd_pairs = true;
    let odd_and_refused = |state: &mut SleeperState| {
        state.has_odd_pairs = true;
        state.has_other_pairs = true;
    };
    let cases: [(Fault, usize); 3] = [
        // It counts as silent after the first try, and is read once it is awake again.
        (silent, 1),
        (odd, 2),
        (odd_and_refused, 2),
    ];
    for (prepare, reads_at_once) in cases {
        let dir = TempDir::new("pairs-unreadable");
        let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[latest(W, S)]);
        harness.show(Shown::Device(SLEEPER_KEY));
        harness.look_at_pairs(true, 1);
        assert!(harness.sleeper_view().key_pairs.is_some());
        prepare(&mut state.lock().unwrap());
        take_requests(&state);

        harness.send_at([command(set(A, D))], 2);

        let requests = take_requests(&state);
        let at_once = requests.iter().filter(|it| **it == "key pairs").count();
        assert_eq!(at_once, reads_at_once);
        let later = harness.pair_reads(&state, 3..=90).len();
        assert_eq!(at_once + later, 2);
        let view = harness.sleeper_view();
        let expected = (Some(Connection::Wireless), None);
        assert_eq!((view.connection, view.key_pairs), expected);
    }
}

#[test]
fn pairs_in_view_are_not_read_when_another_keyboard_with_pairs_wakes_up() {
    let dir = TempDir::new("pairs-two");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
    let other_state = Arc::new(Mutex::new(SleeperState {
        percent: 80,
        key_pairs: Some(stored(&[])),
        ..SleeperState::default()
    }));
    let mut other = FakeSleeper::boxed(Connection::Wireless, &other_state);
    other.info.product_id = 0x80CD;
    harness.will_find(vec![other]);
    harness.device_arrives_at(Duration::from_secs(1));
    harness.look_at_pairs(true, 2);
    other_state.lock().unwrap().is_silent = true;
    report(&other_state, DeviceEvent::Disconnected);
    harness.turn_at_second(3);
    assert!(!harness.worker.slots[1].connected);
    take_requests(&state);
    take_requests(&other_state);

    other_state.lock().unwrap().is_silent = false;
    report(&other_state, DeviceEvent::Connected);
    harness.turn_at_second(4);

    assert!(harness.worker.slots[1].connected);
    for state in [&state, &other_state] {
        assert!(!take_requests(state).contains(&"key pairs"));
    }
}

#[test]
fn failed_pair_is_over_when_it_was_made_all_the_same() {
    let dir = TempDir::new("pairs-made");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
    harness.look_at_pairs(true, 1);
    state.lock().unwrap().key_pair_error = Some(odd_reply());

    harness.send_at([command(set(A, D))], 2);

    let messages = harness.take_messages();
    assert_eq!(failures(&messages).len(), 1);
    assert_eq!(ended(&messages), failures(&messages));
}

#[test]
fn refused_pair_is_over_once_one_is_taken() {
    let dir = TempDir::new("pairs-over");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
    state.lock().unwrap().key_pair_error = Some(odd_reply());
    harness.send_at([command(set(A, D))], 1);
    let refused = failures(&harness.take_messages());
    assert_eq!(refused.len(), 1);

    harness.send_at([command(set(A, D))], 2);

    assert_eq!(ended(&harness.take_messages()), refused);
}

#[test]
fn change_of_a_pair_is_refused_before_anything_is_sent() {
    let sleeps = |harness: &mut Harness, state: &Mutex<SleeperState>| {
        fall_asleep_at(harness, state, Duration::from_secs(1));
    };
    let has_no_backup = |_: &mut Harness, state: &Mutex<SleeperState>| {
        state.lock().unwrap().stored = Some(STORED);
    };
    let has_no_pairs = |harness: &mut Harness, _: &Mutex<SleeperState>| {
        harness.worker.slots[0].capabilities.key_pairs = None;
    };
    let is_not_known = |harness: &mut Harness, _: &Mutex<SleeperState>| {
        harness.worker.slots.clear();
    };
    let cases: [(Prepare<'_>, &str); 4] = [
        (&sleeps, "NotConnected"),
        (&has_no_backup, "NoBackup"),
        (&has_no_pairs, "Unsupported"),
        (&is_not_known, "NotConnected"),
    ];
    for (prepare, reason) in cases {
        let dir = TempDir::new("pairs-not-sent");
        let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
        prepare(&mut harness, &state);
        take_requests(&state);

        harness.send_at([command(set(A, D))], 2);

        assert!(!take_requests(&state).contains(&"change key pair"));
        let failed = format!("failed: {reason}");
        assert_eq!(
            harness.take_pair_answers(),
            ["refused set 4 7".to_owned(), failed]
        );
    }
}

#[test]
fn waiting_change_of_a_pair_gives_way_only_to_one_for_the_same_keys() {
    let first = PairChange::Set(pair(A, D, PairRule::First));
    let second = PairChange::Set(pair(D, A, PairRule::First));
    for (asked, sent) in [
        // Quick choices for one pair, in either order of its keys.
        (vec![set(A, D), first, second], vec![second]),
        (vec![set(A, D), separate(D, A)], vec![separate(D, A)]),
        (vec![set(A, D), set(W, S), first], vec![set(W, S), first]),
        // One of the keys goes to another pair.
        (
            vec![separate(A, D), set(A, F)],
            vec![separate(A, D), set(A, F)],
        ),
        // The last one needs A without F, so it cannot go before that.
        (
            vec![separate(A, D), set(A, F), separate(A, F), set(A, D)],
            vec![separate(A, D), separate(A, F), set(A, D)],
        ),
    ] {
        let dir = TempDir::new("pairs-queue");
        let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);

        harness.send_at(asked.iter().copied().map(command), 1);

        assert_eq!(state.lock().unwrap().changed_pairs, sent, "{asked:?}");
        assert_eq!(harness.take_pair_answers().len(), sent.len());
    }
}

#[test]
fn waiting_pairs_settings_colors_and_other_devices_leave_each_other_alone() {
    let dir = TempDir::new("pairs-others");
    let (mut harness, _state) = pair_harness(&dir, Connection::Wireless, &[]);
    let colors = |device| Command::ChangeKeyColors {
        device,
        colors: [(A, RgbColor::new(0xFF, 0, 0))].into_iter().collect(),
        turns_on: true,
    };
    let light = stored_light("on snow 80 2 - rainbow");
    let other = Command::ChangeKeyPair {
        device: KEY,
        change: separate(A, D),
    };

    for command in [
        command(set(A, D)),
        Command::Apply(SLEEPER_KEY, brightness(33)),
        Command::Apply(SLEEPER_KEY, light),
        colors(SLEEPER_KEY),
        other,
    ] {
        harness.worker.queue(command);
    }

    let pending = &harness.worker.pending;
    assert_eq!(pending[0], (SLEEPER_KEY, Change::KeyPair(set(A, D))));
    assert_eq!(pending[1], (SLEEPER_KEY, Change::Setting(brightness(33))));
    assert!(matches!(pending[2], (SLEEPER_KEY, Change::KeyColors(_))));
    assert_eq!(pending[3], (KEY, Change::KeyPair(separate(A, D))));
}

#[test]
fn pairs_chosen_right_before_the_exit_are_sent_in_order() {
    for has_backup in [true, false] {
        let dir = TempDir::new("pairs-exit");
        let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[latest(A, D)]);
        if !has_backup {
            state.lock().unwrap().stored = Some(STORED);
            harness.worker.set_backup_folder(dir.0.clone());
        }
        let changes = [separate(A, D), set(A, F)];
        for change in changes {
            harness.worker.queue(command(change));
        }

        harness.worker.finish();

        // There is no time to make a backup, nor to read the pairs again.
        let (sent, requests): (&[_], &[_]) = if has_backup {
            (&changes, &["change key pair", "change key pair"])
        } else {
            (&[], &[])
        };
        assert_eq!(state.lock().unwrap().changed_pairs, sent);
        assert_eq!(take_requests(&state), requests);
    }
}

/// Lets every change of a table of the keyboard take as long as a real one.
fn take_time(harness: &mut Harness, state: &Mutex<SleeperState>) {
    let mut state = state.lock().unwrap();
    state.change_time = Duration::from_millis(1060);
    harness.worker.environment.busy = Arc::clone(&state.busy);
}

#[test]
fn table_change_that_would_not_end_before_the_app_is_left_out_at_the_exit() {
    let colors = || Command::ChangeKeyColors {
        device: SLEEPER_KEY,
        colors: [(A, RgbColor::new(0xFF, 0, 0))].into_iter().collect(),
        turns_on: false,
    };
    let dimmed = || Command::Apply(SLEEPER_KEY, brightness(33));
    let (pair, color, dim) = ("change key pair", "change key colors", "apply");
    let cases: [(Vec<Command>, u64, &[&str]); 5] = [
        // The second one would still be written when the app ends.
        (
            vec![command(set(A, D)), command(set(W, S)), dimmed()],
            2000,
            &[pair, dim],
        ),
        (vec![command(set(A, D)), colors()], 2000, &[pair]),
        (vec![colors(), command(set(A, D))], 2000, &[color]),
        // Something else has taken the time already.
        (vec![command(set(A, D)), dimmed()], 1000, &[dim]),
        (vec![command(set(A, D))], 1200, &[pair]),
    ];
    for (commands, left, requests) in cases {
        let dir = TempDir::new("pairs-late-exit");
        let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
        let log = dir.0.join("worker.log");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        with_colors(&mut harness, &state);
        take_time(&mut harness, &state);
        let count = commands.len();
        for command in commands {
            harness.worker.queue(command);
        }
        let end = harness.worker.now + Duration::from_millis(left);
        harness.worker.queue(Command::ExitBy(end));

        harness.worker.finish();

        assert_eq!(take_requests(&state), requests);
        let log = fs::read_to_string(log).unwrap();
        let left_out = log.matches("at exit: left out, takes too long").count();
        assert_eq!(left_out, count - requests.len(), "{log}");
    }
}

/// Gives the keyboard colors of its keys besides its pairs.
fn with_colors(harness: &mut Harness, state: &Mutex<SleeperState>) {
    state.lock().unwrap().key_colors = Some([].into_iter().collect());
    let lighting = harness.worker.slots[0].capabilities.lighting.as_mut();
    lighting.unwrap().stored = Some(StoredEffects {
        key_colors: true,
        ..STORED_EFFECTS
    });
}

#[test]
fn exit_during_a_change_of_a_pair_counts_the_time_of_that_change() {
    let dir = TempDir::new("pairs-exit-during");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[latest(A, D)]);
    take_time(&mut harness, &state);
    let end = harness.start + Duration::from_secs(1) + EXIT_WAIT;
    let commands = harness.commands.clone();
    state.lock().unwrap().during_change = Some(Box::new(move || {
        commands.send(Command::ExitBy(end)).unwrap();
    }));
    for change in [separate(A, D), set(A, F)] {
        harness.commands.send(command(change)).unwrap();
    }

    // The sender may still be there for a moment.
    let now = harness.start + Duration::from_secs(1);
    let goes_on = harness.worker.turn(&harness.receiver, now);
    harness.worker.finish();

    assert!(!goes_on);
    assert_eq!(state.lock().unwrap().changed_pairs, [separate(A, D)]);
}

#[test]
fn switch_of_the_pairs_is_known_from_its_report_on_every_connection() {
    let dir = TempDir::new("pairs-switch");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
    assert_eq!(harness.sleeper_view().pairs_on, None);
    for (are_on, second) in [(true, 1), (false, 2)] {
        report(&state, DeviceEvent::PairsSwitched(are_on));
        harness.turn_at_second(second);
        assert_eq!(harness.sleeper_view().pairs_on, Some(are_on));
    }
    assert_eq!(take_requests(&state), [""; 0]);

    // It sleeps and wakes up.
    fall_asleep_at(&mut harness, &state, Duration::from_secs(3));
    state.lock().unwrap().is_silent = false;
    report(&state, DeviceEvent::Connected);
    harness.turn_at_second(4);
    assert_eq!(harness.sleeper_view().pairs_on, Some(false));

    // Its receiver was unplugged for a moment.
    let gone = Err(Error::Disconnected);
    state.lock().unwrap().events.push_back(gone);
    harness.turn_at_second(5);
    harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);
    harness.device_arrives_at(Duration::from_secs(20));
    let view = harness.sleeper_view();
    let expected = (Some(Connection::Wireless), Some(false));
    assert_eq!((view.connection, view.pairs_on), expected);

    // It is the same keyboard on the cable.
    harness.will_find(vec![FakeSleeper::boxed(Connection::Wired, &state)]);
    harness.device_arrives_at(Duration::from_secs(30));
    let view = harness.sleeper_view();
    let expected = (Some(Connection::Wired), Some(false));
    assert_eq!((view.connection, view.pairs_on), expected);
}

#[test]
fn switch_of_the_pairs_is_known_when_a_silent_keyboard_has_moved() {
    let dir = TempDir::new("pairs-moved");
    let (mut harness, state) = pair_harness(&dir, Connection::Wired, &[]);
    report(&state, DeviceEvent::PairsSwitched(false));
    harness.turn_at_second(1);
    assert_eq!(harness.sleeper_view().pairs_on, Some(false));
    let gone = Err(Error::Disconnected);
    state.lock().unwrap().events.push_back(gone);
    harness.turn_at_second(2);

    // It is found behind its receiver, asleep.
    harness.will_find(vec![FakeSleeper::waiting_with(&state)]);
    harness.device_arrives_at(Duration::from_secs(20));

    let view = harness.sleeper_view();
    let expected = (Connection::Wireless, None, Some(false));
    let shown = (view.last_connection, view.connection, view.pairs_on);
    assert_eq!(shown, expected);
}

#[test]
fn switch_of_the_pairs_is_known_after_a_restart_and_only_a_report_changes_it() {
    let dir = TempDir::new("pairs-restart");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[latest(A, D)]);
    report(&state, DeviceEvent::PairsSwitched(false));
    harness.turn_at_second(1);
    // A write does not switch the pairs, and neither does one that fails.
    harness.look_at_pairs(true, 2);
    harness.send_at([command(set(W, S))], 3);
    state.lock().unwrap().key_pair_error = Some(Error::Timeout);
    harness.send_at([command(separate(A, D))], 4);
    assert_eq!(harness.sleeper_view().pairs_on, Some(false));
    harness.worker.finish();

    let store = SettingsStore::load(&dir.file()).content;
    state.lock().unwrap().key_pair_error = None;
    let mut harness = Harness::new(&dir.file(), store);
    harness.will_find(vec![FakeSleeper::boxed(Connection::Wired, &state)]);
    harness.worker.start(harness.start);
    harness.turn_at(Duration::ZERO);

    assert_eq!(harness.sleeper_view().pairs_on, Some(false));
    report(&state, DeviceEvent::PairsSwitched(true));
    harness.turn_at_second(1);
    assert_eq!(harness.sleeper_view().pairs_on, Some(true));
}

#[test]
fn same_report_of_the_switch_again_writes_nothing() {
    let dir = TempDir::new("pairs-same");
    let (mut harness, state) = pair_harness(&dir, Connection::Wireless, &[]);
    report(&state, DeviceEvent::PairsSwitched(true));
    harness.turn_at_second(1);
    harness.turn_at_second(2);
    let saved = std::fs::read_to_string(dir.file()).unwrap();
    assert!(saved.contains(".pairs_on = yes"), "{saved}");
    assert_eq!(harness.worker.save_due, None);

    harness.messages.lock().unwrap().clear();
    report(&state, DeviceEvent::PairsSwitched(true));
    harness.turn_at_second(3);

    assert_eq!(harness.worker.save_due, None);
    // The page still hears of it, for a hint that says something else.
    let messages = harness.messages.lock().unwrap();
    let told = messages
        .iter()
        .filter(|msg| **msg == Msg::PairsSwitched(SLEEPER_KEY));
    assert_eq!(told.count(), 1);
}

#[test]
fn switch_of_the_pairs_belongs_to_the_keyboard_that_told_it() {
    const OTHER_KEY: DeviceKey = DeviceKey::new(0x0C45, 0x80CD);
    for is_other_first in [false, true] {
        let dir = TempDir::new("pairs-two");
        let states: [Arc<Mutex<SleeperState>>; 2] = Default::default();
        let [silent, telling] = &states;
        let mut other = FakeSleeper::boxed(Connection::Wireless, telling);
        other.info.product_id = 0x80CD;
        let first = FakeSleeper::boxed(Connection::Wireless, silent);
        let mut found: Vec<Box<dyn Device + Send>> = vec![first, other];
        if is_other_first {
            found.reverse();
        }
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.will_find(found);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);

        report(telling, DeviceEvent::PairsSwitched(false));
        harness.turn_at_second(1);

        let told = [SLEEPER_KEY, OTHER_KEY].map(|key| harness.last_view_for(key).unwrap().pairs_on);
        assert_eq!(told, [None, Some(false)], "{is_other_first}");
    }
}
