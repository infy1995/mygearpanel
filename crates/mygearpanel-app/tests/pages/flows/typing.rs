//! The pairs of keys and the debounce that a keyboard stores: the tab "Typing".

use mygearpanel_app::devices::PairChange;
use mygearpanel_app::pair_pick::{PairPick, PairsMsg};
use mygearpanel_core::{DebounceLevel, HalfPair, KeyPair, KeyPairs, PairRule};

use super::colors::{press, release};
use super::*;

/// The numbers of A, B, D and F.
const A: PartId = PartId(4);
const B: PartId = PartId(5);
const D: PartId = PartId(7);
const F: PartId = PartId(9);

/// The place of the tab.
const TYPING_TAB: usize = 2;

/// Returns the keyboard with the pairs A and D (the latest works) and W and S.
fn keyboard() -> DeviceView {
    devices_in(SampleState::KeyboardTyping).remove(0)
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
    app.worker(Msg::SelectTab(TYPING_TAB));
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

/// Tells whether the pair of the keys with these labels is there as a button.
fn has_button(app: &TestApp, first: &str, second: &str) -> bool {
    let name = (app.strings().key_pair)(first, second);
    !app.clickables(&name).is_empty()
}

#[test]
fn new_pair_is_two_clicks_and_a_choice_that_sends_one_command() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    assert!(app.shows(strings.pick_two_keys));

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
    click_key(&mut app, "D");
    app.click(strings.pair_neither);
    app.click(&(strings.pair_always)("A"));
    click_key(&mut app, "W");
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
    click_key(&mut app, "B");
    click_key(&mut app, "F");
    app.click(strings.pair_latest);
    let new = asked(&mut app)[0];

    refuse(&mut app, new);

    assert!(!has_button(&app, "B", "F") && !app.shows(strings.separate_keys));
    assert_eq!(chosen(&app, "B", "F"), None);
}

#[test]
fn pair_that_the_keyboard_fell_asleep_on_stays_picked_until_it_is_back() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    click_key(&mut app, "A");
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
fn separating_a_pair_drops_the_pick() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    click_key(&mut app, "A");

    app.click(strings.separate_keys);

    let separate = PairChange::Separate(A, D);
    assert_eq!(asked(&mut app), [separate]);
    assert!(app.shows(strings.pick_two_keys) && !has_button(&app, "A", "D"));

    refuse(&mut app, separate);
    assert!(has_button(&app, "A", "D"), "it is still there");
}

#[test]
fn pick_follows_a_pair_that_was_changed_elsewhere() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    click_key(&mut app, "A");

    let changed = keyboard_with(|stored| stored.pairs[0].rule = PairRule::First);
    app.worker(Msg::DevicesChanged(vec![changed]));
    let always_a = Some((strings.pair_always)("A"));
    assert_eq!(chosen(&app, "A", "D"), always_a);

    let gone = keyboard_with(|stored| {
        stored.pairs.remove(0);
    });
    app.worker(Msg::DevicesChanged(vec![gone]));
    assert_eq!(chosen(&app, "A", "D"), None);
    assert!(!app.shows(strings.separate_keys));

    let other = keyboard_with(|stored| stored.pairs[0] = pair(D, F, PairRule::Neither));
    app.worker(Msg::DevicesChanged(vec![other]));
    assert!(app.shows(&(strings.key_pair)("D", "F")));
    assert_eq!(
        chosen(&app, "D", "F").as_deref(),
        Some(strings.pair_neither)
    );
    assert_eq!(asked(&mut app), []);
}

#[test]
fn another_device_drops_the_picked_pair() {
    let mut app = app_with(&keyboard());
    app.worker(Msg::DevicesChanged(vec![keyboard(), mouse()]));
    click_key(&mut app, "A");
    assert_ne!(app.model().pair_pick, PairPick::default());

    app.worker(Msg::SelectDevice(1));
    assert_eq!(app.model().pair_pick, PairPick::default());

    app.worker(Msg::SelectDevice(0));
    app.worker(Msg::SelectTab(TYPING_TAB));
    click_key(&mut app, "A");
    app.worker(Msg::DevicesChanged(vec![mouse()]));
    assert_eq!(app.model().pair_pick, PairPick::default());
}

#[test]
fn key_that_cannot_be_paired_says_why() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();

    click_key(&mut app, "Pau");
    assert!(app.shows(&(strings.key_does_something_else)("Pause")));
    click_key(&mut app, "Fn");
    assert!(app.shows(&(strings.key_cannot_be_paired)("Fn")));
    let at = app.icon(Glyph::VOLUME_UP);
    app.click_at(at);
    let volume = (strings.key_cannot_be_paired)(strings.volume_up);
    assert!(app.shows(&volume), "{:?}", app.texts());

    click_key(&mut app, "B");
    click_key(&mut app, "Pau");
    assert!(app.shows(&(strings.key_does_something_else)("Pause")));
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

    click_key(&mut app, "B");
    assert!(app.shows(&(strings.no_room_for_pairs)(2)));
    assert!(!app.shows(strings.pick_second_key));

    click_key(&mut app, "A");
    app.click(strings.pair_neither);
    assert_eq!(asked(&mut app).len(), 1);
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

    let keys = app.clickables("Shift");
    for at in [keys[0].1, shift_on_the_right(&app)] {
        app.click_at(at);
    }

    let [left, right] = &shifts;
    assert!(app.shows(&(strings.key_pair)(left, right)));
    app.click(&(strings.pair_always)(right));
    assert_eq!(asked(&mut app).len(), 1);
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

#[test]
fn what_fn_and_s_did_to_the_pairs_is_told() {
    let mut app = app_with(&keyboard());
    let strings = app.strings();
    let switched = |on| {
        let keyboard = DeviceView {
            pairs_on: on,
            ..keyboard()
        };
        Msg::DevicesChanged(vec![keyboard])
    };
    let says = |app: &TestApp| {
        [
            app.shows(strings.pairs_are_off),
            app.shows(strings.pairs_may_be_off),
        ]
    };

    // The line is about a stored pair, the note about all of them.
    assert_eq!(says(&app), [false, false]);
    click_key(&mut app, "A");
    assert_eq!(says(&app), [false, true]);
    for (on, expected) in [
        (Some(true), [false, false]),
        (Some(false), [true, false]),
        (Some(true), [false, false]),
        (None, [false, true]),
    ] {
        app.worker(switched(on));
        assert_eq!(says(&app), expected, "{on:?}");
    }
    click_key(&mut app, "B");
    click_key(&mut app, "F");
    assert_eq!(says(&app), [false, false], "a new pair");
    app.worker(switched(Some(false)));
    assert!(app.shows(strings.pairs_are_off));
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
    click_key_if_possible(&mut app, "B");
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
    assert!(app.shows(strings.no_key_pairs) && app.shows(strings.pick_two_keys));
}

/// Clicks the key with this `label` wherever it is, also when nothing can be clicked.
fn click_key_if_possible(app: &mut TestApp, label: &str) {
    let canvas = app.painted();
    let at = canvas.calls().iter().find_map(|call| match call {
        DrawCall::Text { text, rect, .. } if text == label => Some(rect.center()),
        _ => None,
    });
    app.click_at(at.unwrap());
}

#[test]
fn typing_that_cannot_be_changed_is_only_shown() {
    let asleep = |view: &mut DeviceView| view.connection = None;
    let on_bluetooth = |view: &mut DeviceView| view.takes_settings = false;
    let changes: [fn(&mut DeviceView); 2] = [asleep, on_bluetooth];
    for change in changes {
        let mut app = app_with(&keyboard());
        let strings = app.strings();
        click_key(&mut app, "A");
        let mut view = keyboard();
        change(&mut view);
        let notice = if view.connection.is_some() {
            strings.keyboard_on_bluetooth
        } else {
            strings.keyboard_asleep
        };

        app.worker(Msg::DevicesChanged(vec![view]));

        assert!(app.shows(notice) && app.shows(strings.debounce));
        assert!(app.shows(&(strings.key_pair)("A", "D")) && !has_button(&app, "A", "D"));
        for text in [strings.pair_neither, strings.separate_keys] {
            assert!(app.shows(text) && app.clickables(text).is_empty(), "{text}");
        }
        assert_eq!(levels(&app), None);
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
    click_key(&mut app, "A");
    app.click(strings.pair_neither);

    let mut asleep = keyboard();
    asleep.connection = None;
    app.worker(Msg::DevicesChanged(vec![asleep]));

    assert!(app.model().asked_keys.is_empty());
}

/// Returns the control with the debounce levels, if one can be chosen.
fn levels(app: &TestApp) -> Option<WidgetId> {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    ids.find(|&id| {
        let changed = root.adjustment(id, Adjust::First);
        let changed = changed.or_else(|| root.adjustment(id, Adjust::Last));
        matches!(changed, Some(Msg::ApplySetting(_, Setting::Debounce(_))))
    })
}

/// Returns where the bar of `level` is.
fn bar(app: &TestApp, level: u8) -> Point {
    let id = levels(app).unwrap();
    let rect = app.program.root().find(id).unwrap().rect();
    let theme = app.program.theme();
    let wanted = (f32::from(level) - 0.5) / 5.0;
    let points = (0..400_u16).map(|step| {
        let x = rect.x + rect.width * f32::from(step) / 400.0;
        Point::new(x, rect.bottom() - 2.0)
    });
    let root = app.program.root();
    let mut inside = points.filter(|&at| {
        let part = root.track_fraction(id, at, theme);
        part.is_some_and(|part| (part - wanted).abs() < 0.02)
    });
    inside.next().unwrap()
}

fn debounce(level: u8) -> Effect {
    let level = DebounceLevel::new(level).unwrap();
    Effect::ApplySetting(keyboard().key, Setting::Debounce(level))
}

#[test]
fn debounce_is_sent_once_and_goes_back_when_it_failed() {
    let mut app = app_with(&keyboard());
    let (fourth, fifth) = (bar(&app, 4), bar(&app, 5));
    let shown = |app: &TestApp| app.model().pending_debounce.first().map(|it| it.1.get());

    press(&mut app, fourth);
    app.event(InputEvent::PointerMoved(fifth));
    assert_eq!(app.effects(), [], "while it is dragged");
    release(&mut app, fifth);
    assert_eq!(app.effects(), [debounce(5)]);
    assert_eq!(shown(&app), Some(5));
    app.click_at(fifth);
    assert_eq!(app.effects(), [], "it is chosen already");

    app.worker(Msg::ApplyFailed(DeviceFailure {
        device: keyboard().key,
        action: FailedAction::Apply,
        setting: Some(SettingKind::Debounce),
        reason: FailureReason::TimedOut,
    }));
    assert_eq!(shown(&app), None);
    // The message about it moved the card.
    let (second, fourth) = (bar(&app, 2), bar(&app, 4));
    app.click_at(second);
    assert_eq!(app.effects(), [], "the old level is back");
    app.click_at(fourth);
    assert_eq!(app.effects(), [debounce(4)]);

    let mut taken = keyboard();
    let level = DebounceLevel::new(4).unwrap();
    taken
        .settings
        .retain(|it| it.kind() != SettingKind::Debounce);
    taken.settings.push(Setting::Debounce(level));
    app.worker(Msg::DevicesChanged(vec![taken]));
    assert_eq!(shown(&app), None);
}

#[test]
fn unknown_debounce_level_can_be_replaced() {
    let mut keyboard = keyboard();
    keyboard
        .settings
        .retain(|it| it.kind() != SettingKind::Debounce);
    let mut app = app_with(&keyboard);

    let first = bar(&app, 1);
    app.click_at(first);

    assert_eq!(app.effects(), [debounce(1)]);
}

#[test]
fn each_card_is_there_only_for_what_the_keyboard_has() {
    let shown = |change: fn(&mut DeviceView)| {
        let mut view = keyboard();
        change(&mut view);
        let app = app_with(&view);
        let strings = app.strings();
        [strings.typing, strings.key_pairs, strings.debounce].map(|text| app.shows(text))
    };

    assert_eq!(shown(|_| {}), [true, true, true]);
    let no_pairs = shown(|view| view.capabilities.key_pairs = None);
    assert_eq!(no_pairs, [true, false, true]);
    let no_levels = shown(|view| view.capabilities.debounce_levels = None);
    assert_eq!(no_levels, [true, true, false]);
    let neither = shown(|view| {
        view.capabilities.key_pairs = None;
        view.capabilities.debounce_levels = None;
    });
    assert_eq!(neither, [false; 3]);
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

    app.focus_element(map);
    app.key(Key::Space);
    assert!(app.shows(strings.pick_second_key));
    app.key(Key::Escape);
    assert!(app.shows(strings.pick_two_keys));
}

#[test]
fn nothing_moves_when_the_pick_changes() {
    let layout = &mygearpanel_devices::ALU104_LAYOUT;
    let click = |key| {
        let mut parts = mygearpanel_app::key_actions::key_parts(layout);
        let index = parts.position(|part| part.id == key).unwrap();
        Msg::Pairs(PairsMsg::Pick(mygearpanel_ui::widget::MapPick::Part(index)))
    };
    let half = |key, partner| HalfPair { key, partner };
    let broken = keyboard_with(|stored| stored.halves = vec![half(B, F)]);
    let picks = [
        vec![],
        vec![click(PartId(20))],
        vec![click(PartId(20)), click(PartId(21))],
        vec![click(A)],
        vec![click(B)],
        vec![click(PartId(72))],
        vec![click(PartId(20)), click(PartId(72))],
    ];
    for window in WINDOWS {
        for language in Language::ALL {
            let heights = picks.each_ref().map(|picks| {
                let mut app = app_with(&broken);
                app.program.resize(window, &mut app.canvas);
                app.worker(Msg::SetLanguage(language));
                for pick in picks {
                    app.worker(pick.clone());
                }
                app.page_height()
            });

            assert_eq!(heights, [heights[0]; 7], "{window:?} {language:?}");
        }
    }
}
