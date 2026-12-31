//! User flows through whole pages: the real view, update and input handling,
//! driven by mouse and keyboard events as the window sends them. Each test
//! checks what the user sees and the work the app asks for (`Effect`).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use mygearpanel_app::app::{
    self, Effect, HelpTopic, Model, Msg, Page, UpdateState, WINDOW_MIN_SIZE, WINDOW_SIZE,
};
use mygearpanel_app::battery_chart::BatteryRange;
use mygearpanel_app::charged::ChargeNotice;
use mygearpanel_app::color_card::{ColorPlace, Picked};
use mygearpanel_app::control::{ControlChange, WheelAction};
use mygearpanel_app::data_file::FileProblem;
use mygearpanel_app::devices::{
    DeviceFailure, DeviceView, FailedAction, FailureReason, SaveFailure, VendorApp,
};
use mygearpanel_app::effects::{EdgeLight, EffectKind, LightEffect, LightsPicture};
use mygearpanel_app::indicators::{Indicator, IndicatorStates};
use mygearpanel_app::key_actions::KeyAction;
use mygearpanel_app::key_editor::{ActionKind, KeysMsg};
use mygearpanel_app::keyboard_page::LightsView;
use mygearpanel_app::links::Link;
use mygearpanel_app::macros::{Macro, Pauses};
use mygearpanel_app::oled::{OLED_BITMAP_LEN, OledInterval, OledMetric, OledPicture};
use mygearpanel_app::preferences::Preferences;
use mygearpanel_app::profiles::{MAX_PROFILES, ProfileMsg};
use mygearpanel_app::sample::{BarSample, SampleState, devices_in, steps_in};
use mygearpanel_app::selection::Selection;
use mygearpanel_app::settings_store::DeviceKey;
use mygearpanel_app::updates::UpdateStatus;
use mygearpanel_core::{
    Brightness, ControlCapabilities, Direction, Dpi, HeadsetSetting, KeyboardLayout, Level,
    LiftOff, LightFrame, LightSpeed, Lighting, PartId, PollingRate, RgbColor, Setting, SettingKind,
    Shortcut, SleepTime, StoredColor, StoredEffect, StoredLight,
};
use mygearpanel_devices::ONIONITE_LIGHT;
use mygearpanel_i18n::{Language, Strings};
use mygearpanel_ui::canvas::{DrawCall, Fill};
use mygearpanel_ui::element::{Adjust, Interaction, WidgetId};
use mygearpanel_ui::shell::SessionState;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::{
    Color, Element, InputEvent, Key, Pick, Point, Program, RecordingCanvas, Rect, Size,
    TextMeasure, Theme,
};

use crate::sizes::{LARGE_WINDOW, LARGEST_WINDOW, WINDOWS, room_in};
use crate::states::{
    apex_pro, apex_pro_controlled, keyboard_never_read, keyboard_that_sleeps, keyboard_with_light,
    many_mice, mouse, pick_key, sleep_after, steelseries_keyboard,
};

mod backup;
mod battery;
mod blend;
mod colors;
mod debounce;
mod effects_box;
mod firmware;
mod head;
mod held_keys;
mod key_recording;
mod macro_correction;
mod macro_playback;
mod macro_replay;
mod mouse_buttons;
mod programmed_keys;
mod snap_tap;
mod stored_keys;
mod stored_macros;

/// A keyboard on which a program can run nothing but the lights.
const LIGHTS_ALONE: ControlCapabilities = ControlCapabilities {
    typing: false,
    keys: false,
    shortcut_lock: false,
};

/// A keyboard that hands over everything, as the K100 RGB.
const EVERYTHING: ControlCapabilities = ControlCapabilities {
    typing: true,
    keys: true,
    shortcut_lock: true,
};

/// The app in a window: send it events, read what it paints and asks for.
struct TestApp {
    program: Program<Model, Msg>,
    effects: Rc<RefCell<Vec<Effect>>>,
    canvas: RecordingCanvas,
}

impl TestApp {
    /// Starts the app in English on the main page, with `devices` reported.
    fn new(devices: Vec<DeviceView>) -> Self {
        let effects = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&effects);
        let update = move |model: &mut Model, msg| sink.borrow_mut().push(app::update(model, msg));
        let model = Model::new(
            Page::Main,
            Language::English,
            Vec::new(),
            Preferences::default(),
        );
        let mut canvas = RecordingCanvas::new();
        let mut program = Program::new(model, update, app::view, Theme::dark());
        program.resize(WINDOW_SIZE, &mut canvas);
        program.dispatch(Msg::DevicesChanged(devices), &mut canvas);
        effects.borrow_mut().clear();
        Self {
            program,
            effects,
            canvas,
        }
    }

    fn model(&self) -> &Model {
        self.program.model()
    }

    fn strings(&self) -> &'static Strings {
        self.model().strings()
    }

    /// Returns what the window paints now.
    fn painted(&self) -> RecordingCanvas {
        let mut canvas = RecordingCanvas::new();
        self.program.paint(&mut canvas);
        canvas
    }

    /// Returns every text painted now.
    fn texts(&self) -> Vec<String> {
        let canvas = self.painted();
        canvas.texts().into_iter().map(str::to_owned).collect()
    }

    fn shows(&self, text: &str) -> bool {
        self.texts().iter().any(|shown| shown == text)
    }

    fn event(&mut self, event: InputEvent) {
        self.program.handle(event, &mut self.canvas);
    }

    /// Returns the color right below the last painted `text`.
    fn fill_below(&self, text: &str) -> Color {
        let painted = self.painted();
        let calls = painted.calls();
        let is_text =
            |call: &DrawCall| matches!(call, DrawCall::Text { text: shown, .. } if shown == text);
        let last = calls.iter().rposition(is_text);
        let last = last.unwrap_or_else(|| panic!("\"{text}\" is not shown"));
        let DrawCall::Text { rect: place, .. } = &calls[last] else {
            unreachable!();
        };
        let mut below = calls[..last].iter().rev();
        let fill = below.find_map(|call| match call {
            DrawCall::FillRect {
                rect,
                fill: Fill::Solid(color),
                ..
            } if rect.contains(place.center()) => Some(*color),
            _ => None,
        });
        fill.expect("a card at least")
    }

    /// Returns the elements under the centre of a painted `text`, each once,
    /// with where to point at it.
    fn clickables(&self, text: &str) -> Vec<(WidgetId, Point)> {
        let root = self.program.root();
        let mut found: Vec<(WidgetId, Point)> = Vec::new();
        for call in self.painted().calls() {
            let DrawCall::Text {
                text: shown, rect, ..
            } = call
            else {
                continue;
            };
            let at = rect.center();
            if shown == text
                && let Some(id) = root.hit_test(at)
                && found.iter().all(|(other, _)| *other != id)
            {
                found.push((id, at));
            }
        }
        found
    }

    /// Tells whether the card of the picked key says that `name` does `work`:
    /// the two texts of its first line.
    fn says(&self, name: &str, work: &str) -> bool {
        let texts = self.texts();
        texts.windows(2).any(|pair| pair == [name, work])
    }

    /// Returns the height of the page beside the bar with the devices.
    fn page_height(&self) -> f32 {
        let regions = self.program.root().regions();
        let page = regions.last().expect("the page scrolls");
        page.children()[0].rect().height
    }

    /// Returns where `glyph` is painted first.
    fn icon(&self, glyph: Glyph) -> Point {
        let painted = self.painted();
        let mut calls = painted.calls().iter();
        calls
            .find_map(|call| match call {
                DrawCall::Icon {
                    glyph: shown, rect, ..
                } => (*shown == glyph).then(|| rect.center()),
                _ => None,
            })
            .expect("the icon is painted")
    }

    fn click_at(&mut self, at: Point) {
        self.event(InputEvent::PointerMoved(at));
        self.event(InputEvent::PointerPressed(at));
        self.event(InputEvent::PointerReleased(at));
    }

    /// Clicks the clickable element that shows `text`; "Settings" is also a
    /// page title, so texts that hit nothing are ignored, but the rest must
    /// all be one element.
    fn click(&mut self, text: &str) {
        let found = self.clickables(text);
        assert_eq!(found.len(), 1, "\"{text}\" hits {found:?}");
        self.click_at(found[0].1);
    }

    /// Turns the wheel over the page until `text` is in view, and [clicks](Self::click) it.
    fn scroll_and_click(&mut self, text: &str) {
        let regions = self.program.root().regions();
        let page = regions.last().expect("the page scrolls");
        let middle = page.scroll_view().expect("it is a region").center();
        self.event(InputEvent::PointerMoved(middle));
        while self.clickables(text).is_empty() {
            let before = self.program.scrolls().to_vec();
            self.event(InputEvent::Wheel { notches: -1.0 });
            let is_at_end = self.program.scrolls() == before;
            assert!(!is_at_end, "\"{text}\" cannot be scrolled into view");
        }
        self.click(text);
    }

    /// Clicks the device at `index` in the bar, which has only a short name there.
    fn click_device(&mut self, index: usize) {
        let list = self.program.root().regions()[0];
        let item = list.children()[index].rect();
        let view = list.scroll_view().expect("the list is a region");
        let at = item.center();
        assert!(
            view.contains(at),
            "device {index} at {item:?} is out of view"
        );
        self.click_at(at);
    }

    /// Returns the sliders that can be used now, from top to bottom. The strip of a
    /// color stands upright and is none of them.
    fn sliders(&self) -> Vec<WidgetId> {
        let root = self.program.root();
        let theme = self.program.theme();
        root.clickable_ids()
            .into_iter()
            .filter(|&id| root.track_fraction(id, Point::default(), theme).is_some())
            .filter(|&id| {
                let rect = root.find(id).expect("the slider is in the tree").rect();
                rect.width > rect.height
            })
            .collect()
    }

    /// Returns where `fraction` of the track of slider `index` is.
    fn slider_point(&self, index: usize, fraction: f32) -> Point {
        let root = self.program.root();
        let theme = self.program.theme();
        let id = self.sliders()[index];
        let rect = root.find(id).expect("the slider is in the tree").rect();
        let (mut low, mut high) = (rect.x, rect.right());
        for _ in 0..40 {
            let middle = low.midpoint(high);
            let point = Point::new(middle, rect.center().y);
            let at = root.track_fraction(id, point, theme).unwrap_or_default();
            if at < fraction {
                low = middle;
            } else {
                high = middle;
            }
        }
        Point::new(high, rect.center().y)
    }

    fn press_slider(&mut self, index: usize, fraction: f32) {
        let at = self.slider_point(index, fraction);
        self.event(InputEvent::PointerMoved(at));
        self.event(InputEvent::PointerPressed(at));
    }

    fn move_slider(&mut self, index: usize, fraction: f32) {
        let at = self.slider_point(index, fraction);
        self.event(InputEvent::PointerMoved(at));
    }

    fn release_slider(&mut self, index: usize, fraction: f32) {
        let at = self.slider_point(index, fraction);
        self.event(InputEvent::PointerReleased(at));
    }

    /// Clicks the number field `index`, so digits can be typed into it.
    fn click_field(&mut self, index: usize) {
        let root = self.program.root();
        let id = root
            .clickable_ids()
            .into_iter()
            .filter(|&id| root.is_editable(id))
            .nth(index)
            .expect("the number field is there");
        let at = root
            .find(id)
            .expect("the field is in the tree")
            .rect()
            .center();
        self.click_at(at);
    }

    /// Returns whether an element sends `msg` when it is clicked.
    fn can_send(&self, msg: &Msg) -> bool {
        let root = self.program.root();
        let mut ids = root.clickable_ids().into_iter();
        ids.any(|id| root.message(id) == Some(msg))
    }

    /// Presses Tab until the element that sends a message `matches` has the
    /// keyboard focus.
    fn focus(&mut self, matches: impl Fn(&Msg) -> bool) {
        let root = self.program.root();
        let target = root
            .clickable_ids()
            .into_iter()
            .find(|&id| root.message(id).is_some_and(&matches))
            .expect("the element is there");
        self.focus_element(target);
    }

    /// Presses Tab until element `target` has the keyboard focus.
    fn focus_element(&mut self, target: WidgetId) {
        for _ in 0..=self.program.root().clickable_ids().len() {
            if self.has_focus(target) {
                return;
            }
            self.key(Key::Tab);
        }
        panic!("Tab never reached the element");
    }

    /// Returns whether the focus ring is drawn around element `id`. A value of joined
    /// choices paints the gap of its ring itself, and has the ring around what it shows of
    /// itself, inside the room of the trough. A link has it around its wider face.
    fn has_focus(&self, id: WidgetId) -> bool {
        let theme = self.program.theme();
        let width = theme.metrics.focus_width;
        // How far the middle of the gap and of the ring behind it lie from what they frame.
        let (near, far) = (width / 2.0, 1.5 * width);
        let Some(rect) = self.program.root().find(id).map(Element::rect) else {
            return false;
        };
        let canvas = self.painted();
        let calls = canvas.calls();
        let is_stroke = |call: &DrawCall| matches!(call, DrawCall::StrokeRect { .. });
        let Some(last) = calls.iter().rposition(is_stroke) else {
            return false;
        };
        let DrawCall::StrokeRect { rect: ring, .. } = calls[last] else {
            return false;
        };
        let gap = match last.checked_sub(1).map(|before| &calls[before]) {
            Some(DrawCall::StrokeRect { rect, stroke, .. })
                if stroke.color == theme.colors.control_pressed =>
            {
                Some(*rect)
            }
            _ => None,
        };
        let Some(gap) = gap else {
            // A link has it around its face under the mouse, which is wider than its text.
            let link = rect.inset(-theme.spacing.xs, 0.0);
            return ring == rect.inset(-far, -far) || ring == link.inset(-far, -far);
        };
        // A value at an end of the trough has its room on that side too.
        let room = theme.metrics.trough_room;
        let faces = [(0.0, 0.0), (room, 0.0), (0.0, room), (room, room)];
        faces.into_iter().any(|(left, right)| {
            let (width, height) = (rect.width - left - right, rect.height - 2.0 * room);
            let face = Rect::new(rect.x + left, rect.y + room, width, height);
            gap == face.inset(-near, -near) && ring == face.inset(-far, -far)
        })
    }

    fn key(&mut self, key: Key) {
        self.event(InputEvent::Key(key));
    }

    fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            self.event(InputEvent::Text(character));
        }
    }

    /// Delivers a message of the device worker (or another thread).
    fn worker(&mut self, msg: Msg) {
        self.program.dispatch(msg, &mut self.canvas);
    }

    /// Takes the work asked for since the last call.
    fn effects(&mut self) -> Vec<Effect> {
        let taken = std::mem::take(&mut *self.effects.borrow_mut());
        taken
            .into_iter()
            .filter(|effect| *effect != Effect::None)
            .collect()
    }
}

fn app_with_mouse() -> TestApp {
    TestApp::new(vec![mouse()])
}

/// Returns the failure of a mouse that did not answer to a new polling rate.
fn timed_out() -> DeviceFailure {
    DeviceFailure {
        device: mouse().key,
        action: FailedAction::Apply,
        setting: Some(SettingKind::PollingRate),
        reason: FailureReason::TimedOut,
    }
}

fn go_to_settings(app: &mut TestApp) {
    let settings = app.strings().settings;
    let mut before = app.effects();
    app.click(settings);
    assert_eq!(app.model().page, Page::Settings);
    assert_eq!(app.effects(), vec![Effect::ReadStartBlock]);
    app.effects.borrow_mut().append(&mut before);
}

#[test]
fn picking_another_device_shows_its_page() {
    let mut app = TestApp::new(devices_in(SampleState::Several));
    let strings = app.strings();
    assert!(app.shows(strings.exact_value));

    app.click_device(2);

    assert_eq!(app.model().selected_device, 2);
    assert!(app.shows("Virtuoso"), "the title of the page");
    assert!(!app.shows(strings.exact_value));
    assert!(app.shows(strings.show_on_taskbar));
    assert_eq!(app.effects(), Vec::new());
}

/// Returns the texts of the device at `index` in the bar.
fn bar_texts(app: &TestApp, index: usize) -> Vec<String> {
    let item = app.program.root().regions()[0].children()[index].rect();
    let painted = app.painted();
    let calls = painted.calls().iter();
    let texts = calls.filter_map(|call| match call {
        DrawCall::Text { text, rect, .. } if item.contains(rect.center()) => Some(text.clone()),
        _ => None,
    });
    texts.collect()
}

/// Returns the lines of the hint of the device at `index` in the bar, which lies beside it.
fn hint_lines(app: &mut TestApp, index: usize) -> Vec<String> {
    let item = app.program.root().regions()[0].children()[index].rect();
    app.event(InputEvent::PointerMoved(item.center()));
    app.program.open_hint(&mut app.canvas);
    let hint = app.program.root().open_popup().expect("a hint");
    let bar = app.program.theme().metrics.sidebar_width;
    assert!(hint.rect().x >= bar, "{:?} covers the bar", hint.rect());
    let mut canvas = RecordingCanvas::new();
    hint.paint(&mut canvas, app.program.theme(), &Interaction::default());
    canvas.texts().into_iter().map(str::to_owned).collect()
}

#[test]
fn bar_shows_the_kind_when_there_is_no_short_name() {
    let mut devices = devices_in(SampleState::Several);
    let strings = Language::English.strings();
    let names = ["Superlight 2", "K100", strings.headset];
    let app = TestApp::new(devices.clone());
    // The model of the headset has none.
    for (index, name) in names.into_iter().enumerate() {
        assert_eq!(bar_texts(&app, index)[0], name);
    }

    for device in &mut devices {
        device.short_name = None;
    }
    let app = TestApp::new(devices);
    let kinds = [strings.mouse, strings.keyboard, strings.headset];
    for (index, kind) in kinds.into_iter().enumerate() {
        assert_eq!(bar_texts(&app, index)[0], kind);
    }
}

#[test]
fn hint_of_a_device_in_the_bar_has_its_whole_name_and_its_state_in_full_words() {
    let mut devices = devices_in(SampleState::Bar(BarSample::AllStates));
    devices[3].restarts = false;
    let mut app = TestApp::new(devices);
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    for step in steps_in(SampleState::Bar(BarSample::AllStates)) {
        app.worker(step);
    }
    let failure = "Could not change the polling rate. The device did not answer in time.";
    let expected: [(usize, &[&str]); 5] = [
        (
            0,
            &["PRO X SUPERLIGHT 2 (1)", "Wireless receiver · 85%", failure],
        ),
        (1, &["K100 RGB", "In use by another program"]),
        (
            2,
            &[
                "Stealth Pro II",
                "Wireless receiver · 15%",
                "Could not change the settings. The device did not answer in time.",
                "Low battery",
                "Microphone muted",
            ],
        ),
        // The last level is there too while it is away.
        (3, &["ALU104 Onionite (1)", "Not connected · last 36%"]),
        (8, &["Virtuoso", "Wireless receiver", "Microphone muted"]),
    ];

    for (index, lines) in expected {
        assert_eq!(hint_lines(&mut app, index), lines, "{index}");
    }
}

#[test]
fn devices_with_the_same_short_name_have_a_number_in_the_bar_the_hint_and_the_title() {
    let mut second = mouse();
    second.info.product_id += 1;
    second.key = DeviceKey::new(second.info.vendor_id, second.info.product_id);
    second.info.name = "PRO X SUPERLIGHT 2 DEX".to_owned();
    let keyboard = steelseries_keyboard();
    let keyboard_name = keyboard.info.name.clone();
    let mut app = TestApp::new(vec![mouse(), keyboard, second.clone()]);

    assert_eq!(bar_texts(&app, 0), ["Superlight 2", "(1)", "85%"]);
    assert_eq!(bar_texts(&app, 1)[0], "Apex Pro");
    assert_eq!(bar_texts(&app, 2), ["Superlight 2", "(2)", "85%"]);
    let titles = [
        "PRO X SUPERLIGHT 2 (1)",
        &*keyboard_name,
        "PRO X SUPERLIGHT 2 DEX (2)",
    ];
    for (index, title) in titles.into_iter().enumerate() {
        assert_eq!(hint_lines(&mut app, index)[0], title);
        app.click_device(index);
        assert!(app.shows(title), "{title} is the title of the page");
    }

    // The message about the second one keeps the number when it leaves, the first one needs
    // none any more.
    app.worker(Msg::ApplyFailed(DeviceFailure {
        device: second.key,
        ..timed_out()
    }));
    let tells = |app: &TestApp| {
        let texts = app.texts();
        texts
            .iter()
            .any(|text| text.starts_with("PRO X SUPERLIGHT 2 DEX (2): "))
    };
    assert!(tells(&app));
    app.worker(Msg::DevicesChanged(vec![mouse()]));
    assert!(tells(&app));
    assert_eq!(bar_texts(&app, 0), ["Superlight 2", "85%"]);
    assert!(app.shows("PRO X SUPERLIGHT 2"));
}

#[test]
fn failure_shows_in_the_bar_from_every_page_until_it_is_dismissed() {
    let mut app = TestApp::new(devices_in(SampleState::Several));
    let error = app.strings().bar_error;
    app.worker(Msg::ApplyFailed(timed_out()));

    app.click_device(2);
    assert_eq!(bar_texts(&app, 0)[1], error);
    go_to_settings(&mut app);
    assert_eq!(bar_texts(&app, 0)[1], error);
    assert!(!app.shows(app.strings().dismiss), "another device");
    app.click_device(0);
    app.click(app.strings().dismiss);

    assert_eq!(bar_texts(&app, 0)[1], "85%");
}

#[test]
fn settings_and_back_keeps_the_device_and_a_tab_that_is_not_the_first() {
    let mut app = TestApp::new(devices_in(SampleState::Bar(BarSample::Four)));
    let strings = app.strings();
    app.click_device(2);
    app.click(strings.microphone);
    assert!(app.shows(strings.noise_gate));
    let backs: [fn(&mut TestApp); 2] = [|app| app.key(Key::Escape), |app| app.click_device(2)];

    for back in backs {
        go_to_settings(&mut app);
        assert!(!app.shows(strings.noise_gate));
        back(&mut app);

        assert_eq!(app.model().page, Page::Main);
        assert_eq!(app.model().selected_device, 2);
        assert!(app.shows(strings.noise_gate), "the open tab");
    }
}

#[test]
fn settings_and_back_by_click_and_by_escape() {
    let mut app = app_with_mouse();
    let strings = app.strings();

    go_to_settings(&mut app);
    assert!(app.shows(strings.language));
    assert!(!app.shows(strings.exact_value));
    app.click_device(0);
    assert_eq!(app.model().page, Page::Main);
    assert!(app.shows(strings.exact_value));

    go_to_settings(&mut app);
    app.key(Key::Escape);
    assert_eq!(app.model().page, Page::Main);
    assert!(app.shows(strings.exact_value));
    assert_eq!(app.effects(), Vec::new());
}

#[test]
fn settings_and_back_by_keyboard() {
    let mut app = app_with_mouse();
    let strings = app.strings();

    app.focus(|msg| *msg == Msg::ShowPage(Page::Settings));
    app.key(Key::Activate);
    assert_eq!(app.model().page, Page::Settings);
    assert!(app.shows(strings.language));
    app.key(Key::Escape);
    assert_eq!(app.model().page, Page::Main);

    app.focus(|msg| *msg == Msg::ShowPage(Page::Settings));
    app.key(Key::Space);
    assert_eq!(app.model().page, Page::Settings);

    app.focus(|msg| *msg == Msg::SelectDevice(0));
    app.key(Key::Activate);
    assert_eq!(app.model().page, Page::Main);
    assert!(app.shows(strings.exact_value));
    let read_twice = vec![Effect::ReadStartBlock, Effect::ReadStartBlock];
    assert_eq!(app.effects(), read_twice);
}

#[test]
fn dragging_the_dpi_slider_sends_one_setting_on_release() {
    let mut app = app_with_mouse();
    let key = mouse().key;

    app.press_slider(0, 0.3);
    for fraction in [0.5, 0.7, 0.9] {
        app.move_slider(0, fraction);
    }
    assert_eq!(app.effects(), Vec::new());
    app.release_slider(0, 0.9);

    let effects = app.effects();
    let [Effect::ApplySetting(sent, Setting::Dpi(dpi))] = effects.as_slice() else {
        panic!("expected one DPI setting, got {effects:?}");
    };
    assert_eq!(*sent, key);
    assert!(dpi.get() > 1600, "{dpi:?}");
    // The page follows the user before the mouse reports back.
    assert!(app.shows(&dpi.get().to_string()));
}

/// Clicks the help button about `topic`.
fn click_help(app: &mut TestApp, topic: HelpTopic) {
    let root = app.program.root();
    let at = root
        .clickable_ids()
        .into_iter()
        .find(|&id| root.message(id) == Some(&Msg::ToggleHelp(topic)))
        .and_then(|id| root.find(id))
        .expect("the help button is there")
        .rect()
        .center();
    app.click_at(at);
}

#[test]
fn another_help_button_replaces_the_open_explanation() {
    let mut app = app_with_mouse();

    click_help(&mut app, HelpTopic::LiftOff);
    click_help(&mut app, HelpTopic::Sensitivity);
    assert_eq!(app.model().open_help, Some(HelpTopic::Sensitivity));

    click_help(&mut app, HelpTopic::Sensitivity);
    assert_eq!(app.model().open_help, None);
}

#[test]
fn slider_dragged_with_an_open_explanation_sends_one_setting() {
    let mut app = app_with_mouse();
    click_help(&mut app, HelpTopic::Sensitivity);
    app.effects();

    app.press_slider(0, 0.3);
    assert_eq!(app.model().open_help, None);
    app.move_slider(0, 0.9);
    app.release_slider(0, 0.9);

    let sent = app.effects();
    let settings = sent
        .iter()
        .filter(|effect| matches!(effect, Effect::ApplySetting(..)));
    assert_eq!(settings.count(), 1, "{sent:?}");
}

#[test]
fn arrow_key_on_the_dpi_slider_sends_the_next_value() {
    let mut app = app_with_mouse();

    app.focus_element(app.sliders()[0]);
    assert_eq!(app.effects(), Vec::new());
    app.key(Key::Right);

    // The mouse has 1600, where the DPI goes in steps of 10.
    let dpi = Dpi::new(1610).unwrap();
    assert_eq!(
        app.effects(),
        vec![Effect::ApplySetting(mouse().key, Setting::Dpi(dpi))]
    );
    assert!(app.shows("1610"));
}

#[test]
fn typing_a_dpi_and_enter_sends_it() {
    let mut app = app_with_mouse();

    app.click_field(0);
    app.type_text("800");
    assert_eq!(app.effects(), Vec::new());
    app.key(Key::Activate);

    let dpi = Dpi::new(800).unwrap();
    assert_eq!(
        app.effects(),
        vec![Effect::ApplySetting(mouse().key, Setting::Dpi(dpi))]
    );
}

#[test]
fn separate_axes_change_one_axis_and_turn_off() {
    let mut app = app_with_mouse();
    let key = mouse().key;
    let strings = app.strings();
    assert_eq!(app.sliders().len(), 1);

    app.click(strings.dpi_separate_xy);
    assert_eq!(app.sliders().len(), 2);
    assert!(app.shows("X") && app.shows("Y"));
    assert_eq!(app.effects(), Vec::new());

    app.press_slider(0, 0.2);
    app.release_slider(0, 0.2);
    let effects = app.effects();
    let [Effect::ApplySetting(sent, Setting::DpiXy { x, y })] = effects.as_slice() else {
        panic!("expected one X and Y setting, got {effects:?}");
    };
    assert_eq!(*sent, key);
    assert_eq!(y.get(), 1600);
    assert_ne!(x.get(), 1600);

    app.click(strings.dpi_separate_xy);
    assert_eq!(app.sliders().len(), 1);
    assert_eq!(
        app.effects(),
        vec![Effect::ApplySetting(key, Setting::Dpi(*x))]
    );
}

#[test]
fn polling_rate_and_lift_off_are_sent() {
    let mut app = app_with_mouse();
    let key = mouse().key;
    let strings = app.strings();

    app.click(strings.device);
    app.click("1000");
    assert_eq!(
        app.effects(),
        vec![Effect::ApplySetting(
            key,
            Setting::PollingRate(PollingRate::Hz1000)
        )]
    );
    app.click(strings.sensor);
    app.click(strings.lift_off_high);
    assert_eq!(
        app.effects(),
        vec![Effect::ApplySetting(key, Setting::LiftOff(LiftOff::High))]
    );
}

#[test]
fn mouse_cards_follow_the_supported_settings() {
    let without = |kind: SettingKind| {
        let mut view = mouse();
        view.supported.retain(|&supported| supported != kind);
        TestApp::new(vec![view])
    };
    let all = app_with_mouse();
    let strings = all.strings();
    assert!(all.shows(strings.lift_off));
    assert!(all.shows(strings.dpi_separate_xy));

    let no_lift_off = without(SettingKind::LiftOff);
    assert!(!no_lift_off.shows(strings.lift_off));
    assert!(no_lift_off.shows(strings.dpi_separate_xy));

    let one_axis = without(SettingKind::DpiXy);
    assert!(one_axis.shows(strings.lift_off));
    assert!(!one_axis.shows(strings.dpi_separate_xy));
}

#[test]
fn mouse_has_its_polling_rate_on_the_tab_device_alone() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    let rate = format!("{} ({})", strings.polling_rate, strings.unit_hz);
    assert!(app.shows(strings.lift_off) && !app.shows(&rate));

    app.click(strings.device);

    assert!(app.shows(&rate) && !app.shows(strings.lift_off));
}

#[test]
fn mouse_that_is_away_says_so_on_the_tab_device() {
    let mut app = TestApp::new(devices_in(SampleState::NotConnected));
    let strings = app.strings();

    app.click(strings.device);

    assert!(app.shows(strings.not_connected_hint));
    let setting = Setting::PollingRate(PollingRate::Hz1000);
    assert!(!app.can_send(&Msg::ApplySetting(mouse().key, setting)));
}

#[test]
fn polling_rate_is_sent_by_keyboard() {
    let mut app = app_with_mouse();
    app.worker(Msg::SelectTab(3));
    app.effects();
    let setting = Setting::PollingRate(PollingRate::Hz1000);

    app.focus(|msg| *msg == Msg::ApplySetting(mouse().key, setting));
    assert_eq!(app.effects(), Vec::new());
    app.key(Key::Space);

    assert_eq!(
        app.effects(),
        vec![Effect::ApplySetting(mouse().key, setting)]
    );
}

#[test]
fn changing_the_language_changes_the_visible_texts() {
    let mut app = app_with_mouse();
    let english = app.strings();
    let polish = Language::Polish.strings();
    go_to_settings(&mut app);
    assert!(app.shows(english.settings));

    app.click(Language::Polish.name());

    assert_eq!(app.model().language, Language::Polish);
    assert!(app.shows(polish.settings));
    assert!(!app.shows(english.settings));
    assert!(!app.shows(english.language));
    assert_eq!(app.effects(), Vec::new());
}

#[test]
fn close_to_tray_and_start_with_windows_are_saved() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    go_to_settings(&mut app);
    assert!(app.model().preferences.close_to_tray);
    assert!(app.model().preferences.start_with_windows);

    app.click(strings.close_to_tray);
    assert!(!app.model().preferences.close_to_tray);
    assert_eq!(app.effects(), vec![Effect::SavePreferences]);
    app.click(strings.close_to_tray);
    assert!(app.model().preferences.close_to_tray);
    assert_eq!(app.effects(), vec![Effect::SavePreferences]);

    app.click(strings.start_with_windows);
    assert!(!app.model().preferences.start_with_windows);
    assert_eq!(app.effects(), vec![Effect::SetStartWithWindows(false)]);
    app.click(strings.start_with_windows);
    assert_eq!(app.effects(), vec![Effect::SetStartWithWindows(true)]);
}

#[test]
fn close_to_tray_is_switched_by_keyboard() {
    let mut app = app_with_mouse();
    go_to_settings(&mut app);

    app.focus(|msg| *msg == Msg::SetCloseToTray(false));
    assert_eq!(app.effects(), Vec::new());
    app.key(Key::Space);
    assert!(!app.model().preferences.close_to_tray);
    assert_eq!(app.effects(), vec![Effect::SavePreferences]);

    // The switch keeps the focus.
    app.key(Key::Activate);
    assert!(app.model().preferences.close_to_tray);
    assert_eq!(app.effects(), vec![Effect::SavePreferences]);
}

#[test]
fn battery_chart_shows_another_time_and_the_level_under_the_mouse() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    for msg in steps_in(SampleState::Connected) {
        app.worker(msg);
    }
    app.click(strings.battery);
    assert!(app.shows(strings.weekdays[2]));
    assert!(!app.shows("29 Dec"));
    assert!(app.shows("A full battery usually lasts 6 days"));

    app.click(strings.last_month);
    assert_eq!(app.model().battery_view.range(), BatteryRange::Month);
    assert_eq!(app.effects(), []);
    assert!(!app.shows(strings.weekdays[2]));

    let readout = |app: &TestApp| {
        let painted = app.painted();
        let texts = painted.texts();
        let day = texts.iter().find(|text| text.starts_with("29 Dec "));
        day.map(|text| (*text).to_owned())
    };
    assert_eq!(readout(&app), None);
    // Above the name of now, a moment before it.
    let painted = app.painted();
    let now = painted.calls().iter().find_map(|call| match call {
        DrawCall::Text { text, rect, .. } if text == strings.now => Some(*rect),
        _ => None,
    });
    let now = now.expect("now has a name");
    let at = Point::new(now.x + now.width / 2.0 - 1.0, now.y - 60.0);
    app.event(InputEvent::PointerMoved(at));
    let text = readout(&app).expect("the time is shown");
    assert!(text.ends_with('%'), "{text}");
}

#[test]
fn taskbar_switch_on_the_device_page_is_saved() {
    let mut app = app_with_mouse();
    let key = mouse().key;
    let strings = app.strings();
    assert!(app.model().preferences.show_on_taskbar(key));
    app.click(strings.battery);
    app.event(InputEvent::Wheel { notches: -100.0 });

    app.click(strings.show_on_taskbar);
    assert!(!app.model().preferences.show_on_taskbar(key));
    assert_eq!(app.effects(), vec![Effect::SavePreferences]);

    app.click(strings.show_on_taskbar);
    assert!(app.model().preferences.show_on_taskbar(key));
    assert_eq!(app.effects(), vec![Effect::SavePreferences]);

    app.click("15");
    assert_eq!(app.model().preferences.low_battery(key), 15);
    assert_eq!(app.effects(), vec![Effect::SavePreferences]);

    app.click(&(strings.charge_notice_at)(80));
    assert_eq!(
        app.model().preferences.charge_notice(key),
        ChargeNotice::At80
    );
    assert_eq!(app.effects(), vec![Effect::SavePreferences]);
    // The two chosen levels stand out: 15 and 80.
    let painted = app.painted();
    let chosen = |text: &str| {
        let mut calls = painted.calls().iter().rev();
        calls.find_map(|call| match call {
            DrawCall::Text {
                text: shown, style, ..
            } if shown == text => Some(*style),
            _ => None,
        })
    };
    let style = chosen("15");
    assert!(style.is_some());
    assert_eq!(chosen(&(strings.charge_notice_at)(80)), style);
    assert_ne!(chosen(&(strings.charge_notice_at)(100)), style);
    assert_ne!(chosen(strings.charge_notice_off), style);
}

#[test]
fn dismissing_a_problem_removes_the_banner() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    let text = format!(
        "{}: {} {}",
        mouse().info.name,
        (strings.failure_apply)(strings.setting_polling_rate),
        strings.reason_timed_out
    );
    assert!(!app.shows(strings.dismiss));

    app.worker(Msg::ApplyFailed(timed_out()));
    assert!(app.shows(&text));
    assert!(app.shows(strings.dismiss));

    app.click(strings.dismiss);

    assert!(!app.shows(&text));
    assert!(!app.shows(strings.dismiss));
    assert_eq!(app.model().failures, []);
    assert_eq!(app.effects(), Vec::new());
}

#[test]
fn messages_never_push_the_tabs_away() {
    for state in [
        SampleState::Connected,
        SampleState::KeyboardLight,
        SampleState::Headset,
    ] {
        let devices = devices_in(state);
        let name = &devices[0].info.name;
        let mut app = TestApp::new(devices.clone());
        app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
        let tab = Msg::SelectTab(0);
        let before = sender(&app, &tab);
        for msg in [
            Msg::ApplyFailed(DeviceFailure {
                device: devices[0].key,
                ..timed_out()
            }),
            Msg::SaveFailed(SaveFailure::NoLocation),
            Msg::FileProblem(FileProblem::Damaged),
            Msg::VendorAppsRunning(vec![VendorApp::LogitechGHub, VendorApp::TurtleBeachSwarm]),
        ] {
            app.worker(msg.clone());
            assert_eq!(sender(&app, &tab), before, "{name}, {msg:?}");
        }
    }
}

#[test]
fn failure_shows_without_devices_too_but_not_in_the_settings() {
    let mut app = app_with_mouse();
    let dismiss = app.strings().dismiss;
    app.worker(Msg::ApplyFailed(timed_out()));
    app.worker(Msg::SaveFailed(SaveFailure::NoLocation));
    app.worker(Msg::ShowPage(Page::Settings));
    assert!(!app.shows(dismiss));

    app.worker(Msg::ShowPage(Page::Main));
    app.worker(Msg::DevicesChanged(Vec::new()));

    // The device left, so each message has its own button above the card.
    assert_eq!(app.clickables(dismiss).len(), 2);
}

#[test]
fn dismissing_a_problem_by_keyboard() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    app.worker(Msg::ApplyFailed(timed_out()));
    assert!(app.shows(strings.dismiss));

    app.focus(|msg| *msg == Msg::DismissFailure(mouse().key));
    app.key(Key::Activate);

    assert!(!app.shows(strings.dismiss));
    assert_eq!(app.model().failures, []);
    assert_eq!(app.effects(), Vec::new());
}

#[test]
fn separate_xy_switch_pressed_twice_by_keyboard_is_off_again() {
    let mut app = app_with_mouse();
    let key = mouse().key;
    app.focus(|msg| *msg == Msg::SetSeparateXy(key, true));

    // The second slider moves the switch down.
    app.key(Key::Space);
    assert!(app.model().separate_xy.contains(&key));

    app.key(Key::Space);
    assert!(!app.model().separate_xy.contains(&key));
    assert_eq!(app.effects(), Vec::new());
}

#[test]
fn focus_stays_on_its_control_when_a_banner_comes_and_goes() {
    let mut app = app_with_mouse();
    let medium = Msg::ApplySetting(mouse().key, Setting::LiftOff(LiftOff::Medium));
    let has_focus = |app: &TestApp| {
        let root = app.program.root();
        root.clickable_ids()
            .into_iter()
            .any(|id| root.message(id) == Some(&medium) && app.has_focus(id))
    };
    app.focus(|msg| *msg == medium);

    app.worker(Msg::ApplyFailed(timed_out()));
    assert!(has_focus(&app));

    app.worker(Msg::DismissFailure(mouse().key));
    assert!(has_focus(&app));
}

#[test]
fn scroll_and_focus_stay_when_the_notice_comes_and_goes() {
    let keyboard = devices_in(SampleState::KeyboardLight);
    let asleep = DeviceView {
        connection: None,
        ..keyboard[0].clone()
    };
    let hint = TestApp::new(Vec::new()).strings().keyboard_asleep;
    let mut app = TestApp::new(keyboard.clone());
    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
    let keys = Msg::SelectTab(1);
    app.focus(|msg| *msg == keys);
    let page = app.program.root().regions()[1];
    let middle = page.scroll_view().expect("it is a region").center();
    app.event(InputEvent::PointerMoved(middle));
    // Only so far that the tab stays in view, with its ring.
    app.event(InputEvent::Wheel { notches: -0.25 });
    let scrolls = app.program.scrolls().to_vec();
    assert!(scrolls[1] > 0.0);

    for (devices, is_away) in [(vec![asleep], true), (keyboard, false)] {
        app.worker(Msg::DevicesChanged(devices));

        assert_eq!(app.shows(hint), is_away);
        assert_eq!(app.program.scrolls(), scrolls);
        let root = app.program.root();
        let mut controls = root.clickable_ids().into_iter();
        assert!(controls.any(|id| root.message(id) == Some(&keys) && app.has_focus(id)));
    }
}

#[test]
fn focus_stays_on_its_dismiss_when_another_banner_comes_or_goes() {
    let devices = devices_in(SampleState::Several);
    let failed = |index: usize| {
        Msg::ApplyFailed(DeviceFailure {
            device: devices[index].key,
            ..timed_out()
        })
    };
    let mut app = TestApp::new(devices.clone());
    app.worker(failed(1));
    app.worker(failed(2));
    // Both left, so their messages stand one above the other.
    app.worker(Msg::DevicesChanged(vec![devices[0].clone()]));
    let dismiss = Msg::DismissFailure(devices[2].key);

    let events = [
        Msg::DismissFailure(devices[1].key),
        Msg::SaveFailed(SaveFailure::NoLocation),
        failed(0),
        Msg::DismissProblem,
    ];
    for event in events {
        assert!(keeps_focus(&mut app, &dismiss, event.clone()), "{event:?}");
    }

    // The same for the message about the app, when one about a file comes above it.
    app.worker(Msg::SaveFailed(SaveFailure::NoLocation));
    let file = Msg::FileProblem(FileProblem::Damaged);
    for event in [file, Msg::DismissFileProblem] {
        let dismiss = Msg::DismissProblem;
        assert!(keeps_focus(&mut app, &dismiss, event.clone()), "{event:?}");
    }
}

#[test]
fn digits_typed_while_a_banner_comes_stay_one_number() {
    let typed = |banner: bool| {
        let mut app = app_with_mouse();
        app.click_field(0);
        app.type_text("12");
        if banner {
            app.worker(Msg::ApplyFailed(timed_out()));
        }
        app.type_text("00");
        app.key(Key::Activate);
        app.effects()
    };

    let undisturbed = typed(false);

    assert_eq!(undisturbed.len(), 1);
    assert_eq!(typed(true), undisturbed);
}

/// Focuses the element that sends `msg`, delivers `event` and returns
/// whether that element still has the focus.
fn keeps_focus(app: &mut TestApp, msg: &Msg, event: Msg) -> bool {
    app.focus(|other| other == msg);
    app.worker(event);
    let root = app.program.root();
    root.clickable_ids()
        .into_iter()
        .any(|id| root.message(id) == Some(msg) && app.has_focus(id))
}

#[test]
fn first_device_leaves_the_focus_on_what_belongs_to_no_device() {
    let found = Msg::DevicesChanged(vec![mouse()]);

    let mut settings = TestApp::new(Vec::new());
    go_to_settings(&mut settings);
    assert!(keeps_focus(
        &mut settings,
        &Msg::SetCloseToTray(false),
        found.clone()
    ));

    let mut banner = TestApp::new(Vec::new());
    banner.worker(Msg::SaveFailed(SaveFailure::NoLocation));
    assert!(keeps_focus(&mut banner, &Msg::DismissProblem, found));
}

#[test]
fn message_about_an_unreadable_file_is_not_replaced_by_a_smaller_one() {
    let mut app = app_with_mouse();
    app.worker(Msg::FileProblem(FileProblem::Unreadable));

    app.worker(Msg::FileProblem(FileProblem::Damaged));

    let shown = app.program.model().file_problem;
    assert_eq!(shown, Some(FileProblem::Unreadable));
}

#[test]
fn message_about_a_damaged_file_goes_only_when_dismissed() {
    let mut app = app_with_mouse();
    app.worker(Msg::FileProblem(FileProblem::Damaged));
    app.worker(Msg::ApplyFailed(timed_out()));

    assert!(keeps_focus(
        &mut app,
        &Msg::DismissFileProblem,
        Msg::DismissFailure(mouse().key)
    ));
    app.key(Key::Activate);

    assert_eq!(app.program.model().file_problem, None);
}

#[test]
fn search_that_finds_nothing_leaves_the_focus_on_the_item_that_leads_to_the_main_page() {
    let mut app = TestApp::new(Vec::new());
    app.worker(Msg::SearchingDevices);
    go_to_settings(&mut app);
    assert!(app.shows(app.strings().searching));

    assert!(keeps_focus(
        &mut app,
        &Msg::ShowPage(Page::Main),
        Msg::DevicesChanged(Vec::new())
    ));
    assert!(app.shows(app.strings().devices));
    app.key(Key::Activate);

    assert_eq!(app.model().page, Page::Main);
}

#[test]
fn language_picked_by_keyboard_keeps_the_focus() {
    let mut app = app_with_mouse();
    go_to_settings(&mut app);
    let polish = Msg::SetLanguage(Language::Polish);
    app.focus(|msg| *msg == polish);

    app.key(Key::Space);

    assert_eq!(app.model().language, Language::Polish);
    let root = app.program.root();
    let picked = root
        .clickable_ids()
        .into_iter()
        .find(|&id| root.message(id) == Some(&polish))
        .expect("the language is there");
    assert!(app.has_focus(picked));
}

#[test]
fn key_press_after_another_device_took_the_page_changes_nothing() {
    let mice = many_mice();
    let mut app = TestApp::new(vec![mice[0].clone()]);
    let key = mice[0].key;
    app.focus(|msg| matches!(msg, Msg::ApplySetting(at, Setting::LiftOff(_)) if *at == key));

    app.worker(Msg::DevicesChanged(vec![mice[1].clone()]));
    app.effects();
    app.key(Key::Space);

    assert_eq!(app.effects(), Vec::new());
}

#[test]
fn device_lost_while_dragging_sends_nothing_and_disables_the_controls() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    let slider = app.slider_point(0, 0.6);
    assert!(!app.shows(strings.not_connected_hint));

    app.press_slider(0, 0.6);
    app.move_slider(0, 0.8);
    app.worker(Msg::DevicesChanged(devices_in(SampleState::NotConnected)));
    app.event(InputEvent::PointerReleased(slider));

    assert_eq!(app.effects(), Vec::new());
    assert!(app.shows(strings.not_connected_hint));
    assert_eq!(app.sliders().len(), 0);
    app.click_at(slider);
    assert_eq!(app.effects(), Vec::new());
}

#[test]
fn selected_device_gone_shows_the_first_one() {
    let mut app = TestApp::new(devices_in(SampleState::Several));
    let strings = app.strings();
    app.click_device(2);
    assert_eq!(app.model().selected_device, 2);

    let mut left = devices_in(SampleState::Several);
    left.truncate(2);
    app.worker(Msg::DevicesChanged(left));

    assert_eq!(app.model().selected_device, 0);
    assert!(!app.shows("Virtuoso"));
    assert!(app.shows(strings.exact_value));
    assert!(app.shows(&mouse().info.name));
    assert_eq!(app.effects(), Vec::new());
}

#[test]
fn supported_devices_button_opens_their_list() {
    let mut app = TestApp::new(Vec::new());
    let strings = app.strings();

    app.click(strings.supported_devices);

    let link = Effect::OpenLink(Link::SupportedDevices);
    assert_eq!(app.effects(), vec![link]);
}

#[test]
fn blocked_start_button_opens_the_windows_settings() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    go_to_settings(&mut app);
    app.effects();
    app.worker(Msg::StartBlocked(true));

    app.click(strings.open_startup_apps);

    let link = Effect::OpenLink(Link::StartupApps);
    assert_eq!(app.effects(), vec![link]);
}

#[test]
fn open_log_folder_button_asks_to_open_it() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    go_to_settings(&mut app);

    app.click(strings.open_log_folder);

    assert_eq!(app.effects(), vec![Effect::OpenLogFolder]);
}

#[test]
fn update_check_shows_progress_then_the_result() {
    let mut app = app_with_mouse();
    let strings = app.strings();
    go_to_settings(&mut app);
    let surface = app.program.theme().colors.surface;
    assert_eq!(app.fill_below(strings.check_for_updates), surface);

    app.click(strings.check_for_updates);

    assert_eq!(app.effects(), vec![Effect::CheckForUpdates]);
    assert_eq!(app.model().update, UpdateState::Checking);
    assert!(app.shows(strings.checking_for_updates));
    assert!(app.shows(strings.asking_github));
    let colors = Theme::dark().colors;
    let face = app.fill_below(strings.checking_for_updates);
    assert_eq!(face, colors.surface, "not the main thing to do here");
    // The button does not react while the check runs.
    assert_eq!(app.clickables(strings.checking_for_updates), Vec::new());

    app.worker(Msg::UpdateChecked(Ok(UpdateStatus::UpToDate)));

    assert!(app.shows(strings.update_up_to_date));
    assert!(app.shows(strings.check_again));
    assert!(!app.shows(strings.checking_for_updates));
    assert_eq!(app.effects(), Vec::new());
}

/// Returns the app on the settings page after a check found version 0.2.0.
fn app_with_available_update() -> TestApp {
    let mut app = app_with_mouse();
    go_to_settings(&mut app);
    app.worker(Msg::UpdateChecked(Ok(UpdateStatus::Available {
        version: "0.2.0".to_owned(),
    })));
    app
}

#[test]
fn available_update_downloads_and_restarts() {
    let mut app = app_with_available_update();
    let strings = app.strings();

    app.click(strings.update_and_restart);

    assert_eq!(app.effects(), vec![Effect::InstallUpdate]);
    assert!(app.shows(&(strings.update_progress)("0.2.0", 0)));
    // The button does not react while the download runs.
    assert!(app.shows(strings.downloading_update));
    assert_eq!(app.clickables(strings.downloading_update), Vec::new());

    app.worker(Msg::UpdateProgress {
        version: "0.2.0".to_owned(),
        percent: 45,
    });

    assert!(app.shows(&(strings.update_progress)("0.2.0", 45)));
    assert_eq!(app.effects(), Vec::new());

    app.worker(Msg::UpdateReady);

    assert_eq!(app.effects(), vec![Effect::Exit]);
}

#[test]
fn failed_download_can_be_tried_again() {
    let mut app = app_with_available_update();
    let strings = app.strings();
    app.click(strings.update_and_restart);
    app.effects();

    app.worker(Msg::UpdateInstallFailed("connection lost".to_owned()));

    assert!(app.shows(&(strings.update_install_failed)("connection lost")));

    app.click(strings.update_try_again);

    assert_eq!(app.effects(), vec![Effect::InstallUpdate]);
    assert!(app.shows(&(strings.update_progress)("0.2.0", 0)));
}

#[test]
fn withdrawn_update_shows_the_check_result() {
    let mut app = app_with_available_update();
    let strings = app.strings();
    app.click(strings.update_and_restart);

    app.worker(Msg::UpdateChecked(Ok(UpdateStatus::UpToDate)));

    assert!(app.shows(strings.update_up_to_date));
    assert!(app.shows(strings.check_again));
    assert!(!app.shows(strings.downloading_update));
}

/// Returns the app in the smallest window, with more mice than its bar
/// has room for.
fn app_with_many_mice() -> TestApp {
    let mut app = TestApp::new(many_mice());
    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
    app
}

/// Tells whether all of the device at `index` is in view in the bar.
fn is_in_the_bar(app: &TestApp, index: usize) -> bool {
    let list = app.program.root().regions()[0];
    let item = list.children()[index].rect();
    let view = list.scroll_view().expect("the list is a region");
    view.intersection(item) == Some(item)
}

#[test]
fn many_devices_leave_settings_in_reach() {
    let mut app = app_with_many_mice();

    go_to_settings(&mut app);

    assert!(app.shows(app.strings().language));
}

#[test]
fn many_devices_wheel_over_the_bar_brings_the_last_one_into_reach() {
    let mut app = app_with_many_mice();
    let last = app.model().devices.len() - 1;
    let content = app.program.root().children()[1].rect();
    assert!(!is_in_the_bar(&app, last));

    app.event(InputEvent::PointerMoved(Point::new(40.0, 300.0)));
    app.event(InputEvent::Wheel { notches: -100.0 });
    app.click_device(last);

    assert_eq!(app.model().selected_device, last);
    assert_eq!(app.program.root().children()[1].rect(), content);
}

#[test]
fn many_devices_keep_the_one_in_view_that_is_chosen_elsewhere() {
    let mut app = app_with_many_mice();
    let last = app.model().devices.len() - 1;

    // From the taskbar.
    for index in [last, 0] {
        let key = app.model().device_views[index].key;
        app.worker(Msg::OpenDevice(key));
        assert_eq!(app.model().selected_device, index);
        assert!(is_in_the_bar(&app, index), "{index}");
    }
}

#[test]
fn many_devices_show_the_chosen_one_when_the_page_opens() {
    let mut app = app_with_many_mice();
    let last = app.model().devices.len() - 1;
    app.worker(Msg::SelectDevice(last));
    app.worker(Msg::ShowPage(Page::Settings));
    app.event(InputEvent::PointerMoved(Point::new(40.0, 300.0)));
    app.event(InputEvent::Wheel { notches: 100.0 });
    assert!(!is_in_the_bar(&app, last));

    app.key(Key::Escape);

    assert!(is_in_the_bar(&app, last));
}

#[test]
fn many_devices_keep_the_chosen_one_in_view_when_the_window_gets_lower() {
    let mut app = TestApp::new(many_mice());
    app.program.resize(LARGEST_WINDOW, &mut app.canvas);
    let last = app.model().devices.len() - 1;
    app.click_device(last);

    app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);

    assert!(is_in_the_bar(&app, last));
}

#[test]
fn many_devices_tab_back_to_the_first_one_shows_the_top_of_the_list() {
    let mut app = app_with_many_mice();
    let last = app.model().devices.len() - 1;
    app.focus(|msg| *msg == Msg::SelectDevice(last));
    assert!(app.program.scrolls()[0] > 0.0);

    for _ in 0..last {
        app.key(Key::BackTab);
    }

    assert_eq!(app.program.scrolls()[0], 0.0);
}

#[test]
fn many_devices_tab_scrolls_the_bar_to_the_focused_one() {
    let mut app = app_with_many_mice();
    let last = app.model().devices.len() - 1;

    app.focus(|msg| *msg == Msg::SelectDevice(last));

    assert!(is_in_the_bar(&app, last));
    app.key(Key::Activate);
    assert_eq!(app.model().selected_device, last);
}

#[test]
fn keyboard_gets_a_color_and_a_wheel_function_once_the_app_controls_it() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    let config = |app: &TestApp| app.model().preferences.control_config(key);

    // The keyboard is in control: there is only the way to change that.
    assert!(!config(&app).enabled);
    app.click(strings.keys);
    assert!(app.shows(strings.keyboard_in_control));
    assert!(!app.shows("Esc"));
    app.effects();

    app.focus(|msg| *msg == Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.key(Key::Activate);
    assert!(config(&app).enabled);
    assert_eq!(app.effects(), [Effect::UpdateControl(key, config(&app))]);

    assert!(!app.shows(strings.wheel_volume), "the wheel is not picked");
    let wheel = app.icon(Glyph::TURN);
    app.click_at(wheel);
    let volume = Msg::ChangeControl(key, ControlChange::Wheel(WheelAction::Volume));
    app.focus(|msg| *msg == volume);
    app.key(Key::Activate);
    assert_eq!(config(&app).wheel, WheelAction::Volume);
    assert_eq!(app.effects(), [Effect::UpdateControl(key, config(&app))]);

    let red = RgbColor::new(255, 0, 0);
    app.click(strings.lighting);
    app.effects();
    app.focus(|msg| is_color(msg, red));
    app.key(Key::Activate);
    assert_eq!(config(&app).color, red);
    assert_eq!(app.effects(), [Effect::UpdateControl(key, config(&app))]);
    // The same color again is nothing to send.
    app.key(Key::Activate);
    assert_eq!(app.effects(), []);
}

/// Returns the names of the lighting effects, the older ones first.
fn effect_names(strings: &Strings) -> [&'static str; 16] {
    [
        strings.effect_static,
        strings.effect_breathing,
        strings.effect_color_cycle,
        strings.effect_wave,
        strings.effect_key_glow,
        strings.effect_ripple,
        strings.effect_rain,
        strings.effect_sweep,
        strings.effect_spiral,
        strings.effect_twinkle,
        strings.effect_fire,
        strings.effect_aurora,
        strings.effect_gradient,
        strings.effect_heat_map,
        strings.effect_sparks,
        strings.effect_music,
    ]
}

#[test]
fn keyboard_effect_and_its_options_are_chosen_and_nothing_moves() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    // So wide that all effects and their options are in view.
    app.program.resize(WINDOWS[2], &mut app.canvas);
    let strings = app.strings();
    let config = |app: &TestApp| app.model().preferences.control_config(key);
    let names = effect_names(strings);
    let glow = LightEffect {
        kind: EffectKind::KeyGlow,
        ..LightEffect::default()
    };
    let glow = Msg::ChangeControl(key, ControlChange::Effect(glow));
    assert!(!app.can_send(&glow), "the keyboard is in control");
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.effects();
    assert!(!app.can_send(&glow), "the colors are shown first");
    app.click(strings.effect);
    app.worker(effects_box::show_all(true));
    assert!(!app.shows(strings.effect_speed), "nothing moves yet");
    let all = Msg::ChangeControl(key, ControlChange::Edge(EdgeLight::LikeKeys));
    // The effects are at the end of the page.
    let scroll = |app: &mut TestApp, notches| {
        app.event(InputEvent::PointerMoved(Point::new(700.0, 400.0)));
        app.event(InputEvent::Wheel { notches });
    };
    scroll(&mut app, -100.0);
    let places = |app: &TestApp| names.map(|name| app.clickables(name)[0].1);
    let before = places(&app);
    let edge = app.clickables(strings.edge_like_keys)[0].1;
    let end = |app: &TestApp| app.page_height();
    let height = end(&app);

    // Which options each effect has: speed, direction and colors.
    for (kind, name, options) in [
        (EffectKind::Breathing, names[1], [true, false, false]),
        (EffectKind::ColorCycle, names[2], [true, false, false]),
        (EffectKind::KeyGlow, names[4], [true, false, false]),
        (EffectKind::Ripple, names[5], [true, false, false]),
        (EffectKind::Rain, names[6], [true, false, false]),
        (EffectKind::Sweep, names[7], [true, false, false]),
        (EffectKind::Spiral, names[8], [true, false, true]),
        (EffectKind::Twinkle, names[9], [true, false, false]),
        (EffectKind::Fire, names[10], [true, false, false]),
        (EffectKind::Aurora, names[11], [true, false, true]),
        (EffectKind::Gradient, names[12], [false, true, false]),
        (EffectKind::HeatMap, names[13], [false, false, false]),
        (EffectKind::Sparks, names[14], [true, false, false]),
        (EffectKind::Music, names[15], [false, false, true]),
        (EffectKind::Wave, names[3], [true, true, true]),
    ] {
        app.click(name);
        assert_eq!(config(&app).effect.kind, kind);
        assert_eq!(app.effects(), [Effect::UpdateControl(key, config(&app))]);
        let usable = [
            strings.speed_fast,
            strings.direction_up,
            strings.wave_two_colors,
        ]
        .map(|option| !app.clickables(option).is_empty());
        assert_eq!(usable, options, "{kind:?}");
        assert!(app.can_send(&all), "{kind:?}");
        assert_eq!(
            app.clickables(strings.edge_like_keys)[0].1,
            edge,
            "{kind:?}"
        );
        assert_eq!(places(&app), before, "{kind:?}");
        assert_eq!(end(&app), height, "{kind:?}");
    }

    app.click(strings.speed_fast);
    app.click(strings.direction_up);
    app.click(strings.wave_two_colors);
    app.click(strings.effect_second_color);
    app.focus(|msg| is_color(msg, RED));
    app.key(Key::Activate);
    app.focus(|msg| *msg == all);
    app.key(Key::Activate);
    let chosen = config(&app);
    let text = chosen.effect.to_string();
    assert_eq!(text, "wave two #9933ff #ff0000 up 3");
    assert_eq!(chosen.edge, EdgeLight::LikeKeys);

    // The drawing still colors keys, and the options outlive another effect.
    scroll(&mut app, 100.0);
    app.click("W");
    app.click(strings.effect);
    app.worker(effects_box::show_all(true));
    scroll(&mut app, -100.0);
    app.click(strings.effect_static);
    assert!(!app.shows(strings.speed_fast), "it has no speed");
    app.click(strings.effect_wave);
    assert_eq!(config(&app).effect.to_string(), text);
    assert_eq!(app.model().selection.parts().len(), 1);

    // The colors need less room than the effects.
    app.worker(Msg::ShowLights(LightsView::Colors));
    assert!(end(&app) < height);
    assert!(!app.shows(strings.effect_wave));
}

#[test]
fn keyboard_drawing_plays_what_moves_only_where_it_is_shown() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.click(strings.effect);
    app.worker(effects_box::show_all(true));
    scroll_to_effects(&mut app);

    app.click(strings.effect_wave);
    assert!(app.program.next_picture().is_some());
    let shown = app.painted().fill_colors();
    app.program.advance(Duration::from_secs(1));
    assert_ne!(app.painted().fill_colors(), shown);
    app.worker(Msg::SelectTab(1));
    assert_eq!(app.program.next_picture(), None, "another tab");
    app.worker(Msg::SelectTab(0));
    app.worker(Msg::ShowLights(LightsView::Effect));
    app.worker(effects_box::show_all(true));
    app.click(strings.effect_static);
    assert_eq!(app.program.next_picture(), None, "nothing moves");

    // A gradient shows, but does not move.
    let shown = app.painted().fill_colors();
    app.click(strings.effect_gradient);
    assert_ne!(app.painted().fill_colors(), shown);
    assert_eq!(app.program.next_picture(), None, "it stands still");
    // A rainbow around still keys does.
    app.click(strings.effect_static);
    assert_eq!(app.program.next_picture(), None);
    app.focus(|msg| *msg == Msg::ChangeControl(key, ControlChange::Edge(EdgeLight::Rainbow)));
    app.key(Key::Activate);
    assert!(app.program.next_picture().is_some());
    let shown = app.painted().fill_colors();
    app.program.advance(Duration::from_secs(1));
    assert_ne!(app.painted().fill_colors(), shown);
    app.focus(|msg| *msg == Msg::ChangeControl(key, ControlChange::Edge(EdgeLight::Own)));
    app.key(Key::Activate);
    // The mouse is on another tile, whose drawing moves.
    let (_, wave) = app.clickables(strings.effect_wave)[0];
    app.event(InputEvent::PointerMoved(wave));
    assert!(app.program.next_picture().is_some());
    app.event(InputEvent::PointerLeft);
    assert_eq!(app.program.next_picture(), None);
    // A heat map says which color is for which keys.
    app.click(strings.effect_heat_map);
    assert!(app.shows(strings.color_of_frequent_keys));
    assert!(app.program.next_picture().is_some());
}

/// Starts the app with a controlled keyboard that shows the effect `kind`, on
/// its page in the window with the keyboard focus.
fn app_with_effect(kind: EffectKind) -> (TestApp, DeviceKey) {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    app.worker(Msg::WindowVisible(true));
    app.worker(Msg::WindowFocused(true));
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.worker(choose_effect(key, kind));
    (app, key)
}

fn choose_effect(key: DeviceKey, kind: EffectKind) -> Msg {
    let effect = LightEffect {
        kind,
        ..LightEffect::default()
    };
    Msg::ChangeControl(key, ControlChange::Effect(effect))
}

/// Returns the lights of the keyboard `device`, all green.
fn green_lights(device: DeviceKey, kind: EffectKind) -> LightsPicture {
    let frame = Box::new(LightFrame::filled(RgbColor::new(0, 255, 0)));
    LightsPicture {
        device,
        kind,
        frame,
    }
}

#[test]
fn keyboard_drawing_shows_the_lights_of_the_keyboard_after_a_press_or_a_sound() {
    for kind in EffectKind::ALL
        .into_iter()
        .filter(|kind| kind.follows_keys() || kind.follows_sound())
    {
        let (mut app, key) = app_with_effect(kind);
        assert!(app.program.next_picture().is_some(), "samples");
        let samples = app.painted().fill_colors();

        let lights = green_lights(key, kind);
        app.worker(Msg::LightsChanged(Some(lights.clone())));

        let pressed = app.painted().fill_colors();
        assert_ne!(pressed, samples);
        assert_eq!(app.model().lights_picture, Some(lights));
        assert_eq!(app.program.next_picture(), None, "the worker has the timer");
        app.program.advance(Duration::from_secs(1));
        assert_eq!(app.painted().fill_colors(), pressed);

        // Another effect starts with its samples.
        app.worker(choose_effect(key, EffectKind::Wave));
        assert_eq!(app.model().lights_picture, None);
        app.worker(choose_effect(key, kind));
        assert!(app.program.next_picture().is_some());
        assert_eq!(app.painted().fill_colors().len(), samples.len());
    }
}

#[test]
fn help_of_an_effect_closes_when_something_else_takes_its_place() {
    let hint = Language::English.strings().effect_music_hint;
    let hint = hint.lines().next().unwrap();
    let topic = HelpTopic::Effect(EffectKind::Music);
    let (mut app, key) = app_with_effect(EffectKind::Music);
    let strings = app.strings();
    app.worker(Msg::ShowLights(LightsView::Effect));
    let height = app.page_height();
    assert!(app.shows(strings.color_of_bar_bottom) && app.shows(strings.color_of_bar_top));

    let closed_by = [
        choose_effect(key, EffectKind::Wave),
        Msg::ShowLights(LightsView::Colors),
        Msg::Profile(key, ProfileMsg::Add),
    ];
    for msg in closed_by {
        app.worker(Msg::ToggleHelp(topic));
        assert!(app.shows(hint), "{msg:?}");
        app.worker(msg.clone());
        assert!(!app.shows(hint), "{msg:?}");
        app.worker(choose_effect(key, EffectKind::Music));
        app.worker(Msg::ShowLights(LightsView::Effect));
        assert!(!app.shows(hint), "{msg:?}");
        assert_eq!(app.page_height(), height);
    }
}

/// Returns the page with the lighting effects of a keyboard, in `language` and a
/// window of `size`.
fn app_with_tiles(language: Language, size: Size) -> (TestApp, DeviceKey) {
    let (mut app, key) = app_with_effect(EffectKind::Wave);
    app.worker(Msg::SetLanguage(language));
    app.program.resize(size, &mut app.canvas);
    app.worker(effects_box::show_all(true));
    app.effects();
    (app, key)
}

/// Returns the element that sends `msg`.
fn sender(app: &TestApp, msg: &Msg) -> Rect {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    let id = ids.find(|&id| root.message(id) == Some(msg));
    let element = id.and_then(|id| root.find(id));
    element.expect("the element is there").rect()
}

/// Turns the wheel over the page until all lighting effects are in view.
fn scroll_to_effects(app: &mut TestApp) {
    let last = Msg::ToggleHelp(HelpTopic::Effect(EffectKind::HeatMap));
    let page = app.program.root().regions().pop().unwrap();
    let page = page.scroll_view().unwrap();
    app.event(InputEvent::PointerMoved(page.center()));
    while sender(app, &last).bottom() + 40.0 > page.bottom() {
        let before = sender(app, &last);
        app.event(InputEvent::Wheel { notches: -1.0 });
        assert_ne!(sender(app, &last), before, "the page ends");
    }
}

/// Lets the mouse rest at `at`.
fn rest_at(app: &mut TestApp, at: Point) {
    app.event(InputEvent::PointerMoved(at));
    if app.program.awaited_hint().is_some() {
        app.program.open_hint(&mut app.canvas);
    }
}

/// Returns the texts of the open explanation.
fn explanation(app: &TestApp) -> Option<String> {
    let popup = app.program.root().open_popup()?;
    let mut canvas = RecordingCanvas::new();
    popup.paint(&mut canvas, app.program.theme(), &Interaction::default());
    Some(canvas.texts().join(" "))
}

#[test]
fn sign_of_an_effect_explains_it_and_does_not_choose_it() {
    let (mut app, key) = app_with_tiles(Language::English, WINDOW_SIZE);
    scroll_to_effects(&mut app);
    let topic = HelpTopic::Effect(EffectKind::Rain);
    let sign = sender(&app, &Msg::ToggleHelp(topic));
    let hint = app.strings().effect_rain_hint;
    assert!(sign.width >= 24.0 && sign.height >= 24.0);

    app.click_at(sign.center());

    assert_eq!(app.model().open_help, Some(topic));
    assert_eq!(explanation(&app).as_deref(), Some(hint));
    assert_eq!(app.effects(), Vec::new(), "still the wave");
    assert_eq!(sender(&app, &Msg::ToggleHelp(topic)), sign, "nothing moves");

    // Another one takes its place.
    let other = HelpTopic::Effect(EffectKind::Fire);
    app.click_at(sender(&app, &Msg::ToggleHelp(other)).center());
    assert_eq!(app.model().open_help, Some(other));

    // Beside the sign, the tile is chosen and nothing opens.
    app.click_at(Point::new(sign.x - 4.0, sign.center().y));
    assert_eq!(app.model().open_help, None);
    assert_eq!(explanation(&app), None);
    let config = app.model().preferences.control_config(key);
    assert_eq!(config.effect.kind, EffectKind::Rain);
}

#[test]
fn mouse_that_rests_on_the_sign_of_an_effect_opens_its_explanation() {
    let (mut app, _) = app_with_tiles(Language::English, WINDOW_SIZE);
    scroll_to_effects(&mut app);
    let topic = |kind| Msg::ToggleHelp(HelpTopic::Effect(kind));
    let glow = sender(&app, &topic(EffectKind::KeyGlow));
    let ripple = sender(&app, &topic(EffectKind::Ripple));
    let strings = app.strings();

    rest_at(&mut app, Point::new(glow.x - 4.0, glow.center().y));
    assert_eq!(explanation(&app), None, "on the tile");

    rest_at(&mut app, glow.center());
    let shown = explanation(&app).expect("on the sign");
    assert!(shown.starts_with(strings.follows_keys_hint));
    assert!(shown.contains(strings.effect_key_glow_hint));
    assert!(shown.ends_with(strings.typed_keys_hint));

    rest_at(&mut app, ripple.center());
    assert!(
        explanation(&app)
            .unwrap()
            .contains(strings.effect_ripple_hint)
    );

    rest_at(
        &mut app,
        Point::new(ripple.center().x, ripple.bottom() + 4.0),
    );
    assert_eq!(explanation(&app), None, "left");

    // A click keeps it.
    rest_at(&mut app, glow.center());
    app.click_at(glow.center());
    app.event(InputEvent::PointerLeft);
    assert!(explanation(&app).is_some());
    app.key(Key::Escape);
    assert_eq!(explanation(&app), None);
    assert_eq!(app.effects(), Vec::new());
}

#[test]
fn explanation_for_the_mouse_moves_with_its_sign_or_closes_when_the_page_scrolls() {
    let (mut app, _) = app_with_tiles(Language::English, WINDOW_MIN_SIZE);
    scroll_to_effects(&mut app);
    let topic = Msg::ToggleHelp(HelpTopic::Effect(EffectKind::Rain));
    let sign = sender(&app, &topic);
    rest_at(&mut app, Point::new(sign.center().x, sign.bottom() - 2.0));
    let popup = |app: &TestApp| app.program.root().open_popup().map(Element::rect);
    let before = popup(&app).expect("the explanation is open");

    // Up a little: the sign goes down and is still under the mouse.
    app.event(InputEvent::Wheel { notches: 0.2 });

    let moved = sender(&app, &topic).y - sign.y;
    assert!(moved > 5.0, "{moved}");
    let after = popup(&app).expect("still on the sign");
    assert!((after.y - before.y - moved).abs() < 0.01, "{after:?}");

    app.event(InputEvent::Wheel { notches: 1.0 });

    assert!(!sender(&app, &topic).contains(Point::new(sign.center().x, sign.bottom() - 2.0)));
    assert_eq!(popup(&app), None);
}

#[test]
fn signs_of_the_effects_work_with_the_keyboard() {
    let (mut app, key) = app_with_tiles(Language::English, WINDOW_SIZE);
    let is_sign = |msg: &Msg| matches!(msg, Msg::ToggleHelp(HelpTopic::Effect(_)));
    let root = app.program.root();
    let ids = root.clickable_ids().into_iter();
    let stops = ids.filter(|&id| root.is_tab_stop(id) && root.message(id).is_some_and(is_sign));
    assert_eq!(stops.count(), 1, "that of the chosen effect");

    let topic = HelpTopic::Effect(EffectKind::Wave);
    app.focus(|msg| *msg == Msg::ToggleHelp(topic));
    app.key(Key::Activate);
    assert_eq!(app.model().open_help, Some(topic));

    let ripple = choose_effect(key, EffectKind::Ripple);
    app.focus(|msg| *msg == ripple);
    app.key(Key::Right);
    app.key(Key::Space);
    let topic = HelpTopic::Effect(EffectKind::Ripple);
    assert_eq!(app.model().open_help, Some(topic));
    app.key(Key::Left);
    assert_eq!(app.model().open_help, None);
    assert_eq!(app.effects(), Vec::new());
    app.key(Key::Activate);
    let config = app.model().preferences.control_config(key);
    assert_eq!(config.effect.kind, EffectKind::Ripple);
}

#[test]
fn every_effect_has_a_whole_name_and_an_explanation_that_fits_the_window() {
    for language in Language::ALL {
        for size in [WINDOW_MIN_SIZE, WINDOW_SIZE] {
            let (mut app, _) = app_with_tiles(language, size);
            scroll_to_effects(&mut app);
            for call in app.painted().calls() {
                if let DrawCall::Text {
                    text,
                    rect,
                    style,
                    trimmed: true,
                } = call
                {
                    let whole = app.canvas.measure_text(text, style, f32::INFINITY);
                    assert!(whole.width <= rect.width, "{text} in {rect:?}");
                }
            }
            let mut seen = Vec::new();
            for kind in EffectKind::ALL {
                let sign = sender(&app, &Msg::ToggleHelp(HelpTopic::Effect(kind)));
                rest_at(&mut app, sign.center());
                let popup = app.program.root().open_popup().unwrap().rect();
                assert!(popup.x >= 0.0 && popup.right() <= size.width, "{kind:?}");
                assert!(popup.y >= 0.0 && popup.bottom() <= size.height, "{kind:?}");
                assert!(popup.intersection(sign).is_none(), "{kind:?}");
                let text = explanation(&app).unwrap();
                assert!(text.len() > 40 && !seen.contains(&text), "{kind:?}: {text}");
                seen.push(text);
            }
        }
    }
}

#[test]
fn keyboard_drawing_drops_the_pressed_keys_at_once() {
    let kind = EffectKind::Ripple;
    let ways = [
        (Msg::WindowFocused(false), true),
        (Msg::SessionChanged(SessionState::Locked), true),
        (Msg::LightsChanged(None), true),
        (Msg::WindowVisible(false), false),
        (Msg::SelectTab(1), false),
        (Msg::ShowPage(Page::Settings), false),
        (Msg::ShowLights(LightsView::Colors), false),
        (Msg::DevicesChanged(Vec::new()), false),
    ];
    for (way, stays_on_page) in ways {
        let (mut app, key) = app_with_effect(kind);
        app.worker(Msg::LightsChanged(Some(green_lights(key, kind))));

        app.worker(way.clone());

        assert_eq!(app.model().lights_picture, None, "{way:?}");
        // The samples come back only on a page that is opened again.
        assert_eq!(
            app.model().pressed_effect.is_some(),
            stays_on_page,
            "{way:?}"
        );
        if stays_on_page {
            assert_eq!(app.program.next_picture(), None, "{way:?}");
        }
    }
}

#[test]
fn keyboard_drawing_takes_no_lights_that_come_too_late() {
    let kind = EffectKind::Ripple;
    let ways = |key| {
        [
            Msg::WindowFocused(false),
            Msg::SessionChanged(SessionState::Locked),
            Msg::WindowVisible(false),
            Msg::SelectTab(1),
            Msg::ShowPage(Page::Settings),
            Msg::ShowLights(LightsView::Colors),
            Msg::ChangeControl(key, ControlChange::Enabled(false)),
            choose_effect(key, EffectKind::KeyGlow),
        ]
    };
    let (_, key) = app_with_effect(kind);
    for way in ways(key) {
        let (mut app, _) = app_with_effect(kind);
        app.worker(way.clone());

        app.worker(Msg::LightsChanged(Some(green_lights(key, kind))));

        assert_eq!(app.model().lights_picture, None, "{way:?}");
        assert_eq!(app.model().pressed_effect, None, "{way:?}");
    }
}

#[test]
fn worker_hears_of_the_effect_only_in_the_window_with_the_keyboard_focus() {
    let (mut app, key) = app_with_effect(EffectKind::Ripple);
    let mut in_view_after = |msg| {
        app.worker(msg);
        app::lights_in_view(app.model())
    };

    for (leave, back) in [
        (Msg::WindowFocused(false), Msg::WindowFocused(true)),
        (
            Msg::SessionChanged(SessionState::Locked),
            Msg::SessionChanged(SessionState::Active),
        ),
        (Msg::WindowVisible(false), Msg::WindowVisible(true)),
        (Msg::SelectTab(1), Msg::SelectTab(0)),
        (Msg::ShowPage(Page::Settings), Msg::ShowPage(Page::Main)),
        (
            Msg::ShowLights(LightsView::Colors),
            Msg::ShowLights(LightsView::Effect),
        ),
        (
            Msg::ShowLights(LightsView::Colors),
            Msg::ShowLights(LightsView::Indicators),
        ),
        (
            Msg::ChangeControl(key, ControlChange::Enabled(false)),
            Msg::ChangeControl(key, ControlChange::Enabled(true)),
        ),
    ] {
        assert_eq!(in_view_after(leave.clone()), None, "{leave:?}");
        assert_eq!(in_view_after(back.clone()), Some(key), "{back:?}");
    }
}

#[test]
fn keyboard_keys_get_colors_by_mouse_and_keyboard() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    let config = |app: &TestApp| app.model().preferences.control_config(key);
    let picked = |app: &TestApp| -> Vec<u8> {
        let parts = app.model().selection.parts();
        parts.iter().map(|part| part.0).collect()
    };
    let red = RgbColor::new(255, 0, 0);
    let (a, s, d, w) = (4, 22, 7, 26);

    // The keyboard is in control: its keys cannot be picked.
    assert_eq!(app.clickables("W"), []);
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.effects();

    // One click, and a frame from A to D.
    app.click("W");
    assert_eq!(picked(&app), [w]);
    let (from, to) = (app.clickables("A")[0].1, app.clickables("D")[0].1);
    app.event(InputEvent::PointerPressed(from));
    app.event(InputEvent::PointerMoved(to));
    assert_eq!(picked(&app), [w], "a frame picks on release");
    app.event(InputEvent::PointerReleased(to));
    assert_eq!(picked(&app), [a, d, s, w]);
    assert!(app.shows(&(strings.parts_selected)(4)));
    assert_eq!(app.effects(), [], "picking sends nothing");

    app.focus(|msg| is_color(msg, red));
    app.key(Key::Activate);
    assert_eq!(config(&app).colors.len(), 4);
    assert_eq!(app.effects(), [Effect::UpdateControl(key, config(&app))]);

    app.click(strings.undo);
    assert!(config(&app).colors.is_empty());
    assert_eq!(app.effects(), [Effect::UpdateControl(key, config(&app))]);
    app.click(strings.deselect);
    assert_eq!(picked(&app), [0; 0]);

    // A frame that ends outside counts up to the edge; one that is
    // cancelled picks nothing.
    let (first, outside) = (app.clickables("G6")[0].1, Point::new(5000.0, 5000.0));
    app.event(InputEvent::PointerPressed(first));
    app.event(InputEvent::PointerReleased(outside));
    assert!(picked(&app).contains(&136) && picked(&app).contains(&181));
    app.click(strings.deselect);
    for cancel in [
        InputEvent::PointerCancelled,
        InputEvent::FocusLost,
        InputEvent::Key(Key::Escape),
    ] {
        let (from, to) = (app.clickables("A")[0].1, app.clickables("D")[0].1);
        app.event(InputEvent::PointerPressed(from));
        app.event(InputEvent::PointerMoved(to));
        app.event(cancel);
        app.event(InputEvent::PointerReleased(to));
        assert_eq!(picked(&app), [0; 0]);
    }

    // The keyboard takes over while a frame is drawn.
    let (from, to) = (app.clickables("A")[0].1, app.clickables("D")[0].1);
    app.event(InputEvent::PointerPressed(from));
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(false)));
    app.event(InputEvent::PointerReleased(to));
    assert_eq!(picked(&app), [0; 0]);
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.effects();

    // The same with the keyboard: right of W is E.
    let map = app.clickables("W")[0].0;
    app.click("W");
    app.focus_element(map);
    app.key(Key::Right);
    app.key(Key::Space);
    assert_eq!(picked(&app), [8, w]);
    app.key(Key::Escape);
    assert_eq!(picked(&app), [0; 0]);
}

#[test]
fn keyboard_key_gets_a_shortcut_by_mouse_and_keyboard() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    let action = |app: &TestApp, part| {
        let config = app.model().preferences.control_config(key);
        config.keys.get(&PartId(part)).map(ToString::to_string)
    };
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.effects();
    app.click(strings.keys);
    // No key is picked: there is nothing to choose for.
    assert!(!app.shows(strings.key_media));
    assert!(app.shows(strings.pick_a_key));

    app.click("Caps");
    app.click(strings.key_or_shortcut);
    assert!(app.shows(strings.choose_key_hint));
    app.click("C");
    assert_eq!(action(&app, 57).as_deref(), Some("key:43"));
    let ctrl_c = Some("key:ctrl+43".parse().unwrap());
    let ctrl_c = Msg::ChangeControl(key, ControlChange::Key(PartId(57), ctrl_c));
    app.focus(|msg| *msg == ctrl_c);
    app.key(Key::Activate);
    assert!(app.says("Caps", "Ctrl + C"));
    assert_eq!(app.effects().len(), 2);

    // Another key for the same shortcut, with the keyboard: right of C is V.
    app.click(strings.choose_key);
    let map = app.clickables("V")[0].0;
    app.focus_element(map);
    app.key(Key::Right);
    app.key(Key::Activate);
    assert_eq!(action(&app, 57).as_deref(), Some("key:ctrl+56"));
    // Escape gives up choosing and keeps the shortcut.
    app.click(strings.choose_key);
    app.focus_element(map);
    app.key(Key::Escape);
    assert!(app.says("Caps", "Ctrl + V"));

    // A key without a code can not be chosen; the page says so and waits.
    app.click(strings.choose_key);
    app.click("Fn");
    assert!(app.shows(strings.key_cannot_be_chosen));
    assert_eq!(action(&app, 57).as_deref(), Some("key:ctrl+56"));

    // Another kind of work ends the choosing; the shortcut stays until one
    // of its options is chosen.
    app.click(strings.key_media);
    assert!(!app.shows(strings.key_cannot_be_chosen));
    assert_eq!(action(&app, 57).as_deref(), Some("key:ctrl+56"));
    assert!(app.says("Caps", "Ctrl + V"));
    app.click(strings.volume_up);
    assert_eq!(action(&app, 57).as_deref(), Some("volume_up"));
    assert!(app.says("Caps", strings.volume_up));
    app.click("V");
    assert_eq!(action(&app, 57).as_deref(), Some("volume_up"));
    app.click("Caps");
    app.click(strings.key_default);
    assert_eq!(action(&app, 57), None);

    app.click("Fn");
    assert!(app.shows(strings.key_is_fixed));
    assert!(!app.shows(strings.key_media));
}

#[test]
fn key_work_is_chosen_once_while_enter_or_space_is_held() {
    let controls: [fn(&KeyAction) -> bool; 3] = [
        |action| *action == KeyAction::Nothing,
        |action| *action == KeyAction::Macro,
        |action| action.to_string() == "key:shift+56",
    ];
    for key in [Key::Activate, Key::Space] {
        for (index, is_wanted) in controls.into_iter().enumerate() {
            let keyboard = devices_in(SampleState::Keyboard).remove(0);
            let device = keyboard.key;
            let mut app = app_in(LARGE_WINDOW, &keyboard, true);
            app.click(app.strings().keys);
            app.click("Caps");
            app.click(app.strings().key_or_shortcut);
            app.click("V");
            app.effects();
            app.focus(|msg| match msg {
                Msg::ChangeControl(_, ControlChange::Key(_, Some(action))) => is_wanted(action),
                _ => false,
            });

            app.key(key);
            for _ in 0..3 {
                app.event(InputEvent::KeyRepeat(key));
            }

            let config = app.model().preferences.control_config(device);
            assert_eq!(
                app.effects(),
                [Effect::UpdateControl(device, config)],
                "{index}"
            );
        }
    }
}

/// Returns the app on the tab "Keys" of the keyboard, where Caps Lock plays a
/// macro that is not recorded yet.
fn app_with_macro() -> (TestApp, DeviceKey) {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.click(app.strings().keys);
    app.click("Caps");
    app.click(app.strings().key_macro);
    app.effects();
    (app, key)
}

#[test]
fn keyboard_macro_is_recorded_and_plays_as_chosen() {
    let (mut app, key) = app_with_macro();
    // The whole card is in view.
    app.program.resize(LARGE_WINDOW, &mut app.canvas);
    let strings = app.strings();
    let caps_lock = PartId(57);
    let text = |app: &TestApp| {
        let config = app.model().preferences.control_config(key);
        config.macros.get(&caps_lock).map(ToString::to_string)
    };
    assert!(app.shows(strings.macro_is_empty));

    app.focus(|msg| *msg == Msg::Keys(KeysMsg::Record));
    app.click(strings.record);
    assert_eq!(app.effects(), [Effect::StartRecording(key, caps_lock)]);
    assert!(app.shows(strings.recording_hint));
    // Nothing else can be chosen meanwhile.
    for name in [strings.key_media, strings.macro_while_held, "V"] {
        assert_eq!(app.clickables(name), [], "{name}");
    }
    app.click(strings.stop_recording);
    assert_eq!(app.effects(), [Effect::StopRecording]);
    // It ends when the worker says so.
    assert!(app.shows(strings.recording_hint));
    let recorded = "once quick a2+0 43+100 43-50 a2-20";
    app.worker(Msg::MacroRecorded(
        key,
        caps_lock,
        recorded.parse().unwrap(),
    ));

    assert!(app.shows("Ctrl · C"));
    let config = app.model().preferences.control_config(key);
    assert_eq!(app.effects(), [Effect::UpdateControl(key, config)]);
    app.click(strings.macro_while_held);
    app.click(strings.macro_pauses_recorded);
    let expected = "while_held recorded a2+0 43+100 43-50 a2-20";
    assert_eq!(text(&app).as_deref(), Some(expected));

    // Other work for the key keeps the recording.
    app.click(strings.wheel_nothing);
    assert!(!app.shows(strings.record));
    assert!(!app.shows(strings.macro_while_held));
    app.click(strings.key_macro);
    assert!(app.shows("Ctrl · C"));
    assert_eq!(text(&app).as_deref(), Some(expected));
}

#[test]
fn keyboard_macro_stays_when_nothing_is_recorded() {
    let (mut app, key) = app_with_macro();
    let strings = app.strings();
    let caps_lock = PartId(57);
    let recorded: Macro = "once quick 43+0 43-50".parse().unwrap();
    app.worker(Msg::MacroRecorded(key, caps_lock, recorded.clone()));
    app.effects();

    app.focus(|msg| *msg == Msg::Keys(KeysMsg::Record));
    app.key(Key::Activate);
    app.worker(Msg::MacroRecorded(key, caps_lock, Macro::default()));

    let config = app.model().preferences.control_config(key);
    assert_eq!(config.macros.get(&caps_lock), Some(&recorded));
    assert!(app.says("Caps", strings.key_macro));
    assert!(app.says(strings.macro_recording, "C"));
    assert_eq!(app.clickables(strings.record).len(), 1);
    assert_eq!(app.effects(), [Effect::StartRecording(key, caps_lock)]);
}

#[test]
fn keyboard_macro_recording_ends_when_the_window_loses_the_focus() {
    let (mut app, key) = app_with_macro();
    let focus_lost = app::shell_state(app.model()).on_focus_lost.unwrap();
    app.worker(focus_lost.clone());
    assert_eq!(app.effects(), [], "only a recording cares");
    app.focus(|msg| *msg == Msg::Keys(KeysMsg::Record));
    app.key(Key::Activate);
    app.effects();

    app.worker(focus_lost.clone());

    assert_eq!(app.effects(), [Effect::StopRecording]);
    app.worker(Msg::MacroRecorded(key, PartId(57), Macro::default()));
    app.worker(focus_lost);
    assert_eq!(app.effects(), []);
}

#[test]
fn keyboard_macro_recording_ends_on_another_tab() {
    let (mut app, _) = app_with_macro();
    let strings = app.strings();
    app.focus(|msg| *msg == Msg::Keys(KeysMsg::Record));
    app.key(Key::Activate);
    app.effects();

    // The same tab again is no way out.
    app.click(strings.keys);
    assert_eq!(app.effects(), []);
    app.click(strings.lighting);

    assert_eq!(app.effects(), [Effect::StopRecording]);
}

/// Returns the app on the page of a keyboard that it controls, with `count`
/// profiles. The first one is in force; the lights of the others have another
/// color.
fn app_with_profiles(count: usize) -> (TestApp, DeviceKey) {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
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

#[test]
fn keyboard_profiles_are_added_chosen_and_deleted() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    let (add, delete) = (strings.add, strings.delete);
    let choose = |index| Msg::Profile(key, ProfileMsg::Choose(index));
    let can_choose = |app: &TestApp, index| {
        let root = app.program.root();
        let mut ids = root.clickable_ids().into_iter();
        ids.any(|id| root.message(id) == Some(&choose(index)))
    };
    // The keyboard is in control: there is nothing to choose.
    for name in [strings.profile, "1", add, delete] {
        assert!(!app.shows(name), "{name}");
    }
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    assert!(!app.shows(delete), "the only one stays");
    app.effects();

    app.click(add);
    assert_eq!(app.effects(), [switched(&app, key)]);
    let color = ControlChange::Color(RgbColor::new(255, 0, 0));
    app.worker(Msg::ChangeControl(key, color));
    app.effects();
    assert_eq!(profiles_of(&app, key), (vec![0, 255], 1));
    app.focus(|msg| *msg == choose(0));
    app.key(Key::Activate);
    assert_eq!(profiles_of(&app, key).1, 0);
    assert_eq!(app.effects(), [switched(&app, key)]);
    app.key(Key::Activate);
    assert_eq!(app.effects(), [], "it is in force already");

    for _ in 2..MAX_PROFILES {
        app.click(add);
    }
    assert_eq!(profiles_of(&app, key), (vec![0, 255, 0, 0, 0], 4));
    assert!(!app.shows(add));

    app.focus(|msg| *msg == choose(1));
    app.key(Key::Activate);
    app.effects();
    app.click(delete);
    assert!(app.shows("Delete profile 2?"));
    assert_eq!(app.effects(), []);
    app.click(strings.cancel);
    assert_eq!(profiles_of(&app, key).0.len(), 5);
    app.click(delete);
    app.click(delete);

    assert_eq!(profiles_of(&app, key), (vec![0, 0, 0, 0], 1));
    assert_eq!(app.effects(), [switched(&app, key)]);
    assert!(can_choose(&app, 3) && !can_choose(&app, 4));

    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(false)));
    assert!(!can_choose(&app, 0));
    for name in [add, delete] {
        assert!(!app.shows(name), "{name}");
    }
}

#[test]
fn keyboard_profile_buttons_that_go_away_pass_nothing_on() {
    // With a held Enter: when "Add" goes, nothing else gets it.
    let (mut app, key) = app_with_profiles(MAX_PROFILES - 1);
    app.focus(|msg| *msg == Msg::Profile(key, ProfileMsg::Add));
    app.key(Key::Activate);
    app.effects();
    app.key(Key::Activate);
    assert_eq!(app.effects(), []);
    assert_eq!(profiles_of(&app, key).0.len(), MAX_PROFILES);
    assert_eq!(app.model().asks_delete_profile, None);

    // "Delete" goes with the last but one profile.
    let (mut app, key) = app_with_profiles(2);
    app.click(app.strings().delete);
    app.focus(|msg| *msg == Msg::Profile(key, ProfileMsg::Delete));
    app.key(Key::Activate);
    app.effects();
    assert!(!app.shows(app.strings().delete));
    app.key(Key::Activate);
    assert_eq!(app.effects(), []);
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
/// the button that sends `msg`.
fn points_on(app: &TestApp, msg: &Msg) -> [Point; 3] {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    let id = ids.find(|&id| root.message(id) == Some(msg));
    let rect = root.find(id.expect("the button is there")).unwrap().rect();
    let y = rect.center().y;
    [rect.x + 1.0, rect.center().x, rect.right() - 1.0].map(|x| Point::new(x, y))
}

#[test]
fn keyboard_profile_question_is_not_answered_by_more_clicks_at_its_button() {
    for_all_profile_rows(2, |app, key, case| {
        let count = profiles_of(app, key).0.len();
        let ask = Msg::Profile(key, ProfileMsg::AskDelete(true));
        for at in points_on(app, &ask) {
            for click in 1..=3 {
                app.click_at(at);
                assert_eq!(profiles_of(app, key).0.len(), count, "{case}, {at:?}");
                let asks = app.model().asks_delete_profile;
                assert_eq!(asks, Some(key), "{case}, {at:?}, click {click}");
            }
            app.click(app.strings().cancel);
        }
    });
}

#[test]
fn keyboard_profile_answers_do_not_ask_or_delete_again() {
    for_all_profile_rows(2, |app, key, case| {
        let count = profiles_of(app, key).0.len();
        let ask = Msg::Profile(key, ProfileMsg::AskDelete(true));
        let answers = [(ProfileMsg::AskDelete(false), 0), (ProfileMsg::Delete, 1)];
        for (answer, deleted) in answers {
            for index in 0..3 {
                while profiles_of(app, key).0.len() < count {
                    app.worker(Msg::Profile(key, ProfileMsg::Add));
                }
                app.worker(ask.clone());
                let at = points_on(app, &Msg::Profile(key, answer))[index];
                for _ in 0..3 {
                    app.click_at(at);
                    let left = profiles_of(app, key).0.len();
                    assert_eq!(left, count - deleted, "{case}, {answer:?}, {at:?}");
                    assert_eq!(app.model().asks_delete_profile, None, "{case}");
                }
            }
        }
    });
}

#[test]
fn keyboard_profiles_added_by_clicks_at_one_place_end_without_a_question() {
    for_all_profile_rows(1, |app, key, case| {
        if profiles_of(app, key).0.len() == MAX_PROFILES {
            return;
        }
        let add = Msg::Profile(key, ProfileMsg::Add);
        for at in points_on(app, &add) {
            for _ in 0..MAX_PROFILES + 2 {
                app.click_at(at);
                assert_eq!(app.model().asks_delete_profile, None, "{case}, {at:?}");
            }
            assert_eq!(profiles_of(app, key).0.len(), MAX_PROFILES, "{case}");
            app.worker(Msg::Profile(key, ProfileMsg::Delete));
        }
    });
}

#[test]
fn keyboard_profile_question_moves_nothing_and_a_held_enter_does_not_answer() {
    let (mut app, key) = app_with_profiles(2);
    // Every text below the profiles, and its place.
    let below = |app: &TestApp| {
        let painted = app.painted();
        let texts = painted.calls().iter().filter_map(|call| match call {
            DrawCall::Text { text, rect, .. } => Some((text.clone(), *rect)),
            _ => None,
        });
        let all: Vec<_> = texts.collect();
        let tab = all
            .iter()
            .position(|(text, _)| text == app.strings().lighting);
        all[tab.unwrap()..].to_vec()
    };
    let before = below(&app);

    app.focus(|msg| *msg == Msg::Profile(key, ProfileMsg::AskDelete(true)));
    app.key(Key::Activate);
    assert!(app.shows("Delete profile 1?"));
    assert_eq!(below(&app), before);
    app.key(Key::Activate);

    assert!(app.shows("Delete profile 1?"));
    assert_eq!(profiles_of(&app, key).0.len(), 2);
    app.focus(|msg| *msg == Msg::Profile(key, ProfileMsg::Delete));
    app.key(Key::Activate);
    assert_eq!(profiles_of(&app, key), (vec![1], 0));
}

#[test]
fn keyboard_profile_question_goes_with_what_it_was_about() {
    let gone = || devices_in(SampleState::Several);
    let mut unplugged = devices_in(SampleState::Keyboard);
    unplugged[0].connection = None;
    let key = unplugged[0].key;
    let ways = [
        vec![Msg::SelectTab(1)],
        vec![Msg::ShowPage(Page::Settings), Msg::ShowPage(Page::Main)],
        vec![Msg::WindowVisible(false), Msg::WindowVisible(true)],
        vec![Msg::Profile(key, ProfileMsg::Next)],
        vec![Msg::Profile(key, ProfileMsg::Choose(1))],
        vec![
            Msg::ChangeControl(key, ControlChange::Enabled(false)),
            Msg::ChangeControl(key, ControlChange::Enabled(true)),
        ],
        vec![
            Msg::DevicesChanged(unplugged),
            Msg::DevicesChanged(devices_in(SampleState::Keyboard)),
        ],
        vec![
            Msg::DevicesChanged(gone()),
            Msg::SelectDevice(0),
            Msg::SelectDevice(1),
        ],
    ];
    for msgs in ways {
        let (mut app, _) = app_with_profiles(2);
        app.click(app.strings().delete);
        assert!(app.shows("Delete profile 1?"));

        for msg in msgs.clone() {
            app.worker(msg);
        }

        assert_eq!(app.model().asks_delete_profile, None, "{msgs:?}");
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
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(false)));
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
    app.click(app.strings().add);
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

#[test]
fn keyboard_lock_gets_its_shortcuts() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.click(strings.keys);
    assert!(!app.shows("Alt + Tab"), "the lock is not picked");
    let lock = app.icon(Glyph::LOCK);
    app.click_at(lock);

    app.focus(|msg| {
        *msg == Msg::ChangeControl(key, ControlChange::Shortcut(Shortcut::AltTab, true))
    });
    app.key(Key::Activate);
    app.focus(|msg| {
        *msg == Msg::ChangeControl(key, ControlChange::Shortcut(Shortcut::WindowsKey, false))
    });
    app.key(Key::Activate);

    let config = app.model().preferences.control_config(key);
    assert_eq!(config.shortcuts, [Shortcut::AltTab].into());

    // With other work for the button, the key that locks has the shortcuts.
    app.click(strings.wheel_nothing);
    assert!(!app.shows("Alt + Tab"));
    app.click("Caps");
    assert!(!app.shows("Alt + Tab"));
    app.click(strings.key_keyboard);
    app.click(strings.shortcut_lock);
    assert!(app.shows("Alt + Tab"));
}

#[test]
fn keyboard_wheel_is_turned_and_pressed_and_nothing_moves() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    let config = |app: &TestApp| app.model().preferences.control_config(key);
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.click(strings.keys);
    let height = |app: &TestApp| app.page_height();
    let before = height(&app);

    let wheel = app.icon(Glyph::TURN);
    app.click_at(wheel);
    assert_eq!(height(&app), before);
    app.click(strings.wheel_zoom);
    assert_eq!(config(&app).wheel, WheelAction::Zoom);

    app.click(strings.wheel_pressing);
    assert!(!app.shows(strings.wheel_zoom));
    for kind in [
        ActionKind::Usual,
        ActionKind::Press,
        ActionKind::Macro,
        ActionKind::Media,
        ActionKind::Keyboard,
        ActionKind::Nothing,
    ] {
        app.worker(Msg::Keys(KeysMsg::Open(kind)));
        assert_eq!(height(&app), before, "{kind:?}");
    }
    app.click(strings.key_media);
    app.focus(|msg| {
        let mute = Some("mute".parse().unwrap());
        *msg == Msg::ChangeControl(key, ControlChange::Key(PartId(137), mute))
    });
    app.key(Key::Activate);

    let pressed = config(&app).keys.get(&PartId(137)).map(ToString::to_string);
    assert_eq!(pressed.as_deref(), Some("mute"));
    assert_eq!(config(&app).wheel, WheelAction::Zoom);
}

#[test]
fn keyboard_keys_tab_keeps_its_height_with_the_fullest_card() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let caps_lock = PartId(57);
    let codes = ["08", "a0", "5b", "6b", "14", "2e", "61", "62", "63"];
    let steps = codes.map(|code| format!("{code}+0 {code}-50"));
    let long = format!("until_pressed recorded {}", steps.join(" "));
    for language in Language::ALL {
        for size in WINDOWS {
            let mut app = TestApp::new(vec![keyboard.clone()]);
            app.program.resize(size, &mut app.canvas);
            app.worker(Msg::SetLanguage(language));
            app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
            app.worker(Msg::SelectTab(1));
            let height = app.page_height();
            let give = |app: &mut TestApp, action: &str| {
                let action = Some(action.parse().unwrap());
                app.worker(Msg::ChangeControl(
                    key,
                    ControlChange::Key(caps_lock, action),
                ));
                assert_eq!(
                    app.page_height(),
                    height,
                    "{action:?}, {language:?}, {size:?}"
                );
            };
            app.click("Caps");
            assert_eq!(app.page_height(), height);

            give(&mut app, "key:ctrl+shift+alt+win+43");
            for choosing in [KeysMsg::Choose(true), KeysMsg::Choose(false)] {
                app.worker(Msg::Keys(choosing));
                assert_eq!(app.page_height(), height, "{language:?}, {size:?}");
            }
            // The key locks, so the choices of the lock stand below its own.
            give(&mut app, "shortcut_lock");
            assert!(app.shows("Alt + Tab"));
            give(&mut app, "macro");
            app.worker(Msg::MacroRecorded(key, caps_lock, long.parse().unwrap()));
            assert_eq!(app.page_height(), height, "macro, {language:?}, {size:?}");
            for msg in [
                KeysMsg::PickPress(Some(2)),
                KeysMsg::SetPauses(Pauses::Recorded),
                KeysMsg::PickPress(Some(8)),
                KeysMsg::PickPress(None),
            ] {
                app.worker(Msg::Keys(msg.clone()));
                assert_eq!(app.page_height(), height, "{msg:?}, {language:?}, {size:?}");
            }
            app.worker(Msg::Keys(KeysMsg::Record));
            assert_eq!(
                app.page_height(),
                height,
                "recording, {language:?}, {size:?}"
            );
        }
    }
}

#[test]
fn keyboard_pick_under_the_effect_goes_to_the_colors() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.worker(Msg::ChangeControl(
        key,
        ControlChange::Color(RgbColor::new(255, 0, 0)),
    ));
    assert!(app.shows(strings.undo));
    app.click(strings.effect);
    app.click(strings.effect_wave);
    assert!(!app.shows(strings.undo), "it is for the colors");

    // The arrow keys only look around; Space picks.
    let map = app.clickables("W")[0].0;
    app.focus_element(map);
    app.key(Key::Right);
    assert!(app.shows(strings.effect_wave));
    app.key(Key::Space);
    assert!(!app.shows(strings.effect_wave));
    assert!(app.shows(strings.deselect) && app.shows(strings.undo));
    assert_eq!(app.model().selection.parts().len(), 1);
    // Once the picked key is up again.
    app.program.advance(std::time::Duration::from_millis(150));
    assert_eq!(
        app.program.next_picture(),
        None,
        "the own colors stand still"
    );

    for pick in ["W", strings.group_arrows] {
        app.click(strings.effect);
        assert!(app.program.next_picture().is_some());
        app.click(pick);
        assert!(app.shows(strings.deselect), "{pick}");
    }
}

#[test]
fn keyboard_groups_pick_the_f_keys_or_the_digits_and_nothing_else() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.effects();

    for (name, ids) in [
        (strings.group_function_keys, 58..=69),
        (strings.group_digits, 30..=39),
    ] {
        app.click(name);

        let picked = app.model().selection.parts().iter().map(|part| part.0);
        assert_eq!(picked.collect::<Vec<u8>>(), ids.collect::<Vec<u8>>());
        assert!(app.shows(strings.deselect), "{name}");
    }
    assert_eq!(app.effects(), [], "picking sends nothing");
}

#[test]
fn keyboard_groups_keep_their_place_when_deselect_and_undo_come() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    for language in Language::ALL {
        for width in (880_u16..=1100).step_by(20) {
            let size = Size::new(f32::from(width), WINDOW_SIZE.height);
            let mut app = app_in(size, &keyboard, true);
            app.worker(Msg::SetLanguage(language));
            let strings = app.strings();
            let places = |app: &TestApp| {
                [strings.group_letters, strings.group_edge, strings.effect]
                    .map(|name| app.clickables(name)[0].1)
            };
            let before = places(&app);
            assert!(!app.shows(strings.deselect));

            app.click("WASD");
            assert!(app.shows(strings.deselect));
            assert_eq!(places(&app), before, "{language:?}, {width}");

            let red = ControlChange::Color(RgbColor::new(255, 0, 0));
            app.worker(Msg::ChangeControl(key, red));

            assert!(app.shows(strings.undo));
            assert_eq!(places(&app), before, "{language:?}, {width}");
            let row = [strings.deselect, strings.undo].map(|name| app.clickables(name)[0].1.y);
            assert_eq!(row[0].to_bits(), row[1].to_bits(), "one line");
        }
    }
}

#[test]
fn keyboard_page_says_when_the_color_is_for_several_colors() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    let whole = strings.whole_keyboard;
    let mixed = format!("{whole} · {}", strings.several_colors);
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    assert!(app.shows(whole));

    app.click("W");
    let paint = ControlChange::Paint(
        app.model().selection.parts().clone(),
        RgbColor::new(255, 0, 0),
    );
    app.worker(Msg::ChangeControl(key, paint));
    // On the key and in the line that says what a color is for.
    let shown = app.texts().into_iter().filter(|text| text == "W");
    assert_eq!(shown.count(), 2);
    app.click(strings.deselect);
    assert!(app.shows(&mixed));

    // In its own control the keyboard shows neither colors nor a selection.
    app.click("W");
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(false)));
    assert!(!app.shows("W") && !app.shows(whole));
    assert!(app.shows(strings.keyboard_in_control));
}

#[test]
fn keyboard_drawing_of_a_lost_keyboard_shows_the_selection_and_takes_no_picks() {
    let mut keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard.clone()]);
    let strings = app.strings();
    let drawing = |app: &TestApp| {
        let root = app.program.root();
        let ids = root.clickable_ids().into_iter();
        let sends = |id| matches!(root.message(id), Some(Msg::Drawing(_)));
        ids.filter(|&id| sends(id) || root.is_pickable(id)).count()
    };
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.click("W");
    app.click("A");
    let paint = ControlChange::Paint(
        app.model().selection.parts().clone(),
        RgbColor::new(255, 0, 0),
    );
    app.worker(Msg::ChangeControl(key, paint));
    assert_eq!(app.clickables("W").len(), 1);
    assert!(drawing(&app) > 0);

    keyboard.connection = None;
    app.worker(Msg::DevicesChanged(vec![keyboard]));

    assert!(app.shows(strings.undo) && app.shows(strings.deselect));
    assert!(app.shows(&(strings.parts_selected)(2)));
    assert_eq!(app.clickables("W"), []);
    assert_eq!(drawing(&app), 0, "no button and no part of the drawing");
}

#[test]
fn keyboard_oled_switch_toggles_by_mouse_and_keyboard() {
    let keyboard = steelseries_keyboard();
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();

    app.click(strings.display);

    // Off by default: interval and metrics cannot be toggled yet.
    assert!(!app.model().preferences.oled_config(key).enabled);
    assert_eq!(app.clickables("5 s"), []);
    assert_eq!(app.clickables(strings.oled_metric_clock), []);

    // Turn on by mouse click.
    app.click(strings.oled_live_stats);
    let enabled_cfg = app.model().preferences.oled_config(key);
    assert!(enabled_cfg.enabled);
    assert_eq!(
        app.effects(),
        [Effect::UpdateOled(key, enabled_cfg.clone())]
    );
    assert_eq!(app.clickables("5 s").len(), 1);
    assert_eq!(app.clickables(strings.oled_metric_clock).len(), 1);

    // Turn back off by keyboard focus + Activate.
    app.focus(|msg| *msg == Msg::SetOledEnabled(key, false));
    app.key(Key::Activate);
    let disabled_cfg = app.model().preferences.oled_config(key);
    assert!(!disabled_cfg.enabled);
    assert_eq!(app.effects(), [Effect::UpdateOled(key, disabled_cfg)]);
    assert_eq!(app.clickables("5 s"), []);
}

#[test]
fn keyboard_oled_interval_and_metrics_change_by_mouse_and_keyboard() {
    let keyboard = steelseries_keyboard();
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();

    app.click(strings.display);
    app.click(strings.oled_live_stats);
    app.effects();

    // Change interval to 5 s by mouse, then 10 s by keyboard.
    app.click("5 s");
    let cfg = app.model().preferences.oled_config(key);
    assert_eq!(cfg.interval, OledInterval::Ms5000);
    assert_eq!(app.effects(), [Effect::UpdateOled(key, cfg)]);

    app.focus(|msg| *msg == Msg::SetOledInterval(key, OledInterval::Ms10000));
    app.key(Key::Activate);
    let cfg = app.model().preferences.oled_config(key);
    assert_eq!(cfg.interval, OledInterval::Ms10000);
    assert_eq!(app.effects(), [Effect::UpdateOled(key, cfg)]);

    // Default has 4 metrics on, so GPU temperature is disabled until one is turned off.
    assert_eq!(app.clickables(strings.oled_metric_gpu_temp), []);
    app.click(strings.oled_metric_clock);
    let cfg = app.model().preferences.oled_config(key);
    assert!(!cfg.contains(OledMetric::Clock));
    assert_eq!(app.effects(), [Effect::UpdateOled(key, cfg)]);

    // Now GPU temperature can be turned on by keyboard.
    app.focus(|msg| *msg == Msg::ToggleOledMetric(key, OledMetric::GpuTemp));
    app.key(Key::Activate);
    let cfg = app.model().preferences.oled_config(key);
    assert!(cfg.contains(OledMetric::GpuTemp));
    assert_eq!(app.effects(), [Effect::UpdateOled(key, cfg)]);

    // "Now playing" has its own switch and can be toggled even when all 4 stats are active.
    app.click(strings.oled_metric_now_playing);
    let cfg = app.model().preferences.oled_config(key);
    assert!(cfg.contains(OledMetric::NowPlaying));
    assert_eq!(cfg.stat_count(), 4);
    assert_eq!(app.effects(), [Effect::UpdateOled(key, cfg)]);
}

#[test]
fn keyboard_lighting_defaults_to_onboard_and_switches_by_mouse_and_keyboard() {
    let keyboard = steelseries_keyboard();
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();

    // Fresh keyboard shows Onboard with sliders disabled and sends nothing.
    assert!(app.shows(strings.lighting));
    assert_eq!(app.sliders(), Vec::new());
    assert_eq!(app.effects(), Vec::new());

    // Switch to Static color by mouse click.
    app.click(strings.lighting_static);
    assert_eq!(
        app.effects(),
        [Effect::ApplySetting(
            key,
            Setting::Lighting(Lighting::Static(RgbColor::new(0x00, 0xCC, 0xFF)))
        )]
    );
    assert_eq!(app.sliders().len(), 1, "the brightness");

    // Pick a preset ColorSwatch (Red #ff0000) via keyboard focus + Activate.
    let red = RgbColor::new(0xFF, 0x00, 0x00);
    app.focus(|msg| is_color(msg, red));
    app.key(Key::Activate);
    assert_eq!(
        app.effects(),
        [Effect::ApplySetting(
            key,
            Setting::Lighting(Lighting::Static(red))
        )]
    );

    // Adjust the brightness slider via drag and green in its field via keyboard arrow.
    app.press_slider(0, 0.5);
    app.release_slider(0, 0.5);
    assert_eq!(
        app.effects(),
        [Effect::ApplySetting(
            key,
            Setting::Brightness(Brightness::new(50).unwrap())
        )]
    );
    // The code and red come before it.
    app.click_field(2);
    app.key(Key::Up);
    assert_eq!(
        app.effects(),
        [Effect::ApplySetting(
            key,
            Setting::Lighting(Lighting::Static(RgbColor::new(0xFF, 0x01, 0x00)))
        )]
    );

    // Switch back to Onboard by keyboard and verify sliders disable again;
    // switching back to Static color recalls the last chosen RGB color.
    app.focus(|msg| *msg == Msg::ApplySetting(key, Setting::Lighting(Lighting::Onboard)));
    app.key(Key::Activate);
    assert_eq!(
        app.effects(),
        [Effect::ApplySetting(
            key,
            Setting::Lighting(Lighting::Onboard)
        )]
    );
    assert_eq!(app.sliders(), Vec::new());

    app.click(strings.lighting_static);
    assert_eq!(
        app.effects(),
        [Effect::ApplySetting(
            key,
            Setting::Lighting(Lighting::Static(RgbColor::new(0xFF, 0x01, 0x00)))
        )]
    );
}

/// Starts the app on the tab "Device" of a keyboard with the sleep `time`.
fn app_with_sleep_time(time: SleepTime) -> TestApp {
    let mut keyboard = keyboard_that_sleeps(time);
    // Its levels would be another slider.
    keyboard.capabilities.debounce_levels = None;
    let mut app = TestApp::new(vec![keyboard]);
    app.click(app.strings().device);
    app
}

/// Returns the work that sets the sleep `time` of [`keyboard_that_sleeps`].
fn set_sleep(time: SleepTime) -> Vec<Effect> {
    let key = keyboard_that_sleeps(time).key;
    vec![Effect::ApplySetting(key, Setting::Sleep(time))]
}

#[test]
fn keyboard_sleep_takes_every_minute_from_1_to_30_in_the_field() {
    let mut app = app_with_sleep_time(sleep_after(30));

    for minutes in 1..=30 {
        app.click_field(0);
        app.type_text(&minutes.to_string());
        assert_eq!(app.effects(), Vec::new(), "{minutes}: sent while typing");
        app.key(Key::Activate);

        assert_eq!(app.effects(), set_sleep(sleep_after(minutes)));
        assert!(app.shows(&minutes.to_string()));
    }
    // The time it has already is not sent, and nothing is out of the range.
    for (typed, sent) in [("30", None), ("0", Some(1)), ("99", Some(30))] {
        app.click_field(0);
        app.type_text(typed);
        app.key(Key::Activate);

        let expected = sent.map(|minutes| set_sleep(sleep_after(minutes)));
        assert_eq!(app.effects(), expected.unwrap_or_default(), "{typed}");
    }
}

#[test]
fn keyboard_sleep_slider_takes_every_minute_and_sends_once_when_released() {
    let mut app = app_with_sleep_time(sleep_after(1));

    app.focus_element(app.sliders()[0]);
    for minutes in 2..=30 {
        app.key(Key::Right);
        assert_eq!(app.effects(), set_sleep(sleep_after(minutes)));
    }
    app.key(Key::Right);
    assert_eq!(app.effects(), Vec::new());

    app.press_slider(0, 0.9);
    app.move_slider(0, 0.5);
    app.move_slider(0, 0.0);
    assert!(app.shows("1"), "the field follows the thumb");
    assert_eq!(app.effects(), Vec::new());
    app.release_slider(0, 0.0);
    assert_eq!(app.effects(), set_sleep(sleep_after(1)));
}

#[test]
fn keyboard_sleep_is_sent_once_while_a_key_is_held() {
    let mut app = app_with_sleep_time(sleep_after(10));
    let hold = |app: &mut TestApp, key| {
        app.key(key);
        for _ in 0..5 {
            app.event(InputEvent::KeyRepeat(key));
        }
    };

    app.focus_element(app.sliders()[0]);
    hold(&mut app, Key::Right);
    assert_eq!(app.effects(), set_sleep(sleep_after(11)));
    hold(&mut app, Key::PageDown);
    assert_eq!(app.effects(), set_sleep(sleep_after(1)));

    app.click_field(0);
    hold(&mut app, Key::Up);
    assert_eq!(app.effects(), set_sleep(sleep_after(2)));

    app.focus(|msg| matches!(msg, Msg::ApplySetting(..)));
    hold(&mut app, Key::Space);
    assert_eq!(app.effects(), set_sleep(SleepTime::NEVER));
    hold(&mut app, Key::Activate);
    assert_eq!(app.effects(), set_sleep(sleep_after(10)));
}

#[test]
fn keyboard_brightness_follows_a_held_arrow_key() {
    let mut app = TestApp::new(devices_in(SampleState::Keyboard));

    app.focus_element(app.sliders()[0]);
    app.key(Key::Right);
    app.event(InputEvent::KeyRepeat(Key::Right));
    app.click_field(0);
    app.event(InputEvent::KeyRepeat(Key::Up));

    assert_eq!(app.effects().len(), 3);
    assert!(app.shows("78"), "75 and three steps");
}

#[test]
fn keyboard_sleep_card_keeps_its_height_when_it_is_switched() {
    for window in WINDOWS {
        for language in Language::ALL {
            let height = |time| {
                let mut app = app_in(window, &keyboard_that_sleeps(time), false);
                app.worker(Msg::SelectTab(1));
                app.worker(Msg::SetLanguage(language));
                app.page_height()
            };

            assert_eq!(
                height(sleep_after(12)),
                height(SleepTime::NEVER),
                "{language:?}, {window:?}"
            );
        }
    }
}

#[test]
fn keyboard_sleep_switch_brings_back_the_last_time_or_3_minutes() {
    let mut app = app_with_sleep_time(SleepTime::NEVER);
    let strings = app.strings();
    assert_eq!(app.sliders(), Vec::new());
    assert!(app.shows(strings.sleep_never_hint) && !app.shows(strings.sleep_after));

    app.click(strings.sleep);
    assert_eq!(app.effects(), set_sleep(sleep_after(3)));
    assert_eq!(app.sliders().len(), 1);
    assert!(app.shows(strings.sleep_after) && !app.shows(strings.sleep_never_hint));

    // Then it is changed somewhere else, for example with a shortcut.
    let key = keyboard_that_sleeps(sleep_after(3)).key;
    app.worker(Msg::SettingTaken(key, Setting::Sleep(sleep_after(3))));
    app.worker(Msg::DevicesChanged(vec![keyboard_that_sleeps(
        sleep_after(12),
    )]));
    app.click(strings.sleep);
    assert_eq!(app.effects(), set_sleep(SleepTime::NEVER));
    assert!(app.shows(strings.sleep_never_hint));
    app.worker(Msg::DevicesChanged(vec![keyboard_that_sleeps(
        SleepTime::NEVER,
    )]));

    app.focus(|msg| matches!(msg, Msg::ApplySetting(..)));
    app.key(Key::Space);
    assert_eq!(app.effects(), set_sleep(sleep_after(12)));
}

#[test]
fn keyboard_sleep_cannot_be_changed_while_the_keyboard_is_away() {
    for time in [sleep_after(12), SleepTime::NEVER] {
        let mut keyboard = keyboard_that_sleeps(time);
        keyboard.connection = None;
        let mut app = TestApp::new(vec![keyboard]);
        let strings = app.strings();
        app.click(strings.device);

        assert!(app.shows(strings.sleep) && app.shows(strings.keyboard_asleep));
        assert_eq!(app.clickables(strings.sleep), []);
        assert_eq!(app.sliders(), Vec::new());
    }
}

/// Returns the app with the wireless keyboard in `state`, on its first tab.
fn app_with_wireless_keyboard(state: SampleState, language: Language) -> TestApp {
    let mut app = TestApp::new(devices_in(state));
    app.worker(Msg::SetLanguage(language));
    for msg in steps_in(state) {
        app.worker(msg);
    }
    app.effects();
    app
}

#[test]
fn wireless_keyboard_has_five_tabs_and_says_how_full_its_battery_is() {
    for language in Language::ALL {
        for (state, percent, is_wired) in [
            (SampleState::KeyboardWireless, 36, false),
            (SampleState::KeyboardWirelessCharging, 64, true),
        ] {
            let mut app = app_with_wireless_keyboard(state, language);
            let strings = app.strings();

            assert!(app.can_send(&Msg::SelectTab(4)) && !app.can_send(&Msg::SelectTab(5)));
            let connection = if is_wired {
                strings.connection_cable
            } else {
                strings.connection_wireless
            };
            let battery = (strings.battery_level)(percent, is_wired);
            // The level alone: the connection is in the tab "Device".
            assert!(app.shows(&battery) && !app.shows(connection));
            // The Lighting tab opens first.
            assert!(app.shows(strings.effect) && !app.shows(strings.keyboard_asleep));

            app.click(strings.battery);
            assert!(app.shows(strings.time_left) && !app.shows(strings.keyboard_asleep));

            app.click(strings.device);
            assert!(app.shows(strings.sleep) && !app.shows(strings.keyboard_asleep));
            // The sleep time and the debounce level.
            assert_eq!(app.sliders().len(), 2);
        }
    }
}

#[test]
fn wireless_keyboard_without_a_light_starts_with_its_battery() {
    let mut keyboard = devices_in(SampleState::KeyboardWireless).remove(0);
    keyboard.capabilities.lighting = None;
    keyboard.capabilities.key_pairs = None;
    keyboard.capabilities.stored_keys = None;
    keyboard.capabilities.debounce_levels = None;
    keyboard.supported = vec![SettingKind::Sleep];
    keyboard.settings.truncate(1);
    let key = keyboard.key;
    let app = TestApp::new(vec![keyboard]);
    let strings = app.strings();

    assert!(app.can_send(&Msg::SelectTab(1)) && !app.can_send(&Msg::SelectTab(2)));
    assert!(app.can_send(&Msg::SetLowBattery(key, 15)) && !app.shows(strings.effect));
}

#[test]
fn sleeping_keyboard_says_so_on_every_tab_and_keeps_what_it_said_last() {
    for language in Language::ALL {
        let mut app = app_with_wireless_keyboard(SampleState::KeyboardAsleep, language);
        let strings = app.strings();

        let last = (strings.battery_last)(36);
        assert!(app.shows(&format!("{} · {last}", strings.not_connected)));
        assert!(app.shows(strings.keyboard_asleep) && app.shows(strings.effect));

        app.click(strings.battery);
        assert!(app.shows(strings.keyboard_asleep));
        assert!(app.shows(strings.time_left) && app.shows(&last));

        app.click(strings.device);
        assert!(app.shows(strings.keyboard_asleep) && !app.shows(strings.connect_keyboard));
        assert!(app.shows(strings.sleep) && app.shows("3"));
        assert_eq!(app.sliders(), Vec::new());
        assert_eq!(app.clickables(strings.sleep), []);
        assert_eq!(app.effects(), Vec::new());
    }
}

#[test]
fn sleeping_keyboard_is_no_warning() {
    let mut app = app_with_wireless_keyboard(SampleState::KeyboardAsleep, Language::English);
    let strings = app.strings();

    for tab in [strings.lighting, strings.battery, strings.device] {
        app.click(tab);
        let painted = app.painted();
        assert!(!painted.calls().iter().any(|call| matches!(
            call,
            DrawCall::Icon {
                glyph: Glyph::WARNING | Glyph::ERROR,
                ..
            }
        )));
    }
}

#[test]
fn keyboard_that_was_never_read_shows_the_notice_and_no_empty_card() {
    let mut app = TestApp::new(vec![keyboard_never_read()]);
    let strings = app.strings();
    let key = keyboard_never_read().key;

    // Of its light one sees what there is to choose, but nothing can be sent.
    assert!(app.shows(strings.keyboard_asleep) && app.shows(strings.effect));
    assert_eq!(offered_lights(&app), []);

    app.click(strings.battery);
    assert!(app.shows(strings.keyboard_asleep) && !app.shows(strings.time_left));
    // What the app does with the battery can be chosen before.
    assert!(app.can_send(&Msg::SetLowBattery(key, 15)));

    app.click(strings.device);
    assert!(app.shows(strings.keyboard_asleep) && !app.shows(strings.sleep));

    // The days before are known from the last run of the app.
    app.click(strings.battery);
    for msg in steps_in(SampleState::KeyboardAsleep) {
        app.worker(msg);
    }
    assert!(app.shows(strings.keyboard_asleep) && app.shows(strings.time_left));
}

#[test]
fn notice_of_a_sleeping_keyboard_is_only_for_one_with_a_battery() {
    let away = |mut view: DeviceView| {
        view.connection = None;
        view
    };
    let wired = away(devices_in(SampleState::Keyboard).remove(0));
    let mut app = TestApp::new(vec![wired]);
    let strings = app.strings();
    for tab in 0..3 {
        app.worker(Msg::SelectTab(tab));
        assert!(app.shows(strings.connect_keyboard), "{tab}");
        assert!(!app.shows(strings.keyboard_asleep), "{tab}");
    }

    let mut app = TestApp::new(vec![away(mouse())]);
    assert!(app.shows(strings.not_connected_hint));
    app.click(strings.battery);
    assert!(app.shows(strings.time_left) && !app.shows(strings.not_connected_hint));
    assert!(!app.shows(strings.keyboard_asleep));
}

#[test]
fn keyboard_tabs_switch_between_lighting_and_oled_by_mouse_and_keyboard() {
    let keyboard = steelseries_keyboard();
    let mut app = TestApp::new(vec![keyboard.clone()]);
    let strings = app.strings();

    // Starts on Lighting tab: lighting controls shown, the display hidden.
    assert_eq!(app.model().selected_tab, 0);
    assert!(app.shows(strings.lighting_onboard));
    assert!(!app.shows(strings.oled_live_stats));

    // Click the tab "Display": its controls shown, lighting hidden.
    app.click(strings.display);
    assert_eq!(app.model().selected_tab, 1);
    assert!(app.shows(strings.oled_live_stats));
    assert!(!app.shows(strings.lighting_onboard));
    assert_eq!(app.effects(), Vec::new());

    // Switch back to Lighting by keyboard focus + Activate.
    app.focus(|msg| *msg == Msg::SelectTab(0));
    app.key(Key::Activate);
    assert_eq!(app.model().selected_tab, 0);
    assert!(app.shows(strings.lighting_onboard));
    assert!(!app.shows(strings.oled_live_stats));

    // Disconnecting keeps both tabs browsable with controls disabled.
    let mut offline = keyboard;
    offline.connection = None;
    app.worker(Msg::DevicesChanged(vec![offline]));
    assert!(app.shows(strings.not_connected_hint));
    app.click(strings.display);
    assert_eq!(app.model().selected_tab, 1);
    assert!(app.shows(strings.not_connected_hint));
    assert!(app.shows(strings.oled_live_stats));
    assert_eq!(app.clickables(strings.oled_live_stats), []);
}

/// Returns the color of the painted `text`.
fn text_color(app: &TestApp, text: &str) -> Option<Color> {
    let canvas = app.painted();
    let mut calls = canvas.calls().iter();
    calls.find_map(|call| match call {
        DrawCall::Text {
            text: shown, style, ..
        } if shown == text => Some(style.color),
        _ => None,
    })
}

#[test]
fn keyboard_of_one_color_is_drawn_in_it_and_nothing_on_it_can_be_picked() {
    let mut app = TestApp::new(vec![apex_pro()]);
    let strings = app.strings();
    let key = apex_pro().key;

    assert!(["Esc", "W", "Ent"].iter().all(|text| app.shows(text)));
    // The screen on the drawing says what it is.
    let named = app.texts().into_iter().filter(|text| text == "OLED");
    assert_eq!(named.count(), 1);
    assert_eq!(app.clickables("W"), []);
    // The three tabs, the device and Settings, two modes, the field and the strip of
    // the color, its code and parts, nine ready colors, the brightness with a field
    // and the explanation: the drawing is no stop.
    let stops = app.program.root().clickable_ids().len();
    assert_eq!(stops, 5 + 2 + 2 + 4 + 9 + 2 + 1);

    // Only what this keyboard has.
    let absent = [strings.keys, strings.profile, strings.effect, "WASD"];
    assert!(absent.iter().all(|text| !app.shows(text)));

    let green = RgbColor::new(0x00, 0xFF, 0x00);
    app.worker(Msg::ApplySetting(
        key,
        Setting::Lighting(Lighting::Static(green)),
    ));
    let light = |app: &TestApp| text_color(app, "W").unwrap();
    let bright = light(&app);
    assert!(bright.g > bright.r && bright.g > bright.b);

    app.worker(Msg::ApplySetting(
        key,
        Setting::Brightness(Brightness::new(40).unwrap()),
    ));
    let dimmer = light(&app);
    assert!(dimmer.g < bright.g && dimmer.g > dimmer.r);
}

#[test]
fn keyboard_with_its_own_lighting_shows_no_colors_and_nothing_moves() {
    let mut app = TestApp::new(vec![apex_pro()]);
    let strings = app.strings();
    let height = app.page_height();
    let purple = text_color(&app, "W");

    app.click(strings.lighting_onboard);

    assert!(app.shows(strings.keyboard_in_control));
    assert!(!app.shows(strings.lighting_presets) && !shows_code(&app));
    assert_ne!(text_color(&app, "W"), purple);
    assert_eq!(app.page_height(), height);

    app.click(strings.lighting_static);
    assert!(!app.shows(strings.keyboard_in_control));
    assert_eq!(text_color(&app, "W"), purple);
}

#[test]
fn keyboard_screen_shows_the_picture_of_its_own_keyboard_only() {
    let keyboard = apex_pro();
    let mut app = TestApp::new(vec![keyboard.clone()]);
    app.click(app.strings().display);
    let dark = app.painted().calls().len();
    let picture = |device| {
        let mut dots = Box::new([0; OLED_BITMAP_LEN]);
        dots[0] = 0xFF;
        Msg::OledChanged(Some(OledPicture { device, dots }))
    };

    app.worker(picture(DeviceKey::new(1, 1)));
    assert_eq!(app.painted().calls().len(), dark);
    app.worker(picture(keyboard.key));
    assert_eq!(app.painted().calls().len(), dark + 1);
    app.worker(Msg::OledChanged(None));
    assert_eq!(app.painted().calls().len(), dark);
}

#[test]
fn keyboard_without_a_layout_has_no_drawing() {
    let mut app = TestApp::new(vec![steelseries_keyboard()]);
    let strings = app.strings();

    assert!(app.shows(strings.lighting) && !app.shows("Esc"));
    app.click(strings.display);
    assert!(app.shows(strings.oled_live_stats));
}

#[test]
fn keyboard_indicators_are_switched_by_mouse_and_keyboard() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();
    let config = |app: &TestApp| app.model().preferences.control_config(key);
    let switched = |app: &TestApp| Indicator::ALL.map(|one| config(app).indicators.has(one));
    let change =
        |indicator, is_on| Msg::ChangeControl(key, ControlChange::Indicator(indicator, is_on));
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app.effects();
    let drawing = app.clickables("W")[0].1;

    app.click(strings.indicators);
    let height = app.page_height();

    assert_eq!(app.effects(), [], "nothing is sent");
    assert!(app.shows("Caps Lock") && app.shows(strings.shortcut_lock));
    assert!(!app.shows(strings.lighting_presets));
    assert_eq!(app.clickables("W")[0].1, drawing);
    assert_eq!(switched(&app), [false, true], "the lock as always");

    app.click("Caps Lock");
    assert_eq!(switched(&app), [true, true]);
    assert_eq!(app.page_height(), height);
    assert_eq!(app.effects(), [Effect::UpdateControl(key, config(&app))]);
    app.focus(|msg| *msg == change(Indicator::ShortcutLock, false));
    app.key(Key::Activate);
    assert_eq!(switched(&app), [true, false]);
    app.key(Key::Activate);
    assert_eq!(switched(&app), [true, true], "the focus stays");

    // The explanation closes with the controls it is about.
    app.worker(Msg::ToggleHelp(HelpTopic::Indicators));
    assert!(app.shows(strings.indicators_hint));
    app.worker(Msg::ShowLights(LightsView::Colors));
    assert!(!app.shows(strings.indicators_hint));
    app.click(strings.indicators);
    assert!(!app.shows(strings.indicators_hint));

    // A key picked on the drawing gets a color.
    app.click("W");
    assert!(app.shows(strings.lighting_presets));
}

/// Returns the colors that the Caps Lock key and the padlock have on the
/// drawing, which is painted before the samples below it.
fn indicator_lights(app: &TestApp) -> [Color; 2] {
    let canvas = app.painted();
    let padlock = canvas.calls().iter().find_map(|call| match call {
        DrawCall::Icon { glyph, color, .. } if *glyph == Glyph::LOCK => Some(*color),
        _ => None,
    });
    [text_color(app, "Caps").unwrap(), padlock.unwrap()]
}

#[test]
fn keyboard_drawing_shows_what_the_indicators_show_with_every_choice() {
    let white = Color::rgba(255, 255, 255, 255);
    // The drawing lightens the red until it can be read.
    let red = Color::rgba(250, 91, 92, 255);
    for view in [
        LightsView::Colors,
        LightsView::Effect,
        LightsView::Indicators,
    ] {
        for kind in [EffectKind::Static, EffectKind::Wave, EffectKind::Ripple] {
            let (mut app, key) = app_with_effect(kind);
            let states = |key, caps_lock, shortcut_lock| {
                let states = IndicatorStates {
                    caps_lock,
                    shortcut_lock,
                };
                Msg::IndicatorsChanged(key, states)
            };
            app.worker(Msg::ShowLights(view));
            let own = indicator_lights(&app);
            let [caps_lock, padlock] = own;
            assert!(caps_lock != white && padlock != red, "{view:?} {kind:?}");

            // Switched on, but nobody knows the states yet.
            let switch = |indicator, is_on| {
                Msg::ChangeControl(key, ControlChange::Indicator(indicator, is_on))
            };
            app.worker(switch(Indicator::CapsLock, true));
            assert_eq!(indicator_lights(&app), own, "{view:?} {kind:?}");

            // Every change is seen at once.
            for (caps_lock_on, lock_on, expected) in [
                (true, false, [white, padlock]),
                (true, true, [white, red]),
                (false, true, [caps_lock, red]),
                (false, false, own),
            ] {
                app.worker(states(key, caps_lock_on, lock_on));
                assert_eq!(indicator_lights(&app), expected, "{view:?} {kind:?}");
            }
            app.worker(states(DeviceKey::new(1, 2), true, true));
            assert_eq!(indicator_lights(&app), own, "another keyboard");

            // Only what is switched on is shown.
            app.worker(states(key, true, true));
            app.worker(switch(Indicator::ShortcutLock, false));
            assert_eq!(indicator_lights(&app), [white, padlock]);
            app.worker(switch(Indicator::CapsLock, false));
            assert_eq!(indicator_lights(&app), own);
        }
    }
}

#[test]
fn keyboard_of_one_color_has_no_indicators() {
    let app = TestApp::new(vec![apex_pro()]);

    assert!(!app.shows(app.strings().indicators));
}

/// Returns where the content of the page begins and how wide it is.
fn page_place(app: &TestApp) -> (f32, f32) {
    let regions = app.program.root().regions();
    let page = regions.last().expect("the page scrolls").children()[0].rect();
    (page.x, page.width)
}

/// Returns the app with `device`, controlled if it is `controlled`, in a window
/// of `size`.
fn app_in(size: Size, device: &DeviceView, controlled: bool) -> TestApp {
    let mut app = TestApp::new(vec![device.clone()]);
    app.program.resize(size, &mut app.canvas);
    if controlled {
        app.worker(Msg::ChangeControl(device.key, ControlChange::Enabled(true)));
    }
    app
}

#[test]
fn page_is_in_the_middle_and_equally_wide_for_every_device() {
    let k100 = devices_in(SampleState::Keyboard).remove(0);
    let metrics = Theme::dark().metrics;
    let (normal, wide) = (metrics.content_max_width, metrics.drawing_page_max_width);
    let large = LARGE_WINDOW;
    let place = |width: f32, window: Size| {
        let middle = f32::midpoint(metrics.sidebar_width, window.width);
        (middle - width / 2.0, width)
    };
    let headset = devices_in(SampleState::Headset).remove(0);
    let is_k100 = |device: &DeviceView| device.key == k100.key;
    for (device, tabs) in [
        (k100.clone(), 3),
        (apex_pro(), 2),
        (steelseries_keyboard(), 1),
        (mouse(), 1),
        (headset, 4),
    ] {
        let mut app = app_in(large, &device, is_k100(&device));
        for tab in 0..tabs {
            app.worker(Msg::SelectTab(tab));
            let name = &device.info.name;
            assert_eq!(page_place(&app), place(wide, large), "{name}, tab {tab}");
        }
        app.worker(Msg::ShowPage(Page::Settings));
        assert_eq!(page_place(&app), place(normal, large), "the settings");
        app.worker(Msg::ShowPage(Page::Main));
        app.program.resize(WINDOW_SIZE, &mut app.canvas);
        assert_eq!(
            page_place(&app),
            place(normal, WINDOW_SIZE),
            "{}",
            device.info.name
        );
        app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
        let left = metrics.sidebar_width + app.program.theme().spacing.xxl;
        assert_eq!(page_place(&app), (left, 728.0), "{}", device.info.name);
    }
}

#[test]
fn focus_stays_where_it_is_when_the_controls_move_beside_their_titles() {
    let headset = devices_in(SampleState::Headset).remove(0);
    // The exact value in a card with a title, the level below a switch.
    for device in [mouse(), headset] {
        let mut app = app_in(WINDOW_SIZE, &device, false);
        let slider = app.sliders()[0];
        app.focus_element(slider);
        let left = |app: &TestApp| app.program.root().find(slider).unwrap().rect().x;
        let narrow = left(&app);

        app.program.resize(LARGE_WINDOW, &mut app.canvas);
        assert!(left(&app) > narrow + app.program.theme().metrics.title_width);
        assert!(app.has_focus(slider), "{}", device.info.name);
        app.program.resize(WINDOW_SIZE, &mut app.canvas);
        assert!(app.has_focus(slider), "{}", device.info.name);
    }
}

#[test]
fn controls_of_a_mouse_and_a_headset_never_end_lower_because_the_page_is_wider() {
    let headset = devices_in(SampleState::Headset).remove(0);
    for (device, tabs) in [(mouse(), 1), (headset, 4)] {
        for tab in 0..tabs {
            let mut app = app_in(WINDOW_SIZE, &device, false);
            app.worker(Msg::SelectTab(tab));
            let normal = controls_end(&app);
            for size in WINDOWS {
                app.program.resize(size, &mut app.canvas);
                let end = controls_end(&app);
                let name = &device.info.name;
                assert!(end <= normal, "{name}, tab {tab}, {size:?}: {end}");
            }
        }
    }
}

#[test]
fn keyboard_effects_have_more_columns_and_fit_in_a_client_area_of_2560x1400() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    for (size, columns) in WINDOWS.into_iter().zip([4, 4, 6, 6, 6, 6, 6, 6]) {
        let mut app = app_in(size, &keyboard, true);
        app.scroll_and_click(app.strings().effect);
        app.worker(effects_box::show_all(true));
        let signs: Vec<Rect> = EffectKind::ALL
            .map(|kind| sender(&app, &Msg::ToggleHelp(HelpTopic::Effect(kind))))
            .to_vec();
        let first = signs.iter().filter(|sign| sign.y <= signs[0].y).count();
        assert_eq!(first, columns, "{size:?}");
    }
    // The first rows; all of them need a client area of 3840x2100.
    for (size, shows_all) in [(LARGE_WINDOW, false), (LARGEST_WINDOW, true)] {
        let mut app = app_in(size, &keyboard, true);
        app.scroll_and_click(app.strings().effect);
        app.worker(effects_box::show_all(shows_all));
        let regions = app.program.root().regions();
        let view = regions.last().unwrap().scroll_view().unwrap();
        assert!(app.page_height() < view.height, "{size:?}");
    }
}

#[test]
fn keyboard_lighting_keeps_its_height_with_every_effect_at_every_width() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let key = keyboard.key;
    for size in WINDOWS {
        let mut app = app_in(size, &keyboard, true);
        app.scroll_and_click(app.strings().effect);
        let height = app.page_height();
        for kind in EffectKind::ALL {
            let effect = LightEffect {
                kind,
                ..LightEffect::default()
            };
            app.worker(Msg::ChangeControl(key, ControlChange::Effect(effect)));
            assert_eq!(app.page_height(), height, "{kind:?}, {size:?}");
        }
        // The other views end below their last row.
        for view in [LightsView::Colors, LightsView::Indicators] {
            app.worker(Msg::ShowLights(view));
            assert!(app.page_height() < height, "{view:?}, {size:?}");
        }
    }
}

/// Returns where the last control of the page ends, from the top of the page.
fn controls_end(app: &TestApp) -> f32 {
    let regions = app.program.root().regions();
    let page = regions.last().expect("the page scrolls");
    let ids = page.clickable_ids().into_iter();
    let ends = ids.filter_map(|id| Some(page.find(id)?.rect().bottom()));
    ends.fold(0.0, f32::max) - page.children()[0].rect().y
}

#[test]
fn keyboard_effect_controls_never_end_lower_because_the_page_is_wider() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let mut app = app_in(WINDOW_SIZE, &keyboard, true);
    app.click(app.strings().effect);
    let wave = "wave two right 2".parse().unwrap();
    app.worker(Msg::ChangeControl(
        keyboard.key,
        ControlChange::Effect(wave),
    ));
    let normal = controls_end(&app);

    for width in (1100..2600_u16).step_by(20) {
        for height in (520..1440_u16).step_by(40) {
            let size = room_in(Size::new(f32::from(width), f32::from(height)));
            app.program.resize(size, &mut app.canvas);
            let end = controls_end(&app);
            assert!(end <= normal, "{size:?}: {end} instead of {normal}");
        }
    }
}

#[test]
fn window_that_gets_wider_keeps_the_picked_keys_and_the_focus_on_the_drawing() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let mut app = app_in(WINDOW_SIZE, &keyboard, true);
    let map = app.clickables("W")[0].0;
    app.click("W");
    app.focus_element(map);
    let picked = app.model().selection.clone();
    for width in (1300..1420_u16).chain((1300..1420).rev()) {
        let size = Size::new(f32::from(width), 784.0);
        app.program.resize(size, &mut app.canvas);

        assert_eq!(app.model().selection, picked);
        assert!(app.has_focus(app.clickables("W")[0].0), "{width}");
    }
}

#[test]
fn window_that_gets_wider_keeps_the_focus_the_choice_and_an_open_explanation() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let mut app = app_in(WINDOW_SIZE, &keyboard, true);
    app.click(app.strings().effect);
    // Only the sign of the chosen effect is a stop of the Tab key.
    app.worker(choose_effect(keyboard.key, EffectKind::Fire));
    app.effects();
    let topic = HelpTopic::Effect(EffectKind::Fire);
    let sign = Msg::ToggleHelp(topic);
    app.focus(|msg| *msg == sign);

    for width in (1100..2560_u16).step_by(20) {
        let size = Size::new(f32::from(width), 1100.0);
        app.program.resize(size, &mut app.canvas);

        let root = app.program.root();
        let mut ids = root.clickable_ids().into_iter();
        let id = ids.find(|&id| root.message(id) == Some(&sign)).unwrap();
        assert!(app.has_focus(id), "{width}");
    }
    app.key(Key::Activate);
    let shown = explanation(&app);
    assert!(shown.is_some());
    for width in (1100..2560_u16).step_by(20).rev() {
        let size = Size::new(f32::from(width), 1100.0);
        app.program.resize(size, &mut app.canvas);

        assert_eq!(explanation(&app), shown, "{width}");
    }
    assert_eq!(app.effects(), Vec::new());
}

/// Starts the app with the K100 RGB under control, of which a program can run
/// only the lights and what `can` says.
fn app_with_control(can: ControlCapabilities, layout: &'static KeyboardLayout) -> TestApp {
    let mut keyboard = devices_in(SampleState::Keyboard).remove(0);
    keyboard.control = Some(can);
    keyboard.layout = Some(layout);
    let key = keyboard.key;
    let mut app = TestApp::new(vec![keyboard]);
    app.worker(Msg::ChangeControl(key, ControlChange::Enabled(true)));
    app
}

#[test]
fn effects_that_follow_keys_need_a_keyboard_that_reports_them() {
    let shown = |typing| {
        let can = ControlCapabilities {
            typing,
            ..EVERYTHING
        };
        let mut app = app_with_control(can, &mygearpanel_devices::K100_LAYOUT);
        app.worker(Msg::ShowLights(LightsView::Effect));
        app.worker(effects_box::show_all(true));
        let strings = app.strings();
        let of_keys = [
            strings.effect_key_glow,
            strings.effect_ripple,
            strings.effect_sparks,
            strings.effect_heat_map,
        ];
        let others = [
            strings.effect_static,
            strings.effect_breathing,
            strings.effect_color_cycle,
            strings.effect_wave,
            strings.effect_rain,
            strings.effect_sweep,
            strings.effect_spiral,
            strings.effect_twinkle,
            strings.effect_fire,
            strings.effect_aurora,
            strings.effect_gradient,
            strings.effect_music,
        ];
        let count = |names: &[&str]| names.iter().filter(|name| app.shows(name)).count();
        (count(&of_keys), count(&others))
    };

    assert_eq!(shown(true), (4, 12));
    assert_eq!(shown(false), (0, 12));
}

#[test]
fn indicators_show_only_where_they_work() {
    let k100 = &mygearpanel_devices::K100_LAYOUT;
    let lights = app_with_control(LIGHTS_ALONE, k100);
    let strings = lights.strings();
    assert!(lights.shows(strings.effect_colors));
    assert!(!lights.shows(strings.indicators));

    let typing = ControlCapabilities {
        typing: true,
        ..LIGHTS_ALONE
    };
    let mut app = app_with_control(typing, k100);
    assert!(app.shows(strings.indicators));
    app.worker(Msg::ShowLights(LightsView::Indicators));
    assert!(app.shows("Caps Lock"));
    assert!(!app.shows(strings.shortcut_lock));

    // The lock works, but no key of this layout can show it.
    let no_typing = ControlCapabilities {
        typing: false,
        ..EVERYTHING
    };
    let without_lock_button = apex_pro().layout.unwrap();
    assert_eq!(without_lock_button.lock_button, None);
    assert!(!app_with_control(no_typing, without_lock_button).shows(strings.indicators));
}

#[test]
fn shortcut_lock_is_offered_only_where_it_works() {
    let is_offered = |shortcut_lock| {
        let can = ControlCapabilities {
            shortcut_lock,
            ..EVERYTHING
        };
        let mut app = app_with_control(can, &mygearpanel_devices::K100_LAYOUT);
        app.worker(Msg::SelectTab(1));
        app.worker(pick_key(4));
        app.worker(Msg::Keys(KeysMsg::Open(ActionKind::Keyboard)));
        assert!(app.shows(app.strings().next_profile));
        let as_function = app.shows(app.strings().shortcut_lock);
        // The button with the padlock.
        app.worker(pick_key(114));
        (as_function, app.shows(app.strings().shortcut_lock))
    };

    assert_eq!(is_offered(true), (true, true));
    assert_eq!(is_offered(false), (false, false));
}

/// Returns the app with the keyboard that computes its `light` itself, in a
/// window where nothing has to be scrolled.
fn app_with_light(light: &str) -> TestApp {
    app_in(LARGE_WINDOW, &keyboard_with_light(light), false)
}

/// Returns the light that the app asked for since the last call, if it did.
fn asked_light(app: &mut TestApp) -> Option<String> {
    let mut effects = app.effects().into_iter();
    let effect = effects.next()?;
    assert_eq!(effects.next(), None, "more than one change");
    match effect {
        Effect::ApplySetting(_, Setting::StoredLight(light))
        | Effect::SaveAndApply(_, Setting::StoredLight(light)) => Some(light.to_string()),
        other => panic!("unexpected work: {other:?}"),
    }
}

/// Returns every light that a control of the page can ask for now.
fn offered_lights(app: &TestApp) -> Vec<StoredLight> {
    let root = app.program.root();
    let moves = [
        Adjust::First,
        Adjust::Last,
        Adjust::Step(1),
        Adjust::Step(-1),
        Adjust::To(0.5),
    ];
    let arrows = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let sent = root.clickable_ids().into_iter().flat_map(|id| {
        let adjusted = moves.map(|adjust| root.adjustment(id, adjust));
        let picked = arrows.map(|(right, down)| root.pick(id, Pick::Move(right, down)));
        root.message(id)
            .cloned()
            .into_iter()
            .chain(adjusted.into_iter().chain(picked).flatten())
    });
    sent.filter_map(|msg| match msg {
        Msg::ChooseLight(_, light) => Some(light),
        // Which light a color makes is up to the app.
        Msg::PickColor { .. } => match app::update(&mut app.model().clone(), msg) {
            Effect::ApplySetting(_, Setting::StoredLight(light)) => Some(light),
            _ => None,
        },
        _ => None,
    })
    .collect()
}

/// Tells whether `msg` is for a click on the ready color `color`.
fn is_color(msg: &Msg, color: RgbColor) -> bool {
    matches!(msg, Msg::PickColor { color: Picked::Exact(picked), .. } if *picked == color)
}

/// Tells whether the code of a color is on the page.
fn shows_code(app: &TestApp) -> bool {
    app.texts().iter().any(|text| text.starts_with('#'))
}

/// Clicks the ready color `color` of the page.
fn click_color(app: &mut TestApp, color: RgbColor) {
    let root = app.program.root();
    let mut ids = root.clickable_ids().into_iter();
    let id = ids.find(|&id| root.message(id).is_some_and(|msg| is_color(msg, color)));
    let at = root.find(id.expect("the color is there")).unwrap().rect();
    app.click_at(at.center());
}

const RED: RgbColor = RgbColor::new(0xFF, 0x00, 0x00);

/// Returns the message that the keyboard did not take the last light.
fn refused_light() -> Msg {
    Msg::ApplyFailed(DeviceFailure {
        device: keyboard_with_light("on static 100 3 - rainbow").key,
        action: FailedAction::Apply,
        setting: Some(SettingKind::StoredLight),
        reason: FailureReason::TimedOut,
    })
}

#[test]
fn stored_light_is_chosen_with_every_control() {
    let mut app = app_with_light("on wave 100 3 right rainbow");
    let strings = app.strings();

    // Another effect has its usual direction and keeps the rest.
    app.click(strings.direction_left);
    let expected = Some("on wave 100 3 left rainbow".to_owned());
    assert_eq!(asked_light(&mut app), expected);
    app.click(strings.effect_tilt);
    let expected = Some("on tilt 100 3 right rainbow".to_owned());
    assert_eq!(asked_light(&mut app), expected);

    app.click(strings.stored_one_color);
    let expected = Some("on tilt 100 3 right 00ccff".to_owned());
    assert_eq!(asked_light(&mut app), expected);
    click_color(&mut app, RED);
    let expected = Some("on tilt 100 3 right ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);
    app.click(strings.wave_rainbow);
    let expected = Some("on tilt 100 3 right rainbow".to_owned());
    assert_eq!(asked_light(&mut app), expected);
    // The way back leads to the last color.
    app.click(strings.stored_one_color);
    let expected = Some("on tilt 100 3 right ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);

    // Brightness and speed.
    assert_eq!(app.sliders().len(), 2);
    for (slider, fraction, expected) in [
        (0, 0.4, "on tilt 50 3 right ff0000"),
        (1, 0.9, "on tilt 50 5 right ff0000"),
    ] {
        app.press_slider(slider, fraction);
        assert_eq!(asked_light(&mut app), None, "sent before it is let go");
        app.release_slider(slider, fraction);
        assert_eq!(asked_light(&mut app).as_deref(), Some(expected));
    }
}

#[test]
fn stored_light_that_is_shown_already_is_not_sent_again() {
    let mut app = app_with_light("on wave 100 3 right ff0000");
    let strings = app.strings();

    for name in [
        strings.effect_wave,
        strings.direction_right,
        strings.stored_one_color,
    ] {
        app.click(name);
        assert_eq!(asked_light(&mut app), None, "{name}");
    }
    click_color(&mut app, RED);
    assert_eq!(asked_light(&mut app), None, "its color");

    // The color of an effect without one says nothing.
    let mut app = app_with_light("on color_cycle 100 3 - unknown");
    app.click(strings.effect_color_cycle);
    assert_eq!(asked_light(&mut app), None);
}

#[test]
fn stored_light_changes_once_while_a_key_is_held() {
    let mut app = app_with_light("on wave 50 3 right 000000");
    for (slider, expected) in [
        (0, "on wave 75 3 right 000000"),
        (1, "on wave 75 4 right 000000"),
    ] {
        app.focus_element(app.sliders()[slider]);
        app.key(Key::Right);
        for _ in 0..5 {
            app.event(InputEvent::KeyRepeat(Key::Right));
        }

        assert_eq!(asked_light(&mut app).as_deref(), Some(expected));
    }
    // The brightness, and red after the code of the color.
    for (field, expected) in [
        (0, "on wave 100 4 right 000000"),
        (2, "on wave 100 4 right 010000"),
    ] {
        app.click_field(field);
        app.key(Key::Up);
        for _ in 0..5 {
            app.event(InputEvent::KeyRepeat(Key::Up));
        }

        assert_eq!(asked_light(&mut app).as_deref(), Some(expected));
    }
}

#[test]
fn stored_light_is_sent_once_while_enter_or_space_is_held() {
    let strings = Language::English.strings();
    let shown = "on tilt 100 3 right 00ccff";
    let color = |light: &StoredLight| light.color == StoredColor::One(RED);
    let tile = |light: &StoredLight| light.effect == Some(StoredEffect::Stars);
    let direction = |light: &StoredLight| light.direction == Some(Direction::Left);
    let rainbow = |light: &StoredLight| light.color == StoredColor::Rainbow;
    let controls: [&dyn Fn(&StoredLight) -> bool; 4] = [&color, &tile, &direction, &rainbow];
    for key in [Key::Activate, Key::Space] {
        for (index, is_wanted) in controls.into_iter().enumerate() {
            let mut app = app_with_light(shown);
            app.focus(|msg| match msg {
                Msg::ChooseLight(_, light) => is_wanted(light),
                Msg::PickColor {
                    color: Picked::Exact(color),
                    ..
                } => is_wanted(&StoredLight {
                    color: StoredColor::One(*color),
                    ..shown.parse().unwrap()
                }),
                _ => false,
            });
            app.key(key);
            for _ in 0..3 {
                app.event(InputEvent::KeyRepeat(key));
            }
            assert!(asked_light(&mut app).is_some(), "control {index}, {key:?}");

            // Not even when the keyboard refuses it while the key is held.
            app.worker(refused_light());
            app.event(InputEvent::KeyRepeat(key));
            assert_eq!(asked_light(&mut app), None, "control {index}, {key:?}");
            assert!(app.shows(strings.effect_direction), "the old light is back");

            // The next press counts again.
            app.key(key);
            assert!(asked_light(&mut app).is_some(), "control {index}, {key:?}");
        }
    }
}

#[test]
fn colors_of_a_keyboard_that_a_program_lights_follow_a_held_key() {
    let keyboard = devices_in(SampleState::Keyboard).remove(0);
    let mut app = app_in(LARGE_WINDOW, &keyboard, true);
    app.effects();
    app.focus(|msg| is_color(msg, RED));
    app.key(Key::Activate);
    app.event(InputEvent::KeyRepeat(Key::Activate));

    // The second one changes nothing, but it is not held back.
    assert_eq!(app.effects.borrow().len(), 2);
}

#[test]
fn stored_light_is_off_only_for_a_typed_0() {
    for (typed, expected) in [
        ("0", "off wave 75 3 right rainbow"),
        ("1", "on wave 25 3 right rainbow"),
        ("9", "on wave 25 3 right rainbow"),
        ("37", "on wave 25 3 right rainbow"),
        ("38", "on wave 50 3 right rainbow"),
        ("999", "on wave 100 3 right rainbow"),
    ] {
        let mut app = app_with_light("on wave 75 3 right rainbow");
        app.click_field(0);
        app.type_text(typed);
        assert_eq!(asked_light(&mut app), None, "sent while it is typed");
        app.key(Key::Activate);

        assert_eq!(asked_light(&mut app).as_deref(), Some(expected), "{typed}");
    }
}

#[test]
fn level_of_a_headset_that_is_typed_goes_to_the_nearest_one_also_to_0() {
    let mut app = TestApp::new(devices_in(SampleState::HeadsetSimple));
    app.click(app.strings().microphone);
    for (typed, expected) in [("5", 0), ("10", 14)] {
        app.click_field(0);
        app.type_text(typed);
        app.key(Key::Activate);

        let level = Level::new(expected).unwrap();
        let setting = Setting::Headset(HeadsetSetting::MicSensitivity(level));
        let effects = app.effects();
        assert!(
            matches!(effects[..], [Effect::ApplySetting(_, sent)] if sent == setting),
            "{typed}: {effects:?}"
        );
    }
}

#[test]
fn stored_light_keeps_the_color_that_was_asked_when_an_older_report_arrives() {
    let blue = "on wave 100 3 right 0050ff";
    let mut app = app_with_light(blue);
    let strings = app.strings();
    click_color(&mut app, RED);
    app.worker(Msg::DevicesChanged(vec![keyboard_with_light(blue)]));
    app.click(strings.wave_rainbow);
    app.effects();

    app.click(strings.stored_one_color);

    let expected = Some("on wave 100 3 right ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);
    // Once nothing is asked for, a report tells the last color.
    app.worker(Msg::DevicesChanged(vec![keyboard_with_light(
        "on wave 100 3 right ff0000",
    )]));
    app.worker(Msg::DevicesChanged(vec![keyboard_with_light(blue)]));
    app.click(strings.wave_rainbow);
    app.effects();
    app.click(strings.stored_one_color);
    assert_eq!(asked_light(&mut app).as_deref(), Some(blue));
}

#[test]
fn stored_light_asks_for_a_color_when_another_one_was_refused() {
    let mut app = app_with_light("on wave 100 3 right 0050ff");
    let strings = app.strings();
    click_color(&mut app, RED);
    app.effects();

    // The worker does not know which of the two the keyboard shows now.
    app.worker(refused_light());
    app.worker(Msg::DevicesChanged(vec![keyboard_with_light(
        "on wave 100 3 right unknown",
    )]));

    assert!(app.shows(strings.stored_color_unknown) && app.shows(strings.dismiss));
    assert_eq!(app.sliders(), []);
    assert_eq!(app.clickables(strings.effect_static), []);
    assert_eq!(app.effects(), []);
    click_color(&mut app, RED);
    let expected = Some("on wave 100 3 right ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);
    assert!(!app.shows(strings.stored_color_unknown));
}

#[test]
fn stored_light_shows_the_second_of_two_quick_changes() {
    let mut app = app_with_light("on wave 100 3 right rainbow");
    let strings = app.strings();
    let key = keyboard_with_light("on wave 100 3 right rainbow").key;
    app.click(strings.direction_left);
    let first = asked_light(&mut app).unwrap();
    app.click(strings.effect_static);
    let second = asked_light(&mut app).unwrap();

    let taken = Setting::StoredLight(first.parse().unwrap());
    app.worker(Msg::SettingTaken(key, taken));
    app.worker(Msg::DevicesChanged(vec![keyboard_with_light(&first)]));

    assert!(!app.shows(strings.effect_speed), "still the second one");
    app.click(strings.effect_static);
    assert_eq!(asked_light(&mut app), None);
    // Only a report ends it.
    app.worker(Msg::DevicesChanged(vec![keyboard_with_light(&second)]));
    app.worker(Msg::DevicesChanged(vec![keyboard_with_light(&first)]));
    assert!(app.shows(strings.effect_speed));
}

#[test]
fn stored_light_shows_only_the_options_of_its_effect() {
    let strings = Language::English.strings();
    for (light, speed, direction, colors, one_color) in [
        ("on static 100 3 - rainbow", false, false, true, false),
        ("on static 100 3 - ff0000", false, false, true, true),
        ("on breathing 100 3 - rainbow", true, false, true, false),
        ("on color_cycle 100 3 - ff0000", true, false, false, false),
        ("on curtain 100 3 down ff0000", true, true, true, true),
        ("on key_colors 100 3 - ff0000", false, false, false, false),
        ("on - 100 3 - ff0000", false, false, true, true),
    ] {
        let mut app = app_with_light(light);
        app.worker(Msg::ShowLights(LightsView::Effect));

        assert!(app.shows("Brightness (%)"), "{light}");
        assert_eq!(app.shows(strings.effect_speed), speed, "{light}");
        assert_eq!(app.shows(strings.effect_direction), direction, "{light}");
        // The view beside it has the same name.
        let names = app.texts();
        let names = names.iter().filter(|text| **text == strings.effect_colors);
        assert_eq!(names.count(), 1 + usize::from(colors), "{light}");
        assert_eq!(app.shows(strings.lighting_presets), one_color, "{light}");
        assert_eq!(shows_code(&app), one_color, "{light}");
    }
}

#[test]
fn stored_light_names_its_directions_as_they_look() {
    let strings = Language::English.strings();
    for (light, names) in [
        (
            "on rotating 100 3 right rainbow",
            [
                strings.direction_counterclockwise,
                strings.direction_clockwise,
            ],
        ),
        (
            "on curtain 100 3 down rainbow",
            [strings.direction_down, strings.direction_up],
        ),
    ] {
        let mut app = app_with_light(light);
        app.click(names[0]);
        assert_eq!(asked_light(&mut app), None, "{light}: the usual one");
        app.click(names[1]);
        assert!(asked_light(&mut app).is_some(), "{light}");
        assert!(!app.shows(strings.direction_right));
    }
}

#[test]
fn stored_light_of_an_unknown_color_asks_for_one_and_sends_nothing_else() {
    let mut app = app_with_light("on breathing 100 3 - unknown");
    let strings = app.strings();

    assert!(app.shows(strings.stored_color_unknown));
    for name in [strings.effect_wave, strings.effect_breathing] {
        assert_eq!(app.clickables(name), [], "{name}");
    }
    assert_eq!(app.sliders(), [], "brightness and speed");
    // Nothing that can be sent changes more than the color.
    for light in offered_lights(&app) {
        let kept = StoredLight {
            color: StoredColor::Unknown,
            ..light
        };
        assert_eq!(kept.to_string(), "on breathing 100 3 - unknown");
    }
    assert_eq!(app.effects(), []);

    click_color(&mut app, RED);
    let expected = Some("on breathing 100 3 - ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);
    assert!(!app.shows(strings.stored_color_unknown));
    app.click(strings.effect_wave);
    let expected = Some("on wave 100 3 right ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);

    for (name, expected) in [
        (strings.wave_rainbow, "on breathing 100 3 - rainbow"),
        (strings.stored_one_color, "on breathing 100 3 - 00ccff"),
    ] {
        let mut app = app_with_light("on breathing 100 3 - unknown");
        app.click(name);
        assert_eq!(asked_light(&mut app).as_deref(), Some(expected));
    }
}

#[test]
fn stored_light_is_off_at_0_percent_and_comes_back() {
    let mut app = app_with_light("on tilt 50 4 left ff0000");
    let strings = app.strings();

    app.press_slider(0, 0.0);
    app.release_slider(0, 0.0);
    let expected = Some("off tilt 50 4 left ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);
    assert!(app.shows("0"));

    app.focus_element(app.sliders()[0]);
    app.key(Key::Right);
    let expected = Some("on tilt 25 4 left ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);

    // Any other choice switches it on too, with the brightness it had.
    for (name, expected) in [
        (strings.effect_tilt, "on tilt 50 4 left ff0000"),
        (strings.effect_snow, "on snow 50 4 - ff0000"),
        (strings.direction_right, "on tilt 50 4 right ff0000"),
        (strings.wave_rainbow, "on tilt 50 4 left rainbow"),
    ] {
        let mut app = app_with_light("off tilt 50 4 left ff0000");
        app.click(name);
        assert_eq!(asked_light(&mut app).as_deref(), Some(expected));
    }
    // So does the speed, also the one it had.
    for (fraction, expected) in [
        (0.7, "on tilt 50 4 left ff0000"),
        (0.1, "on tilt 50 1 left ff0000"),
    ] {
        let mut app = app_with_light("off tilt 50 4 left ff0000");
        app.press_slider(1, fraction);
        app.release_slider(1, fraction);
        assert_eq!(asked_light(&mut app).as_deref(), Some(expected));
    }
    // While it is on, the speed it has changes nothing.
    let mut app = app_with_light("on tilt 50 4 left ff0000");
    app.press_slider(1, 0.7);
    app.release_slider(1, 0.7);
    assert_eq!(asked_light(&mut app), None);
}

#[test]
fn stored_light_that_was_never_known_comes_back_as_a_rainbow_wave() {
    for color in ["unknown", "rainbow", "ff0000"] {
        let light = format!("off - 100 3 - {color}");
        let mut app = app_with_light(&light);
        assert!(!app.shows(app.strings().stored_color_unknown));
        app.focus_element(app.sliders()[0]);
        app.key(Key::PageUp);
        let expected = Some("on wave 50 3 right rainbow".to_owned());
        assert_eq!(asked_light(&mut app), expected, "{light}");

        // A color without an effect stands still.
        let mut app = app_with_light(&light);
        app.click(app.strings().stored_one_color);
        let asked = asked_light(&mut app).unwrap();
        assert!(asked.starts_with("on static 100 3 - "), "{asked}");
    }
}

#[test]
fn stored_light_with_key_colors_is_dimmed_without_leaving_them() {
    let mut app = app_with_light("on key_colors 50 3 - unknown");
    let strings = app.strings();
    app.click(strings.effect);
    assert!(app.shows(strings.stored_key_colors));
    let accent = app.program.theme().colors.accent;
    let width = app.program.theme().metrics.focus_width;
    let has_outline = |app: &TestApp| {
        app.painted().calls().iter().any(
            |call| matches!(call, DrawCall::StrokeRect { stroke, .. } if stroke.color == accent && (stroke.width - width).abs() < 0.1),
        )
    };
    assert!(!has_outline(&app), "no tile is chosen");

    app.focus_element(app.sliders()[0]);
    app.key(Key::Left);
    let expected = Some("on key_colors 25 3 - rainbow".to_owned());
    assert_eq!(asked_light(&mut app), expected);

    app.click(strings.effect_curtain);
    let expected = Some("on curtain 25 3 down rainbow".to_owned());
    assert_eq!(asked_light(&mut app), expected);
    assert!(has_outline(&app) && !app.shows(strings.stored_key_colors));
}

#[test]
fn stored_light_that_the_app_does_not_know_can_be_replaced() {
    let mut app = app_with_light("on - 50 3 - unknown");
    let strings = app.strings();
    assert!(app.shows(strings.stored_light_unknown));
    assert_eq!(app.sliders(), [], "the brightness needs an effect");

    app.click(strings.effect_stars);
    let expected = Some("on stars 50 3 - rainbow".to_owned());
    assert_eq!(asked_light(&mut app), expected);

    let mut app = app_with_light("on - 50 3 - unknown");
    click_color(&mut app, RED);
    let expected = Some("on static 50 3 - ff0000".to_owned());
    assert_eq!(asked_light(&mut app), expected);
}

#[test]
fn every_light_that_can_be_read_offers_only_lights_that_can_be_sent() {
    let mut modes = vec![(Some(StoredEffect::KeyColors), None), (None, None)];
    for options in ONIONITE_LIGHT.effects {
        if options.directions.is_empty() {
            modes.push((Some(options.effect), None));
        }
        let directions = options.directions.iter();
        modes.extend(directions.map(|&direction| (Some(options.effect), Some(direction))));
    }
    // The ends, where a step stays inside, and the middle.
    let levels = [
        (25, LightSpeed::ALL[0]),
        (50, LightSpeed::DEFAULT),
        (100, LightSpeed::ALL[4]),
    ];
    for (effect, direction) in modes {
        for (is_on, (percent, speed)) in [true, false]
            .into_iter()
            .flat_map(|is_on| levels.map(|level| (is_on, level)))
        {
            for color in [
                StoredColor::Unknown,
                StoredColor::Rainbow,
                StoredColor::One(RED),
            ] {
                offers_only_what_can_be_sent(StoredLight {
                    is_on,
                    effect,
                    brightness: Brightness::new(percent).unwrap(),
                    speed,
                    direction,
                    color,
                });
            }
        }
    }
}

/// Checks everything that the page of a keyboard with this `light` can send.
fn offers_only_what_can_be_sent(light: StoredLight) {
    let app = app_with_light(&light.to_string());

    let offered = offered_lights(&app);

    assert!(!offered.is_empty(), "{light}");
    for sent in offered {
        let result = ONIONITE_LIGHT.check(sent);
        assert!(result.is_ok(), "{light} offers {sent}: {result:?}");
        assert_ne!(sent.color, StoredColor::Unknown, "{light}");
    }
}

#[test]
fn stored_light_of_a_sleeping_keyboard_is_shown_and_cannot_be_changed() {
    for light in ["on fountain 75 3 - unknown", "on wave 75 3 right ff0000"] {
        let mut keyboard = keyboard_with_light(light);
        keyboard.connection = None;
        let mut app = TestApp::new(vec![keyboard]);
        let strings = app.strings();

        assert!(app.shows(strings.keyboard_asleep) && app.shows("75"));
        assert!(!app.shows(strings.stored_color_unknown));
        assert_eq!(offered_lights(&app), []);
        app.program.advance(Duration::from_secs(1));
        assert_eq!(app.program.next_picture(), None, "nothing moves");
    }
}

#[test]
fn keyboard_on_bluetooth_shows_its_settings_but_none_can_be_changed() {
    for language in Language::ALL {
        let state = SampleState::KeyboardLightBluetooth;
        let mut app = app_with_wireless_keyboard(state, language);
        let strings = app.strings();
        let is_noted = |app: &TestApp| app.shows(strings.keyboard_on_bluetooth);

        let connection = strings.connection_bluetooth;
        let battery = (strings.battery_level)(36, false);
        // The level alone, as under every name of a device with a battery.
        assert!(app.shows(&battery) && !app.shows(connection));
        assert!(is_noted(&app) && app.shows("100"));
        assert_eq!(offered_lights(&app), []);
        app.program.advance(Duration::from_secs(1));
        assert!(app.program.next_picture().is_some(), "its light goes on");

        app.click(strings.battery);
        assert!(!is_noted(&app) && app.shows(strings.time_left));
        assert!(app.shows(strings.charging_not_told));

        app.click(strings.device);
        assert!(is_noted(&app) && app.shows(strings.sleep));
        assert!(!app.shows(strings.charging_not_told));
        assert_eq!(app.sliders(), Vec::new());
        assert_eq!(app.clickables(strings.sleep), []);
    }
}

#[test]
fn keyboard_asleep_on_bluetooth_says_only_that_it_sleeps() {
    let mut keyboard = devices_in(SampleState::KeyboardLightBluetooth).remove(0);
    keyboard.connection = None;
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();

    for tab in [strings.lighting, strings.battery, strings.device] {
        app.click(tab);
        assert!(app.shows(strings.keyboard_asleep));
        assert!(!app.shows(strings.charging_not_told));
        assert!(!app.shows(strings.keyboard_on_bluetooth));
    }
}

#[test]
fn keyboard_that_was_not_read_before_bluetooth_shows_no_value() {
    let mut keyboard = devices_in(SampleState::KeyboardLightBluetooth).remove(0);
    keyboard.settings = Vec::new();
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();

    assert!(app.shows(strings.keyboard_on_bluetooth) && app.shows(strings.effect));
    assert_eq!(offered_lights(&app), []);
    app.click(strings.device);
    assert!(app.shows(strings.keyboard_on_bluetooth) && !app.shows(strings.sleep));
}

#[test]
fn stored_light_goes_back_when_the_keyboard_does_not_take_it() {
    let mut app = app_with_light("on wave 100 3 right ff0000");
    let strings = app.strings();
    app.click(strings.effect_static);
    assert!(!app.shows(strings.effect_speed));
    app.effects();

    app.worker(refused_light());

    assert!(app.shows(strings.effect_speed), "the wave is back");
    assert!(app.shows(strings.dismiss));
}

#[test]
fn stored_light_shows_what_was_asked_until_the_keyboard_answers() {
    let mut app = app_with_light("on wave 100 3 right rainbow");
    let strings = app.strings();
    let key = keyboard_with_light("on wave 100 3 right rainbow").key;
    let speed = |app: &TestApp| app.shows(strings.effect_speed);
    app.click(strings.effect_static);

    // An older report does not undo it.
    app.worker(Msg::DevicesChanged(vec![keyboard_with_light(
        "on wave 100 3 right rainbow",
    )]));
    assert!(!speed(&app));

    // Another light, from Fn on the keyboard, is shown after the answer.
    let taken = "on static 100 3 - rainbow".parse().unwrap();
    app.worker(Msg::SettingTaken(key, Setting::StoredLight(taken)));
    assert!(speed(&app));
    app.click(strings.effect_static);
    app.worker(Msg::DevicesChanged(vec![keyboard_with_light(
        "on static 100 3 - rainbow",
    )]));
    app.worker(Msg::DevicesChanged(vec![keyboard_with_light(
        "on snow 100 3 - rainbow",
    )]));
    assert!(speed(&app));
}

#[test]
fn stored_light_page_keeps_its_height_when_something_else_is_chosen() {
    for window in WINDOWS {
        for language in Language::ALL {
            let height = |light| {
                let mut app = app_in(window, &keyboard_with_light(light), false);
                app.worker(Msg::SetLanguage(language));
                app.page_height()
            };
            let tallest = height("on wave 100 3 right ff0000");

            for light in [
                "on wave 100 3 right rainbow",
                "on static 100 3 - ff0000",
                "on color_cycle 100 3 - rainbow",
                "off wave 100 3 right rainbow",
            ] {
                assert_eq!(height(light), tallest, "{light}, {language:?}, {window:?}");
            }
        }
    }
}

#[test]
fn stored_light_moves_on_the_drawing_only_where_something_moves() {
    for (light, moves) in [
        ("on wave 100 3 right rainbow", true),
        ("on launch 100 3 - ff0000", true),
        ("on breathing 100 3 - unknown", true),
        ("on static 100 3 - ff0000", false),
        ("off launch 100 3 - ff0000", false),
        ("on key_colors 100 3 - ff0000", false),
        ("on - 100 3 - ff0000", false),
    ] {
        let mut app = app_with_light(light);
        app.program.advance(Duration::from_secs(1));

        assert_eq!(app.program.next_picture().is_some(), moves, "{light}");
    }
}

#[test]
fn lights_only_keyboard_keeps_static_and_onboard_until_taken_over() {
    let mut keyboard = apex_pro_controlled();
    keyboard.settings.clear();
    let mut app = TestApp::new(vec![keyboard]);
    let strings = app.strings();

    // Uncontrolled: take-over card plus onboard/static lighting below it.
    assert!(app.shows(strings.keyboard_in_control));
    assert!(app.shows(strings.take_control));
    assert!(app.shows(strings.lighting_onboard));
    assert!(app.shows(strings.lighting_static));
    assert!(!app.shows(strings.keys));
    assert!(app.shows(strings.display));
    assert!(app.shows(strings.device));
    // "The keyboard controls itself." appears only once (in the take-over card).
    let in_control_count = app
        .texts()
        .into_iter()
        .filter(|text| text == strings.keyboard_in_control)
        .count();
    assert_eq!(in_control_count, 1);

    // Control help on take-over card uses the lights-only text.
    app.worker(Msg::ToggleHelp(HelpTopic::Control));
    assert!(app.shows(strings.controlled_by_lights_hint));
    assert!(!app.shows(strings.controlled_by_hint));
    app.worker(Msg::ToggleHelp(HelpTopic::Control));

    // Taking control switches to per-key colors with brightness slider even when
    // brightness was never reported by the keyboard.
    app.click(strings.take_control);
    assert!(app.shows("WASD"));
    assert!(app.shows(strings.group_letters));
    assert!(app.shows(strings.group_arrows));
    assert!(app.shows(strings.group_function_keys));
    assert!(app.shows(strings.group_digits));
    assert!(!app.shows(strings.g_keys));
    assert!(!app.shows(strings.group_edge));
    assert!(app.shows(&format!("{} (%)", strings.lighting_brightness)));
    assert_eq!(app.sliders().len(), 1);
    assert!(app.shows(strings.effect_colors));
    assert!(app.shows(strings.effect));
    assert!(!app.shows(strings.indicators));
    assert!(app.shows(strings.profile));

    // Effects view shows the 12 non-typing effects, no edge row, and the lights-only help.
    app.click(strings.effect);
    assert!(!app.shows(strings.edge_lights));
    assert!(!app.shows(strings.effect_key_glow));
    assert!(!app.shows(strings.effect_ripple));
    assert!(!app.shows(strings.effect_heat_map));
    assert!(!app.shows(strings.effect_sparks));
    assert!(app.shows(strings.effect_wave));
    assert!(app.shows(strings.effect_music));
    // They fit in the first rows, so nothing is there to show more or to find one.
    assert!(!app.shows(&(strings.effects_show_all)(12)));
    assert!(!app.shows(strings.effects_search));
    app.worker(Msg::ToggleHelp(HelpTopic::Effects));
    let shown_help = app.texts().join("\n");
    assert!(shown_help.contains("the note means the sound"));
    assert!(!shown_help.contains("small keyboard"));

    // Device tab lets the user switch back and shows the lights-only control help.
    app.click(strings.device);
    assert!(app.shows(strings.controlled_by));
    app.worker(Msg::ToggleHelp(HelpTopic::Control));
    assert!(app.shows(strings.controlled_by_lights_hint));
    assert!(!app.shows(strings.controlled_by_hint));

    app.click(strings.controlled_by_keyboard);
    app.click(strings.lighting);
    assert!(app.shows(strings.take_control));
    assert!(app.shows(strings.lighting_onboard));
}

#[test]
fn head_of_a_headset_with_a_low_battery_and_a_muted_microphone_shows_both_badges() {
    for language in Language::ALL {
        let state = SampleState::HeadsetAttention;
        let percent = devices_in(state)[0].battery.expect("a battery").percent;
        let mut app = app_with_wireless_keyboard(state, language);
        app.program.resize(WINDOW_MIN_SIZE, &mut app.canvas);
        let strings = app.strings();
        let low = (strings.low_battery_badge)(percent);
        // The one beside the name; the card of the microphone has one of its own.
        let place = |app: &TestApp, text: &str| {
            app.painted().calls().iter().find_map(|call| match call {
                DrawCall::Text {
                    text: shown, rect, ..
                } if shown == text => Some(*rect),
                _ => None,
            })
        };

        let badges = [low.as_str(), strings.mic_muted].map(|badge| {
            place(&app, badge).unwrap_or_else(|| panic!("{badge}: {:?}", app.texts()))
        });

        assert_eq!(badges[0].y, badges[1].y, "{badges:?}");
        assert!(badges[0].right() < badges[1].x, "{badges:?}");
        assert!(badges[1].right() <= WINDOW_MIN_SIZE.width, "{badges:?}");
        // The level stands in the bar alone.
        let level = (strings.battery_level)(percent, false);
        let bar = Theme::dark().metrics.sidebar_width;
        let painted = app.painted();
        let levels = painted.calls().iter().filter_map(|call| match call {
            DrawCall::Text { text, rect, .. } if *text == level => Some(rect.right()),
            _ => None,
        });
        let levels: Vec<f32> = levels.collect();
        assert!(!levels.is_empty(), "the level in the bar");
        assert!(levels.iter().all(|&right| right <= bar), "{levels:?}");
    }
}
