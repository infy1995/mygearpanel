//! The device worker: the thread that owns the connected devices.
//!
//! The mouse does not store the values OmniGear sets (host mode, see
//! `docs/protocols/logitech.md`, "Decisions"), so the worker sends the saved
//! settings again on every connect: at start, when a device reports
//! [`DeviceEvent::Connected`] (wake up, power on, back in range), when a
//! rescan finds a device again (cable plugged in or out) and when G HUB
//! stops. The first time a device is seen it has no saved settings: its
//! current values are read and saved, and nothing is sent. The Logitech
//! driver reads them after it switched the mouse to host mode, so a mouse
//! first seen in onboard mode may give the host-mode values rather than
//! those of its active onboard profile (`docs/protocols/logitech.md`,
//! "Decisions").
//!
//! The settings file is written [`SAVE_DELAY`] after the last change and
//! when the worker stops, so a dragged slider costs one write.
//!
//! Between turns the worker sleeps until a device has a report, a command
//! arrives, G HUB exits or the next check is due: a rescan while a device
//! is missing, the settings file. With all devices connected and nothing
//! to save it sleeps without a time limit. G HUB is looked for at start,
//! on every rescan, when a device connects and when the window is shown
//! ([`Command::WindowShown`]); while it runs, the worker holds the process
//! open and its exit wakes the worker.
//!
//! The UI sends [`Command`]s; the worker answers with [`Msg`]s through a
//! [`Proxy`]. Requests for the same setting are merged: only the latest
//! value is sent, so a held arrow key costs one write in flight plus one
//! waiting. Values a device cannot take are rejected before any byte is
//! sent. Failures are reported as data ([`DeviceFailure`], [`SaveFailure`]),
//! which the UI words in its language.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, io, mem};

use omnigear_core::{
    Battery, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, Error, Setting,
    SettingKind, WaitHandle,
};
use omnigear_ui::Proxy;

use crate::app::Msg;
use crate::settings_store::{DeviceKey, SettingsStore};
use crate::wake::{CommandInbox, Wake};

/// How often the HID devices are listed again while a device is missing.
///
/// Listing opens every Logitech HID interface and asks it, so it is not
/// done more often; a cable plugged in or a mouse that wakes up is found
/// within this time. Devices that are connected are skipped.
pub const RESCAN_INTERVAL: Duration = Duration::from_secs(3);

/// How long a device whose handle is gone stays listed as not connected
/// before the worker forgets it.
///
/// Its saved settings stay; a rescan that finds it again lists it again.
/// A mouse asleep behind a receiver keeps its handle and is never
/// forgotten.
pub const FORGET_AFTER: Duration = Duration::from_mins(10);

/// Executable names of Logitech G HUB, which may change the same settings;
/// any one of them running counts as G HUB running.
pub const G_HUB_PROCESSES: [&str; 2] = ["lghub_agent.exe", "lghub.exe"];

/// Environment variable naming a file the worker appends a diagnostic log
/// to (raw notification bytes, device events, rescans, applied values);
/// unset, nothing is logged.
pub const LOG_ENV: &str = "OMNIGEAR_LOG";

/// How long after the last change the settings file is written; changes
/// within this time are saved together.
pub const SAVE_DELAY: Duration = Duration::from_millis(500);

/// Most events taken from one device in one turn; the rest is taken in the
/// next turn, so a device that never stops reporting cannot stall the
/// others or the commands.
const DRAIN_LIMIT: usize = 32;

/// Something the UI asks the worker to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Send this setting to the device and save it.
    Apply(DeviceKey, Setting),
    /// The window was shown: look for G HUB, so the page tells whether it
    /// runs.
    WindowShown,
}

/// How the UI shows one device the worker knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceView {
    /// The key of its saved settings.
    pub key: DeviceKey,
    /// IDs, name and kind.
    pub info: DeviceInfo,
    /// How it is connected now, or `None` if it is not connected.
    pub connection: Option<Connection>,
    /// The connection it was last found on, also while it is not connected
    /// (the polling rates belong to it).
    pub last_connection: Connection,
    /// What it can do, as it reported when it was last found.
    pub capabilities: Capabilities,
    /// The settings it supports, as it reported when it was last found.
    pub supported: Vec<SettingKind>,
    /// Its saved settings (the polling rate of its current connection).
    pub settings: Vec<Setting>,
    /// Its battery, if it has one and it could be read.
    pub battery: Option<Battery>,
}

/// What the worker was doing when a device failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailedAction {
    /// Sending a value the user asked for.
    Apply,
    /// Sending a saved value after a connect.
    Restore,
    /// Reading the current value of a device seen for the first time.
    Read,
    /// Making a device that reconnected take its settings from the
    /// computer again (Logitech: host mode).
    TakeControl,
}

/// Why a device did not take or give a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureReason {
    /// The device is asleep, out of range or unplugged.
    NotConnected,
    /// The device did not answer in time, twice.
    TimedOut,
    /// The device cannot take this value; nothing was sent.
    InvalidValue,
    /// The device does not have this setting; nothing was sent.
    Unsupported,
    /// The device answered with an error or an answer that makes no sense.
    Protocol,
    /// Windows could not talk to the device.
    Transport,
}

impl FailureReason {
    /// Returns the reason for `error`.
    #[must_use]
    pub const fn from_error(error: &Error) -> Self {
        match error {
            Error::Disconnected => Self::NotConnected,
            Error::Timeout => Self::TimedOut,
            Error::InvalidValue { .. } => Self::InvalidValue,
            Error::UnsupportedSetting(_) => Self::Unsupported,
            Error::Protocol { .. } => Self::Protocol,
            Error::Transport { .. } => Self::Transport,
        }
    }
}

/// A setting a device did not take or give, for the UI to word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceFailure {
    /// The device.
    pub device: DeviceKey,
    /// What the worker was doing.
    pub action: FailedAction,
    /// The setting, or `None` when the failure concerns no single setting
    /// ([`FailedAction::TakeControl`]).
    pub setting: Option<SettingKind>,
    /// Why it failed.
    pub reason: FailureReason,
}

/// Why the settings file was not saved; the values stay in memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveFailure {
    /// There is no place for the file (`APPDATA` is not set).
    NoLocation,
    /// Writing the file failed.
    Io(io::ErrorKind),
}

/// What the worker needs from the system; tests replace it.
pub trait Environment {
    /// Returns every supported device that is connected and answers, except
    /// those `skip` names by vendor and product ID; nothing is sent to a
    /// skipped device. `note` gets one line for every probe request that cost
    /// a timeout, for the diagnostic log.
    fn discover(
        &mut self,
        skip: &dyn Fn(u16, u16) -> bool,
        note: &mut dyn FnMut(String),
    ) -> Vec<Box<dyn Device + Send>>;

    /// Looks for G HUB. While it runs, returns a handle that is signalled
    /// once it has exited; the handle stays valid until the next call,
    /// which drops it.
    fn watch_g_hub(&mut self) -> Option<WaitHandle>;

    /// Sleeps until one of `handles` (of the open devices and G HUB) is
    /// signalled, a command arrives or `timeout` has passed (`None`: no
    /// limit).
    fn wait(&mut self, handles: &[WaitHandle], timeout: Option<Duration>) -> WaitOutcome;
}

/// Why [`Environment::wait`] returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitOutcome {
    /// The handle at this index is signalled: a device has a report.
    Handle(usize),
    /// A command was sent, or the last command sender is gone.
    Command,
    /// The timeout passed.
    Timeout,
}

/// The real system: HID discovery, the Windows process list and the
/// [`Wake`] the UI sets after sending a command.
#[derive(Debug)]
pub struct SystemEnvironment {
    wake: Arc<Wake>,
    /// The running G HUB process, held open while it runs.
    #[cfg(windows)]
    g_hub: Option<omnigear_win::ProcessWatch>,
}

impl SystemEnvironment {
    /// Creates the system environment; its waits also end when `wake` is
    /// set.
    #[must_use]
    pub const fn new(wake: Arc<Wake>) -> Self {
        Self {
            wake,
            #[cfg(windows)]
            g_hub: None,
        }
    }
}

impl Environment for SystemEnvironment {
    fn discover(
        &mut self,
        skip: &dyn Fn(u16, u16) -> bool,
        note: &mut dyn FnMut(String),
    ) -> Vec<Box<dyn Device + Send>> {
        omnigear_devices::connected_devices_noting(skip, note)
    }

    #[cfg(windows)]
    fn watch_g_hub(&mut self) -> Option<WaitHandle> {
        // The old watch closes first: an exited G HUB is not held open.
        self.g_hub = None;
        self.g_hub = omnigear_win::ProcessWatch::find(&G_HUB_PROCESSES);
        self.g_hub
            .as_ref()
            .map(omnigear_win::ProcessWatch::wait_handle)
    }

    /// G HUB exists only on Windows.
    #[cfg(not(windows))]
    fn watch_g_hub(&mut self) -> Option<WaitHandle> {
        None
    }

    fn wait(&mut self, handles: &[WaitHandle], timeout: Option<Duration>) -> WaitOutcome {
        self.wake.wait(handles, timeout)
    }
}

/// The diagnostic log: one line per device event, rescan result and
/// applied value, with the seconds since the worker started.
///
/// Off unless [`Worker::log_to`] opened a file; a line that cannot be
/// written is dropped, the worker never stops for its log.
struct EventLog {
    file: Option<File>,
    started: Instant,
}

impl EventLog {
    /// Appends `line` if the log is on; `line` is only built then.
    fn note(&mut self, line: impl FnOnce() -> String) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        let seconds = self.started.elapsed().as_secs_f64();
        let _ = writeln!(file, "{seconds:10.3} {}", line());
    }
}

/// One device the worker knows, connected or not.
struct Slot {
    key: DeviceKey,
    info: DeviceInfo,
    /// The open driver; `None` once its handle failed.
    device: Option<Box<dyn Device + Send>>,
    /// Whether the device answers now.
    connected: bool,
    /// When it stopped answering, while it does not.
    lost_since: Option<Instant>,
    /// The connection it was last found on.
    connection: Connection,
    capabilities: Capabilities,
    supported: Vec<SettingKind>,
    battery: Option<Battery>,
}

/// The device worker, without its thread: [`spawn`] runs it.
///
/// `send` delivers a message to the UI and returns `false` once the UI is
/// gone, which stops the worker.
pub struct Worker<E, S> {
    environment: E,
    send: S,
    store: SettingsStore,
    store_path: Option<PathBuf>,
    slots: Vec<Slot>,
    /// Requested settings not sent yet, at most one per device and kind.
    pending: Vec<(DeviceKey, Setting)>,
    /// The device list last sent to the UI; an equal list is not sent again.
    published: Option<Vec<DeviceView>>,
    /// Signalled once the running G HUB has exited; `None` while it does
    /// not run (or was not found yet).
    g_hub_watch: Option<WaitHandle>,
    /// Whether G HUB is looked for in this turn: it exited, a device
    /// connected or the window was shown.
    g_hub_check_due: bool,
    next_rescan: Instant,
    /// When the settings file is written next; `None` while nothing
    /// changed since the last write.
    save_due: Option<Instant>,
    /// Whether a device may have events no OS event announces: it still
    /// had some after [`DRAIN_LIMIT`] of them, or a device was attached
    /// after the drain (its requests may have read notifications). The
    /// worker then does not sleep.
    events_waiting: bool,
    /// The time of the current turn.
    now: Instant,
    log: EventLog,
    stopped: bool,
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Creates a worker with the saved settings `store`, saved to
    /// `store_path` (`None` if there is nowhere to save them).
    pub fn new(environment: E, send: S, store: SettingsStore, store_path: Option<PathBuf>) -> Self {
        let now = Instant::now();
        Self {
            environment,
            send,
            store,
            store_path,
            slots: Vec::new(),
            pending: Vec::new(),
            published: None,
            g_hub_watch: None,
            g_hub_check_due: false,
            next_rescan: now,
            save_due: None,
            events_waiting: false,
            now,
            log: EventLog {
                file: None,
                started: now,
            },
            stopped: false,
        }
    }

    /// Appends a diagnostic log to the file at `path` from now on.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the file cannot be opened for appending.
    pub fn log_to(&mut self, path: &Path) -> io::Result<()> {
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        let unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        writeln!(file, "--- OmniGear device worker started, unix time {unix}")?;
        self.log = EventLog {
            file: Some(file),
            started: Instant::now(),
        };
        Ok(())
    }

    /// Runs until the UI is gone or every command sender is dropped, then
    /// writes the settings file if a change is still waiting.
    pub fn run(mut self, commands: &Receiver<Command>) {
        self.start(Instant::now());
        while self.turn(commands, Instant::now()) {}
        self.finish();
    }

    /// Writes the settings file now if a change waits for [`SAVE_DELAY`].
    pub fn finish(&mut self) {
        if self.save_due.is_some() {
            self.save_now();
        }
    }

    /// Tells the UI it searches, checks for G HUB, finds the devices and
    /// applies their saved settings; then reports the devices found.
    pub fn start(&mut self, now: Instant) {
        self.now = now;
        self.report(Msg::SearchingDevices);
        self.check_g_hub(now);
        self.rescan(now);
    }

    /// Handles commands, device events and due checks once, writes the
    /// settings file once [`SAVE_DELAY`] has passed since the last change,
    /// then sleeps until a device has a report, a command arrives, G HUB
    /// exits or the next check is due.
    ///
    /// Returns `false` when the worker should stop: the UI is gone or no
    /// command sender is left.
    pub fn turn(&mut self, commands: &Receiver<Command>, now: Instant) -> bool {
        self.now = now;
        if !self.take_commands(commands) || !self.apply_pending(commands) {
            return false;
        }
        self.poll_events();
        // One process snapshot per turn is enough.
        let g_hub_checked = mem::take(&mut self.g_hub_check_due);
        if g_hub_checked {
            self.check_g_hub(now);
        }
        self.forget_lost(now);
        if self.is_missing() && now >= self.next_rescan {
            if !g_hub_checked {
                self.check_g_hub(now);
            }
            // A G HUB that stopped has just rescanned.
            if now >= self.next_rescan {
                self.rescan(now);
            }
        }
        if self.save_due.is_some_and(|due| now >= due) {
            self.save_now();
        }
        if self.stopped {
            return false;
        }
        let mut handles: Vec<WaitHandle> = self
            .slots
            .iter()
            .filter_map(|slot| slot.device.as_ref())
            .flat_map(|device| device.wait_handles())
            .collect();
        // Last, so the device handles keep their indexes.
        let g_hub_index = self.g_hub_watch.map(|watch| {
            handles.push(watch);
            handles.len() - 1
        });
        let timeout = if self.events_waiting {
            Some(Duration::ZERO)
        } else {
            self.next_deadline()
                .map(|due| due.saturating_duration_since(now))
        };
        // Whatever else woke the worker, the next turn takes the commands
        // and collects the reports of every open device. An exited G HUB
        // stays signalled, so it is looked for again before the next wait.
        let outcome = self.environment.wait(&handles, timeout);
        if g_hub_index.is_some_and(|index| outcome == WaitOutcome::Handle(index)) {
            self.g_hub_check_due = true;
        }
        self.take_commands(commands)
    }

    /// Tells whether a device is missing: none was found yet, or one does
    /// not answer. Only then is it looked for again.
    fn is_missing(&self) -> bool {
        self.slots.is_empty() || self.slots.iter().any(|slot| !slot.connected)
    }

    /// Returns when the next check is due (a rescan while a device is
    /// missing, the settings file); it may have passed. `None`: nothing is
    /// due, the worker sleeps until something wakes it.
    fn next_deadline(&self) -> Option<Instant> {
        let rescan = self.is_missing().then_some(self.next_rescan);
        [rescan, self.save_due].into_iter().flatten().min()
    }

    /// Moves every waiting command into `pending`. Returns `false` once no
    /// sender is left.
    fn take_commands(&mut self, commands: &Receiver<Command>) -> bool {
        loop {
            match commands.try_recv() {
                Ok(command) => self.queue(command),
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    /// Queues `command`; a newer value replaces a waiting one of the same
    /// device and kind.
    fn queue(&mut self, command: Command) {
        let (key, setting) = match command {
            Command::Apply(key, setting) => (key, setting),
            Command::WindowShown => {
                self.g_hub_check_due = true;
                return;
            }
        };
        let waiting = self
            .pending
            .iter_mut()
            .find(|(other, queued)| *other == key && queued.kind() == setting.kind());
        match waiting {
            Some(queued) => queued.1 = setting,
            None => self.pending.push((key, setting)),
        }
    }

    /// Sends the pending settings one by one, taking new commands after
    /// each, so a burst never sends values that were already replaced.
    fn apply_pending(&mut self, commands: &Receiver<Command>) -> bool {
        while !self.pending.is_empty() && !self.stopped {
            let (key, setting) = self.pending.remove(0);
            self.apply_requested(key, setting);
            if !self.take_commands(commands) {
                return false;
            }
        }
        true
    }

    /// Sends one setting the user asked for and saves it if it was taken.
    fn apply_requested(&mut self, key: DeviceKey, setting: Setting) {
        let failure = |reason| {
            Msg::ApplyFailed(DeviceFailure {
                device: key,
                action: FailedAction::Apply,
                setting: Some(setting.kind()),
                reason,
            })
        };
        let Some(index) = self.slots.iter().position(|slot| slot.key == key) else {
            self.report(failure(FailureReason::NotConnected));
            return;
        };
        let result = self.send_to_device(index, setting);
        self.log
            .note(|| format!("apply {setting:?}: {}", outcome(&result)));
        match result {
            Ok(()) => {
                let connection = self.slots[index].connection;
                self.remember(index, setting, connection);
                self.schedule_save();
                self.publish();
            }
            Err(error) => {
                self.report(failure(FailureReason::from_error(&error)));
                if is_link_error(&error) {
                    self.mark_disconnected(index);
                }
            }
        }
    }

    /// Checks `setting` against what the device reported, then sends it;
    /// a timeout is tried once more.
    fn send_to_device(&mut self, index: usize, setting: Setting) -> omnigear_core::Result<()> {
        let slot = &mut self.slots[index];
        check(setting, &slot.capabilities, &slot.supported)?;
        let device = match slot.device.as_mut() {
            Some(device) if slot.connected => device,
            _ => return Err(Error::Disconnected),
        };
        match device.apply(setting) {
            Err(Error::Timeout) => device.apply(setting),
            result => result,
        }
    }

    /// Stores `setting` as saved, keeping DPI and DPI X/Y in step so the
    /// next connect does not send an older value of the other.
    fn remember(&mut self, index: usize, setting: Setting, connection: Connection) {
        let slot = &self.slots[index];
        let key = slot.key;
        let mirrored = match setting {
            Setting::Dpi(dpi) => Some(Setting::DpiXy { x: dpi, y: dpi }),
            Setting::DpiXy { x, .. } => Some(Setting::Dpi(x)),
            Setting::PollingRate(_) | Setting::LiftOff(_) => None,
        }
        .filter(|other| slot.supported.contains(&other.kind()));
        for setting in std::iter::once(setting).chain(mirrored) {
            self.store
                .set(key, setting, scope(setting.kind(), connection));
        }
    }

    /// Collects and handles the events of every open device, without
    /// waiting, until each has none left.
    ///
    /// Drivers and transports keep reports that no OS event announces any
    /// more (notifications read while waiting for a reply, the report of a
    /// second collection), so every device is asked until it has nothing.
    /// After [`DRAIN_LIMIT`] events of one device the rest waits for the
    /// next turn, which then comes without sleeping.
    fn poll_events(&mut self) {
        self.events_waiting = false;
        for index in 0..self.slots.len() {
            let drained = (0..DRAIN_LIMIT).any(|_| !self.poll_device(index));
            self.events_waiting |= !drained;
        }
    }

    /// Collects one event of the device in slot `index`, without waiting,
    /// and handles it. Returns whether there was one and the device is
    /// still open.
    ///
    /// A device whose report cannot be collected is dropped with its
    /// handles: its read event may stay signalled, and waiting on it again
    /// would wake the worker at once, again and again.
    fn poll_device(&mut self, index: usize) -> bool {
        let Some(device) = self.slots[index].device.as_mut() else {
            return false;
        };
        let event = device.poll_event(Duration::ZERO);
        let notes = device.take_notes();
        let name = &self.slots[index].info.name;
        for note in notes {
            self.log.note(|| format!("{name}: received {note}"));
        }
        if !matches!(event, Ok(None)) {
            self.log.note(|| format!("{name}: event {event:?}"));
        }
        match event {
            Ok(None) => return false,
            Ok(Some(DeviceEvent::Connected)) => {
                let slot = &mut self.slots[index];
                slot.connected = true;
                slot.lost_since = None;
                // G HUB may have been started while the mouse slept.
                self.g_hub_check_due = true;
                if self.take_control(index) {
                    self.sync(index);
                }
                self.publish();
            }
            Ok(Some(DeviceEvent::Disconnected)) => self.mark_disconnected(index),
            Ok(Some(DeviceEvent::Battery(battery))) => {
                self.slots[index].battery = Some(battery);
                self.publish();
            }
            Err(error) => {
                // The handle is dead (cable pulled, receiver gone):
                // only a rescan can bring the device back.
                eprintln!("omnigear: {} lost: {error}", self.slots[index].info.name);
                self.log.note(|| "handle dropped".to_owned());
                // Forgetting counts from now, even if the device was
                // asleep long before.
                let slot = &mut self.slots[index];
                slot.device = None;
                slot.lost_since = Some(self.now);
                self.mark_disconnected(index);
                return false;
            }
        }
        true
    }

    /// Forgets devices whose handle is gone and that have not come back
    /// for [`FORGET_AFTER`].
    fn forget_lost(&mut self, now: Instant) {
        let count = self.slots.len();
        self.slots.retain(|slot| {
            let gone_for = slot
                .lost_since
                .map(|since| now.saturating_duration_since(since));
            slot.device.is_some() || gone_for.is_none_or(|gone_for| gone_for < FORGET_AFTER)
        });
        if self.slots.len() != count {
            self.publish();
        }
    }

    /// Looks for G HUB and watches it while it runs; when it stops, the
    /// devices are opened again, which switches them back to host mode and
    /// re-applies.
    fn check_g_hub(&mut self, now: Instant) {
        let was_running = self.g_hub_watch.is_some();
        self.g_hub_watch = self.environment.watch_g_hub();
        let running = self.g_hub_watch.is_some();
        if running == was_running {
            return;
        }
        self.log.note(|| format!("G HUB running: {running}"));
        self.report(Msg::GHubRunning(running));
        if !running {
            // G HUB left the mouse in onboard mode in a test; connecting
            // switches it back.
            for slot in &mut self.slots {
                // Forgetting counts from the handle drop, not from an
                // earlier sleep; a slot without a handle keeps its time.
                if slot.device.take().is_some() {
                    slot.lost_since = Some(now);
                }
                slot.connected = false;
            }
            self.rescan(now);
        }
    }

    /// Lists the devices again, skipping those connected now, takes over
    /// the ones found and reports the list.
    fn rescan(&mut self, now: Instant) {
        // Probe timeouts can make this slow; the worker may be stopped
        // meanwhile, so a waiting change must already be on disk.
        self.finish();
        self.next_rescan = now + RESCAN_INTERVAL;
        let live: Vec<DeviceKey> = self
            .slots
            .iter()
            .filter(|slot| slot.connected && slot.device.is_some())
            .map(|slot| slot.key)
            .collect();
        let skip = |vendor_id, product_id| live.contains(&DeviceKey::new(vendor_id, product_id));
        let mut timeouts = Vec::new();
        let found = self
            .environment
            .discover(&skip, &mut |note| timeouts.push(note));
        for note in timeouts {
            self.log.note(|| note);
        }
        for device in found {
            self.log.note(|| {
                let info = device.info();
                format!("rescan found {} ({:?})", info.name, device.connection())
            });
            self.attach(device);
        }
        self.publish();
    }

    /// Takes over a found device and brings it to its saved settings.
    fn attach(&mut self, mut device: Box<dyn Device + Send>) {
        let info = device.info().clone();
        let key = DeviceKey::new(info.vendor_id, info.product_id);
        let index = self.slots.iter().position(|slot| slot.key == key);
        if index.is_some_and(|index| self.slots[index].connected) {
            // A second handle to a device already in use.
            return;
        }
        let capabilities = match device.capabilities() {
            Ok(capabilities) => capabilities,
            Err(error) => {
                eprintln!("omnigear: {} left out: {error}", info.name);
                return;
            }
        };
        let slot = Slot {
            key,
            connected: true,
            lost_since: None,
            connection: device.connection(),
            capabilities,
            supported: device.supported_settings().to_vec(),
            battery: device.battery().ok().flatten(),
            info,
            device: Some(device),
        };
        let index = if let Some(index) = index {
            self.slots[index] = slot;
            index
        } else {
            self.slots.push(slot);
            self.slots.len() - 1
        };
        self.sync(index);
        // Notifications read while waiting for the replies stay in the
        // driver; the next turn collects them before the worker sleeps.
        self.events_waiting = true;
    }

    /// Makes a device that reconnected take its settings from the computer
    /// again (it may have woken up in onboard mode). Returns whether the
    /// saved settings can be sent now.
    fn take_control(&mut self, index: usize) -> bool {
        let Some(device) = self.slots[index].device.as_mut() else {
            return false;
        };
        let result = device.take_control();
        self.log
            .note(|| format!("take control: {}", outcome(&result)));
        let Err(error) = result else {
            return true;
        };
        self.report(Msg::ApplyFailed(DeviceFailure {
            device: self.slots[index].key,
            action: FailedAction::TakeControl,
            setting: None,
            reason: FailureReason::from_error(&error),
        }));
        if is_link_error(&error) {
            self.mark_disconnected(index);
            return false;
        }
        // Not fatal: the values may still take effect.
        true
    }

    /// Sends the saved settings to a device that just connected; a setting
    /// with no saved value is read from the device and saved instead.
    fn sync(&mut self, index: usize) {
        let slot = &self.slots[index];
        let (key, connection) = (slot.key, slot.connection);
        let mut changed = false;
        for kind in slot.supported.clone() {
            let scope = scope(kind, connection);
            let (action, result) = match self.store.get(key, kind, scope) {
                // A saved DPI X/Y sets the same sensor value; sending the
                // plain DPI first would only repeat it.
                Some(_) if kind == SettingKind::Dpi && self.has_saved_dpi_xy(index) => {
                    (FailedAction::Restore, Ok(()))
                }
                Some(setting) => {
                    let result = self.restore(index, setting);
                    self.log
                        .note(|| format!("restore {setting:?}: {}", outcome(&result)));
                    (FailedAction::Restore, result)
                }
                None => {
                    let result = self.read(index, kind);
                    self.log.note(|| format!("read {kind}: {result:?}"));
                    (
                        FailedAction::Read,
                        result.map(|setting| {
                            self.store.set(key, setting, scope);
                            changed = true;
                        }),
                    )
                }
            };
            if let Err(error) = result {
                self.report(Msg::ApplyFailed(DeviceFailure {
                    device: key,
                    action,
                    setting: Some(kind),
                    reason: FailureReason::from_error(&error),
                }));
                if is_link_error(&error) {
                    self.mark_disconnected(index);
                    break;
                }
            }
        }
        if changed {
            self.schedule_save();
        }
    }

    /// Sends one saved setting after a connect. A saved DPI X/Y the device
    /// rejects falls back to the saved plain DPI, if that one fits.
    fn restore(&mut self, index: usize, setting: Setting) -> omnigear_core::Result<()> {
        let result = self.send_to_device(index, setting);
        let key = self.slots[index].key;
        match (
            result,
            setting.kind(),
            self.store.get(key, SettingKind::Dpi, None),
        ) {
            (Err(Error::InvalidValue { .. }), SettingKind::DpiXy, Some(dpi)) => {
                self.send_to_device(index, dpi)
            }
            (result, _, _) => result,
        }
    }

    /// Reads the current value of `kind` from an open device.
    fn read(&mut self, index: usize, kind: SettingKind) -> omnigear_core::Result<Setting> {
        let device = self.slots[index]
            .device
            .as_mut()
            .ok_or(Error::Disconnected)?;
        device.read(kind)
    }

    fn has_saved_dpi_xy(&self, index: usize) -> bool {
        let slot = &self.slots[index];
        slot.supported.contains(&SettingKind::DpiXy)
            && self.store.get(slot.key, SettingKind::DpiXy, None).is_some()
    }

    fn mark_disconnected(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        slot.connected = false;
        slot.lost_since.get_or_insert(self.now);
        self.publish();
    }

    /// Writes the settings file [`SAVE_DELAY`] after this change, unless a
    /// later change moves it again.
    fn schedule_save(&mut self) {
        self.save_due = Some(self.now + SAVE_DELAY);
    }

    /// Writes the settings file now; a failure is reported and the values
    /// stay in memory, to be saved with the next change.
    fn save_now(&mut self) {
        self.save_due = None;
        let failure = if let Some(path) = &self.store_path {
            let Err(error) = self.store.save(path) else {
                return;
            };
            eprintln!("omnigear: cannot save {}: {error}", path.display());
            SaveFailure::Io(error.kind())
        } else {
            eprintln!("omnigear: cannot save the settings: APPDATA is not set");
            SaveFailure::NoLocation
        };
        self.report(Msg::SaveFailed(failure));
    }

    /// Reports every known device to the UI, unless the list is the same
    /// as the one sent last.
    fn publish(&mut self) {
        let views: Vec<DeviceView> = self
            .slots
            .iter()
            .map(|slot| DeviceView {
                key: slot.key,
                info: slot.info.clone(),
                connection: slot.connected.then_some(slot.connection),
                last_connection: slot.connection,
                capabilities: slot.capabilities.clone(),
                supported: slot.supported.clone(),
                settings: slot
                    .supported
                    .iter()
                    .filter_map(|&kind| {
                        self.store.get(slot.key, kind, scope(kind, slot.connection))
                    })
                    .collect(),
                battery: slot.battery,
            })
            .collect();
        if self.published.as_ref() == Some(&views) {
            return;
        }
        self.published = Some(views.clone());
        self.report(Msg::DevicesChanged(views));
    }

    fn report(&mut self, msg: Msg) {
        if !(self.send)(msg) {
            self.stopped = true;
        }
    }
}

/// Starts the device worker on its own thread.
///
/// It loads the saved settings, then reports to `proxy` until the window is
/// closed or `inbox` has no sender left. Between turns it sleeps until a
/// device has a report or a sender wakes it ([`crate::wake::channel`]).
///
/// # Errors
///
/// Returns the I/O error if the thread cannot be started.
pub fn spawn(proxy: Proxy<Msg>, inbox: CommandInbox) -> io::Result<JoinHandle<()>> {
    let CommandInbox { receiver, wake } = inbox;
    thread::Builder::new()
        .name("devices".to_owned())
        .spawn(move || {
            let path = SettingsStore::default_path();
            let store = path
                .as_deref()
                .map_or_else(SettingsStore::default, SettingsStore::load);
            let send = move |msg| proxy.send(msg);
            let mut worker = Worker::new(SystemEnvironment::new(wake), send, store, path);
            if let Some(log) = env::var_os(LOG_ENV).filter(|value| !value.is_empty())
                && let Err(error) = worker.log_to(Path::new(&log))
            {
                eprintln!("omnigear: cannot open the log {}: {error}", log.display());
            }
            worker.run(&receiver);
        })
}

/// Returns `ok` or the error, for the log.
fn outcome(result: &omnigear_core::Result<()>) -> String {
    match result {
        Ok(()) => "ok".to_owned(),
        Err(error) => format!("failed: {error}"),
    }
}

/// Returns the connection a saved setting belongs to: the polling rate is
/// saved per connection, everything else once.
const fn scope(kind: SettingKind, connection: Connection) -> Option<Connection> {
    match kind {
        SettingKind::PollingRate => Some(connection),
        SettingKind::Dpi | SettingKind::DpiXy | SettingKind::LiftOff => None,
    }
}

/// Checks `setting` against what the device reported, before anything is
/// sent.
fn check(
    setting: Setting,
    capabilities: &Capabilities,
    supported: &[SettingKind],
) -> omnigear_core::Result<()> {
    let kind = setting.kind();
    if !supported.contains(&kind) {
        return Err(Error::UnsupportedSetting(kind));
    }
    let dpis = match setting {
        Setting::Dpi(dpi) => vec![dpi],
        Setting::DpiXy { x, y } => vec![x, y],
        Setting::PollingRate(rate) => {
            if capabilities.polling_rates.contains(&rate) {
                return Ok(());
            }
            return Err(Error::InvalidValue {
                setting: kind,
                reason: format!("{rate} is not offered on this connection"),
            });
        }
        Setting::LiftOff(_) => return Ok(()),
    };
    let Some(range) = &capabilities.dpi else {
        return Err(Error::UnsupportedSetting(kind));
    };
    dpis.into_iter().try_for_each(|dpi| range.check(kind, dpi))
}

/// Tells whether `error` means the device stopped answering, so it counts
/// as disconnected until it connects again.
const fn is_link_error(error: &Error) -> bool {
    matches!(
        error,
        Error::Disconnected | Error::Timeout | Error::Transport { .. }
    )
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::fs;
    use std::mem;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, Mutex};

    use omnigear_core::{DeviceKind, Dpi, DpiRange, DpiSegment, LiftOff, PollingRate};

    use super::*;

    const KEY_PRODUCT_ID: u16 = 0x40A9;
    const KEY: DeviceKey = DeviceKey::new(0x046D, KEY_PRODUCT_ID);
    /// Product ID of a second mouse.
    const OTHER_PRODUCT_ID: u16 = 0x4099;

    /// What a [`ScriptedDevice`] holds and records, shared with the test.
    #[derive(Default)]
    struct Script {
        /// The values the mouse has now.
        values: Vec<Setting>,
        /// Every setting passed to `apply`, sent or failed.
        apply_calls: Vec<Setting>,
        /// Settings applied successfully.
        applied: Vec<Setting>,
        /// Results of the next `poll_event` calls; `Ok(None)` after them.
        events: VecDeque<omnigear_core::Result<Option<DeviceEvent>>>,
        /// Errors of the next `apply` calls; success after them.
        apply_errors: VecDeque<Error>,
        /// Runs during every `apply`, as if the UI sent something while
        /// the write is in flight.
        during_apply: Option<Box<dyn FnMut() + Send>>,
        /// For every `take_control` call, how many settings had been
        /// applied before it.
        take_control_calls: Vec<usize>,
        /// Errors of the next `take_control` calls; success after them.
        take_control_errors: VecDeque<Error>,
        /// Notes handed out by the next `take_notes` call.
        notes: Vec<String>,
        /// What `wait_handles` returns; none unless a test sets them.
        handles: Vec<WaitHandle>,
        /// The timeout of every `poll_event` call.
        poll_timeouts: Vec<Duration>,
    }

    type Shared = Arc<Mutex<Script>>;

    /// Discovery results, one list per `discover` call.
    type Found = Arc<Mutex<VecDeque<Vec<Box<dyn Device + Send>>>>>;

    /// A device that answers from a [`Script`].
    struct ScriptedDevice {
        info: DeviceInfo,
        connection: Connection,
        supported: Vec<SettingKind>,
        script: Shared,
    }

    impl ScriptedDevice {
        /// Returns a Superlight-like mouse with `values` and its script.
        fn boxed(connection: Connection, values: &[Setting]) -> (Box<dyn Device + Send>, Shared) {
            Self::boxed_with_id(KEY_PRODUCT_ID, connection, values)
        }

        /// Returns a Superlight-like mouse with another product ID.
        fn boxed_with_id(
            product_id: u16,
            connection: Connection,
            values: &[Setting],
        ) -> (Box<dyn Device + Send>, Shared) {
            let script = Arc::new(Mutex::new(Script {
                values: values.to_vec(),
                ..Script::default()
            }));
            let device = Self {
                info: DeviceInfo {
                    vendor_id: 0x046D,
                    product_id,
                    name: "PRO X SUPERLIGHT 2".to_owned(),
                    kind: DeviceKind::Mouse,
                },
                connection,
                supported: vec![
                    SettingKind::Dpi,
                    SettingKind::DpiXy,
                    SettingKind::PollingRate,
                    SettingKind::LiftOff,
                ],
                script: Arc::clone(&script),
            };
            (Box::new(device), script)
        }
    }

    impl Device for ScriptedDevice {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &self.supported
        }

        fn apply(&mut self, setting: Setting) -> omnigear_core::Result<()> {
            let mut script = self.script.lock().unwrap();
            script.apply_calls.push(setting);
            if let Some(during_apply) = script.during_apply.as_mut() {
                during_apply();
            }
            if let Some(error) = script.apply_errors.pop_front() {
                return Err(error);
            }
            script.applied.push(setting);
            script.values.retain(|value| value.kind() != setting.kind());
            script.values.push(setting);
            Ok(())
        }

        fn connection(&self) -> Connection {
            self.connection
        }

        fn capabilities(&mut self) -> omnigear_core::Result<Capabilities> {
            Ok(Capabilities {
                // Finer steps below 1000, as mice report them.
                dpi: Some(
                    DpiRange::new(vec![
                        DpiSegment {
                            from: 100,
                            to: 1000,
                            step: 10,
                        },
                        DpiSegment {
                            from: 1000,
                            to: 44_000,
                            step: 50,
                        },
                    ])
                    .unwrap(),
                ),
                polling_rates: match self.connection {
                    Connection::Wireless => vec![PollingRate::Hz1000, PollingRate::Hz8000],
                    Connection::Wired => vec![PollingRate::Hz1000],
                },
                lift_off: true,
                dpi_xy: true,
                battery: true,
            })
        }

        fn read(&mut self, kind: SettingKind) -> omnigear_core::Result<Setting> {
            let script = self.script.lock().unwrap();
            script
                .values
                .iter()
                .find(|value| value.kind() == kind)
                .copied()
                .ok_or(Error::UnsupportedSetting(kind))
        }

        fn battery(&mut self) -> omnigear_core::Result<Option<Battery>> {
            Ok(Some(Battery::new(80, false)?))
        }

        fn take_control(&mut self) -> omnigear_core::Result<()> {
            let mut script = self.script.lock().unwrap();
            let applied = script.applied.len();
            script.take_control_calls.push(applied);
            script.take_control_errors.pop_front().map_or(Ok(()), Err)
        }

        fn take_notes(&mut self) -> Vec<String> {
            std::mem::take(&mut self.script.lock().unwrap().notes)
        }

        fn poll_event(&mut self, timeout: Duration) -> omnigear_core::Result<Option<DeviceEvent>> {
            let mut script = self.script.lock().unwrap();
            script.poll_timeouts.push(timeout);
            script.events.pop_front().unwrap_or(Ok(None))
        }

        fn wait_handles(&self) -> Vec<WaitHandle> {
            self.script.lock().unwrap().handles.clone()
        }
    }

    /// One call of [`FakeEnvironment::wait`].
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Wait {
        handles: Vec<WaitHandle>,
        timeout: Option<Duration>,
    }

    /// The handle the fake G HUB watch returns.
    const G_HUB_HANDLE: WaitHandle = WaitHandle(100);

    /// Discovery results and the G HUB state, set by the test.
    #[derive(Default)]
    struct FakeEnvironment {
        /// One list per `discover` call; empty after them.
        found: Found,
        /// Whether G HUB runs; `watch_g_hub` then returns [`G_HUB_HANDLE`].
        g_hub: Arc<AtomicBool>,
        /// How often G HUB was looked for.
        g_hub_checks: Arc<AtomicUsize>,
        /// Handles that are signalled: a `wait` on one of them returns its
        /// index.
        signalled: Arc<Mutex<Vec<WaitHandle>>>,
        scans: Arc<AtomicUsize>,
        /// Product IDs of the devices handed out ("connected"), in order.
        connects: Arc<Mutex<Vec<u16>>>,
        /// Timeout notes every `discover` call gives.
        timeouts: Vec<String>,
        /// The settings file to read the DPI from at each `discover` call.
        watch: Option<PathBuf>,
        /// The saved DPI the file had at each `discover` call.
        seen_on_disk: Arc<Mutex<Vec<Option<Setting>>>>,
        /// The handles and the timeout of every `wait` call.
        waits: Arc<Mutex<Vec<Wait>>>,
        /// Runs during the next `wait`, as if the UI sent something while
        /// the worker sleeps; that `wait` then returns
        /// [`WaitOutcome::Command`].
        during_wait: Option<Box<dyn FnOnce()>>,
    }

    impl Environment for FakeEnvironment {
        fn discover(
            &mut self,
            skip: &dyn Fn(u16, u16) -> bool,
            note: &mut dyn FnMut(String),
        ) -> Vec<Box<dyn Device + Send>> {
            self.scans.fetch_add(1, Ordering::SeqCst);
            if let Some(path) = &self.watch {
                let saved = SettingsStore::load(path).get(KEY, SettingKind::Dpi, None);
                self.seen_on_disk.lock().unwrap().push(saved);
            }
            for timeout in &self.timeouts {
                note(timeout.clone());
            }
            let found = self.found.lock().unwrap().pop_front().unwrap_or_default();
            // Like the real discovery: a skipped device is never connected.
            found
                .into_iter()
                .filter(|device| !skip(device.info().vendor_id, device.info().product_id))
                .inspect(|device| self.connects.lock().unwrap().push(device.info().product_id))
                .collect()
        }

        fn watch_g_hub(&mut self) -> Option<WaitHandle> {
            self.g_hub_checks.fetch_add(1, Ordering::SeqCst);
            self.g_hub.load(Ordering::SeqCst).then_some(G_HUB_HANDLE)
        }

        // The test moves the clock with `turn_at`; the wait only records.
        fn wait(&mut self, handles: &[WaitHandle], timeout: Option<Duration>) -> WaitOutcome {
            self.waits.lock().unwrap().push(Wait {
                handles: handles.to_vec(),
                timeout,
            });
            if let Some(during_wait) = self.during_wait.take() {
                during_wait();
                return WaitOutcome::Command;
            }
            let signalled = self.signalled.lock().unwrap();
            handles
                .iter()
                .position(|handle| signalled.contains(handle))
                .map_or(WaitOutcome::Timeout, WaitOutcome::Handle)
        }
    }

    /// A fresh folder under the system temp folder; removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("omnigear-devices-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("settings.txt")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    type TestWorker = Worker<FakeEnvironment, Box<dyn FnMut(Msg) -> bool>>;

    /// A worker with a fake system, the test's ends of its channels and
    /// its settings file.
    struct Harness {
        worker: TestWorker,
        found: Found,
        g_hub: Arc<AtomicBool>,
        g_hub_checks: Arc<AtomicUsize>,
        signalled: Arc<Mutex<Vec<WaitHandle>>>,
        scans: Arc<AtomicUsize>,
        connects: Arc<Mutex<Vec<u16>>>,
        messages: Arc<Mutex<Vec<Msg>>>,
        /// What `send` answers: `false` means the UI is gone.
        accept: Arc<AtomicBool>,
        commands: Sender<Command>,
        receiver: Receiver<Command>,
        path: PathBuf,
        start: Instant,
    }

    impl Harness {
        /// Creates a worker that saves to `path` and starts with `store`.
        fn new(path: &Path, store: SettingsStore) -> Self {
            let environment = FakeEnvironment::default();
            let found = Arc::clone(&environment.found);
            let g_hub = Arc::clone(&environment.g_hub);
            let g_hub_checks = Arc::clone(&environment.g_hub_checks);
            let signalled = Arc::clone(&environment.signalled);
            let scans = Arc::clone(&environment.scans);
            let connects = Arc::clone(&environment.connects);
            let messages = Arc::new(Mutex::new(Vec::new()));
            let accept = Arc::new(AtomicBool::new(true));
            let sink = Arc::clone(&messages);
            let answer = Arc::clone(&accept);
            let send: Box<dyn FnMut(Msg) -> bool> = Box::new(move |msg| {
                sink.lock().unwrap().push(msg);
                answer.load(Ordering::SeqCst)
            });
            let (commands, receiver) = mpsc::channel();
            // The save-failure test gives a path that cannot be written.
            let _ = store.save(path);
            Self {
                worker: Worker::new(environment, send, store, Some(path.to_owned())),
                found,
                g_hub,
                g_hub_checks,
                signalled,
                scans,
                connects,
                messages,
                accept,
                commands,
                receiver,
                path: path.to_owned(),
                start: Instant::now(),
            }
        }

        /// Makes the next `discover` call find `devices`.
        fn will_find(&self, devices: Vec<Box<dyn Device + Send>>) {
            self.found.lock().unwrap().push_back(devices);
        }

        /// Runs one turn at `offset` after the start.
        fn turn_at(&mut self, offset: Duration) {
            let now = self.start + offset;
            assert!(self.worker.turn(&self.receiver, now));
        }

        /// Makes the running G HUB exit: its watch handle is signalled.
        fn g_hub_exits(&self) {
            self.g_hub.store(false, Ordering::SeqCst);
            *self.signalled.lock().unwrap() = vec![G_HUB_HANDLE];
        }

        fn g_hub_checks(&self) -> usize {
            self.g_hub_checks.load(Ordering::SeqCst)
        }

        fn apply(&self, setting: Setting) {
            self.commands.send(Command::Apply(KEY, setting)).unwrap();
        }

        /// The saved value of `kind`, after writing any change that waits
        /// for [`SAVE_DELAY`].
        fn saved(&mut self, kind: SettingKind, connection: Option<Connection>) -> Option<Setting> {
            self.worker.finish();
            self.on_disk(kind, connection)
        }

        /// The value of `kind` in the settings file as it is now.
        fn on_disk(&self, kind: SettingKind, connection: Option<Connection>) -> Option<Setting> {
            SettingsStore::load(&self.path).get(KEY, kind, connection)
        }

        fn take_messages(&self) -> Vec<Msg> {
            mem::take(&mut *self.messages.lock().unwrap())
        }

        fn last_view(&self) -> Option<DeviceView> {
            self.messages
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find_map(|msg| match msg {
                    Msg::DevicesChanged(views) => views.first().cloned(),
                    _ => None,
                })
        }
    }

    fn dpi(value: u32) -> Dpi {
        Dpi::new(value).unwrap()
    }

    /// The values a mouse has before OmniGear touches it.
    fn factory_values() -> Vec<Setting> {
        vec![
            Setting::Dpi(dpi(800)),
            Setting::DpiXy {
                x: dpi(800),
                y: dpi(800),
            },
            Setting::PollingRate(PollingRate::Hz1000),
            Setting::LiftOff(LiftOff::Low),
        ]
    }

    /// A store with the owner's values: 1600 DPI, high lift-off, 8000 Hz
    /// wireless and 1000 Hz wired.
    fn saved_store() -> SettingsStore {
        let mut store = SettingsStore::default();
        store.set(KEY, Setting::Dpi(dpi(1600)), None);
        store.set(
            KEY,
            Setting::DpiXy {
                x: dpi(1600),
                y: dpi(1600),
            },
            None,
        );
        store.set(KEY, Setting::LiftOff(LiftOff::High), None);
        store.set(
            KEY,
            Setting::PollingRate(PollingRate::Hz8000),
            Some(Connection::Wireless),
        );
        store.set(
            KEY,
            Setting::PollingRate(PollingRate::Hz1000),
            Some(Connection::Wired),
        );
        store
    }

    /// What re-applying [`saved_store`] sends on `connection`, in any order.
    fn saved_settings(connection: Connection) -> Vec<Setting> {
        let rate = match connection {
            Connection::Wireless => PollingRate::Hz8000,
            Connection::Wired => PollingRate::Hz1000,
        };
        vec![
            Setting::DpiXy {
                x: dpi(1600),
                y: dpi(1600),
            },
            Setting::PollingRate(rate),
            Setting::LiftOff(LiftOff::High),
        ]
    }

    fn sorted(mut settings: Vec<Setting>) -> Vec<String> {
        let mut texts: Vec<String> = settings.drain(..).map(|s| format!("{s:?}")).collect();
        texts.sort();
        texts
    }

    fn applied(script: &Shared) -> Vec<Setting> {
        script.lock().unwrap().applied.clone()
    }

    fn failures(messages: &[Msg]) -> Vec<DeviceFailure> {
        messages
            .iter()
            .filter_map(|msg| match msg {
                Msg::ApplyFailed(failure) => Some(*failure),
                _ => None,
            })
            .collect()
    }

    fn device_lists(messages: &[Msg]) -> usize {
        messages
            .iter()
            .filter(|msg| matches!(msg, Msg::DevicesChanged(_)))
            .count()
    }

    #[test]
    fn first_connect_saves_current_values() {
        let dir = TempDir::new("first");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);

        harness.worker.start(harness.start);

        assert_eq!(applied(&script), Vec::<Setting>::new());
        assert_eq!(
            harness.saved(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(800)))
        );
        assert_eq!(
            harness.saved(SettingKind::LiftOff, None),
            Some(Setting::LiftOff(LiftOff::Low))
        );
        assert_eq!(
            harness.saved(SettingKind::PollingRate, Some(Connection::Wireless)),
            Some(Setting::PollingRate(PollingRate::Hz1000))
        );
        assert_eq!(harness.saved(SettingKind::PollingRate, None), None);
        let view = harness.last_view().unwrap();
        assert_eq!(view.connection, Some(Connection::Wireless));
        assert_eq!(view.battery, Some(Battery::new(80, false).unwrap()));
    }

    #[test]
    fn reconnect_applies_saved_values() {
        let dir = TempDir::new("reconnect");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);

        harness.worker.start(harness.start);

        assert_eq!(
            sorted(applied(&script)),
            sorted(saved_settings(Connection::Wireless))
        );
        script.lock().unwrap().applied.clear();
        script
            .lock()
            .unwrap()
            .events
            .extend([Ok(Some(DeviceEvent::Disconnected))]);
        harness.turn_at(Duration::from_millis(10));
        assert_eq!(harness.last_view().unwrap().connection, None);
        assert_eq!(applied(&script), Vec::<Setting>::new());
        script
            .lock()
            .unwrap()
            .events
            .extend([Ok(Some(DeviceEvent::Connected))]);

        harness.turn_at(Duration::from_millis(20));

        assert_eq!(
            sorted(applied(&script)),
            sorted(saved_settings(Connection::Wireless))
        );
        // Host mode first, before any value (the mouse wakes in onboard mode).
        assert_eq!(script.lock().unwrap().take_control_calls, [0]);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wireless)
        );
    }

    #[test]
    fn reconnect_whose_take_control_loses_the_link_sends_nothing() {
        let dir = TempDir::new("take-control-fails");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script.lock().unwrap().apply_calls.clear();
        harness.take_messages();
        {
            let mut script = script.lock().unwrap();
            script.take_control_errors.push_back(Error::Disconnected);
            script.events.push_back(Ok(Some(DeviceEvent::Disconnected)));
        }
        harness.turn_at(Duration::from_millis(10));
        harness.take_messages();
        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Connected)));

        harness.turn_at(Duration::from_millis(20));

        assert_eq!(script.lock().unwrap().apply_calls, Vec::<Setting>::new());
        let messages = harness.take_messages();
        assert_eq!(
            failures(&messages),
            [DeviceFailure {
                device: KEY,
                action: FailedAction::TakeControl,
                setting: None,
                reason: FailureReason::NotConnected,
            }]
        );
        // Still shown as not connected: the list did not change.
        assert_eq!(device_lists(&messages), 0);
    }

    #[test]
    fn log_records_events_take_control_and_restores() {
        let dir = TempDir::new("log");
        let log = dir.0.join("worker.log");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.log_to(&log).unwrap();
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script.lock().unwrap().events.extend([
            Ok(Some(DeviceEvent::Disconnected)),
            Ok(Some(DeviceEvent::Connected)),
        ]);
        script
            .lock()
            .unwrap()
            .notes
            .push("10 01 41 11 62 a9 40".to_owned());
        harness.turn_at(Duration::from_millis(10));

        harness.turn_at(Duration::from_millis(20));

        let text = fs::read_to_string(&log).unwrap();
        for expected in [
            "OmniGear device worker started",
            "rescan found PRO X SUPERLIGHT 2 (Wireless)",
            "PRO X SUPERLIGHT 2: received 10 01 41 11 62 a9 40",
            "event Ok(Some(Disconnected))",
            "event Ok(Some(Connected))",
            "take control: ok",
            "restore LiftOff(High): ok",
        ] {
            assert!(text.contains(expected), "{expected} missing in:\n{text}");
        }
    }

    #[test]
    fn lost_handle_rescan_finds_cable_and_applies_its_rate() {
        let dir = TempDir::new("rescan");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (receiver, receiver_script) =
            ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![receiver]);
        harness.worker.start(harness.start);
        receiver_script
            .lock()
            .unwrap()
            .events
            .push_back(Err(Error::Disconnected));
        harness.turn_at(Duration::from_millis(10));
        assert_eq!(harness.last_view().unwrap().connection, None);
        let (cable, cable_script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![cable]);

        harness.turn_at(RESCAN_INTERVAL);

        assert_eq!(
            sorted(applied(&cable_script)),
            sorted(saved_settings(Connection::Wired))
        );
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wired)
        );
    }

    #[test]
    fn connected_device_is_not_rescanned() {
        let dir = TempDir::new("no-rescan");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness.turn_at(RESCAN_INTERVAL * 2);

        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn settings_are_written_once_after_the_last_change() {
        let dir = TempDir::new("debounce");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.apply(Setting::Dpi(dpi(2000)));
        harness.turn_at(Duration::from_millis(10));
        harness.apply(Setting::Dpi(dpi(2050)));
        harness.turn_at(Duration::from_millis(300));

        // 500 ms after the first change, but not after the last one.
        harness.turn_at(Duration::from_millis(10) + SAVE_DELAY);
        assert_eq!(
            harness.on_disk(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );
        harness.turn_at(Duration::from_millis(300) + SAVE_DELAY);

        assert_eq!(
            harness.on_disk(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(2050)))
        );
    }

    #[test]
    fn waiting_change_is_written_when_the_worker_stops() {
        let dir = TempDir::new("save-on-exit");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.apply(Setting::Dpi(dpi(2000)));
        harness.turn_at(Duration::from_millis(10));
        assert_eq!(
            harness.on_disk(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );
        let Harness {
            worker,
            commands,
            receiver,
            path,
            ..
        } = harness;
        drop(commands);

        worker.run(&receiver);

        assert_eq!(
            SettingsStore::load(&path).get(KEY, SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(2000)))
        );
    }

    #[test]
    fn change_is_on_disk_before_a_slow_rescan() {
        let dir = TempDir::new("save-before-rescan");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.environment.watch = Some(dir.file());
        let seen = Arc::clone(&harness.worker.environment.seen_on_disk);
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.apply(Setting::Dpi(dpi(2000)));
        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.turn_at(Duration::from_millis(300));
        assert_eq!(
            harness.on_disk(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );

        harness.turn_at(RESCAN_INTERVAL + Duration::from_millis(100));

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "discover ran for the rescan");
        assert_eq!(seen[1], Some(Setting::Dpi(dpi(2000))));
    }

    #[test]
    fn rescan_logs_probe_timeouts() {
        let dir = TempDir::new("probe-log");
        let log = dir.0.join("worker.log");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.environment.timeouts = vec!["probe of C54D: ping timed out".to_owned()];
        harness.worker.log_to(&log).unwrap();

        harness.worker.start(harness.start);

        let text = fs::read_to_string(&log).unwrap();
        assert!(text.contains("probe of C54D: ping timed out"), "{text}");
    }

    #[test]
    fn burst_of_requests_sends_only_the_latest_value() {
        let dir = TempDir::new("burst");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script.lock().unwrap().applied.clear();
        for value in (1650..=2000).step_by(50) {
            harness.apply(Setting::Dpi(dpi(value)));
        }

        harness.turn_at(Duration::from_millis(10));

        assert_eq!(applied(&script), [Setting::Dpi(dpi(2000))]);
        assert_eq!(
            harness.saved(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(2000)))
        );
        // The X/Y value follows, so the next connect does not undo it.
        assert_eq!(
            harness.saved(SettingKind::DpiXy, None),
            Some(Setting::DpiXy {
                x: dpi(2000),
                y: dpi(2000)
            })
        );
    }

    #[test]
    fn out_of_range_value_is_rejected_before_any_io() {
        let dir = TempDir::new("range");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script.lock().unwrap().apply_calls.clear();
        harness.take_messages();
        // On a step of 10 (the step below 1000), not of 50 (above).
        harness.apply(Setting::Dpi(dpi(11_130)));
        harness.apply(Setting::PollingRate(PollingRate::Hz8000));

        harness.turn_at(Duration::from_millis(10));

        assert_eq!(script.lock().unwrap().apply_calls, Vec::<Setting>::new());
        let failures = failures(&harness.take_messages());
        let expected = [SettingKind::Dpi, SettingKind::PollingRate].map(|setting| DeviceFailure {
            device: KEY,
            action: FailedAction::Apply,
            setting: Some(setting),
            reason: FailureReason::InvalidValue,
        });
        assert_eq!(failures, expected);
        assert_eq!(
            harness.saved(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );
    }

    #[test]
    fn apply_failure_keeps_saved_value_and_reports_error() {
        let dir = TempDir::new("apply-fails");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.take_messages();
        script
            .lock()
            .unwrap()
            .apply_errors
            .extend([Error::Timeout, Error::Timeout]);
        harness.apply(Setting::Dpi(dpi(3200)));

        harness.turn_at(Duration::from_millis(10));

        // A timeout is tried once more before it counts.
        assert_eq!(script.lock().unwrap().apply_calls.len(), 2 + 3);
        let view = harness.last_view().unwrap();
        assert!(view.settings.contains(&Setting::Dpi(dpi(1600))));
        assert_eq!(view.connection, None);
        let failures = failures(&harness.take_messages());
        assert_eq!(
            failures,
            [DeviceFailure {
                device: KEY,
                action: FailedAction::Apply,
                setting: Some(SettingKind::Dpi),
                reason: FailureReason::TimedOut,
            }]
        );
        assert_eq!(
            harness.saved(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );
    }

    #[test]
    fn apply_while_disconnected_is_reported_without_io() {
        let dir = TempDir::new("asleep");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.turn_at(Duration::from_millis(10));
        script.lock().unwrap().apply_calls.clear();
        harness.take_messages();
        harness.apply(Setting::Dpi(dpi(3200)));

        harness.turn_at(Duration::from_millis(20));

        assert_eq!(script.lock().unwrap().apply_calls, Vec::<Setting>::new());
        let failures = failures(&harness.take_messages());
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert_eq!(failures[0].reason, FailureReason::NotConnected);
    }

    #[test]
    fn save_failure_is_reported_and_value_kept_in_memory() {
        let dir = TempDir::new("save-fails");
        // A file where the folder of the settings file should be.
        let blocker = dir.0.join("blocker");
        fs::write(&blocker, "").unwrap();
        let mut harness = Harness::new(&blocker.join("settings.txt"), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.take_messages();
        harness.apply(Setting::LiftOff(LiftOff::Medium));
        harness.turn_at(Duration::from_millis(10));

        harness.turn_at(Duration::from_millis(10) + SAVE_DELAY);

        let view = harness.last_view().unwrap();
        assert!(view.settings.contains(&Setting::LiftOff(LiftOff::Medium)));
        let messages = harness.take_messages();
        let saves: Vec<&Msg> = messages
            .iter()
            .filter(|msg| matches!(msg, Msg::SaveFailed(SaveFailure::Io(_))))
            .collect();
        assert_eq!(saves.len(), 1, "{messages:?}");
        // The worker keeps going.
        harness.apply(Setting::LiftOff(LiftOff::Low));
        harness.turn_at(Duration::from_millis(20) + SAVE_DELAY);
        assert_eq!(
            applied(&script).last(),
            Some(&Setting::LiftOff(LiftOff::Low))
        );
    }

    #[test]
    fn g_hub_exit_wakes_the_worker_and_reapplies() {
        let dir = TempDir::new("g-hub");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.g_hub.store(true, Ordering::SeqCst);
        let (first, first_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        first_script.lock().unwrap().handles = vec![WaitHandle(7)];
        harness.will_find(vec![first]);
        harness.worker.start(harness.start);
        assert!(harness.take_messages().contains(&Msg::GHubRunning(true)));
        let (second, second_script) =
            ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![second]);
        harness.g_hub_exits();

        // The exit ends the wait; the next turn handles it.
        harness.turn_at(Duration::from_millis(10));
        harness.turn_at(Duration::from_millis(20));

        assert_eq!(
            harness.worker.environment.waits.lock().unwrap()[0],
            Wait {
                handles: vec![WaitHandle(7), G_HUB_HANDLE],
                timeout: None,
            }
        );
        assert!(harness.take_messages().contains(&Msg::GHubRunning(false)));
        assert_eq!(
            sorted(applied(&second_script)),
            sorted(saved_settings(Connection::Wireless))
        );
        // The exited G HUB is not waited on again; the devices opened
        // again are drained before the worker sleeps.
        let waits = harness.worker.environment.waits.lock().unwrap();
        assert_eq!(
            waits[1],
            Wait {
                handles: Vec::new(),
                timeout: Some(Duration::ZERO),
            }
        );
    }

    #[test]
    fn g_hub_is_checked_on_start_rescan_connect_and_window_shown() {
        let dir = TempDir::new("g-hub-checks");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        assert_eq!(harness.g_hub_checks(), 1, "at start");
        harness.turn_at(Duration::from_millis(10));
        assert_eq!(harness.g_hub_checks(), 1, "not on an idle turn");

        harness.g_hub.store(true, Ordering::SeqCst);
        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(Duration::from_millis(20));
        assert_eq!(harness.g_hub_checks(), 2, "when the window is shown");
        assert!(harness.take_messages().contains(&Msg::GHubRunning(true)));

        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.turn_at(Duration::from_millis(30));
        assert_eq!(harness.g_hub_checks(), 2, "not on a disconnect");
        harness.turn_at(RESCAN_INTERVAL);
        assert_eq!(harness.g_hub_checks(), 3, "on a rescan");

        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Connected)));
        harness.turn_at(RESCAN_INTERVAL + Duration::from_millis(10));
        assert_eq!(harness.g_hub_checks(), 4, "when a device connects");
    }

    #[test]
    fn rescans_never_connect_the_connected_mouse_again() {
        let dir = TempDir::new("skip-connected");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (mouse, _mouse_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        let (other, other_script) =
            ScriptedDevice::boxed_with_id(OTHER_PRODUCT_ID, Connection::Wired, &factory_values());
        harness.will_find(vec![mouse, other]);
        harness.worker.start(harness.start);
        // The second device loses its handle; it stays missing.
        other_script
            .lock()
            .unwrap()
            .events
            .push_back(Err(Error::Disconnected));
        harness.turn_at(Duration::from_millis(10));

        for round in 1..=3 {
            let (again, _again_script) =
                ScriptedDevice::boxed(Connection::Wireless, &factory_values());
            harness.will_find(vec![again]);
            harness.turn_at(RESCAN_INTERVAL * round);
        }

        assert_eq!(harness.scans.load(Ordering::SeqCst), 4);
        assert_eq!(
            *harness.connects.lock().unwrap(),
            [KEY_PRODUCT_ID, OTHER_PRODUCT_ID]
        );
    }

    #[test]
    fn device_without_handle_is_forgotten_after_a_long_time() {
        let dir = TempDir::new("forget");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script
            .lock()
            .unwrap()
            .events
            .push_back(Err(Error::Disconnected));
        harness.turn_at(Duration::from_millis(10));
        harness.turn_at(FORGET_AFTER.checked_sub(Duration::from_secs(1)).unwrap());
        assert!(harness.last_view().is_some());

        harness.turn_at(FORGET_AFTER + Duration::from_secs(1));

        let messages = harness.take_messages();
        assert_eq!(messages.last(), Some(&Msg::DevicesChanged(Vec::new())));
        // The saved settings stay.
        assert_eq!(
            harness.saved(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );
    }

    #[test]
    fn sleeping_device_whose_handle_drops_is_forgotten_only_after_a_long_time() {
        let dir = TempDir::new("forget-after-sleep");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.turn_at(Duration::from_millis(10));
        // Asleep for longer than FORGET_AFTER, then the receiver is unplugged.
        let unplugged = FORGET_AFTER * 2;
        script
            .lock()
            .unwrap()
            .events
            .push_back(Err(Error::Disconnected));
        harness.turn_at(unplugged);
        harness.turn_at(unplugged + Duration::from_secs(1));
        assert!(harness.last_view().is_some());

        harness.turn_at(unplugged + FORGET_AFTER + Duration::from_secs(1));

        let messages = harness.take_messages();
        assert_eq!(messages.last(), Some(&Msg::DevicesChanged(Vec::new())));
    }

    #[test]
    fn sleeping_device_is_kept_for_a_long_time_after_g_hub_stops() {
        let dir = TempDir::new("forget-after-g-hub");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.g_hub.store(true, Ordering::SeqCst);
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.turn_at(Duration::from_millis(10));
        // G HUB stops after a long sleep; the rescans find nothing.
        let stopped = FORGET_AFTER * 2;
        harness.g_hub_exits();

        harness.turn_at(stopped);
        harness.turn_at(stopped + Duration::from_secs(1));

        assert!(harness.last_view().is_some());
    }

    #[test]
    fn unchanged_device_list_is_not_sent_again() {
        let dir = TempDir::new("publish-once");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.turn_at(Duration::from_millis(10));
        harness.take_messages();

        // Asleep: rescans find nothing, again and again.
        for round in 1..=4 {
            harness.turn_at(RESCAN_INTERVAL * round);
        }

        assert_eq!(device_lists(&harness.take_messages()), 0);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 5);
    }

    #[test]
    fn start_reports_searching_before_the_first_list() {
        let dir = TempDir::new("searching");
        let mut harness = Harness::new(&dir.file(), saved_store());

        harness.worker.start(harness.start);

        assert_eq!(
            harness.take_messages(),
            [Msg::SearchingDevices, Msg::DevicesChanged(Vec::new())]
        );
    }

    #[test]
    fn rejected_saved_dpi_xy_falls_back_to_saved_dpi() {
        let dir = TempDir::new("dpi-fallback");
        let mut store = saved_store();
        // Off the 10 DPI step the device has below 1000.
        store.set(
            KEY,
            Setting::DpiXy {
                x: dpi(175),
                y: dpi(175),
            },
            None,
        );
        let mut harness = Harness::new(&dir.file(), store);
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);

        harness.worker.start(harness.start);

        assert!(applied(&script).contains(&Setting::Dpi(dpi(1600))));
        assert_eq!(failures(&harness.take_messages()), []);
    }

    #[test]
    fn first_seen_connection_saves_only_its_rate() {
        let dir = TempDir::new("new-connection");
        let mut store = SettingsStore::default();
        store.set(KEY, Setting::Dpi(dpi(1600)), None);
        store.set(
            KEY,
            Setting::DpiXy {
                x: dpi(1600),
                y: dpi(1600),
            },
            None,
        );
        store.set(KEY, Setting::LiftOff(LiftOff::High), None);
        store.set(
            KEY,
            Setting::PollingRate(PollingRate::Hz8000),
            Some(Connection::Wireless),
        );
        let mut harness = Harness::new(&dir.file(), store);
        let (cable, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![cable]);

        harness.worker.start(harness.start);

        assert_eq!(
            sorted(applied(&script)),
            sorted(vec![
                Setting::DpiXy {
                    x: dpi(1600),
                    y: dpi(1600)
                },
                Setting::LiftOff(LiftOff::High),
            ])
        );
        assert_eq!(
            harness.saved(SettingKind::PollingRate, Some(Connection::Wired)),
            Some(Setting::PollingRate(PollingRate::Hz1000))
        );
        assert_eq!(
            harness.saved(SettingKind::PollingRate, Some(Connection::Wireless)),
            Some(Setting::PollingRate(PollingRate::Hz8000))
        );
        assert_eq!(
            harness.saved(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );
    }

    #[test]
    fn ui_gone_stops_worker() {
        let dir = TempDir::new("ui-gone");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.accept.store(false, Ordering::SeqCst);

        harness.worker.start(harness.start);
        let keep_going = harness
            .worker
            .turn(&harness.receiver, harness.start + Duration::from_millis(10));

        assert!(!keep_going);
    }

    #[test]
    fn request_during_a_write_waits_and_only_its_latest_value_is_sent() {
        let dir = TempDir::new("in-flight");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script.lock().unwrap().applied.clear();
        let commands = harness.commands.clone();
        let mut first_write = true;
        script.lock().unwrap().during_apply = Some(Box::new(move || {
            if mem::take(&mut first_write) {
                for value in [1700, 1750, 1800] {
                    commands
                        .send(Command::Apply(KEY, Setting::Dpi(dpi(value))))
                        .unwrap();
                }
            }
        }));
        harness.apply(Setting::Dpi(dpi(1650)));

        harness.turn_at(Duration::from_millis(10));

        assert_eq!(
            applied(&script),
            [Setting::Dpi(dpi(1650)), Setting::Dpi(dpi(1800))]
        );
    }

    #[test]
    fn receiver_link_down_then_rescan_finds_cable_and_reapplies() {
        let dir = TempDir::new("cable-in");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (receiver, receiver_script) =
            ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![receiver]);
        harness.worker.start(harness.start);
        // Plugging the cable in makes the receiver report link down; its
        // handle stays open.
        receiver_script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.turn_at(Duration::from_millis(10));
        let (cable, cable_script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![cable]);

        harness.turn_at(RESCAN_INTERVAL);

        assert_eq!(
            sorted(applied(&cable_script)),
            sorted(saved_settings(Connection::Wired))
        );
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wired)
        );
        assert_eq!(
            *harness.connects.lock().unwrap(),
            [KEY_PRODUCT_ID, KEY_PRODUCT_ID]
        );
    }

    #[test]
    fn closed_command_channel_stops_worker() {
        let dir = TempDir::new("stop");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.start(harness.start);
        let (sender, receiver) = mpsc::channel::<Command>();
        drop(sender);

        let keep_going = harness.worker.turn(&receiver, harness.start);

        assert!(!keep_going);
    }

    /// The timeouts of every `wait` call so far.
    fn wait_timeouts(harness: &Harness) -> Vec<Option<Duration>> {
        let waits = harness.worker.environment.waits.lock().unwrap();
        waits.iter().map(|wait| wait.timeout).collect()
    }

    #[test]
    fn idle_worker_has_no_deadline_when_g_hub_is_not_running() {
        let dir = TempDir::new("idle");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness.turn_at(Duration::from_secs(1));

        // No timer at all: the mouse is connected and nothing is to save.
        assert_eq!(wait_timeouts(&harness), [None]);
    }

    #[test]
    fn waiting_change_wakes_the_worker_to_save_it() {
        let dir = TempDir::new("save-deadline");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.apply(Setting::Dpi(dpi(2000)));

        harness.turn_at(Duration::from_millis(10));

        assert_eq!(wait_timeouts(&harness), [Some(SAVE_DELAY)]);
    }

    #[test]
    fn rescan_deadline_only_while_a_device_is_missing() {
        let dir = TempDir::new("rescan-deadline");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::from_millis(10));
        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));

        harness.turn_at(Duration::from_millis(20));

        assert_eq!(
            wait_timeouts(&harness),
            [
                None,
                Some(
                    RESCAN_INTERVAL
                        .checked_sub(Duration::from_millis(20))
                        .unwrap()
                ),
            ]
        );
    }

    #[test]
    fn worker_waits_on_the_handles_of_its_open_devices() {
        let dir = TempDir::new("handles");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        script.lock().unwrap().handles = vec![WaitHandle(7), WaitHandle(9)];
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness.turn_at(Duration::from_millis(10));

        let waits = harness.worker.environment.waits.lock().unwrap();
        assert_eq!(waits[0].handles, [WaitHandle(7), WaitHandle(9)]);
        // Reports are collected, never waited for, by the device itself.
        assert_eq!(script.lock().unwrap().poll_timeouts, [Duration::ZERO]);
    }

    #[test]
    fn failed_read_drops_the_device_instead_of_spinning() {
        let dir = TempDir::new("failed-read");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        {
            let mut script = script.lock().unwrap();
            script.handles = vec![WaitHandle(7)];
            script.events.push_back(Err(Error::Transport {
                message: "read failed".to_owned(),
            }));
        }
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness.turn_at(Duration::from_millis(10));

        // The signalled event of the dead device is not waited on again.
        let waits = harness.worker.environment.waits.lock().unwrap();
        assert_eq!(
            *waits,
            [Wait {
                handles: Vec::new(),
                timeout: Some(
                    RESCAN_INTERVAL
                        .checked_sub(Duration::from_millis(10))
                        .unwrap()
                ),
            }]
        );
        drop(waits);
        assert_eq!(harness.last_view().unwrap().connection, None);
    }

    #[test]
    fn dropped_sender_wakes_the_worker() {
        let dir = TempDir::new("sender-dropped");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let (sender, receiver) = mpsc::channel::<Command>();
        harness.worker.environment.during_wait = Some(Box::new(move || drop(sender)));

        let keep_going = harness
            .worker
            .turn(&receiver, harness.start + Duration::from_millis(10));

        assert!(!keep_going);
        // It slept first, without a time limit.
        assert_eq!(wait_timeouts(&harness), [None]);
    }

    #[test]
    fn worker_handles_every_waiting_event_before_it_sleeps() {
        let dir = TempDir::new("drain");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let low = Battery::new(15, false).unwrap();
        script.lock().unwrap().events.extend([
            Ok(Some(DeviceEvent::Battery(low))),
            Ok(Some(DeviceEvent::Disconnected)),
        ]);

        harness.turn_at(Duration::from_millis(10));

        let view = harness.last_view().unwrap();
        assert_eq!(view.battery, Some(low));
        assert_eq!(view.connection, None);
        assert_eq!(wait_timeouts(&harness).len(), 1);
    }

    #[test]
    fn device_with_more_events_than_one_turn_takes_keeps_the_worker_awake() {
        let dir = TempDir::new("drain-limit");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let battery = Battery::new(50, false).unwrap();
        script
            .lock()
            .unwrap()
            .events
            .extend((0..=DRAIN_LIMIT).map(|_| Ok(Some(DeviceEvent::Battery(battery)))));

        harness.turn_at(Duration::from_millis(10));
        harness.turn_at(Duration::from_millis(20));

        assert_eq!(wait_timeouts(&harness), [Some(Duration::ZERO), None]);
    }

    #[test]
    fn events_read_during_a_rescan_are_collected_before_the_worker_sleeps() {
        let dir = TempDir::new("drain-after-rescan");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.start(harness.start);
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        // Read while the saved settings were sent, kept by the driver.
        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.will_find(vec![device]);

        harness.turn_at(RESCAN_INTERVAL);
        assert_eq!(wait_timeouts(&harness), [Some(Duration::ZERO)]);
        harness.turn_at(RESCAN_INTERVAL + Duration::from_millis(10));

        assert_eq!(harness.last_view().unwrap().connection, None);
    }

    #[test]
    fn g_hub_is_checked_once_when_a_rescan_and_a_check_fall_together() {
        let dir = TempDir::new("g-hub-once");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.start(harness.start);
        assert_eq!(harness.g_hub_checks(), 1, "at start");
        harness.commands.send(Command::WindowShown).unwrap();

        // No device yet, so the rescan is due too.
        harness.turn_at(RESCAN_INTERVAL);

        assert_eq!(harness.g_hub_checks(), 2);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
    }
}
