//! The pairs of keys that a keyboard stores: the tab "Snap Tap".

use std::time::Duration;

use mygearpanel_app::devices::PairChange;
use mygearpanel_app::pair_pick::{PairPick, PairsMsg};
use mygearpanel_core::{
    Connection, HalfPair, KeyLayer, KeyPair, KeyPairs, KeyWork, KeyboardFunction, MediaKey,
    PairRule, PartLabel, StoredKeys, StoredWork,
};
use mygearpanel_ui::{HeldKey, ScanCode};

use super::*;

/// The numbers of A, B, D, F and S.
const A: PartId = PartId(4);
const B: PartId = PartId(5);
const D: PartId = PartId(7);
const F: PartId = PartId(9);
const S: PartId = PartId(22);

/// The place of the tab.
const SNAP_TAP_TAB: usize = 2;

/// Returns the keyboard with the pairs A and D (the latest works) and W and S.
fn keyboard() -> DeviceView {
    devices_in(SampleState::KeyboardSnapTap).remove(0)
}

/// Returns the keyboard after `change` of its pairs.
fn keyboard_with(change: impl FnOnce(&mut KeyPairs)) -> DeviceView {
    let mut keyboard = keyboard();
    change(keyboard.key_pairs.as_mut().unwrap());
    keyboard
}

/// Starts the app on the tab of `keyboard`, in a window where nothing has to be
/// scrolled.
fn app_with(keyboard: &DeviceView) -> TestApp {
    let mut app = app_in(LARGE_WINDOW, keyboard, false);
    app.worker(Msg::SelectTab(SNAP_TAP_TAB));
    app.effects();
    app
}

fn pair(first: PartId, second: PartId, rule: PairRule) -> KeyPair {
    KeyPair {
        first,
        second,
        rule,
    }
}

/// Clicks the key with this `label` on the drawing, which is painted first.
fn click_key(app: &mut TestApp, label: &str) {
    let (_, at) = app.clickables(label)[0];
    app.click_at(at);
}

/// Returns what the app asked of the pairs since the last call. It asks for nothing
/// else meanwhile.
fn asked(app: &mut TestApp) -> Vec<PairChange> {
    let effects = app.effects().into_iter();
    let changes = effects.map(|effect| match effect {
        Effect::ChangeKeyPair(_, change) => change,
        other => panic!("{other:?}"),
    });
    changes.collect()
}

/// Lets the keyboard do `change`, after which it has `pairs`.
fn take(app: &mut TestApp, change: PairChange, pairs: &[KeyPair]) {
    let keyboard = keyboard_with(|stored| stored.pairs = pairs.to_vec());
    let key = keyboard.key;
    app.worker(Msg::DevicesChanged(vec![keyboard]));
    app.worker(Msg::KeyPairTaken(key, change));
}

fn refuse(app: &mut TestApp, change: PairChange) {
    let device = keyboard().key;
    app.worker(Msg::KeyPairRefused(device, change));
    app.worker(Msg::ApplyFailed(DeviceFailure {
        device,
        action: FailedAction::ChangeKeyPair,
        setting: None,
        reason: FailureReason::TimedOut,
    }));
}

/// Returns the names of the tiles, for the keys with these labels.
fn tile_names(app: &TestApp, first: &str, second: &str) -> [String; 4] {
    let strings = app.strings();
    [
        strings.pair_latest.to_owned(),
        (strings.pair_always)(first),
        (strings.pair_always)(second),
        strings.pair_neither.to_owned(),
    ]
}

/// Returns the name of the chosen tile: the one with an outline.
fn chosen(app: &TestApp, first: &str, second: &str) -> Option<String> {
    let root = app.program.root();
    let accent = app.program.theme().colors.accent;
    let canvas = app.painted();
    let names = tile_names(app, first, second);
    let mut chosen = names.into_iter().filter(|name| {
        let (id, _) = app.clickables(name)[0];
        let tile = root.find(id).unwrap().rect();
        canvas.calls().iter().any(|call| match call {
            DrawCall::StrokeRect { rect, stroke, .. } => {
                *rect == tile.inset(stroke.width / 2.0, stroke.width / 2.0)
                    && stroke.color == accent
            }
            _ => false,
        })
    });
    let first = chosen.next();
    assert_eq!(chosen.next(), None, "one at most");
    first
}

/// Tells whether keys can be picked on the drawing of the keyboard, which is always there.
fn takes_picks(app: &TestApp) -> bool {
    assert!(app.shows("Caps") && app.shows("PgDn"));
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    ids.any(|id| root.is_pickable(id))
}

/// Tells whether the pair of the keys with these labels is there as a button.
fn has_button(app: &TestApp, first: &str, second: &str) -> bool {
    let name = (app.strings().key_pair)(first, second);
    !app.clickables(&name).is_empty()
}

#[test]
fn pairs_look_like_choices_and_not_like_actions() {
    let mut app = app_with(&keyboard());
    let colors = Theme::dark().colors;
    let strings = app.strings();
    let [first, second] = [("A", "D"), ("W", "S")].map(|(a, b)| (strings.key_pair)(a, b));
    let faces =
        |app: &TestApp| [&*first, &*second, strings.new_pair].map(|name| app.fill_below(name));

    assert_eq!(faces(&app), [colors.accent, colors.control, colors.control]);

    let mut asleep = keyboard();
    asleep.connection = None;
    app.worker(Msg::DevicesChanged(vec![asleep]));
    let chosen = colors.selected_disabled;
    assert_eq!(faces(&app), [chosen, colors.control, colors.control]);
}

#[test]
fn new_pair_is_two_clicks_and_a_choice_that_sends_one_command() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    assert!(!takes_picks(&app), "only for a new pair");

    app.click(strings.new_pair);
    assert!(takes_picks(&app) && app.shows(strings.pick_two_keys));
    assert!(!app.shows(strings.separate_keys) && !app.shows(strings.pair_latest));
    click_key(&mut app, "B");
    assert!(app.shows(strings.pick_second_key) && !app.shows(strings.pair_latest));
    click_key(&mut app, "F");
    assert!(app.shows(&(strings.key_pair)("B", "F")) && !has_button(&app, "B", "F"));
    assert_eq!(chosen(&app, "B", "F"), None);
    assert!(app.shows(strings.pair_warning) && !app.shows(strings.separate_keys));
    assert_eq!(asked(&mut app), [], "picking sends nothing");

    app.click(&(strings.pair_always)("F"));

    let new = PairChange::Set(pair(B, F, PairRule::Second));
    assert_eq!(asked(&mut app), [new]);
    // It is shown before the keyboard answers.
    assert!(!takes_picks(&app));
    let always_f = Some((strings.pair_always)("F"));
    assert_eq!(chosen(&app, "B", "F"), always_f);
    assert!(has_button(&app, "B", "F") && app.shows(strings.separate_keys));

    let mut pairs = keyboard().key_pairs.unwrap().pairs;
    pairs.push(pair(B, F, PairRule::Second));
    take(&mut app, new, &pairs);
    assert_eq!(chosen(&app, "B", "F"), always_f);
    assert!(app.model().asked_keys.is_empty());
}

#[test]
fn new_pair_can_be_given_up_everywhere() {
    let give_up: [fn(&mut TestApp); 3] = [
        |app| app.click(app.strings().cancel),
        // The button that was clicked has the focus.
        |app| app.key(Key::Escape),
        |app| {
            click_key(app, "B");
            app.key(Key::Escape);
        },
    ];
    for give_up in give_up {
        let mut app = app_with(&keyboard());
        let strings = app.strings();
        app.click(strings.new_pair);
        click_key(&mut app, "F");

        give_up(&mut app);

        assert!(!takes_picks(&app) && app.shows(strings.separate_keys));
        assert_eq!(chosen(&app, "A", "D").as_deref(), Some(strings.pair_latest));
        assert_eq!(asked(&mut app), []);
        app.click(strings.new_pair);
        assert!(app.shows(strings.pick_two_keys), "it starts anew");
    }
}

#[test]
fn choice_of_a_stored_pair_is_sent_only_when_it_is_another() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();

    app.click(&(strings.key_pair)("A", "D"));
    assert_eq!(chosen(&app, "A", "D").as_deref(), Some(strings.pair_latest));
    app.click(strings.pair_latest);
    assert_eq!(asked(&mut app), []);

    app.click(strings.pair_neither);
    app.click(strings.pair_neither);
    let neither = PairChange::Set(pair(A, D, PairRule::Neither));
    assert_eq!(asked(&mut app), [neither]);

    refuse(&mut app, neither);
    assert_eq!(chosen(&app, "A", "D").as_deref(), Some(strings.pair_latest));
    assert!(app.shows(strings.dismiss));
}

#[test]
fn newer_change_of_the_same_keys_is_the_one_that_waits() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.click(strings.pair_neither);
    app.click(&(strings.pair_always)("A"));
    app.click(&(strings.key_pair)("W", "S"));
    app.click(strings.pair_neither);

    let sent = asked(&mut app);
    let waits: Vec<_> = app.model().asked_keys.of(keyboard().key).collect();
    assert_eq!(
        waits,
        sent[1..].iter().map(|&it| it.into()).collect::<Vec<_>>()
    );
    let always_a = Some((strings.pair_always)("A"));

    // The keyboard had begun with the first one before the second came.
    let pairs = [
        pair(A, D, PairRule::Neither),
        pair(PartId(26), PartId(22), PairRule::First),
    ];
    take(&mut app, sent[0], &pairs);
    app.click(&(strings.key_pair)("A", "D"));
    assert_eq!(chosen(&app, "A", "D"), always_a);
    refuse(&mut app, sent[1]);
    assert_eq!(
        chosen(&app, "A", "D").as_deref(),
        Some(strings.pair_neither)
    );
}

#[test]
fn new_pair_that_was_refused_stays_picked_and_is_not_stored() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.click(strings.new_pair);
    click_key(&mut app, "B");
    click_key(&mut app, "F");
    app.click(strings.pair_latest);
    let new = asked(&mut app)[0];

    refuse(&mut app, new);

    assert!(!has_button(&app, "B", "F") && !app.shows(strings.separate_keys));
    assert!(takes_picks(&app));
    assert_eq!(chosen(&app, "B", "F"), None);
    // At most the ball goes back to the middle.
    app.program.advance(Duration::from_millis(150));
    assert_eq!(app.program.next_picture(), None, "its example ended");
}

#[test]
fn pair_that_the_keyboard_fell_asleep_on_stays_in_view_until_it_is_back() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.click(strings.pair_neither);
    let change = asked(&mut app)[0];

    refuse(&mut app, change);
    let mut asleep = keyboard();
    asleep.connection = None;
    app.worker(Msg::DevicesChanged(vec![asleep]));

    assert!(!app.shows(strings.pairs_not_read_asleep));
    let name = (strings.key_pair)("A", "D");
    assert!(app.shows(&name) && app.shows(strings.pair_neither));
    assert_eq!(app.clickables(strings.pair_neither), []);

    // It had taken the change before it fell asleep.
    let back = keyboard_with(|stored| stored.pairs[0].rule = PairRule::Neither);
    app.worker(Msg::DevicesChanged(vec![back]));
    assert_eq!(
        chosen(&app, "A", "D").as_deref(),
        Some(strings.pair_neither)
    );
    assert_eq!(asked(&mut app), [], "it is read, not sent again");
}

#[test]
fn separating_a_pair_shows_the_next_one() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();

    app.focus(|msg| matches!(msg, Msg::ChangeKeyPair(_, PairChange::Separate(..))));
    app.key(Key::Activate);
    app.key(Key::Activate);

    let separate = PairChange::Separate(A, D);
    assert_eq!(asked(&mut app), [separate], "the next pair stays");
    assert!(!has_button(&app, "A", "D"));
    let always_w = Some((strings.pair_always)("W"));
    assert_eq!(chosen(&app, "W", "S"), always_w);

    refuse(&mut app, separate);
    assert!(has_button(&app, "A", "D"), "it is still there");
}

/// Clicks the element that shows `text` twice, as fast as a double click.
pub(super) fn double_click(app: &mut TestApp, text: &str) {
    let (_, at) = app.clickables(text)[0];
    app.click_at(at);
    app.program.advance(Duration::from_millis(100));
    app.click_at(at);
}

#[test]
fn double_click_on_cancel_does_not_separate_the_pair_that_comes_back() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.click(strings.new_pair);

    double_click(&mut app, strings.cancel);

    assert!(app.shows(strings.separate_keys));
    assert_eq!(asked(&mut app), []);
}

#[test]
fn double_click_on_separate_separates_one_pair() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();

    double_click(&mut app, strings.separate_keys);
    assert_eq!(asked(&mut app), [PairChange::Separate(A, D)]);

    app.program.advance(Duration::from_secs(1));
    app.click(strings.separate_keys);
    assert_eq!(asked(&mut app).len(), 1, "after a pause it is meant");
}

#[test]
fn double_click_on_a_rule_of_a_new_pair_stores_that_rule() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.click(strings.new_pair);
    click_key(&mut app, "B");
    click_key(&mut app, "F");
    // The name is in the lower part of the tile.
    let (_, at) = app.clickables(strings.pair_latest)[0];

    app.click_at(at);
    app.click_at(at);

    let latest = PairChange::Set(pair(B, F, PairRule::Latest));
    assert_eq!(asked(&mut app), [latest]);
}

#[test]
fn shown_pair_follows_what_was_changed_elsewhere() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.click(&(strings.key_pair)("W", "S"));

    let changed = keyboard_with(|stored| stored.pairs[1].rule = PairRule::Second);
    app.worker(Msg::DevicesChanged(vec![changed]));
    let always_s = Some((strings.pair_always)("S"));
    assert_eq!(chosen(&app, "W", "S"), always_s);

    let gone = keyboard_with(|stored| {
        stored.pairs.remove(1);
    });
    app.worker(Msg::DevicesChanged(vec![gone]));
    assert_eq!(chosen(&app, "A", "D").as_deref(), Some(strings.pair_latest));

    let none = keyboard_with(|stored| stored.pairs.clear());
    app.worker(Msg::DevicesChanged(vec![none]));
    assert!(app.shows(strings.no_key_pairs) && !app.shows(strings.separate_keys));
    assert_eq!(asked(&mut app), []);
}

#[test]
fn another_device_drops_the_picked_pair() {
    let mut app = app_with(&keyboard());
    app.worker(Msg::DevicesChanged(vec![keyboard(), mouse()]));
    app.click(app.strings().new_pair);
    assert_ne!(app.model().pair_pick, PairPick::default());

    app.worker(Msg::SelectDevice(1));
    assert_eq!(app.model().pair_pick, PairPick::default());

    app.worker(Msg::SelectDevice(0));
    app.worker(Msg::SelectTab(SNAP_TAP_TAB));
    app.click(app.strings().new_pair);
    app.worker(Msg::DevicesChanged(vec![mouse()]));
    assert_eq!(app.model().pair_pick, PairPick::default());
}

#[test]
fn key_that_cannot_be_paired_says_why() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.click(strings.new_pair);

    click_key(&mut app, "Pau");
    assert!(app.shows(&(strings.key_does_something_else)("Pause")));
    assert!(app.shows(strings.open_keys));
    click_key(&mut app, "Fn");
    assert!(app.shows(&(strings.key_cannot_be_paired)("Fn")));
    let at = app.icon(Glyph::VOLUME_UP);
    app.click_at(at);
    let volume = (strings.key_cannot_be_paired)(strings.volume_up);
    assert!(app.shows(&volume), "{:?}", app.texts());

    click_key(&mut app, "B");
    click_key(&mut app, "A");
    assert!(app.shows(strings.key_is_in_pair) && !app.shows(strings.open_keys));
    click_key(&mut app, "F");
    assert!(app.shows(&(strings.key_pair)("B", "F")), "B stayed picked");
    assert_eq!(asked(&mut app), []);
}

#[test]
fn keyboard_that_is_full_says_so_and_still_changes_its_pairs() {
    let mut full = keyboard();
    full.capabilities.key_pairs = Some(2);
    let mut app = app_with(&full);
    let strings = app.strings();

    assert!(app.shows(&(strings.no_room_for_pairs)(2)) && !app.shows(strings.new_pair));

    app.click(strings.pair_neither);
    assert_eq!(asked(&mut app).len(), 1);
    app.click(strings.separate_keys);
    assert!(app.shows(strings.new_pair));
}

#[test]
fn pair_stored_in_part_can_only_be_separated() {
    let half = |key, partner| HalfPair { key, partner };
    let broken = keyboard_with(|stored| {
        stored.pairs.remove(0);
        stored.halves = vec![half(A, D), half(D, A)];
    });
    let mut app = app_with(&broken);
    let strings = app.strings();

    let name = (strings.key_pair)("A", "D");
    app.click(&name);

    assert!(app.shows(strings.pair_stored_in_part) && !app.shows(strings.pair_latest));
    assert!(!app.shows(strings.pair_warning));
    app.click(strings.separate_keys);
    assert_eq!(asked(&mut app), [PairChange::Separate(A, D)]);
}

#[test]
fn keys_with_the_same_label_are_told_apart() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    let shifts = [(strings.left_key)("Shift"), (strings.right_key)("Shift")];
    app.click(strings.new_pair);

    let keys = app.clickables("Shift");
    for at in [keys[0].1, shift_on_the_right(&app)] {
        app.click_at(at);
    }

    let [left, right] = &shifts;
    assert!(app.shows(&(strings.key_pair)(left, right)));
    app.click(&(strings.pair_always)(right));
    assert_eq!(asked(&mut app).len(), 1);
}

#[test]
fn key_of_the_number_pad_is_called_by_its_full_name() {
    // Enter has another label on the number pad, "Ent".
    let (enter, number_pad) = (PartId(40), PartId(88));
    let keyboard = keyboard_with(|stored| {
        stored.pairs = vec![pair(enter, number_pad, PairRule::Latest)];
    });

    let app = app_with(&keyboard);

    let strings = app.strings();
    let [first, second] = ["Enter", "Num Enter"];
    assert!(app.shows(&(strings.pair_always)(first)));
    assert!(app.shows(&(strings.pair_always)(second)));
}

/// Returns where the right Shift is on the drawing.
fn shift_on_the_right(app: &TestApp) -> Point {
    let canvas = app.painted();
    let calls = canvas.calls().iter().filter_map(|call| match call {
        DrawCall::Text { text, rect, .. } if text == "Shift" => Some(rect.center()),
        _ => None,
    });
    calls.max_by(|a, b| a.x.total_cmp(&b.x)).unwrap()
}

/// Returns the signs of the switch that are shown: on, off, not known.
fn signs(app: &TestApp) -> [bool; 3] {
    let strings = app.strings();
    [
        strings.snap_tap_on,
        strings.snap_tap_off,
        strings.snap_tap_not_known,
    ]
    .map(|sign| app.shows(sign))
}

#[test]
fn state_of_the_switch_is_a_sign_with_the_key_that_changes_it() {
    let states = [
        (None, [false, false, true]),
        (Some(true), [true, false, false]),
        (Some(false), [false, true, false]),
    ];
    for (pairs_on, expected) in states {
        let keyboard = DeviceView {
            pairs_on,
            ..keyboard()
        };
        let mut app = app_with(&keyboard);
        let strings = app.strings();
        let line = match pairs_on {
            Some(true) => strings.press_to_switch_off,
            Some(false) => strings.press_to_switch_on,
            None => strings.press_to_know,
        }("Fn+S");
        let is_told = |app: &TestApp| signs(app) == expected && app.shows(&line);

        assert!(is_told(&app), "{pairs_on:?}");
        for sign in [
            strings.snap_tap_on,
            strings.snap_tap_off,
            strings.snap_tap_not_known,
        ] {
            assert_eq!(app.clickables(sign), [], "no control");
        }
        // Everything can be changed in every state, and that does not change it.
        app.click(strings.pair_neither);
        let change = PairChange::Set(pair(A, D, PairRule::Neither));
        assert_eq!(asked(&mut app), [change]);
        assert!(is_told(&app));
        refuse(&mut app, change);
        assert!(is_told(&app));
        app.click(strings.new_pair);
        assert!(is_told(&app) && takes_picks(&app));
        // It sleeps.
        app.worker(Msg::DevicesChanged(vec![DeviceView {
            connection: None,
            ..keyboard
        }]));
        assert!(is_told(&app));
    }
}

#[test]
fn state_of_the_switch_is_told_also_without_a_pair_and_before_they_are_read() {
    let mut empty = keyboard_with(|stored| stored.pairs.clear());
    empty.pairs_on = Some(false);
    let unread = DeviceView {
        key_pairs: None,
        ..empty.clone()
    };
    for keyboard in [empty, unread] {
        assert_eq!(signs(&app_with(&keyboard)), [false, true, false]);
    }
}

#[test]
fn bluetooth_does_not_promise_that_the_keyboard_tells_its_state() {
    let bluetooth = |pairs_on| DeviceView {
        connection: Some(Connection::Bluetooth),
        last_connection: Connection::Bluetooth,
        takes_settings: false,
        pairs_on,
        ..keyboard()
    };

    let app = app_with(&bluetooth(None));
    assert_eq!(signs(&app), [false, false, true]);
    assert!(!app.shows(&(app.strings().press_to_know)("Fn+S")));

    let app = app_with(&bluetooth(Some(false)));
    assert_eq!(signs(&app), [false, true, false]);
}

#[test]
fn line_of_the_switch_names_the_key_that_has_its_function_now() {
    const SWITCH: KeyWork = KeyWork::Keyboard(KeyboardFunction::SwitchPairs);
    const MUTE: StoredWork = StoredWork::Set(KeyWork::Media(MediaKey::Mute));
    let app = |plain: Option<&[(PartId, StoredWork)]>, with_fn: &[(PartId, StoredWork)]| {
        let mut keyboard = keyboard();
        keyboard.pairs_on = Some(false);
        let layer = |works: &[(PartId, StoredWork)], defaults: &[(PartId, KeyWork)]| StoredKeys {
            works: works.iter().copied().collect(),
            defaults: defaults.iter().copied().collect(),
            ..StoredKeys::default()
        };
        let with_fn = layer(with_fn, &[(S, SWITCH)]);
        keyboard.stored_keys.insert(KeyLayer::WithFn, with_fn);
        let plain = plain.map(|works| (KeyLayer::Plain, layer(works, &[])));
        keyboard.stored_keys.extend(plain);
        app_with(&keyboard)
    };
    let switch = StoredWork::Set(SWITCH);
    let right_shift = PartId(0xE5);
    let says = |app: &TestApp, key| app.shows(&(app.strings().press_to_switch_on)(key));

    assert!(says(&app(None, &[]), "Fn+S"));
    assert!(says(&app(None, &[(A, switch)]), "Fn+S"), "the usual one");
    assert!(says(&app(None, &[(S, MUTE), (A, switch)]), "Fn+A"));
    let moved = app(None, &[(S, MUTE), (right_shift, switch)]);
    assert!(says(&moved, "Fn+right Shift"));
    // An arrow in words would not fit the sentence in every language.
    let up = PartId(82);
    let moved = app(None, &[(S, MUTE), (up, switch)]);
    assert!(says(&moved, "Fn+↑"));
    let without_fn = app(Some(&[(F, switch)]), &[(S, MUTE)]);
    assert!(says(&without_fn, "F"));
    for plain in [None, Some(&[][..])] {
        let app = app(plain, &[(S, MUTE)]);
        assert!(app.shows(app.strings().snap_tap_without_key));
        assert!(!says(&app, "Fn+S"));
        assert_eq!(signs(&app), [false, true, false]);
    }
}

#[test]
fn pairs_that_were_not_read_are_not_called_none() {
    let mut keyboard = DeviceView {
        key_pairs: None,
        ..keyboard()
    };
    let mut app = app_with(&keyboard);
    let strings = app.strings();
    // The page cannot tell a read that failed from one that goes on.
    assert!(app.shows(strings.pairs_not_read_open_again) && !app.shows(strings.no_key_pairs));
    assert!(!app.can_send(&Msg::Pairs(PairsMsg::PickPair([A, D]))));
    assert!(!app.can_send(&Msg::Pairs(PairsMsg::New)) && !takes_picks(&app));
    assert_eq!(app.model().pair_pick, PairPick::default());

    // They cannot be read there, however often the tab is opened.
    keyboard.takes_settings = false;
    app.worker(Msg::DevicesChanged(vec![keyboard.clone()]));
    assert!(app.shows(strings.pairs_not_read));

    keyboard.connection = None;
    app.worker(Msg::DevicesChanged(vec![keyboard]));
    assert!(app.shows(strings.pairs_not_read_asleep));

    let none = keyboard_with(|stored| stored.pairs.clear());
    app.worker(Msg::DevicesChanged(vec![none]));
    assert!(app.shows(strings.no_key_pairs) && app.shows(strings.new_pair));
    assert!(!app.shows(strings.separate_keys) && !takes_picks(&app));
    app.click(strings.new_pair);
    assert!(takes_picks(&app));
}

#[test]
fn pair_that_cannot_be_changed_is_only_shown() {
    let asleep = |view: &mut DeviceView| view.connection = None;
    let on_bluetooth = |view: &mut DeviceView| view.takes_settings = false;
    let changes: [fn(&mut DeviceView); 2] = [asleep, on_bluetooth];
    for change in changes {
        let mut app = app_with(&keyboard());
        let strings = app.strings();
        let mut view = keyboard();
        change(&mut view);
        let is_away = view.connection.is_none();

        app.worker(Msg::DevicesChanged(vec![view]));

        assert_eq!(says_silent(&app, strings.press_any_key), is_away);
        assert_eq!(app.shows(strings.keyboard_on_bluetooth), !is_away);
        assert!(app.shows(&(strings.key_pair)("A", "D")) && !has_button(&app, "A", "D"));
        for text in [
            strings.pair_neither,
            strings.separate_keys,
            strings.new_pair,
        ] {
            assert!(app.shows(text) && app.clickables(text).is_empty(), "{text}");
        }
        app.worker(Msg::ChangeKeyPair(
            keyboard().key,
            PairChange::Separate(A, D),
        ));
        assert_eq!(asked(&mut app), []);
    }
}

#[test]
fn change_that_waits_goes_with_the_keyboard() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.click(strings.pair_neither);

    let mut asleep = keyboard();
    asleep.connection = None;
    app.worker(Msg::DevicesChanged(vec![asleep]));

    assert!(app.model().asked_keys.is_empty());
}

#[test]
fn tab_is_there_only_for_a_keyboard_with_pairs() {
    let mut without = keyboard();
    without.capabilities.key_pairs = None;

    for (view, expected) in [(keyboard(), true), (without, false)] {
        let app = app_with(&view);
        let strings = app.strings();
        let shown = [strings.snap_tap, strings.snap_tap_title].map(|text| app.shows(text));
        assert_eq!(shown, [expected; 2]);
        assert!(
            !app.shows(strings.debounce_of_all_keys),
            "it is on the tab with the keys"
        );
    }
}

/// Returns the drawing on which keys can be picked.
fn drawing(app: &TestApp) -> WidgetId {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    ids.find(|&id| root.pick(id, Pick::Move(1, 0)).is_some())
        .unwrap()
}

#[test]
fn pair_can_be_made_and_separated_with_the_keyboard_alone() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.focus(|msg| *msg == Msg::Pairs(PairsMsg::New));
    app.key(Key::Activate);
    let map = drawing(&app);
    app.focus_element(map);

    // From the first key, Esc, along the function keys.
    app.key(Key::Right);
    app.key(Key::Right);
    assert!(app.shows(strings.pick_two_keys), "the cursor picks nothing");
    app.key(Key::Space);
    assert!(app.shows(strings.pick_second_key));
    app.key(Key::Right);
    app.key(Key::Space);
    assert!(app.shows(strings.pair_warning));
    app.focus(|msg| matches!(msg, Msg::ChangeKeyPair(_, PairChange::Set(_))));
    app.key(Key::Activate);
    app.focus(|msg| matches!(msg, Msg::ChangeKeyPair(_, PairChange::Separate(..))));
    app.key(Key::Activate);

    let sent = asked(&mut app);
    let [PairChange::Set(made), PairChange::Separate(first, second)] = sent[..] else {
        panic!("{sent:?}");
    };
    assert_eq!([made.first, made.second], [first, second]);
    assert_eq!(made.rule, PairRule::Latest);

    app.click(strings.new_pair);
    let map = drawing(&app);
    app.focus_element(map);
    app.key(Key::Escape);
    assert!(!takes_picks(&app));
}

#[test]
fn group_of_a_pair_keeps_its_height() {
    let half = |key, partner| HalfPair { key, partner };
    let broken = || {
        keyboard_with(|stored| {
            stored.pairs.pop();
            stored.halves = vec![half(B, F)];
        })
    };
    let rule = |rule| Msg::ChangeKeyPair(keyboard().key, PairChange::Set(pair(A, D, rule)));
    let told = |are_on| DeviceView {
        pairs_on: Some(are_on),
        ..broken()
    };
    let held = |keys: &[ScanCode]| keys.iter().map(|&key| HeldKey::Down(key)).collect();
    let mut both: Vec<_> = held(&[KEY_A, KEY_D]);
    both.push(HeldKey::Together([KEY_A, KEY_D]));
    let states: [(DeviceView, Option<Msg>, Vec<HeldKey>); 8] = [
        (broken(), None, Vec::new()),
        (broken(), None, held(&[KEY_A])),
        (broken(), None, held(&[KEY_A, KEY_D])),
        (broken(), Some(rule(PairRule::Neither)), Vec::new()),
        (broken(), Some(rule(PairRule::Second)), Vec::new()),
        (told(true), None, Vec::new()),
        (told(true), None, both.clone()),
        (told(false), None, Vec::new()),
    ];
    for window in WINDOWS {
        for language in Language::ALL {
            let heights = states.each_ref().map(|(view, msg, held)| {
                let mut app = app_with(view);
                app.program.resize(window, &mut app.canvas);
                app.worker(Msg::SetLanguage(language));
                if let Some(msg) = msg {
                    app.worker(msg.clone());
                }
                app.program.advance(Duration::from_millis(500));
                for &key in held {
                    app.event(InputEvent::Held(key));
                }
                app.page_height()
            });

            assert_eq!(heights, [heights[0]; 8], "{window:?} {language:?}");
        }
    }
}

#[test]
fn drawing_stays_in_its_place_while_a_pair_is_chosen() {
    let click = |key| {
        let mut parts =
            mygearpanel_app::key_actions::key_parts(&mygearpanel_devices::ALU104_LAYOUT);
        let index = parts.position(|part| part.id == key).unwrap();
        Msg::Pairs(PairsMsg::Pick(mygearpanel_ui::widget::MapPick::Part(index)))
    };
    let [q, r, pause] = [PartId(20), PartId(21), PartId(72)].map(click);
    for window in WINDOWS {
        for language in Language::ALL {
            let mut app = app_with(&keyboard());
            app.program.resize(window, &mut app.canvas);
            app.worker(Msg::SetLanguage(language));
            app.worker(Msg::Pairs(PairsMsg::New));
            let place = |app: &TestApp| app.program.root().find(drawing(app)).unwrap().rect();
            let before = place(&app);
            let is_there = |app: &TestApp| (place(app).y - before.y).abs() < 0.01;

            for msg in [&q, &pause, &q, &pause, &q] {
                app.worker(msg.clone());
                assert!(is_there(&app), "{window:?} {language:?}");
            }
            app.worker(r.clone());
            assert!(is_there(&app), "{window:?} {language:?}");
        }
    }
}

const KEY_A: ScanCode = ScanCode::new(0x1E);
const KEY_D: ScanCode = ScanCode::new(0x20);

fn down(app: &mut TestApp, key: ScanCode) {
    app.event(InputEvent::Held(HeldKey::Down(key)));
}

fn up(app: &mut TestApp, key: ScanCode) {
    let after = Duration::from_secs(1);
    app.event(InputEvent::Held(HeldKey::Up { key, after }));
}

/// Returns the texts below the scene of A and D: A arrives, D arrives, both, none though
/// keys are held, and nothing is held.
fn scene_texts(app: &TestApp) -> [String; 5] {
    let strings = app.strings();
    [
        (strings.pair_gets)("A"),
        (strings.pair_gets)("D"),
        (strings.pair_gets_both)("A", "D"),
        strings.pair_gets_nothing.to_owned(),
        (strings.pair_hold)("A", "D"),
    ]
}

/// Returns which of the [`scene_texts`] is shown.
fn seen(app: &TestApp) -> usize {
    if app.shows(&(app.strings().pair_hold_neither)("A", "D")) {
        return NOTHING_HELD;
    }
    let texts = scene_texts(app);
    let mut shown = (0..texts.len()).filter(|&index| app.shows(&texts[index]));
    let first = shown.next().unwrap();
    assert_eq!(shown.next(), None);
    first
}

const FIRST_ARRIVES: usize = 0;
const SECOND_ARRIVES: usize = 1;
const BOTH_ARRIVE: usize = 2;
const NONE_ARRIVES: usize = 3;
const NOTHING_HELD: usize = 4;

#[test]
fn scene_shows_which_held_key_arrives() {
    let mut app = app_with(&keyboard());
    assert_eq!(seen(&app), NOTHING_HELD);

    // The keyboard lets A go for the computer when D works.
    down(&mut app, KEY_A);
    assert_eq!(seen(&app), FIRST_ARRIVES);
    up(&mut app, KEY_A);
    down(&mut app, KEY_D);
    assert_eq!(seen(&app), SECOND_ARRIVES);
    // Snap Tap is off.
    down(&mut app, KEY_A);
    assert_eq!(seen(&app), BOTH_ARRIVE);
    app.event(InputEvent::FocusLost);
    app.event(InputEvent::Held(HeldKey::AllLost));
    assert_eq!(seen(&app), NOTHING_HELD);
    assert_eq!(app.program.next_picture(), None);
    assert_eq!(app.effects(), [], "the app hears of nothing");
}

#[test]
fn scene_tells_that_both_keys_give_nothing_only_when_neither_works() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    let neither = (strings.pair_hold_neither)("A", "D");
    assert!(app.shows(&(strings.pair_hold)("A", "D")) && !app.shows(&neither));

    app.worker(Msg::ChangeKeyPair(
        keyboard().key,
        PairChange::Set(pair(A, D, PairRule::Neither)),
    ));
    app.program.advance(Duration::from_secs(2));

    // The keyboard sends nothing while both are held, so this stays.
    assert!(app.shows(&neither) && !app.shows(&(strings.pair_hold)("A", "D")));
}

#[test]
fn key_of_a_new_pair_does_not_drop_it_when_it_is_held() {
    let space = ScanCode::new(0x39);
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.click(strings.new_pair);
    click_key(&mut app, "B");
    // Before there is a pair, it picks.
    down(&mut app, space);
    app.key(Key::Space);
    up(&mut app, space);
    assert!(app.shows(strings.pick_two_keys), "B was dropped");
    click_key(&mut app, "B");
    click_key(&mut app, "Space");
    assert!(app.shows(strings.pair_warning));

    down(&mut app, space);
    app.key(Key::Space);

    assert!(app.shows(strings.pair_warning));
    assert!(app.shows(&(strings.pair_gets)("Space")));
    up(&mut app, space);
    // Another key still works on the drawing.
    down(&mut app, ScanCode::new(0x1C));
    app.key(Key::Activate);
    assert!(app.shows(strings.pick_second_key), "B stays");
}

/// Plays the example that has just begun; returns what it showed one after the other, and
/// how long it took.
fn play(app: &mut TestApp) -> (Vec<usize>, Duration) {
    let mut shown = vec![seen(app)];
    let mut took = Duration::ZERO;
    while let Some(next) = app.program.next_picture() {
        app.program.advance(next);
        took += next;
        shown.push(seen(app));
        assert!(took < Duration::from_secs(10), "it never ends");
    }
    shown.dedup();
    (shown, took)
}

#[test]
fn choice_plays_what_it_does_once() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    assert_eq!(app.program.next_picture(), None, "never on its own");

    let (first, second) = (FIRST_ARRIVES, SECOND_ARRIVES);
    for (name, middle) in [
        (
            strings.pair_neither.to_owned(),
            vec![first, NONE_ARRIVES, first],
        ),
        ((strings.pair_always)("A"), vec![first]),
        ((strings.pair_always)("D"), vec![first, second, first]),
        (strings.pair_latest.to_owned(), vec![first, second, first]),
        // Chosen already: it is played again.
        (strings.pair_latest.to_owned(), vec![first, second, first]),
    ] {
        app.click(&name);
        app.program.advance(Duration::ZERO);

        let (shown, took) = play(&mut app);

        assert_eq!(shown, [middle, vec![NOTHING_HELD]].concat(), "{name}");
        assert!(took <= Duration::from_millis(1500), "{took:?}");
    }
    assert_eq!(asked(&mut app).len(), 4, "the last click changed nothing");
}

/// Returns where the ball of the scene is.
fn ball(app: &TestApp) -> f32 {
    let painted = app.painted();
    let mut calls = painted.calls().iter();
    let ball = calls.find_map(|call| match call {
        DrawCall::FillRect { rect, .. }
            if (rect.width - 22.0).abs() < 0.01 && (rect.height - 22.0).abs() < 0.01 =>
        {
            Some(rect.x)
        }
        _ => None,
    });
    ball.unwrap()
}

#[test]
fn answer_of_the_keyboard_disturbs_no_movement_of_the_example() {
    let new = pair(B, F, PairRule::Latest);
    let mut pairs = keyboard().key_pairs.unwrap().pairs;
    pairs[0].rule = PairRule::Second;
    let changed = pairs.clone();
    pairs[0].rule = PairRule::Latest;
    pairs.push(new);
    let always_d = pair(A, D, PairRule::Second);
    for (is_new, choice, pairs) in [(false, always_d, changed), (true, new, pairs)] {
        let mut apps = [(); 2].map(|()| {
            let mut app = app_with(&keyboard());
            let strings = app.strings();
            if is_new {
                app.click(strings.new_pair);
                click_key(&mut app, "B");
                click_key(&mut app, "F");
                app.program.advance(Duration::from_secs(1));
                app.click(strings.pair_latest);
            } else {
                app.program.advance(Duration::from_secs(1));
                let middle = ball(&app);
                app.click(&(strings.pair_always)("D"));
                assert!((ball(&app) - middle).abs() < 0.01, "it glides from there");
            }
            app
        });
        for step in 0..150 {
            if step % 3 == 0 {
                take(&mut apps[1], PairChange::Set(choice), &pairs);
            }
            let [quiet, answered] = apps.each_ref().map(ball);
            assert!((quiet - answered).abs() < 0.01, "{is_new}, step {step}");
            for app in &mut apps {
                app.program.advance(Duration::from_millis(10));
            }
        }
        assert_eq!(apps[1].program.next_picture(), None);
    }
}

#[test]
fn example_of_a_new_pair_is_played_when_it_is_stored() {
    let mut app = app_with(&keyboard());
    app.click(app.strings().new_pair);
    click_key(&mut app, "B");
    click_key(&mut app, "F");
    app.program.advance(Duration::from_secs(1));
    assert_eq!(app.program.next_picture(), None);

    app.click(app.strings().pair_latest);

    app.program.advance(Duration::from_millis(100));
    assert!(app.shows(&(app.strings().pair_gets)("B")));
    let new = asked(&mut app)[0];
    let mut pairs = keyboard().key_pairs.unwrap().pairs;
    pairs.push(pair(B, F, PairRule::Latest));
    take(&mut app, new, &pairs);
    assert!(
        app.program.next_picture().is_some(),
        "the answer does not end it"
    );
}

#[test]
fn example_ends_with_a_key_and_with_what_it_is_about() {
    let device = keyboard().key;
    let set = |rule| PairChange::Set(pair(A, D, rule));
    let ends: [fn(&mut TestApp); 6] = [
        |app| down(app, KEY_D),
        |app| app.event(InputEvent::FocusLost),
        |app| app.worker(Msg::SelectTab(0)),
        |app| app.click(&(app.strings().key_pair)("W", "S")),
        |app| app.click(app.strings().new_pair),
        |app| app.click(app.strings().separate_keys),
    ];
    for (index, end) in ends.into_iter().enumerate() {
        let mut app = app_with(&keyboard());
        app.click(app.strings().pair_neither);
        app.program.advance(Duration::from_millis(100));
        assert!(app.program.next_picture().is_some());

        end(&mut app);
        // Or it would be on a tile of the other tab, which moves then.
        app.event(InputEvent::PointerLeft);

        if index == 0 {
            assert_eq!(seen(&app), SECOND_ARRIVES, "what is held now");
        }
        // At most a glide or a key of the drawing that comes up.
        app.program.advance(Duration::from_millis(150));
        assert_eq!(app.program.next_picture(), None, "{index}");
        // Back where it was, it does not go on.
        app.worker(Msg::KeyPairRefused(device, set(PairRule::Neither)));
        app.worker(Msg::SelectTab(SNAP_TAP_TAB));
        app.worker(Msg::Pairs(PairsMsg::PickPair([A, D])));
        app.program.advance(Duration::from_millis(150));
        assert_eq!(app.program.next_picture(), None, "{index}");
    }
}

#[test]
fn without_animations_nothing_moves_but_held_keys_are_shown() {
    let mut app = app_with(&keyboard());
    app.program.set_animations(false);

    app.click(app.strings().pair_neither);
    assert_eq!(app.program.next_picture(), None);
    assert_eq!(seen(&app), NOTHING_HELD);

    down(&mut app, KEY_D);
    assert_eq!(seen(&app), SECOND_ARRIVES);
    assert_eq!(app.program.next_picture(), None);
}

/// Lets both A and D come up after they were down together for a while, as the window tells it.
fn let_both_go(app: &mut TestApp) {
    up(app, KEY_A);
    app.event(InputEvent::Held(HeldKey::Together([KEY_D, KEY_A])));
    up(app, KEY_D);
}

/// Holds A and D together for a while.
fn hold_together(app: &mut TestApp) {
    down(app, KEY_A);
    down(app, KEY_D);
    let_both_go(app);
}

/// Returns how often the check mark is shown.
fn check_marks(app: &TestApp) -> usize {
    let is_check =
        |call: &&DrawCall| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::CHECK);
    app.painted().calls().iter().filter(is_check).count()
}

/// Something the user or the keyboard does.
type Step<'a> = &'a dyn Fn(&mut TestApp);

/// Returns the hint that both keys arrive.
fn hint(app: &TestApp) -> String {
    let strings = app.strings();
    format!(
        "{} {}",
        strings.both_keys_arrive,
        (strings.press_shortcut)("Fn+S")
    )
}

#[test]
fn both_keys_that_arrive_are_a_hint_and_change_no_state() {
    for pairs_on in [None, Some(true)] {
        let keyboard = DeviceView {
            pairs_on,
            ..keyboard()
        };
        let mut app = app_with(&keyboard);
        let before = signs(&app);
        assert!(!app.shows(&hint(&app)));

        hold_together(&mut app);

        assert!(app.shows(&hint(&app)), "{pairs_on:?}");
        assert_eq!(signs(&app), before);
        // The word stays, but it is not vouched for.
        assert_eq!(check_marks(&app), 0);
        app.worker(Msg::PairsSwitched(keyboard.key));
        assert_eq!(check_marks(&app), usize::from(pairs_on == Some(true)));
        hold_together(&mut app);
        assert_eq!(app.effects(), [], "nothing is sent or saved");
        // The battery changes.
        app.worker(Msg::DevicesChanged(vec![keyboard.clone()]));
        assert!(app.shows(&hint(&app)));
    }
}

#[test]
fn hint_goes_with_a_report_a_change_or_the_page() {
    let device = keyboard().key;
    let strings = app_with(&keyboard()).strings();
    let gone: [(&str, Step<'_>); 6] = [
        ("report", &|app| app.worker(Msg::PairsSwitched(device))),
        ("rule", &|app| app.click(strings.pair_neither)),
        ("separated", &|app| app.click(strings.separate_keys)),
        ("other pair", &|app| {
            app.click(&(strings.key_pair)("W", "S"));
            app.click(&(strings.key_pair)("A", "D"));
        }),
        ("new pair", &|app| {
            app.click(strings.new_pair);
            app.click(strings.cancel);
        }),
        ("tab", &|app| {
            app.click(strings.keys);
            app.click(strings.snap_tap);
        }),
    ];
    for (name, go) in gone {
        let mut app = app_with(&keyboard());
        hold_together(&mut app);
        assert!(app.shows(&hint(&app)), "{name}");

        go(&mut app);

        assert!(!app.shows(strings.both_keys_arrive), "{name}");
        assert!(!app.shows(&hint(&app)), "{name}");
    }
}

#[test]
fn both_keys_are_judged_only_where_one_should_be_held_back() {
    let off = DeviceView {
        pairs_on: Some(false),
        ..keyboard()
    };
    let asleep = DeviceView {
        connection: None,
        ..keyboard()
    };
    let half = keyboard_with(|stored| {
        stored.pairs.clear();
        stored.halves = vec![HalfPair { key: A, partner: D }];
    });
    for keyboard in [off, asleep, half] {
        let mut app = app_with(&keyboard);
        hold_together(&mut app);
        assert!(!app.shows(&hint(&app)));
        assert_eq!(app.model().both_arrive, None);
    }

    // The keyboard has not answered yet, and may work as before.
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    app.click(strings.pair_neither);
    hold_together(&mut app);
    assert!(!app.shows(&hint(&app)));

    // Two keys that are not a pair yet.
    let mut app = app_with(&keyboard_with(|stored| stored.pairs.clear()));
    app.click(strings.new_pair);
    click_key(&mut app, "A");
    click_key(&mut app, "D");
    hold_together(&mut app);
    assert!(!app.shows(&hint(&app)));
}

/// Returns two keyboards with the same pairs.
fn two_keyboards() -> [DeviceView; 2] {
    let mut other = keyboard();
    other.info.product_id += 1;
    other.key = DeviceKey::new(other.info.vendor_id, other.info.product_id);
    [keyboard(), other]
}

#[test]
fn hint_stays_when_another_keyboard_tells_its_switch() {
    let [keyboard, other] = two_keyboards();
    let mut app = TestApp::new(vec![keyboard.clone(), other.clone()]);
    app.click(app.strings().snap_tap);
    hold_together(&mut app);

    app.worker(Msg::PairsSwitched(other.key));
    assert!(app.shows(&hint(&app)));

    app.worker(Msg::PairsSwitched(keyboard.key));
    assert!(!app.shows(&hint(&app)));
}

#[test]
fn hint_is_not_on_the_page_of_another_keyboard_with_the_same_pair() {
    let mut app = TestApp::new(two_keyboards().to_vec());
    app.worker(Msg::SelectTab(SNAP_TAP_TAB));
    hold_together(&mut app);
    assert!(app.shows(&hint(&app)));

    for index in [1, 0] {
        app.worker(Msg::SelectDevice(index));
        app.worker(Msg::SelectTab(SNAP_TAP_TAB));
        assert_eq!(
            chosen(&app, "A", "D").as_deref(),
            Some(app.strings().pair_latest)
        );
        assert!(!app.shows(&hint(&app)), "{index}");
    }
}

#[test]
fn keys_held_since_before_the_pair_worked_are_no_hint() {
    let mut app = app_with(&keyboard_with(|stored| stored.pairs.clear()));
    let strings = app.strings();
    app.click(strings.new_pair);
    click_key(&mut app, "A");
    click_key(&mut app, "D");
    down(&mut app, KEY_A);
    down(&mut app, KEY_D);
    app.click(strings.pair_latest);
    let latest = pair(A, D, PairRule::Latest);
    take(&mut app, PairChange::Set(latest), &[latest]);

    let_both_go(&mut app);
    assert!(!app.shows(&hint(&app)));

    hold_together(&mut app);
    assert!(app.shows(&hint(&app)));
}

#[test]
fn keys_held_while_a_pair_is_changed_are_no_hint() {
    // The answer comes while both are held, or between them.
    for is_first_only in [false, true] {
        let mut app = app_with(&keyboard());
        app.click(app.strings().pair_neither);
        down(&mut app, KEY_A);
        if !is_first_only {
            down(&mut app, KEY_D);
        }
        let neither = pair(A, D, PairRule::Neither);
        take(&mut app, PairChange::Set(neither), &[neither]);
        down(&mut app, KEY_D);

        let_both_go(&mut app);
        assert!(!app.shows(&hint(&app)), "{is_first_only}");

        hold_together(&mut app);
        assert!(app.shows(&hint(&app)), "{is_first_only}");
    }
}

#[test]
fn keys_held_since_before_a_report_of_the_switch_are_no_hint() {
    for before in [None, Some(false), Some(true)] {
        let mut app = app_with(&DeviceView {
            pairs_on: before,
            ..keyboard()
        });
        down(&mut app, KEY_A);
        down(&mut app, KEY_D);
        let on = DeviceView {
            pairs_on: Some(true),
            ..keyboard()
        };
        app.worker(Msg::DevicesChanged(vec![on]));
        app.worker(Msg::PairsSwitched(keyboard().key));

        let_both_go(&mut app);
        assert!(!app.shows(&hint(&app)), "{before:?}");

        hold_together(&mut app);
        assert!(app.shows(&hint(&app)), "{before:?}");
    }
}

#[test]
fn sentences_about_a_pair_of_arrows_show_the_arrows() {
    let mut app = app_with(&keyboard());
    app.worker(Msg::SetLanguage(Language::Polish));
    app.click(app.strings().new_pair);
    click_key(&mut app, "←");
    click_key(&mut app, "→");

    // The name has the nominative, which the sentence does not take.
    assert!(app.shows("Przytrzymaj ← lub →"));
    assert!(app.shows("Strzałka w lewo i Strzałka w prawo"));
    app.click(app.strings().pair_latest);
    app.program.advance(Duration::from_millis(100));
    assert!(app.shows("Gra dostaje ←"));
}

#[test]
fn drawing_marks_the_keys_in_a_pair_and_fills_the_pair_in_view() {
    let mut app = app_with(&keyboard());
    let accent = Fill::Solid(app.program.theme().colors.accent);
    let filled = |app: &TestApp| {
        let page = app.program.root().children().last().expect("the page");
        let mut canvas = RecordingCanvas::new();
        let theme = app.program.theme();
        page.children()[1].paint(&mut canvas, theme, &Interaction::default());
        let calls = canvas.calls();
        let faces: Vec<Rect> = calls
            .iter()
            .filter_map(|call| match call {
                DrawCall::FillRect { rect, fill, .. } if *fill == accent => Some(*rect),
                _ => None,
            })
            .collect();
        let on_them = calls.iter().filter_map(|call| match call {
            DrawCall::Text { text, rect, .. } => {
                let is_filled = faces.iter().any(|face| face.contains(rect.center()));
                is_filled.then(|| text.clone())
            }
            _ => None,
        });
        on_them.collect::<Vec<_>>()
    };
    assert_eq!(filled(&app), ["A", "D"]);

    app.click(&(app.strings().key_pair)("W", "S"));
    assert_eq!(filled(&app), ["W", "S"]);

    app.click(app.strings().new_pair);
    assert_eq!(filled(&app), [""; 0]);
    click_key(&mut app, "B");
    app.event(InputEvent::PointerLeft);
    app.program.advance(Duration::from_secs(1));
    assert_eq!(filled(&app), ["B"]);
}

/// Returns where `text` stands.
fn place(app: &TestApp, text: &str) -> Rect {
    let canvas = app.painted();
    let found = canvas.calls().iter().find_map(|call| match call {
        DrawCall::Text {
            text: shown, rect, ..
        } if shown == text => Some(*rect),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("\"{text}\" is not shown"))
}

#[test]
fn warning_stands_right_under_the_pairs_and_above_the_scene() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    let is_between = |app: &TestApp, above: &str| {
        let warning = place(app, strings.pair_warning);
        place(app, above).y < warning.y && warning.y < place(app, strings.pair_latest).y
    };
    assert!(is_between(&app, strings.separate_keys));

    app.click(strings.new_pair);
    click_key(&mut app, "B");
    click_key(&mut app, "F");

    assert!(is_between(&app, strings.cancel));
}

#[test]
fn choosing_a_new_pair_takes_the_place_of_the_pairs() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    let pairs_line = place(&app, strings.separate_keys).center().y;

    app.click(strings.new_pair);

    assert!(!has_button(&app, "A", "D") && !has_button(&app, "W", "S"));
    assert!(!app.shows(strings.new_pair));
    for text in [strings.pick_two_keys, strings.cancel] {
        let line = place(&app, text).center().y;
        assert!((line - pairs_line).abs() < 2.0, "{text}");
    }
}

#[test]
fn keyboard_focus_goes_from_new_pair_to_cancel_and_back() {
    let mut app = app_with(&keyboard());
    let focused = |app: &TestApp| {
        let root = app.program.root();
        let mut ids = root.clickable_ids().into_iter();
        let id = ids.find(|&id| app.has_focus(id))?;
        root.message(id).cloned()
    };
    app.focus(|msg| *msg == Msg::Pairs(PairsMsg::New));

    app.key(Key::Activate);
    assert_eq!(focused(&app), Some(Msg::Pairs(PairsMsg::GiveUp)));
    app.key(Key::Activate);
    assert_eq!(focused(&app), Some(Msg::Pairs(PairsMsg::New)));
}

#[test]
fn another_tab_gives_up_a_new_pair() {
    let mut app = app_with(&keyboard());
    app.click(app.strings().new_pair);
    click_key(&mut app, "F");

    app.worker(Msg::SelectTab(0));
    app.worker(Msg::SelectTab(SNAP_TAP_TAB));

    assert!(!takes_picks(&app) && app.shows(app.strings().separate_keys));
}

#[test]
fn settings_give_up_a_new_pair_and_a_key_that_is_being_chosen() {
    let through_settings = |app: &mut TestApp| {
        app.worker(Msg::ShowPage(Page::Settings));
        app.worker(Msg::ShowPage(Page::Main));
        app.effects();
    };
    let mut app = app_with(&keyboard());
    app.click(app.strings().new_pair);
    click_key(&mut app, "F");
    through_settings(&mut app);
    assert!(!takes_picks(&app) && app.shows(app.strings().separate_keys));

    let mut app = app_in(
        LARGE_WINDOW,
        &devices_in(SampleState::KeyboardKeys)[0],
        false,
    );
    app.worker(Msg::SelectTab(1));
    app.effects();
    click_key(&mut app, "Q");
    app.worker(Msg::Keys(KeysMsg::Choose(true)));
    through_settings(&mut app);
    click_key(&mut app, "E");
    assert!(!app.shows(app.strings().choose_key_hint));
    assert_eq!(app.effects(), [], "E is picked, not given to Q");
}

#[test]
fn pair_stored_in_part_keeps_no_room_for_a_scene() {
    let half = |key, partner| HalfPair { key, partner };
    let broken = keyboard_with(|stored| {
        stored.pairs.remove(0);
        stored.halves = vec![half(A, D), half(D, A)];
    });
    let mut app = app_with(&broken);
    let whole = app.page_height();

    app.click(&(app.strings().key_pair)("A", "D"));

    assert!(app.page_height() < whole - 50.0);
}

/// The client areas in which the panel is 452 and 512 wide inside.
const PANELS: [Size; 2] = [WINDOWS[3], WINDOWS[4]];

/// Returns the keyboard with `count` pairs, none of them with an arrow.
fn keyboard_with_pairs(count: usize) -> DeviceView {
    use mygearpanel_app::key_actions::key_parts;
    let letters = key_parts(&mygearpanel_devices::ALU104_LAYOUT).filter(|part| {
        matches!(part.label, PartLabel::Printed(text) if !["←", "→", "↑", "↓"].contains(&text))
    });
    let keys: Vec<_> = letters.map(|part| part.id).collect();
    keyboard_with(|stored| {
        stored.taken.clear();
        let pairs = keys.as_chunks::<2>().0.iter().take(count);
        stored.pairs = pairs
            .map(|keys| pair(keys[0], keys[1], PairRule::Latest))
            .collect();
        assert_eq!(stored.pairs.len(), count);
    })
}

/// Returns the message of a click on the key with this `label` on the drawing.
fn pick_on_drawing(label: &'static str) -> Msg {
    let mut parts = mygearpanel_app::key_actions::key_parts(&mygearpanel_devices::ALU104_LAYOUT);
    let index = parts.position(|part| part.label == PartLabel::Printed(label));
    let pick = mygearpanel_ui::widget::MapPick::Part(index.expect("the key"));
    Msg::Pairs(PairsMsg::Pick(pick))
}

#[test]
fn rules_of_a_new_pair_stay_where_they_are_when_one_is_chosen() {
    let most = usize::from(keyboard().capabilities.key_pairs.unwrap());
    for count in [0, 2, 6, most - 1] {
        for window in PANELS {
            for language in Language::ALL {
                let view = keyboard_with_pairs(count);
                let mut app = app_with(&view);
                app.program.resize(window, &mut app.canvas);
                app.worker(Msg::SetLanguage(language));
                app.worker(Msg::Pairs(PairsMsg::New));
                app.worker(pick_on_drawing("←"));
                app.worker(pick_on_drawing("→"));
                let tiles = |app: &TestApp| place(app, app.strings().pair_neither).y;
                let before = tiles(&app);

                // As a click on a rule, which may be out of view.
                let root = app.program.root();
                let mut ids = root.clickable_ids().into_iter();
                let rule = ids.find_map(|id| match root.message(id) {
                    Some(msg @ Msg::ChangeKeyPair(..)) => Some(msg.clone()),
                    _ => None,
                });
                app.worker(rule.expect("a rule"));

                assert_eq!(asked(&mut app).len(), 1);
                let moved = tiles(&app) - before;
                assert!(
                    moved.abs() < 0.01,
                    "{count}, {window:?}, {language:?}: {moved}"
                );
            }
        }
    }
}

#[test]
fn pair_buttons_name_arrows_by_their_signs_and_the_line_in_words() {
    let mut app = app_with(&keyboard_with_pairs(0));
    let strings = app.strings();
    app.click(strings.new_pair);
    app.worker(pick_on_drawing("←"));
    app.worker(pick_on_drawing("→"));
    let words = app
        .texts()
        .into_iter()
        .any(|text| text == (strings.key_pair)("←", "→"));
    assert!(!words, "the line has the names");

    app.click(strings.pair_latest);

    assert!(has_button(&app, "←", "→"));
}

#[test]
fn separate_stands_beside_the_first_line_of_the_pairs() {
    let mut app = app_with(&keyboard_with_pairs(12));
    app.program.resize(PANELS[0], &mut app.canvas);
    let strings = app.strings();
    let first = {
        let pairs = app.model().device_views[0].key_pairs.clone().unwrap();
        let label = |id| {
            let mut parts =
                mygearpanel_app::key_actions::key_parts(&mygearpanel_devices::ALU104_LAYOUT);
            match parts.find(|part| part.id == id).unwrap().label {
                PartLabel::Printed(text) => text,
                PartLabel::Named(_) => unreachable!(),
            }
        };
        (strings.key_pair)(label(pairs.pairs[0].first), label(pairs.pairs[0].second))
    };

    let [first, new, separate] = [first.as_str(), strings.new_pair, strings.separate_keys]
        .map(|text| place(&app, text).center().y);

    assert!(new > first + 30.0, "the pairs take lines");
    assert!((separate - first).abs() < 1.0, "{separate} beside {first}");
}

#[test]
fn rules_have_room_for_their_keys_and_air_below_the_warning() {
    for window in PANELS {
        let mut app = app_with(&keyboard());
        app.program.resize(window, &mut app.canvas);
        let strings = app.strings();

        let (id, _) = app.clickables(strings.pair_latest)[0];
        let tile = app.program.root().find(id).unwrap().rect();
        assert!(tile.width >= 125.0, "{window:?}: {tile:?}");

        let warning = place(&app, strings.pair_warning).bottom();
        let below = place(&app, strings.while_both_are_held).y - warning;
        assert!(
            (below - app.program.theme().spacing.l).abs() < 1.0,
            "{window:?}: {below}"
        );
    }
}

#[test]
fn state_that_is_not_known_says_that_it_is_the_state() {
    let mut app = app_with(&keyboard());
    for (language, text) in [
        (Language::Polish, "Stan nieznany"),
        (Language::English, "State unknown"),
    ] {
        app.worker(Msg::SetLanguage(language));
        assert!(app.shows(text), "{:?}", app.texts());
    }
}
