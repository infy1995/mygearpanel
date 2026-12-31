//! The head of the page: it stays in view while the page below it scrolls, ends where the
//! cards end and has room for all that it says.

use mygearpanel_app::app::DeviceSummary;

use super::*;
use crate::sizes::BAR_WINDOWS;
use crate::states::states;

/// Height of the head.
const HEAD: f32 = 56.0;

/// Devices of every kind, each with several tabs and a page that scrolls in the smallest
/// window.
const KINDS: [SampleState; 4] = [
    SampleState::Connected,
    SampleState::KeyboardControlled,
    SampleState::KeyboardLight,
    SampleState::HeadsetAttention,
];

/// Starts the app with the devices of `state` in the smallest window.
fn small(state: SampleState) -> TestApp {
    let mut app = app_with_wireless_keyboard(state, Language::Polish);
    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
    app
}

/// Returns the head: what stands above the region with the cards.
fn head_element(app: &TestApp) -> &Element<Msg> {
    let page = app.program.root().children().last();
    &page.expect("a page").children()[0]
}

/// Returns everything that the head paints.
fn head(app: &TestApp) -> Vec<DrawCall> {
    let mut canvas = RecordingCanvas::new();
    let theme = app.program.theme();
    head_element(app).paint(&mut canvas, theme, &Interaction::default());
    canvas.calls().to_vec()
}

/// Returns the first card of the page.
fn first_card(app: &TestApp) -> Rect {
    let surface = Fill::Solid(app.program.theme().colors.surface);
    let painted = app.painted();
    let mut calls = painted.calls().iter();
    let card = calls.find_map(|call| match call {
        DrawCall::FillRect { rect, fill, .. } if *fill == surface => Some(*rect),
        _ => None,
    });
    card.expect("a card")
}

/// Points at the head and scrolls to the end of the page.
fn scroll_down(app: &mut TestApp) {
    app.event(InputEvent::PointerMoved(Point::new(400.0, 5.0)));
    app.event(InputEvent::Wheel { notches: -100.0 });
}

#[test]
fn head_stays_while_the_page_scrolls_and_when_a_failure_comes() {
    for state in KINDS {
        let mut app = small(state);
        let before = head(&app);
        let name = &app.model().device_views[0].info.name;
        let is_name = |call: &DrawCall| matches!(call, DrawCall::Text { text, .. } if text == name);
        assert!(before.iter().any(is_name), "{state:?}: {before:?}");
        let bar = app.program.scrolls()[0];

        scroll_down(&mut app);
        assert!(app.program.scrolls()[1] > 0.0, "{state:?}");
        assert_eq!(app.program.scrolls()[0], bar, "the bar stays");
        assert_eq!(head(&app), before, "{state:?}");

        let device = app.model().device_views[0].key;
        app.worker(Msg::ApplyFailed(DeviceFailure {
            device,
            ..timed_out()
        }));
        assert_eq!(head(&app), before, "{state:?}");
    }
}

#[test]
fn page_begins_right_below_the_head() {
    let tabs = |app: &TestApp| sender(app, &Msg::SelectTab(0)).y;
    for state in KINDS {
        let mut app = small(state);
        // The badges of the headset change nothing.
        assert_eq!((tabs(&app), first_card(&app).y), (HEAD, 104.0), "{state:?}");
        app.program.resize(LARGE_WINDOW, &mut app.canvas);
        assert_eq!((tabs(&app), first_card(&app).y), (HEAD, 104.0), "{state:?}");
        app.worker(Msg::ShowPage(Page::Settings));
        assert_eq!(first_card(&app).y, HEAD);
    }
    // One tab has no row, and neither has a page without devices.
    let k100 = devices_in(SampleState::Several).remove(1);
    let one_tab = TestApp::new(vec![k100]);
    assert!(!one_tab.can_send(&Msg::SelectTab(0)));
    assert_eq!(first_card(&one_tab).y, HEAD);
    assert_eq!(first_card(&TestApp::new(Vec::new())).y, HEAD);
}

#[test]
fn head_and_cards_begin_and_end_in_line_in_every_state_and_window() {
    let mut scrolling = [0, 0];
    for state in states(Language::Polish) {
        for window in WINDOWS.into_iter().chain(BAR_WINDOWS) {
            let mut app = TestApp::new(Vec::new());
            app.program = Program::new(
                state.model.clone(),
                |model, msg| drop(app::update(model, msg)),
                app::view,
                Theme::dark(),
            );
            app.program.resize(window, &mut app.canvas);
            // The gallery has no bar and no head.
            let regions = app.program.root().regions();
            let [_, page] = regions[..] else {
                continue;
            };
            scrolling[usize::from(page.scroll_limit() > Some(0.0))] += 1;
            let sections = page.children()[0].rect();
            let head = head_element(&app).rect();
            assert_eq!(
                (head.x, head.right(), head.y, head.height),
                (sections.x, sections.right(), 0.0, HEAD),
                "{} in {window:?}",
                state.name
            );
        }
    }
    assert!(scrolling.iter().all(|&count| count > 0), "{scrolling:?}");
}

#[test]
fn controls_of_the_head_end_with_the_cards_and_come_before_the_tabs() {
    let app = small(SampleState::KeyboardControlled);
    let key = app.model().device_views[0].key;
    let root = app.program.root();
    let profile = |msg: &Msg| matches!(msg, Msg::Profile(device, _) if *device == key);
    let order: Vec<u8> = root
        .clickable_ids()
        .into_iter()
        .filter_map(|id| {
            let rect = root.find(id)?.rect();
            let msg = root.message(id);
            Some(match msg {
                Some(msg) if profile(msg) => {
                    assert!(rect.y >= 12.0 && rect.bottom() <= 44.0, "{rect:?}");
                    1
                }
                Some(Msg::SelectTab(_)) => 2,
                Some(Msg::SelectDevice(_) | Msg::ShowPage(_)) => 0,
                _ => 3,
            })
        })
        .collect();
    assert!(order.is_sorted(), "{order:?}");
    assert!([0, 1, 2, 3].iter().all(|part| order.contains(part)));
    let ends = root.clickable_ids().into_iter().filter_map(|id| {
        let is_profile = root.message(id).is_some_and(profile);
        is_profile.then(|| root.find(id).map(|it| it.rect().right()))?
    });
    assert_eq!(ends.fold(0.0, f32::max), first_card(&app).right());
}

#[test]
fn control_of_the_profiles_ends_with_the_cards_however_many_and_with_the_question() {
    let mut app = small(SampleState::KeyboardControlled);
    let key = app.model().device_views[0].key;
    for count in 1..=MAX_PROFILES {
        if count > 1 {
            app.worker(Msg::Profile(key, ProfileMsg::Add));
        }
        let closed = sender(&app, &Msg::Profile(key, ProfileMsg::Open(true)));
        assert_eq!(closed.right(), first_card(&app).right(), "{count}");
        if count > 1 {
            app.worker(Msg::Profile(key, ProfileMsg::AskDelete(true)));
            let asking = sender(&app, &Msg::Profile(key, ProfileMsg::Open(false)));
            assert_eq!(asking, closed, "{count}");
            let menu = app.program.root().open_popup().expect("the question");
            assert_eq!(menu.rect().right(), closed.right(), "{count}");
            app.worker(Msg::Profile(key, ProfileMsg::Open(false)));
        }
    }
}

#[test]
fn ring_of_a_tab_is_whole_below_the_head() {
    let mut app = small(SampleState::Connected);
    app.focus(|msg| *msg == Msg::SelectTab(0));

    let painted = app.painted();
    let calls = painted.calls();
    let ring = calls.iter().rposition(|call| {
        matches!(call, DrawCall::StrokeRect { stroke, .. }
            if stroke.color == app.program.theme().colors.focus)
    });
    let ring = ring.expect("the ring");
    let DrawCall::StrokeRect { rect, stroke, .. } = &calls[ring] else {
        unreachable!();
    };
    let clip = calls[..ring].iter().rev().find_map(|call| match call {
        DrawCall::PushClip { rect } => Some(*rect),
        _ => None,
    });
    let clip = clip.expect("the page clips it");
    let top = rect.y - stroke.width / 2.0;
    assert!(clip.y <= top, "{clip:?} cuts {rect:?}");
    // It lies in the empty part of the head, below its controls.
    assert_eq!(clip.y, HEAD - 2.0 * app.program.theme().metrics.focus_width);
}

#[test]
fn tab_key_brings_a_control_into_view_below_the_head() {
    for state in KINDS {
        let mut app = small(state);
        let tab = Msg::SelectTab(0);
        scroll_down(&mut app);
        assert!(sender(&app, &tab).y < HEAD, "{state:?}");

        app.focus(|msg| *msg == tab);

        assert_eq!(sender(&app, &tab).y, HEAD, "{state:?}");
    }
}

/// Returns the texts of the head that are shorter than they should be.
fn cut_texts(app: &TestApp) -> Vec<String> {
    let mut canvas = RecordingCanvas::new();
    let texts = head(app).into_iter().filter_map(|call| match call {
        DrawCall::Text {
            text, rect, style, ..
        } => {
            let whole = canvas.measure_text(&text, &style, f32::INFINITY).width;
            (rect.width + 0.01 < whole).then_some(text)
        }
        _ => None,
    });
    texts.collect()
}

#[test]
fn widest_name_and_state_are_whole_in_the_smallest_window() {
    for language in Language::ALL {
        // The longest name of all models, on a headset that can be in use.
        let mut headset = devices_in(SampleState::Headset).remove(0);
        "Arctis Nova 7 Wireless".clone_into(&mut headset.info.name);
        headset.connection = None;
        let mut app = app_in(WINDOW_MIN_SIZE, &headset, false);
        app.worker(Msg::SetLanguage(language));
        app.worker(Msg::VendorAppsRunning(vec![VendorApp::TurtleBeachSwarm]));

        let texts = head(&app);
        let shows = |start: &str| {
            texts
                .iter()
                .any(|call| matches!(call, DrawCall::Text { text, .. } if text.starts_with(start)))
        };
        assert!(shows("Arctis Nova 7 Wireless"), "{texts:?}");
        assert!(shows(app.strings().in_use), "{texts:?}");
        assert_eq!(cut_texts(&app), Vec::<String>::new());
    }
}

#[test]
fn head_says_nothing_about_a_device_that_the_worker_has_not_reported() {
    let device = DeviceSummary::from_info(&mouse().info);
    let (name, ids) = (device.name.clone(), device.ids.clone());
    let update = |model: &mut Model, msg| drop(app::update(model, msg));
    let model = Model::new(
        Page::Main,
        Language::English,
        vec![device],
        Preferences::default(),
    );
    let mut app = TestApp::new(Vec::new());
    app.program = Program::new(model, update, app::view, Theme::dark());
    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);

    let texts = head(&app).into_iter().filter_map(|call| match call {
        DrawCall::Text { text, .. } => Some(text),
        _ => None,
    });
    assert_eq!(texts.collect::<Vec<_>>(), [name]);
    // The bar keeps what it shows.
    assert!(app.shows(&ids), "{:?}", app.texts());
}

#[test]
fn page_without_devices_has_a_head_and_the_messages_below_it() {
    let mut app = TestApp::new(Vec::new());
    let strings = app.strings();
    let title = |app: &TestApp| {
        let texts = head(app).into_iter().filter_map(|call| match call {
            DrawCall::Text { text, .. } => Some(text),
            _ => None,
        });
        texts.collect::<Vec<_>>()
    };
    assert_eq!(title(&app), [strings.devices]);

    app.worker(Msg::SaveFailed(SaveFailure::NoLocation));

    assert_eq!(title(&app), [strings.devices]);
    let dismiss = sender(&app, &Msg::DismissProblem);
    assert!(HEAD < dismiss.y && dismiss.bottom() < first_card(&app).y);

    app.worker(Msg::ShowPage(Page::Settings));
    assert_eq!(title(&app), [strings.settings]);
}
