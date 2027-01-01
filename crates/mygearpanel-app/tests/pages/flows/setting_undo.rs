//! The button at the end of the head that gives a simple setting its old value back.

use mygearpanel_app::selection::DrawingMsg;
use mygearpanel_core::DeviceKind;

use super::head::{HEAD_END, cut_texts, first_surface, head_element};
use super::*;

/// Side of the button, and the gap before what stands beside it.
const SIDE: f32 = 32.0;
const GAP: f32 = 12.0;

/// Returns `view` with `setting` in place of the value it had.
fn with(view: &DeviceView, setting: Setting) -> DeviceView {
    let mut view = view.clone();
    view.settings.retain(|it| it.kind() != setting.kind());
    view.settings.push(setting);
    view
}

/// Lets the first device report that it took `setting`.
fn take(app: &mut TestApp, setting: Setting) {
    let view = with(&app.model().device_views[0], setting);
    let key = view.key;
    app.worker(Msg::DevicesChanged(vec![view]));
    app.worker(Msg::SettingTaken(key, setting));
}

/// Changes the first device, which takes the value.
fn change(app: &mut TestApp, setting: Setting) {
    let key = app.model().device_views[0].key;
    app.worker(Msg::ApplySetting(key, setting));
    take(app, setting);
    app.effects();
}

fn undo_msg(app: &TestApp) -> Msg {
    Msg::UndoSetting(app.model().device_views[0].key)
}

/// Returns where each "Undo" is painted.
fn undo_signs(app: &TestApp) -> Vec<Rect> {
    let painted = app.painted();
    let signs = painted.calls().iter().filter_map(|call| match call {
        DrawCall::Icon { glyph, rect, .. } if *glyph == Glyph::UNDO => Some(*rect),
        _ => None,
    });
    signs.collect()
}

/// Returns a keyboard with profiles, a long name and a setting that can be taken back.
fn keyboard_with_profiles() -> DeviceView {
    let mut keyboard = devices_in(SampleState::KeyboardControlled).remove(0);
    "K100 RGB Optical-Mechanical Gaming Keyboard".clone_into(&mut keyboard.info.name);
    keyboard.supported.push(SettingKind::Sleep);
    with(&keyboard, Setting::Sleep(SleepTime::DEFAULT))
}

#[test]
fn nothing_moves_when_undo_appears() {
    let limiter = |on| Setting::Headset(HeadsetSetting::VolumeLimiter(on));
    let headset = devices_in(SampleState::HeadsetAttention).remove(0);
    for (device, tab, setting) in [
        (mouse(), 0, Setting::LiftOff(LiftOff::High)),
        (with(&headset, limiter(false)), 0, limiter(true)),
        (
            keyboard_with_profiles(),
            2,
            Setting::Sleep(SleepTime::NEVER),
        ),
    ] {
        let has_profiles = device.control.is_some();
        for window in WINDOWS {
            for language in Language::ALL {
                let start = || {
                    let mut app = app_in(window, &device, has_profiles);
                    app.worker(Msg::SetLanguage(language));
                    for _ in 1..3 {
                        app.worker(Msg::Profile(device.key, ProfileMsg::Add));
                    }
                    app.worker(Msg::SelectTab(tab));
                    app
                };
                let what = format!("{}, {language:?}, {window:?}", device.info.name);
                // The same value, but nobody asked for it here.
                let mut other = start();
                take(&mut other, setting);
                assert_eq!(undo_signs(&other), [], "{what}");
                let mut app = start();
                change(&mut app, setting);

                let button = sender(&app, &undo_msg(&app));

                let profiles = Msg::Profile(device.key, ProfileMsg::Open(true));
                let end = first_surface(&app).right() - HEAD_END;
                if has_profiles {
                    assert_eq!(sender(&app, &profiles).right(), end, "{what}");
                    assert_eq!(sender(&app, &profiles), sender(&other, &profiles), "{what}");
                    let label = app.painted().calls().iter().find_map(|call| match call {
                        DrawCall::Text { text, rect, .. } if text == app.strings().profile => {
                            Some(rect.x)
                        }
                        _ => None,
                    });
                    assert_eq!(label.map(|x| x - GAP), Some(button.right()), "{what}");
                } else {
                    assert_eq!(button.right(), end, "{what}");
                }
                assert_eq!((button.width, button.height), (SIDE, SIDE), "{what}");
                assert!(head_element(&app).rect().contains(button.center()));
                // The rest of the window is painted as without it.
                let rest = |app: &TestApp| {
                    let painted = app.painted();
                    let calls = painted.calls().iter().filter(|call| match call {
                        DrawCall::Icon { glyph, .. } => *glyph != Glyph::UNDO,
                        DrawCall::FillRect { rect, .. } | DrawCall::StrokeRect { rect, .. } => {
                            !button.contains(rect.center())
                        }
                        _ => true,
                    });
                    calls.cloned().collect::<Vec<_>>()
                };
                assert_eq!(rest(&app), rest(&other), "{what}");
                if device.info.kind != DeviceKind::Keyboard {
                    assert_eq!(cut_texts(&app), Vec::<String>::new(), "{what}");
                }
            }
        }
    }
}

#[test]
fn undo_has_a_place_only_where_a_setting_can_be_taken_back() {
    let name_ends = |device: &DeviceView| {
        let app = app_in(WINDOW_MIN_SIZE, device, false);
        head_element(&app).children()[0].rect().right()
    };
    let with_settings = name_ends(&mouse());
    let mut plain = mouse();
    plain.supported = vec![SettingKind::PollingRate];

    assert_eq!(name_ends(&plain) - with_settings, SIDE + GAP);
}

#[test]
fn undo_and_undo_of_colors_never_show_together() {
    let mut app = app_in(LARGEST_WINDOW, &keyboard_with_profiles(), true);
    click_color(&mut app, RED);
    let of_colors = Msg::Drawing(DrawingMsg::UndoColor);
    assert!(app.can_send(&of_colors) && !app.can_send(&undo_msg(&app)));
    assert_eq!(undo_signs(&app).len(), 1);

    app.click(app.strings().device);
    change(&mut app, Setting::Sleep(SleepTime::NEVER));
    assert!(!app.can_send(&of_colors) && app.can_send(&undo_msg(&app)));
    assert_eq!(undo_signs(&app).len(), 1);

    app.click(app.strings().lighting);
    assert!(app.can_send(&of_colors) && !app.can_send(&undo_msg(&app)));
    assert_eq!(undo_signs(&app).len(), 1);
}

#[test]
fn click_on_undo_sends_the_old_value_once() {
    let mut app = app_with_mouse();
    let low = Setting::LiftOff(LiftOff::Low);
    let back = [Effect::ApplySetting(mouse().key, low)];
    change(&mut app, Setting::LiftOff(LiftOff::High));
    let at = sender(&app, &undo_msg(&app)).center();

    app.event(InputEvent::PointerMoved(at));
    app.program.open_hint(&mut app.canvas);
    let hint = app.program.root().open_popup().expect("a hint");
    assert!(hint.rect().right() <= app.program.root().rect().right());
    let mut canvas = RecordingCanvas::new();
    hint.paint(&mut canvas, app.program.theme(), &Interaction::default());
    let strings = app.strings();
    let text = (strings.back_to)(strings.setting_lift_off, strings.lift_off_low);
    assert_eq!(canvas.texts(), [text]);

    app.click_at(at);
    app.click_at(at);
    assert_eq!(app.effects(), back);
    take(&mut app, low);
    app.click_at(at);
    assert_eq!(app.effects(), []);

    // A held key takes back one change too.
    change(&mut app, Setting::LiftOff(LiftOff::High));
    app.focus(|msg| matches!(msg, Msg::UndoSetting(_)));
    app.key(Key::Space);
    for _ in 0..3 {
        app.event(InputEvent::KeyRepeat(Key::Space));
    }
    assert_eq!(app.effects(), back);
}

#[test]
fn undo_with_a_key_leaves_the_focus_on_the_next_control_of_the_head() {
    let keyboard = keyboard_with_profiles();
    let mut app = app_in(WINDOW_SIZE, &keyboard, true);
    let setting = Setting::Sleep(SleepTime::NEVER);
    change(&mut app, setting);

    undo_with_a_key(&mut app, Setting::Sleep(SleepTime::DEFAULT));
}

#[test]
fn undo_on_the_desk_does_not_leave_the_focus_to_the_bar() {
    let mut app = app_with_mouse();
    app.worker(Msg::ShowPage(Page::Home));
    let low = Setting::LiftOff(LiftOff::Low);
    change(&mut app, Setting::LiftOff(LiftOff::High));

    undo_with_a_key(&mut app, low);
}

/// Clicks "Undo" with a held key. The focus goes to the control after it in the order of Tab
/// and stays there.
#[track_caller]
fn undo_with_a_key(app: &mut TestApp, old: Setting) {
    let key = app.model().device_views[0].key;
    let undo = undo_msg(app);
    app.focus(|msg| *msg == undo);
    app.key(Key::Tab);
    let next = focused(app);
    app.key(Key::BackTab);

    app.key(Key::Activate);
    assert_eq!(app.effects(), [Effect::ApplySetting(key, old)]);
    take(app, old);
    app.event(InputEvent::KeyRepeat(Key::Activate));

    assert_eq!(app.effects(), []);
    assert_eq!(focused(app), next);
    assert!(next.is_some());
}

/// Returns the name of what has the keyboard focus.
fn focused(app: &TestApp) -> Option<String> {
    let page = app.program.describe();
    let focus = page.focus?;
    let node = page.nodes.into_iter().find(|node| node.id == focus)?;
    Some(node.telling.name)
}
