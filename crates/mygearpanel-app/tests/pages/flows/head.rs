//! The head of the page: it stays in view while the page below it scrolls, as the tabs of a
//! device do, and has room for all that it says.

use mygearpanel_app::app::DeviceSummary;

use super::*;
use crate::states::states;

/// Height of the head.
const HEAD: f32 = 56.0;

/// How far before the end of the panel the head of a device ends.
pub(super) const HEAD_END: f32 = 20.0;

/// Devices of every kind, each with several tabs.
const KINDS: [SampleState; 4] = [
    SampleState::Connected,
    SampleState::KeyboardControlled,
    SampleState::KeyboardLight,
    SampleState::HeadsetAttention,
];

/// Starts the app with the devices of `state` in a window so low that every page scrolls. The
/// drawing of a keyboard needs the height of the smallest window.
fn small(state: SampleState) -> TestApp {
    let mut app = app_with_wireless_keyboard(state, Language::Polish);
    let is_keyboard = app.model().device_views[0].layout.is_some();
    let height = if is_keyboard {
        WINDOW_MIN_SIZE.height
    } else {
        300.0
    };
    app.program
        .resize(Size::new(WINDOW_MIN_SIZE.width, height), &mut app.canvas);
    app
}

/// Returns the head: what stands above the region with the groups.
pub(super) fn head_element(app: &TestApp) -> &Element<Msg> {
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

/// Returns the first surface of the page, or the panel of a device.
pub(super) fn first_surface(app: &TestApp) -> Rect {
    let surface = Fill::Solid(app.program.theme().colors.surface);
    let painted = app.painted();
    let mut calls = painted.calls().iter();
    let surface = calls.find_map(|call| match call {
        // The open tab has the same color.
        DrawCall::FillRect { rect, fill, .. } if *fill == surface && rect.width > 400.0 => {
            Some(*rect)
        }
        _ => None,
    });
    surface.expect("a surface")
}

/// Returns everything that the tabs paint.
fn tabs(app: &TestApp) -> Vec<DrawCall> {
    let page = app.program.root().children().last();
    let tabs = &page.expect("a page").children()[2];
    let mut canvas = RecordingCanvas::new();
    tabs.paint(&mut canvas, app.program.theme(), &Interaction::default());
    canvas.calls().to_vec()
}

/// Points at the head and scrolls to the end of the page.
fn scroll_down(app: &mut TestApp) {
    app.event(InputEvent::PointerMoved(Point::new(400.0, 5.0)));
    app.event(InputEvent::Wheel { notches: -100.0 });
}

#[test]
fn head_and_tabs_stay_while_the_options_scroll_and_when_a_message_comes() {
    for state in KINDS {
        let mut app = small(state);
        let before = head(&app);
        let tabs_before = tabs(&app);
        assert!(!tabs_before.is_empty(), "{state:?}");
        let name = &app.model().device_views[0].info.name;
        let is_name = |call: &DrawCall| matches!(call, DrawCall::Text { text, .. } if text == name);
        assert!(before.iter().any(is_name), "{state:?}: {before:?}");
        let bar = app.program.scrolls()[0];

        scroll_down(&mut app);
        assert!(app.program.scrolls()[1] > 0.0, "{state:?}");
        assert_eq!(app.program.scrolls()[0], bar, "the bar stays");
        assert_eq!(head(&app), before, "{state:?}");
        assert_eq!(tabs(&app), tabs_before, "{state:?}");

        let device = app.model().device_views[0].key;
        let failure = DeviceFailure {
            device,
            ..timed_out()
        };
        for msg in [
            Msg::ApplyFailed(failure),
            Msg::FileProblem(FileProblem::Damaged),
            Msg::SaveFailed(SaveFailure::NoLocation),
        ] {
            app.worker(msg.clone());
            assert_eq!(head(&app), before, "{state:?}, {msg:?}");
            assert_eq!(tabs(&app), tabs_before, "{state:?}, {msg:?}");
        }
    }
}

#[test]
fn page_begins_right_below_the_head() {
    let tabs = |app: &TestApp| sender(app, &Msg::SelectTab(0)).y;
    let drawing = |app: &TestApp| {
        let page = app.program.root().children().last().expect("a page");
        page.children()[1].rect()
    };
    for state in KINDS {
        let mut app = small(state);
        // The badges of the headset change nothing.
        // The drawing of a keyboard stands above the tabs, the one of a mouse beside them.
        let tabs_at = if app.model().device_views[0].layout.is_some() {
            let below = drawing(&app);
            assert_eq!(below.y, HEAD, "{state:?}");
            below.bottom() + app.program.theme().metrics.drawing_gap_below
        } else {
            HEAD
        };
        assert!((tabs(&app) - tabs_at).abs() < 1.0, "{state:?}");
        assert_eq!(first_surface(&app).y, tabs(&app) + 38.0, "{state:?}");
        app.program.resize(LARGE_WINDOW, &mut app.canvas);
        assert_eq!(
            (tabs(&app), first_surface(&app).y),
            (HEAD, 94.0),
            "{state:?}"
        );
        app.worker(Msg::ShowPage(Page::Settings));
        // The settings have no card; their groups begin 4 below the head.
        let regions = app.program.root().regions();
        let page = regions.last().expect("the settings scroll");
        assert_eq!(page.children()[0].rect().y, HEAD + 4.0, "{state:?}");
    }
    // One tab has no row, and neither has a page without devices.
    let k100 = devices_in(SampleState::Several).remove(1);
    let one_tab = TestApp::new(vec![k100]);
    assert!(!one_tab.can_send(&Msg::SelectTab(0)));
    assert_eq!(first_surface(&one_tab).y, HEAD);
    assert_eq!(first_surface(&TestApp::new(Vec::new())).y, HEAD);
}

#[test]
fn head_and_card_begin_and_end_in_line_on_a_page_without_a_device() {
    let mut scrolling = [0, 0];
    let has_device = |model: &Model| model.page == Page::Main && !model.devices.is_empty();
    for state in states(Language::Polish) {
        if has_device(&state.model) {
            continue;
        }
        for window in WINDOWS {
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
            // The column of the settings has 12 more after its content than before it.
            let after = if state.model.page == Page::Settings {
                12.0
            } else {
                0.0
            };
            assert_eq!(
                (head.x, head.right(), head.y, head.height),
                (sections.x, sections.right() + after, 0.0, HEAD),
                "{} in {window:?}",
                state.name
            );
        }
    }
    assert!(scrolling.iter().all(|&count| count > 0), "{scrolling:?}");
}

#[test]
fn controls_of_the_head_end_above_the_panel_and_come_before_the_drawing_and_the_tabs() {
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
                _ if root.is_pickable(id) && rect.width >= 600.0 => 2,
                Some(msg) if profile(msg) => {
                    assert!(rect.y >= 12.0 && rect.bottom() <= 44.0, "{rect:?}");
                    1
                }
                Some(Msg::SelectTab(_)) => 3,
                Some(Msg::SelectDevice(_) | Msg::ShowPage(_)) => 0,
                _ => 4,
            })
        })
        .collect();
    assert!(order.is_sorted(), "{order:?}");
    assert!([0, 1, 2, 3, 4].iter().all(|part| order.contains(part)));
    let ends = root.clickable_ids().into_iter().filter_map(|id| {
        let is_profile = root.message(id).is_some_and(profile);
        is_profile.then(|| root.find(id).map(|it| it.rect().right()))?
    });
    assert_eq!(
        ends.fold(0.0, f32::max),
        first_surface(&app).right() - HEAD_END
    );
}

#[test]
fn control_of_the_profiles_ends_at_one_place_however_many_and_with_the_question() {
    let mut app = small(SampleState::KeyboardControlled);
    let key = app.model().device_views[0].key;
    for count in 1..=MAX_PROFILES {
        if count > 1 {
            app.worker(Msg::Profile(key, ProfileMsg::Add));
        }
        let closed = sender(&app, &Msg::Profile(key, ProfileMsg::Open(true)));
        assert_eq!(
            closed.right(),
            first_surface(&app).right() - HEAD_END,
            "{count}"
        );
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
fn tab_key_brings_the_first_option_into_view_below_the_tabs() {
    for state in KINDS {
        let mut app = small(state);
        scroll_down(&mut app);
        let options = app.program.root().regions()[1];
        let view = options.scroll_view().expect("it is a region");
        let first = options.clickable_ids()[0];
        let place = |app: &TestApp| app.program.root().find(first).expect("it stays").rect();
        assert!(place(&app).y < view.y, "{state:?}");

        app.focus_element(first);

        assert!(place(&app).y >= view.y, "{state:?}");
        assert!(place(&app).bottom() <= view.bottom(), "{state:?}");
    }
}

/// Returns the texts of the head that are shorter than they should be.
pub(super) fn cut_texts(app: &TestApp) -> Vec<String> {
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
    assert!(HEAD < dismiss.y && dismiss.bottom() < first_surface(&app).y);

    app.worker(Msg::ShowPage(Page::Settings));
    assert_eq!(title(&app), [strings.settings]);
}
