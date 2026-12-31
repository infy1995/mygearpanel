//! A battery from the driver to the user: the device worker measures it, the app
//! notifies, and the Battery tab shows what follows from it.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mygearpanel_app::battery_view::BatteryView;
use mygearpanel_app::devices::{Command, Environment, VendorApp, WaitOutcome, Worker};
use mygearpanel_app::settings_store::SettingsStore;
use mygearpanel_core::{
    Battery, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, DeviceKind, Error, Result,
    WaitHandle,
};

use super::*;

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
/// 2026-12-29, a Tuesday, 20:00.
const START: u64 = 20_816 * DAY + 20 * HOUR;
const KEY: DeviceKey = DeviceKey::new(0x1234, 0x5678);
const NAME: &str = "Headset";

/// What the headset tells next; its driver takes it.
type Events = Arc<Mutex<VecDeque<DeviceEvent>>>;

struct Headset {
    info: DeviceInfo,
    first: Battery,
    events: Events,
}

impl Device for Headset {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &[]
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        Err(Error::UnsupportedSetting(setting.kind()))
    }

    fn connection(&self) -> Connection {
        Connection::Wireless
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            dpi: None,
            polling_rates: Vec::new(),
            battery: true,
            oled: None,
            lighting: None,
            key_pairs: None,
            debounce_levels: None,
            stored_keys: None,
            level_steps: Vec::new(),
            equalizers: Vec::new(),
        })
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        Err(Error::UnsupportedSetting(kind))
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        Ok(Some(self.first))
    }

    fn poll_event(&mut self, _timeout: Duration) -> Result<Option<DeviceEvent>> {
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(events.pop_front())
    }
}

/// Finds the headset once. Its clock is the one of the test.
struct Desk {
    headset: Option<Headset>,
    time: Arc<Mutex<u64>>,
}

impl Environment for Desk {
    fn discover(
        &mut self,
        _skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
        _note: &mut dyn FnMut(String),
        _unsupported: &mut dyn FnMut(String),
    ) -> Vec<Box<dyn Device + Send>> {
        let found = self.headset.take().into_iter();
        found
            .map(|it| Box::new(it) as Box<dyn Device + Send>)
            .collect()
    }

    fn watch_vendor_apps(&mut self) -> Vec<(VendorApp, Option<WaitHandle>)> {
        Vec::new()
    }

    fn wait(&mut self, _handles: &[WaitHandle], _timeout: Option<Duration>) -> WaitOutcome {
        WaitOutcome::Timeout
    }

    fn unix_time(&self) -> u64 {
        *self.time.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn local_time(&self, unix: u64) -> u64 {
        unix
    }

    fn awake_time(&self) -> Option<Duration> {
        None
    }
}

/// The window and the worker behind it.
struct Run {
    app: TestApp,
    worker: Worker<Desk, Box<dyn FnMut(Msg) -> bool>>,
    commands: Sender<Command>,
    receiver: Receiver<Command>,
    messages: Receiver<Msg>,
    events: Events,
    time: Arc<Mutex<u64>>,
    start: Instant,
    /// Seconds since the start.
    passed: u64,
}

impl Run {
    /// Starts the app with a headset at `percent`.
    fn start(percent: u8, charging: bool) -> Result<Self> {
        let events = Events::default();
        let time = Arc::new(Mutex::new(START));
        let headset = Headset {
            info: DeviceInfo {
                vendor_id: 0x1234,
                product_id: 0x5678,
                name: NAME.to_owned(),
                kind: DeviceKind::Headset,
            },
            first: Battery::new(percent, charging)?,
            events: Arc::clone(&events),
        };
        let desk = Desk {
            headset: Some(headset),
            time: Arc::clone(&time),
        };
        let (sink, messages) = mpsc::channel();
        let send: Box<dyn FnMut(Msg) -> bool> = Box::new(move |msg| sink.send(msg).is_ok());
        let mut worker = Worker::new(desk, send, SettingsStore::default(), None);
        let start = Instant::now();
        worker.start(start);
        let (commands, receiver) = mpsc::channel();
        let mut run = Self {
            app: TestApp::new(Vec::new()),
            worker,
            commands,
            receiver,
            messages,
            events,
            time,
            start,
            passed: 0,
        };
        run.after(0);
        Ok(run)
    }

    /// Lets `seconds` pass and the worker and the app do their work.
    fn after(&mut self, seconds: u64) {
        self.passed += seconds;
        *self.time.lock().unwrap_or_else(PoisonError::into_inner) = START + self.passed;
        let now = self.start + Duration::from_secs(self.passed);
        assert!(self.worker.turn(&self.receiver, now));
        for msg in self.messages.try_iter() {
            self.app.worker(msg);
        }
    }

    fn tell(&mut self, seconds: u64, event: DeviceEvent) {
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        events.push_back(event);
        drop(events);
        self.after(seconds);
    }

    /// Lets the headset tell its level after `seconds`.
    fn level(&mut self, seconds: u64, percent: u8, charging: bool) -> Result<()> {
        let battery = Battery::new(percent, charging)?;
        self.tell(seconds, DeviceEvent::Battery(battery));
        Ok(())
    }

    /// Opens the Battery tab, which the worker tells the past.
    fn open_battery(&mut self) {
        let battery = self.app.strings().battery;
        if !self.app.clickables(battery).is_empty() {
            self.app.click(battery);
        }
        assert!(
            self.commands
                .send(Command::SetBatteryInView(Some(KEY)))
                .is_ok()
        );
        self.after(0);
    }

    /// Returns the bodies of the notifications since the last call.
    fn notifications(&mut self) -> Vec<String> {
        let effects = self.app.effects().into_iter();
        effects
            .filter_map(|effect| match effect {
                Effect::Notify { title, body } => Some(format!("{title}: {body}")),
                _ => None,
            })
            .collect()
    }
}

/// Returns the app with the battery of a mouse, which has 30 days behind it.
fn app_with_past() -> TestApp {
    let mut app = app_with_mouse();
    for msg in steps_in(SampleState::Connected) {
        app.worker(msg);
    }
    app.click(app.strings().battery);
    assert_eq!(app.sliders().len(), 1);
    app
}

/// Returns the period that is told beside the ranges.
fn period(app: &TestApp) -> Option<String> {
    app.texts().into_iter().find(|text| text.contains(" – "))
}

/// Returns whether the button that leads back to now is there. The chart has the same
/// name on it.
fn has_way_back(app: &TestApp) -> bool {
    let named = app.clickables(app.strings().now);
    named.iter().any(|(id, _)| !app.sliders().contains(id))
}

/// Returns what the line under the mouse tells.
fn readout(app: &TestApp) -> Option<String> {
    let mut texts = app.texts().into_iter();
    texts.find(|text| text.ends_with('%') && text.contains(':'))
}

/// Returns whether one of the ranges stands out as the chosen one.
fn has_chosen_range(app: &TestApp) -> bool {
    let strings = app.strings();
    let painted = app.painted();
    let color = |range: &str| {
        let mut calls = painted.calls().iter();
        calls.find_map(|call| match call {
            DrawCall::Text { text, style, .. } if text == range => Some(style.color),
            _ => None,
        })
    };
    color(strings.last_week) != color(strings.last_day)
}

#[test]
fn battery_chart_is_dragged_to_an_earlier_day_and_back() {
    let mut app = app_with_past();
    let usual = app.texts();
    assert_eq!(period(&app), None);

    app.press_slider(0, 0.2);
    app.move_slider(0, 0.4);
    app.move_slider(0, 0.6);
    let held = period(&app);
    assert!(held.is_some() && readout(&app).is_none());
    assert!(!has_chosen_range(&app));
    app.release_slider(0, 0.6);

    assert_eq!(period(&app), held);
    assert!(has_way_back(&app));
    // Days of an earlier week need their date.
    let told = readout(&app).expect("the level is told");
    assert!(told.contains(" Dec "), "{told}");
    assert_eq!(app.effects(), []);

    app.click(app.strings().now);
    app.event(InputEvent::PointerLeft);
    assert_eq!(app.texts(), usual);
    assert!(has_chosen_range(&app));
    assert!(!has_way_back(&app));
}

#[test]
fn battery_chart_is_not_moved_by_a_click() {
    let mut app = app_with_past();
    let at = app.slider_point(0, 0.5);

    app.event(InputEvent::PointerMoved(at));
    app.event(InputEvent::PointerPressed(at));
    app.event(InputEvent::PointerMoved(Point::new(at.x + 1.0, at.y)));
    app.event(InputEvent::PointerReleased(Point::new(at.x + 1.0, at.y)));

    assert!(!has_way_back(&app));
}

#[test]
fn battery_chart_zooms_with_control_and_the_wheel() {
    let mut app = app_with_past();
    let at = app.slider_point(0, 0.5);
    app.event(InputEvent::PointerMoved(at));

    app.event(InputEvent::Zoom { notches: 8.0 });

    // Less than two days: the names are times of the day.
    assert!(app.shows("12:00"), "{:?}", app.texts());
    assert!(period(&app).is_some() && has_way_back(&app));

    // A range is a way back too.
    app.click(app.strings().last_day);
    assert!(!has_way_back(&app));
}

#[test]
fn battery_chart_moves_by_keyboard() {
    let mut app = app_with_past();
    let chart = app.sliders()[0];
    app.focus_element(chart);

    app.key(Key::Left);
    let first = period(&app);
    assert!(first.is_some());
    app.key(Key::PageUp);
    app.key(Key::Home);
    assert_ne!(period(&app), first);
    app.type_text("+");
    app.type_text("-");
    assert!(has_way_back(&app));

    app.key(Key::End);
    assert!(!has_way_back(&app));
    let chart = app.sliders()[0];
    assert!(app.has_focus(chart));
}

#[test]
fn escape_ends_a_drag_of_the_battery_chart() {
    let mut app = app_with_past();

    app.press_slider(0, 0.2);
    app.move_slider(0, 0.7);
    assert!(has_way_back(&app));
    app.key(Key::Escape);

    assert!(!has_way_back(&app));
    app.release_slider(0, 0.9);
    assert!(!has_way_back(&app));
}

#[test]
fn battery_chart_asks_for_nothing_at_its_limits() {
    let mut app = app_with_past();
    let at = app.slider_point(0, 0.5);
    app.event(InputEvent::PointerMoved(at));

    for notches in [90.0, -90.0] {
        app.event(InputEvent::Zoom { notches });
        app.effects.borrow_mut().clear();
        app.event(InputEvent::Zoom { notches });
        assert_eq!(app.effects.borrow().len(), 0, "{notches}");
    }
}

#[test]
fn battery_chart_that_goes_away_during_a_drag_is_let_go() {
    let mut app = app_with_past();
    let past = app.model().battery_past.clone().expect("the past is known");
    app.press_slider(0, 0.2);
    app.move_slider(0, 0.7);
    assert!(has_way_back(&app));

    app.worker(Msg::DevicesChanged(Vec::new()));
    app.worker(Msg::DevicesChanged(vec![mouse()]));
    app.worker(Msg::BatteryPast(past));

    let usual = BatteryView::new(BatteryRange::Week);
    assert_eq!(app.model().battery_view, usual);
}

#[test]
fn battery_chart_without_readings_cannot_be_moved() {
    let mut app = app_with_past();
    let mut past = app.model().battery_past.clone().expect("the past is known");
    past.readings.clear();

    app.worker(Msg::BatteryPast(past));

    assert_eq!(app.sliders().len(), 0);
}

#[test]
fn new_reading_does_not_end_a_drag_of_the_battery_chart() {
    let mut app = app_with_past();
    app.press_slider(0, 0.2);
    app.move_slider(0, 0.4);
    let before = app.model().battery_view;

    let past = app.model().battery_past.clone();
    app.worker(Msg::BatteryPast(past.expect("the past is known")));
    assert_eq!(app.model().battery_view, before);
    app.move_slider(0, 0.6);
    assert_ne!(app.model().battery_view, before);
    app.release_slider(0, 0.6);

    assert!(has_way_back(&app));
}

#[test]
fn battery_of_another_device_begins_with_the_usual_time() {
    let mut app = app_with_past();
    app.press_slider(0, 0.2);
    app.release_slider(0, 0.6);
    let mut other = mouse();
    other.key = DeviceKey::new(9, 9);
    other.info.name = "Other".to_owned();
    app.worker(Msg::DevicesChanged(vec![mouse(), other]));
    assert!(has_way_back(&app));

    app.click_device(1);
    app.click(app.strings().battery);
    // Its past is not here yet.
    assert!(!has_way_back(&app) && period(&app).is_none());

    let past = app.model().battery_past.clone();
    let mut past = past.expect("the past is known");
    past.device = DeviceKey::new(9, 9);
    app.worker(Msg::BatteryPast(past));
    assert!(!has_way_back(&app) && period(&app).is_none());
}

#[test]
fn charged_headset_is_notified_once_for_each_charge() -> Result<()> {
    let mut run = Run::start(90, true)?;
    run.level(600, 99, true)?;
    assert_eq!(run.notifications(), [""; 0]);

    run.level(600, 100, true)?;
    assert_eq!(run.notifications(), ["You can unplug it now: Headset 100%"]);

    // It swings, and is taken off the cable.
    for (percent, charging) in [(99, true), (100, true), (99, false), (98, false)] {
        run.level(600, percent, charging)?;
    }
    assert_eq!(run.notifications(), [""; 0]);

    // Used elsewhere, or with another battery in it, and charged again.
    run.tell(600, DeviceEvent::Disconnected);
    run.tell(10 * HOUR, DeviceEvent::Connected);
    run.level(60, 40, true)?;
    run.level(HOUR, 100, true)?;
    assert_eq!(run.notifications(), ["You can unplug it now: Headset 100%"]);
    Ok(())
}

#[test]
fn battery_tab_tells_the_day_and_the_charges_that_were_measured() -> Result<()> {
    let mut run = Run::start(100, false)?;
    // A point every two hours for six days, a charge, and four days more.
    for percent in (28..100).rev() {
        run.level(2 * HOUR, percent, false)?;
    }
    run.level(60, 28, true)?;
    for step in 1..=6 {
        run.level(1200, 28 + 12 * step, true)?;
    }
    run.level(60, 100, false)?;
    for percent in (52..100).rev() {
        run.level(2 * HOUR, percent, false)?;
    }
    run.notifications();

    run.open_battery();

    // Ten days after a Tuesday, and 52 points last four days and a third.
    let texts = run.app.texts();
    for text in [
        "Lasts until Wednesday",
        "About 104 h of use",
        "How long the battery lasted",
        "Since 4 Jan",
        "100% → 52%",
        "4 days",
        "96 h of use",
        "Since 29 Dec",
        "100% → 28%",
        "6 days",
        "144 h of use",
    ] {
        assert!(texts.iter().any(|shown| shown == text), "{text}: {texts:?}");
    }
    let painted = run.app.painted();
    let theme = Theme::dark();
    let is_expected = |call: &DrawCall| {
        matches!(call, DrawCall::Polyline { stroke, .. }
            if stroke.dash.is_some() && stroke.color == theme.colors.text_muted)
    };
    assert!(painted.calls().iter().any(is_expected));
    // The bar of the longer charge is full, that of four of its six days shorter.
    let bars = painted.calls().iter().filter_map(|call| match call {
        DrawCall::FillRect {
            rect,
            fill: Fill::Solid(color),
            ..
        } if *color == theme.colors.text_muted
            && (rect.height - theme.metrics.progress_height).abs() < 0.01 =>
        {
            Some(rect.width)
        }
        _ => None,
    });
    let bars: Vec<f32> = bars.collect();
    assert_eq!(bars.len(), 2, "{bars:?}");
    assert!((bars[0] / bars[1] - 4.0 / 6.0).abs() < 0.01, "{bars:?}");
    Ok(())
}

#[test]
fn wrong_level_after_a_gap_does_not_shorten_the_time_until_full() -> Result<()> {
    // The headset is asked every minute, or every five while the window is hidden.
    for wait in [10, 60, 300] {
        let mut run = Run::start(43, true)?;
        run.level(wait, 58, true)?;
        for percent in 59..=64 {
            run.level(180, percent, true)?;
        }

        run.open_battery();

        // 36 points of three minutes.
        assert!(
            run.app.shows("Full in about 2 hours"),
            "{wait}: {:?}",
            run.app.texts()
        );
    }
    Ok(())
}
