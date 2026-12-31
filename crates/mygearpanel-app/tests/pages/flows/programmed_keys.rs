//! What the keys do that a keyboard stores: the tab "Keys".

use mygearpanel_app::app::stored_keys_in_view;
use mygearpanel_app::devices::PairChange;
use mygearpanel_app::key_actions::key_parts;
use mygearpanel_app::pair_pick::PairsMsg;
use mygearpanel_core::{
    Connection, KeyChange, KeyLayer, KeyPair, KeyUsage, KeyWork, KeyWorkKind, KeyboardFunction,
    MacroId, MacroPlay, MediaKey, Modifiers, MouseAction, PairRule, StoredKeysSpec, StoredWork,
};
use mygearpanel_devices::ALU104_LAYOUT;
use mygearpanel_ui::widget::MapPick;

use super::*;

const A: PartId = PartId(4);
const D: PartId = PartId(7);
const G: PartId = PartId(10);
const S: PartId = PartId(22);
const CAPS_LOCK: PartId = PartId(57);
const F9: PartId = PartId(66);
const PRINT_SCREEN: PartId = PartId(70);
const DELETE: PartId = PartId(76);
const LEFT_WIN: PartId = PartId(0xE3);
const RIGHT_SHIFT: PartId = PartId(0xE5);
const LEFT_ALT: PartId = PartId(0xE2);

const KEYS_TAB: usize = 1;
const SNAP_TAP_TAB: usize = 2;

const NEXT_TRACK: KeyWork = KeyWork::Media(MediaKey::NextTrack);
const LIGHT_OFF: KeyWork = KeyWork::Keyboard(KeyboardFunction::LightOff);

/// Returns the keyboard with the pairs A and D and W and S, Caps Lock as a shortcut and
/// something unknown on F9.
fn keyboard() -> DeviceView {
    devices_in(SampleState::KeyboardKeys).remove(0)
}

/// Returns the keyboard after `part` got this `work` on `layer`.
fn keyboard_with(layer: KeyLayer, part: PartId, work: StoredWork) -> DeviceView {
    let mut keyboard = keyboard();
    let keys = keyboard.stored_keys.get_mut(&layer).unwrap();
    keys.works.insert(part, work);
    keyboard
}

/// Starts the app on the tab of `keyboard` with what its keys do on `layer`, in a window
/// where nothing has to be scrolled.
fn app_with(keyboard: &DeviceView, layer: KeyLayer) -> TestApp {
    let mut app = app_in(LARGE_WINDOW, keyboard, false);
    app.worker(Msg::SelectTab(KEYS_TAB));
    app.worker(Msg::Keys(KeysMsg::ShowLayer(layer)));
    app.effects();
    app
}

const fn press(modifiers: Modifiers, key: PartId) -> KeyWork {
    KeyWork::Press {
        modifiers,
        key: KeyUsage(key.0),
    }
}

/// Clicks the key `part` on the drawing.
fn click_key(app: &mut TestApp, part: PartId) {
    let index = key_parts(&ALU104_LAYOUT).position(|key| key.id == part);
    app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Part(index.unwrap()))));
}

/// Returns what the app asked of the keys since the last call. It asks for nothing else
/// meanwhile.
fn asked(app: &mut TestApp) -> Vec<KeyChange> {
    let effects = app.effects().into_iter();
    let changes = effects.map(|effect| match effect {
        Effect::ChangeStoredKey(_, change) => change,
        other => panic!("{other:?}"),
    });
    changes.collect()
}

fn take(app: &mut TestApp, change: KeyChange) {
    app.worker(Msg::StoredKeyTaken(keyboard().key, change));
}

fn refuse(app: &mut TestApp, change: KeyChange, reason: FailureReason) {
    let device = keyboard().key;
    app.worker(Msg::StoredKeyRefused(device, change));
    app.worker(Msg::ApplyFailed(DeviceFailure {
        device,
        action: FailedAction::ChangeStoredKey,
        setting: None,
        reason,
    }));
}

#[test]
fn key_gets_each_kind_of_work_with_one_command() {
    for layer in [KeyLayer::Plain, KeyLayer::WithFn] {
        let mut app = app_with(&keyboard(), layer);
        let strings = app.strings();
        click_key(&mut app, G);
        assert_eq!(asked(&mut app), [], "picking sends nothing");
        let mut seen = StoredWork::Default;
        for (kind, name, work) in [
            (strings.key_media, strings.next_track, NEXT_TRACK),
            (
                strings.key_mouse,
                strings.mouse_forward,
                KeyWork::Mouse(MouseAction::Forward),
            ),
            (strings.key_keyboard, strings.function_light_off, LIGHT_OFF),
            ("", strings.wheel_nothing, KeyWork::Nothing),
        ] {
            if !kind.is_empty() {
                app.click(kind);
                assert_eq!(asked(&mut app), [], "opening {kind} sends nothing");
            }
            app.click(name);
            let change = KeyChange {
                layer,
                part: G,
                seen,
                wanted: Some(work),
            };
            assert_eq!(asked(&mut app), [change]);
            seen = StoredWork::Set(work);
        }
        app.click(strings.wheel_nothing);
        assert_eq!(asked(&mut app), [], "it does that already");

        app.click(strings.key_default);
        let [back] = asked(&mut app)[..] else {
            panic!("one change");
        };
        assert_eq!((back.seen, back.wanted), (seen, None));
    }
}

#[test]
fn modifiers_look_like_choices_and_not_like_actions() {
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    let colors = Theme::dark().colors;
    click_key(&mut app, CAPS_LOCK);
    let faces = |app: &TestApp| ["Ctrl", "Shift", "Alt", "Win"].map(|name| app.fill_below(name));
    let (on, off) = (colors.accent, colors.control);

    assert_eq!(faces(&app), [on, on, off, off]);

    let mut asleep = keyboard();
    asleep.connection = None;
    app.worker(Msg::DevicesChanged(vec![asleep]));
    let on = colors.selected_disabled;
    assert_eq!(faces(&app), [on, on, off, off]);
}

#[test]
fn key_is_chosen_on_the_drawing_and_keeps_the_modifiers() {
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    let strings = app.strings();
    click_key(&mut app, CAPS_LOCK);
    assert!(app.shows("Ctrl + Shift + Esc"));

    app.click(strings.choose_key);
    assert!(app.shows(strings.choose_key_hint));
    // Fn and the media keys are no keys that another one can press.
    for part in [PartId(0xF0), PartId(0xF2)] {
        click_key(&mut app, part);
        assert!(app.shows(strings.key_cannot_be_chosen));
    }
    assert_eq!(asked(&mut app), []);
    click_key(&mut app, D);

    let ctrl_shift = Modifiers::CTRL.toggled(Modifiers::SHIFT);
    let [change] = asked(&mut app)[..] else {
        panic!("one change");
    };
    assert_eq!(change.wanted, Some(press(ctrl_shift, D)));
    assert!(app.shows("Ctrl + Shift + D") && !app.shows(strings.choose_key_hint));

    app.focus(|msg| match msg {
        Msg::ChangeStoredKey(_, change) => {
            change.wanted == Some(press(ctrl_shift.toggled(Modifiers::CTRL), D))
        }
        _ => false,
    });
    app.key(Key::Activate);
    let [change] = asked(&mut app)[..] else {
        panic!("one change");
    };
    assert_eq!(change.seen, StoredWork::Set(press(ctrl_shift, D)));
    assert!(app.shows("Shift + D"));
}

#[test]
fn shortcut_can_be_made_of_the_letter_of_the_key_itself() {
    let mut app = app_with(&keyboard(), KeyLayer::WithFn);
    let strings = app.strings();
    click_key(&mut app, G);
    assert!(app.shows(strings.no_shortcut));
    // On the drawing and on the cap before the key.
    assert_eq!(app.texts().iter().filter(|text| *text == "Fn").count(), 2);

    app.click(strings.key_or_shortcut);
    click_key(&mut app, G);
    assert_eq!(asked(&mut app), [], "it types G already");
    app.focus(|msg| {
        matches!(msg, Msg::ChangeStoredKey(_, change)
            if change.wanted == Some(press(Modifiers::CTRL, G)))
    });
    app.key(Key::Activate);

    let [change] = asked(&mut app)[..] else {
        panic!("one change");
    };
    assert_eq!(change.wanted, Some(press(Modifiers::CTRL, G)));
    assert!(app.shows("Ctrl + G"));
}

#[test]
fn factory_shortcut_is_the_default_and_comes_back_as_it() {
    let mut app = app_with(&keyboard(), KeyLayer::WithFn);
    let strings = app.strings();
    click_key(&mut app, PRINT_SCREEN);
    assert!(app.shows("Print Screen") && app.shows(strings.function_light_off));
    app.click(strings.key_keyboard);
    app.click(strings.function_battery);
    let [first] = asked(&mut app)[..] else {
        panic!("one change");
    };
    assert_eq!(first.seen, StoredWork::Default);

    app.click(strings.function_light_off);

    let [back] = asked(&mut app)[..] else {
        panic!("one change");
    };
    assert_eq!(back.wanted, None);
}

#[test]
fn replaced_change_is_dropped_only_on_its_own_layer() {
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    let device = keyboard().key;
    let mut ask = |layer, wanted| {
        app.worker(Msg::Keys(KeysMsg::ShowLayer(layer)));
        click_key(&mut app, G);
        app.focus(|msg| *msg == Msg::Keys(KeysMsg::Open(ActionKind::Media)));
        app.key(Key::Activate);
        app.focus(
            |msg| matches!(msg, Msg::ChangeStoredKey(_, change) if change.wanted == Some(wanted)),
        );
        app.key(Key::Activate);
        asked(&mut app)[0]
    };
    let mute = KeyWork::Media(MediaKey::Mute);
    ask(KeyLayer::Plain, NEXT_TRACK);
    let with_fn = ask(KeyLayer::WithFn, NEXT_TRACK);
    let last = ask(KeyLayer::Plain, mute);
    let waits: Vec<_> = app.model().asked_keys.of(device).collect();
    assert_eq!(waits, [with_fn.into(), last.into()]);

    // The worker answers the last one with what the one it replaced had seen.
    let answer = KeyChange {
        seen: StoredWork::Default,
        ..last
    };
    take(&mut app, with_fn);
    take(&mut app, answer);

    assert!(app.model().asked_keys.is_empty());
}

#[test]
fn refused_change_goes_back_to_what_the_key_does() {
    for reason in [FailureReason::TimedOut, FailureReason::ChangedMeanwhile] {
        let mut app = app_with(&keyboard(), KeyLayer::Plain);
        let strings = app.strings();
        click_key(&mut app, G);
        app.click(strings.key_media);
        app.click(strings.next_track);
        let change = asked(&mut app)[0];
        assert!(!app.shows(strings.key_as_usual));

        app.worker(Msg::Keys(KeysMsg::Choose(true)));
        refuse(&mut app, change, reason);

        assert!(app.shows(strings.key_as_usual) && app.shows(strings.dismiss));
        assert!(!app.shows(strings.choose_key_hint) && app.shows("G"));
        assert!(app.model().asked_keys.is_empty());
    }
}

#[test]
fn change_that_saw_something_else_is_not_sent() {
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    let stale = KeyChange {
        layer: KeyLayer::Plain,
        part: F9,
        seen: StoredWork::Default,
        wanted: Some(NEXT_TRACK),
    };

    app.worker(Msg::ChangeStoredKey(keyboard().key, stale));

    assert_eq!(asked(&mut app), []);
}

#[test]
fn reset_can_only_be_turned_off() {
    let mut app = app_with(&keyboard(), KeyLayer::WithFn);
    let strings = app.strings();
    click_key(&mut app, DELETE);
    assert!(app.shows(strings.keyboard_reset_warning));
    assert!(app.shows(&(strings.reset_off_then)("Delete")));
    assert!(!app.shows(strings.key_default) && !app.shows(strings.wheel_nothing));

    app.click(strings.turn_reset_off);

    let [change] = asked(&mut app)[..] else {
        panic!("one change");
    };
    let expected = KeyChange {
        layer: KeyLayer::WithFn,
        part: DELETE,
        seen: StoredWork::Reset,
        wanted: None,
    };
    assert_eq!(change, expected);
    assert!(!app.shows(strings.turn_reset_off) && app.shows(strings.key_default));
}

#[test]
fn key_of_a_pair_leads_to_its_pair_and_back() {
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    let strings = app.strings();
    click_key(&mut app, A);
    assert!(app.shows(&(strings.pair_with)("D")) && !app.shows(strings.key_default));

    app.click(strings.open_snap_tap);
    assert_eq!(app.model().selected_tab, SNAP_TAP_TAB);
    assert!(app.shows(strings.while_both_are_held));

    let caps = key_parts(&ALU104_LAYOUT).position(|key| key.id == CAPS_LOCK);
    app.worker(Msg::Pairs(PairsMsg::New));
    app.worker(Msg::Pairs(PairsMsg::Pick(MapPick::Part(caps.unwrap()))));
    app.click(strings.open_keys);
    assert_eq!(app.model().selected_tab, KEYS_TAB);
    assert!(app.shows("Caps Lock") && app.shows("Ctrl + Shift + Esc"));
    assert_eq!(asked(&mut app), []);

    // With Fn there are no pairs.
    app.worker(Msg::Keys(KeysMsg::ShowLayer(KeyLayer::WithFn)));
    click_key(&mut app, A);
    assert!(app.shows(strings.key_default) && !app.shows(strings.open_snap_tap));
}

#[test]
fn asked_pair_and_asked_key_show_on_both_tabs() {
    let device = keyboard().key;
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    let strings = app.strings();
    let pair = PairChange::Set(KeyPair {
        first: G,
        second: PartId(11),
        rule: PairRule::Latest,
    });
    app.worker(Msg::ChangeKeyPair(device, pair));
    click_key(&mut app, G);
    assert!(app.shows(&(strings.pair_with)("H")));

    app.worker(Msg::KeyPairRefused(device, pair));
    app.click(strings.wheel_nothing);
    app.worker(Msg::SelectTab(SNAP_TAP_TAB));
    app.worker(Msg::Pairs(PairsMsg::New));
    let index = key_parts(&ALU104_LAYOUT).position(|key| key.id == G);
    app.worker(Msg::Pairs(PairsMsg::Pick(MapPick::Part(index.unwrap()))));
    assert!(app.shows(&(strings.key_does_something_else)("G")));
}

#[test]
fn notes_say_what_cannot_be_brought_back() {
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    let strings = app.strings();
    click_key(&mut app, F9);
    assert!(app.shows(strings.work_unknown) && app.shows(strings.unknown_work_is_lost));
    app.click(strings.wheel_nothing);
    let seen = asked(&mut app)[0].seen;
    assert!(matches!(seen, StoredWork::Other(_)));
    assert!(!app.shows(strings.unknown_work_is_lost));

    let lock = StoredWork::Set(KeyWork::Keyboard(KeyboardFunction::LockWindowsKey));
    for (keyboard, is_last) in [
        (keyboard(), true),
        (keyboard_with(KeyLayer::WithFn, G, lock), false),
        (keyboard_with(KeyLayer::Plain, G, lock), false),
    ] {
        let mut app = app_with(&keyboard, KeyLayer::WithFn);
        click_key(&mut app, LEFT_WIN);
        assert_eq!(app.shows(strings.lock_may_stay_on), is_last);
        click_key(&mut app, PRINT_SCREEN);
        assert!(!app.shows(strings.lock_may_stay_on));
    }
}

#[test]
fn fixed_keys_say_so_and_offer_nothing() {
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    let strings = app.strings();
    click_key(&mut app, F9);
    assert!(app.shows(strings.key_default));
    click_key(&mut app, PartId(0xF0));
    assert!(app.shows(strings.key_is_fixed) && !app.shows(strings.key_default));

    app.worker(Msg::Keys(KeysMsg::ShowLayer(KeyLayer::WithFn)));
    click_key(&mut app, PartId(0xF0));
    assert!(app.shows(strings.key_is_fixed) && !app.shows(strings.key_default));
    click_key(&mut app, F9);
    assert!(app.shows(strings.cannot_be_changed) && !app.shows(strings.key_default));
}

#[test]
fn list_of_shortcuts_follows_a_change_at_once() {
    let mut app = app_with(&keyboard(), KeyLayer::WithFn);
    let strings = app.strings();
    assert!(app.shows("Fn+1, 2, 3") && app.shows("Bluetooth 1, 2, 3"));
    assert!(app.shows("Fn+Print Screen") && app.shows("Fn+Delete"));
    click_key(&mut app, G);
    app.click(strings.key_keyboard);
    app.click(strings.function_light_off);

    app.worker(Msg::Keys(KeysMsg::Pick(MapPick::Clear)));

    assert!(app.shows("Fn+Print Screen, G"));
}

#[test]
fn keys_that_were_not_read_say_why_and_cannot_be_picked() {
    let away = |mut view: DeviceView| {
        view.connection = None;
        view
    };
    let bluetooth = |mut view: DeviceView| {
        view.connection = Some(Connection::Bluetooth);
        view.takes_settings = false;
        view
    };
    let unread = |mut view: DeviceView| {
        view.stored_keys.clear();
        view
    };
    let strings = Language::English.strings();
    for (view, reason) in [
        (unread(keyboard()), strings.stored_keys_not_read_open_again),
        (
            unread(away(keyboard())),
            strings.stored_keys_not_read_asleep,
        ),
        (unread(bluetooth(keyboard())), strings.stored_keys_not_read),
    ] {
        for layer in [KeyLayer::Plain, KeyLayer::WithFn] {
            let mut app = app_with(&view, layer);
            assert!(app.shows(reason) && !app.shows(strings.pick_a_stored_key));
            click_key(&mut app, G);
            assert!(app.shows(reason) && !app.shows(strings.key_default));
        }
    }
    // What was read last stays in view, but nothing can be sent.
    for view in [away(keyboard()), bluetooth(keyboard())] {
        let mut app = app_with(&view, KeyLayer::Plain);
        click_key(&mut app, G);
        assert!(app.shows(strings.key_default));
        assert_eq!(app.clickables(strings.wheel_nothing), []);
        assert!(app.can_send(&Msg::Keys(KeysMsg::ShowLayer(KeyLayer::WithFn))));
    }
}

#[test]
fn stored_keys_are_in_view_only_while_their_tab_and_layer_are_seen() {
    let key = keyboard().key;
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    app.worker(Msg::WindowVisible(true));
    app.worker(Msg::WindowFocused(true));
    assert_eq!(
        stored_keys_in_view(app.model()),
        Some((key, KeyLayer::Plain))
    );
    app.worker(Msg::Keys(KeysMsg::ShowLayer(KeyLayer::WithFn)));
    assert_eq!(
        stored_keys_in_view(app.model()),
        Some((key, KeyLayer::WithFn))
    );

    for (leave, come_back) in [
        (Msg::WindowFocused(false), Msg::WindowFocused(true)),
        (Msg::SelectTab(SNAP_TAP_TAB), Msg::SelectTab(KEYS_TAB)),
        (Msg::ShowPage(Page::Settings), Msg::ShowPage(Page::Main)),
    ] {
        app.worker(leave.clone());
        assert_eq!(stored_keys_in_view(app.model()), None, "{leave:?}");
        app.worker(come_back);
        assert!(stored_keys_in_view(app.model()).is_some());
    }
}

#[test]
fn page_offers_only_what_another_keyboard_can_do() {
    let mut other = keyboard();
    other.capabilities.key_pairs = None;
    other.capabilities.stored_keys = Some(StoredKeysSpec {
        kinds: &[KeyWorkKind::Media],
        functions: &[],
        has_fn_layer: false,
        fixed: &[],
        macros: None,
    });
    let mut app = app_with(&other, KeyLayer::Plain);
    let strings = app.strings();
    assert!(!app.shows(strings.layer_with_fn));

    click_key(&mut app, G);

    assert!(app.shows(strings.key_default) && app.shows(strings.key_media));
    for hidden in [
        strings.key_or_shortcut,
        strings.key_mouse,
        strings.key_keyboard,
        strings.wheel_nothing,
    ] {
        assert!(!app.shows(hidden), "{hidden}");
    }
}

#[test]
fn keys_tab_keeps_its_height_whatever_is_picked() {
    let mut small = keyboard();
    small.capabilities.stored_keys = Some(StoredKeysSpec {
        kinds: &[KeyWorkKind::Press, KeyWorkKind::Keyboard],
        functions: &[KeyboardFunction::LightOff],
        has_fn_layer: true,
        fixed: &[],
        macros: None,
    });
    let all = [
        ActionKind::Press,
        ActionKind::Macro,
        ActionKind::Media,
        ActionKind::Mouse,
        ActionKind::Keyboard,
    ];
    let few = [ActionKind::Press, ActionKind::Keyboard];
    // The longest names there are.
    let modifiers = [Modifiers::SHIFT, Modifiers::ALT, Modifiers::WIN];
    let modifiers = modifiers
        .into_iter()
        .fold(Modifiers::CTRL, Modifiers::toggled);
    let long = StoredWork::Set(press(modifiers, RIGHT_SHIFT));
    let mut usual = keyboard();
    for keys in usual.stored_keys.values_mut() {
        keys.works.insert(RIGHT_SHIFT, long);
    }
    for (keyboard, kinds) in [(usual, &all[..]), (small, &few)] {
        assert_tab_keeps_its_height(&keyboard, kinds);
    }
}

/// Checks that the tab of `keyboard` is always as tall as with nothing picked, also with
/// each of `kinds` open.
fn assert_tab_keeps_its_height(keyboard: &DeviceView, kinds: &[ActionKind]) {
    for language in Language::ALL {
        for size in WINDOWS {
            for layer in [KeyLayer::Plain, KeyLayer::WithFn] {
                let mut app = app_in(size, keyboard, false);
                app.worker(Msg::SetLanguage(language));
                app.worker(Msg::SelectTab(KEYS_TAB));
                app.worker(Msg::Keys(KeysMsg::ShowLayer(layer)));
                let height = app.page_height();
                let assert_height = |app: &TestApp, what: &str| {
                    let now = app.page_height();
                    assert_eq!(now, height, "{what}, {layer:?}, {language:?}, {size:?}");
                };
                for part in [
                    A,
                    G,
                    CAPS_LOCK,
                    F9,
                    LEFT_WIN,
                    LEFT_ALT,
                    S,
                    DELETE,
                    RIGHT_SHIFT,
                ] {
                    click_key(&mut app, part);
                    assert_height(&app, &format!("{part:?}"));
                    for &kind in kinds {
                        app.worker(Msg::Keys(KeysMsg::Open(kind)));
                        assert_height(&app, &format!("{part:?} {kind:?}"));
                    }
                    app.worker(Msg::Keys(KeysMsg::Choose(true)));
                    assert_height(&app, "choosing");
                    click_key(&mut app, PartId(0xF0));
                    assert_height(&app, "no key to choose");
                    app.worker(Msg::Keys(KeysMsg::Choose(false)));
                }
            }
        }
    }
}

#[test]
fn everything_on_the_tab_works_with_the_keyboard_only() {
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    let strings = app.strings();
    app.focus(|msg| *msg == Msg::Keys(KeysMsg::ShowLayer(KeyLayer::WithFn)));
    app.key(Key::Activate);
    assert!(app.shows(strings.shortcuts_with_fn));
    click_key(&mut app, G);
    app.focus(|msg| *msg == Msg::Keys(KeysMsg::Open(ActionKind::Keyboard)));
    app.key(Key::Activate);
    app.focus(
        |msg| matches!(msg, Msg::ChangeStoredKey(_, change) if change.wanted == Some(LIGHT_OFF)),
    );
    app.key(Key::Activate);
    assert_eq!(asked(&mut app)[0].wanted, Some(LIGHT_OFF));

    click_key(&mut app, DELETE);
    app.focus(|msg| matches!(msg, Msg::ChangeStoredKey(..)));
    app.key(Key::Activate);
    assert_eq!(asked(&mut app)[0].part, DELETE);
}

#[test]
fn work_that_the_page_does_not_offer_cannot_be_brought_back() {
    let connect_again = StoredWork::Set(KeyWork::Keyboard(KeyboardFunction::ConnectAgain));
    let battery = StoredWork::Set(KeyWork::Keyboard(KeyboardFunction::ShowBattery));
    let macro_work = StoredWork::Set(KeyWork::Macro {
        id: MacroId(3),
        play: MacroPlay::Once,
    });
    for (work, is_lost) in [(connect_again, true), (battery, false), (macro_work, true)] {
        for layer in [KeyLayer::Plain, KeyLayer::WithFn] {
            let mut app = app_with(&keyboard_with(layer, G, work), layer);
            let strings = app.strings();

            click_key(&mut app, G);

            assert_eq!(app.shows(strings.unknown_work_is_lost), is_lost, "{work:?}");
        }
    }
    // Fn+4 connects again from the factory, so its default brings that back.
    // A macro is told by its name.
    let mut app = app_with(
        &keyboard_with(KeyLayer::Plain, G, macro_work),
        KeyLayer::Plain,
    );
    let strings = app.strings();
    click_key(&mut app, G);
    assert!(app.shows(strings.key_macro));
    let mut app = app_with(&keyboard(), KeyLayer::WithFn);
    let strings = app.strings();
    click_key(&mut app, PartId(33));
    assert!(app.shows(strings.function_connect_again));
    assert!(!app.shows(strings.unknown_work_is_lost));
}

#[test]
fn reset_on_another_key_gives_way_to_the_usual_work_of_the_key() {
    for (layer, part, name) in [(KeyLayer::Plain, G, "G"), (KeyLayer::WithFn, S, "S")] {
        let mut app = app_with(&keyboard_with(layer, part, StoredWork::Reset), layer);
        let strings = app.strings();
        click_key(&mut app, part);
        assert!(app.shows(strings.keyboard_reset_warning));
        assert!(app.shows(strings.usual_after_reset), "{layer:?}");
        assert!(!app.shows(&(strings.reset_off_then)(name)));

        app.click(strings.turn_reset_off);

        let change = asked(&mut app)[0];
        assert_eq!((change.seen, change.wanted), (StoredWork::Reset, None));
    }
    let strings = Language::English.strings();
    let reset = keyboard_with(KeyLayer::WithFn, G, StoredWork::Reset);
    let mut app = app_with(&reset, KeyLayer::WithFn);
    click_key(&mut app, G);
    assert!(app.shows(&(strings.reset_off_then)("G")) && !app.shows(strings.usual_after_reset));
}

#[test]
fn lock_of_the_command_key_can_stay_on_too() {
    let mut app = app_with(&keyboard(), KeyLayer::WithFn);
    let strings = app.strings();

    click_key(&mut app, LEFT_ALT);

    assert!(app.shows(strings.command_lock_may_stay_on));
}

#[test]
fn waiting_change_is_dropped_when_the_keyboard_cannot_take_it_any_more() {
    let mut asleep = keyboard();
    asleep.connection = None;
    let mut bluetooth = keyboard();
    bluetooth.connection = Some(Connection::Bluetooth);
    bluetooth.takes_settings = false;
    for view in [asleep, bluetooth] {
        let mut app = app_with(&keyboard(), KeyLayer::Plain);
        let strings = app.strings();
        click_key(&mut app, G);
        app.click(strings.wheel_nothing);
        assert_eq!(asked(&mut app).len(), 1);
        assert!(!app.shows(strings.key_as_usual));

        app.worker(Msg::DevicesChanged(vec![view]));

        assert!(app.model().asked_keys.is_empty());
        assert!(app.shows("G") && app.shows(strings.key_as_usual));
    }
}

#[test]
fn choosing_a_key_ends_with_another_layer_or_device() {
    let mut other = keyboard();
    other.key = DeviceKey::new(9, 9);
    for leave in [
        Msg::Keys(KeysMsg::ShowLayer(KeyLayer::WithFn)),
        Msg::SelectDevice(1),
    ] {
        let mut app = app_with(&keyboard(), KeyLayer::Plain);
        let strings = app.strings();
        app.worker(Msg::DevicesChanged(vec![keyboard(), other.clone()]));
        app.effects();
        click_key(&mut app, G);
        app.worker(Msg::Keys(KeysMsg::Choose(true)));
        assert!(app.shows(strings.choose_key_hint));

        app.worker(leave.clone());
        app.worker(Msg::SelectTab(KEYS_TAB));
        assert!(!app.shows(strings.choose_key_hint), "{leave:?}");
        click_key(&mut app, D);

        assert_eq!(asked(&mut app), [], "the click only picks D: {leave:?}");
    }
}

#[test]
fn list_of_shortcuts_is_one_click_away_from_a_picked_key() {
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    let strings = app.strings();
    click_key(&mut app, G);

    app.click(strings.layer_with_fn);
    assert!(
        app.shows(strings.shortcuts_with_fn),
        "another key was picked"
    );

    click_key(&mut app, G);
    assert!(!app.shows(strings.shortcuts_with_fn));
    app.click(strings.all_shortcuts);
    assert!(app.shows(strings.shortcuts_with_fn));
}

#[test]
fn key_of_a_pair_of_arrows_names_the_other_one_after_a_colon() {
    let device = keyboard().key;
    let mut app = app_with(&keyboard(), KeyLayer::Plain);
    app.worker(Msg::SetLanguage(Language::Polish));
    let (left, right) = (PartId(80), PartId(79));
    let pair = PairChange::Set(KeyPair {
        first: left,
        second: right,
        rule: PairRule::Latest,
    });
    app.worker(Msg::ChangeKeyPair(device, pair));

    click_key(&mut app, left);

    assert!(app.shows("Para z klawiszem: Strzałka w prawo"));
}
