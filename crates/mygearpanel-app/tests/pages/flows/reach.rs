//! How far the cursor goes for a movement of the hand, on the tab "Sensor".

use mygearpanel_app::sample::SCREEN_WIDTH;
use mygearpanel_ui::canvas::TextAlign;

use super::*;

fn on_screen(mut app: TestApp) -> TestApp {
    app.worker(Msg::ScreenWidth(Some(SCREEN_WIDTH)));
    app
}

/// Returns the widths of the track of the bar and of its filled part.
fn bar(app: &TestApp) -> (f32, f32) {
    let height = app.program.theme().metrics.progress_height;
    let painted = app.painted();
    let mut widths = painted.calls().iter().filter_map(|call| match call {
        DrawCall::FillRect { rect, .. } if (rect.height - height).abs() < 0.1 => Some(rect.width),
        _ => None,
    });
    let track = widths.next().expect("the track");
    (track, widths.next().expect("the filled part"))
}

#[test]
fn reach_is_the_share_of_the_screen() {
    let mut app = on_screen(app_with_mouse());
    let reach = app.strings().of_screen;

    assert!(app.shows(app.strings().hand_moves));
    assert!(app.shows(&reach(63)), "{:?}", app.texts());
    let (track, filled) = bar(&app);
    assert!((filled - track * 0.625).abs() < 0.5, "{filled} of {track}");

    app.click("3200");
    assert!(app.shows(&reach(125)));
    let (track, filled) = bar(&app);
    assert!((filled - track).abs() < 0.5, "full from 100%");
}

#[test]
fn reach_follows_the_thumb_and_takes_x() {
    let axis = |dpi| Dpi::new(dpi).expect("a DPI");
    let (x, y) = (axis(800), axis(1600));
    let mut view = mouse();
    view.settings.retain(|setting| {
        let kind = setting.kind();
        kind != SettingKind::DpiXy && kind != SettingKind::DpiLevels
    });
    view.settings.push(Setting::DpiXy { x, y });
    let mut app = on_screen(TestApp::new(vec![view]));
    let reach = app.strings().of_screen;
    assert!(app.shows(&reach(31)), "{:?}", app.texts());
    let (track, _) = bar(&app);

    // The slider of Y says nothing about the width.
    app.press_slider(1, 1.0);
    assert!(app.shows(&reach(31)));
    app.release_slider(1, 1.0);
    app.press_slider(0, 1.0);

    assert!(app.shows(&reach(1719)), "{:?}", app.texts());
    assert_eq!(
        bar(&app).0,
        track,
        "the widest text has its room from the start"
    );
}

#[test]
fn reach_is_missing_without_a_screen() {
    let mut app = on_screen(app_with_mouse());
    let name = app.strings().hand_moves;
    assert!(app.shows(name));

    app.worker(Msg::ScreenWidth(None));

    assert!(!app.shows(name));
}

#[test]
fn reach_text_ends_where_the_field_above_it_ends() {
    let app = on_screen(app_with_mouse());
    let text = (app.strings().of_screen)(63);
    let painted = app.painted();

    let align = painted.calls().iter().find_map(|call| match call {
        DrawCall::Text {
            text: shown, style, ..
        } if *shown == text => Some(style.align),
        _ => None,
    });

    assert_eq!(align, Some(TextAlign::End));
}
