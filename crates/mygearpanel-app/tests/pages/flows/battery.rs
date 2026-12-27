//! A battery from the driver to the user: the device worker measures it, the app
//! notifies, and the Battery tab shows what follows from it.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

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
            fill: Fill::Gradient(_),
            ..
        } if (rect.height - theme.metrics.progress_height).abs() < 0.01 => Some(rect.width),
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
