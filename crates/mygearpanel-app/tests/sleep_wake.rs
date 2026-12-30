//! The device worker with the real Logitech driver, fed the reports the
//! receiver sent during one recorded sleep and wake with G HUB closed.
//!
//! capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, "Sleep
//! and wake, G HUB closed". Replies to our own requests are recorded ones
//! from the same file where there is one, else built here (marked).

use std::collections::VecDeque;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mygearpanel_app::app::Msg;
use mygearpanel_app::devices::{Environment, WaitOutcome, Worker};
use mygearpanel_app::settings_store::{DeviceKey, SettingsStore};
use mygearpanel_core::{
    Connection, Device, Dpi, Error, LiftOff, PollingRate, Result, Setting, Transport, WaitHandle,
};
use mygearpanel_logitech::{LogitechMouse, MODELS};

const SLOT: u8 = 0x01;
const KEY: DeviceKey = DeviceKey::new(0x046D, 0x40A9);

/// The software ID (low half of byte 3) of the recorded replies and of the
/// expected requests.
const RECORDED_ID: u8 = 0x0a;

/// Reports to read and requests written, shared with the test.
#[derive(Default)]
struct Script {
    replies: VecDeque<Vec<u8>>,
    /// The requests, with their software ID replaced by [`RECORDED_ID`].
    written: Vec<Vec<u8>>,
    /// The software ID of the last request, which the replies echo.
    last_id: u8,
}

/// A transport that answers from a shared [`Script`].
#[derive(Clone, Default)]
struct ScriptedTransport(Arc<Mutex<Script>>);

impl ScriptedTransport {
    /// Queues a long report, zero-padded to 20 bytes.
    fn push(&self, report: &[u8]) {
        let mut report = report.to_vec();
        report.resize(20, 0);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replies
            .push_back(report);
    }

    /// Queues a short report as it is.
    fn push_short(&self, report: &[u8]) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replies
            .push_back(report.to_vec());
    }

    fn written(&self) -> Vec<Vec<u8>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .written
            .clone()
    }
}

impl Transport for ScriptedTransport {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        let mut script = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        script.last_id = report[3] & 0x0f;
        let mut recorded = report.to_vec();
        recorded[3] = report[3] & 0xf0 | RECORDED_ID;
        script.written.push(recorded);
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let mut script = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut report = script.replies.pop_front().ok_or(Error::Timeout)?;
        // Events carry software ID 0 and stay as they are.
        if report[3] & 0x0f == RECORDED_ID {
            report[3] = report[3] & 0xf0 | script.last_id;
        }
        let len = report.len().min(buf.len());
        buf[..len].copy_from_slice(&report[..len]);
        Ok(len)
    }
}

/// Finds the mouse once, then nothing; G HUB is closed.
struct OneMouse(Option<Box<dyn Device + Send>>);

impl Environment for OneMouse {
    fn discover(
        &mut self,
        _skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
        _note: &mut dyn FnMut(String),
        _unsupported: &mut dyn FnMut(String),
    ) -> Vec<Box<dyn Device + Send>> {
        self.0.take().into_iter().collect()
    }

    fn watch_vendor_apps(
        &mut self,
    ) -> Vec<(mygearpanel_app::devices::VendorApp, Option<WaitHandle>)> {
        Vec::new()
    }

    // The reports are queued before each turn; nothing to wait for.
    fn wait(&mut self, _handles: &[WaitHandle], _timeout: Option<Duration>) -> WaitOutcome {
        WaitOutcome::Timeout
    }
}

/// Onboard profiles (0x8100, index 0x0D) Function 2: host, from the capture.
const HOST_MODE: [u8; 5] = [0x11, 0x01, 0x0d, 0x2a, 0x02];

/// Queues the replies of a connect over the receiver.
fn push_connect(transport: &ScriptedTransport) {
    // capture: Root (0x0000) getFeature 0x2202, 0x8061, 0x1004, 0x8100.
    transport.push(&[0x11, 0x01, 0x00, 0x0a, 0x09]);
    transport.push(&[0x11, 0x01, 0x00, 0x0a, 0x0c]);
    transport.push(&[0x11, 0x01, 0x00, 0x0a, 0x06, 0x00, 0x05]);
    transport.push(&[0x11, 0x01, 0x00, 0x0a, 0x0d]);
    // Built here: getFeature 0x1D4B answered with index 0x04, the index
    // read with getFeatureId (logitech.md, "Features of the PRO X
    // Superlight 2").
    transport.push(&[0x11, 0x01, 0x00, 0x0a, 0x04]);
    // Built here: getFeature 0x8090 and 0x80E0 answered with index 0, "not present".
    transport.push(&[0x11, 0x01, 0x00, 0x0a, 0x00]);
    transport.push(&[0x11, 0x01, 0x00, 0x0a, 0x00]);
    // capture: Extended adjustable DPI Function 1 (capabilities), sensor 0.
    transport.push(&[0x11, 0x01, 0x09, 0x1a, 0x00, 0x05, 0x0f]);
    // capture: Extended adjustable DPI Function 2 (DPI list), pages 0 to 3.
    transport.push(&[
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x00, 0x00, 0x64, 0xe0, 0x01, 0x00, 0xc8, 0xe0, 0x02,
        0x01, 0xf4, 0xe0, 0x05, 0x03,
    ]);
    transport.push(&[
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x01, 0xe8, 0xe0, 0x0a, 0x07, 0xd0, 0xe0, 0x14, 0x13,
        0x88, 0xe0, 0x32, 0x27, 0x10,
    ]);
    transport.push(&[
        0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x02, 0xe0, 0x64, 0x4e, 0x20, 0xe0, 0x7d, 0x7d, 0x00,
        0xe0, 0xc8, 0xab, 0xe0, 0x00,
    ]);
    transport.push(&[0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x03]);
    // capture: Extended adjustable report rate Function 1 (rate list).
    transport.push(&[0x11, 0x01, 0x0c, 0x1a, 0x00, 0x7f]);
}

/// Queues the replies to sending the saved settings: DPI X/Y, rate and
/// lift-off (each asks for the mode, DPI X/Y and lift-off then read the DPI).
fn push_restore(transport: &ScriptedTransport) {
    // capture: Sleep and wake, G HUB closed: our getDpi read after the wake.
    let get_dpi = [
        0x11, 0x01, 0x09, 0x5a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x02,
    ];
    // Built here: setDpi and setRate replies (only their first four bytes
    // are checked).
    transport.push(&HOST_MODE);
    transport.push(&get_dpi);
    transport.push(&[0x11, 0x01, 0x09, 0x6a]);
    transport.push(&HOST_MODE);
    transport.push(&[0x11, 0x01, 0x0c, 0x3a]);
    transport.push(&HOST_MODE);
    transport.push(&get_dpi);
    transport.push(&[0x11, 0x01, 0x09, 0x6a]);
}

/// Queues what the receiver sent from the sleep to just after the wake.
fn push_sleep_and_wake(transport: &ScriptedTransport) {
    // Mouse fell asleep.
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);
    // Poller while the mouse was asleep, twice.
    for _ in 0..2 {
        transport.push_short(&[0x10, 0xff, 0x81, 0x00, 0x00, 0x01, 0x00]);
        transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40]);
        transport.push_short(&[0x10, 0xff, 0x80, 0x02, 0x00, 0x00, 0x00]);
        transport.push_short(&[0x10, 0x01, 0x8f, 0x00, 0x1e, 0x08, 0x00]);
    }
    // Mouse moved, wake.
    transport.push_short(&[0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40]);
    transport.push(&[0x11, 0x01, 0x04, 0x00, 0x01, 0x01, 0x01]);
    transport.push(&[0x11, 0x01, 0x04, 0x00, 0x01, 0x01, 0x01]);
    transport.push(&[0x11, 0x01, 0x09, 0x00, 0x00, 0x03, 0x20, 0x03, 0x20, 0x02]);
    transport.push(&[0x11, 0x01, 0x0c, 0x00, 0x01, 0x03]);
    transport.push(&[0x11, 0x01, 0x00, 0x0f, 0x00]);
    transport.push(&[0x11, 0x01, 0x06, 0x00, 0x5c, 0x08, 0x00]);
}

/// The test values of the owner's hardware check.
fn saved_store() -> Result<SettingsStore> {
    let dpi = Dpi::new(1200)?;
    let mut store = SettingsStore::default();
    store.set(KEY, Setting::Dpi(dpi), None);
    store.set(KEY, Setting::DpiXy { x: dpi, y: dpi }, None);
    store.set(KEY, Setting::LiftOff(LiftOff::High), None);
    store.set(
        KEY,
        Setting::PollingRate(PollingRate::Hz500),
        Some(Connection::Wireless),
    );
    Ok(store)
}

fn starts_with(report: &[u8], prefix: &[u8]) -> bool {
    report.get(..prefix.len()) == Some(prefix)
}

#[test]
fn recorded_sleep_and_wake_sets_host_mode_then_sends_saved_values() {
    let transport = ScriptedTransport::default();
    push_connect(&transport);
    let mouse =
        LogitechMouse::connect(transport.clone(), SLOT, &MODELS[0], Connection::Wireless).unwrap();
    // capture: Unified battery (0x1004, index 0x06) getStatus, read when
    // the worker takes the mouse over.
    transport.push(&[0x11, 0x01, 0x06, 0x1a, 0x5b, 0x08, 0x00, 0x00]);
    transport.push(&HOST_MODE);
    push_restore(&transport);
    let messages = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&messages);
    let mut worker = Worker::new(
        OneMouse(Some(Box::new(mouse))),
        move |msg| {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(msg);
            true
        },
        saved_store().unwrap(),
        None,
    );
    let (_commands, receiver) = mpsc::channel();
    let start = Instant::now();
    worker.start(start);
    let before_sleep = transport.written().len();
    push_sleep_and_wake(&transport);
    // capture: Sleep and wake, G HUB closed: getOnboardMode read 1
    // (onboard) after the wake.
    transport.push(&[0x11, 0x01, 0x0d, 0x2a, 0x01]);
    // Built here: setOnboardMode echoing host (2).
    transport.push(&[0x11, 0x01, 0x0d, 0x1a, 0x02]);
    push_restore(&transport);

    for millis in [10, 20, 30] {
        assert!(worker.turn(&receiver, start + Duration::from_millis(millis)));
    }

    let after_wake = &transport.written()[before_sleep..];
    assert!(
        starts_with(&after_wake[0], &[0x11, 0x01, 0x0d, 0x2a]),
        "{after_wake:02x?}"
    );
    assert!(
        starts_with(&after_wake[1], &[0x11, 0x01, 0x0d, 0x1a, 0x02]),
        "{after_wake:02x?}"
    );
    let set_dpi_1200 = [0x11, 0x01, 0x09, 0x6a, 0x00, 0x04, 0xb0, 0x04, 0xb0];
    assert!(
        after_wake
            .iter()
            .any(|report| starts_with(report, &set_dpi_1200)),
        "{after_wake:02x?}"
    );
    // Rate index 2 = 500 Hz (logitech.md, 0x8061).
    let set_rate_500 = [0x11, 0x01, 0x0c, 0x3a, 0x02];
    assert!(
        after_wake
            .iter()
            .any(|report| starts_with(report, &set_rate_500)),
        "{after_wake:02x?}"
    );
    let messages = messages.lock().unwrap_or_else(PoisonError::into_inner);
    let connection = messages.iter().rev().find_map(|msg| match msg {
        Msg::DevicesChanged(views) => views.first().map(|view| view.connection),
        _ => None,
    });
    assert_eq!(connection, Some(Some(Connection::Wireless)));
    let failures = messages
        .iter()
        .filter(|msg| matches!(msg, Msg::ApplyFailed(_)))
        .count();
    assert_eq!(failures, 0, "{messages:?}");
}
