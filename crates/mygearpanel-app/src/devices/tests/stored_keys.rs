//! Tests of the worker with a keyboard that stores what its keys do.

use mygearpanel_core::{KeyPairs, KeyUsage, KeyWork, MediaKey, Modifiers, PairRule};

use super::*;

const A: PartId = PartId(4);
const D: PartId = PartId(7);
const F: PartId = PartId(9);

const PLAIN: Option<(DeviceKey, KeyLayer)> = Some((SLEEPER_KEY, KeyLayer::Plain));
const WITH_FN: Option<(DeviceKey, KeyLayer)> = Some((SLEEPER_KEY, KeyLayer::WithFn));

const MUTE: Option<KeyWork> = Some(KeyWork::Media(MediaKey::Mute));
const NEXT: Option<KeyWork> = Some(KeyWork::Media(MediaKey::NextTrack));

/// Brings a worker and its keyboard into the state of a test.
type Prepare<'a> = &'a dyn Fn(&mut Harness, &Mutex<SleeperState>);

/// Lets something go wrong at the keyboard.
type Fault = fn(&mut SleeperState);

/// Returns what a key does that was changed to `wanted`.
fn work(wanted: Option<KeyWork>) -> StoredWork {
    wanted.map_or(StoredWork::Default, StoredWork::Set)
}

/// Returns the change of `part` without Fn from what `seen` names to `wanted`.
fn plain(part: PartId, seen: Option<KeyWork>, wanted: Option<KeyWork>) -> KeyChange {
    KeyChange {
        layer: KeyLayer::Plain,
        part,
        seen: work(seen),
        wanted,
    }
}

/// Returns the same with Fn.
fn with_fn(part: PartId, seen: Option<KeyWork>, wanted: Option<KeyWork>) -> KeyChange {
    KeyChange {
        layer: KeyLayer::WithFn,
        ..plain(part, seen, wanted)
    }
}

const fn command(change: KeyChange) -> Command {
    Command::ChangeStoredKey {
        device: SLEEPER_KEY,
        change,
    }
}

const fn pair_command(change: PairChange) -> Command {
    Command::ChangeKeyPair {
        device: SLEEPER_KEY,
        change,
    }
}

const fn latest(first: PartId, second: PartId) -> PairChange {
    PairChange::Set(KeyPair {
        first,
        second,
        rule: PairRule::Latest,
    })
}

/// Returns what a layer holds on which only `changed` keys do other work.
fn stored(changed: &[(PartId, Option<KeyWork>)]) -> StoredKeys {
    let plain = [A, D, F].map(|part| (part, StoredWork::Default));
    let changed = changed.iter().map(|&(part, wanted)| (part, work(wanted)));
    StoredKeys {
        works: plain.into_iter().chain(changed).collect(),
        defaults: BTreeMap::new(),
    }
}

/// Starts a worker with an awake keyboard on `connection` that stores two layers and
/// pairs, and forgets what it was asked until then.
fn key_harness(dir: &TempDir, connection: Connection) -> (Harness, Arc<Mutex<SleeperState>>) {
    let layers = [KeyLayer::Plain, KeyLayer::WithFn];
    let state = Arc::new(Mutex::new(SleeperState {
        brightness: 92,
        percent: 80,
        key_pairs: Some(KeyPairs::default()),
        stored_keys: layers.map(|layer| (layer, stored(&[]))).into(),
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
    /// Lets the page show a layer of the keys at `second`, or none any more.
    fn look_at_keys(&mut self, shown: Option<(DeviceKey, KeyLayer)>, second: u64) {
        self.send_at([Command::SetStoredKeysInView(shown)], second);
    }

    /// Returns what the page knows of the keys on `layer`.
    fn keys_on(&self, layer: KeyLayer) -> Option<StoredKeys> {
        self.sleeper_view().stored_keys.get(&layer).cloned()
    }

    /// Returns which of the tables that share keys the page knows: the keys without Fn,
    /// with Fn, and the pairs.
    fn known_tables(&self) -> [bool; 3] {
        let view = self.sleeper_view();
        let knows = |layer| view.stored_keys.contains_key(&layer);
        [
            knows(KeyLayer::Plain),
            knows(KeyLayer::WithFn),
            view.key_pairs.is_some(),
        ]
    }

    /// Lets the page show each of these tables once, and none in the end.
    fn look_at_all(&mut self, state: &Mutex<SleeperState>) {
        for command in [
            Command::SetStoredKeysInView(PLAIN),
            Command::SetStoredKeysInView(WITH_FN),
            Command::SetStoredKeysInView(None),
            Command::SetKeyPairsInView(Some(SLEEPER_KEY)),
            Command::SetKeyPairsInView(None),
        ] {
            self.send_at([command], 0);
        }
        assert_eq!(self.known_tables(), [true; 3]);
        take_requests(state);
        self.take_key_answers();
    }

    /// Returns the answers to changes of keys since the last call. The device lists
    /// stay.
    fn take_key_answers(&self) -> Vec<Answer> {
        let mut messages = self.messages.lock().unwrap();
        let answers = messages.iter().filter_map(answer).collect();
        messages.retain(|msg| answer(msg).is_none());
        answers
    }

    /// Returns what was read of the keys in the turns at the `seconds`.
    fn key_reads(
        &mut self,
        state: &Mutex<SleeperState>,
        seconds: impl IntoIterator<Item = u64>,
    ) -> Vec<&'static str> {
        take_requests(state);
        for at in seconds {
            self.turn_at_second(at);
        }
        reads_in(&take_requests(state))
    }
}

/// An answer to a change of a key.
#[derive(Debug, PartialEq)]
enum Answer {
    Taken(KeyChange),
    Refused(KeyChange),
    Failed(FailureReason),
}

fn answer(msg: &Msg) -> Option<Answer> {
    match msg {
        Msg::StoredKeyTaken(SLEEPER_KEY, change) => Some(Answer::Taken(*change)),
        Msg::StoredKeyRefused(SLEEPER_KEY, change) => Some(Answer::Refused(*change)),
        Msg::ApplyFailed(failure) => {
            let asked = (failure.device, failure.action, failure.setting);
            assert_eq!(asked, (SLEEPER_KEY, FailedAction::ChangeStoredKey, None));
            Some(Answer::Failed(failure.reason))
        }
        _ => None,
    }
}

fn reads_in(requests: &[&'static str]) -> Vec<&'static str> {
    let requests = requests.iter().copied();
    requests.filter(|it| it.starts_with("keys")).collect()
}

#[test]
fn stored_keys_are_read_once_each_time_their_layer_comes_into_view() {
    let dir = TempDir::new("keys-view");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    harness.show(Shown::Device(SLEEPER_KEY));
    assert_eq!(harness.key_reads(&state, 1..=9), [""; 0]);
    assert_eq!(harness.sleeper_view().stored_keys, BTreeMap::new());

    harness.look_at_keys(PLAIN, 10);
    assert_eq!(reads_in(&take_requests(&state)), ["keys"]);
    assert_eq!(harness.known_tables(), [true, false, false]);
    harness.look_at_keys(WITH_FN, 11);
    assert_eq!(reads_in(&take_requests(&state)), ["keys with Fn"]);
    assert_eq!(harness.known_tables(), [true, true, false]);
    assert_eq!(harness.key_reads(&state, 12..=60), [""; 0]);

    // Changed elsewhere meanwhile.
    let changed = stored(&[(A, MUTE)]);
    let layer = KeyLayer::Plain;
    let old = state.lock().unwrap().stored_keys.insert(layer, changed);
    assert_eq!(harness.keys_on(layer), old);
    harness.look_at_keys(PLAIN, 61);
    assert_eq!(reads_in(&take_requests(&state)), ["keys"]);
    assert_eq!(harness.keys_on(layer), Some(stored(&[(A, MUTE)])));

    harness.look_at_keys(None, 62);
    assert_eq!(harness.key_reads(&state, 63..=90), [""; 0]);
}

#[test]
fn only_the_layer_that_is_in_view_in_the_end_is_read() {
    let dir = TempDir::new("keys-quick-view");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);

    let views = [PLAIN, WITH_FN, PLAIN, WITH_FN];
    harness.send_at(views.map(Command::SetStoredKeysInView), 1);

    assert_eq!(take_requests(&state), ["keys with Fn"]);
}

#[test]
fn stored_keys_are_read_on_waking_only_for_the_layer_in_view_and_kept_meanwhile() {
    for (shown, reads) in [
        (PLAIN, vec!["keys"]),
        (WITH_FN, vec!["keys with Fn"]),
        (None, vec![]),
    ] {
        let dir = TempDir::new("keys-wake");
        let (mut harness, state) = key_harness(&dir, Connection::Wireless);
        harness.look_at_all(&state);
        harness.look_at_keys(shown, 1);
        fall_asleep_at(&mut harness, &state, Duration::from_secs(2));
        assert_eq!(harness.known_tables(), [true; 3]);
        state.lock().unwrap().is_silent = false;
        report(&state, DeviceEvent::Connected);

        assert_eq!(harness.key_reads(&state, 20..=30), reads);
    }
}

#[test]
fn stored_keys_are_neither_read_nor_changed_on_bluetooth() {
    let dir = TempDir::new("keys-bluetooth");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    harness.look_at_keys(PLAIN, 1);
    harness.will_find(vec![FakeSleeper::boxed(Connection::Bluetooth, &state)]);
    harness.device_arrives_at(Duration::from_secs(2));
    harness.take_messages();
    take_requests(&state);

    harness.look_at_keys(WITH_FN, 3);
    harness.look_at_keys(PLAIN, 4);
    let change = plain(A, None, MUTE);
    harness.send_at([command(change)], 5);

    let requests = take_requests(&state);
    assert!(
        !requests.iter().any(|it| it.contains("key")),
        "{requests:?}"
    );
    let unsupported = Answer::Failed(FailureReason::Unsupported);
    assert_eq!(
        harness.take_key_answers(),
        [Answer::Refused(change), unsupported]
    );
    let slot = &harness.worker.slots[0];
    assert_eq!(slot.connection, Connection::Bluetooth);
    assert!(slot.stored_keys.contains_key(&KeyLayer::Plain));
}

#[test]
fn chosen_key_is_backed_up_changed_and_read_before_the_answer() {
    let dir = TempDir::new("keys-change");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    state.lock().unwrap().stored = Some(STORED);
    harness.worker.set_backup_folder(dir.0.clone());
    harness.look_at_keys(WITH_FN, 1);
    take_requests(&state);
    harness.take_messages();
    let chosen = with_fn(A, None, MUTE);

    harness.send_at([command(chosen)], 2);

    let expected = ["backup", "change key", "keys with Fn"];
    assert_eq!(take_requests(&state), expected);
    let messages = harness.take_messages();
    let [
        Msg::DevicesChanged(views),
        Msg::StoredKeyTaken(SLEEPER_KEY, change),
    ] = &messages[..]
    else {
        panic!("unexpected messages: {messages:?}");
    };
    assert_eq!(*change, chosen);
    let keys = &views[0].stored_keys[&KeyLayer::WithFn];
    assert_eq!(*keys, stored(&[(A, MUTE)]));

    // The next change needs no backup.
    harness.send_at([command(with_fn(A, MUTE, None))], 3);
    assert_eq!(take_requests(&state), ["change key", "keys with Fn"]);
    assert_eq!(harness.keys_on(KeyLayer::WithFn), Some(stored(&[])));
}

#[test]
fn changed_layer_is_read_once_also_when_it_is_not_in_view_any_more() {
    for (shown, reads) in [
        // The user tries the key in another window, or looks at the other layer.
        (None, vec!["change key", "keys"]),
        (WITH_FN, vec!["change key", "keys", "keys with Fn"]),
    ] {
        let dir = TempDir::new("keys-left");
        let (mut harness, state) = key_harness(&dir, Connection::Wireless);
        harness.look_at_keys(PLAIN, 1);
        take_requests(&state);
        let change = plain(A, None, MUTE);

        let look = Command::SetStoredKeysInView(shown);
        harness.send_at([command(change), look], 2);

        assert_eq!(take_requests(&state), reads);
        assert_eq!(harness.keys_on(KeyLayer::Plain), Some(stored(&[(A, MUTE)])));
        assert_eq!(harness.take_key_answers(), [Answer::Taken(change)]);
        assert_eq!(harness.key_reads(&state, 3..=30), [""; 0]);
    }
}

#[test]
fn layer_that_comes_into_view_during_a_change_is_read_after_it() {
    let dir = TempDir::new("keys-switch");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    harness.look_at_keys(PLAIN, 1);
    take_requests(&state);
    let commands = harness.commands.clone();
    state.lock().unwrap().during_change = Some(Box::new(move || {
        let look = Command::SetStoredKeysInView(WITH_FN);
        commands.send(look).unwrap();
    }));

    harness.send_at([command(plain(A, None, MUTE))], 2);

    let expected = ["change key", "keys", "keys with Fn"];
    assert_eq!(take_requests(&state), expected);
    assert_eq!(harness.known_tables(), [true, true, false]);
}

#[test]
fn change_makes_the_other_tables_with_the_same_keys_old_also_if_it_failed() {
    let key = |layer| {
        command(KeyChange {
            layer,
            ..plain(A, None, MUTE)
        })
    };
    let pair = || pair_command(latest(A, D));
    let fine: Fault = |_| {};
    let fails: Fault = |state| {
        state.key_error = Some(odd_reply());
        state.key_pair_error = Some(odd_reply());
    };
    let differs: Fault = |state| {
        state.has_other_pairs = true;
        for keys in state.stored_keys.values_mut() {
            keys.works.insert(A, StoredWork::Other([1, 2, 3, 4]));
        }
    };
    let (plain, with_fn) = (KeyLayer::Plain, KeyLayer::WithFn);
    // Nothing is in view: only a taken change reads its own table.
    for (change, prepare, known) in [
        (key(plain), fine, [true, true, false]),
        (key(plain), fails, [false, true, false]),
        (key(plain), differs, [false, true, false]),
        (key(with_fn), fine, [true, true, true]),
        (key(with_fn), fails, [true, false, true]),
        (key(with_fn), differs, [true, false, true]),
        (pair(), fine, [false, true, true]),
        (pair(), fails, [false, true, false]),
        (pair(), differs, [false, true, false]),
    ] {
        let dir = TempDir::new("keys-and-pairs");
        let (mut harness, state) = key_harness(&dir, Connection::Wireless);
        harness.look_at_all(&state);
        prepare(&mut state.lock().unwrap());

        harness.send_at([change.clone()], 1);

        assert_eq!(harness.known_tables(), known, "{change:?}");
    }
}

#[test]
fn keyboard_that_falls_asleep_during_a_change_keeps_only_the_table_that_was_changed() {
    let key = |layer| {
        command(KeyChange {
            layer,
            ..plain(A, None, MUTE)
        })
    };
    for (change, known) in [
        (key(KeyLayer::Plain), [true, true, false]),
        (key(KeyLayer::WithFn), [true, true, true]),
        (pair_command(latest(A, D)), [false, true, true]),
    ] {
        let dir = TempDir::new("keys-pairs-asleep");
        let (mut harness, state) = key_harness(&dir, Connection::Wireless);
        harness.look_at_all(&state);
        {
            let mut state = state.lock().unwrap();
            state.key_error = Some(Error::Timeout);
            state.key_pair_error = Some(Error::Timeout);
            state.sleeps_after_change = true;
        }

        harness.send_at([change.clone()], 1);

        assert_eq!(harness.sleeper_view().connection, None);
        assert_eq!(harness.known_tables(), known, "{change:?}");
    }
}

#[test]
fn layer_in_view_is_read_again_when_the_keyboard_moves_to_the_cable() {
    let dir = TempDir::new("keys-cable");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    harness.look_at_all(&state);
    harness.look_at_keys(WITH_FN, 1);
    take_requests(&state);

    harness.will_find(vec![FakeSleeper::boxed(Connection::Wired, &state)]);
    harness.device_arrives_at(Duration::from_secs(2));

    let view = harness.sleeper_view();
    assert_eq!(view.connection, Some(Connection::Wired));
    assert_eq!(reads_in(&take_requests(&state)), ["keys with Fn"]);
    assert_eq!(harness.known_tables(), [true; 3]);
}

#[test]
fn keys_in_view_are_read_after_a_change_of_a_pair() {
    let dir = TempDir::new("keys-after-pair");
    for (shown, reads) in [(PLAIN, vec!["keys"]), (WITH_FN, vec![])] {
        for is_refused in [false, true] {
            let (mut harness, state) = key_harness(&dir, Connection::Wireless);
            harness.look_at_keys(shown, 1);
            take_requests(&state);
            state.lock().unwrap().has_other_pairs = is_refused;

            harness.send_at([pair_command(latest(A, D))], 2);

            assert_eq!(reads_in(&take_requests(&state)), reads);
            assert_eq!(harness.known_tables()[0], shown == PLAIN);
        }
    }
}

#[test]
fn refused_change_of_a_key_is_told_and_its_layer_is_read_again_in_view() {
    let other = StoredWork::Other([1, 2, 3, 4]);
    let change = plain(A, None, MUTE);
    for is_in_view in [true, false] {
        for (is_other, reason, holds) in [
            (true, FailureReason::ChangedMeanwhile, other),
            // The keyboard has taken it all the same.
            (false, FailureReason::Protocol, work(MUTE)),
        ] {
            let dir = TempDir::new("keys-refused");
            let (mut harness, state) = key_harness(&dir, Connection::Wireless);
            harness.look_at_all(&state);
            harness.look_at_keys(PLAIN.filter(|_| is_in_view), 1);
            take_requests(&state);
            {
                let mut state = state.lock().unwrap();
                let keys = state.stored_keys.get_mut(&KeyLayer::Plain).unwrap();
                if is_other {
                    keys.works.insert(A, other);
                } else {
                    state.key_error = Some(odd_reply());
                }
            }

            harness.send_at([command(change)], 2);

            let reads: &[_] = if is_in_view { &["keys"] } else { &[] };
            assert_eq!(reads_in(&take_requests(&state)), reads);
            let answers = [Answer::Refused(change), Answer::Failed(reason)];
            assert_eq!(harness.take_key_answers(), answers);
            let keys = harness.keys_on(KeyLayer::Plain);
            let now = keys.map(|keys| keys.works[&A]);
            assert_eq!(now, is_in_view.then_some(holds));
        }
    }
}

#[test]
fn keyboard_that_falls_asleep_during_a_change_of_a_key_keeps_its_keys_until_it_is_back() {
    let dir = TempDir::new("keys-asleep");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    harness.look_at_keys(PLAIN, 1);
    take_requests(&state);
    {
        let mut state = state.lock().unwrap();
        state.key_error = Some(Error::Timeout);
        state.sleeps_after_change = true;
    }
    let change = plain(A, None, MUTE);
    // This one waits when the keyboard falls asleep.
    let next = plain(D, None, NEXT);

    harness.send_at([command(change), command(next)], 2);

    assert_eq!(take_requests(&state), ["change key"]);
    harness.assert_waits_for_sleeper(1);
    assert_eq!(
        harness.take_key_answers(),
        [
            Answer::Refused(change),
            Answer::Failed(FailureReason::TimedOut),
            Answer::Refused(next),
            Answer::Failed(FailureReason::NotConnected),
        ]
    );
    assert_eq!(harness.keys_on(KeyLayer::Plain), Some(stored(&[])));

    // It has taken the first one all the same.
    state.lock().unwrap().is_silent = false;
    report(&state, DeviceEvent::Connected);
    assert_eq!(harness.key_reads(&state, [20]), ["keys"]);
    assert_eq!(harness.keys_on(KeyLayer::Plain), Some(stored(&[(A, MUTE)])));
}

#[test]
fn layer_that_cannot_be_read_leaves_the_other_one_alone() {
    let dir = TempDir::new("keys-one-odd");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    state.lock().unwrap().odd_layer = Some(KeyLayer::WithFn);
    harness.look_at_keys(PLAIN, 1);
    take_requests(&state);

    harness.look_at_keys(WITH_FN, 2);
    assert_eq!(harness.key_reads(&state, 3..=90), [""; 0]);
    assert_eq!(harness.known_tables(), [true, false, false]);

    harness.send_at([command(with_fn(A, None, MUTE))], 91);
    // Its second try in a row, so there is no third one.
    let requests = take_requests(&state);
    assert_eq!(reads_in(&requests), ["keys with Fn"]);
    harness.look_at_keys(PLAIN, 92);
    assert_eq!(reads_in(&take_requests(&state)), ["keys"]);
}

#[test]
fn unreadable_keys_after_a_change_are_tried_once_more_and_then_left() {
    let dir = TempDir::new("keys-unreadable");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    harness.look_at_keys(PLAIN, 1);
    state.lock().unwrap().odd_layer = Some(KeyLayer::Plain);
    let change = plain(A, None, MUTE);
    take_requests(&state);

    harness.send_at([command(change)], 2);

    assert_eq!(take_requests(&state), ["change key", "keys", "keys"]);
    assert_eq!(harness.key_reads(&state, 3..=90), [""; 0]);
    // What was read before the change is not true any more.
    assert_eq!(harness.keys_on(KeyLayer::Plain), None);
    assert_eq!(harness.take_key_answers(), [Answer::Taken(change)]);
}

#[test]
fn change_of_a_key_is_refused_before_anything_is_sent() {
    let sleeps = |harness: &mut Harness, state: &Mutex<SleeperState>| {
        fall_asleep_at(harness, state, Duration::from_secs(1));
    };
    let has_no_backup = |_: &mut Harness, state: &Mutex<SleeperState>| {
        state.lock().unwrap().stored = Some(STORED);
    };
    let stores_no_keys = |harness: &mut Harness, _: &Mutex<SleeperState>| {
        harness.worker.slots[0].capabilities.stored_keys = None;
    };
    let has_no_fn_layer = |harness: &mut Harness, _: &Mutex<SleeperState>| {
        let spec = harness.worker.slots[0].capabilities.stored_keys.as_mut();
        spec.unwrap().has_fn_layer = false;
    };
    let is_not_known = |harness: &mut Harness, _: &Mutex<SleeperState>| {
        harness.worker.slots.clear();
    };
    let cases: [(Prepare<'_>, FailureReason); 5] = [
        (&sleeps, FailureReason::NotConnected),
        (&has_no_backup, FailureReason::NoBackup),
        (&stores_no_keys, FailureReason::Unsupported),
        (&has_no_fn_layer, FailureReason::Unsupported),
        (&is_not_known, FailureReason::NotConnected),
    ];
    for (prepare, reason) in cases {
        let dir = TempDir::new("keys-not-sent");
        let (mut harness, state) = key_harness(&dir, Connection::Wireless);
        prepare(&mut harness, &state);
        take_requests(&state);
        let change = with_fn(A, None, MUTE);

        harness.send_at([command(change)], 2);

        assert_eq!(state.lock().unwrap().changed_keys, []);
        let answers = [Answer::Refused(change), Answer::Failed(reason)];
        assert_eq!(harness.take_key_answers(), answers);
    }
}

#[test]
fn waiting_change_gives_way_only_to_one_of_the_same_key_and_layer() {
    let press = |modifiers| {
        Some(KeyWork::Press {
            modifiers,
            key: KeyUsage(22),
        })
    };
    let ctrl = press(Modifiers::CTRL);
    let both = press(Modifiers::CTRL.toggled(Modifiers::SHIFT));
    for (asked, sent) in [
        // Ctrl, then Shift: one write, from what the key did before both.
        (
            vec![plain(A, None, ctrl), plain(A, ctrl, both)],
            vec![plain(A, None, both)],
        ),
        (
            vec![plain(A, None, MUTE), plain(A, MUTE, MUTE)],
            vec![plain(A, None, MUTE)],
        ),
        // Back to the first choice, past the change of another key.
        (
            vec![
                plain(A, None, MUTE),
                plain(D, None, NEXT),
                plain(A, MUTE, NEXT),
                plain(A, NEXT, None),
            ],
            vec![plain(D, None, NEXT), plain(A, None, None)],
        ),
        (
            vec![plain(A, None, MUTE), with_fn(A, None, NEXT)],
            vec![plain(A, None, MUTE), with_fn(A, None, NEXT)],
        ),
        // The other layer is another table and stops nothing.
        (
            vec![
                plain(A, None, MUTE),
                with_fn(A, None, MUTE),
                plain(A, MUTE, NEXT),
            ],
            vec![with_fn(A, None, MUTE), plain(A, None, NEXT)],
        ),
    ] {
        let dir = TempDir::new("keys-queue");
        let (mut harness, state) = key_harness(&dir, Connection::Wireless);

        harness.send_at(asked.iter().copied().map(command), 1);

        assert_eq!(state.lock().unwrap().changed_keys, sent, "{asked:?}");
        let answers: Vec<_> = sent.into_iter().map(Answer::Taken).collect();
        assert_eq!(harness.take_key_answers(), answers);
    }
}

#[test]
fn same_choice_after_the_first_one_was_sent_is_answered_too() {
    let dir = TempDir::new("keys-twice");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    let (first, second) = (plain(A, None, MUTE), plain(A, MUTE, MUTE));
    let commands = harness.commands.clone();
    state.lock().unwrap().during_change = Some(Box::new(move || {
        commands.send(command(second)).unwrap();
    }));

    harness.send_at([command(first)], 1);

    let answers = [first, second].map(Answer::Taken);
    assert_eq!(harness.take_key_answers(), answers);
}

#[test]
fn waiting_changes_of_keys_and_pairs_are_sent_in_order() {
    let separate = PairChange::Separate(A, D);
    let key = |change| (SLEEPER_KEY, Change::StoredKey(change));
    let pair = |change| (SLEEPER_KEY, Change::KeyPair(change));
    let (default, mute) = (plain(A, MUTE, None), plain(A, None, MUTE));
    let elsewhere = KeyChange { part: F, ..mute };
    let (fn_mute, fn_default) = (with_fn(A, None, MUTE), with_fn(A, MUTE, None));
    for (asked, waiting) in [
        // The last one needs the key out of its pair.
        (
            vec![key(default), pair(latest(A, D)), pair(separate), key(mute)],
            vec![key(default), pair(separate), key(mute)],
        ),
        (
            vec![key(default), pair(latest(A, D)), key(mute)],
            vec![key(default), pair(latest(A, D)), key(mute)],
        ),
        // The second pair needs the key to be plain again.
        (
            vec![pair(separate), key(mute), key(default), pair(latest(A, D))],
            vec![
                pair(separate),
                key(KeyChange {
                    seen: mute.seen,
                    ..default
                }),
                pair(latest(A, D)),
            ],
        ),
        (
            vec![pair(latest(A, D)), key(elsewhere), pair(separate)],
            vec![key(elsewhere), pair(separate)],
        ),
        // With Fn a key is in no pair.
        (
            vec![pair(latest(A, D)), key(fn_mute), pair(separate)],
            vec![key(fn_mute), pair(separate)],
        ),
        (
            vec![key(fn_mute), pair(separate), key(fn_default)],
            vec![
                pair(separate),
                key(KeyChange {
                    seen: fn_mute.seen,
                    ..fn_default
                }),
            ],
        ),
    ] {
        let dir = TempDir::new("keys-pairs-queue");
        let (mut harness, _state) = key_harness(&dir, Connection::Wireless);

        for (_, change) in &asked {
            harness.worker.queue(match change {
                Change::StoredKey(change) => command(*change),
                Change::KeyPair(change) => pair_command(*change),
                other => panic!("not asked here: {other}"),
            });
        }

        assert_eq!(harness.worker.pending, waiting, "{asked:?}");
    }
}

#[test]
fn waiting_keys_settings_colors_and_other_devices_leave_each_other_alone() {
    let dir = TempDir::new("keys-others");
    let (mut harness, _state) = key_harness(&dir, Connection::Wireless);
    let colors = Command::ChangeKeyColors {
        device: SLEEPER_KEY,
        colors: [(A, RgbColor::new(0xFF, 0, 0))].into_iter().collect(),
        turns_on: true,
    };
    let light = stored_light("on snow 80 2 - rainbow");
    let (first, second) = (plain(A, None, MUTE), plain(A, MUTE, NEXT));

    for command in [
        command(first),
        Command::Apply(SLEEPER_KEY, brightness(33)),
        Command::Apply(SLEEPER_KEY, light),
        colors,
        Command::ChangeStoredKey {
            device: KEY,
            change: second,
        },
    ] {
        harness.worker.queue(command);
    }

    let pending = &harness.worker.pending;
    assert_eq!(pending[0], (SLEEPER_KEY, Change::StoredKey(first)));
    assert_eq!(pending[1], (SLEEPER_KEY, Change::Setting(brightness(33))));
    assert!(matches!(pending[2], (SLEEPER_KEY, Change::KeyColors(_))));
    assert_eq!(pending[3], (KEY, Change::StoredKey(second)));
}

#[test]
fn keys_chosen_right_before_the_exit_are_sent_in_order_while_there_is_time() {
    let changes = [plain(A, None, MUTE), with_fn(D, None, NEXT)];
    for (has_backup, change_ms, sent) in [
        (true, 0, &changes[..]),
        // The second one would still be written when the app ends.
        (true, 1060, &changes[..1]),
        // There is no time to make a backup.
        (false, 0, &[]),
    ] {
        let dir = TempDir::new("keys-exit");
        let (mut harness, state) = key_harness(&dir, Connection::Wireless);
        let log = dir.0.join("worker.log");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        harness.worker.set_backup_folder(dir.0.clone());
        {
            let mut state = state.lock().unwrap();
            state.stored = (!has_backup).then_some(STORED);
            state.change_time = Duration::from_millis(change_ms);
            harness.worker.environment.busy = Arc::clone(&state.busy);
        }
        for change in changes {
            harness.worker.queue(command(change));
        }

        harness.worker.finish();

        assert_eq!(state.lock().unwrap().changed_keys, sent);
        // Nothing is read any more.
        assert_eq!(take_requests(&state), vec!["change key"; sent.len()]);
        let log = fs::read_to_string(log).unwrap();
        let left_out = log.matches("at exit: left out").count();
        assert_eq!(left_out, changes.len() - sent.len(), "{log}");
    }
}

#[test]
fn pair_and_key_that_wait_at_the_exit_share_its_time() {
    let changes = [
        pair_command(PairChange::Separate(A, D)),
        command(plain(A, None, MUTE)),
    ];
    for (change_ms, sent) in [
        (0, vec!["change key pair", "change key"]),
        (1060, vec!["change key pair"]),
    ] {
        let dir = TempDir::new("keys-pair-exit");
        let (mut harness, state) = key_harness(&dir, Connection::Wireless);
        {
            let mut state = state.lock().unwrap();
            state.change_time = Duration::from_millis(change_ms);
            harness.worker.environment.busy = Arc::clone(&state.busy);
        }
        for change in changes.clone() {
            harness.worker.queue(change);
        }

        harness.worker.finish();

        assert_eq!(take_requests(&state), sent);
    }
}

#[test]
fn log_names_the_key_and_the_kind_of_work_but_not_what_is_typed() {
    let dir = TempDir::new("keys-log");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    let log = dir.0.join("worker.log");
    harness.worker.log_to(&log, LOG_LIMIT).unwrap();
    harness.look_at_keys(WITH_FN, 1);
    let unknown = StoredWork::Other([0xE1, 0xE2, 0xE3, 0xE4]);
    {
        let mut state = state.lock().unwrap();
        let keys = state.stored_keys.get_mut(&KeyLayer::WithFn).unwrap();
        keys.works.insert(A, unknown);
    }
    let change = KeyChange {
        seen: unknown,
        ..with_fn(
            A,
            None,
            Some(KeyWork::Press {
                modifiers: Modifiers::CTRL,
                key: KeyUsage(222),
            }),
        )
    };

    harness.worker.queue(command(change));
    harness.turn_at_second(2);
    harness.worker.queue(command(change));
    harness.worker.finish();

    let log = fs::read_to_string(log).unwrap();
    let key = "KeyChange { layer: WithFn, part: PartId(4), seen: Other, wanted: Some(Press) }";
    assert!(log.contains(&format!("change key {key}: ok")), "{log}");
    assert!(
        log.contains(&format!("apply key {key} at exit: ok")),
        "{log}"
    );
    assert!(log.contains("for its keys with Fn: Ok(())"), "{log}");
    for typed in ["222", "225", "CTRL"] {
        assert!(!log.contains(typed), "{log}");
    }
}

#[test]
fn failed_key_is_over_when_it_was_changed_all_the_same() {
    let dir = TempDir::new("stored-keys-made");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    harness.look_at_keys(PLAIN, 1);
    state.lock().unwrap().key_error = Some(odd_reply());

    harness.send_at([command(plain(A, None, MUTE))], 2);

    let messages = harness.take_messages();
    assert_eq!(failures(&messages).len(), 1);
    assert_eq!(ended(&messages), failures(&messages));
}

#[test]
fn refused_key_is_over_once_one_is_taken() {
    let dir = TempDir::new("stored-keys-over");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    state.lock().unwrap().key_error = Some(odd_reply());
    harness.send_at([command(plain(A, None, MUTE))], 1);
    let refused = failures(&harness.take_messages());
    assert_eq!(refused.len(), 1);

    harness.send_at([command(plain(D, None, NEXT))], 2);

    assert_eq!(ended(&harness.take_messages()), refused);
}

#[test]
fn second_choice_is_not_refused_because_the_first_one_was() {
    for (keeps_keys, seen) in [(true, None), (false, MUTE)] {
        for wanted in [NEXT, None] {
            let dir = TempDir::new("stored-keys-second");
            let (mut harness, state) = key_harness(&dir, Connection::Wireless);
            harness.look_at_keys(WITH_FN, 1);
            {
                let mut state = state.lock().unwrap();
                state.key_error = Some(odd_reply());
                state.keeps_keys = keeps_keys;
            }
            let (first, second) = (with_fn(A, None, MUTE), with_fn(A, MUTE, wanted));
            let elsewhere = [plain(A, MUTE, NEXT), with_fn(D, MUTE, NEXT)];
            let commands = harness.commands.clone();
            state.lock().unwrap().during_change = Some(Box::new(move || {
                for change in elsewhere.into_iter().chain([second]) {
                    commands.send(command(change)).unwrap();
                }
            }));

            harness.send_at([command(first)], 2);

            let sent = with_fn(A, seen, wanted);
            let changed = state.lock().unwrap().changed_keys.clone();
            let [_, other_layer, other_key, last] = changed[..] else {
                panic!("four changes: {changed:?}");
            };
            assert_eq!([other_layer, other_key], elsewhere);
            assert_eq!(last, sent, "{keeps_keys}");
            assert_eq!(
                harness.take_key_answers().last(),
                Some(&Answer::Taken(sent))
            );
        }
    }
}

#[test]
fn failed_factory_work_of_a_media_key_is_over_when_it_was_changed_all_the_same() {
    let dir = TempDir::new("stored-keys-factory");
    let (mut harness, state) = key_harness(&dir, Connection::Wireless);
    // With Fn only the shortcuts are listed.
    let mute = KeyWork::Media(MediaKey::Mute);
    {
        let mut state = state.lock().unwrap();
        let keys = state.stored_keys.get_mut(&KeyLayer::Plain).unwrap();
        keys.defaults.insert(F, mute);
        let keys = state.stored_keys.get_mut(&KeyLayer::WithFn).unwrap();
        keys.works.insert(F, work(NEXT));
        state.reads_as_default = Some(mute);
        state.key_error = Some(odd_reply());
    }
    harness.look_at_keys(PLAIN, 1);
    harness.look_at_keys(WITH_FN, 2);

    harness.send_at([command(with_fn(F, NEXT, MUTE))], 3);

    let messages = harness.take_messages();
    assert_eq!(failures(&messages).len(), 1);
    assert_eq!(ended(&messages), failures(&messages));
}
