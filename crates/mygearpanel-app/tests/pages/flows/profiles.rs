//! The profiles of a keyboard: one menu in the head of the page to choose, add and delete
//! them.

use mygearpanel_app::app::ProfileMenu;

use super::*;

/// Returns the app on the page of a keyboard that it controls, with `count`
/// profiles. The first one is in force; the lights of the others have another
/// color.
fn app_with_profiles(count: usize) -> (TestApp, DeviceKey) {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    app.worker(Msg::ChangeControl(key, ControlChange::Source(Source::App)));
    for number in 1..count {
        app.worker(Msg::Profile(key, ProfileMsg::Add));
        let color = RgbColor::new(u8::try_from(number).unwrap(), 0, 0);
        app.worker(Msg::ChangeControl(key, ControlChange::Color(color)));
    }
    app.worker(Msg::Profile(key, ProfileMsg::Choose(0)));
    app.effects();
    (app, key)
}

/// Returns the red part of the colors of the profiles, and the index of the
/// one in force.
fn profiles_of(app: &TestApp, key: DeviceKey) -> (Vec<u8>, usize) {
    let profiles = app.model().preferences.control_profiles(key);
    let reds = profiles.all().iter().map(|one| one.color.r).collect();
    (reds, profiles.active())
}

/// Returns the effect of a switch to the choices in force now.
fn switched(app: &TestApp, key: DeviceKey) -> Effect {
    Effect::SwitchProfile(key, app.model().preferences.control_config(key))
}

/// Returns what the menu shows, if it is open.
fn menu(app: &TestApp) -> Option<ProfileMenu> {
    app.model().profile_menu.map(|(_, menu)| menu)
}

/// Lets so much time pass that the next click is no second click of a double click.
fn pause(app: &mut TestApp) {
    app.program.advance(Duration::from_secs(1));
}

/// Returns the message of the button of the menu while it is closed.
fn opener(key: DeviceKey) -> Msg {
    Msg::Profile(key, ProfileMsg::Open(true))
}

/// Opens the menu by mouse.
fn open(app: &mut TestApp, key: DeviceKey) {
    pause(app);
    let button = sender(app, &opener(key));
    app.click_at(button.center());
    pause(app);
    assert_eq!(menu(app), Some(ProfileMenu::List));
}

/// Opens the menu and clicks the item that shows `text`.
fn choose_item(app: &mut TestApp, key: DeviceKey, text: &str) {
    open(app, key);
    app.click(text);
    pause(app);
}

/// Returns the label of the item that asks to delete the profile at `index`.
fn delete_item(app: &TestApp, index: usize) -> String {
    (app.strings().delete_profile)(&(index + 1).to_string())
}

/// Returns the profile at `index` as the menu names it.
fn named(app: &TestApp, index: usize) -> String {
    (app.strings().profile_named)(&(index + 1).to_string())
}

/// Returns the question before the profile at `index` is deleted.
fn question(app: &TestApp, index: usize) -> String {
    (app.strings().ask_delete_profile)(&(index + 1).to_string())
}

/// Returns whether the element that sends `msg` has the focus ring.
fn focused(app: &TestApp, msg: &Msg) -> bool {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    let id = ids.find(|&id| root.message(id) == Some(msg));
    let id = id.expect("the element is there");
    if app.has_focus(id) {
        return true;
    }
    // An item of a menu has its ring inside its edge.
    let rect = root.find(id).expect("in the tree").rect();
    let painted = app.painted();
    let ring = painted.calls().iter().rev().find_map(|call| match call {
        DrawCall::StrokeRect { rect, stroke, .. }
            if stroke.color == app.program.theme().colors.focus =>
        {
            Some(*rect)
        }
        _ => None,
    });
    ring.is_some_and(|ring| {
        rect.contains(ring.center()) && rect.width - ring.width < 8.0 && ring.width < rect.width
    })
}

/// Presses Down until the element of the open menu that sends `msg` has the focus.
fn walk_to(app: &mut TestApp, msg: &Msg) {
    for _ in 0..=MAX_PROFILES + 2 {
        if focused(app, msg) {
            return;
        }
        app.key(Key::Down);
    }
    panic!("the arrows never reached {msg:?}");
}

#[test]
fn keyboard_profiles_are_added_chosen_and_deleted() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    let choose = |index| Msg::Profile(key, ProfileMsg::Choose(index));
    // The keyboard is in control: there is nothing to choose.
    app.worker(Msg::ChangeControl(
        key,
        ControlChange::Source(Source::Device),
    ));
    assert!(!app.shows(strings.profile) && !app.can_send(&opener(key)));
    app.worker(Msg::ChangeControl(key, ControlChange::Source(Source::App)));
    app.effects();
    // The only one stays.
    open(&mut app, key);
    assert!(app.shows(&delete_item(&app, 0)));
    assert!(!app.can_send(&Msg::Profile(key, ProfileMsg::AskDelete(true))));
    assert!(app.shows(&(strings.copy_of_profile)("1")));

    app.click(strings.add_profile);
    assert_eq!(menu(&app), None);
    assert_eq!(app.effects(), [switched(&app, key)]);
    let color = ControlChange::Color(RgbColor::new(255, 0, 0));
    app.worker(Msg::ChangeControl(key, color));
    app.effects();
    assert_eq!(profiles_of(&app, key), (vec![0, 255], 1));
    // Up to three profiles the numbers stand beside the menu.
    app.focus(|msg| *msg == choose(0));
    app.key(Key::Activate);
    assert_eq!(profiles_of(&app, key).1, 0);
    assert_eq!(app.effects(), [switched(&app, key)]);
    app.key(Key::Activate);
    assert_eq!(app.effects(), [], "it is in force already");

    for _ in 2..MAX_PROFILES {
        choose_item(&mut app, key, strings.add_profile);
    }
    assert_eq!(profiles_of(&app, key), (vec![0, 255, 0, 0, 0], 4));
    open(&mut app, key);
    assert!(!app.can_send(&Msg::Profile(key, ProfileMsg::Add)));
    assert!(app.shows(&(strings.count_of)(5, 5)));

    // With more than three they are in the menu.
    assert!(app.shows(&named(&app, 1)));
    app.effects();
    app.click(&named(&app, 1));
    assert_eq!(menu(&app), None);
    assert_eq!(profiles_of(&app, key).1, 1);
    assert_eq!(app.effects(), [switched(&app, key)]);

    let delete = delete_item(&app, 1);
    choose_item(&mut app, key, &delete);
    assert!(app.shows(&question(&app, 1)));
    assert!(app.shows(strings.keyboard_profiles_stay));
    assert_eq!(app.effects(), []);
    app.click(strings.cancel);
    assert_eq!(menu(&app), None);
    assert_eq!(profiles_of(&app, key).0.len(), 5);
    choose_item(&mut app, key, &delete);
    app.click(strings.delete);

    assert_eq!(menu(&app), None);
    assert_eq!(profiles_of(&app, key), (vec![0, 0, 0, 0], 1));
    assert_eq!(app.effects(), [switched(&app, key)]);

    app.worker(Msg::ChangeControl(
        key,
        ControlChange::Source(Source::Device),
    ));
    assert!(!app.can_send(&opener(key)));
}

#[test]
fn keyboard_profile_items_that_go_pass_no_held_enter_on() {
    // With a held Enter: "Add profile" closes the menu, and its button gets none of it.
    let (mut app, key) = app_with_profiles(MAX_PROFILES - 1);
    app.focus(|msg| *msg == opener(key));
    app.key(Key::Activate);
    walk_to(&mut app, &Msg::Profile(key, ProfileMsg::Add));
    app.key(Key::Activate);
    app.effects();
    for _ in 0..3 {
        app.event(InputEvent::KeyRepeat(Key::Activate));
    }
    assert_eq!(app.effects(), []);
    assert_eq!(menu(&app), None);
    assert_eq!(profiles_of(&app, key).0.len(), MAX_PROFILES);

    // "Delete" goes with its question.
    let (mut app, key) = app_with_profiles(2);
    app.focus(|msg| *msg == opener(key));
    app.key(Key::Activate);
    walk_to(&mut app, &Msg::Profile(key, ProfileMsg::AskDelete(true)));
    app.key(Key::Activate);
    for _ in 0..3 {
        app.event(InputEvent::KeyRepeat(Key::Activate));
    }
    assert_eq!(menu(&app), Some(ProfileMenu::AskDelete), "not cancelled");
    walk_to(&mut app, &Msg::Profile(key, ProfileMsg::Delete(0)));
    app.key(Key::Activate);
    app.effects();
    for _ in 0..3 {
        app.event(InputEvent::KeyRepeat(Key::Activate));
    }
    assert_eq!(app.effects(), []);
    assert_eq!(menu(&app), None);
    assert_eq!(profiles_of(&app, key).0.len(), 1);
}

/// Runs `check` on the app with every number of profiles from `least` on, in
/// both languages, in the smallest and the usual window.
fn for_all_profile_rows(least: usize, check: impl Fn(&mut TestApp, DeviceKey, &str)) {
    for language in Language::ALL {
        for size in [WINDOW_MIN_SIZE, WINDOW_SIZE] {
            for count in least..=MAX_PROFILES {
                let (mut app, key) = app_with_profiles(count);
                app.program.resize(size, &mut app.canvas);
                app.worker(Msg::SetLanguage(language));
                app.effects();
                check(&mut app, key, &format!("{count}, {language:?}, {size:?}"));
            }
        }
    }
}

/// Returns points on the left edge, in the middle and on the right edge of
/// the element that sends `msg`.
fn points_on(app: &TestApp, msg: &Msg) -> [Point; 3] {
    let rect = sender(app, msg);
    let y = rect.center().y;
    [rect.x + 1.0, rect.center().x, rect.right() - 1.0].map(|x| Point::new(x, y))
}

#[test]
fn keyboard_profile_double_click_on_delete_profile_deletes_nothing() {
    for_all_profile_rows(2, |app, key, case| {
        let count = profiles_of(app, key).0.len();
        for index in 0..3 {
            open(app, key);
            let at = points_on(app, &Msg::Profile(key, ProfileMsg::AskDelete(true)))[index];
            for click in 1..=4 {
                app.click_at(at);
                assert_eq!(profiles_of(app, key).0.len(), count, "{case}, {at:?}");
                let asks = menu(app);
                assert_eq!(
                    asks,
                    Some(ProfileMenu::AskDelete),
                    "{case}, {at:?}, {click}"
                );
            }
            // Meant or not, "Delete" is never where the asking item was.
            let delete = sender(app, &Msg::Profile(key, ProfileMsg::Delete(0)));
            assert!(!delete.contains(at), "{case}: {delete:?} at {at:?}");
            pause(app);
            app.click(app.strings().cancel);
        }
    });
}

#[test]
fn keyboard_profile_answers_do_not_ask_or_delete_again() {
    for_all_profile_rows(2, |app, key, case| {
        let count = profiles_of(app, key).0.len();
        let answers = [
            (ProfileMsg::AskDelete(false), 0),
            (ProfileMsg::Delete(0), 1),
        ];
        for (answer, deleted) in answers {
            for index in 0..3 {
                while profiles_of(app, key).0.len() < count {
                    app.worker(Msg::Profile(key, ProfileMsg::Add));
                }
                app.worker(Msg::Profile(key, ProfileMsg::Choose(0)));
                app.worker(Msg::Profile(key, ProfileMsg::AskDelete(true)));
                pause(app);
                let at = points_on(app, &Msg::Profile(key, answer))[index];
                for _ in 0..3 {
                    app.click_at(at);
                    let left = profiles_of(app, key).0.len();
                    assert_eq!(left, count - deleted, "{case}, {answer:?}, {at:?}");
                    assert_eq!(menu(app), None, "{case}");
                }
                pause(app);
            }
        }
    });
}

#[test]
fn keyboard_profiles_added_by_clicks_at_one_place_end_without_a_question() {
    for_all_profile_rows(1, |app, key, case| {
        let count = profiles_of(app, key).0.len();
        if count == MAX_PROFILES {
            return;
        }
        for index in 0..3 {
            while profiles_of(app, key).0.len() > count {
                app.worker(Msg::Profile(key, ProfileMsg::AskDelete(true)));
                let at = profiles_of(app, key).1;
                app.worker(Msg::Profile(key, ProfileMsg::Delete(at)));
            }
            open(app, key);
            let at = points_on(app, &Msg::Profile(key, ProfileMsg::Add))[index];
            for _ in 0..MAX_PROFILES + 2 {
                app.click_at(at);
                assert_eq!(menu(app), None, "{case}, {at:?}");
            }
            assert_eq!(profiles_of(app, key).0.len(), count + 1, "{case}, {at:?}");
            pause(app);
        }
    });
}

#[test]
fn keyboard_profile_question_moves_nothing_and_a_held_enter_does_not_answer() {
    let (mut app, key) = app_with_profiles(2);
    // Every text of the page without the popup, and its place.
    let page = |app: &TestApp| {
        let mut canvas = RecordingCanvas::new();
        let root = app.program.root();
        root.paint(&mut canvas, app.program.theme(), &Interaction::default());
        let texts = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::Text { text, rect, .. } => Some((text.clone(), *rect)),
            _ => None,
        });
        texts.collect::<Vec<_>>()
    };
    let before = page(&app);

    app.focus(|msg| *msg == opener(key));
    app.key(Key::Activate);
    walk_to(&mut app, &Msg::Profile(key, ProfileMsg::AskDelete(true)));
    app.key(Key::Activate);
    assert!(app.shows(&question(&app, 0)));
    assert!(focused(
        &app,
        &Msg::Profile(key, ProfileMsg::AskDelete(false))
    ));
    assert_eq!(page(&app), before);
    app.event(InputEvent::KeyRepeat(Key::Activate));

    assert!(app.shows(&question(&app, 0)));
    assert_eq!(profiles_of(&app, key).0.len(), 2);
    app.key(Key::Right);
    app.key(Key::Activate);
    assert_eq!(profiles_of(&app, key), (vec![1], 0));
    assert!(focused(&app, &opener(key)));
}

#[test]
fn keyboard_profile_menu_and_question_go_with_what_they_were_about() {
    let gone = || devices_in(SampleState::Several);
    let mut unplugged = devices_in(SampleState::Keyboard);
    unplugged[0].connection = None;
    // Still there, but MyGearPanel can no longer control it.
    let mut lost = devices_in(SampleState::Keyboard);
    lost[0].control = None;
    let key = unplugged[0].key;
    let ways = [
        vec![Msg::SelectTab(1)],
        vec![Msg::ShowPage(Page::Settings), Msg::ShowPage(Page::Main)],
        vec![Msg::WindowVisible(false), Msg::WindowVisible(true)],
        vec![Msg::Profile(key, ProfileMsg::Next)],
        vec![Msg::Profile(key, ProfileMsg::Choose(1))],
        vec![Msg::Profile(key, ProfileMsg::Add)],
        vec![Msg::Profile(key, ProfileMsg::Open(false))],
        vec![Msg::ToggleHelp(HelpTopic::Control)],
        vec![
            Msg::ChangeControl(key, ControlChange::Source(Source::Device)),
            Msg::ChangeControl(key, ControlChange::Source(Source::App)),
        ],
        vec![
            Msg::DevicesChanged(unplugged),
            Msg::DevicesChanged(devices_in(SampleState::Keyboard)),
        ],
        vec![
            Msg::DevicesChanged(lost.clone()),
            Msg::DevicesChanged(devices_in(SampleState::Keyboard)),
        ],
        vec![
            Msg::DevicesChanged(gone()),
            Msg::SelectDevice(0),
            Msg::SelectDevice(1),
        ],
    ];
    for msgs in ways {
        for shown in [ProfileMsg::Open(true), ProfileMsg::AskDelete(true)] {
            let (mut app, _) = app_with_profiles(2);
            app.worker(Msg::Profile(key, shown));
            assert!(menu(&app).is_some(), "{shown:?}");

            for msg in msgs.clone() {
                app.worker(msg);
            }

            assert_eq!(menu(&app), None, "{shown:?}, {msgs:?}");
        }
    }
}

#[test]
fn keyboard_profile_menu_stays_through_a_report_and_ends_by_hand() {
    let (mut app, key) = app_with_profiles(2);
    open(&mut app, key);
    app.worker(Msg::DevicesChanged(devices_in(SampleState::Keyboard)));
    assert_eq!(menu(&app), Some(ProfileMenu::List));
    app.key(Key::Escape);
    assert_eq!(menu(&app), None);

    open(&mut app, key);
    app.key(Key::Tab);
    assert_eq!(menu(&app), None);

    // Beside it, and on its button.
    open(&mut app, key);
    app.click_at(Point::new(200.0, 400.0));
    assert_eq!(menu(&app), None);
    open(&mut app, key);
    let button = sender(&app, &Msg::Profile(key, ProfileMsg::Open(false)));
    app.click_at(button.center());
    assert_eq!(menu(&app), None);
    assert_eq!(profiles_of(&app, key).0.len(), 2);
}

#[test]
fn keyboard_profile_menu_and_help_are_never_open_together() {
    let (mut app, key) = app_with_profiles(2);
    app.worker(Msg::ToggleHelp(HelpTopic::Control));
    app.worker(opener(key));
    assert_eq!(app.model().open_help, None);
    assert_eq!(menu(&app), Some(ProfileMenu::List));

    app.worker(Msg::ToggleHelp(HelpTopic::Control));

    assert_eq!(app.model().open_help, Some(HelpTopic::Control));
    assert_eq!(menu(&app), None);
}

#[test]
fn keyboard_profile_control_changes_between_numbers_and_one_button_and_keeps_the_focus() {
    let (mut app, key) = app_with_profiles(MAX_PROFILES - 2);
    let strings = app.strings();
    let number = Msg::Profile(key, ProfileMsg::Choose(1));
    assert!(app.shows(strings.profile) && app.can_send(&number));

    app.focus(|msg| *msg == opener(key));
    app.key(Key::Activate);
    walk_to(&mut app, &Msg::Profile(key, ProfileMsg::Add));
    app.key(Key::Activate);

    assert!(app.shows(&named(&app, 3)));
    assert!(!app.shows(strings.profile) && !app.can_send(&number));
    assert!(focused(&app, &opener(key)));

    app.key(Key::Activate);
    walk_to(&mut app, &Msg::Profile(key, ProfileMsg::AskDelete(true)));
    app.key(Key::Activate);
    app.key(Key::Right);
    app.key(Key::Activate);

    assert_eq!(profiles_of(&app, key).0.len(), 3);
    assert!(app.shows(strings.profile) && app.can_send(&number));
    assert!(focused(&app, &opener(key)));
}

#[test]
fn keyboard_profile_delete_after_the_profile_key_deletes_nothing() {
    let (mut app, key) = app_with_profiles(2);
    let delete = |index| Msg::Profile(key, ProfileMsg::Delete(index));

    // Without a question.
    app.worker(delete(0));
    // The question was about another profile than the one in force now.
    app.worker(Msg::Profile(key, ProfileMsg::AskDelete(true)));
    app.worker(Msg::Profile(key, ProfileMsg::Next));
    app.worker(delete(0));
    app.worker(delete(1));
    // An answer that names another than the one asked about.
    app.worker(Msg::Profile(key, ProfileMsg::AskDelete(true)));
    app.worker(delete(0));

    assert_eq!(profiles_of(&app, key).0.len(), 2);
}

#[test]
fn keyboard_profile_menu_is_refused_while_the_keyboard_is_away() {
    let (mut app, key) = app_with_profiles(2);
    let mut away = devices_in(SampleState::Keyboard);
    away[0].connection = None;
    app.worker(Msg::DevicesChanged(away));

    assert!(!app.can_send(&opener(key)));
    assert!(!app.can_send(&Msg::Profile(key, ProfileMsg::Choose(1))));
    for msg in [
        ProfileMsg::Open(true),
        ProfileMsg::AskDelete(true),
        ProfileMsg::Delete(0),
    ] {
        app.worker(Msg::Profile(key, msg));
        assert_eq!(menu(&app), None, "{msg:?}");
    }
    assert_eq!(profiles_of(&app, key).0.len(), 2);
}

#[test]
fn keyboard_profile_menu_and_question_are_of_one_keyboard() {
    let mut views = devices_in(SampleState::Keyboard);
    let first = views[0].key;
    let mut second = views[0].clone();
    let other = DeviceKey::new(0x1B1C, 0x1BFF);
    second.key = other;
    views.push(second);
    let mut app = TestApp::new(views);
    for key in [first, other] {
        app.worker(Msg::ChangeControl(key, ControlChange::Source(Source::App)));
        app.worker(Msg::Profile(key, ProfileMsg::Add));
    }
    app.worker(Msg::SelectDevice(0));
    app.worker(Msg::Profile(first, ProfileMsg::AskDelete(true)));
    let asked = Some((first, ProfileMenu::AskDelete));

    // The profile key of the other keyboard, and an answer that names it.
    app.worker(Msg::Profile(other, ProfileMsg::Next));
    assert_eq!(app.model().profile_menu, asked);
    app.worker(Msg::Profile(other, ProfileMsg::Delete(0)));
    assert_eq!(app.model().profile_menu, asked);
    assert_eq!(profiles_of(&app, other).0.len(), 2);
    assert_eq!(profiles_of(&app, first).0.len(), 2);

    app.worker(Msg::SelectDevice(1));
    assert_eq!(menu(&app), None);
    app.worker(Msg::Profile(first, ProfileMsg::AskDelete(true)));
    assert_eq!(menu(&app), None, "it is not selected");
}

#[test]
fn keyboard_profile_deleting_the_last_brings_the_one_before() {
    let (mut app, key) = app_with_profiles(3);
    app.worker(Msg::Profile(key, ProfileMsg::Choose(2)));
    app.effects();
    let delete = delete_item(&app, 2);

    choose_item(&mut app, key, &delete);
    app.click(app.strings().delete);

    assert_eq!(profiles_of(&app, key), (vec![0, 1], 1));
    assert_eq!(app.effects(), [switched(&app, key)]);
}

#[test]
fn keyboard_profile_menu_and_question_fit_the_smallest_window_in_polish() {
    let (mut app, key) = app_with_profiles(MAX_PROFILES);
    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
    app.worker(Msg::SetLanguage(Language::Polish));
    let fits = |app: &TestApp| {
        let popup = app.program.root().open_popup().expect("the menu is open");
        let rect = popup.rect();
        let (width, height) = (WINDOW_MIN_SIZE.width, WINDOW_MIN_SIZE.height);
        assert!(rect.x >= 0.0 && rect.right() <= width, "{rect:?}");
        assert!(rect.y >= 0.0 && rect.bottom() <= height, "{rect:?}");
        let mut canvas = RecordingCanvas::new();
        popup.paint(&mut canvas, app.program.theme(), &Interaction::default());
        for call in canvas.calls().to_vec() {
            if let DrawCall::Text {
                text,
                rect: place,
                style,
                ..
            } = call
            {
                let size = canvas.measure_text(&text, &style, place.width);
                assert!(size.height <= place.height + 0.01, "{text} is cut");
                assert!(size.width <= place.width + 0.01, "{text} is cut");
                assert!(rect.contains(place.center()), "{text} is outside");
            }
        }
    };

    open(&mut app, key);
    fits(&app);
    let delete = delete_item(&app, 0);
    app.click(&delete);
    fits(&app);
}

#[test]
fn keyboard_profile_menu_lies_over_the_groups_and_goes_when_the_page_is_scrolled() {
    let (mut app, key) = app_with_profiles(MAX_PROFILES);
    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
    for scrolled in [false, true] {
        if scrolled {
            app.event(InputEvent::PointerMoved(Point::new(400.0, 300.0)));
            app.event(InputEvent::Wheel { notches: -2.0 });
            assert!(app.program.scrolls()[1] > 0.0);
        }
        let before = app.program.scrolls().to_vec();
        open(&mut app, key);
        let button = sender(&app, &Msg::Profile(key, ProfileMsg::Open(false)));
        let popup = app.program.root().open_popup().expect("the menu").rect();
        assert!(
            popup.y >= button.bottom() && popup.bottom() > 56.0,
            "{popup:?}"
        );
        assert!((popup.right() - button.right()).abs() < 0.01, "{popup:?}");
        // The item under the mouse is clicked, not the group below it.
        let item = sender(&app, &Msg::Profile(key, ProfileMsg::Choose(2)));
        app.click_at(item.center());
        assert_eq!(profiles_of(&app, key).1, 2);
        assert_eq!(app.program.scrolls(), before);
        app.worker(Msg::Profile(key, ProfileMsg::Choose(0)));

        open(&mut app, key);
        app.event(InputEvent::PointerMoved(Point::new(400.0, 500.0)));
        app.event(InputEvent::Wheel {
            notches: if scrolled { 1.0 } else { -1.0 },
        });
        assert_eq!(menu(&app), None, "scrolled: {scrolled}");
        app.event(InputEvent::Wheel { notches: 100.0 });
    }
}

#[test]
fn keyboard_profile_key_goes_round_and_drops_what_was_picked() {
    let (mut app, key) = app_with_profiles(2);
    let next = || Msg::Profile(key, ProfileMsg::Next);
    app.click("W");
    let paint = ControlChange::Paint(
        app.model().selection.parts().clone(),
        RgbColor::new(0, 255, 0),
    );
    app.worker(Msg::ChangeControl(key, paint));
    assert!(app.model().selection.can_undo());
    app.effects();

    // The window is closed to the tray.
    app.worker(Msg::WindowVisible(false));
    app.worker(next());
    assert_eq!(profiles_of(&app, key).1, 1);
    assert_eq!(app.effects(), [switched(&app, key)]);
    assert_eq!(app.model().selection, Selection::default());
    let config = app.model().preferences.control_config(key);
    assert!(
        config.colors.is_empty(),
        "the color is of the other profile"
    );
    app.worker(next());
    assert_eq!(profiles_of(&app, key).1, 0);

    // With one profile it does nothing, and also not when the keyboard is in
    // control again by the time the key is heard.
    let (mut app, key) = app_with_profiles(1);
    app.click("W");
    app.worker(next());
    assert_eq!(app.effects(), []);
    assert!(!app.model().selection.parts().is_empty());
    let (mut app, _) = app_with_profiles(2);
    app.worker(Msg::ChangeControl(
        key,
        ControlChange::Source(Source::Device),
    ));
    app.effects();
    app.worker(next());
    assert_eq!((app.effects(), profiles_of(&app, key).1), (vec![], 0));
}

#[test]
fn keyboard_profile_switch_drops_the_macro_being_recorded() {
    let (mut app, key) = app_with_macro();
    let caps_lock = PartId(57);
    let recorded = || Msg::MacroRecorded(key, caps_lock, "once quick 43+0 43-0".parse().unwrap());
    app.focus(|msg| *msg == Msg::Keys(KeysMsg::Record));
    app.key(Key::Activate);
    let add = app.strings().add_profile;
    choose_item(&mut app, key, add);
    app.effects();

    app.worker(recorded());

    assert_eq!(app.effects(), []);
    assert_eq!(app.model().recording, None);
    assert_eq!(app.model().key_editor.part(), None);
    let profiles = app.model().preferences.control_profiles(key);
    assert!(profiles.all().iter().all(|one| one.macros.is_empty()));
    // The next one is kept.
    app.click("Caps");
    app.focus(|msg| *msg == Msg::Keys(KeysMsg::Record));
    app.key(Key::Activate);
    app.worker(recorded());
    let config = app.model().preferences.control_config(key);
    assert_eq!(config.macros.len(), 1);
}
