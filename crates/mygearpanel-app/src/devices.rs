//! The device worker: the thread that owns the connected devices.
//!
//! The mouse does not store the values MyGearPanel sets (host mode, see
//! `docs/protocols/logitech.md`, "Decisions"), so the worker sends the saved
//! settings again on every connect: at start, when a device reports
//! [`DeviceEvent::Connected`] (wake up, power on, back in range), when a
//! rescan finds a device again (cable plugged in or out) and when G HUB
//! stops. When SteelSeries GG stops, the worker sends the saved settings
//! again and redraws the OLED display on connected SteelSeries devices. On
//! unlock or wake from sleep (`Command::SetSession`), the worker
//! redraws OLED displays and sends saved settings again to connected devices
//! with lighting, in case volatile lighting RAM was reset while asleep. The
//! first time a device is seen it has no saved settings: what it
//! uses on its own ([`Device::own_settings`]) is saved before the worker takes control of it,
//! and then sent. Other values are read after that and saved, and not sent. For a Logitech
//! mouse see `docs/protocols/logitech.md`, "Decisions".
//!
//! A headset that keeps its settings itself is read instead, and one that
//! never reports on its own is asked, see the `asked` module, also for a
//! wireless keyboard that keeps its settings and sleeps. What a keyboard has
//! stored is saved before its first change: see the `backup` module. How the
//! levels of the batteries are written down: see the `batteries` module. The light
//! that a keyboard stores is saved too, because it does not tell all of it: see the
//! `stored_light` module. The colors of single keys that it stores: see the `key_colors`
//! module, the pairs of keys: see the `key_pairs` module, and what single keys do: see the
//! `stored_keys` module. The macros that such keys play: see the `key_macros` module. When
//! such a table is read: see the `stored_tables` module. When the version of the firmware is
//! read: see the `firmware` module.
//!
//! The settings file is written [`SAVE_DELAY`] after the last change and
//! when the worker stops, so a dragged slider costs one write. A change is
//! saved once the device took it; only at the exit it is saved first, but not the
//! light that a keyboard stores.
//!
//! A keyboard that MyGearPanel controls while it runs: see the `controlled`
//! module. A device that the user lets use its own memory gets no settings: see the `memory`
//! module.
//!
//! Between turns the worker sleeps until a device has a report, a command
//! arrives, G HUB exits, a device arrives, or a retry, the settings file or
//! forgetting a lost device ([`FORGET_AFTER`]) is due.
//! Devices are listed again only when told to: a device of the vendor
//! arrived, a link went down right after that, a waiting mouse woke up, the
//! window was shown with a device not connected, or a failure planned a retry
//! ([`RETRY_DELAYS`]; a few, then none, except one last for a device that
//! connects after them). With nothing to save, retry or forget it sleeps
//! without a time limit.
//! G HUB is looked for at start, on every rescan, when a device connects
//! and when the window is shown ([`Command::WindowShown`]); while it
//! runs, the worker holds the process open and its exit wakes the worker.
//!
//! The UI sends [`Command`]s; the worker answers with [`Msg`]s through a
//! [`Proxy`]. Requests for the same setting are merged: only the latest
//! value is sent, so a held arrow key costs one write in flight plus one
//! waiting. Values a device cannot take are rejected before any byte is
//! sent. Failures are reported as data ([`DeviceFailure`], [`SaveFailure`]),
//! which the UI words in its language.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(windows)]
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fmt, fs, io, mem};

use mygearpanel_core::{
    Battery, Capabilities, Connection, ControlCapabilities, DebounceLevel, Device, DeviceEvent,
    DeviceInfo, DeviceParts, DpiLevels, Equalizer, Error, FirmwareVersion, KeyChange, KeyColors,
    KeyLayer, KeyPairs, KeyboardLayout, Lighting, PartId, PointerButton, Setting, SettingKind,
    SpareBattery, StoredKeys, StoredMacros, WaitHandle,
};
use mygearpanel_ui::Proxy;
use mygearpanel_ui::shell::SessionState;

use crate::app::Msg;
use crate::battery_history::BatteryHistory;
use crate::calendar::{Date, SECONDS_PER_DAY};
use crate::control::{ControlConfig, Output, Source};
use crate::data_file::{
    DataFile, FileProblem, Loaded, SAVE_RETRY_PAUSES, app_data_file, app_data_folder,
};
use crate::effects::LightsPicture;
use crate::indicators::IndicatorStates;
#[cfg(doc)]
use crate::key_test::KeyTestMsg;
use crate::keyboard_macros::KeyboardMacros;
#[cfg(windows)]
use crate::oled::OledPlaybackState;
use crate::oled::{
    NowPlayingScroll, OLED_BATTERY_CYCLE_INTERVAL, OLED_BITMAP_LEN, OLED_SHIFT_INTERVAL,
    OLED_SHIFT_OFFSETS, OledBattery, OledCadence, OledConfig, OledInterval, OledMetric,
    OledNowPlaying, OledPicture, OledSnapshot, render_oled_frame_scrolled,
};
use crate::settings_store::{DeviceKey, SettingsStore};
use crate::simulated::{SimulatedDevices, SimulatedEnvironment};
use crate::sound_levels::Levels;
#[cfg(windows)]
use crate::sound_levels::NewestLevels;
use crate::wake::{CommandInbox, Wake};

mod asked;
mod backup;
mod batteries;
mod controlled;
pub(crate) mod curve;
mod firmware;
mod key_colors;
mod key_macros;
mod key_pairs;
mod memory;
mod part_work;
mod restore;
mod stored_keys;
mod stored_light;
mod stored_tables;

use asked::NextQuestion;
pub use asked::{
    ASK_BATTERY_EVERY, ASK_SHOWN_DEVICE_EVERY, ASK_WHILE_WINDOW_SHOWN_EVERY, COLLECT_CHANGES_EVERY,
    Shown,
};
use backup::{Backups, ChangeError};
use batteries::Batteries;
pub use batteries::BatteryPast;
use controlled::Controlled;
use firmware::Firmware;
use key_colors::Change;
use key_macros::MacroRun;
pub use key_macros::{
    MacroFailure, MacroFailureReason, MacroSave, MacroTask, MacrosState, MacrosView,
    UnfinishedChange,
};
pub use key_pairs::PairChange;
use part_work::{Held, PartWork};
use restore::Restore;
pub use restore::{
    BackupState, Comparison, LightNote, RestoreFailure, RestorePart, RestoreProblem, RestoreState,
    RestoreTask, RestoreView,
};
use stored_tables::Table;

/// How long after a failed rescan the next one runs: the first retry, the
/// second, the third. After them the worker sleeps until an event.
pub const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// A failure this long after the last rescan starts a fresh budget of
/// retries (compared when it happens; nothing wakes the worker for it).
pub const RETRY_QUIET: Duration = Duration::from_secs(60);

/// A device that connects refills the budget of retries only this long after
/// the last rescan, so a connect that a rescan itself caused (a receiver may
/// repeat its link report when it is asked something) cannot rescan forever.
/// Sooner than that it uses the next retry, or one last rescan at this time
/// when no retry is left.
pub const REFILL_AFTER: Duration = Duration::from_secs(10);

/// A link that goes down this soon after an arrival is taken as the mouse
/// moving to the cable that arrived, so the devices are listed once more.
pub const ARRIVAL_WINDOW: Duration = Duration::from_secs(5);

/// How long a device whose handle is gone stays listed as not connected
/// before the worker forgets it.
///
/// Its saved settings stay; a rescan that finds it again lists it again.
/// A mouse asleep behind a receiver keeps its handle and is never
/// forgotten.
pub const FORGET_AFTER: Duration = Duration::from_mins(10);

/// A vendor application that may overwrite MyGearPanel's settings or OLED output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VendorApp {
    /// Logitech G HUB (`0x046D`).
    LogitechGHub,
    /// SteelSeries GG (`0x1038`).
    SteelSeriesGg,
    /// Turtle Beach Swarm II (`0x10F5`).
    TurtleBeachSwarm,
    /// Corsair iCUE (`0x1B1C`).
    CorsairIcue,
}

impl VendorApp {
    const ALL: [Self; 4] = [
        Self::LogitechGHub,
        Self::SteelSeriesGg,
        Self::TurtleBeachSwarm,
        Self::CorsairIcue,
    ];

    /// Returns the name of the application, the same in every language.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::LogitechGHub => "Logitech G HUB",
            Self::SteelSeriesGg => "SteelSeries GG",
            Self::TurtleBeachSwarm => "Turtle Beach Swarm II",
            Self::CorsairIcue => "Corsair iCUE",
        }
    }

    /// Returns the USB vendor ID of the devices this application talks to.
    #[must_use]
    pub const fn vendor_id(self) -> u16 {
        match self {
            Self::LogitechGHub => 0x046D,
            Self::SteelSeriesGg => 0x1038,
            Self::TurtleBeachSwarm => 0x10F5,
            Self::CorsairIcue => 0x1B1C,
        }
    }

    /// Tells whether the devices of this application are closed while it
    /// runs. iCUE sends up to 25 requests a second, and every open handle gets
    /// the replies, which do not name the program that asked.
    const fn needs_device_alone(self) -> bool {
        matches!(self, Self::CorsairIcue)
    }

    /// Tells whether this application counts as running also when Windows does not let us wait for
    /// its end, as when it runs as administrator. Only the next check notices the end then, so it is
    /// for those that a keyboard we control must not share.
    #[cfg(windows)]
    const fn counts_unwatched(self) -> bool {
        matches!(self, Self::CorsairIcue | Self::SteelSeriesGg)
    }

    /// Tells whether the worker leaves devices of this vendor alone while this
    /// application runs (either closing the handle for iCUE or pausing asks
    /// for Turtle Beach Swarm II).
    pub(crate) const fn leaves_device_alone(self) -> bool {
        matches!(self, Self::CorsairIcue | Self::TurtleBeachSwarm)
    }
}

/// How long after another program was noticed at a device the vendor
/// applications are not looked for again because of it. It does not grow while
/// an unknown program goes on: when iCUE starts too, often nothing else tells.
const OTHER_PROGRAM_PAUSE: Duration = Duration::from_secs(5);

/// After a silence of this length another program is logged as a new one. The
/// times are compared when it talks; nothing wakes the worker for it.
const OTHER_PROGRAM_GONE: Duration = Duration::from_mins(1);

/// How long another program must be silent until the values it may have changed
/// are read again.
const OTHER_PROGRAM_QUIET: Duration = Duration::from_millis(500);

/// Size of the diagnostic log past which it is renamed to its old file
/// and started anew, so both together stay near twice this.
pub const LOG_LIMIT: u64 = 1024 * 1024;

/// How long after the last change the settings file is written; changes
/// within this time are saved together.
pub const SAVE_DELAY: Duration = Duration::from_millis(500);

/// How long after the last change pending settings are saved to a device's own
/// memory ([`Device::save_changes`]); changes within this time are saved once.
pub const DEVICE_SAVE_DELAY: Duration = Duration::from_secs(2);

/// Longest time the app waits for its threads after the window closed (they
/// write a waiting change of the settings or preferences when they stop; the
/// device thread then also sends it to the device).
///
/// A keyboard that does not answer needs the longest: up to 0.5 s for the
/// request under way and 1.2 s until its driver gives up handing the control
/// back; without that some of its keys would not type. A request that is being
/// repeated just then can take longer than this. The rest is for the files. Threads that
/// are done earlier are not waited for.
pub const EXIT_WAIT: Duration = Duration::from_secs(2);

/// How long a change of a whole table of a keyboard takes, with the reads before and after
/// the write, and a little more. Measured: 1.05 s (sonix.md, "Key colors").
const TABLE_CHANGE_TIME: Duration = Duration::from_millis(1100);

/// How long a keyboard may be away after a change of its polling rate until
/// it counts as not connected; it takes about one second.
const RESTART_TIME: Duration = Duration::from_secs(5);

/// Most events taken from one device in one turn; the rest is taken in the
/// next turn, so a device that never stops reporting cannot stall the
/// others or the commands.
const DRAIN_LIMIT: usize = 32;

/// When the worker did not look at the keys for longer than this, a key may
/// have been pressed in another window or on the desktop of an administrator
/// prompt, though ours is in front again: nobody goes there, types and comes
/// back faster.
const LATE_EVENTS: Duration = Duration::from_millis(100);

/// How long after a sleeping device was found it is looked for once more: it may
/// be awake and only have missed its one try, and then it reports nothing.
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(5);

/// How long after the start the vendor applications are looked for once more, while a keyboard is
/// connected for which the user never chose who controls it: one of them may start at the same
/// sign-in, later than MyGearPanel, and not every keyboard shows that.
const LATE_VENDOR_CHECK: Duration = Duration::from_mins(1);

/// Something the UI asks the worker to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Send this setting to the device and save it.
    Apply(DeviceKey, Setting),
    /// Give single keys of a keyboard new colors, which it stores
    /// ([`Device::change_key_colors`]).
    ChangeKeyColors {
        /// The keyboard.
        device: DeviceKey,
        /// The keys to change. If there are none, no color is read or written.
        colors: KeyColors,
        /// Whether the keyboard shows its key colors then, whatever it shows now. If
        /// not, its light stays.
        turns_on: bool,
    },
    /// Change one pair of keys of a keyboard, which it stores ([`Device::set_key_pair`],
    /// [`Device::separate_keys`]). It is answered with [`Msg::KeyPairTaken`] or
    /// [`Msg::KeyPairRefused`], unless a newer change for the same two keys takes its
    /// place before it is sent. It does not if another change of one of these keys without
    /// Fn waits between them, in a pair or alone.
    ChangeKeyPair {
        /// The keyboard.
        device: DeviceKey,
        /// What to do with which keys.
        change: PairChange,
    },
    /// Change what one key of a keyboard does, which it stores ([`Device::change_key`]).
    /// It is answered with [`Msg::StoredKeyTaken`] or [`Msg::StoredKeyRefused`], unless a
    /// newer change takes its place before it is sent.
    ///
    /// That happens if the newer one is about the same key on the same layer, and no
    /// change of a pair with that key ([`Self::ChangeKeyPair`]) waits between them. A pair
    /// is stored without Fn, so it never stands between two changes with Fn, and a change
    /// on one layer never between two on the other. The newer one then has the
    /// [`KeyChange::seen`] of the older one, also in its answer: match an answer by layer,
    /// key and wanted work.
    ChangeStoredKey {
        /// The keyboard.
        device: DeviceKey,
        /// What to change. It was seen as the page shows it, with the changes that wait
        /// for an answer: they are sent before it.
        change: KeyChange,
    },
    /// Change the macros that a keyboard stores ([`Device::set_macros`]). That takes seconds,
    /// and no key of that keyboard is changed meanwhile. [`DeviceView::macros`] then tells
    /// whose they are, and what went wrong; [`Msg::MacroTaskOver`] follows.
    ChangeMacros {
        /// The keyboard.
        device: DeviceKey,
        /// What to do.
        task: MacroTask,
    },
    /// Update the live OLED display configuration of a device.
    SetOled(DeviceKey, OledConfig),
    /// Do something with the backup of a device whose driver can put it back
    /// ([`DeviceView::restore`]).
    Restore {
        /// The device.
        device: DeviceKey,
        /// What to do.
        task: RestoreTask,
    },
    /// Save the changed preset of this equalizer as the curve of the user's own
    /// ([`DeviceView::changed_presets`]). Nothing is written to the headset.
    SaveCurve(DeviceKey, Equalizer),
    /// Change whether and how MyGearPanel controls a keyboard.
    SetControl(DeviceKey, ControlConfig),
    /// Control a keyboard by another profile. Unlike after a changed choice,
    /// every key that a button holds is let go and a recording ends.
    SwitchProfile(DeviceKey, ControlConfig),
    /// Record the macro of a key of a keyboard that MyGearPanel controls. Every
    /// recording ends with one [`Msg::MacroRecorded`], whatever ended it.
    StartRecording(DeviceKey, PartId),
    /// End the recording, if there is one.
    StopRecording,
    /// The desktop was locked or unlocked, or the computer went to sleep or woke.
    /// OLED updates rest until the desktop can be used again; then saved settings
    /// are also applied again to connected devices with lighting. The keyboards that
    /// MyGearPanel controls show their lights on a locked desktop too.
    SetSession(SessionState),
    /// The window was shown: look for vendor apps, so the page tells whether
    /// they run, and list the devices again if there is none or one is not
    /// connected.
    WindowShown,
    /// The user sees something else of the app now.
    SetShown(Shown),
    /// The user wants these devices on the taskbar now.
    SetOnTaskbar(BTreeSet<DeviceKey>),
    /// The page draws the OLED display of this device now, or none.
    SetOledInView(Option<DeviceKey>),
    /// The page shows the effect of this keyboard now, in the window with the
    /// keyboard focus, or of none.
    SetLightsInView(Option<DeviceKey>),
    /// The page tests the keys of this keyboard now, in the window with the keyboard focus, or of
    /// none. Meanwhile its keys and its wheel do nothing else: the page hears of them
    /// ([`KeyTestMsg::Heard`]).
    SetKeyTest(Option<DeviceKey>),
    /// The page shows the battery of this device now, or of none.
    SetBatteryInView(Option<DeviceKey>),
    /// The page shows the light that this keyboard stores now, in the window with
    /// the keyboard focus, or of none.
    SetStoredLightInView(Option<DeviceKey>),
    /// The page shows the pairs of keys that this keyboard stores now, in the window
    /// with the keyboard focus, or of none.
    SetKeyPairsInView(Option<DeviceKey>),
    /// The page shows what the keys of this keyboard do on this layer now, as it stores
    /// it, in the window with the keyboard focus, or nothing of it.
    SetStoredKeysInView(Option<(DeviceKey, KeyLayer)>),
    /// The app exits, and waits for the worker until then. No command follows.
    ExitBy(Instant),
}

/// Which OS telemetry values the worker needs for its active OLED displays.
///
/// Separate from `mygearpanel_win::TelemetryRequest` because `mygearpanel-win`
/// is a Windows-only dependency while `mygearpanel-app` and its worker tests
/// compile and run on Linux too, and `mygearpanel-core` holds only device
/// protocols.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag independently enables one telemetry metric"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkerTelemetryRequest {
    /// Read overall CPU load (%).
    pub cpu_load: bool,
    /// Read CPU temperature (°C), if available.
    pub cpu_temp: bool,
    /// Read RAM usage (%).
    pub ram_percent: bool,
    /// Read NVIDIA GPU load (%).
    pub gpu_load: bool,
    /// Read NVIDIA GPU temperature (°C).
    pub gpu_temp: bool,
    /// Read local system clock (`HH:MM:SS`).
    pub clock: bool,
}

impl WorkerTelemetryRequest {
    const fn any(self) -> bool {
        self.cpu_load
            || self.cpu_temp
            || self.ram_percent
            || self.gpu_load
            || self.gpu_temp
            || self.clock
    }
}

/// One OS telemetry sample returned by [`Environment::sample_telemetry`].
///
/// Mirrors `mygearpanel_win::TelemetrySample` so the worker stays platform-independent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkerTelemetrySample {
    /// NVIDIA GPU temperature in degrees Celsius.
    pub gpu_temp_c: Option<i16>,
    /// NVIDIA GPU utilization in percent (`0..=100`).
    pub gpu_load_percent: Option<u8>,
    /// Overall CPU utilization in percent (`0..=100`).
    pub cpu_load_percent: Option<u8>,
    /// CPU temperature in degrees Celsius, if available.
    pub cpu_temp_c: Option<i16>,
    /// Physical memory usage in percent (`0..=100`).
    pub ram_percent: Option<u8>,
    /// Local wall-clock time as `(hour, minute, second)`.
    pub clock: Option<(u8, u8, u8)>,
}

/// How the UI shows one device the worker knows.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a fact of its own"
)]
pub struct DeviceView {
    /// The key of its saved settings.
    pub key: DeviceKey,
    /// IDs, name and kind.
    pub info: DeviceInfo,
    /// The name of its model where the full one does not fit ([`Device::short_name`]).
    pub short_name: Option<&'static str>,
    /// How it is connected now, or `None` if it is not connected.
    pub connection: Option<Connection>,
    /// The connection it was last found on, also while it is not connected
    /// (the polling rates belong to it).
    pub last_connection: Connection,
    /// Whether it stores all its settings itself.
    pub keeps_settings: bool,
    /// Whether its settings can be changed on `last_connection`
    /// ([`Device::takes_settings`]), and it does not use those in its own memory.
    pub takes_settings: bool,
    /// Whether it may be away because it answers another computer
    /// ([`Device::answers_one_computer`]).
    pub answers_one_computer: bool,
    /// Whether it is away because of a change of its polling rate, and is
    /// expected back in a moment.
    pub restarts: bool,
    /// What it looks like, if it is a keyboard whose layout is known.
    pub layout: Option<&'static KeyboardLayout>,
    /// What its drawing shows that none of its settings tells ([`Device::parts`]).
    pub parts: DeviceParts,
    /// What MyGearPanel can run on it besides its lights, or `None` if it cannot
    /// control it ([`Device::computer_control`]). Its layout is known if it can.
    pub control: Option<ControlCapabilities>,
    /// Whether MyGearPanel controls it now.
    pub is_controlled: bool,
    /// Whether it can work with the settings in its own memory instead of ours
    /// ([`Device::can_release_control`]). A keyboard that MyGearPanel [controls](Self::control)
    /// goes back to its own by itself.
    pub has_memory: bool,
    /// What it can do, as it reported when it was last found.
    pub capabilities: Capabilities,
    /// The settings it supports, as it reported when it was last found.
    pub supported: Vec<SettingKind>,
    /// Its settings, saved by the app or read from the device, whoever keeps them (the
    /// polling rate of its current connection).
    pub settings: Vec<Setting>,
    /// The equalizers for which a curve of the user's own is saved.
    pub custom_curves: Vec<Equalizer>,
    /// Those of them that the device may have only in part, because it did not take
    /// all of it.
    pub unfinished_curves: Vec<Equalizer>,
    /// The equalizers that use a preset with moved bands, while a curve of the user's own is
    /// saved: what they have is not saved.
    pub changed_presets: Vec<Equalizer>,
    /// Its battery, if it has one and it could be read.
    pub battery: Option<Battery>,
    /// The spare battery in its charging hub, as it was read last while its page was shown;
    /// `None` while it is not connected.
    pub spare_battery: Option<SpareBattery>,
    /// The colors of single keys that it stores, as they were read last or taken
    /// since then. A key that is missing is not known; `None`: none is.
    pub key_colors: Option<KeyColors>,
    /// The pairs of keys that it stores, as they were read last; `None`: they are not
    /// known, which is not the same as no pairs.
    pub key_pairs: Option<KeyPairs>,
    /// Whether its pairs of keys are switched on, as it told last, on whatever
    /// connection ([`DeviceEvent::PairsSwitched`]); `None`: it has never told. They may have
    /// been switched since then where the app could not hear it.
    pub pairs_on: Option<bool>,
    /// What its keys do on each layer, as it stores it and as it was read last. A layer
    /// that is missing is not known.
    pub stored_keys: BTreeMap<KeyLayer, StoredKeys>,
    /// The macros that it stores; `None` if it cannot store any.
    pub macros: Option<MacrosView>,
    /// Its backup; `None` if there is nothing to put back into such a device.
    pub restore: Option<RestoreView>,
    /// Whether its driver tells versions of its firmware ([`Device::tells_firmware`]), also
    /// while none was read.
    pub tells_firmware: bool,
    /// The versions of its firmware, as they were read last; a part whose version is not known
    /// is missing.
    pub firmware: Vec<FirmwareVersion>,
}

impl DeviceView {
    /// Tells whether its settings can be changed now.
    #[must_use]
    pub const fn can_change(&self) -> bool {
        self.connection.is_some() && self.takes_settings
    }

    /// Tells whether the user chooses where its settings come from: MyGearPanel or its own
    /// memory.
    #[must_use]
    pub const fn has_two_sources(&self) -> bool {
        self.control.is_some() || self.has_memory
    }

    /// Tells whether its settings are those [in its own memory](Self::has_memory), which can
    /// only be seen.
    #[must_use]
    pub const fn shows_memory(&self) -> bool {
        self.has_memory && !self.takes_settings
    }

    /// Returns the layout of a keyboard that MyGearPanel can control.
    #[must_use]
    pub fn controlled_layout(&self) -> Option<&'static KeyboardLayout> {
        self.layout.filter(|_| self.control.is_some())
    }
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
    /// Making a device that was found or reconnected take its settings from
    /// the computer (Logitech: host mode).
    TakeControl,
    /// Letting a device use the settings in its own memory again
    /// ([`Device::release_control`]).
    ReleaseControl,
    /// Saving pending changes to the device's own memory
    /// ([`Device::save_changes`]).
    Save,
    /// Sending the colors of single keys that the user asked for
    /// ([`Command::ChangeKeyColors`]). The light that shows them is a setting.
    ChangeKeyColors,
    /// Changing a pair of keys as the user asked ([`Command::ChangeKeyPair`]).
    ChangeKeyPair,
    /// Changing what a key does as the user asked ([`Command::ChangeStoredKey`]).
    ChangeStoredKey,
}

/// Why a device did not take or give a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureReason {
    /// The device is asleep, out of range or unplugged.
    NotConnected,
    /// The device did not answer in time, also when it was asked again.
    TimedOut,
    /// The device cannot take this value; nothing was sent.
    InvalidValue,
    /// The device does not have this setting; nothing was sent.
    Unsupported,
    /// The device answered with an error or an answer that makes no sense.
    Protocol,
    /// Windows could not talk to the device.
    Transport,
    /// What the device has stored could not be saved to a file first; nothing
    /// was changed.
    NoBackup,
    /// The keys were not any more what the page showed: another program or computer
    /// has changed them. The change is not stored.
    ChangedMeanwhile,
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
    /// ([`FailedAction::TakeControl`], [`FailedAction::ReleaseControl`], a
    /// [`FailedAction::Read`] of its memory, [`FailedAction::ChangeKeyColors`],
    /// [`FailedAction::ChangeKeyPair`], [`FailedAction::ChangeStoredKey`]).
    pub setting: Option<SettingKind>,
    /// Why it failed.
    pub reason: FailureReason,
}

impl DeviceFailure {
    /// Tells whether this and `other` are about the same thing, whatever the reason.
    #[must_use]
    pub fn is_same_as(&self, other: &Self) -> bool {
        self.device == other.device && self.action == other.action && self.setting == other.setting
    }

    /// Tells whether the problem is gone once `action` has worked for `setting` on the
    /// same device.
    ///
    /// A value the user chose ([`FailedAction::Apply`]) is gone for good when the device
    /// did not take it: restoring the old one does not help, only another try does.
    #[must_use]
    pub fn is_over_with(&self, action: FailedAction, setting: Option<SettingKind>) -> bool {
        let (Some(failed), Some(worked)) = (self.setting, setting) else {
            return self.setting == setting && self.action == action;
        };
        let does_as_much = match self.action {
            FailedAction::Restore => {
                matches!(action, FailedAction::Apply | FailedAction::Restore)
            }
            FailedAction::Read => matches!(
                action,
                FailedAction::Apply | FailedAction::Restore | FailedAction::Read
            ),
            _ => action == self.action,
        };
        does_as_much && replaces(worked, failed)
    }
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
    /// those `skip` names by vendor, product ID and, where it is known before the
    /// device is asked, connection; nothing is sent to a skipped device. A mouse
    /// asleep behind its receiver is returned too ([`Device::is_waiting`]). `note`
    /// gets one line for every probe step that failed, for the diagnostic log; any
    /// line makes the rescan count as failed. `unsupported` gets one line for every device that answered
    /// but cannot work with its driver; that is no failure.
    fn discover(
        &mut self,
        skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
        note: &mut dyn FnMut(String),
        unsupported: &mut dyn FnMut(String),
    ) -> Vec<Box<dyn Device + Send>>;

    /// Looks for supported vendor applications in one process snapshot. For
    /// each running app, returns its [`VendorApp`] and a handle that becomes
    /// signalled once it exits; the handles stay valid until the next call,
    /// which drops them. There is no handle for an app that Windows does not
    /// let this program wait for; such an app is returned only if it
    /// counts all the same.
    fn watch_vendor_apps(&mut self) -> Vec<(VendorApp, Option<WaitHandle>)>;

    /// Returns a handle that is signalled when a device of a supported
    /// vendor arrived; it stays valid as long as the environment lives.
    /// `None`: arrivals are not watched.
    fn arrival_handle(&mut self) -> Option<WaitHandle> {
        None
    }

    /// Sleeps until one of `handles` (of the open devices and vendor apps) is
    /// signalled, a command arrives or `timeout` has passed (`None`: no
    /// limit).
    fn wait(&mut self, handles: &[WaitHandle], timeout: Option<Duration>) -> WaitOutcome;

    /// Sends `outputs` to Windows as if the user had done them. Returns how
    /// many of them Windows took, the first ones; none while the desktop is
    /// locked. The default drops them.
    fn send_output(&mut self, outputs: &[Output]) -> usize {
        outputs.len()
    }

    /// Tells whether what the user types goes to a window of this program. The
    /// default does not know, so it says no.
    fn is_app_in_front(&self) -> bool {
        false
    }

    /// Tells whether Caps Lock is on. Soon after a key press the answer may still
    /// be the old one.
    fn is_caps_lock_on(&self) -> bool {
        false
    }

    /// Returns the mouse button that opens things: the right one where the user swapped the
    /// buttons.
    fn main_button(&self) -> PointerButton {
        PointerButton::Left
    }

    /// Tells whether the user lets Windows show animations.
    fn shows_animations(&self) -> bool {
        true
    }

    /// Starts to listen to how loud the computer plays, anew if it does so
    /// already. Returns whether that worked. The default cannot.
    fn start_listening(&mut self) -> bool {
        false
    }

    /// Stops listening and closes what that needs.
    fn stop_listening(&mut self) {}

    /// Returns how loud the computer plays now, while it is listened to. If
    /// `is_awaited`, the next change ends a [`wait`](Self::wait).
    fn sound_levels(&mut self, _is_awaited: bool) -> Levels {
        Levels::DARK
    }

    /// Tells how long the worker is busy with the turn that began at `start`.
    fn time_since(&self, start: Instant) -> Duration {
        start.elapsed()
    }

    /// Returns the time in seconds since 1970, UTC.
    fn unix_time(&self) -> u64 {
        unix_time()
    }

    /// Returns a clock that stands still while the computer sleeps; `None` if
    /// there is none.
    fn awake_time(&self) -> Option<Duration> {
        awake_time()
    }

    /// Returns how long nobody has used the computer; `None` if that is not known.
    fn idle_time(&self) -> Option<Duration> {
        idle_time()
    }

    /// Returns what the clock on the wall shows at `unix`, also in seconds since
    /// 1970.
    fn local_time(&self, unix: u64) -> u64 {
        local_time(unix)
    }

    /// Reads the requested OS telemetry metrics for active OLED displays.
    fn sample_telemetry(&mut self, _request: WorkerTelemetryRequest) -> WorkerTelemetrySample {
        WorkerTelemetrySample::default()
    }

    /// Releases any lazily loaded OS telemetry resources while no OLED display
    /// needs polling.
    fn release_telemetry(&mut self) {}

    /// Releases individual OS telemetry resources no longer needed by any
    /// active OLED display.
    fn release_unused_telemetry(&mut self, _keep_cpu: bool, _keep_nvml: bool) {}

    /// Starts watching Windows media controls for the currently playing track.
    /// Returns whether watching started. The default cannot.
    fn start_watching_media(&mut self) -> bool {
        false
    }

    /// Stops watching Windows media controls and releases its resources.
    fn stop_watching_media(&mut self) {}

    /// Returns the latest track reported by the media watcher, or `None` when
    /// nothing is playing or watching is off.
    fn now_playing(&mut self) -> Option<OledNowPlaying> {
        None
    }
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

/// Latest track reported by the Windows media watcher.
///
/// `Debug` omits the track metadata so titles and artists never reach logs.
#[cfg(windows)]
#[derive(Default)]
struct NewestMedia {
    current: Mutex<Option<OledNowPlaying>>,
}

#[cfg(windows)]
impl NewestMedia {
    fn put(&self, track: Option<OledNowPlaying>) {
        if let Ok(mut guard) = self.current.lock() {
            *guard = track;
        }
    }

    fn get(&self) -> Option<OledNowPlaying> {
        self.current.lock().ok().and_then(|guard| guard.clone())
    }
}

#[cfg(windows)]
impl fmt::Debug for NewestMedia {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewestMedia").finish_non_exhaustive()
    }
}

/// The real system: HID discovery, the Windows process list and the
/// [`Wake`] the UI sets after sending a command.
#[derive(Debug)]
pub struct SystemEnvironment {
    wake: Arc<Wake>,
    /// The running vendor app processes, held open while they run.
    #[cfg(windows)]
    vendor_apps: Vec<(VendorApp, mygearpanel_win::FoundProcess)>,
    /// Signals when a HID device of a supported vendor arrives; `None` if it
    /// could not be started.
    #[cfg(windows)]
    arrivals: Option<mygearpanel_win::DeviceArrivals>,
    /// Lazy native Windows telemetry reader; preserves permanent unavailability
    /// latches across pauses while unloading `nvml.dll` when not needed.
    #[cfg(windows)]
    telemetry: mygearpanel_win::SystemTelemetry,
    /// Listens to the default output while an effect follows it.
    #[cfg(windows)]
    sound: Option<(mygearpanel_win::OutputSound, Arc<NewestLevels>)>,
    /// Watches Windows media controls while an OLED display shows Now Playing.
    #[cfg(windows)]
    media: Option<(mygearpanel_win::MediaWatcher, Arc<NewestMedia>)>,
}

impl SystemEnvironment {
    /// Creates the system environment; its waits also end when `wake` is
    /// set. If arrivals cannot be watched, a device that arrives later is
    /// only found by another rescan (a retry, the window shown, a vendor app
    /// closed).
    #[must_use]
    pub fn new(wake: Arc<Wake>) -> Self {
        Self {
            wake,
            #[cfg(windows)]
            vendor_apps: Vec::new(),
            #[cfg(windows)]
            arrivals: match mygearpanel_win::DeviceArrivals::start(
                mygearpanel_devices::SUPPORTED_VENDOR_IDS,
                mygearpanel_devices::BLUETOOTH_VENDOR_IDS,
            ) {
                Ok(arrivals) => Some(arrivals),
                Err(error) => {
                    eprintln!("mygearpanel: cannot watch for new devices: {error}");
                    None
                }
            },
            #[cfg(windows)]
            telemetry: mygearpanel_win::SystemTelemetry::new(),
            #[cfg(windows)]
            sound: None,
            #[cfg(windows)]
            media: None,
        }
    }
}

/// Returns the applications that run, by the names of their processes, each with its process.
#[cfg(windows)]
fn running_apps(
    groups: &[(&[&str], VendorApp)],
) -> Vec<(VendorApp, mygearpanel_win::FoundProcess)> {
    use mygearpanel_win::FoundProcess;

    let names: Vec<&[&str]> = groups.iter().map(|(names, _)| *names).collect();
    let found = mygearpanel_win::ProcessWatch::find_groups(&names);
    let apps = groups.iter().map(|&(_, app)| app).zip(found);
    apps.filter_map(|(app, process)| Some((app, process?)))
        .filter(|(app, process)| {
            matches!(process, FoundProcess::Watched(_)) || app.counts_unwatched()
        })
        .collect()
}

impl Environment for SystemEnvironment {
    fn discover(
        &mut self,
        skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
        note: &mut dyn FnMut(String),
        unsupported: &mut dyn FnMut(String),
    ) -> Vec<Box<dyn Device + Send>> {
        mygearpanel_devices::connected_devices_noting(skip, note, unsupported)
    }

    #[cfg(windows)]
    fn watch_vendor_apps(&mut self) -> Vec<(VendorApp, Option<WaitHandle>)> {
        use mygearpanel_win::FoundProcess;

        // Old watches close first so exited processes are not held open.
        self.vendor_apps.clear();
        let groups: [(&[&str], VendorApp); 4] = [
            (
                mygearpanel_devices::CORSAIR_APP_PROCESSES,
                VendorApp::CorsairIcue,
            ),
            (
                mygearpanel_devices::LOGITECH_APP_PROCESSES,
                VendorApp::LogitechGHub,
            ),
            (
                mygearpanel_devices::STEELSERIES_APP_PROCESSES,
                VendorApp::SteelSeriesGg,
            ),
            (
                mygearpanel_devices::TURTLE_BEACH_APP_PROCESSES,
                VendorApp::TurtleBeachSwarm,
            ),
        ];
        self.vendor_apps = running_apps(&groups);
        self.vendor_apps
            .iter()
            .map(|(app, process)| match process {
                FoundProcess::Watched(watch) => (*app, Some(watch.wait_handle())),
                FoundProcess::Protected => (*app, None),
            })
            .collect()
    }

    /// Vendor apps are watched only on Windows.
    #[cfg(not(windows))]
    fn watch_vendor_apps(&mut self) -> Vec<(VendorApp, Option<WaitHandle>)> {
        Vec::new()
    }

    #[cfg(windows)]
    fn arrival_handle(&mut self) -> Option<WaitHandle> {
        self.arrivals
            .as_ref()
            .map(mygearpanel_win::DeviceArrivals::wait_handle)
    }

    fn wait(&mut self, handles: &[WaitHandle], timeout: Option<Duration>) -> WaitOutcome {
        self.wake.wait(handles, timeout)
    }

    #[cfg(windows)]
    fn send_output(&mut self, outputs: &[Output]) -> usize {
        use mygearpanel_win::UserInput;

        let inputs: Vec<UserInput> = outputs
            .iter()
            .map(|&output| match output {
                Output::KeyDown(code) => UserInput::KeyDown(code),
                Output::KeyUp(code) => UserInput::KeyUp(code),
                Output::ButtonDown(button) => UserInput::ButtonDown(button),
                Output::ButtonUp(button) => UserInput::ButtonUp(button),
                Output::Scroll(steps) => UserInput::Scroll(steps),
                Output::ScrollSideways(steps) => UserInput::ScrollSideways(steps),
            })
            .collect();
        mygearpanel_win::send_input(&inputs)
    }

    #[cfg(windows)]
    fn is_app_in_front(&self) -> bool {
        mygearpanel_win::is_app_in_front()
    }

    #[cfg(windows)]
    fn is_caps_lock_on(&self) -> bool {
        mygearpanel_win::is_caps_lock_on()
    }

    #[cfg(windows)]
    fn main_button(&self) -> PointerButton {
        mygearpanel_win::main_button()
    }

    #[cfg(windows)]
    fn shows_animations(&self) -> bool {
        mygearpanel_win::shows_animations()
    }

    #[cfg(windows)]
    fn start_listening(&mut self) -> bool {
        self.stop_listening();
        let newest = Arc::new(NewestLevels::default());
        let (heard, wake) = (Arc::clone(&newest), Arc::clone(&self.wake));
        let sound = crate::sound_levels::listen(move |levels| {
            if heard.put(levels) {
                wake.set();
            }
        });
        self.sound = sound.ok().map(|sound| (sound, newest));
        self.sound.is_some()
    }

    #[cfg(windows)]
    fn stop_listening(&mut self) {
        self.sound = None;
    }

    #[cfg(windows)]
    fn sound_levels(&mut self, is_awaited: bool) -> Levels {
        self.sound
            .as_ref()
            .map_or(Levels::DARK, |(_, newest)| newest.look(is_awaited))
    }

    #[cfg(windows)]
    fn sample_telemetry(&mut self, request: WorkerTelemetryRequest) -> WorkerTelemetrySample {
        let sample = self.telemetry.sample(mygearpanel_win::TelemetryRequest {
            cpu_load: request.cpu_load,
            cpu_temp: request.cpu_temp,
            ram_percent: request.ram_percent,
            gpu_load: request.gpu_load,
            gpu_temp: request.gpu_temp,
            clock: request.clock,
        });
        WorkerTelemetrySample {
            gpu_temp_c: sample.gpu_temp_c,
            gpu_load_percent: sample.gpu_load_percent,
            cpu_load_percent: sample.cpu_load_percent,
            cpu_temp_c: sample.cpu_temp_c,
            ram_percent: sample.ram_percent,
            clock: sample.clock,
        }
    }

    #[cfg(windows)]
    fn release_telemetry(&mut self) {
        self.telemetry.pause();
    }

    #[cfg(windows)]
    fn release_unused_telemetry(&mut self, keep_cpu: bool, keep_nvml: bool) {
        self.telemetry.release_unused(keep_cpu, keep_nvml);
    }

    #[cfg(windows)]
    fn start_watching_media(&mut self) -> bool {
        self.stop_watching_media();
        let newest = Arc::new(NewestMedia::default());
        let (slot, wake) = (Arc::clone(&newest), Arc::clone(&self.wake));
        let watcher = mygearpanel_win::MediaWatcher::start(move |track| {
            let converted = track.map(|track| OledNowPlaying {
                title: track.title,
                artist: track.artist,
                state: match track.state {
                    mygearpanel_win::PlaybackState::Playing => OledPlaybackState::Playing,
                    mygearpanel_win::PlaybackState::Paused => OledPlaybackState::Paused,
                },
            });
            slot.put(converted);
            wake.set();
        });
        self.media = watcher.ok().map(|watcher| (watcher, newest));
        self.media.is_some()
    }

    #[cfg(windows)]
    fn stop_watching_media(&mut self) {
        self.media = None;
    }

    #[cfg(windows)]
    fn now_playing(&mut self) -> Option<OledNowPlaying> {
        self.media.as_ref().and_then(|(_, newest)| newest.get())
    }
}

/// Returns the time in seconds since 1970, UTC.
pub(crate) fn unix_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// Returns what the clock on the wall shows at `unix`, also in seconds since 1970.
#[cfg(windows)]
fn local_time(unix: u64) -> u64 {
    mygearpanel_win::local_time(unix)
}

/// Returns how long the computer has been awake since it started.
#[cfg(windows)]
fn awake_time() -> Option<Duration> {
    mygearpanel_win::awake_time()
}

/// This clock is read only on Windows.
#[cfg(not(windows))]
const fn awake_time() -> Option<Duration> {
    None
}

/// Returns how long nobody has used the computer.
#[cfg(windows)]
fn idle_time() -> Option<Duration> {
    mygearpanel_win::idle_time()
}

/// This is known only on Windows.
#[cfg(not(windows))]
const fn idle_time() -> Option<Duration> {
    None
}

/// Local clocks are read only on Windows.
#[cfg(not(windows))]
const fn local_time(unix: u64) -> u64 {
    unix
}

/// The name of the folder for the backups.
const BACKUP_FOLDER: &str = "backups";

/// The folder for our copy of the macros in the keyboards, in `%APPDATA%\MyGearPanel`.
const MACRO_FOLDER: &str = "macros";

/// Returns the folder for the backups, `%APPDATA%\MyGearPanel\backups`, or `None` if
/// `APPDATA` is not set or empty.
fn backup_folder() -> Option<PathBuf> {
    app_data_folder().map(|folder| folder.join(BACKUP_FOLDER))
}

/// Returns the folder for our copy of the macros that keyboards store, or `None` if
/// `APPDATA` is not set or empty.
fn macro_folder() -> Option<PathBuf> {
    app_data_folder().map(|folder| folder.join(MACRO_FOLDER))
}

/// Returns the path of the diagnostic log, `%APPDATA%\MyGearPanel\logs\mygearpanel.log`,
/// or `None` if `APPDATA` is not set or empty.
///
/// The logs have a folder of their own, which is opened for a bug report. It lies
/// next to the settings and not in `%LOCALAPPDATA%\MyGearPanel`: that is
/// the install folder, and the installer takes any file in it for an installed
/// MyGearPanel.
///
/// Past [`LOG_LIMIT`] it is renamed to `mygearpanel.old.log`, replacing the
/// one before, and started anew.
#[must_use]
pub fn log_path() -> Option<PathBuf> {
    app_data_folder().map(|folder| folder.join("logs").join("mygearpanel.log"))
}

/// The diagnostic log: one line per device event, rescan result and
/// applied value, with the seconds since the worker started.
///
/// Always on in the app; off in tests and with simulated devices unless
/// [`Worker::log_to`] opened a file. Past its limit the file is renamed to
/// its old file (`<name>.old.log`) and started anew. If the rename fails
/// (another program holds the file), the file is started anew all the same
/// and its last lines are lost, so it never grows past the limit. A line
/// that cannot be written is dropped; the worker never stops for its log.
struct EventLog {
    file: Option<File>,
    path: PathBuf,
    /// Bytes in the file, counted as they are written.
    written: u64,
    limit: u64,
    started: Instant,
}

impl EventLog {
    /// Returns a log that writes nothing.
    fn off(started: Instant) -> Self {
        Self {
            file: None,
            path: PathBuf::new(),
            written: 0,
            limit: LOG_LIMIT,
            started,
        }
    }

    /// Opens the file at `path` for appending, creating its folder, and
    /// writes the start line; a file already at `limit` is rotated first.
    fn open(path: &Path, limit: u64) -> io::Result<Self> {
        if let Some(folder) = path
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
        {
            fs::create_dir_all(folder)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let written = file.metadata()?.len();
        let mut log = Self {
            file: Some(file),
            path: path.to_owned(),
            written,
            limit,
            started: Instant::now(),
        };
        let unix = unix_time();
        log.write(&format!(
            "--- MyGearPanel device worker started {}\n",
            utc_text(unix)
        ))?;
        Ok(log)
    }

    /// Appends `line` if the log is on; `line` is only built then.
    fn note(&mut self, line: impl FnOnce() -> String) {
        if self.file.is_none() {
            return;
        }
        let seconds = self.started.elapsed().as_secs_f64();
        let _ = self.write(&format!("{seconds:10.3} {}\n", line()));
    }

    /// Writes `text`, after rotating the file if it is at its limit.
    fn write(&mut self, text: &str) -> io::Result<()> {
        if self.written >= self.limit {
            self.rotate()?;
        }
        let Some(file) = self.file.as_mut() else {
            return Ok(());
        };
        file.write_all(text.as_bytes())?;
        self.written += text.len() as u64;
        Ok(())
    }

    /// Renames the file to its old file, replacing the one before, and
    /// starts it anew; the log is off if it cannot be started anew.
    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        self.written = 0;
        // Failing, the file is still started anew below.
        let _ = fs::rename(&self.path, self.path.with_extension("old.log"));
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&self.path)?;
        self.file = Some(file);
        Ok(())
    }
}

/// Whether an OLED slot needs an immediate redraw on the current turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum OledDirty {
    /// No immediate redraw needed.
    #[default]
    None,
    /// Only an event-driven metric (battery or media) changed: redraw using
    /// the cached OS telemetry sample.
    EventOnly,
    /// Configuration, connection or session changed: sample OS telemetry now.
    Full,
}

impl OledDirty {
    const fn initial(ready: bool) -> Self {
        if ready { Self::Full } else { Self::None }
    }
}

/// A keyboard that restarts after a change of its polling rate.
#[derive(Debug, Clone, Copy)]
struct Restart {
    key: DeviceKey,
    /// When it counts as not connected if it is still away.
    until: Instant,
    /// Whether it was seen away.
    left: bool,
}

/// Another program that talks to a device, since that was found.
#[derive(Debug, Clone, Copy, Default)]
struct Company {
    /// When it was heard last.
    heard: Option<Instant>,
    /// When the values that it may have changed are read again.
    read_at: Option<Instant>,
    /// When they were read last because of it.
    read: Option<Instant>,
}

/// What a device allows with its settings on its connection
/// ([`Device::takes_settings`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsAccess {
    /// They can be read and changed.
    Open,
    /// They can only be shown as they were read on another connection.
    Closed,
}

impl SettingsAccess {
    fn of(device: &dyn Device) -> Self {
        if device.takes_settings() {
            Self::Open
        } else {
            Self::Closed
        }
    }
}

/// One device the worker knows, connected or not.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a fact of its own"
)]
struct Slot {
    key: DeviceKey,
    info: DeviceInfo,
    short_name: Option<&'static str>,
    /// The open driver; `None` once its handle failed.
    device: Option<Box<dyn Device + Send>>,
    /// Whether the device answers now.
    connected: bool,
    /// When it stopped answering, while it does not; always set while
    /// there is no handle.
    lost_since: Option<Instant>,
    /// The connection it was last found on.
    connection: Connection,
    capabilities: Capabilities,
    supported: Vec<SettingKind>,
    battery: Option<Battery>,
    /// Its spare battery, as it was read last while its page was shown.
    spare_battery: Option<SpareBattery>,
    /// The colors of its keys that it stores, as they were read last or taken since
    /// then.
    key_colors: Option<KeyColors>,
    /// The pairs of its keys that it stores, as they were read last.
    key_pairs: Option<KeyPairs>,
    /// What its keys do on each layer, as it stores it and as it was read last.
    stored_keys: BTreeMap<KeyLayer, StoredKeys>,
    /// Whose macros it stores, as they were read last or written since then.
    macros: Option<StoredMacros>,
    /// How many reads of each table that it stores failed in a row. The report that the
    /// device connects, or the user, starts anew.
    table_misses: BTreeMap<Table, usize>,
    /// What is known of its firmware.
    firmware: Firmware,
    /// Whether it keeps all its settings itself ([`Device::keeps_settings`]).
    keeps_all: bool,
    /// The supported settings that it keeps itself ([`Device::keeps_setting`]). The
    /// others are saved here.
    kept_kinds: Vec<SettingKind>,
    /// The current values of the settings that it keeps itself. Of these only a light
    /// that it stores is saved too.
    kept: Vec<Setting>,
    /// Whether its settings can be changed on this connection.
    access: SettingsAccess,
    /// Whether it can use its own memory ([`Device::can_release_control`]).
    has_memory: bool,
    /// What it uses from its own memory, as it was read last, while the user lets it: it gets
    /// no setting then. `None`: it takes its settings from the computer.
    memory: Option<Vec<Setting>>,
    /// Whether it answers only one of several computers.
    answers_one_computer: bool,
    /// The next question for a device that must be asked, or for the level that a
    /// device does not report; `None`: it reports everything.
    ask: Option<NextQuestion>,
    /// The running vendor application it is closed for
    /// ([`VendorApp::needs_device_alone`]).
    closed_for: Option<VendorApp>,
    /// When it was found or last answered a question for its level.
    answered: Instant,
    /// When it is looked for once more ([`LOOK_AGAIN_AFTER`]).
    look_at: Option<Instant>,
    /// Whether the user wants it on the taskbar.
    is_on_taskbar: bool,
    /// When it is asked whether it woke up without a report.
    ask_if_awake_at: Option<Instant>,
    /// When pending changes are saved to the device's own memory
    /// ([`DEVICE_SAVE_DELAY`]); `None` while nothing waits.
    device_save_due: Option<Instant>,
    /// What is known of another program that talks to it.
    company: Company,
    /// What it looks like, if it is a keyboard whose layout is known.
    layout: Option<&'static KeyboardLayout>,
    /// What it has on it that none of its settings tells.
    parts: DeviceParts,
    /// The control over it.
    controlled: Controlled,
    /// What its parts do for the user now.
    work: PartWork,
    /// Last 128×40 OLED bitmap sent to this device; identical frames are skipped.
    oled_last_frame: Option<[u8; OLED_BITMAP_LEN]>,
    /// Whether MyGearPanel is currently showing a picture on this device's OLED.
    /// Cleared only when `clear_oled` runs or the device disconnects, so
    /// forcing a redraw (`oled_last_frame = None`) right before turning OLED
    /// off or pausing still clears the display.
    oled_shown: bool,
    /// Next scheduled OLED refresh time, or `None` when off / paused.
    oled_next_due: Option<Instant>,
    /// Next time the burn-in pixel shift advances (`None` when off / paused).
    oled_shift_due: Option<Instant>,
    /// Current index in [`OLED_SHIFT_OFFSETS`].
    oled_shift_step: usize,
    /// Whether the next missing CPU reading should retry after 2 s (baseline warmup).
    oled_cpu_warmup: bool,
    /// Whether this OLED slot needs an immediate refresh on the current turn.
    oled_dirty: OledDirty,
}

/// Returns the settings of `device`, and the levels of its DPI, which the app keeps for every
/// mouse that takes its DPI from the computer.
fn supported_kinds_of(device: &dyn Device) -> Vec<SettingKind> {
    let mut supported = device.supported_settings().to_vec();
    let takes_dpi = supported.contains(&SettingKind::Dpi)
        && !device.keeps_settings()
        && !device.keeps_setting(SettingKind::Dpi);
    if takes_dpi && !supported.contains(&SettingKind::DpiLevels) {
        supported.push(SettingKind::DpiLevels);
    }
    supported
}

/// Returns the supported settings that `device` keeps itself.
fn kept_kinds_of(device: &dyn Device) -> Vec<SettingKind> {
    let supported = device.supported_settings().iter().copied();
    supported
        .filter(|&kind| device.keeps_setting(kind))
        .collect()
}

impl Slot {
    /// Returns when the control over the device or the work of its parts has something to do.
    fn work_wakes_at(&self) -> Option<Instant> {
        let due = [self.controlled.wakes_at(), self.work.wakes_at()];
        due.into_iter().flatten().min()
    }

    /// Tells whether the device gets no settings now: it does not take them on its connection,
    /// or it uses its own.
    fn is_closed(&self) -> bool {
        self.access == SettingsAccess::Closed || self.memory.is_some()
    }

    /// Tells whether the device keeps the setting `kind` itself.
    fn keeps(&self, kind: SettingKind) -> bool {
        self.keeps_all || self.kept_kinds.contains(&kind)
    }

    /// Returns the level in use of `levels` as the setting that the device takes.
    fn dpi_in_use(&self, levels: DpiLevels) -> Setting {
        let (x, y) = levels.in_use();
        if self.supported.contains(&SettingKind::DpiXy) {
            Setting::DpiXy { x, y }
        } else {
            Setting::Dpi(x)
        }
    }

    /// Returns the last known value of a setting `kind` that the device keeps itself.
    fn kept_value(&self, kind: SettingKind) -> Option<Setting> {
        let mut kept = self.kept.iter().copied();
        kept.find(|setting| setting.kind() == kind)
    }

    /// Returns the known values that `device`, which takes this slot, keeps itself too.
    fn still_kept_by(&self, device: &dyn Device) -> Vec<Setting> {
        let mut kept = self.kept.clone();
        kept.retain(|setting| device.keeps_setting(setting.kind()));
        kept
    }

    /// Tells whether opening the device again would bring nothing: it is
    /// connected, it is asked again and again until it answers, or it is closed
    /// for its vendor application.
    fn is_held(&self) -> bool {
        self.closed_for.is_some()
            || self.device.is_some() && self.connected
            || self.is_asked_while_silent()
    }

    /// Tells whether the open device only [waits](Device::is_waiting).
    fn is_waiting(&self) -> bool {
        let device = self.device.as_ref();
        device.is_some_and(|device| device.is_waiting())
    }

    /// Tells whether the device is open and [reports](Device::reports_waking) when
    /// it is back. Waiting for an answer would only hold up the other devices until then.
    fn reports_waking(&self) -> bool {
        let device = self.device.as_ref();
        device.is_some_and(|device| device.reports_waking())
    }

    /// Tells whether the device is open and its report that it is back
    /// [can be missing](Device::can_miss_waking).
    fn can_miss_waking(&self) -> bool {
        let device = self.device.as_ref();
        device.is_some_and(|device| device.can_miss_waking())
    }

    /// Tells whether the device is open and does not answer now, but reports when it
    /// is back or is asked for its level until then.
    fn is_silent(&self) -> bool {
        !self.connected
            && (self.reports_waking() || self.device.is_some() && self.is_asked_for_level())
    }

    /// Takes over a new handle of the device while it is still asleep: it keeps what
    /// it told when it was awake. On another connection it is not connected until it
    /// answers there, and what it told of its cable does not hold any more.
    fn take_silent(
        &mut self,
        device: Box<dyn Device + Send>,
        ask: Option<NextQuestion>,
        look_at: Option<Instant>,
    ) {
        if self.device.is_none() {
            // Found anew, not by another look.
            self.look_at = look_at;
        }
        if self.connection != device.connection() {
            self.connection = device.connection();
            self.access = SettingsAccess::of(device.as_ref());
            self.connected = false;
            self.battery = self.battery.map(|battery| Battery {
                charging: false,
                ..battery
            });
        }
        self.firmware = Firmware::of(device.as_ref(), Some(&self.firmware));
        self.device = Some(device);
        self.lost_since = None;
        self.ask = ask;
    }

    /// Tells whether some keys of a keyboard may not type.
    fn may_have_silent_keys(&mut self) -> bool {
        self.controlled.has_silent_keys || self.driver_has_silent_keys()
    }

    /// The same, as far as its open driver knows.
    fn driver_has_silent_keys(&mut self) -> bool {
        let device = self.device.as_mut();
        device
            .and_then(|device| device.computer_control())
            .is_some_and(|control| control.may_have_silent_keys())
    }

    /// Remembers that for the time after its handle.
    fn note_silent_keys(&mut self) {
        self.controlled.has_silent_keys = self.may_have_silent_keys();
    }

    /// Returns the next question; `None` while there is no handle to ask it.
    fn next_question(&self) -> Option<NextQuestion> {
        self.ask.filter(|_| self.device.is_some())
    }

    /// Returns when the device is forgotten, or `None` while it has a
    /// handle or is closed for its vendor application.
    fn forget_at(&self) -> Option<Instant> {
        match self.device {
            Some(_) => None,
            None if self.closed_for.is_some() => None,
            None => self.lost_since.map(|since| since + FORGET_AFTER),
        }
    }

    /// Clears the device's OLED display if a frame is shown, and drops the
    /// cached frame and deadlines so the display redraws once re-enabled.
    fn clear_oled(&mut self) {
        self.oled_last_frame = None;
        let was_shown = mem::take(&mut self.oled_shown);
        if self.connected
            && was_shown
            && let Some(device) = self.device.as_mut()
        {
            let _ = device.clear_oled();
        }
        self.oled_next_due = None;
        self.oled_shift_due = None;
        self.oled_cpu_warmup = true;
        self.oled_dirty = OledDirty::None;
    }
}

/// What is left to do after a failed write of the settings file.
#[derive(Debug, Default)]
struct SaveRetry {
    /// The file lacks the last change, also when no try is planned any more.
    is_needed: bool,
    /// The next try, if one is planned.
    due: Option<Instant>,
    /// Failed writes in a row.
    tries: usize,
}

/// The budget of rescans after failures: one at once, then one after each of
/// [`RETRY_DELAYS`], then none until an event refills it.
///
/// Every rescan uses a step, whatever asked for it, so a failure soon after
/// a rescan starts with the first delay, not at once.
///
/// A rescan that succeeds uses up its attempt too, so a device that connects
/// and then fails again cannot be listed in a loop.
///
/// A device that connects when no step is left gets one last rescan,
/// [`REFILL_AFTER`] the previous one; its wake would be lost otherwise.
#[derive(Debug, Default)]
struct Retries {
    /// Rescans run since the budget was refilled.
    attempts: usize,
    /// When the last rescan ran.
    last_attempt: Option<Instant>,
    /// When the pending retry runs; `None`: none is pending.
    due: Option<Instant>,
    /// Whether the last rescan of this budget was planned already.
    last_planned: bool,
    /// Whether something failed in the running rescan (a probe step, a
    /// device left out); a slot without a handle counts too.
    failed: bool,
    /// The devices that reported waking, but that no look has found awake
    /// since. They may only have missed it, and report nothing more, so they
    /// use up the budget.
    awaited: Vec<DeviceKey>,
}

/// When the next rescan after a failure runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RetryStep {
    Now,
    After(Duration),
    Never,
}

impl Retries {
    /// Starts a fresh budget.
    fn refill(&mut self) {
        self.attempts = 0;
        self.last_planned = false;
    }

    /// Plans the last rescan of the budget, once, for a device that
    /// connected when no step was left.
    fn plan_last(&mut self) {
        if !self.last_planned {
            self.last_planned = true;
            self.due = self.last_attempt.map(|last| last + REFILL_AFTER);
        }
    }

    /// Refills the budget for a device that connected at `now`, unless the
    /// last rescan was less than [`REFILL_AFTER`] ago. Returns whether it
    /// did.
    fn refill_for_connect(&mut self, now: Instant) -> bool {
        let quiet = self
            .last_attempt
            .is_none_or(|last| now.saturating_duration_since(last) >= REFILL_AFTER);
        if quiet {
            self.refill();
        }
        quiet
    }

    /// Gives the next step of the budget for a failure at `now`; a failure
    /// long after the last rescan starts a fresh budget.
    fn next_step(&mut self, now: Instant) -> RetryStep {
        if self
            .last_attempt
            .is_some_and(|last| now.saturating_duration_since(last) > RETRY_QUIET)
        {
            self.refill();
        }
        match self.attempts {
            0 => RetryStep::Now,
            used => RETRY_DELAYS
                .get(used - 1)
                .map_or(RetryStep::Never, |&delay| RetryStep::After(delay)),
        }
    }
}

/// The device worker, without its thread: [`spawn`] runs it.
///
/// `send` delivers a message to the UI and returns `false` once the UI is
/// gone, which stops the worker.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent one-turn flags, not the states of one machine"
)]
pub struct Worker<E, S> {
    environment: E,
    send: S,
    store: SettingsStore,
    store_file: Option<DataFile>,
    slots: Vec<Slot>,
    /// Requested changes not sent yet, at most one per device and kind.
    pending: Vec<(DeviceKey, Change)>,
    /// What was reported as failed and has not worked since, at most one per device,
    /// action and setting.
    failures: Vec<DeviceFailure>,
    /// The changes of those failures that a device which keeps its settings can have
    /// made all the same: the next read tells.
    unproven: Vec<(DeviceFailure, Change)>,
    /// The change of a key that was refused last. The user can have chosen the next one
    /// before the page told it.
    refused_key: Option<(DeviceKey, KeyChange)>,
    /// The macros that we have stored in keyboards.
    keyboard_macros: KeyboardMacros,
    /// The changes of macros that are on their way, at most one per keyboard.
    macro_runs: VecDeque<MacroRun>,
    /// What went wrong with the macros of a keyboard the last time.
    macro_failures: BTreeMap<DeviceKey, MacroFailure>,
    /// The backups that can be put back.
    restores: BTreeMap<DeviceKey, Restore>,
    /// The device list last sent to the UI; an equal list is not sent again.
    published: Option<Vec<DeviceView>>,
    /// Signalled once a running vendor app exits.
    vendor_app_watches: Vec<(VendorApp, Option<WaitHandle>)>,
    /// When a device last made the worker look for the program that talks to
    /// it.
    other_program_seen: Option<Instant>,
    /// Devices whose values, which they keep, are read again in this turn.
    kept_due: Vec<DeviceKey>,
    /// Devices that are looked for once in this turn, if they are silent.
    look_for: Vec<DeviceKey>,
    /// The keyboard that took a new polling rate, and until when its absence
    /// counts as the restart that follows.
    restart: Option<Restart>,
    /// Whether vendor apps are looked for in this turn: one exited, a device
    /// connected or the window was shown.
    vendor_app_check_due: bool,
    /// When they are looked for once more after the start ([`LATE_VENDOR_CHECK`]), until then.
    late_vendor_check_at: Option<Instant>,
    /// Whether the devices are listed again in this turn: a device
    /// arrived, a link went down right after that, a waiting mouse woke up,
    /// the window was shown with a device not connected, or a failure planned a
    /// rescan at once or its retry is due. A rescan clears it.
    rescan_due: bool,
    /// Whether the last sleep ended because a device arrived; the next turn
    /// takes it, because only that turn knows the time.
    arrival_seen: bool,
    /// When a device last arrived; `None` once a link went down after it.
    last_arrival: Option<Instant>,
    /// When a device last arrived, whatever happened since.
    newest_arrival: Option<Instant>,
    /// The budget of rescans after failures, and the retry it planned.
    retries: Retries,
    /// When the settings file is written next; `None` while nothing
    /// changed since the last write.
    save_due: Option<Instant>,
    /// Whether the last write failed, and when it is tried again.
    save_retry: SaveRetry,
    /// Whether a device may have events no OS event announces: it still
    /// had some after [`DRAIN_LIMIT`] of them, or a device was attached
    /// after the drain (its requests may have read notifications). The
    /// worker then does not sleep.
    events_waiting: bool,
    /// Per-device OLED live display configurations.
    oled_configs: BTreeMap<DeviceKey, OledConfig>,
    /// The picture for the page, as reported last.
    oled_reported: Option<OledPicture>,
    /// Whether and how MyGearPanel controls the keyboards.
    control_configs: BTreeMap<DeviceKey, ControlConfig>,
    /// Whether choices of the user were lost, so a keyboard never chosen works from its memory.
    are_choices_lost: bool,
    /// Whether the sound of the computer is listened to.
    is_listening: bool,
    /// Whether that may be started, or started anew in silence.
    may_listen: bool,
    /// The keys and mouse buttons whose release Windows did not take. It is sent
    /// again after an unlock and before anything else is sent.
    unsent_ups: Vec<Held>,
    /// The mouse buttons that Windows took as pressed and not yet as let go.
    buttons_down: Vec<PointerButton>,
    /// Cached OS telemetry sample reused on event-only redraws between polls.
    last_telemetry: WorkerTelemetrySample,
    /// Index of the connected battery device currently shown on OLED displays.
    oled_battery_index: usize,
    /// Next time to cycle the OLED battery slot when 2+ battery devices are connected.
    oled_battery_cycle_due: Option<Instant>,
    /// Whether `oled_battery_cycle_due` should wake the worker (only when no
    /// active battery OLED slot is already polling OS telemetry).
    oled_battery_cycle_wakes: bool,
    /// Whether Windows media controls are currently being watched.
    watching_media: bool,
    /// Whether starting the media watcher may be attempted again.
    may_watch_media: bool,
    /// Latest track reported by the media watcher (`Debug` omits title/artist).
    last_now_playing: Option<OledNowPlaying>,
    /// Active one-shot horizontal scroll pass for a long track title or artist.
    now_playing_scroll: Option<NowPlayingScroll>,
    /// Whether the current track has already finished its one-shot scroll pass.
    now_playing_scrolled: bool,
    /// Whether the desktop is locked or the computer asleep.
    session_state: SessionState,
    /// The devices whose buttons were left out of what was taken over, until they are controlled.
    buttons_left_out: BTreeSet<DeviceKey>,
    /// What the user sees of the app.
    shown: Shown,
    /// The devices that the user wants on the taskbar.
    on_taskbar: BTreeSet<DeviceKey>,
    /// The device whose OLED display the page draws now.
    oled_in_view: Option<DeviceKey>,
    /// The keyboard whose effect the page shows now, in the window with the
    /// keyboard focus.
    lights_in_view: Option<DeviceKey>,
    /// The keyboard whose keys the page tests now, in the window with the keyboard focus.
    key_test: Option<DeviceKey>,
    /// The keyboard whose stored light the page shows now, in the window with the
    /// keyboard focus.
    stored_light_in_view: Option<DeviceKey>,
    /// The keyboard whose pairs of keys the page shows now, in the window with the
    /// keyboard focus.
    key_pairs_in_view: Option<DeviceKey>,
    /// The keyboard of whose keys the page shows now what they do, and the layer, in the
    /// window with the keyboard focus.
    stored_keys_in_view: Option<(DeviceKey, KeyLayer)>,
    /// Until when that light is read again and again.
    follows_light_until: Option<Instant>,
    /// The tables that are read in this turn, of the keyboard whose page shows them.
    tables_due: BTreeSet<Table>,
    /// The picture of its lights that the page has.
    lights_reported: Option<LightsPicture>,
    /// What the batteries did, and do.
    batteries: Batteries,
    /// The backups of what keyboards have stored.
    backups: Backups,
    /// What the indicators of the shown keyboard show, as the page knows it.
    indicators_reported: Option<(DeviceKey, IndicatorStates)>,
    /// Whether the waiting events of the keyboard whose effect the page shows or whose keys
    /// it tests may be from before that, or from a time when the worker was busy. They are
    /// not for the page then.
    has_late_events: bool,
    /// The time of the current turn.
    now: Instant,
    log: EventLog,
    /// The lines about unsupported devices logged so far: every rescan finds
    /// such a device again, but one line per run is enough.
    unsupported: BTreeSet<String>,
    stopped: bool,
    /// When the app ends, whether the worker is done or not, once it exits.
    exit_by: Option<Instant>,
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Creates a worker with the saved settings `store`, saved to
    /// `store_file` (`None` if there is nowhere to save them).
    pub fn new(
        environment: E,
        send: S,
        store: SettingsStore,
        store_file: Option<DataFile>,
    ) -> Self {
        let now = Instant::now();
        Self {
            environment,
            send,
            store,
            store_file,
            slots: Vec::new(),
            pending: Vec::new(),
            failures: Vec::new(),
            unproven: Vec::new(),
            refused_key: None,
            keyboard_macros: KeyboardMacros::default(),
            macro_runs: VecDeque::new(),
            restores: BTreeMap::new(),
            macro_failures: BTreeMap::new(),
            published: None,
            vendor_app_watches: Vec::new(),
            other_program_seen: None,
            kept_due: Vec::new(),
            look_for: Vec::new(),
            restart: None,
            vendor_app_check_due: false,
            late_vendor_check_at: None,
            rescan_due: false,
            arrival_seen: false,
            last_arrival: None,
            newest_arrival: None,
            retries: Retries::default(),
            save_due: None,
            save_retry: SaveRetry::default(),
            events_waiting: false,
            oled_configs: BTreeMap::new(),
            oled_reported: None,
            control_configs: BTreeMap::new(),
            are_choices_lost: false,
            is_listening: false,
            may_listen: true,
            unsent_ups: Vec::new(),
            buttons_down: Vec::new(),
            last_telemetry: WorkerTelemetrySample::default(),
            oled_battery_index: 0,
            oled_battery_cycle_due: None,
            oled_battery_cycle_wakes: false,
            watching_media: false,
            may_watch_media: true,
            last_now_playing: None,
            now_playing_scroll: None,
            now_playing_scrolled: false,
            session_state: SessionState::Active,
            buttons_left_out: BTreeSet::new(),
            shown: Shown::default(),
            on_taskbar: BTreeSet::new(),
            oled_in_view: None,
            lights_in_view: None,
            key_test: None,
            stored_light_in_view: None,
            key_pairs_in_view: None,
            stored_keys_in_view: None,
            follows_light_until: None,
            tables_due: BTreeSet::new(),
            lights_reported: None,
            batteries: Batteries::default(),
            backups: Backups::default(),
            indicators_reported: None,
            has_late_events: false,
            now,
            log: EventLog::off(now),
            unsupported: BTreeSet::new(),
            stopped: false,
            exit_by: None,
        }
    }

    /// Tells the UI that the settings file was loaded with `problem`. A
    /// damaged file is written anew at once, which keeps a copy of it.
    pub fn report_file_problem(&mut self, problem: FileProblem) {
        self.report(Msg::FileProblem(problem));
        if problem == FileProblem::Damaged {
            self.save_now();
        }
    }

    /// Sets the initial per-device OLED configurations loaded from preferences.
    pub fn set_oled_configs(&mut self, configs: BTreeMap<DeviceKey, OledConfig>) {
        self.oled_configs = configs;
    }

    /// Sets whether and how the keyboards are controlled, as loaded from the
    /// preferences, and [whether choices were
    /// lost](crate::preferences::Preferences::are_choices_lost).
    pub fn set_control_configs(
        &mut self,
        configs: BTreeMap<DeviceKey, ControlConfig>,
        are_choices_lost: bool,
    ) {
        self.control_configs = configs;
        self.are_choices_lost = are_choices_lost;
    }

    /// Appends a diagnostic log to the file at `path` from now on, renamed
    /// to `<name>.old.log` past `limit` bytes, replacing the one before.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the folder cannot be created or the file
    /// cannot be opened for appending.
    pub fn log_to(&mut self, path: &Path, limit: u64) -> io::Result<()> {
        self.log = EventLog::open(path, limit)?;
        Ok(())
    }

    /// Runs until the UI is gone or every command sender is dropped, then
    /// saves and sends the changes that are still waiting.
    pub fn run(mut self, commands: &Receiver<Command>) {
        self.start(Instant::now());
        while self.turn(commands, Instant::now()) {}
        self.finish();
    }

    /// Writes the settings file now if a change waits for [`SAVE_DELAY`] or
    /// was not sent yet, gives the keyboards their control back, clears any
    /// active OLED displays, sends the changes that were not sent yet, and at the very end
    /// brings a mouse back to its memory if that was chosen just now.
    ///
    /// The app waits only a moment for its threads, so the file comes first:
    /// a change the device does not take in time is sent the next time it
    /// connects. A change that would need a backup first is left out, and so is one that
    /// takes too long to write: a saved curve, and a whole table once there is no time.
    pub fn finish(&mut self) {
        let end = self.exit_by.unwrap_or_else(|| self.clock() + EXIT_WAIT);
        self.leave_macro_runs();
        self.leave_restores();
        let unsent = self.remember_pending();
        if self.save_due.is_some() || self.save_retry.is_needed {
            self.save_now();
        }
        self.end_batteries();
        // First, because a keyboard left behind would lack keys.
        for index in 0..self.slots.len() {
            self.stop_control(index);
        }
        self.follow_listening();
        self.send_unsent_ups();
        for slot in &mut self.slots {
            slot.clear_oled();
        }
        self.environment.release_telemetry();
        for (index, change) in unsent {
            // Nothing is written to the headset, so it needs no backup.
            if let Change::SaveCurve(equalizer) = change {
                self.save_changed_preset(self.slots[index].key, equalizer);
                continue;
            }
            if let Some(reason) = self.left_out(index, &change, end) {
                self.log
                    .note(|| format!("apply {change} at exit: left out, {reason}"));
                continue;
            }
            let result = match &change {
                Change::Setting(setting) => self.send_change(index, *setting),
                Change::KeyColors(change) => self.send_key_color_change(index, change),
                Change::KeyPair(change) => self.send_key_pair(index, *change),
                Change::StoredKey(change) => self.send_stored_key(index, change),
                // Left out or done above.
                Change::Macros(_) | Change::SaveCurve(_) => continue,
            };
            self.log
                .note(|| format!("apply {change} at exit: {}", outcome(&result)));
            // The light of a keyboard is saved only now, and the next change may
            // take too long.
            if self.save_due.is_some() {
                self.save_now();
            }
        }
        self.save_all_devices();
        // After the changes, because the file may be free again by now.
        if self.save_retry.is_needed {
            self.write_settings();
        }
        // Last, because one request to a silent mouse takes longer than the app waits.
        self.follow_last_choices(end);
    }

    /// Returns why `change` is not sent at the exit to the device in slot `index`, or
    /// `None` if it is. The app ends at `end`, and a write must not end in its middle.
    fn left_out(&self, index: usize, change: &Change, end: Instant) -> Option<&'static str> {
        // There is no time to read what it has stored.
        if self.lacks_backup(index) {
            return Some("no backup yet");
        }
        let takes_too_long = match change {
            // Many steps, of which none may start any more.
            Change::Macros(_) => true,
            Change::StoredKey(change) if self.is_about_macro(self.slots[index].key, change) => true,
            // A curve can take longer than the app waits, and is one click away.
            Change::Setting(setting) => self.chosen_curve(index, *setting).is_some(),
            Change::KeyColors(change) => change.has_colors() && !self.has_time_for_table(end),
            Change::KeyPair(_) | Change::StoredKey(_) => !self.has_time_for_table(end),
            Change::SaveCurve(_) => false,
        };
        takes_too_long.then_some("takes too long")
    }

    /// Tells whether the change of a table that starts now is done before `end`.
    fn has_time_for_table(&self, end: Instant) -> bool {
        self.clock() + TABLE_CHANGE_TIME <= end
    }

    /// Returns the time now, not the one when the turn began.
    fn clock(&self) -> Instant {
        self.now + self.environment.time_since(self.now)
    }

    /// Takes the changes that were not sent yet and stores the settings their
    /// device can take, also when its link just broke. Returns those of
    /// connected devices, with the index of the device's slot.
    fn remember_pending(&mut self) -> Vec<(usize, Change)> {
        let mut unsent = Vec::new();
        for (key, change) in mem::take(&mut self.pending) {
            let Some(index) = self.slots.iter().position(|slot| slot.key == key) else {
                continue;
            };
            if let Change::Setting(setting) = change
                && !self.remember_unsent(index, setting)
            {
                continue;
            }
            if self.slots[index].connected && !self.is_for_memory(index) {
                unsent.push((index, change));
            }
        }
        unsent
    }

    /// Saves `setting`, which was not sent to the device in slot `index`, unless the device
    /// keeps it itself. Returns whether the device can take it.
    fn remember_unsent(&mut self, index: usize, setting: Setting) -> bool {
        if self.check_setting(index, setting).is_err() {
            return false;
        }
        let slot = &self.slots[index];
        if !slot.keeps(setting.kind()) {
            self.remember(index, setting, slot.connection);
            self.schedule_save();
        }
        true
    }

    /// Tells the UI it searches, checks for G HUB, finds the devices and
    /// applies their saved settings; then reports the devices found.
    pub fn start(&mut self, now: Instant) {
        self.now = now;
        self.report(Msg::SearchingDevices);
        self.late_vendor_check_at = Some(now + LATE_VENDOR_CHECK);
        self.check_vendor_apps(now);
        self.rescan();
    }

    /// Handles commands, device events and due checks once, writes the
    /// settings file once [`SAVE_DELAY`] has passed since the last change,
    /// then sleeps until a device has a report, a command arrives, G HUB
    /// exits, a device arrives, or a retry, the settings file or forgetting
    /// a lost device is due.
    ///
    /// Returns `false` when the worker should stop: the UI is gone or no
    /// command sender is left.
    pub fn turn(&mut self, commands: &Receiver<Command>, now: Instant) -> bool {
        self.now = now;
        if mem::take(&mut self.arrival_seen) {
            self.last_arrival = Some(now);
            self.newest_arrival = Some(now);
            self.retries.refill();
            self.rescan_due = true;
        }
        if !self.take_commands(commands) || !self.apply_pending(commands) {
            return false;
        }
        self.poll_events();
        if self.restart.is_some_and(|restart| now >= restart.until) {
            self.restart = None;
            self.publish();
        }
        // One process snapshot per turn is enough.
        let vendor_apps_checked = mem::take(&mut self.vendor_app_check_due);
        let is_late_check = self
            .late_vendor_check_at
            .take_if(|due| now >= *due)
            .is_some();
        if vendor_apps_checked || (is_late_check && self.has_never_chosen()) {
            self.check_vendor_apps(now);
        }
        self.read_due_settings(vendor_apps_checked);
        self.forget_lost(now);
        if self.retries.due.is_some_and(|due| now >= due) {
            self.rescan_due = true;
        }
        if self.rescan_due {
            if !vendor_apps_checked {
                self.check_vendor_apps(now);
            }
            // A vendor app that stopped may have just rescanned, clearing the flag.
            if self.rescan_due {
                self.rescan();
            }
        }
        if self.save_due.is_some_and(|due| now >= due) {
            self.save_now();
        } else if self.save_retry.due.is_some_and(|due| now >= due) {
            self.write_settings();
        }
        self.save_due_devices(now);
        self.ask_devices(vendor_apps_checked);
        self.ask_silent_if_awake();
        // No step of a change of macros starts once the app exits.
        let has_steps = !self.macro_runs.is_empty() || self.is_restoring();
        if has_steps && !self.take_commands(commands) {
            return false;
        }
        // After everything that can bring a keyboard back.
        self.call_for_macros();
        self.call_for_restores();
        self.read_due_tables();
        self.read_due_firmware();
        self.follow_batteries();
        self.report_battery();
        self.refresh_oleds(now);
        self.run_controls();
        self.report_oled();
        self.report_lights();
        self.report_indicators();
        self.has_late_events |= self.is_late();
        if self.stopped {
            // The UI may have sent a last change while the worker was busy.
            self.take_commands(commands);
            return false;
        }
        let mut handles: Vec<WaitHandle> = self
            .slots
            .iter()
            .filter_map(|slot| slot.device.as_ref())
            .flat_map(|device| device.wait_handles())
            .collect();
        // After the devices, so their handles keep their indexes.
        let arrival_index = self.environment.arrival_handle().map(|arrival| {
            handles.push(arrival);
            handles.len() - 1
        });
        let vendor_app_start = handles.len();
        handles.extend(
            self.vendor_app_watches
                .iter()
                .filter_map(|&(_, watch)| watch),
        );
        let vendor_app_end = handles.len();
        let timeout = if self.looks_again() {
            Some(Duration::ZERO)
        } else {
            self.next_deadline()
                .map(|due| due.saturating_duration_since(now))
        };
        // Whatever else woke the worker, the next turn takes the commands
        // and collects the reports of every open device. An exited vendor app
        // stays signalled, so it is looked for again before the next wait.
        let outcome = self.environment.wait(&handles, timeout);
        if arrival_index.is_some_and(|index| outcome == WaitOutcome::Handle(index)) {
            self.arrival_seen = true;
        }
        if let WaitOutcome::Handle(index) = outcome
            && (vendor_app_start..vendor_app_end).contains(&index)
        {
            self.vendor_app_check_due = true;
        }
        self.take_commands(commands)
    }

    /// Returns when the next check is due (the settings file, a retry, the
    /// end of a restart, a lost device to forget); it may have passed. `None`: nothing is due,
    /// the worker sleeps until something wakes it.
    fn next_deadline(&self) -> Option<Instant> {
        let restart_ends = self.restart.map(|restart| restart.until);
        let late_check = self.late_vendor_check_at;
        [
            late_check.filter(|_| self.has_never_chosen()),
            self.save_due,
            self.save_retry.due,
            self.retries.due,
            restart_ends,
            self.now_playing_scroll.map(NowPlayingScroll::next_due),
            self.oled_battery_cycle_wakes
                .then_some(self.oled_battery_cycle_due)
                .flatten(),
        ]
        .into_iter()
        .chain(self.slots.iter().map(Slot::forget_at))
        .chain(self.slots.iter().map(|slot| slot.oled_next_due))
        .chain(self.slots.iter().map(Slot::work_wakes_at))
        .chain(self.slots.iter().map(|slot| slot.company.read_at))
        .chain(self.slots.iter().map(|slot| slot.look_at))
        .chain(self.slots.iter().map(|slot| slot.ask_if_awake_at))
        .chain(self.slots.iter().map(|slot| slot.device_save_due))
        .chain(
            self.slots
                .iter()
                .map(|slot| slot.next_question().and_then(NextQuestion::wakes_at)),
        )
        .flatten()
        .min()
    }

    /// Tells whether the next turn comes without sleeping.
    fn looks_again(&self) -> bool {
        // The next real press would count as one from the test.
        let mut slots = self.slots.iter();
        let has_tested_events = slots.any(|slot| slot.controlled.has_tested_events);
        self.events_waiting
            || self.rescan_due
            || self.expects_late_events()
            || has_tested_events
            || !self.macro_runs.is_empty()
            || self.is_restoring()
            || !self.pending.is_empty()
            || (0..self.slots.len())
                .any(|index| self.is_for_memory(index) != self.slots[index].memory.is_some())
    }

    /// Moves every waiting command into `pending`. Returns `false` once no
    /// sender is left, or the app exits.
    fn take_commands(&mut self, commands: &Receiver<Command>) -> bool {
        loop {
            match commands.try_recv() {
                Ok(command) => self.queue(command),
                Err(TryRecvError::Empty) => return self.exit_by.is_none(),
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    /// Follows whether the desktop is locked or the computer asleep.
    fn follow_session(&mut self, state: SessionState) {
        if self.session_state == SessionState::Locked {
            // What was pressed on the locked desktop must do nothing after it.
            self.poll_events();
        }
        let before = mem::replace(&mut self.session_state, state);
        if state == SessionState::Asleep && before != SessionState::Asleep {
            self.save_all_devices();
        }
        if before != state {
            // After a failure the unlock is a new chance.
            self.may_listen |= state.is_active();
            self.may_watch_media |= state.is_active();
            for index in 0..self.slots.len() {
                self.slots[index].controlled.forgive();
                self.slots[index].controlled.refresh();
                if before.is_active() {
                    self.end_key_work(index);
                }
            }
        }
        if before.is_active() != state.is_active() {
            if before.is_active() {
                for slot in &mut self.slots {
                    slot.clear_oled();
                }
                self.last_telemetry = WorkerTelemetrySample::default();
                self.oled_battery_index = 0;
                self.oled_battery_cycle_due = None;
                self.oled_battery_cycle_wakes = false;
                self.environment.release_telemetry();
                self.stop_watching_media();
                self.stop_asking();
            } else {
                self.send_unsent_ups();
                self.ask_everything();
                self.look_for_all_silent();
                for index in 0..self.slots.len() {
                    if self.slots[index].capabilities.oled.is_some() {
                        self.slots[index].oled_last_frame = None;
                        self.slots[index].oled_cpu_warmup = true;
                        self.slots[index].oled_dirty = OledDirty::Full;
                    }
                    if self.slots[index].keeps_all {
                        // Its vendor application is looked for first.
                        self.kept_due.push(self.slots[index].key);
                    } else if self.slots[index].connected
                        && self.slots[index].capabilities.lighting.is_some()
                    {
                        self.sync(index);
                    }
                }
            }
        }
    }

    /// Queues a change, and does at once what every other `command` asks for.
    fn queue(&mut self, command: Command) {
        match command {
            Command::Apply(key, setting) => self.queue_setting(key, setting),
            Command::ChangeKeyColors {
                device,
                colors,
                turns_on,
            } => self.queue_key_colors(device, colors, turns_on),
            Command::ChangeKeyPair { device, change } => self.queue_key_pair(device, change),
            Command::ChangeStoredKey { device, change } => self.queue_stored_key(device, change),
            Command::ChangeMacros { device, task } => {
                self.pending.push((device, Change::Macros(task)));
            }
            Command::Restore { device, task } => self.begin_restore(device, task),
            Command::SaveCurve(device, equalizer) => {
                self.pending.push((device, Change::SaveCurve(equalizer)));
            }
            Command::SetOled(key, config) => {
                let off = config.cadence() == OledCadence::Off;
                self.may_watch_media = true;
                self.oled_configs.insert(key, config);
                if let Some(slot) = self.slots.iter_mut().find(|slot| slot.key == key) {
                    if off {
                        slot.clear_oled();
                    } else {
                        slot.oled_last_frame = None;
                        slot.oled_cpu_warmup = true;
                        slot.oled_dirty = OledDirty::Full;
                    }
                }
            }
            Command::SetControl(key, config) => {
                // Nobody waits for it any more.
                let over = match config.source {
                    Source::Device => FailedAction::TakeControl,
                    Source::App | Source::Unchosen => FailedAction::ReleaseControl,
                };
                self.note_success(key, over, None);
                if over == FailedAction::ReleaseControl {
                    // Its memory, the only thing read without a setting, does not count now.
                    self.note_success(key, FailedAction::Read, None);
                }
                self.control_configs.insert(key, config);
                if let Some(slot) = self.slots.iter_mut().find(|slot| slot.key == key) {
                    slot.controlled.forgive();
                    slot.controlled.refresh();
                }
            }
            Command::SwitchProfile(key, config) => {
                self.switch_profile(key);
                self.may_listen = true;
                self.queue(Command::SetControl(key, config));
            }
            Command::StartRecording(key, part) => {
                self.start_recording(key, part);
            }
            Command::StopRecording => {
                self.stop_recording();
            }
            Command::SetSession(state) => {
                self.follow_session(state);
            }
            Command::SetShown(shown) => {
                self.set_shown(shown);
                self.stop_hidden_recording();
            }
            Command::SetOnTaskbar(devices) => {
                self.set_on_taskbar(devices);
            }
            Command::SetOledInView(device) => {
                self.oled_in_view = device;
            }
            Command::SetBatteryInView(device) => {
                self.set_battery_in_view(device);
            }
            Command::SetLightsInView(device) => {
                self.set_lights_in_view(device);
            }
            Command::SetKeyTest(device) => self.set_key_test(device),
            Command::SetStoredLightInView(device) => {
                self.set_stored_light_in_view(device);
            }
            Command::SetKeyPairsInView(device) => {
                self.key_pairs_in_view = device;
                self.follow_table_view(Table::KeyPairs);
            }
            Command::SetStoredKeysInView(shown) => self.set_stored_keys_in_view(shown),
            Command::ExitBy(end) => self.exit_by = Some(end),
            Command::WindowShown => {
                self.vendor_app_check_due = true;
                // Someone looks at the list: a device that is not connected
                // is looked for again, also one that has a handle (asleep,
                // or awake after its retries ran out), or when the last scan
                // failed while another device is connected. One that reports
                // when it wakes up gets a look of its own (`set_shown`).
                let is_missing = |slot: &Slot| !slot.is_held() && !slot.is_silent();
                if self.slots.is_empty() || self.slots.iter().any(is_missing) || self.retries.failed
                {
                    self.retries.refill();
                    self.rescan_due = true;
                }
            }
        }
    }

    /// Sends the pending changes one by one, taking new commands after
    /// each, so a burst never sends values that were already replaced. Those that wait for
    /// the macros of their keyboard stay.
    fn apply_pending(&mut self, commands: &Receiver<Command>) -> bool {
        while !self.stopped {
            // First, because it decides what the device takes.
            self.follow_sources();
            let Some(next) = self.next_pending() else {
                break;
            };
            let (key, change) = self.pending.remove(next);
            self.forget_comparison(key);
            match change {
                Change::Setting(setting) => self.apply_requested(key, setting),
                Change::KeyColors(change) => self.change_key_colors(key, change),
                Change::KeyPair(change) => self.change_key_pair(key, change),
                Change::StoredKey(change) => self.change_stored_key(key, &change),
                Change::Macros(task) => self.begin_macro_task(key, task),
                Change::SaveCurve(equalizer) => self.save_changed_preset(key, equalizer),
            }
            if !self.take_commands(commands) {
                return false;
            }
        }
        true
    }

    /// Returns the position of the first pending change that can be sent now: one that waits
    /// for the macros of its keyboard or for a backup cannot.
    fn next_pending(&self) -> Option<usize> {
        let mut pending = self.pending.iter();
        pending.position(|(key, change)| {
            !self.waits_for_macros(*key, change) && !self.waits_for_restore(*key)
        })
    }

    /// Sends one setting the user asked for and saves it if it was taken.
    fn apply_requested(&mut self, key: DeviceKey, setting: Setting) {
        let failure = |reason| DeviceFailure {
            device: key,
            action: FailedAction::Apply,
            setting: Some(setting.kind()),
            reason,
        };
        let Some(index) = self.slots.iter().position(|slot| slot.key == key) else {
            self.report_failure(failure(FailureReason::NotConnected));
            return;
        };
        let sent = self.with_told_color(index, setting);
        let result = self.send_change(index, sent);
        self.log
            .note(|| format!("apply {sent:?}: {}", outcome(&result)));
        match result {
            Ok(()) => self.follow_taken_setting(index, sent, setting),
            Err(error) => {
                self.report_failed_change(failure(error.reason()), Change::Setting(setting));
                // Otherwise it was not changed, and it answered.
                if let ChangeError::Device(error) = error {
                    self.follow_failed_setting(index, setting.kind(), &error);
                }
            }
        }
    }

    /// Follows a `setting` that the device in slot `index` has taken from the user, and
    /// reports what the user `asked` for.
    fn follow_taken_setting(&mut self, index: usize, setting: Setting, asked: Setting) {
        let key = self.slots[index].key;
        let keeps = self.slots[index].keeps(setting.kind());
        if keeps {
            let is_new = !self.slots[index].kept.contains(&setting);
            if is_new && matches!(setting, Setting::PollingRate(_)) {
                self.restart = Some(Restart {
                    key,
                    until: self.now + RESTART_TIME,
                    left: false,
                });
            }
            self.keep(index, setting);
            // A keyboard leaves the bus after a change of its polling
            // rate, and Windows tells when it is back.
            self.read_after_change(index);
        } else {
            let connection = self.slots[index].connection;
            self.remember(index, setting, connection);
            self.schedule_save();
        }
        if self.slots[index]
            .device
            .as_ref()
            .is_some_and(|device| device.has_unsaved_changes())
        {
            self.slots[index].device_save_due = Some(self.now + DEVICE_SAVE_DELAY);
        }
        self.publish();
        if keeps {
            self.report(Msg::SettingTaken(key, asked));
        }
        self.note_success(key, FailedAction::Apply, Some(setting.kind()));
    }

    /// Follows the `error` of a setting `kind` that the device in slot `index` did not
    /// take.
    fn follow_failed_setting(&mut self, index: usize, kind: SettingKind, error: &Error) {
        if !self.can_have_been_asked(index) {
            return;
        }
        if is_link_error(error) {
            self.lose_link(index, error);
        } else if self.slots[index].keeps(kind) {
            // It may have taken the value all the same.
            self.read_after_change(index);
            self.publish();
        }
    }

    /// Tells whether a change that failed can have been sent to the device in slot
    /// `index`. Nothing is sent to one that must be asked or reports when it wakes up,
    /// and does not answer now: its handle is fine.
    fn can_have_been_asked(&self, index: usize) -> bool {
        let slot = &self.slots[index];
        let is_off = !slot.connected && slot.must_be_asked();
        slot.closed_for.is_none() && !is_off && !slot.is_silent()
    }

    /// Sends a change the user asked for, after a backup of what the device has
    /// stored if there is one to make. A light that the device stores is saved here,
    /// and so is a curve that a preset overwrites.
    fn send_change(&mut self, index: usize, setting: Setting) -> Result<(), ChangeError> {
        self.check_change(index, setting)?;
        self.save_backup(index)?;
        self.save_custom_curve(index, setting)?;
        let result = self.send_checked(index, setting);
        self.save_light(index, setting, result.is_ok());
        // A damaged curve was not sent.
        if matches!(result, Ok(()) | Err(Error::InvalidValue { .. })) {
            self.finish_curve(index, setting);
        }
        // Not only with the next report: the app may exit before.
        if result.is_ok() {
            self.follow_preset(index, setting);
        }
        Ok(result?)
    }

    /// Checks `setting` like [`Self::check_change`], then sends it.
    fn send_to_device(&mut self, index: usize, setting: Setting) -> mygearpanel_core::Result<()> {
        self.check_change(index, setting)?;
        self.send_checked(index, setting)
    }

    /// Checks `setting` against what the device reported, and that the device is
    /// there and may be talked to.
    fn check_change(&mut self, index: usize, setting: Setting) -> mygearpanel_core::Result<()> {
        self.check_setting(index, setting)?;
        self.check_access(index, setting.kind())
    }

    /// Checks that the device in slot `index` is there and that its settings, such as
    /// `kind`, may be changed now.
    fn check_access(&mut self, index: usize, kind: SettingKind) -> mygearpanel_core::Result<()> {
        let slot = &self.slots[index];
        if slot.connected && slot.is_closed() {
            return Err(Error::UnsupportedSetting(kind));
        }
        self.check_connected(index)
    }

    /// Checks that the device in slot `index` is there and that no other program needs
    /// it alone.
    fn check_connected(&mut self, index: usize) -> mygearpanel_core::Result<()> {
        let slot = &self.slots[index];
        // Its vendor application would lose its answers to us.
        if slot.connected && (slot.ask.is_some() || slot.keeps_all) {
            self.check_vendor_apps(self.now);
        }
        let slot = &self.slots[index];
        if slot.connected && slot.device.is_some() {
            Ok(())
        } else {
            Err(Error::Disconnected)
        }
    }

    /// Sends the checked `setting`; a timeout is tried once more, except on a
    /// device that is asleep then and reports when it wakes up. Of the DPI levels the
    /// device gets the one in use, as a DPI.
    fn send_checked(&mut self, index: usize, setting: Setting) -> mygearpanel_core::Result<()> {
        let curve = self.chosen_curve(index, setting);
        let curve = curve.map(|(equalizer, curve)| (equalizer, curve.to_owned()));
        let slot = &mut self.slots[index];
        let is_tried_once = slot.reports_waking();
        let setting = match setting {
            Setting::DpiLevels(levels) => slot.dpi_in_use(levels),
            _ => setting,
        };
        let device = slot.device.as_mut().ok_or(Error::Disconnected)?;
        let mut send = || match &curve {
            Some((equalizer, curve)) => device.set_custom_curve(*equalizer, curve),
            None => device.apply(setting),
        };
        match send() {
            Err(Error::Timeout) if !is_tried_once => send(),
            result => result,
        }
    }

    /// Stores `setting` as saved, keeping DPI and DPI X/Y in step so the
    /// next connect does not send an older value of the other. A level in use is saved as
    /// both too: they are what is sent, and all that an older version reads.
    fn remember(&mut self, index: usize, setting: Setting, connection: Connection) {
        if let Setting::DpiLevels(levels) = setting {
            self.remember(index, self.slots[index].dpi_in_use(levels), connection);
        }
        let slot = &self.slots[index];
        let key = slot.key;
        let mirrored = match setting {
            Setting::Dpi(dpi) => Some(Setting::DpiXy { x: dpi, y: dpi }),
            Setting::DpiXy { x, .. } => Some(Setting::Dpi(x)),
            Setting::DpiLevels(_)
            | Setting::PollingRate(_)
            | Setting::LiftOff(_)
            | Setting::Surface(_)
            | Setting::Switches(_)
            | Setting::ScrollGuard(_)
            | Setting::Lighting(_)
            | Setting::Brightness(_)
            | Setting::Sleep(_)
            | Setting::Debounce(_)
            | Setting::StoredLight(_)
            | Setting::Headset(_) => None,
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
            self.slots[index].controlled.has_tested_events &= !drained;
            if drained && self.is_on_page(self.slots[index].key) {
                self.has_late_events = false;
            }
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
        // Another program can cause many of these in a second, and nothing the
        // user does with a keyboard belongs in a log.
        if !matches!(
            event,
            Ok(None | Some(DeviceEvent::OtherProgram | DeviceEvent::Input(_)))
        ) {
            self.log.note(|| format!("{name}: event {event:?}"));
        }
        match event {
            Ok(None) => return false,
            Ok(Some(DeviceEvent::Input(input))) => self.take_input(index, input),
            Ok(Some(DeviceEvent::OtherProgram)) => self.note_other_program(index),
            Ok(Some(DeviceEvent::Heard)) if self.slots[index].connected => {
                self.slots[index].forget_misses();
            }
            Ok(Some(awake @ (DeviceEvent::Connected | DeviceEvent::Heard))) => {
                // A vendor app may have been started while the mouse slept.
                self.vendor_app_check_due = true;
                // Another program can cause answers without end, so they give no
                // fresh budget.
                let refilled =
                    awake == DeviceEvent::Connected && self.retries.refill_for_connect(self.now);
                let slot = &mut self.slots[index];
                if slot.is_waiting() {
                    if slot.reports_waking() && !self.retries.awaited.contains(&slot.key) {
                        self.retries.awaited.push(slot.key);
                    }
                    // The mouse woke up: a rescan connects to the mouse
                    // itself. The handle that waits for it stays until then,
                    // in case the mouse is not found.
                    if refilled {
                        self.rescan_due = true;
                    } else {
                        self.retry_later();
                        self.retry_last();
                    }
                    return true;
                }
                let slept = slot.connected;
                slot.connected = true;
                slot.lost_since = None;
                if awake == DeviceEvent::Connected {
                    slot.firmware.read_again();
                    slot.table_misses.clear();
                }
                if slept {
                    // It did not tell, so the time until now is not all use.
                    self.settle_use(index, false);
                }
                if self.slots[index].memory.is_some() {
                    // Not later in this turn: that application must keep the mouse.
                    self.check_vendor_apps(self.now);
                }
                if self.take_control(index) {
                    self.sync(index);
                }
                if self.slots[index].connected
                    && let Err(error) = self.read_kept_battery(index)
                {
                    self.lose_link(index, &error);
                }
                if self.slots[index].device.is_none() {
                    self.retry_last();
                }
                self.publish();
            }
            Ok(Some(DeviceEvent::Disconnected)) => {
                let key = self.slots[index].key;
                self.retries.awaited.retain(|awaited| *awaited != key);
                if self.slots[index].connected {
                    self.settle_use(index, true);
                }
                self.mark_disconnected(index);
                // A mouse that moves to its cable may arrive there before
                // its receiver reports the link down; the rescan for the
                // arrival then skipped it as connected.
                if self.last_arrival.take().is_some_and(|arrival| {
                    self.now.saturating_duration_since(arrival) <= ARRIVAL_WINDOW
                }) {
                    self.rescan_due = true;
                }
            }
            Ok(Some(DeviceEvent::Battery(battery))) => {
                self.take_battery(index, battery);
                self.publish();
            }
            Ok(Some(DeviceEvent::BatteryUnknown)) => {
                self.slots[index].battery = None;
                self.mark_battery_oleds_dirty();
                self.publish();
            }
            Ok(Some(DeviceEvent::PairsSwitched(are_on))) => self.take_pairs_on(index, are_on),
            Ok(Some(DeviceEvent::SettingChanged(setting))) => {
                self.follow_own_change(index, setting);
            }
            Err(error) => {
                // The handle is dead (cable pulled, receiver gone):
                // only a rescan can bring the device back.
                eprintln!("mygearpanel: {} lost: {error}", self.slots[index].info.name);
                self.log.note(|| "handle dropped".to_owned());
                self.lose_handle(index, &error);
                return false;
            }
        }
        true
    }

    /// Handles an answer to another program that talks to the device in slot `index`.
    fn note_other_program(&mut self, index: usize) {
        self.plan_reading(index);
        let heard = self.slots[index].company.heard.replace(self.now);
        let is_known = heard
            .is_some_and(|heard| self.now.saturating_duration_since(heard) < OTHER_PROGRAM_GONE);
        // Not every time: the program may never stop.
        if !is_known {
            let name = &self.slots[index].info.name;
            self.log
                .note(|| format!("{name}: another program talks to it"));
        }
        let is_pause_over = self
            .other_program_seen
            .is_none_or(|seen| self.now.saturating_duration_since(seen) >= OTHER_PROGRAM_PAUSE);
        if is_pause_over {
            self.other_program_seen = Some(self.now);
            self.vendor_app_check_due = true;
        }
    }

    /// Takes over the level that the device in slot `index` told just now.
    fn take_battery(&mut self, index: usize, battery: Battery) {
        self.slots[index].battery = Some(battery);
        self.batteries.note_level(self.slots[index].key);
        self.mark_battery_oleds_dirty();
    }

    /// Forgets devices whose handle is gone and that have not come back
    /// for [`FORGET_AFTER`].
    fn forget_lost(&mut self, now: Instant) {
        let count = self.slots.len();
        let lost_battery = self
            .slots
            .iter()
            .any(|slot| slot.battery.is_some() && slot.forget_at().is_some_and(|due| now >= due));
        self.slots
            .retain(|slot| slot.forget_at().is_none_or(|due| now < due));
        if self.slots.len() != count {
            if lost_battery {
                self.mark_battery_oleds_dirty();
            }
            self.publish();
        }
    }

    /// Looks for supported vendor apps and watches them while they run; when
    /// Logitech G HUB stops, Logitech devices are opened again to re-enter
    /// host mode and re-apply settings; when SteelSeries GG stops, connected
    /// SteelSeries devices re-apply saved settings and redraw their OLED.
    fn check_vendor_apps(&mut self, now: Instant) {
        let was_running: Vec<VendorApp> = self
            .vendor_app_watches
            .iter()
            .map(|&(app, _)| app)
            .collect();
        self.vendor_app_watches = self.environment.watch_vendor_apps();
        let running: Vec<VendorApp> = self
            .vendor_app_watches
            .iter()
            .map(|&(app, _)| app)
            .collect();
        if running == was_running {
            return;
        }
        self.log
            .note(|| format!("vendor apps running: {running:?}"));
        self.report(Msg::VendorAppsRunning(running.clone()));
        for &app in &running {
            if !was_running.contains(&app) {
                self.vendor_app_changed(app, true);
            }
        }
        for &app in &was_running {
            if !running.contains(&app) {
                self.vendor_app_changed(app, false);
            }
        }
        let gg_stopped = was_running.contains(&VendorApp::SteelSeriesGg)
            && !running.contains(&VendorApp::SteelSeriesGg);
        if gg_stopped {
            let steelseries_vid = VendorApp::SteelSeriesGg.vendor_id();
            for index in 0..self.slots.len() {
                if self.slots[index].info.vendor_id == steelseries_vid {
                    if self.slots[index].capabilities.oled.is_some() {
                        self.slots[index].oled_last_frame = None;
                        self.slots[index].oled_dirty = OledDirty::Full;
                    }
                    if self.slots[index].connected {
                        self.sync(index);
                    }
                }
            }
        }
        let g_hub_stopped = was_running.contains(&VendorApp::LogitechGHub)
            && !running.contains(&VendorApp::LogitechGHub);
        if g_hub_stopped {
            // G HUB left the mouse in onboard mode in a test; `take_control`
            // switches it back.
            let logitech_vid = VendorApp::LogitechGHub.vendor_id();
            for slot in &mut self.slots {
                if slot.info.vendor_id != logitech_vid {
                    continue;
                }
                // Forgetting counts from the handle drop, not from an
                // earlier sleep; a slot without a handle keeps its time.
                if slot.device.take().is_some() {
                    slot.lost_since = Some(now);
                }
                slot.connected = false;
            }
            // Only this rescan and its retries bring the devices back, and
            // the receiver may still be busy while G HUB lets go of it.
            self.retries.refill();
            self.rescan();
        }
    }

    /// Lists the devices again, skipping those connected now, takes over
    /// the ones found and reports the list.
    fn rescan(&mut self) {
        // Probe timeouts can make this slow; the worker may be stopped
        // meanwhile, so a waiting change must already be on disk.
        if self.save_due.is_some() {
            self.save_now();
        }
        self.rescan_due = false;
        self.retries.due = None;
        self.retries.attempts += 1;
        self.retries.last_attempt = Some(self.now);
        self.retries.failed = false;
        let held: Vec<(DeviceKey, Connection)> = self
            .slots
            .iter()
            .filter(|slot| slot.is_held())
            .map(|slot| (slot.key, slot.connection))
            .collect();
        let skip = |vendor_id, product_id, connection: Option<Connection>| {
            let key = DeviceKey::new(vendor_id, product_id);
            let is_same = |&(other, on)| {
                other == key && !connection.is_some_and(|connection| moved(on, connection))
            };
            held.iter().any(is_same)
        };
        let mut failures = Vec::new();
        let mut unsupported = Vec::new();
        let found =
            self.environment
                .discover(&skip, &mut |note| failures.push(note), &mut |line| {
                    unsupported.push(line);
                });
        self.retries.failed |= !failures.is_empty();
        for note in failures {
            self.log.note(|| note);
        }
        for line in unsupported {
            if self.unsupported.insert(line.clone()) {
                self.log.note(|| line);
            }
        }
        for device in found {
            self.log.note(|| {
                let info = device.info();
                format!("rescan found {} ({:?})", info.name, device.connection())
            });
            self.attach(device);
        }
        let slots = &self.slots;
        self.retries.awaited.retain(|key| {
            slots
                .iter()
                .any(|slot| slot.key == *key && slot.is_waiting())
        });
        for key in &self.retries.awaited {
            self.log
                .note(|| format!("{key} reported waking, but did not answer"));
        }
        // One rescan is one attempt, however many devices failed in it, and
        // never an immediate loop: its failure takes the next delay.
        let failed = self.retries.failed
            || !self.retries.awaited.is_empty()
            || self
                .slots
                .iter()
                .any(|slot| slot.device.is_none() && slot.closed_for.is_none());
        self.publish();
        if failed {
            self.retry_later();
        }
        if !self.rescan_due && self.retries.due.is_none() {
            // It sleeps after all: a rescan for another reason must not start
            // these looks again.
            self.retries.awaited.clear();
        }
    }

    /// Plans the next rescan after a failure, if the budget has one left
    /// and none is planned already (one attempt, however many devices
    /// failed; during a rescan its own planning comes after it).
    fn retry_later(&mut self) {
        if self.rescan_due || self.retries.due.is_some() {
            return;
        }
        match self.retries.next_step(self.now) {
            RetryStep::Now => self.rescan_due = true,
            RetryStep::After(delay) => self.retries.due = Some(self.now + delay),
            RetryStep::Never => {}
        }
    }

    /// Plans the last rescan of the budget for a device that connected, if
    /// [`Self::retry_later`] had no step left for it.
    fn retry_last(&mut self) {
        if !self.rescan_due && self.retries.due.is_none() {
            self.retries.plan_last();
        }
    }

    /// Returns the running application of the vendor that needs its devices alone.
    fn closed_for(&self, vendor_id: u16) -> Option<VendorApp> {
        self.vendor_app_watches
            .iter()
            .map(|&(app, _)| app)
            .find(|app| app.needs_device_alone() && app.vendor_id() == vendor_id)
    }

    /// Tells whether the device in slot `index` is already in use, though it was found
    /// on `found`. If it moved there, the report that it left its receiver is late or
    /// lost, so its use through that ends now.
    fn is_second_handle(&mut self, index: usize, found: Connection) -> bool {
        let slot = &self.slots[index];
        let has_moved = slot.connected && moved(slot.connection, found);
        if has_moved {
            self.settle_use(index, false);
        }
        self.slots[index].connected && !has_moved
    }

    /// Ends what the device in slot `index` was doing for the user, before its handle goes.
    fn let_go(&mut self, index: usize) {
        self.end_recording(index);
        self.release_keys(index);
    }

    /// Puts `slot` in the place `index` of the one it replaces, or else at the end, and
    /// returns where it is.
    fn place(&mut self, slot: Slot, index: Option<usize>) -> usize {
        if let Some(index) = index {
            self.let_go(index);
            self.slots[index] = slot;
            index
        } else {
            self.slots.push(slot);
            self.slots.len() - 1
        }
    }

    /// Takes over a found device and brings it to its saved settings.
    fn attach(&mut self, mut device: Box<dyn Device + Send>) {
        let info = device.info().clone();
        let key = DeviceKey::new(info.vendor_id, info.product_id);
        let index = self.slots.iter().position(|slot| slot.key == key);
        if index.is_some_and(|index| self.is_second_handle(index, device.connection())) {
            return;
        }
        let ask = NextQuestion::first(device.as_ref(), self.now);
        let waiting = device.is_waiting() || device.must_be_asked();
        let look_at =
            (device.is_waiting() && device.reports_waking()).then(|| self.now + LOOK_AGAIN_AFTER);
        if waiting && let Some(index) = index {
            if self.slots[index].connected {
                // It moved, and has not answered where it is now.
                self.let_go(index);
                self.mark_battery_oleds_dirty();
            }
            self.slots[index].take_silent(device, ask, look_at);
            self.events_waiting = true;
            return;
        }
        let capabilities = match device.capabilities() {
            Ok(capabilities) => capabilities,
            Err(error) => {
                eprintln!("mygearpanel: {} left out: {error}", info.name);
                self.retries.failed = true;
                return;
            }
        };
        let control = controlled::abilities_of(device.as_mut());
        let has_oled = capabilities.oled.is_some();
        let closed_for = self.closed_for(info.vendor_id);
        let waiting = waiting || closed_for.is_some();
        let battery = (!waiting).then(|| device.battery());
        if matches!(battery, Some(Ok(Some(_)))) {
            self.batteries.note_level(key);
        }
        // The next request would wait as long again.
        let is_silent = matches!(battery, Some(Err(Error::Timeout)))
            && (ask.is_some() || device.reports_waking());
        let old = index.map(|index| &self.slots[index]);
        let slot = Slot {
            key,
            short_name: device.short_name(),
            connected: !waiting,
            lost_since: closed_for.map(|_| self.now),
            connection: device.connection(),
            capabilities,
            supported: supported_kinds_of(device.as_ref()),
            battery: known_battery(battery.as_ref(), old.and_then(|old| old.battery)),
            spare_battery: None,
            key_colors: old.and_then(|old| old.key_colors.clone()),
            key_pairs: old.and_then(|old| old.key_pairs.clone()),
            stored_keys: old.map_or_default(|old| old.stored_keys.clone()),
            macros: old.and_then(|old| old.macros.clone()),
            table_misses: BTreeMap::new(),
            firmware: Firmware::of(device.as_ref(), old.map(|old| &old.firmware)),
            access: SettingsAccess::of(device.as_ref()),
            has_memory: device.can_release_control(),
            memory: None,
            answers_one_computer: device.answers_one_computer(),
            keeps_all: device.keeps_settings(),
            kept_kinds: kept_kinds_of(device.as_ref()),
            // The last values stay in case it cannot be read now.
            kept: old.map_or_default(|old| old.still_kept_by(device.as_ref())),
            ask,
            closed_for,
            answered: self.now,
            look_at,
            is_on_taskbar: self.on_taskbar.contains(&key),
            ask_if_awake_at: None,
            device_save_due: None,
            company: Company::default(),
            layout: device.keyboard_layout(),
            parts: device.parts(),
            controlled: old
                .map_or(&Controlled::default(), |old| &old.controlled)
                .for_new_slot(control),
            work: PartWork::default(),
            oled_last_frame: None,
            oled_shown: false,
            oled_next_due: None,
            oled_shift_due: None,
            oled_shift_step: 0,
            oled_cpu_warmup: true,
            oled_dirty: OledDirty::initial(!waiting && has_oled),
            info,
            device: closed_for.is_none().then_some(device),
        };
        let index = self.place(slot, index);
        self.slots[index].memory = self.is_for_memory(index).then(Vec::new);
        if self.slots[index].battery.is_some() {
            self.mark_battery_oleds_dirty();
        }
        if is_silent {
            self.lose_link(index, &Error::Timeout);
        } else if !waiting {
            self.plan_level(index);
            // One that keeps its settings has nothing to take from the computer.
            if self.slots[index].keeps_all || self.take_control(index) {
                self.sync(index);
            }
        }
        // Notifications read while waiting for the replies stay in the
        // driver; the next turn collects them before the worker sleeps.
        self.events_waiting = true;
    }

    /// Saves what the device in slot `index` uses on its own, unless a setting of it is saved:
    /// under the control of the computer it may not tell that any more. So they are written to
    /// disk before that starts; a write that fails is tried again, as every save, and does not
    /// stop the control.
    ///
    /// # Errors
    ///
    /// Returns the error if the device stopped answering. Then nothing is saved, and
    /// it keeps working on its own.
    fn keep_own_settings(&mut self, index: usize) -> mygearpanel_core::Result<()> {
        let slot = &mut self.slots[index];
        let key = slot.key;
        if slot.keeps_all || self.store.has_settings(key) {
            return Ok(());
        }
        let Some(device) = slot.device.as_mut() else {
            return Ok(());
        };
        let own = device.own_settings();
        self.log.note(|| match &own {
            Ok(own) => format!("own settings: {}", own.settings.len()),
            Err(error) => format!("own settings: failed: {error}"),
        });
        let own = match own {
            Ok(own) => own,
            Err(error) if is_link_error(&error) => return Err(error),
            Err(_) => return Ok(()),
        };
        for (setting, connection) in own.settings {
            let kind = setting.kind();
            if slot.supported.contains(&kind) && !slot.keeps(kind) {
                self.store.set(key, setting, connection);
            }
        }
        if own.left_out_buttons {
            self.buttons_left_out.insert(key);
        }
        if self.store.has_settings(key) {
            self.save_now();
        }
        Ok(())
    }

    /// Makes a device that was found or reconnected take its settings from the
    /// computer (a mouse may be in onboard mode, also after it woke up), after
    /// [`Self::keep_own_settings`]. Returns whether the saved settings can be sent now.
    ///
    /// One that the user lets use its own memory goes back to that instead, and gets none.
    fn take_control(&mut self, index: usize) -> bool {
        if self.slots[index].memory.is_some() {
            self.leave_on_memory(index);
            return false;
        }
        let kept = self.keep_own_settings(index);
        let Some(device) = self.slots[index].device.as_mut() else {
            return false;
        };
        let result = kept.and_then(|()| {
            let result = device.take_control();
            self.log
                .note(|| format!("take control: {}", outcome(&result)));
            result
        });
        let key = self.slots[index].key;
        if result.is_ok() && self.buttons_left_out.remove(&key) {
            self.report(Msg::ButtonsLeftOut(key, true));
        }
        // For a keyboard that MyGearPanel controls it did nothing: there only a
        // session that works counts.
        if result.is_ok() && self.slots[index].controlled.can.is_some() {
            return true;
        }
        // Another error is not fatal: values without a saved one can still be read. A driver
        // that needs the control to write says so for each of them.
        self.follow_outcome(index, FailedAction::TakeControl, &result)
    }

    /// Sends the saved settings to a device that just connected; a setting
    /// with no saved value is read from the device and saved instead. One that the
    /// device keeps itself is only read.
    fn sync(&mut self, index: usize) {
        if self.slots[index].memory.is_some() {
            return;
        }
        if self.slots[index].keeps_all {
            if let Err(error) = self.read_kept_settings(index) {
                let name = &self.slots[index].info.name;
                self.log.note(|| format!("read {name}: {error}"));
                self.lose_link(index, &error);
            }
            self.look_for_backup(index);
            self.plan_tables_on_connect(index);
            return;
        }
        let slot = &self.slots[index];
        let (key, connection) = (slot.key, slot.connection);
        let mut changed = false;
        for kind in slot.supported.clone() {
            // The mouse does not know the levels, and the DPI in force is sent by itself.
            if kind == SettingKind::DpiLevels {
                continue;
            }
            let scope = scope(kind, connection);
            let keeps = self.slots[index].keeps(kind);
            let saved = self.store.get(key, kind, scope).filter(|_| !keeps);
            let (action, result) = match saved {
                // A saved DPI X/Y sets the same sensor value; sending the
                // plain DPI first would only repeat it.
                Some(_) if kind == SettingKind::Dpi && self.has_saved_dpi_xy(index) => continue,
                Some(_) if kind == SettingKind::Lighting && self.is_saved_light_idle(index) => {
                    continue;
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
                        result.map(|setting| match setting {
                            Some(setting) if keeps => self.keep(index, setting),
                            Some(setting) => {
                                self.store.set_read(key, setting, scope);
                                changed = true;
                            }
                            // As in `read_kept_settings`: an old value may be wrong.
                            None => self.slots[index].kept.retain(|old| old.kind() != kind),
                        }),
                    )
                }
            };
            let Err(error) = result else {
                self.note_success(key, action, Some(kind));
                continue;
            };
            self.report_failure(DeviceFailure {
                device: key,
                action,
                setting: Some(kind),
                reason: FailureReason::from_error(&error),
            });
            if is_link_error(&error) {
                self.drop_handle(index);
                break;
            }
        }
        if changed {
            self.schedule_save();
        }
    }

    /// Sends one saved setting after a connect. A saved DPI X/Y the device
    /// rejects falls back to the saved plain DPI, if that one fits.
    fn restore(&mut self, index: usize, setting: Setting) -> mygearpanel_core::Result<()> {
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
    fn read(
        &mut self,
        index: usize,
        kind: SettingKind,
    ) -> mygearpanel_core::Result<Option<Setting>> {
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

    /// Drops the handle of a device whose link broke and plans a rescan
    /// ([`Self::retry_later`]) to look for it again.
    fn drop_handle(&mut self, index: usize) {
        self.settle_use(index, false);
        let slot = &mut self.slots[index];
        slot.note_silent_keys();
        slot.device = None;
        // Forgetting counts from now, even if the device was asleep long
        // before.
        slot.lost_since = Some(self.now);
        self.mark_disconnected(index);
        self.retry_later();
    }

    /// Drops the handle after `error`. A keyboard that was unplugged types all its
    /// keys when it is back; one that restarts for a new polling rate may not.
    fn lose_handle(&mut self, index: usize, error: &Error) {
        let slot = &self.slots[index];
        let restarts = self.restart.is_some_and(|restart| restart.key == slot.key);
        let is_unplugged =
            slot.device.is_some() && !restarts && matches!(error, Error::Disconnected);
        self.drop_handle(index);
        if is_unplugged {
            self.slots[index].controlled.has_silent_keys = false;
        }
    }

    fn mark_disconnected(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        // What arrived since its last answer may be its cable, and nothing else would
        // look there: its receiver reports only that it wakes up.
        let may_have_moved = self
            .newest_arrival
            .is_some_and(|arrival| arrival > slot.answered);
        if slot.connected && slot.reports_waking() && may_have_moved {
            self.rescan_due = true;
        }
        // One that is off is asked again and again: only the first time counts.
        let had_battery = slot.connected && slot.battery.is_some();
        slot.connected = false;
        slot.device_save_due = None;
        slot.firmware.read_again();
        slot.stop_asking_for_level();
        slot.oled_shown = false;
        slot.oled_last_frame = None;
        slot.lost_since.get_or_insert(self.now);
        if had_battery {
            self.mark_battery_oleds_dirty();
        }
        self.publish();
    }

    /// Writes the settings file [`SAVE_DELAY`] after this change, unless a
    /// later change moves it again.
    fn schedule_save(&mut self) {
        self.save_due = Some(self.now + SAVE_DELAY);
    }

    /// Saves pending changes to every device whose [`DEVICE_SAVE_DELAY`] has
    /// elapsed at `now`.
    fn save_due_devices(&mut self, now: Instant) {
        for index in 0..self.slots.len() {
            if self.slots[index]
                .device_save_due
                .is_some_and(|due| now >= due)
            {
                self.save_device_changes(index);
            }
        }
    }

    /// Saves pending changes to every connected device that has any waiting.
    fn save_all_devices(&mut self) {
        for index in 0..self.slots.len() {
            let needs_save = self.slots[index].device_save_due.is_some()
                || self.slots[index]
                    .device
                    .as_ref()
                    .is_some_and(|device| device.has_unsaved_changes());
            if needs_save {
                self.save_device_changes(index);
            }
        }
    }

    /// Saves pending changes to the device in slot `index`, if it is connected
    /// and reports unsaved changes.
    pub(super) fn save_device_changes(&mut self, index: usize) {
        self.slots[index].device_save_due = None;
        if !self.slots[index].connected {
            return;
        }
        let Some(device) = self.slots[index].device.as_mut() else {
            return;
        };
        if !device.has_unsaved_changes() {
            return;
        }
        let result = device.save_changes();
        let name = &self.slots[index].info.name;
        self.log
            .note(|| format!("save {name}: {}", outcome(&result)));
        let key = self.slots[index].key;
        let Err(error) = result else {
            self.note_success(key, FailedAction::Save, None);
            return;
        };
        self.report_failure(DeviceFailure {
            device: key,
            action: FailedAction::Save,
            setting: None,
            reason: FailureReason::from_error(&error),
        });
        if is_link_error(&error) {
            self.lose_link(index, &error);
        }
    }

    /// Stops the media watcher and clears cached track state.
    fn stop_watching_media(&mut self) {
        if self.watching_media {
            self.environment.stop_watching_media();
            self.watching_media = false;
        }
        self.last_now_playing = None;
        self.now_playing_scroll = None;
        self.now_playing_scrolled = false;
    }

    /// Marks OLED slots displaying device battery dirty so they redraw on the
    /// battery event without waiting for a timer.
    fn mark_battery_oleds_dirty(&mut self) {
        for slot in &mut self.slots {
            if slot.connected
                && slot.capabilities.oled.is_some()
                && slot.oled_dirty == OledDirty::None
                && self
                    .oled_configs
                    .get(&slot.key)
                    .is_some_and(|cfg| cfg.enabled && cfg.contains(OledMetric::DeviceBattery))
            {
                slot.oled_dirty = OledDirty::EventOnly;
            }
        }
    }

    /// Starts or stops the Windows media watcher according to active OLED
    /// configs, advances any active one-shot scroll pass, marks affected slots
    /// dirty on track or scroll changes and returns whether a non-empty track
    /// is currently active.
    fn sync_media_watcher(&mut self, now: Instant) -> bool {
        let any_needs_media = self.slots.iter().any(|slot| {
            slot.connected
                && slot.device.is_some()
                && slot.capabilities.oled.is_some()
                && self
                    .oled_configs
                    .get(&slot.key)
                    .is_some_and(|cfg| cfg.enabled && cfg.contains(OledMetric::NowPlaying))
        });
        if any_needs_media {
            if !self.watching_media && self.may_watch_media {
                self.watching_media = self.environment.start_watching_media();
                self.may_watch_media = self.watching_media;
            }
            let current_media = if self.watching_media {
                self.environment.now_playing()
            } else {
                None
            };
            if current_media != self.last_now_playing {
                let track_changed = self
                    .last_now_playing
                    .as_ref()
                    .map(|track| (&track.title, &track.artist))
                    != current_media
                        .as_ref()
                        .map(|track| (&track.title, &track.artist));
                let became_idle = self
                    .last_now_playing
                    .as_ref()
                    .is_some_and(OledNowPlaying::has_text)
                    && !current_media.as_ref().is_some_and(OledNowPlaying::has_text);
                if track_changed {
                    self.now_playing_scrolled = false;
                    self.now_playing_scroll = None;
                }
                if let Some(track) = current_media
                    .as_ref()
                    .filter(|track| track.state == crate::oled::OledPlaybackState::Playing)
                {
                    if !self.now_playing_scrolled && self.now_playing_scroll.is_none() {
                        self.now_playing_scroll = NowPlayingScroll::start(track, now);
                    }
                } else {
                    self.now_playing_scroll = None;
                }
                self.last_now_playing = current_media;
                self.mark_now_playing_oleds_dirty(became_idle);
            } else if let Some(mut scroll) = self.now_playing_scroll
                && now >= scroll.next_due()
            {
                if scroll.advance(now) {
                    self.now_playing_scroll = Some(scroll);
                } else {
                    self.now_playing_scroll = None;
                    self.now_playing_scrolled = true;
                }
                self.mark_now_playing_oleds_dirty(false);
            }
        } else {
            self.stop_watching_media();
        }
        self.last_now_playing
            .as_ref()
            .is_some_and(OledNowPlaying::has_text)
    }

    /// Marks connected OLED slots with Now Playing enabled as dirty.
    fn mark_now_playing_oleds_dirty(&mut self, full: bool) {
        for slot in &mut self.slots {
            if slot.connected
                && slot.capabilities.oled.is_some()
                && self
                    .oled_configs
                    .get(&slot.key)
                    .is_some_and(|cfg| cfg.enabled && cfg.contains(OledMetric::NowPlaying))
            {
                if full {
                    slot.oled_dirty = OledDirty::Full;
                } else if slot.oled_dirty == OledDirty::None {
                    slot.oled_dirty = OledDirty::EventOnly;
                }
            }
        }
    }

    /// Updates active OLED displays that are due or dirty, enforcing the
    /// stay-light rules (0 wakeups when off, disconnected, locked, or asleep;
    /// once per 5 minutes for event-only burn-in shift; once per minute for
    /// clock-only; at most every 2 s for CPU/RAM/GPU; unchanged frames are
    /// never re-sent; event-only redraws reuse the cached OS telemetry sample).
    fn refresh_oleds(&mut self, now: Instant) {
        if !self.session_state.is_active() {
            for slot in &mut self.slots {
                slot.oled_next_due = None;
                slot.oled_shift_due = None;
            }
            self.last_telemetry = WorkerTelemetrySample::default();
            self.oled_battery_index = 0;
            self.oled_battery_cycle_due = None;
            self.oled_battery_cycle_wakes = false;
            self.environment.release_telemetry();
            self.stop_watching_media();
            return;
        }
        let has_active_media = self.sync_media_watcher(now);
        let current_battery = self.sync_oled_battery_cycle(now, has_active_media);
        let mut any_needs_os_telemetry = false;
        let mut keep_cpu = false;
        let mut keep_nvml = false;
        let mut request = WorkerTelemetryRequest::default();
        let mut due_slots = Vec::new();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if !slot.connected || slot.device.is_none() || slot.capabilities.oled.is_none() {
                slot.oled_next_due = None;
                slot.oled_shift_due = None;
                continue;
            }
            let Some(config) = self.oled_configs.get(&slot.key) else {
                slot.oled_next_due = None;
                slot.oled_shift_due = None;
                continue;
            };
            let base_cadence = config.cadence();
            if base_cadence == OledCadence::Off {
                slot.oled_next_due = None;
                slot.oled_shift_due = None;
                continue;
            }
            let showing_media = has_active_media && config.contains(OledMetric::NowPlaying);
            let cadence = if showing_media {
                OledCadence::EventOnly
            } else {
                base_cadence
            };
            if matches!(cadence, OledCadence::Minute | OledCadence::Poll(_)) {
                any_needs_os_telemetry = true;
            }
            if !showing_media {
                keep_cpu |= config.contains(OledMetric::CpuLoad);
                keep_nvml |= config.contains(OledMetric::GpuTemp);
            }
            let timer_due = slot.oled_next_due.is_some_and(|due| now >= due);
            let shift_due = slot.oled_shift_due.is_some_and(|due| now >= due);
            let sample_due = slot.oled_dirty == OledDirty::Full
                || (timer_due && matches!(cadence, OledCadence::Minute | OledCadence::Poll(_)));
            if !sample_due && slot.oled_dirty != OledDirty::EventOnly && !shift_due {
                continue;
            }
            if sample_due && !showing_media {
                add_oled_metrics_to_request(config, &mut request);
            }
            due_slots.push((index, sample_due, cadence));
        }
        if any_needs_os_telemetry {
            if !keep_cpu {
                self.last_telemetry.cpu_load_percent = None;
                self.last_telemetry.cpu_temp_c = None;
            }
            if !keep_nvml {
                self.last_telemetry.gpu_temp_c = None;
                self.last_telemetry.gpu_load_percent = None;
            }
            self.environment
                .release_unused_telemetry(keep_cpu, keep_nvml);
        } else {
            self.last_telemetry = WorkerTelemetrySample::default();
            self.environment.release_telemetry();
        }
        if due_slots.is_empty() {
            return;
        }
        if request.any() {
            let sampled = self.environment.sample_telemetry(request);
            merge_telemetry_sample(&mut self.last_telemetry, request, sampled);
        }
        self.render_due_oled_slots(due_slots, current_battery, now);
    }

    /// Returns all connected devices that currently report a battery level,
    /// with their OLED icon and same-kind index chosen from all known battery
    /// devices (including sleeping or disconnected ones) so identities stay
    /// stable when one device falls asleep.
    fn oled_batteries(&self) -> Vec<OledBattery> {
        let mut known_counts = [0_u8; 3];
        for slot in &self.slots {
            if slot.capabilities.battery || slot.battery.is_some() {
                let idx = device_kind_slot(slot.info.kind);
                known_counts[idx] = known_counts[idx].saturating_add(1);
            }
        }
        let mut seen = [0_u8; 3];
        let mut batteries = Vec::new();
        for slot in &self.slots {
            if !slot.capabilities.battery && slot.battery.is_none() {
                continue;
            }
            let idx = device_kind_slot(slot.info.kind);
            seen[idx] = seen[idx].saturating_add(1);
            if !slot.connected {
                continue;
            }
            let Some(battery) = slot.battery else {
                continue;
            };
            batteries.push(OledBattery {
                kind: slot.info.kind,
                same_kind_index: (known_counts[idx] > 1).then_some(seen[idx]),
                percent: battery.percent,
            });
        }
        batteries
    }

    /// Advances the OLED battery cycling state when 2+ battery devices are
    /// connected and at least one visible OLED display is showing battery
    /// (excluding displays currently showing a media track). Reuses existing
    /// poll wakeups when polled metrics are active and stops when fewer than
    /// 2 battery devices are connected.
    fn sync_oled_battery_cycle(
        &mut self,
        now: Instant,
        has_active_media: bool,
    ) -> Option<OledBattery> {
        let mut any_battery_oled = false;
        let mut any_polled_battery_oled = false;
        for slot in &self.slots {
            if !slot.connected || slot.device.is_none() || slot.capabilities.oled.is_none() {
                continue;
            }
            if let Some(config) = self.oled_configs.get(&slot.key)
                && config.enabled
                && config.contains(OledMetric::DeviceBattery)
                && !(has_active_media && config.contains(OledMetric::NowPlaying))
            {
                any_battery_oled = true;
                if matches!(config.cadence(), OledCadence::Poll(_)) {
                    any_polled_battery_oled = true;
                }
            }
        }
        let batteries = self.oled_batteries();
        if !any_battery_oled || batteries.len() < 2 {
            self.oled_battery_index = 0;
            self.oled_battery_cycle_due = None;
            self.oled_battery_cycle_wakes = false;
            return batteries.into_iter().next();
        }
        self.oled_battery_cycle_wakes = !any_polled_battery_oled;
        if self.oled_battery_cycle_due.is_some_and(|due| now >= due) {
            self.oled_battery_index = (self.oled_battery_index + 1) % batteries.len();
            self.oled_battery_cycle_due = Some(now + OLED_BATTERY_CYCLE_INTERVAL);
            self.mark_battery_oleds_dirty();
        } else {
            self.oled_battery_index %= batteries.len();
            if self.oled_battery_cycle_due.is_none() {
                self.oled_battery_cycle_due = Some(now + OLED_BATTERY_CYCLE_INTERVAL);
            }
        }
        Some(batteries[self.oled_battery_index])
    }

    /// Renders and sends updated OLED frames for each due slot, dropping any
    /// keyboard handle whose write fails with a link error.
    fn render_due_oled_slots(
        &mut self,
        due_slots: Vec<(usize, bool, OledCadence)>,
        device_battery: Option<OledBattery>,
        now: Instant,
    ) {
        let snapshot = OledSnapshot {
            gpu_temp_c: self.last_telemetry.gpu_temp_c,
            gpu_load_percent: self.last_telemetry.gpu_load_percent,
            cpu_load_percent: self.last_telemetry.cpu_load_percent,
            cpu_temp_c: self.last_telemetry.cpu_temp_c,
            ram_percent: self.last_telemetry.ram_percent,
            device_battery,
            clock: self.last_telemetry.clock.map(|(h, m, _)| (h, m)),
            now_playing: self.last_now_playing.clone(),
        };
        let mut dropped = Vec::new();
        for (index, sample_due, cadence) in due_slots {
            let Some(config) = self.oled_configs.get(&self.slots[index].key).cloned() else {
                continue;
            };
            let slot = &mut self.slots[index];
            advance_oled_shift(slot, now);
            let scroll_px = self.now_playing_scroll.and_then(NowPlayingScroll::offset);
            let frame =
                render_oled_frame_scrolled(&config, &snapshot, slot.oled_shift_step, scroll_px);
            slot.oled_dirty = OledDirty::None;
            let changed = slot.oled_last_frame.as_ref() != Some(&frame);
            if changed
                && let Some(device) = slot.device.as_mut()
                && let Err(error) = device.write_oled(&frame)
            {
                self.log.note(|| format!("OLED write failed: {error}"));
                if is_link_error(&error) {
                    slot.oled_next_due = None;
                    slot.oled_shift_due = None;
                    dropped.push(index);
                } else {
                    slot.oled_next_due = schedule_oled_slot(
                        slot,
                        &config,
                        cadence,
                        self.last_telemetry,
                        sample_due,
                        now,
                    );
                }
                continue;
            }
            if changed {
                slot.oled_last_frame = Some(frame);
                slot.oled_shown = true;
            }
            slot.oled_next_due =
                schedule_oled_slot(slot, &config, cadence, self.last_telemetry, sample_due, now);
        }
        for index in dropped {
            self.drop_handle(index);
        }
    }

    /// Reports the picture drawn last on the OLED display that the page draws
    /// now, when it is another one. Nothing is drawn or asked for because of
    /// that.
    fn report_oled(&mut self) {
        let Some(key) = self.oled_in_view else {
            return;
        };
        let slot = self.slots.iter().find(|slot| slot.key == key);
        let picture = slot
            .and_then(|slot| slot.oled_last_frame.as_ref())
            .map(|frame| OledPicture {
                device: key,
                dots: Box::new(*frame),
            });
        if self.oled_reported != picture {
            self.oled_reported.clone_from(&picture);
            self.report(Msg::OledChanged(picture));
        }
    }

    /// Writes the settings file now. After a failure the values stay in memory and
    /// are tried again after each of [`SAVE_RETRY_PAUSES`], with the next change and
    /// at exit.
    fn save_now(&mut self) {
        self.save_due = None;
        self.save_retry = SaveRetry::default();
        self.write_settings();
    }

    /// Writes the settings file; a failure is reported when no try is left.
    fn write_settings(&mut self) {
        let SaveRetry { tries, .. } = mem::take(&mut self.save_retry);
        let failure = if let Some(file) = &mut self.store_file {
            let Err(error) = self.store.save(file) else {
                return;
            };
            eprintln!(
                "mygearpanel: cannot save {}: {error}",
                file.path().display()
            );
            let pause = SAVE_RETRY_PAUSES.get(tries);
            self.save_retry = SaveRetry {
                is_needed: true,
                due: pause.map(|&pause| self.now + pause),
                tries: tries + 1,
            };
            if pause.is_some() {
                return;
            }
            SaveFailure::Io(error.kind())
        } else {
            eprintln!("mygearpanel: cannot save the settings: APPDATA is not set");
            SaveFailure::NoLocation
        };
        self.report(Msg::SaveFailed(failure));
    }

    /// Ends the restart of a keyboard that left and is back.
    fn follow_restart(&mut self) {
        let Some(restart) = &mut self.restart else {
            return;
        };
        let connected = self
            .slots
            .iter()
            .any(|slot| slot.key == restart.key && slot.connected);
        if !connected {
            restart.left = true;
        } else if restart.left {
            self.restart = None;
        }
    }

    /// Returns the values of the device in `slot`, as far as they are known.
    fn settings_of(&self, slot: &Slot) -> Vec<Setting> {
        if let Some(memory) = &slot.memory {
            return memory.clone();
        }
        if slot.keeps_all {
            return slot.kept.clone();
        }
        let kinds = slot.supported.iter().copied();
        kinds
            .filter_map(|kind| {
                if slot.keeps(kind) {
                    slot.kept_value(kind)
                } else {
                    self.store.get(slot.key, kind, scope(kind, slot.connection))
                }
            })
            .collect()
    }

    /// Reports every known device to the UI, unless the list is the same
    /// as the one sent last.
    fn publish(&mut self) {
        self.follow_restart();
        self.end_failures_of_made_changes();
        self.follow_reported_presets();
        let views: Vec<DeviceView> = self
            .slots
            .iter()
            .map(|slot| DeviceView {
                key: slot.key,
                info: slot.info.clone(),
                short_name: slot.short_name,
                connection: slot.connected.then_some(slot.connection),
                last_connection: slot.connection,
                keeps_settings: slot.keeps_all,
                takes_settings: !slot.is_closed(),
                answers_one_computer: slot.answers_one_computer,
                restarts: !slot.connected
                    && self.restart.is_some_and(|restart| restart.key == slot.key),
                layout: slot.layout,
                parts: slot.parts,
                control: slot.controlled.can,
                is_controlled: slot.controlled.is_running(),
                has_memory: slot.has_memory,
                capabilities: slot.capabilities.clone(),
                supported: slot.supported.clone(),
                settings: self.settings_of(slot),
                custom_curves: Equalizer::ALL
                    .into_iter()
                    .filter(|&it| self.store.custom_curve(slot.key, it).is_some())
                    .collect(),
                unfinished_curves: Equalizer::ALL
                    .into_iter()
                    .filter(|&it| self.store.is_curve_unfinished(slot.key, it))
                    .collect(),
                changed_presets: Equalizer::ALL
                    .into_iter()
                    .filter(|&it| self.is_changed_preset(slot, it))
                    .collect(),
                battery: slot.battery,
                spare_battery: slot.spare_battery.filter(|_| slot.connected),
                key_colors: slot.key_colors.clone(),
                key_pairs: slot.key_pairs.clone(),
                pairs_on: self.store.pairs_on(slot.key),
                stored_keys: slot.stored_keys.clone(),
                macros: self.macros_view(slot),
                restore: self
                    .restores
                    .get(&slot.key)
                    .map(|restore| restore.view.clone()),
                tells_firmware: slot.firmware.is_told,
                firmware: slot.firmware.versions.clone(),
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

    /// Reports `failure` and remembers it, to tell when it is over.
    fn report_failure(&mut self, failure: DeviceFailure) {
        self.failures.retain(|known| !known.is_same_as(&failure));
        self.failures.push(failure);
        self.unproven
            .retain(|(known, _)| !known.is_same_as(&failure));
        self.report(Msg::ApplyFailed(failure));
    }

    /// Reports `failure` of `change`, which the device can have made all the same.
    fn report_failed_change(&mut self, failure: DeviceFailure, change: Change) {
        self.report_failure(failure);
        self.unproven.push((failure, change));
    }

    /// Reports the failures as over whose change the device turned out to have made. The
    /// page shows the new value then, and choosing it again would send nothing.
    fn end_failures_of_made_changes(&mut self) {
        let is_made = |(failure, change): &(DeviceFailure, Change)| {
            let mut slots = self.slots.iter();
            let slot = slots.find(|slot| slot.key == failure.device);
            slot.is_some_and(|slot| slot.has_already(change))
        };
        let made: Vec<DeviceFailure> = self
            .unproven
            .iter()
            .filter(|it| is_made(it))
            .map(|(failure, _)| *failure)
            .collect();
        for failure in made {
            self.note_success(failure.device, failure.action, failure.setting);
        }
    }

    /// Reports what is over because `action` has worked for `setting` on `device`.
    fn note_success(
        &mut self,
        device: DeviceKey,
        action: FailedAction,
        setting: Option<SettingKind>,
    ) {
        let is_over = |failure: &DeviceFailure| {
            failure.device == device && failure.is_over_with(action, setting)
        };
        let over: Vec<DeviceFailure> = self.failures.iter().copied().filter(is_over).collect();
        self.failures.retain(|failure| !is_over(failure));
        self.unproven.retain(|(failure, _)| !is_over(failure));
        for failure in over {
            self.report(Msg::FailureOver(failure));
        }
    }
}

/// Maps a [`mygearpanel_core::DeviceKind`] to an index in a 3-element array.
const fn device_kind_slot(kind: mygearpanel_core::DeviceKind) -> usize {
    match kind {
        mygearpanel_core::DeviceKind::Mouse => 0,
        mygearpanel_core::DeviceKind::Headset => 1,
        mygearpanel_core::DeviceKind::Keyboard => 2,
    }
}

/// Marks the OS telemetry fields required by `config` in `request`.
fn add_oled_metrics_to_request(config: &OledConfig, request: &mut WorkerTelemetryRequest) {
    let want_cpu = config.contains(OledMetric::CpuLoad);
    let want_nvml = config.contains(OledMetric::GpuTemp);
    request.cpu_load |= want_cpu;
    request.cpu_temp |= want_cpu;
    request.ram_percent |= config.contains(OledMetric::RamUsage);
    request.gpu_load |= want_nvml;
    request.gpu_temp |= want_nvml;
    request.clock |= config.contains(OledMetric::Clock);
}

/// Copies the freshly sampled fields asked for in `request` into `cached`.
fn merge_telemetry_sample(
    cached: &mut WorkerTelemetrySample,
    request: WorkerTelemetryRequest,
    sampled: WorkerTelemetrySample,
) {
    if request.cpu_load {
        cached.cpu_load_percent = sampled.cpu_load_percent;
    }
    if request.cpu_temp {
        cached.cpu_temp_c = sampled.cpu_temp_c;
    }
    if request.ram_percent {
        cached.ram_percent = sampled.ram_percent;
    }
    if request.gpu_load {
        cached.gpu_load_percent = sampled.gpu_load_percent;
    }
    if request.gpu_temp {
        cached.gpu_temp_c = sampled.gpu_temp_c;
    }
    if request.clock {
        cached.clock = sampled.clock;
    }
}

/// Advances the OLED burn-in pixel shift once [`OLED_SHIFT_INTERVAL`] has passed.
fn advance_oled_shift(slot: &mut Slot, now: Instant) {
    if slot.oled_shift_due.is_some_and(|due| now >= due) {
        slot.oled_shift_step = (slot.oled_shift_step + 1) % OLED_SHIFT_OFFSETS.len();
        slot.oled_shift_due = Some(now + OLED_SHIFT_INTERVAL);
    } else if slot.oled_shift_due.is_none() {
        slot.oled_shift_due = Some(now + OLED_SHIFT_INTERVAL);
    }
}

/// Computes the next OLED deadline for `slot`, keeping the existing poll
/// deadline on event-only redraws and doing a 2 s first follow-up after the
/// initial CPU tick baseline.
fn schedule_oled_slot(
    slot: &mut Slot,
    config: &OledConfig,
    cadence: OledCadence,
    sample: WorkerTelemetrySample,
    sample_due: bool,
    now: Instant,
) -> Option<Instant> {
    if cadence == OledCadence::EventOnly {
        return slot.oled_shift_due;
    }
    if !sample_due && slot.oled_next_due.is_some() {
        return slot.oled_next_due;
    }
    if config.contains(OledMetric::CpuLoad)
        && sample.cpu_load_percent.is_none()
        && mem::take(&mut slot.oled_cpu_warmup)
    {
        return Some(now + OledInterval::Ms2000.as_duration());
    }
    if sample.cpu_load_percent.is_some() {
        slot.oled_cpu_warmup = false;
    }
    next_oled_deadline(cadence, sample, now)
}

/// Computes the next OLED refresh deadline for `cadence` at `now`.
fn next_oled_deadline(
    cadence: OledCadence,
    sample: WorkerTelemetrySample,
    now: Instant,
) -> Option<Instant> {
    match cadence {
        OledCadence::Off | OledCadence::EventOnly => None,
        OledCadence::Minute => {
            let secs_left = u64::from(60 - sample.clock.map_or(0, |(_, _, s)| s.min(59)));
            Some(now + Duration::from_secs(secs_left.max(1)))
        }
        OledCadence::Poll(interval) => Some(now + interval),
    }
}

/// Starts the device worker on its own thread.
///
/// It works with the saved `settings`, those of [`SettingsStore::default_path`] as they were
/// loaded, and keeps the diagnostic log at [`log_path`], then reports to `proxy` until the window is
/// closed or `inbox` has no sender left. `control_configs` are the arguments of
/// [`Worker::set_control_configs`]. Between turns it sleeps until a
/// device has a report or a sender wakes it ([`crate::wake::channel`]).
///
/// # Errors
///
/// Returns the I/O error if the thread cannot be started.
pub fn spawn(
    proxy: Proxy<Msg>,
    inbox: CommandInbox,
    settings: Option<Loaded<SettingsStore>>,
    oled_configs: BTreeMap<DeviceKey, OledConfig>,
    control_configs: (BTreeMap<DeviceKey, ControlConfig>, bool),
) -> io::Result<JoinHandle<()>> {
    spawn_worker(
        proxy,
        inbox,
        settings,
        Files {
            batteries: app_data_file("battery.dat"),
            macros: macro_folder(),
            backups: backup_folder(),
            log: log_path(),
        },
        (oled_configs, control_configs),
        SystemEnvironment::new,
    )
}

/// Starts the device worker like [`spawn`], but over the simulated `devices`
/// and with its files in `folder`; it keeps no diagnostic log.
///
/// # Errors
///
/// Returns the I/O error if the thread cannot be started.
pub fn spawn_simulated(
    proxy: Proxy<Msg>,
    inbox: CommandInbox,
    devices: SimulatedDevices,
    folder: &Path,
) -> io::Result<JoinHandle<()>> {
    spawn_worker(
        proxy,
        inbox,
        Some(SettingsStore::load(&folder.join("settings.ini"))),
        Files {
            batteries: Some(folder.join("battery.dat")),
            macros: Some(folder.join(MACRO_FOLDER)),
            backups: Some(folder.join(BACKUP_FOLDER)),
            log: None,
        },
        (BTreeMap::new(), (BTreeMap::new(), false)),
        |wake| SimulatedEnvironment::new(devices, wake),
    )
}

/// Where the worker keeps its files; it goes without those that are `None`.
struct Files {
    batteries: Option<PathBuf>,
    /// The folder for our copy of the macros that keyboards store.
    macros: Option<PathBuf>,
    /// The folder for the backups of keyboards.
    backups: Option<PathBuf>,
    log: Option<PathBuf>,
}

/// Starts the worker thread with `settings` and `files`; `environment` runs on that thread.
fn spawn_worker<E: Environment>(
    proxy: Proxy<Msg>,
    inbox: CommandInbox,
    settings: Option<Loaded<SettingsStore>>,
    files: Files,
    (oled_configs, (control_configs, are_choices_lost)): (
        BTreeMap<DeviceKey, OledConfig>,
        (BTreeMap<DeviceKey, ControlConfig>, bool),
    ),
    environment: impl FnOnce(Arc<Wake>) -> E + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    let CommandInbox { receiver, wake } = inbox;
    thread::Builder::new()
        .name("devices".to_owned())
        .spawn(move || {
            let (store, file, problem) = match settings {
                Some(Loaded {
                    content,
                    file,
                    problem,
                }) => (content, Some(file), problem),
                None => (SettingsStore::default(), None, None),
            };
            let send = move |msg| proxy.send(msg);
            let mut worker = Worker::new(environment(wake), send, store, file);
            if let Some(problem) = problem {
                worker.report_file_problem(problem);
            }
            worker.set_oled_configs(oled_configs);
            worker.set_control_configs(control_configs, are_choices_lost);
            if let Some(path) = files.batteries {
                worker.set_battery_history(BatteryHistory::load(&path, unix_time()));
            }
            if let Some(folder) = files.macros {
                worker.load_keyboard_macros(&folder);
            }
            if let Some(folder) = files.backups {
                worker.set_backup_folder(folder);
            }
            if let Some(log) = files.log
                && let Err(error) = worker.log_to(&log, LOG_LIMIT)
            {
                eprintln!(
                    "mygearpanel: cannot open the log {}: {error}",
                    log.display()
                );
            }
            worker.run(&receiver);
        })
}

/// Returns the time `unix` seconds after 1970-01-01 as
/// `2026-12-21 13:57:30 UTC`, for the log.
///
/// UTC, so a log from any time zone reads the same; no OS call is needed.
pub(crate) fn utc_text(unix: u64) -> String {
    let Date { year, month, day } = Date::of(unix);
    let time = unix % SECONDS_PER_DAY;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        time / 3600,
        time / 60 % 60,
        time % 60
    )
}

/// Returns `ok` or the error, for the log.
fn outcome<E: fmt::Display>(result: &Result<(), E>) -> String {
    match result {
        Ok(()) => "ok".to_owned(),
        Err(error) => format!("failed: {error}"),
    }
}

/// Whether a new value of kind `new` makes a waiting one of kind `old`
/// useless: the same kind does, and DPI, DPI X/Y and the DPI levels set the same thing.
fn replaces(new: SettingKind, old: SettingKind) -> bool {
    let is_dpi = |kind| {
        matches!(
            kind,
            SettingKind::Dpi | SettingKind::DpiXy | SettingKind::DpiLevels
        )
    };
    new == old || (is_dpi(new) && is_dpi(old))
}

/// Returns the level that is known after it was `read`; `None`: it was not asked for.
/// A failed read says nothing, so the `old` one stays.
fn known_battery(
    read: Option<&mygearpanel_core::Result<Option<Battery>>>,
    old: Option<Battery>,
) -> Option<Battery> {
    match read {
        None => None,
        Some(Ok(battery)) => *battery,
        Some(Err(_)) => old,
    }
}

/// Returns the connection a saved setting belongs to: the polling rate is
/// saved per connection, everything else once.
const fn scope(kind: SettingKind, connection: Connection) -> Option<Connection> {
    match kind {
        SettingKind::PollingRate => Some(connection),
        SettingKind::Dpi
        | SettingKind::DpiXy
        | SettingKind::DpiLevels
        | SettingKind::LiftOff
        | SettingKind::Surface
        | SettingKind::Switches
        | SettingKind::ScrollGuard
        | SettingKind::Lighting
        | SettingKind::Brightness
        | SettingKind::Sleep
        | SettingKind::Debounce
        | SettingKind::StoredLight
        | SettingKind::Headset(_) => None,
    }
}

/// Checks `setting` against what the device reported, before anything is
/// sent.
fn check(
    setting: Setting,
    capabilities: &Capabilities,
    supported: &[SettingKind],
) -> mygearpanel_core::Result<()> {
    let kind = setting.kind();
    if !supported.contains(&kind) {
        return Err(Error::UnsupportedSetting(kind));
    }
    let dpis = match setting {
        Setting::Dpi(dpi) => vec![dpi],
        Setting::DpiXy { x, y } => vec![x, y],
        Setting::DpiLevels(all) => all.levels().iter().flat_map(|it| [it.0, it.1]).collect(),
        Setting::PollingRate(rate) => {
            if capabilities.polling_rates.contains(&rate) {
                return Ok(());
            }
            return Err(Error::InvalidValue {
                setting: kind,
                reason: format!("{rate} is not offered on this connection"),
            });
        }
        Setting::Headset(mygearpanel_core::HeadsetSetting::GamePreset(preset)) => {
            if let Some(spec) = capabilities.equalizer(mygearpanel_core::Equalizer::Game)
                && let mygearpanel_core::EqualizerPresets::Game(offered) = &spec.presets
                && !offered.contains(&preset)
            {
                return Err(Error::InvalidValue {
                    setting: kind,
                    reason: format!("{preset:?} is not offered by this headset"),
                });
            }
            return Ok(());
        }
        Setting::Headset(mygearpanel_core::HeadsetSetting::MicPreset(preset)) => {
            if let Some(spec) = capabilities.equalizer(mygearpanel_core::Equalizer::Mic)
                && let mygearpanel_core::EqualizerPresets::Mic(offered) = &spec.presets
                && !offered.contains(&preset)
            {
                return Err(Error::InvalidValue {
                    setting: kind,
                    reason: format!("{preset:?} is not offered by this headset"),
                });
            }
            return Ok(());
        }
        Setting::Headset(mygearpanel_core::HeadsetSetting::EqualizerBand {
            equalizer,
            gain,
            ..
        }) => {
            if let Some(spec) = capabilities.equalizer(equalizer)
                && gain.get().abs() > spec.max_gain
            {
                return Err(Error::InvalidValue {
                    setting: kind,
                    reason: format!("gain {} exceeds limit {}", gain.get(), spec.max_gain),
                });
            }
            return Ok(());
        }
        Setting::LiftOff(_)
        | Setting::Surface(_)
        | Setting::Switches(_)
        | Setting::ScrollGuard(_)
        | Setting::Sleep(_)
        | Setting::Headset(_) => return Ok(()),
        Setting::Lighting(lighting) => {
            let Some(caps) = capabilities.lighting else {
                return Err(Error::UnsupportedSetting(kind));
            };
            let allowed = match lighting {
                Lighting::Onboard => caps.onboard,
                Lighting::Static(_) => caps.static_color,
            };
            if allowed {
                return Ok(());
            }
            return Err(Error::InvalidValue {
                setting: kind,
                reason: format!("{lighting} is not supported by this device"),
            });
        }
        Setting::Brightness(_) => {
            if capabilities
                .lighting
                .is_some_and(|caps| caps.brightness.is_supported())
            {
                return Ok(());
            }
            return Err(Error::UnsupportedSetting(kind));
        }
        Setting::Debounce(level) => return check_debounce(level, capabilities.debounce_levels),
        Setting::StoredLight(light) => {
            let Some(stored) = capabilities.lighting.and_then(|caps| caps.stored) else {
                return Err(Error::UnsupportedSetting(kind));
            };
            return stored.check(light);
        }
    };
    let Some(range) = &capabilities.dpi else {
        return Err(Error::UnsupportedSetting(kind));
    };
    dpis.into_iter().try_for_each(|dpi| range.check(kind, dpi))
}

/// Checks that a device with `levels` debounce levels has `level`.
fn check_debounce(level: DebounceLevel, levels: Option<u8>) -> mygearpanel_core::Result<()> {
    let kind = SettingKind::Debounce;
    match levels {
        None => Err(Error::UnsupportedSetting(kind)),
        Some(levels) if level.get() > levels => Err(Error::InvalidValue {
            setting: kind,
            reason: format!("{level} is above the {levels} levels of the device"),
        }),
        Some(_) => Ok(()),
    }
}

/// Tells whether a device that is held on `held` has moved, because it was `found`
/// on another connection. On the cable and on Bluetooth it is a device of its own,
/// which is only there while the keyboard uses it, so it counts more than what its
/// receiver said last. The cable counts more than Bluetooth, whose end may be told late.
const fn moved(held: Connection, found: Connection) -> bool {
    matches!(
        (held, found),
        (
            Connection::Wireless,
            Connection::Wired | Connection::Bluetooth
        ) | (Connection::Bluetooth, Connection::Wired)
    )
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
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::fs;
    use std::mem;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, Mutex};

    use mygearpanel_core::{
        ComputerControl, DeviceKind, Direction, Dpi, DpiRange, DpiSegment, EffectOptions,
        FirmwarePart, GamePreset, HeadsetSetting, HeadsetSettingKind, InputEvent, KeyPair, Level,
        LiftOff, LightFrame, LightingCapabilities, OwnSettings, PartId, PollingRate, RgbColor,
        ScrollGuard, Shortcut, SpareBattery, StoredColor, StoredEffect, StoredEffects,
        StoredKeysSpec, StoredLight, StoredWork, SurfaceMode, TableOutcome,
    };

    use super::*;
    use crate::app::{Effect, Model, update};
    use crate::control::{ControlChange, WHEEL_GATHER, WheelAction};
    use crate::effects::{EdgeLight, EffectKind, LightEffect};
    use crate::indicators::{Indicator, Indicators};
    use crate::key_actions::{KeyAction, parse_action};
    use crate::macros::{MAX_RECORDING, MAX_STEPS, PressChange};
    use crate::preferences::Preferences;
    use crate::profiles::ProfileMsg;

    mod dpi_levels;
    mod firmware;
    mod key_colors;
    mod key_pairs;
    mod key_test;
    mod memory;
    mod mouse_actions;
    mod own_settings;
    mod stored_keys;

    const SIDE_BUTTONS: DeviceParts = DeviceParts {
        left_buttons: 2,
        right_buttons: 0,
        dpi_button: false,
    };
    const KEY_PRODUCT_ID: u16 = 0x40A9;
    const KEY: DeviceKey = DeviceKey::new(0x046D, KEY_PRODUCT_ID);
    /// Product ID of a second mouse.
    const OTHER_PRODUCT_ID: u16 = 0x4099;

    /// What a [`ScriptedDevice`] holds and records, shared with the test.
    #[derive(Default)]
    #[expect(
        clippy::struct_excessive_bools,
        reason = "independent answers, set by the tests"
    )]
    struct Script {
        /// The values the mouse has now.
        values: Vec<Setting>,
        /// Whether it keeps all its settings itself.
        keeps_all: bool,
        /// The settings it keeps itself, while the app saves the others.
        kept: Vec<SettingKind>,
        /// The settings of which it does not tell the value.
        untold: Vec<SettingKind>,
        /// Every setting passed to `apply`, sent or failed.
        apply_calls: Vec<Setting>,
        /// Settings applied successfully.
        applied: Vec<Setting>,
        /// Results of the next `poll_event` calls; `Ok(None)` after them.
        events: VecDeque<mygearpanel_core::Result<Option<DeviceEvent>>>,
        /// Errors of the next `apply` calls; success after them.
        apply_errors: VecDeque<Error>,
        /// How many settings it takes before every `apply` times out.
        apply_limit: Option<usize>,
        /// Runs during every `apply`, as if the UI sent something while
        /// the write is in flight.
        during_apply: Option<Box<dyn FnMut() + Send>>,
        /// For every `take_control` call, how many settings had been
        /// applied before it.
        take_control_calls: Vec<usize>,
        /// Errors of the next `take_control` calls; success after them.
        take_control_errors: VecDeque<Error>,
        /// Runs during every `take_control`.
        during_take_control: Option<Box<dyn FnMut() + Send>>,
        /// Whether it can go back to its own memory.
        has_memory: bool,
        /// How often `release_control` was called.
        release_calls: usize,
        /// Runs during every `release_control`.
        during_release: Option<Box<dyn FnMut() + Send>>,
        /// Errors of the next `release_control` calls; success after them.
        release_errors: VecDeque<Error>,
        /// Results of the next `own_settings` calls; none after them.
        own: VecDeque<mygearpanel_core::Result<OwnSettings>>,
        /// How often `own_settings` was called.
        own_calls: usize,
        /// Notes handed out by the next `take_notes` call.
        notes: Vec<String>,
        /// What `wait_handles` returns; none unless a test sets them.
        handles: Vec<WaitHandle>,
        /// The timeout of every `poll_event` call.
        poll_timeouts: Vec<Duration>,
        /// Whether `battery` fails.
        battery_fails: bool,
        /// Whether its driver tells versions of its firmware.
        tells_firmware: bool,
        /// Results of the next `firmware` calls; no version after them.
        firmware: VecDeque<mygearpanel_core::Result<Vec<FirmwareVersion>>>,
        /// For every `firmware` call, how many settings had been applied before it.
        firmware_calls: Vec<usize>,
        /// Runs during every `firmware`.
        during_firmware: Option<Box<dyn FnMut() + Send>>,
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
        /// Whether it is a mouse that is asleep, held through its receiver.
        waiting: bool,
    }

    impl ScriptedDevice {
        /// Returns a Superlight-like mouse with `values` and its script.
        fn boxed(connection: Connection, values: &[Setting]) -> (Box<dyn Device + Send>, Shared) {
            Self::boxed_with_id(KEY_PRODUCT_ID, connection, values)
        }

        /// Returns a Superlight-like mouse with another product ID. It has the settings of
        /// the first model, and any other that is among `values`.
        fn boxed_with_id(
            product_id: u16,
            connection: Connection,
            values: &[Setting],
        ) -> (Box<dyn Device + Send>, Shared) {
            let script = Arc::new(Mutex::new(Script {
                values: values.to_vec(),
                ..Script::default()
            }));
            let mut supported = vec![
                SettingKind::Dpi,
                SettingKind::DpiXy,
                SettingKind::PollingRate,
                SettingKind::LiftOff,
            ];
            for kind in values.iter().map(Setting::kind) {
                if !supported.contains(&kind) {
                    supported.push(kind);
                }
            }
            let device = Self {
                info: DeviceInfo {
                    vendor_id: 0x046D,
                    product_id,
                    name: "PRO X SUPERLIGHT 2".to_owned(),
                    kind: DeviceKind::Mouse,
                },
                connection,
                supported,
                script: Arc::clone(&script),
                waiting: false,
            };
            (Box::new(device), script)
        }

        /// Returns the same mouse as a waiting one: asleep at start, held
        /// through its receiver, with no features and no settings.
        fn waiting() -> (Box<dyn Device + Send>, Shared) {
            let script = Arc::new(Mutex::new(Script::default()));
            let device = Self {
                info: DeviceInfo {
                    vendor_id: 0x046D,
                    product_id: KEY_PRODUCT_ID,
                    name: "PRO X SUPERLIGHT 2".to_owned(),
                    kind: DeviceKind::Mouse,
                },
                connection: Connection::Wireless,
                supported: Vec::new(),
                script: Arc::clone(&script),
                waiting: true,
            };
            (Box::new(device), script)
        }
    }

    impl Device for ScriptedDevice {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn short_name(&self) -> Option<&'static str> {
            Some("Superlight 2")
        }

        fn parts(&self) -> DeviceParts {
            SIDE_BUTTONS
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &self.supported
        }

        fn keeps_settings(&self) -> bool {
            self.script.lock().unwrap().keeps_all
        }

        fn keeps_setting(&self, kind: SettingKind) -> bool {
            self.script.lock().unwrap().kept.contains(&kind)
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            let mut script = self.script.lock().unwrap();
            script.apply_calls.push(setting);
            if let Some(during_apply) = script.during_apply.as_mut() {
                during_apply();
            }
            if let Some(error) = script.apply_errors.pop_front() {
                return Err(error);
            }
            if script.apply_limit == Some(script.applied.len()) {
                return Err(Error::Timeout);
            }
            script.applied.push(setting);
            script.values.retain(|value| value.kind() != setting.kind());
            script.values.push(setting);
            Ok(())
        }

        fn connection(&self) -> Connection {
            self.connection
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            if self.waiting {
                return Ok(Capabilities {
                    dpi: None,
                    polling_rates: Vec::new(),
                    battery: false,
                    oled: None,
                    lighting: None,
                    key_pairs: None,
                    stored_keys: None,
                    debounce_levels: None,
                    level_steps: Vec::new(),
                    equalizers: Vec::new(),
                });
            }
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
                    Connection::Wired | Connection::Bluetooth => vec![PollingRate::Hz1000],
                },
                battery: true,
                oled: None,
                lighting: None,
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            })
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            let script = self.script.lock().unwrap();
            if script.untold.contains(&kind) {
                return Ok(None);
            }
            script
                .values
                .iter()
                .find(|value| value.kind() == kind)
                .copied()
                .map(Some)
                .ok_or(Error::UnsupportedSetting(kind))
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            if self.script.lock().unwrap().battery_fails {
                return Err(Error::Timeout);
            }
            Ok(Some(Battery::new(80, false)?))
        }

        fn tells_firmware(&self) -> bool {
            self.script.lock().unwrap().tells_firmware
        }

        fn firmware(&mut self) -> mygearpanel_core::Result<Vec<FirmwareVersion>> {
            let mut script = self.script.lock().unwrap();
            let applied = script.applied.len();
            script.firmware_calls.push(applied);
            if let Some(during_firmware) = script.during_firmware.as_mut() {
                during_firmware();
            }
            script.firmware.pop_front().unwrap_or(Ok(Vec::new()))
        }

        fn own_settings(&mut self) -> mygearpanel_core::Result<OwnSettings> {
            let mut script = self.script.lock().unwrap();
            script.own_calls += 1;
            script.own.pop_front().unwrap_or(Ok(OwnSettings::default()))
        }

        fn take_control(&mut self) -> mygearpanel_core::Result<()> {
            let mut script = self.script.lock().unwrap();
            let applied = script.applied.len();
            script.take_control_calls.push(applied);
            if let Some(during_take_control) = script.during_take_control.as_mut() {
                during_take_control();
            }
            script.take_control_errors.pop_front().map_or(Ok(()), Err)
        }

        fn can_release_control(&self) -> bool {
            self.script.lock().unwrap().has_memory
        }

        fn release_control(&mut self) -> mygearpanel_core::Result<()> {
            let mut script = self.script.lock().unwrap();
            script.release_calls += 1;
            if let Some(during_release) = script.during_release.as_mut() {
                during_release();
            }
            script.release_errors.pop_front().map_or(Ok(()), Err)
        }

        fn is_waiting(&self) -> bool {
            self.waiting
        }

        fn take_notes(&mut self) -> Vec<String> {
            std::mem::take(&mut self.script.lock().unwrap().notes)
        }

        fn poll_event(
            &mut self,
            timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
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

    /// The handle the fake SteelSeries GG watch returns.
    const STEELSERIES_GG_HANDLE: WaitHandle = WaitHandle(102);

    /// The handle the fake arrival watch returns.
    const ARRIVAL_HANDLE: WaitHandle = WaitHandle(101);

    /// Device key of the fake OLED keyboard used in tests.
    const OLED_KEY: DeviceKey = DeviceKey::new(0x1038, 0x1610);

    #[derive(Default)]
    struct OledState {
        frames: Vec<Vec<u8>>,
        clears: usize,
        disconnected: bool,
        protocol_error: bool,
    }

    #[derive(Clone, Default)]
    struct OledProbe(Arc<Mutex<OledState>>);

    impl OledProbe {
        fn frames(&self) -> Vec<Vec<u8>> {
            self.0.lock().unwrap().frames.clone()
        }

        fn clears(&self) -> usize {
            self.0.lock().unwrap().clears
        }

        fn disconnect(&self) {
            self.0.lock().unwrap().disconnected = true;
        }

        fn fail_protocol(&self) {
            self.0.lock().unwrap().protocol_error = true;
        }
    }

    struct FakeOledKeyboard {
        info: DeviceInfo,
        layout: Option<&'static KeyboardLayout>,
        state: Arc<Mutex<OledState>>,
    }

    /// Returns the values of the computer at `minute` past nine in the evening.
    fn clock_at(minute: u8) -> WorkerTelemetrySample {
        WorkerTelemetrySample {
            clock: Some((21, minute, 0)),
            ..WorkerTelemetrySample::default()
        }
    }

    impl FakeOledKeyboard {
        fn boxed() -> (Box<dyn Device + Send>, OledProbe) {
            Self::with_layout(Some(&mygearpanel_devices::APEX_PRO_LAYOUT))
        }

        fn with_layout(
            layout: Option<&'static KeyboardLayout>,
        ) -> (Box<dyn Device + Send>, OledProbe) {
            let state = Arc::new(Mutex::new(OledState::default()));
            let device = Self {
                info: DeviceInfo {
                    vendor_id: 0x1038,
                    product_id: 0x1610,
                    name: "Apex Pro".to_owned(),
                    kind: DeviceKind::Keyboard,
                },
                layout,
                state: Arc::clone(&state),
            };
            (Box::new(device), OledProbe(state))
        }
    }

    impl Device for FakeOledKeyboard {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[]
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            Err(Error::UnsupportedSetting(setting.kind()))
        }

        fn connection(&self) -> Connection {
            Connection::Wired
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Ok(Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: false,
                oled: Some(mygearpanel_core::OledSpec {
                    width: 128,
                    height: 40,
                }),
                lighting: None,
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            })
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            Err(Error::UnsupportedSetting(kind))
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            Ok(None)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }

        fn keyboard_layout(&self) -> Option<&'static KeyboardLayout> {
            self.layout
        }

        fn write_oled(&mut self, pixels: &[u8]) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            if state.disconnected {
                return Err(Error::Disconnected);
            }
            if state.protocol_error {
                return Err(Error::Protocol {
                    message: "simulated protocol error".to_owned(),
                });
            }
            state.frames.push(pixels.to_vec());
            Ok(())
        }

        fn clear_oled(&mut self) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            if state.disconnected {
                return Err(Error::Disconnected);
            }
            state.clears += 1;
            Ok(())
        }
    }

    /// Discovery results and the G HUB state, set by the test.
    #[derive(Default)]
    #[expect(
        clippy::struct_excessive_bools,
        reason = "independent answers, set by the tests"
    )]
    struct FakeEnvironment {
        /// One list per `discover` call; empty after them.
        found: Found,
        /// Whether G HUB runs; `watch_vendor_apps` then returns [`G_HUB_HANDLE`].
        g_hub: Arc<AtomicBool>,
        /// Whether SteelSeries GG runs; `watch_vendor_apps` then returns
        /// [`STEELSERIES_GG_HANDLE`].
        steelseries_gg: Arc<AtomicBool>,
        /// Whether the fake Turtle Beach Swarm II runs.
        swarm: Arc<AtomicBool>,
        /// Whether the fake Corsair iCUE runs.
        icue: Arc<AtomicBool>,
        /// Whether nothing can wait for iCUE to exit.
        icue_protected: Arc<AtomicBool>,
        /// How often G HUB was looked for.
        g_hub_checks: Arc<AtomicUsize>,
        /// Handles that are signalled: a `wait` on one of them returns its
        /// index.
        signalled: Arc<Mutex<Vec<WaitHandle>>>,
        /// The handle `arrival_handle` returns; like the real one it resets
        /// itself once a `wait` has seen it.
        arrival: Option<WaitHandle>,
        scans: Arc<AtomicUsize>,
        /// Product IDs of the devices handed out ("connected"), in order.
        connects: Arc<Mutex<Vec<u16>>>,
        /// Timeout notes every `discover` call gives.
        timeouts: Vec<String>,
        /// The lines every `discover` call gives for unsupported devices.
        unsupported: Vec<String>,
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
        /// Runs during the next `discover`, as if the UI did something
        /// during a slow scan.
        during_discover: Option<Box<dyn FnOnce()>>,
        /// Fake telemetry sample returned to the worker.
        telemetry: Arc<Mutex<WorkerTelemetrySample>>,
        /// Number of `sample_telemetry` calls made.
        telemetry_calls: Arc<AtomicUsize>,
        /// Number of `release_telemetry` calls made.
        telemetry_released: Arc<AtomicUsize>,
        /// Everything sent to Windows.
        outputs: Vec<Output>,
        /// Whether Windows takes nothing.
        refuses_output: bool,
        /// How many of the outputs sent at once Windows takes, if not all.
        takes_only: Option<usize>,
        /// Whether another program has the keyboard focus.
        is_behind: bool,
        /// Whether Caps Lock is on.
        caps_lock: bool,
        has_swapped_buttons: bool,
        /// How often that was asked.
        caps_lock_reads: Cell<usize>,
        /// Whether Windows shows no animations.
        stands_still: bool,
        /// How loud the computer plays.
        levels: Levels,
        /// Whether that is listened to now, and how often it was tried.
        is_listening: bool,
        listening_starts: usize,
        /// Whether that cannot start.
        is_deaf: bool,
        /// Whether the next change of the levels wakes the worker.
        is_sound_awaited: bool,
        /// How long every turn takes.
        turn_time: Duration,
        /// How much longer it is busy because of what its devices were asked for.
        busy: Arc<Mutex<Duration>>,
        /// The time in seconds since 1970.
        unix: u64,
        /// For how many of them the computer slept.
        slept: u64,
        /// How long nobody has used the computer.
        idle: Option<Duration>,
        /// Fake currently playing media track.
        media_track: Option<OledNowPlaying>,
        /// Whether the media watcher is running, and how often it started.
        watching_media: bool,
        media_starts: usize,
    }

    impl Environment for FakeEnvironment {
        fn discover(
            &mut self,
            skip: &dyn Fn(u16, u16, Option<Connection>) -> bool,
            note: &mut dyn FnMut(String),
            unsupported: &mut dyn FnMut(String),
        ) -> Vec<Box<dyn Device + Send>> {
            self.scans.fetch_add(1, Ordering::SeqCst);
            if let Some(during_discover) = self.during_discover.take() {
                during_discover();
            }
            if let Some(path) = &self.watch {
                let saved = SettingsStore::load(path)
                    .content
                    .get(KEY, SettingKind::Dpi, None);
                self.seen_on_disk.lock().unwrap().push(saved);
            }
            for timeout in &self.timeouts {
                note(timeout.clone());
            }
            for line in &self.unsupported {
                unsupported(line.clone());
            }
            let found = self.found.lock().unwrap().pop_front().unwrap_or_default();
            // Like the real discovery: a skipped device is never connected.
            found
                .into_iter()
                .filter(|device| {
                    let info = device.info();
                    // Only the driver of this keyboard tells the connection.
                    let connection = (info.vendor_id == 0x0C45).then(|| device.connection());
                    !skip(info.vendor_id, info.product_id, connection)
                })
                .inspect(|device| self.connects.lock().unwrap().push(device.info().product_id))
                .collect()
        }

        fn watch_vendor_apps(&mut self) -> Vec<(VendorApp, Option<WaitHandle>)> {
            self.g_hub_checks.fetch_add(1, Ordering::SeqCst);
            let mut watches = Vec::new();
            if self.g_hub.load(Ordering::SeqCst) {
                watches.push((VendorApp::LogitechGHub, Some(G_HUB_HANDLE)));
            }
            if self.steelseries_gg.load(Ordering::SeqCst) {
                watches.push((VendorApp::SteelSeriesGg, Some(STEELSERIES_GG_HANDLE)));
            }
            if self.swarm.load(Ordering::SeqCst) {
                watches.push((VendorApp::TurtleBeachSwarm, Some(SWARM_HANDLE)));
            }
            if self.icue.load(Ordering::SeqCst) {
                let is_protected = self.icue_protected.load(Ordering::SeqCst);
                watches.push((
                    VendorApp::CorsairIcue,
                    (!is_protected).then_some(ICUE_HANDLE),
                ));
            }
            watches
        }

        fn arrival_handle(&mut self) -> Option<WaitHandle> {
            self.arrival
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
            let mut signalled = self.signalled.lock().unwrap();
            let outcome = handles
                .iter()
                .position(|handle| signalled.contains(handle))
                .map_or(WaitOutcome::Timeout, WaitOutcome::Handle);
            if let WaitOutcome::Handle(index) = outcome
                && Some(handles[index]) == self.arrival
            {
                signalled.retain(|handle| *handle != handles[index]);
            }
            outcome
        }

        fn send_output(&mut self, outputs: &[Output]) -> usize {
            let all = if self.refuses_output {
                0
            } else {
                outputs.len()
            };
            let taken = self.takes_only.map_or(all, |most| all.min(most));
            self.outputs.extend_from_slice(&outputs[..taken]);
            taken
        }

        fn is_app_in_front(&self) -> bool {
            !self.is_behind
        }

        fn is_caps_lock_on(&self) -> bool {
            self.caps_lock_reads.update(|reads| reads + 1);
            self.caps_lock
        }

        fn main_button(&self) -> PointerButton {
            if self.has_swapped_buttons {
                PointerButton::Right
            } else {
                PointerButton::Left
            }
        }

        fn shows_animations(&self) -> bool {
            !self.stands_still
        }

        fn start_listening(&mut self) -> bool {
            self.listening_starts += 1;
            self.is_listening = !self.is_deaf;
            self.is_listening
        }

        fn stop_listening(&mut self) {
            assert!(self.is_listening, "it is not listened to");
            self.is_listening = false;
        }

        fn sound_levels(&mut self, is_awaited: bool) -> Levels {
            assert!(self.is_listening, "it is not listened to");
            self.is_sound_awaited = is_awaited;
            self.levels
        }

        fn time_since(&self, _start: Instant) -> Duration {
            self.turn_time + *self.busy.lock().unwrap()
        }

        fn unix_time(&self) -> u64 {
            self.unix
        }

        fn awake_time(&self) -> Option<Duration> {
            Some(Duration::from_secs(self.unix - self.slept))
        }

        fn idle_time(&self) -> Option<Duration> {
            self.idle
        }

        /// The clock on the wall is two hours ahead.
        fn local_time(&self, unix: u64) -> u64 {
            unix + 7200
        }

        fn sample_telemetry(&mut self, _request: WorkerTelemetryRequest) -> WorkerTelemetrySample {
            self.telemetry_calls.fetch_add(1, Ordering::SeqCst);
            *self.telemetry.lock().unwrap()
        }

        fn release_telemetry(&mut self) {
            self.telemetry_released.fetch_add(1, Ordering::SeqCst);
        }

        fn start_watching_media(&mut self) -> bool {
            self.media_starts += 1;
            self.watching_media = true;
            true
        }

        fn stop_watching_media(&mut self) {
            assert!(self.watching_media, "media is not being watched");
            self.watching_media = false;
        }

        fn now_playing(&mut self) -> Option<OledNowPlaying> {
            assert!(self.watching_media, "media is not being watched");
            self.media_track.clone()
        }
    }

    /// A fresh folder under the system temp folder; removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("mygearpanel-devices-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("settings.ini")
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
        steelseries_gg: Arc<AtomicBool>,
        swarm: Arc<AtomicBool>,
        g_hub_checks: Arc<AtomicUsize>,
        signalled: Arc<Mutex<Vec<WaitHandle>>>,
        scans: Arc<AtomicUsize>,
        connects: Arc<Mutex<Vec<u16>>>,
        messages: Arc<Mutex<Vec<Msg>>>,
        /// What `send` answers: `false` means the UI is gone.
        accept: Arc<AtomicBool>,
        telemetry: Arc<Mutex<WorkerTelemetrySample>>,
        telemetry_calls: Arc<AtomicUsize>,
        telemetry_released: Arc<AtomicUsize>,
        commands: Sender<Command>,
        receiver: Receiver<Command>,
        path: PathBuf,
        start: Instant,
    }

    impl Harness {
        /// Creates a worker that saves to `path` and starts with `store`.
        fn new(path: &Path, store: SettingsStore) -> Self {
            let environment = FakeEnvironment {
                arrival: Some(ARRIVAL_HANDLE),
                ..FakeEnvironment::default()
            };
            let found = Arc::clone(&environment.found);
            let g_hub = Arc::clone(&environment.g_hub);
            let steelseries_gg = Arc::clone(&environment.steelseries_gg);
            let swarm = Arc::clone(&environment.swarm);
            let g_hub_checks = Arc::clone(&environment.g_hub_checks);
            let signalled = Arc::clone(&environment.signalled);
            let scans = Arc::clone(&environment.scans);
            let connects = Arc::clone(&environment.connects);
            let telemetry = Arc::clone(&environment.telemetry);
            let telemetry_calls = Arc::clone(&environment.telemetry_calls);
            let telemetry_released = Arc::clone(&environment.telemetry_released);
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
            let _ = store.save(&mut DataFile::new(path));
            let mut worker = Worker::new(environment, send, store, Some(DataFile::new(path)));
            // A test about the control asks for it, and the others are not about it.
            let memory = || ControlConfig {
                source: Source::Device,
                ..ControlConfig::default()
            };
            let keyboards = [KEPT_KEY, OTHER_KEPT_KEY].map(|key| (key, memory()));
            worker.set_control_configs(keyboards.into(), false);
            Self {
                worker,
                found,
                g_hub,
                steelseries_gg,
                swarm,
                g_hub_checks,
                signalled,
                scans,
                connects,
                messages,
                accept,
                telemetry,
                telemetry_calls,
                telemetry_released,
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

        /// Tells the worker a device arrived at `offset` after the start: the
        /// turn that sees it wakes, the next one rescans.
        fn device_arrives_at(&mut self, offset: Duration) {
            self.signal_arrival();
            self.turn_at(offset);
            self.turn_at(offset);
        }

        /// Signals the arrival handle without running a turn.
        fn signal_arrival(&self) {
            self.signalled.lock().unwrap().push(ARRIVAL_HANDLE);
        }

        /// Makes the running G HUB exit: its watch handle is signalled.
        fn g_hub_exits(&self) {
            self.g_hub.store(false, Ordering::SeqCst);
            *self.signalled.lock().unwrap() = vec![G_HUB_HANDLE];
        }

        /// Makes the running SteelSeries GG exit: its watch handle is signalled.
        fn steelseries_gg_exits(&self) {
            self.steelseries_gg.store(false, Ordering::SeqCst);
            *self.signalled.lock().unwrap() = vec![STEELSERIES_GG_HANDLE];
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
            SettingsStore::load(&self.path)
                .content
                .get(KEY, kind, connection)
        }

        fn take_messages(&self) -> Vec<Msg> {
            mem::take(&mut *self.messages.lock().unwrap())
        }

        fn last_view(&self) -> Option<DeviceView> {
            self.last_views().into_iter().next()
        }

        fn last_views(&self) -> Vec<DeviceView> {
            self.messages
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find_map(|msg| match msg {
                    Msg::DevicesChanged(views) => Some(views.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        }

        fn last_view_for(&self, key: DeviceKey) -> Option<DeviceView> {
            self.messages
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find_map(|msg| match msg {
                    Msg::DevicesChanged(views) => views.iter().find(|v| v.key == key).cloned(),
                    _ => None,
                })
        }

        fn set_telemetry(&self, sample: WorkerTelemetrySample) {
            *self.telemetry.lock().unwrap() = sample;
        }

        fn telemetry_calls(&self) -> usize {
            self.telemetry_calls.load(Ordering::SeqCst)
        }

        fn telemetry_released(&self) -> usize {
            self.telemetry_released.load(Ordering::SeqCst)
        }
    }

    fn dpi(value: u32) -> Dpi {
        Dpi::new(value).unwrap()
    }

    /// The values a mouse has before MyGearPanel touches it.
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
            Connection::Wired | Connection::Bluetooth => PollingRate::Hz1000,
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
    fn undo_is_remembered_for_the_next_connect() {
        let dir = TempDir::new("undo");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let mut model = Model::default();
        // Lets the worker do what the page asks for, and the page hear of it.
        let mut ask = |harness: &mut Harness, ms, msg| {
            for told in harness.take_messages() {
                update(&mut model, told);
            }
            let Effect::ApplySetting(KEY, setting) = update(&mut model, msg) else {
                panic!("nothing is asked for");
            };
            harness.apply(setting);
            harness.turn_at(Duration::from_millis(ms));
        };

        let low = Setting::LiftOff(LiftOff::Low);
        ask(&mut harness, 10, Msg::ApplySetting(KEY, low));
        ask(&mut harness, 20, Msg::UndoSetting(KEY));
        let events = [DeviceEvent::Disconnected, DeviceEvent::Connected];
        for (event, ms) in events.into_iter().zip([30, 40]) {
            let mut script = script.lock().unwrap();
            script.applied.clear();
            script.events.extend([Ok(Some(event))]);
            drop(script);
            harness.turn_at(Duration::from_millis(ms));
        }

        let high = Setting::LiftOff(LiftOff::High);
        assert!(applied(&script).contains(&high));
        assert!(!applied(&script).contains(&low));
        assert_eq!(harness.saved(SettingKind::LiftOff, None), Some(high));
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
        assert_eq!(script.lock().unwrap().take_control_calls, [0, 0]);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wireless)
        );
    }

    /// Starts with a mouse that keeps its lift-off distance itself, which is low, while
    /// a high one is saved in the app.
    fn started_mixed_mouse(dir: &TempDir) -> (Harness, Shared) {
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        script.lock().unwrap().kept = vec![SettingKind::LiftOff];
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        (harness, script)
    }

    fn lift_off_in(harness: &Harness) -> Option<Setting> {
        let settings = harness.last_view()?.settings;
        settings
            .into_iter()
            .find(|setting| setting.kind() == SettingKind::LiftOff)
    }

    /// Lets the mouse report `event` in a turn at `ms` after the start.
    fn mouse_reports(harness: &mut Harness, script: &Shared, event: DeviceEvent, ms: u64) {
        script.lock().unwrap().events.push_back(Ok(Some(event)));
        harness.turn_at(Duration::from_millis(ms));
    }

    fn lift_offs_sent(script: &Shared) -> Vec<Setting> {
        let calls = script.lock().unwrap().apply_calls.clone();
        calls
            .into_iter()
            .filter(|setting| setting.kind() == SettingKind::LiftOff)
            .collect()
    }

    #[test]
    fn mixed_device_reads_a_kept_setting_on_connect_and_never_sends_it() {
        let dir = TempDir::new("mixed-connect");

        let (mut harness, script) = started_mixed_mouse(&dir);

        assert_eq!(lift_offs_sent(&script), []);
        assert!(applied(&script).contains(&Setting::PollingRate(PollingRate::Hz8000)));
        assert_eq!(lift_off_in(&harness), Some(Setting::LiftOff(LiftOff::Low)));
        assert_eq!(
            harness.saved(SettingKind::LiftOff, None),
            Some(Setting::LiftOff(LiftOff::High))
        );
    }

    #[test]
    fn mixed_device_sends_a_kept_setting_when_the_user_changes_it_and_saves_nothing() {
        let dir = TempDir::new("mixed-change");
        let (mut harness, script) = started_mixed_mouse(&dir);
        let medium = Setting::LiftOff(LiftOff::Medium);

        harness.apply(medium);
        harness.turn_at(Duration::from_millis(10));

        assert_eq!(lift_offs_sent(&script), [medium]);
        assert_eq!(lift_off_in(&harness), Some(medium));
        assert_eq!(
            harness.saved(SettingKind::LiftOff, None),
            Some(Setting::LiftOff(LiftOff::High))
        );
    }

    #[test]
    fn mixed_device_saves_the_settings_that_it_does_not_keep() {
        let dir = TempDir::new("mixed-saved");
        let (mut harness, _script) = started_mixed_mouse(&dir);
        let rate = Setting::PollingRate(PollingRate::Hz1000);

        harness.apply(rate);
        harness.turn_at(Duration::from_millis(10));

        assert_eq!(
            harness.saved(SettingKind::PollingRate, Some(Connection::Wireless)),
            Some(rate)
        );
    }

    #[test]
    fn mixed_device_shows_what_another_program_changed_after_a_reconnect() {
        let dir = TempDir::new("mixed-other-program");
        let (mut harness, script) = started_mixed_mouse(&dir);
        let medium = Setting::LiftOff(LiftOff::Medium);

        mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 10);
        script.lock().unwrap().values = vec![medium];
        mouse_reports(&mut harness, &script, DeviceEvent::Connected, 20);

        assert_eq!(lift_off_in(&harness), Some(medium));
        assert_eq!(lift_offs_sent(&script), []);
    }

    #[test]
    fn view_of_a_device_has_the_short_name_of_its_driver() {
        let dir = TempDir::new("short-name");
        let (mut harness, script) = started_mixed_mouse(&dir);
        let short_name = |harness: &Harness| harness.last_view().unwrap().short_name;
        assert_eq!(short_name(&harness), Some("Superlight 2"));

        mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 10);

        assert_eq!(harness.last_view().unwrap().connection, None);
        assert_eq!(short_name(&harness), Some("Superlight 2"));
    }

    #[test]
    fn view_of_a_device_has_the_parts_of_its_driver_also_while_it_is_away() {
        let dir = TempDir::new("parts");
        let (mut harness, script) = started_mixed_mouse(&dir);
        let parts = |harness: &Harness| harness.last_view().unwrap().parts;
        assert_eq!(parts(&harness), SIDE_BUTTONS);

        mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 10);

        assert_eq!(harness.last_view().unwrap().connection, None);
        assert_eq!(parts(&harness), SIDE_BUTTONS);
    }

    #[test]
    fn mixed_device_that_missed_a_kept_change_does_not_get_it_later() {
        let dir = TempDir::new("mixed-missed");
        let (mut harness, script) = started_mixed_mouse(&dir);
        mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 10);
        harness.take_messages();

        harness.apply(Setting::LiftOff(LiftOff::Medium));
        harness.turn_at(Duration::from_millis(20));

        let failed = failures(&harness.take_messages());
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert_eq!(failed[0].setting, Some(SettingKind::LiftOff));
        // The handle was dropped, so the mouse is found anew.
        let (device, found) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        found.lock().unwrap().kept = vec![SettingKind::LiftOff];
        harness.will_find(vec![device]);
        harness.device_arrives_at(Duration::from_millis(30));
        assert_eq!(lift_offs_sent(&script), []);
        assert_eq!(lift_offs_sent(&found), []);
        assert_eq!(lift_off_in(&harness), Some(Setting::LiftOff(LiftOff::Low)));
    }

    #[test]
    fn mixed_device_whose_kept_setting_cannot_be_read_tells_so_and_shows_the_last_one() {
        let dir = TempDir::new("mixed-unread");
        let (mut harness, script) = started_mixed_mouse(&dir);
        mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 10);
        harness.take_messages();
        // The scripted mouse refuses to read a value that it does not have.
        script.lock().unwrap().values.clear();

        mouse_reports(&mut harness, &script, DeviceEvent::Connected, 20);

        assert_eq!(lift_off_in(&harness), Some(Setting::LiftOff(LiftOff::Low)));
        let failed = failures(&harness.take_messages());
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert_eq!(failed[0].action, FailedAction::Read);
        assert_eq!(failed[0].setting, Some(SettingKind::LiftOff));
    }

    #[test]
    fn mixed_device_that_tells_a_kept_setting_no_more_shows_no_old_value() {
        let dir = TempDir::new("mixed-untold");
        let (mut harness, script) = started_mixed_mouse(&dir);
        mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 10);
        script.lock().unwrap().untold = vec![SettingKind::LiftOff];

        mouse_reports(&mut harness, &script, DeviceEvent::Connected, 20);

        assert_eq!(lift_off_in(&harness), None);
    }

    /// Returns a mouse with a surface mode, which it keeps itself, and a filter for
    /// scroll steps, which it cannot tell.
    fn mouse_with_modes() -> (Box<dyn Device + Send>, Shared) {
        let mut values = factory_values();
        values.push(Setting::Surface(SurfaceMode::Auto));
        values.push(Setting::ScrollGuard(ScrollGuard::OFF));
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &values);
        {
            let mut script = script.lock().unwrap();
            script.kept = vec![SettingKind::Surface];
            script.untold = vec![SettingKind::ScrollGuard];
        }
        (device, script)
    }

    fn sent_of_kind(script: &Shared, kind: SettingKind) -> Vec<Setting> {
        let mut calls = script.lock().unwrap().apply_calls.clone();
        calls.retain(|setting| setting.kind() == kind);
        calls
    }

    #[test]
    fn saved_scroll_guard_is_sent_after_every_connect() {
        let dir = TempDir::new("scroll-guard");
        let guard = Setting::ScrollGuard(ScrollGuard::after_ms(300).unwrap());
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = mouse_with_modes();
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        assert_eq!(sent_of_kind(&script, SettingKind::ScrollGuard), []);

        harness.apply(guard);
        harness.turn_at(Duration::from_millis(10));
        mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 20);
        mouse_reports(&mut harness, &script, DeviceEvent::Connected, 30);

        assert_eq!(
            sent_of_kind(&script, SettingKind::ScrollGuard),
            [guard, guard]
        );
        assert_eq!(harness.saved(SettingKind::ScrollGuard, None), Some(guard));
        assert!(harness.last_view().unwrap().settings.contains(&guard));
    }

    #[test]
    fn surface_is_never_sent_on_connect() {
        let dir = TempDir::new("surface");
        let mut store = saved_store();
        store.set(KEY, Setting::Surface(SurfaceMode::Gaming), None);
        let mut harness = Harness::new(&dir.file(), store);
        let (device, script) = mouse_with_modes();
        harness.will_find(vec![device]);

        harness.worker.start(harness.start);
        mouse_reports(&mut harness, &script, DeviceEvent::Disconnected, 10);
        mouse_reports(&mut harness, &script, DeviceEvent::Connected, 20);

        assert_eq!(sent_of_kind(&script, SettingKind::Surface), []);
        let shown = harness.last_view().unwrap().settings;
        assert!(shown.contains(&Setting::Surface(SurfaceMode::Auto)));
    }

    #[test]
    fn mixed_device_is_not_treated_as_one_that_keeps_everything() {
        let dir = TempDir::new("mixed-not-all");

        let (harness, script) = started_mixed_mouse(&dir);

        let view = harness.last_view().unwrap();
        assert!(!view.keeps_settings);
        assert!(view.battery.is_some());
        assert_eq!(script.lock().unwrap().take_control_calls, [0]);
    }

    #[test]
    fn battery_that_becomes_unknown_shows_no_old_level() {
        let dir = TempDir::new("battery-unknown");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        assert!(harness.last_view().unwrap().battery.is_some());
        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::BatteryUnknown)));

        harness.turn_at(Duration::from_millis(10));

        assert_eq!(harness.last_view().unwrap().battery, None);
    }

    #[test]
    fn refused_control_of_a_mouse_is_over_once_it_is_taken() {
        let dir = TempDir::new("mouse-control-over");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        let refused = Error::Protocol {
            message: "refused".to_owned(),
        };
        script
            .lock()
            .unwrap()
            .take_control_errors
            .push_back(refused);
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let failed = failures(&harness.take_messages());
        assert_eq!(failed.len(), 1, "{failed:?}");

        for event in [DeviceEvent::Disconnected, DeviceEvent::Connected] {
            script.lock().unwrap().events.push_back(Ok(Some(event)));
            harness.turn_at(Duration::from_millis(10));
        }

        assert_eq!(ended(&harness.take_messages()), failed);
    }

    #[test]
    fn found_device_takes_control_before_any_value_is_sent() {
        for (name, error, is_sent) in [
            ("ok", None, true),
            (
                "refused",
                Some(Error::Protocol {
                    message: "refused".to_owned(),
                }),
                true,
            ),
            ("gone", Some(Error::Disconnected), false),
        ] {
            let dir = TempDir::new(&format!("found-control-{name}"));
            let mut harness = Harness::new(&dir.file(), saved_store());
            let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
            script.lock().unwrap().take_control_errors.extend(error);
            harness.will_find(vec![device]);

            harness.worker.start(harness.start);

            let script = script.lock().unwrap();
            assert_eq!(script.take_control_calls, [0], "{name}");
            assert_eq!(!script.apply_calls.is_empty(), is_sent, "{name}");
        }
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
    fn logs_backups_and_macros_have_folders_of_their_own_beside_the_preferences() {
        let preferences = Preferences::default_path();
        let folder = preferences.as_deref().and_then(Path::parent);

        let log = log_path();
        let backups = backup_folder();

        assert_eq!(
            log,
            folder.map(|it| it.join("logs").join("mygearpanel.log"))
        );
        assert_eq!(backups, folder.map(|it| it.join("backups")));
        assert_eq!(macro_folder(), folder.map(|it| it.join("macros")));
    }

    #[test]
    fn log_records_events_take_control_and_restores() {
        let dir = TempDir::new("log");
        let log = dir.0.join("worker.log");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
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
            "MyGearPanel device worker started",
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

    /// Runs a worker that logs to `log` with `limit` and gets 20 notes,
    /// `received 10 01 41 11 62 a9 00` to `... a9 13`, in one turn.
    fn log_twenty_notes(dir: &TempDir, log: &Path, limit: u64) {
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.log_to(log, limit).unwrap();
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script
            .lock()
            .unwrap()
            .notes
            .extend((0..20).map(|index| format!("10 01 41 11 62 a9 {index:02x}")));

        harness.turn_at(Duration::from_millis(10));
    }

    #[test]
    fn log_rotates_past_its_limit() {
        let dir = TempDir::new("log-rotates");
        let log = dir.0.join("worker.log");

        log_twenty_notes(&dir, &log, 200);

        let old = dir.0.join("worker.old.log");
        assert!(old.exists());
        let length = fs::metadata(&log).unwrap().len();
        assert!(length < 200 + 100, "the log has {length} bytes");
        let text = fs::read_to_string(&log).unwrap() + &fs::read_to_string(&old).unwrap();
        assert!(text.contains("received 10 01 41 11 62 a9 13"), "{text}");
    }

    #[test]
    fn log_rotation_replaces_old_file() {
        let dir = TempDir::new("log-replaces");
        let log = dir.0.join("worker.log");
        let old = dir.0.join("worker.old.log");
        fs::write(&old, "stale").unwrap();

        // 20 lines of about 60 bytes rotate several times.
        log_twenty_notes(&dir, &log, 200);

        assert!(!fs::read_to_string(&old).unwrap().contains("stale"));
    }

    #[test]
    fn log_over_limit_at_start_rotates_first() {
        let dir = TempDir::new("log-over");
        let log = dir.0.join("worker.log");
        fs::write(&log, "x".repeat(300)).unwrap();
        let mut harness = Harness::new(&dir.file(), saved_store());

        harness.worker.log_to(&log, 200).unwrap();

        assert_eq!(
            fs::read_to_string(dir.0.join("worker.old.log")).unwrap(),
            "x".repeat(300)
        );
        let text = fs::read_to_string(&log).unwrap();
        assert!(
            text.starts_with("--- MyGearPanel device worker started"),
            "{text}"
        );
    }

    #[test]
    fn utc_text_writes_date_and_time() {
        assert_eq!(utc_text(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(utc_text(1_000_000_000), "2001-09-09 01:46:40 UTC");
        // Leap days, also in a year divisible by 400.
        assert_eq!(utc_text(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(utc_text(1_709_164_800), "2024-02-29 00:00:00 UTC");
        assert_eq!(utc_text(1_709_251_199), "2024-02-29 23:59:59 UTC");
        assert_eq!(utc_text(1_735_689_599), "2024-12-31 23:59:59 UTC");
    }

    #[test]
    fn log_creates_its_folder() {
        let dir = TempDir::new("log-folder");
        let log = dir.0.join("sub").join("worker.log");
        let mut harness = Harness::new(&dir.file(), saved_store());

        harness.worker.log_to(&log, LOG_LIMIT).unwrap();

        assert!(log.exists());
    }

    #[test]
    fn log_keeps_logging_when_the_old_file_cannot_be_replaced() {
        let dir = TempDir::new("log-blocked");
        let log = dir.0.join("worker.log");
        // A folder in the old file's place makes every rename fail.
        fs::create_dir(dir.0.join("worker.old.log")).unwrap();

        let mut event_log = EventLog::open(&log, 100).unwrap();

        // The start line and each note have more than 50 bytes: the
        // second note rotates, the third is written after it.
        for note in ["first", "second", "third"] {
            event_log.note(|| format!("{note:<40}"));
        }

        let text = fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(
            lines[0].ends_with("second") && lines[1].ends_with("third"),
            "{text}"
        );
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

        harness.device_arrives_at(Duration::from_secs(1));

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

        harness.turn_at(Duration::from_secs(6));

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
    fn value_of_a_newer_version_stays_until_the_user_changes_the_setting() {
        let dir = TempDir::new("newer-value-connect");
        let newer = "046d:40a9.lift_off = tiny";
        fs::write(dir.file(), format!("{newer}\n")).unwrap();
        let mut harness = Harness::new(&dir.file(), SettingsStore::load(&dir.file()).content);
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);

        // The device has a value of its own, which is shown but not saved.
        harness.worker.start(harness.start);
        harness.worker.finish();

        let shown = harness.last_view().unwrap().settings;
        let lift_off = |setting: &&Setting| setting.kind() == SettingKind::LiftOff;
        assert!(shown.iter().any(|setting| lift_off(&setting)), "{shown:?}");
        assert_eq!(applied(&script), []);
        let text = fs::read_to_string(dir.file()).unwrap();
        assert!(text.contains(newer), "{text}");

        harness.apply(Setting::LiftOff(LiftOff::High));
        harness.turn_at(Duration::from_millis(10));

        assert_eq!(
            harness.saved(SettingKind::LiftOff, None),
            Some(Setting::LiftOff(LiftOff::High))
        );
        let text = fs::read_to_string(dir.file()).unwrap();
        assert!(!text.contains(newer), "{text}");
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
            SettingsStore::load(&path)
                .content
                .get(KEY, SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(2000)))
        );
    }

    #[test]
    fn change_sent_right_before_the_exit_is_applied_and_written() {
        let dir = TempDir::new("change-then-exit");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script.lock().unwrap().applied.clear();
        harness.apply(Setting::Dpi(dpi(2000)));
        harness.apply(Setting::LiftOff(LiftOff::Medium));
        let Harness {
            mut worker,
            commands,
            receiver,
            path,
            start,
            ..
        } = harness;
        drop(commands);

        while worker.turn(&receiver, start) {}
        worker.finish();

        assert_eq!(
            applied(&script),
            [Setting::Dpi(dpi(2000)), Setting::LiftOff(LiftOff::Medium)]
        );
        let store = SettingsStore::load(&path).content;
        assert_eq!(
            store.get(KEY, SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(2000)))
        );
        assert_eq!(
            store.get(KEY, SettingKind::LiftOff, None),
            Some(Setting::LiftOff(LiftOff::Medium))
        );
    }

    #[test]
    fn change_sent_right_before_the_exit_is_on_disk_before_it_is_sent() {
        let dir = TempDir::new("exit-save-first");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let path = dir.file();
        // The device never answers, so the process may end during the write.
        script.lock().unwrap().apply_errors = VecDeque::from([Error::Timeout, Error::Timeout]);
        script.lock().unwrap().during_apply = Some(Box::new(move || {
            let saved = SettingsStore::load(&path)
                .content
                .get(KEY, SettingKind::Dpi, None);
            sink.lock().unwrap().push(saved);
        }));
        harness.apply(Setting::Dpi(dpi(2000)));
        let (commands, _) = mpsc::channel();
        drop(mem::replace(&mut harness.commands, commands));

        while harness.worker.turn(&harness.receiver, harness.start) {}
        harness.worker.finish();

        assert_eq!(
            seen.lock().unwrap().first(),
            Some(&Some(Setting::Dpi(dpi(2000))))
        );
    }

    #[test]
    fn change_sent_during_a_scan_that_ends_after_the_exit_is_applied_and_written() {
        let dir = TempDir::new("exit-in-scan");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script.lock().unwrap().applied.clear();
        let (other, _) =
            ScriptedDevice::boxed_with_id(0xC547, Connection::Wireless, &factory_values());
        harness.will_find(vec![other]);
        let commands = harness.commands.clone();
        let accept = Arc::clone(&harness.accept);
        harness.worker.environment.during_discover = Some(Box::new(move || {
            commands
                .send(Command::Apply(KEY, Setting::Dpi(dpi(2000))))
                .unwrap();
            accept.store(false, Ordering::SeqCst);
        }));
        harness.signal_arrival();

        while harness.worker.turn(&harness.receiver, harness.start) {}
        harness.worker.finish();

        assert_eq!(applied(&script), [Setting::Dpi(dpi(2000))]);
        assert_eq!(
            harness.on_disk(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(2000)))
        );
    }

    #[test]
    fn change_waiting_behind_a_broken_link_at_the_exit_is_written() {
        let dir = TempDir::new("exit-broken-link");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script.lock().unwrap().apply_errors = VecDeque::from([Error::Disconnected]);
        harness.apply(Setting::Dpi(dpi(2000)));
        harness.apply(Setting::LiftOff(LiftOff::Medium));
        // The app exits while the first change is being sent.
        let (commands, _) = mpsc::channel();
        let mut sender = Some(mem::replace(&mut harness.commands, commands));
        script.lock().unwrap().during_apply = Some(Box::new(move || drop(sender.take())));

        while harness.worker.turn(&harness.receiver, harness.start) {}
        harness.worker.finish();

        assert_eq!(
            harness.on_disk(SettingKind::LiftOff, None),
            Some(Setting::LiftOff(LiftOff::Medium))
        );
    }

    #[test]
    fn newest_of_several_waiting_dpi_changes_wins() {
        let dir = TempDir::new("dpi-order");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script.lock().unwrap().applied.clear();
        let newest = Setting::DpiXy {
            x: dpi(1200),
            y: dpi(1000),
        };
        harness.apply(Setting::DpiXy {
            x: dpi(1100),
            y: dpi(1000),
        });
        harness.apply(Setting::Dpi(dpi(800)));
        harness.apply(newest);

        harness.turn_at(Duration::ZERO);

        assert_eq!(applied(&script), [newest]);
        assert_eq!(harness.saved(SettingKind::DpiXy, None), Some(newest));
    }

    #[test]
    fn value_out_of_range_right_before_the_exit_is_not_saved() {
        let dir = TempDir::new("exit-range");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script.lock().unwrap().apply_calls.clear();
        // On a step of 10 (the step below 1000), not of 50 (above).
        harness.apply(Setting::Dpi(dpi(11_130)));
        let (commands, _) = mpsc::channel();
        drop(mem::replace(&mut harness.commands, commands));

        while harness.worker.turn(&harness.receiver, harness.start) {}
        harness.worker.finish();

        assert_eq!(script.lock().unwrap().apply_calls, []);
        assert_eq!(
            harness.on_disk(SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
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

        harness.device_arrives_at(Duration::from_secs(3));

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
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();

        harness.worker.start(harness.start);

        let text = fs::read_to_string(&log).unwrap();
        assert!(text.contains("probe of C54D: ping timed out"), "{text}");
    }

    #[test]
    fn rescan_logs_why_a_device_is_unsupported_once_and_plans_no_retry() {
        let dir = TempDir::new("unsupported-log");
        let log = dir.0.join("worker.log");
        let reason = "C09B is not supported: no DPI".to_owned();
        let other = "C08B is not supported: no DPI".to_owned();
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.environment.unsupported = vec![reason.clone()];
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        harness.worker.start(harness.start);
        harness.turn_at(Duration::from_secs(1));
        let waits = wait_timeouts(&harness);
        harness.worker.environment.unsupported = vec![reason.clone(), other.clone()];

        harness.worker.rescan();

        let text = fs::read_to_string(&log).unwrap();
        assert_eq!(waits, [None], "a retry was planned");
        assert!(!harness.worker.retries.failed);
        assert_eq!(text.matches(&reason).count(), 1, "{text}");
        assert_eq!(text.matches(&other).count(), 1, "{text}");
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

    /// Returns what the worker reported as over.
    fn ended(messages: &[Msg]) -> Vec<DeviceFailure> {
        messages
            .iter()
            .filter_map(|msg| match msg {
                Msg::FailureOver(failure) => Some(*failure),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn failure_is_over_with_what_does_as_much() {
        use FailedAction::{Apply, ChangeKeyColors, Read, Restore, Save, TakeControl};
        let (dpi, dpi_xy) = (Some(SettingKind::Dpi), Some(SettingKind::DpiXy));
        let rate = Some(SettingKind::PollingRate);
        for (failed, worked, is_over) in [
            ((Apply, dpi), (Apply, dpi), true),
            ((Apply, dpi), (Apply, dpi_xy), true),
            ((Apply, dpi), (Apply, rate), false),
            // The old value is back, not the one the user chose.
            ((Apply, dpi), (Restore, dpi), false),
            ((Restore, dpi), (Restore, dpi), true),
            ((Restore, dpi), (Apply, dpi), true),
            ((Restore, dpi), (Read, dpi), false),
            ((Read, dpi), (Restore, dpi), true),
            ((Read, dpi), (Read, dpi), true),
            ((Save, None), (Save, None), true),
            ((Save, None), (Apply, dpi), false),
            ((TakeControl, None), (ChangeKeyColors, None), false),
        ] {
            let failure = DeviceFailure {
                device: KEY,
                action: failed.0,
                setting: failed.1,
                reason: FailureReason::TimedOut,
            };

            let over = failure.is_over_with(worked.0, worked.1);

            assert_eq!(over, is_over, "{failed:?} {worked:?}");
        }
    }

    #[test]
    fn refused_value_is_over_once_the_next_one_is_taken() {
        let dir = TempDir::new("refused-then-taken");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let refused = Error::Protocol {
            message: "refused".to_owned(),
        };
        script.lock().unwrap().apply_errors.push_back(refused);
        harness.apply(Setting::Dpi(dpi(3200)));
        harness.turn_at(Duration::from_millis(10));
        let messages = harness.take_messages();
        let refused = failures(&messages);
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert_eq!(ended(&messages), []);

        harness.apply(Setting::Dpi(dpi(2400)));
        harness.turn_at(Duration::from_millis(20));
        let taken = harness.take_messages();
        harness.apply(Setting::Dpi(dpi(800)));
        harness.turn_at(Duration::from_millis(30));

        assert_eq!(ended(&taken), refused);
        assert_eq!(ended(&harness.take_messages()), [], "told once");
    }

    #[test]
    fn lost_choice_is_not_over_when_the_old_value_is_restored() {
        let dir = TempDir::new("lost-choice");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script
            .lock()
            .unwrap()
            .apply_errors
            .extend([Error::Timeout, Error::Timeout]);
        harness.apply(Setting::Dpi(dpi(3200)));
        harness.turn_at(Duration::from_millis(10));
        assert_eq!(failures(&harness.take_messages()).len(), 1);
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);

        harness.device_arrives_at(Duration::from_secs(1));

        let is_dpi = |setting: &Setting| replaces(setting.kind(), SettingKind::Dpi);
        assert!(applied(&script).iter().any(is_dpi));
        assert_eq!(ended(&harness.take_messages()), []);
    }

    #[test]
    fn failed_restore_is_over_after_one_that_works() {
        let dir = TempDir::new("restore-works-later");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        let refused = Error::Protocol {
            message: "refused".to_owned(),
        };
        script.lock().unwrap().apply_errors.push_back(refused);
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let refused = failures(&harness.take_messages());
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert_eq!(refused[0].action, FailedAction::Restore);
        script.lock().unwrap().events.extend([
            Ok(Some(DeviceEvent::Disconnected)),
            Ok(Some(DeviceEvent::Connected)),
        ]);

        harness.turn_at(Duration::from_millis(10));
        harness.turn_at(Duration::from_millis(20));

        assert_eq!(ended(&harness.take_messages()), refused);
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
    fn damaged_file_is_reported_and_written_anew_at_once() {
        let dir = TempDir::new("damaged-file");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let good = fs::read_to_string(dir.file()).unwrap();
        fs::write(dir.file(), format!("{good}garbage\n")).unwrap();
        let loaded = SettingsStore::load(&dir.file());
        harness.worker.store = loaded.content;
        harness.worker.store_file = Some(loaded.file);

        harness.worker.report_file_problem(loaded.problem.unwrap());

        assert_eq!(
            harness.take_messages(),
            vec![Msg::FileProblem(FileProblem::Damaged)]
        );
        assert_eq!(fs::read_to_string(dir.file()).unwrap(), good);
    }

    #[test]
    fn unreadable_file_is_reported_and_left_alone() {
        let dir = TempDir::new("unreadable-file");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        fs::write(dir.file(), "kept").unwrap();

        harness.worker.report_file_problem(FileProblem::Unreadable);

        assert_eq!(
            harness.take_messages(),
            vec![Msg::FileProblem(FileProblem::Unreadable)]
        );
        assert_eq!(fs::read_to_string(dir.file()).unwrap(), "kept");
    }

    #[test]
    fn save_failure_is_reported_and_value_kept_in_memory() {
        let dir = TempDir::new("save-fails");
        // A file where the folder of the settings file should be.
        let blocker = dir.0.join("blocker");
        fs::write(&blocker, "").unwrap();
        let mut harness = Harness::new(&blocker.join("settings.ini"), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.take_messages();
        harness.apply(Setting::LiftOff(LiftOff::Medium));
        harness.turn_at(Duration::from_millis(10));

        let mut now = Duration::from_millis(10) + SAVE_DELAY;
        harness.turn_at(now);
        // Not yet: the file may only be busy for a moment.
        let failures = |harness: &Harness| {
            let messages = harness.messages.lock().unwrap();
            let failed = |msg: &&Msg| matches!(msg, Msg::SaveFailed(SaveFailure::Io(_)));
            messages.iter().filter(failed).count()
        };
        assert_eq!(failures(&harness), 0);
        for pause in SAVE_RETRY_PAUSES {
            now += pause;
            harness.turn_at(now);
        }
        // No timer goes on after the last try.
        harness.turn_at(now + Duration::from_mins(5));
        assert_eq!(wait_timeouts(&harness).last(), Some(&None));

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
        harness.turn_at(now + Duration::from_mins(5) + SAVE_DELAY);
        assert_eq!(
            applied(&script).last(),
            Some(&Setting::LiftOff(LiftOff::Low))
        );
    }

    /// A worker whose change could not be written, because a file is where the
    /// folder of the settings file should be; returned with the time of the try.
    fn harness_after_a_failed_save(blocker: &Path) -> (Harness, Duration) {
        fs::write(blocker, "").unwrap();
        let mut harness = Harness::new(&blocker.join("settings.ini"), saved_store());
        let (device, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.apply(Setting::LiftOff(LiftOff::Medium));
        harness.turn_at(Duration::from_millis(10));
        let tried = Duration::from_millis(10) + SAVE_DELAY;
        harness.turn_at(tried);
        (harness, tried)
    }

    #[test]
    fn failed_save_is_tried_again_after_a_moment() {
        let dir = TempDir::new("save-again");
        let blocker = dir.0.join("blocker");
        let (mut harness, tried) = harness_after_a_failed_save(&blocker);
        fs::remove_file(&blocker).unwrap();

        harness.turn_at(tried + SAVE_RETRY_PAUSES[0]);

        assert_eq!(
            harness.on_disk(SettingKind::LiftOff, None),
            Some(Setting::LiftOff(LiftOff::Medium))
        );
        let messages = harness.take_messages();
        assert!(
            !messages.iter().any(|msg| matches!(msg, Msg::SaveFailed(_))),
            "{messages:?}"
        );
    }

    #[test]
    fn failed_save_is_tried_again_at_exit() {
        let dir = TempDir::new("save-again-at-exit");
        let blocker = dir.0.join("blocker");
        let (mut harness, _) = harness_after_a_failed_save(&blocker);
        fs::remove_file(&blocker).unwrap();

        harness.worker.finish();

        assert_eq!(
            harness.on_disk(SettingKind::LiftOff, None),
            Some(Setting::LiftOff(LiftOff::Medium))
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
        assert!(
            harness
                .take_messages()
                .contains(&Msg::VendorAppsRunning(vec![VendorApp::LogitechGHub]))
        );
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
                handles: vec![WaitHandle(7), ARRIVAL_HANDLE, G_HUB_HANDLE],
                timeout: None,
            }
        );
        assert!(
            harness
                .take_messages()
                .contains(&Msg::VendorAppsRunning(Vec::new()))
        );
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
                handles: vec![ARRIVAL_HANDLE],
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
        assert!(
            harness
                .take_messages()
                .contains(&Msg::VendorAppsRunning(vec![VendorApp::LogitechGHub]))
        );

        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.turn_at(Duration::from_millis(30));
        assert_eq!(harness.g_hub_checks(), 2, "not on a disconnect");
        harness.device_arrives_at(Duration::from_secs(1));
        assert_eq!(harness.g_hub_checks(), 3, "on a rescan");

        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Connected)));
        harness.turn_at(Duration::from_secs(1) + Duration::from_millis(10));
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
        // Its retry is due after the first delay, not now.
        for round in 1..=3 {
            let (again, _again_script) =
                ScriptedDevice::boxed(Connection::Wireless, &factory_values());
            harness.will_find(vec![again]);
            harness.device_arrives_at(Duration::from_secs(round));
        }

        assert!(harness.scans.load(Ordering::SeqCst) >= 4);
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
            harness.device_arrives_at(Duration::from_secs(round));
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
    fn a_waiting_device_is_listed_as_disconnected() {
        let dir = TempDir::new("waiting-listed");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::waiting();
        harness.will_find(vec![device]);

        harness.worker.start(harness.start);

        let view = harness.last_view().unwrap();
        assert_eq!(view.key, KEY);
        assert_eq!(view.connection, None);
        let script = script.lock().unwrap();
        assert_eq!(script.apply_calls, Vec::<Setting>::new());
        assert_eq!(script.take_control_calls, Vec::<usize>::new());
    }

    #[test]
    fn a_waiting_device_that_connects_is_replaced_by_the_real_one() {
        let dir = TempDir::new("waiting-connects");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (waiting, waiting_script) = ScriptedDevice::waiting();
        harness.will_find(vec![waiting]);
        harness.worker.start(harness.start);
        let (real, real_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![real]);
        waiting_script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Connected)));

        // At once, in the turn that sees the event.
        harness.turn_at(REFILL_AFTER);

        assert_eq!(
            sorted(applied(&real_script)),
            sorted(saved_settings(Connection::Wireless))
        );
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wireless)
        );
        // The waiting handle is gone, and it was never sent anything.
        assert_eq!(Arc::strong_count(&waiting_script), 1);
        assert_eq!(
            waiting_script.lock().unwrap().take_control_calls,
            Vec::<usize>::new()
        );
    }

    #[test]
    fn a_sleeping_slot_is_probed_again_and_replaced_by_a_waiting_device() {
        let dir = TempDir::new("sleeping-reprobed");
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
        let (waiting, _) = ScriptedDevice::waiting();
        harness.will_find(vec![waiting]);
        harness.take_messages();

        harness.device_arrives_at(Duration::from_secs(1));

        assert_eq!(*harness.connects.lock().unwrap(), [KEY_PRODUCT_ID; 2]);
        // The old handle is dropped and there is still one slot.
        assert_eq!(Arc::strong_count(&script), 1);
        let views = harness
            .take_messages()
            .into_iter()
            .rev()
            .find_map(|msg| match msg {
                Msg::DevicesChanged(views) => Some(views),
                _ => None,
            });
        // The list did not change (one disconnected slot), or it has one.
        assert!(views.is_none_or(|views| views.len() == 1));
        assert_eq!(harness.worker.slots.len(), 1);
        assert!(
            harness.worker.slots[0]
                .device
                .as_ref()
                .unwrap()
                .is_waiting()
        );
    }

    #[test]
    fn a_waiting_device_whose_real_connect_fails_again_stays_one_waiting_slot() {
        let dir = TempDir::new("waiting-again");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (waiting, waiting_script) = ScriptedDevice::waiting();
        harness.will_find(vec![waiting]);
        harness.worker.start(harness.start);
        let (again, _) = ScriptedDevice::waiting();
        harness.will_find(vec![again]);
        waiting_script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Connected)));

        harness.turn_at(REFILL_AFTER);

        assert_eq!(harness.worker.slots.len(), 1);
        let slot = &harness.worker.slots[0];
        assert!(!slot.connected);
        assert!(slot.device.as_ref().unwrap().is_waiting());
        assert_eq!(Arc::strong_count(&waiting_script), 1);
        // One rescan at start and one for the event.
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_link_error_drops_the_handle_so_a_rescan_finds_the_device_again() {
        let dir = TempDir::new("link-error-drops");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script
            .lock()
            .unwrap()
            .apply_errors
            .push_back(Error::Disconnected);
        harness.apply(Setting::Dpi(dpi(1600)));
        harness.turn_at(Duration::from_millis(10));
        assert_eq!(harness.last_view().unwrap().connection, None);
        assert!(
            harness.worker.slots[0].device.is_none(),
            "the handle is dropped"
        );
        let (again, again_script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![again]);

        harness.device_arrives_at(Duration::from_secs(1));

        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wired)
        );
        assert_eq!(
            sorted(applied(&again_script)),
            sorted(saved_settings(Connection::Wired))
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

        harness.device_arrives_at(Duration::from_secs(1));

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
    fn no_deadline_while_a_device_is_missing() {
        let dir = TempDir::new("no-deadline");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.start(harness.start);

        harness.turn_at(Duration::from_millis(10));
        harness.turn_at(Duration::from_secs(60));

        assert_eq!(wait_timeouts(&harness), [None, None]);
    }

    #[test]
    fn the_wait_set_contains_the_arrival_handle() {
        let dir = TempDir::new("arrival-in-waits");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        script.lock().unwrap().handles = vec![WaitHandle(7)];
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness.turn_at(Duration::from_millis(10));

        let waits = harness.worker.environment.waits.lock().unwrap();
        assert_eq!(waits[0].handles, [WaitHandle(7), ARRIVAL_HANDLE]);
    }

    #[test]
    fn an_arrival_wakes_the_worker_and_rescans_once() {
        let dir = TempDir::new("arrival-rescans");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.start(harness.start);
        let scans = harness.scans.load(Ordering::SeqCst);
        let (device, _script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![device]);

        harness.signal_arrival();
        harness.turn_at(Duration::from_millis(10));
        assert_eq!(harness.scans.load(Ordering::SeqCst), scans, "woken only");
        harness.turn_at(Duration::from_millis(20));

        assert_eq!(harness.scans.load(Ordering::SeqCst), scans + 1);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wired)
        );
        harness.turn_at(Duration::from_millis(30));
        assert_eq!(harness.scans.load(Ordering::SeqCst), scans + 1);
    }

    #[test]
    fn several_arrivals_in_one_turn_give_one_rescan() {
        let dir = TempDir::new("arrival-burst");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.start(harness.start);
        let scans = harness.scans.load(Ordering::SeqCst);

        // Each HID collection of a device arrives on its own; the event
        // stays one signal until the worker has seen it.
        for _ in 0..5 {
            harness.signal_arrival();
        }
        harness.turn_at(Duration::from_millis(10));
        harness.turn_at(Duration::from_millis(20));

        assert_eq!(harness.scans.load(Ordering::SeqCst), scans + 1);
    }

    #[test]
    fn a_dropped_handle_requests_a_rescan() {
        let dir = TempDir::new("dropped-rescans");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let (again, _again_script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![again]);
        script
            .lock()
            .unwrap()
            .events
            .push_back(Err(Error::Transport {
                message: "read failed".to_owned(),
            }));

        harness.turn_at(Duration::from_millis(10));
        // The start used the first attempt: the retry waits one delay.
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        assert_eq!(wait_timeouts(&harness), [Some(RETRY_DELAYS[0])]);
        harness.turn_at(Duration::from_millis(10) + RETRY_DELAYS[0]);

        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wired)
        );
    }

    #[test]
    fn a_device_that_fell_asleep_does_not_ask_for_a_rescan() {
        let dir = TempDir::new("asleep-no-rescan");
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

        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        assert_eq!(wait_timeouts(&harness), [None]);
    }

    #[test]
    fn a_link_error_while_attaching_is_retried_a_few_times_then_the_worker_sleeps() {
        let dir = TempDir::new("attach-link-error");
        let mut harness = Harness::new(&dir.file(), saved_store());
        for _ in 0..8 {
            let (device, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
            {
                let mut script = script.lock().unwrap();
                script.apply_errors.push_back(Error::Timeout);
                script.apply_errors.push_back(Error::Timeout);
            }
            harness.will_find(vec![device]);
        }
        harness.worker.start(harness.start);

        // No immediate loop: the next rescan waits for the first delay.
        harness.turn_at(Duration::ZERO);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        assert_eq!(wait_timeouts(&harness), [Some(RETRY_DELAYS[0])]);
        for seconds in 1..=30 {
            harness.turn_at(Duration::from_secs(seconds));
        }

        assert_eq!(harness.scans.load(Ordering::SeqCst), 4);
        assert!(harness.worker.slots[0].device.is_none());
        // Lost again at 7 s; only forgetting it is left.
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&FORGET_AFTER.checked_sub(Duration::from_secs(23)))
        );
    }

    #[test]
    fn a_link_error_on_an_open_handle_drops_it_and_rescans() {
        let dir = TempDir::new("link-error-rescans");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        {
            let mut script = script.lock().unwrap();
            script.apply_errors.push_back(Error::Timeout);
            script.apply_errors.push_back(Error::Timeout);
        }
        let (again, again_script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![again]);
        harness.apply(Setting::Dpi(dpi(1600)));

        harness.turn_at(Duration::from_millis(10));
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        assert!(harness.worker.slots[0].device.is_none());
        harness.turn_at(Duration::from_millis(10) + RETRY_DELAYS[0]);

        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
        // The old handle is gone, replaced by the one the rescan found.
        assert_eq!(Arc::strong_count(&script), 1);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wired)
        );
        assert_eq!(
            sorted(applied(&again_script)),
            sorted(saved_settings(Connection::Wired))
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
        assert_eq!(
            waits[0].handles,
            [WaitHandle(7), WaitHandle(9), ARRIVAL_HANDLE]
        );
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
                handles: vec![ARRIVAL_HANDLE],
                timeout: Some(RETRY_DELAYS[0]),
            }]
        );
        drop(waits);
        assert_eq!(harness.last_view().unwrap().connection, None);
    }

    /// A harness whose every probe notes a timeout, so each rescan fails.
    fn failing_probe_harness(dir: &TempDir) -> Harness {
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.environment.timeouts = vec!["probe of C54D: ping timed out".to_owned()];
        harness.worker.start(harness.start);
        harness
    }

    #[test]
    fn a_failed_connect_is_retried_after_1_2_and_4_seconds_then_never() {
        let dir = TempDir::new("retry-budget");
        let mut harness = failing_probe_harness(&dir);

        harness.turn_at(Duration::ZERO);
        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(3));
        harness.turn_at(Duration::from_secs(7));
        harness.turn_at(Duration::from_secs(1000));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 4);
        assert_eq!(
            wait_timeouts(&harness),
            [
                Some(RETRY_DELAYS[0]),
                Some(RETRY_DELAYS[1]),
                Some(RETRY_DELAYS[2]),
                None,
                None,
            ]
        );
    }

    #[test]
    fn a_retry_that_succeeds_ends_the_retries() {
        let dir = TempDir::new("retry-succeeds");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (bad, bad_script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        {
            let mut script = bad_script.lock().unwrap();
            script.apply_errors.push_back(Error::Timeout);
            script.apply_errors.push_back(Error::Timeout);
        }
        harness.will_find(vec![bad]);
        let (good, _good_script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![good]);
        harness.worker.start(harness.start);

        harness.turn_at(Duration::ZERO);
        harness.turn_at(RETRY_DELAYS[0]);
        harness.turn_at(Duration::from_secs(100));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wired)
        );
        assert_eq!(
            wait_timeouts(&harness),
            [Some(RETRY_DELAYS[0]), Some(Duration::ZERO), None]
        );
    }

    #[test]
    fn an_arrival_after_an_exhausted_budget_rescans_and_refills_it() {
        let dir = TempDir::new("retry-refill");
        let mut harness = failing_probe_harness(&dir);
        for seconds in [0, 1, 3, 7] {
            harness.turn_at(Duration::from_secs(seconds));
        }
        assert_eq!(harness.scans.load(Ordering::SeqCst), 4);

        harness.device_arrives_at(Duration::from_secs(8));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 5);
        assert_eq!(wait_timeouts(&harness).last(), Some(&Some(RETRY_DELAYS[0])));
    }

    #[test]
    fn a_g_hub_exit_after_an_exhausted_budget_rescans_and_refills_it() {
        let dir = TempDir::new("retry-g-hub-exit");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.g_hub.store(true, Ordering::SeqCst);
        harness.worker.environment.timeouts = vec!["probe of C54D: ping timed out".to_owned()];
        harness.worker.start(harness.start);
        for seconds in [0, 1, 3, 7] {
            harness.turn_at(Duration::from_secs(seconds));
        }
        assert_eq!(harness.scans.load(Ordering::SeqCst), 4);

        harness.g_hub_exits();
        harness.turn_at(Duration::from_secs(8));
        harness.turn_at(Duration::from_secs(8));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 5);
        assert_eq!(wait_timeouts(&harness).last(), Some(&Some(RETRY_DELAYS[0])));
    }

    #[test]
    fn a_device_that_connects_and_fails_its_read_every_time_stops_after_the_budget() {
        let dir = TempDir::new("retry-read-loop");
        let mut harness = Harness::new(&dir.file(), saved_store());
        for _ in 0..10 {
            let (device, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
            script
                .lock()
                .unwrap()
                .events
                .push_back(Err(Error::Transport {
                    message: "read failed".to_owned(),
                }));
            harness.will_find(vec![device]);
        }
        harness.worker.start(harness.start);

        for seconds in 0..30 {
            harness.turn_at(Duration::from_secs(seconds));
            harness.turn_at(Duration::from_secs(seconds) + Duration::from_millis(10));
        }

        assert_eq!(harness.scans.load(Ordering::SeqCst), 4);
        // Lost at 8.01 s, last turn at 29.01 s: only forgetting is left.
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&FORGET_AFTER.checked_sub(Duration::from_secs(21)))
        );
    }

    #[test]
    fn a_failure_long_after_the_last_attempt_gets_a_fresh_budget() {
        let dir = TempDir::new("retry-quiet");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let (again, _again_script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![again]);
        script
            .lock()
            .unwrap()
            .events
            .push_back(Err(Error::Transport {
                message: "read failed".to_owned(),
            }));

        harness.turn_at(RETRY_QUIET + Duration::from_secs(1));

        // At once, in the same turn, not after a delay.
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wired)
        );
    }

    #[test]
    fn a_wake_whose_real_connect_times_out_is_recovered_by_a_retry() {
        let dir = TempDir::new("retry-wake");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (waiting, waiting_script) = ScriptedDevice::waiting();
        harness.will_find(vec![waiting]);
        harness.worker.start(harness.start);
        waiting_script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Connected)));
        harness.will_find(Vec::new());
        harness.worker.environment.timeouts =
            vec!["probe of C54D: connect of slot 1 timed out".to_owned()];

        harness.turn_at(REFILL_AFTER);
        harness.worker.environment.timeouts.clear();
        assert_eq!(harness.last_view().unwrap().connection, None);
        let (real, _real_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![real]);
        harness.turn_at(REFILL_AFTER + RETRY_DELAYS[0]);

        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wireless)
        );
    }

    #[test]
    fn a_waiting_slot_never_schedules_a_retry() {
        let dir = TempDir::new("retry-waiting");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (waiting, _script) = ScriptedDevice::waiting();
        harness.will_find(vec![waiting]);
        harness.worker.start(harness.start);

        harness.turn_at(Duration::from_millis(10));
        harness.turn_at(Duration::from_secs(100));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        assert_eq!(wait_timeouts(&harness), [None, None]);
    }

    #[test]
    fn a_link_down_soon_after_an_arrival_rescans_once_and_finds_the_cable() {
        let dir = TempDir::new("cable-before-link-down");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (receiver, receiver_script) =
            ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![receiver]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::from_millis(10));
        // The cable arrives after a long sleep, while the receiver's link is
        // still up: the rescan skips it.
        let (skipped, _) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![skipped]);
        harness.signal_arrival();
        harness.turn_at(Duration::from_millis(20));
        let arrived = Duration::from_hours(1);
        harness.turn_at(arrived);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
        let (cable, cable_script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![cable]);
        receiver_script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));

        harness.turn_at(arrived + ARRIVAL_WINDOW);
        harness.turn_at(arrived + ARRIVAL_WINDOW);

        assert_eq!(harness.scans.load(Ordering::SeqCst), 3);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wired)
        );
        assert_eq!(
            sorted(applied(&cable_script)),
            sorted(saved_settings(Connection::Wired))
        );
    }

    #[test]
    fn a_flapping_link_after_one_arrival_rescans_only_once() {
        let dir = TempDir::new("arrival-flapping");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.device_arrives_at(Duration::from_secs(20));

        for step in 1..=5 {
            script.lock().unwrap().events.extend([
                Ok(Some(DeviceEvent::Disconnected)),
                Ok(Some(DeviceEvent::Connected)),
            ]);
            harness.turn_at(Duration::from_secs(20) + Duration::from_millis(step * 10));
        }

        assert_eq!(harness.scans.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_link_down_long_after_an_arrival_does_not_rescan() {
        let dir = TempDir::new("asleep-after-arrival");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        let arrived = Duration::from_secs(1);
        harness.device_arrives_at(arrived);
        script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));

        harness.turn_at(arrived + ARRIVAL_WINDOW + Duration::from_millis(1));

        assert_eq!(harness.last_view().unwrap().connection, None);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None));
    }

    #[test]
    fn a_rescan_while_the_mouse_sleeps_keeps_its_values() {
        let dir = TempDir::new("asleep-values");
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
        let asleep = harness.last_view().unwrap();
        assert!(!asleep.settings.is_empty() && asleep.battery.is_some());
        let (waiting, _) = ScriptedDevice::waiting();
        harness.will_find(vec![waiting]);

        harness.device_arrives_at(Duration::from_secs(1));

        assert_eq!(harness.last_view().unwrap(), asleep);
        let slot = &harness.worker.slots[0];
        assert!(slot.device.as_ref().unwrap().is_waiting());
        assert_eq!(slot.capabilities, asleep.capabilities);
        assert_eq!(slot.supported, asleep.supported);
        assert_eq!(slot.battery, asleep.battery);
        assert_eq!(slot.lost_since, None);
    }

    #[test]
    fn a_mouse_found_again_with_a_failing_battery_read_keeps_its_last_level() {
        let dir = TempDir::new("found-battery-error");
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
        let before = harness.last_view().unwrap().battery;
        assert!(before.is_some());
        let (again, again_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        again_script.lock().unwrap().battery_fails = true;
        harness.will_find(vec![again]);

        harness.device_arrives_at(Duration::from_secs(1));

        let view = harness.last_view().unwrap();
        assert!(view.connection.is_some());
        assert_eq!(view.battery, before);
    }

    #[test]
    fn a_cable_plugged_in_while_the_mouse_waits_replaces_the_slot() {
        let dir = TempDir::new("waiting-cable");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (waiting, waiting_script) = ScriptedDevice::waiting();
        harness.will_find(vec![waiting]);
        harness.worker.start(harness.start);
        let (cable, cable_script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![cable]);

        harness.device_arrives_at(Duration::from_secs(1));

        assert_eq!(harness.worker.slots.len(), 1);
        assert_eq!(Arc::strong_count(&waiting_script), 1);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wired)
        );
        assert_eq!(
            sorted(applied(&cable_script)),
            sorted(saved_settings(Connection::Wired))
        );
    }

    #[test]
    fn a_lost_device_wakes_the_worker_once_to_be_forgotten() {
        let dir = TempDir::new("forget-deadline");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wired, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        script
            .lock()
            .unwrap()
            .events
            .push_back(Err(Error::Disconnected));
        for seconds in [0, 1, 3, 7] {
            harness.turn_at(Duration::from_secs(seconds));
        }
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&FORGET_AFTER.checked_sub(Duration::from_secs(7)))
        );
        harness.take_messages();

        harness.turn_at(FORGET_AFTER);

        assert_eq!(
            harness.take_messages(),
            [Msg::DevicesChanged(Vec::new())],
            "forgotten without help"
        );
        assert_eq!(wait_timeouts(&harness).last(), Some(&None));
        assert_eq!(harness.scans.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn a_waiting_device_that_connects_after_every_rescan_stops_after_one_last_rescan() {
        let dir = TempDir::new("waiting-stray-link-up");
        let mut harness = Harness::new(&dir.file(), saved_store());
        // Each rescan's own pairing read makes the receiver report "up".
        for _ in 0..10 {
            let (waiting, script) = ScriptedDevice::waiting();
            script
                .lock()
                .unwrap()
                .events
                .push_back(Ok(Some(DeviceEvent::Connected)));
            harness.will_find(vec![waiting]);
        }
        harness.worker.start(harness.start);

        for seconds in 0..30 {
            harness.turn_at(Duration::from_secs(seconds));
            harness.turn_at(Duration::from_secs(seconds) + Duration::from_millis(10));
        }

        assert_eq!(harness.scans.load(Ordering::SeqCst), 5);
        assert!(harness.worker.slots[0].device.is_some());
        assert_eq!(wait_timeouts(&harness).last(), Some(&None));
    }

    #[test]
    fn a_wake_after_failed_rescans_used_up_the_budget_connects_with_one_last_rescan() {
        let dir = TempDir::new("wake-after-budget");
        let mut harness = Harness::new(&dir.file(), saved_store());
        // Another interface never answers, so every rescan counts as failed.
        harness.worker.environment.timeouts = vec!["probe of C09B: ping timed out".to_owned()];
        let mut last_script = None;
        for _ in 0..4 {
            let (waiting, script) = ScriptedDevice::waiting();
            harness.will_find(vec![waiting]);
            last_script = Some(script);
        }
        let (real, real_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![real]);
        harness.worker.start(harness.start);
        for seconds in [0, 1, 3, 7, 8] {
            harness.turn_at(Duration::from_secs(seconds));
        }
        assert_eq!(harness.scans.load(Ordering::SeqCst), 4);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None));
        last_script
            .unwrap()
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Connected)));

        harness.turn_at(Duration::from_secs(9));
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&Some(Duration::from_secs(8)))
        );
        harness.turn_at(Duration::from_secs(7) + REFILL_AFTER);
        harness.turn_at(Duration::from_secs(18));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 5);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wireless)
        );
        assert_eq!(
            sorted(applied(&real_script)),
            sorted(saved_settings(Connection::Wireless))
        );
        assert_eq!(wait_timeouts(&harness).last(), Some(&None));
    }

    #[test]
    fn a_wake_soon_after_a_rescan_checks_g_hub_and_connects_after_the_first_delay() {
        let dir = TempDir::new("waiting-early-wake");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (waiting, waiting_script) = ScriptedDevice::waiting();
        harness.will_find(vec![waiting]);
        harness.worker.start(harness.start);
        let (real, _real_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![real]);
        waiting_script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Connected)));

        harness.turn_at(Duration::ZERO);

        assert_eq!(harness.g_hub_checks(), 2, "start and the wake");
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        assert!(harness.worker.slots[0].device.is_some(), "handle kept");
        assert_eq!(wait_timeouts(&harness), [Some(RETRY_DELAYS[0])]);
        harness.turn_at(RETRY_DELAYS[0]);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wireless)
        );
    }

    #[test]
    fn a_device_whose_connected_is_followed_by_a_failing_sync_stops_after_one_last_rescan() {
        let dir = TempDir::new("retry-sync-loop");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let values = saved_settings(Connection::Wireless).len();
        for _ in 0..10 {
            let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
            {
                let mut script = script.lock().unwrap();
                // Attaching works, the sync after the event does not.
                script.apply_limit = Some(values);
                script.events.push_back(Ok(Some(DeviceEvent::Connected)));
            }
            harness.will_find(vec![device]);
        }
        harness.worker.start(harness.start);

        for seconds in 0..30 {
            harness.turn_at(Duration::from_secs(seconds));
            harness.turn_at(Duration::from_secs(seconds) + Duration::from_millis(10));
        }

        assert_eq!(harness.scans.load(Ordering::SeqCst), 5);
        // Lost at 18.01 s, last turn at 29.01 s: only forgetting is left.
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&FORGET_AFTER.checked_sub(Duration::from_secs(11)))
        );
    }

    #[test]
    fn a_connect_long_after_the_last_rescan_refills_the_budget() {
        let dir = TempDir::new("connect-refills");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        {
            let mut script = script.lock().unwrap();
            script.take_control_errors.push_back(Error::Disconnected);
            script.events.push_back(Ok(Some(DeviceEvent::Connected)));
        }

        harness.turn_at(REFILL_AFTER);

        // At once, in the same turn, not after a delay.
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn window_shown_rescans_once_with_a_missing_device() {
        let dir = TempDir::new("window-missing");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.start(harness.start);

        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(Duration::from_millis(10));
        harness.turn_at(Duration::from_millis(20));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn window_shown_connects_a_waiting_device_whose_budget_is_used_up() {
        let dir = TempDir::new("window-waiting");
        let mut harness = Harness::new(&dir.file(), saved_store());
        // The mouse is awake, but no rescan can connect to it, not even the
        // last one.
        for _ in 0..5 {
            let (waiting, script) = ScriptedDevice::waiting();
            script
                .lock()
                .unwrap()
                .events
                .push_back(Ok(Some(DeviceEvent::Connected)));
            harness.will_find(vec![waiting]);
        }
        harness.worker.start(harness.start);
        for seconds in 0..=30 {
            harness.turn_at(Duration::from_secs(seconds));
        }
        assert_eq!(harness.scans.load(Ordering::SeqCst), 5);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None));
        let (real, _real_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![real]);

        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(Duration::from_secs(31));
        harness.turn_at(Duration::from_secs(32));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 6);
        assert_eq!(
            harness.last_view().unwrap().connection,
            Some(Connection::Wireless)
        );
    }

    #[test]
    fn window_shown_rescans_once_for_a_sleeping_device() {
        let dir = TempDir::new("window-asleep");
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

        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(Duration::from_millis(20));
        harness.turn_at(Duration::from_millis(30));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None));
    }

    #[test]
    fn window_shown_with_every_device_connected_neither_rescans_nor_refills() {
        let dir = TempDir::new("window-connected");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (device, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(Duration::from_millis(10));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        assert_eq!(harness.worker.retries.attempts, 1);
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

        harness.device_arrives_at(Duration::from_secs(1));
        assert_eq!(wait_timeouts(&harness), [None, Some(Duration::ZERO)]);
        harness.turn_at(Duration::from_secs(2));

        assert_eq!(harness.last_view().unwrap().connection, None);
    }

    #[test]
    fn g_hub_is_checked_once_when_a_rescan_and_a_check_fall_together() {
        let dir = TempDir::new("g-hub-once");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.worker.start(harness.start);
        assert_eq!(harness.g_hub_checks(), 1, "at start");
        harness.signal_arrival();
        harness.turn_at(Duration::from_secs(1));
        harness.commands.send(Command::WindowShown).unwrap();

        // The arrival is seen and a G HUB check is due: one process
        // snapshot, one rescan.
        harness.turn_at(Duration::from_secs(1));

        assert_eq!(harness.g_hub_checks(), 2);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn window_shown_rescans_after_failed_scan_even_when_another_device_is_connected() {
        let dir = TempDir::new("window-shown-failed-with-connected");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (keyboard, _keyboard_script) =
            ScriptedDevice::boxed_with_id(0x1610, Connection::Wired, &factory_values());
        // Keyboard is connected at start, but probing a second device fails.
        harness.worker.environment.timeouts = vec!["cannot open 046d:c547: timeout".to_owned()];
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        // Exhaust all retries while the probe keeps failing.
        let mut elapsed = Duration::ZERO;
        for delay in RETRY_DELAYS {
            elapsed += delay;
            harness.turn_at(elapsed);
        }
        assert_eq!(wait_timeouts(&harness).last().copied(), Some(None));
        let scans_before = harness.scans.load(Ordering::SeqCst);

        // Showing the window retries the failed scan and finds the mouse.
        harness.worker.environment.timeouts.clear();
        let (mouse, _mouse_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![mouse]);
        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(elapsed + Duration::from_secs(1));

        assert_eq!(harness.scans.load(Ordering::SeqCst), scans_before + 1);
        assert_eq!(harness.last_views().len(), 2);
    }

    #[test]
    fn oled_disabled_leaves_worker_sleeping_without_timeout() {
        let dir = TempDir::new("oled-off");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        harness.turn_at(Duration::from_secs(1));

        assert_eq!(wait_timeouts(&harness), [None]);
        assert_eq!(oled.frames().len(), 0);
        assert_eq!(harness.telemetry_calls(), 0);
    }

    #[test]
    fn oled_battery_only_wakes_only_on_battery_events_with_no_timer() {
        let dir = TempDir::new("oled-battery-only");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (mouse, mouse_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![mouse, keyboard]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::DeviceBattery],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(wait_timeouts(&harness), [Some(OLED_SHIFT_INTERVAL)]);
        assert_eq!(oled.frames().len(), 1);
        assert_eq!(harness.telemetry_calls(), 0);

        mouse_script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Battery(
                Battery::new(60, false).unwrap(),
            ))));
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(oled.frames().len(), 2);
        assert_eq!(
            wait_timeouts(&harness),
            [Some(OLED_SHIFT_INTERVAL), Some(Duration::from_secs(299)),]
        );

        // After 5 minutes with no battery change, the burn-in shift redraws.
        harness.turn_at(Duration::from_secs(1) + OLED_SHIFT_INTERVAL);
        assert_eq!(oled.frames().len(), 3);
        assert_ne!(oled.frames()[1], oled.frames()[2]);
        assert_eq!(harness.telemetry_calls(), 0);
    }

    #[test]
    fn oled_clock_only_schedules_next_minute_boundary() {
        let dir = TempDir::new("oled-clock-minute");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.set_telemetry(WorkerTelemetrySample {
            clock: Some((21, 30, 15)),
            ..WorkerTelemetrySample::default()
        });
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::Clock],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));

        assert_eq!(oled.frames().len(), 1);
        assert_eq!(wait_timeouts(&harness), [Some(Duration::from_secs(45))]);
    }

    #[test]
    fn oled_polled_metrics_deduplicate_unchanged_frames_and_respect_interval() {
        let dir = TempDir::new("oled-dedup");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.set_telemetry(WorkerTelemetrySample {
            gpu_temp_c: Some(60),
            ..WorkerTelemetrySample::default()
        });
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::GpuTemp],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(oled.frames().len(), 1);
        assert_eq!(wait_timeouts(&harness), [Some(Duration::from_secs(2))]);

        // Unchanged temperature at next tick must not re-send the identical frame.
        harness.turn_at(Duration::from_secs(3));
        assert_eq!(oled.frames().len(), 1);

        // Changed temperature sends a new frame.
        harness.set_telemetry(WorkerTelemetrySample {
            gpu_temp_c: Some(65),
            ..WorkerTelemetrySample::default()
        });
        harness.turn_at(Duration::from_secs(5));
        assert_eq!(oled.frames().len(), 2);
    }

    #[test]
    fn oled_now_playing_watches_only_when_enabled_active_and_falls_back_when_idle() {
        use crate::oled::{OledConfig, OledInterval, OledMetric, OledPlaybackState};

        let dir = TempDir::new("oled-now-playing");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.set_telemetry(WorkerTelemetrySample {
            gpu_temp_c: Some(60),
            ..WorkerTelemetrySample::default()
        });
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);
        assert!(!harness.worker.environment.watching_media);

        // Enable NowPlaying + GpuTemp while a track is playing: watcher starts,
        // track is rendered, and GPU telemetry is NOT polled while media plays.
        harness.worker.environment.media_track = Some(OledNowPlaying {
            title: "Secret Song".to_owned(),
            artist: "Hidden Artist".to_owned(),
            state: OledPlaybackState::Playing,
        });
        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                OledConfig::new(
                    true,
                    OledInterval::Ms2000,
                    vec![OledMetric::NowPlaying, OledMetric::GpuTemp],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));

        assert!(harness.worker.environment.watching_media);
        assert_eq!(harness.worker.environment.media_starts, 1);
        assert_eq!(harness.telemetry_calls(), 0);
        assert_eq!(oled.frames().len(), 1);
        assert_eq!(wait_timeouts(&harness), [Some(OLED_SHIFT_INTERVAL)]);

        // When media stops, screen falls back to GPU temp and polls at interval.
        harness.worker.environment.media_track = None;
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(harness.telemetry_calls(), 1);
        assert_eq!(oled.frames().len(), 2);
        assert_ne!(oled.frames()[0], oled.frames()[1]);
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&Some(Duration::from_secs(2)))
        );

        // Locking the desktop stops the media watcher; unlocking restarts it.
        harness
            .commands
            .send(Command::SetSession(SessionState::Locked))
            .unwrap();
        harness.turn_at(Duration::from_secs(3));
        assert!(!harness.worker.environment.watching_media);

        harness
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        harness.turn_at(Duration::from_secs(4));
        assert!(harness.worker.environment.watching_media);
        assert_eq!(harness.worker.environment.media_starts, 2);

        // Turning OLED off stops the media watcher cleanly.
        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                OledConfig::new(
                    false,
                    OledInterval::Ms2000,
                    vec![OledMetric::NowPlaying, OledMetric::GpuTemp],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(5));
        assert!(!harness.worker.environment.watching_media);
    }

    #[test]
    fn oled_now_playing_long_title_scrolls_once_then_sleeps_until_burn_in_shift() {
        use crate::oled::{
            NOW_PLAYING_SCROLL_START_PAUSE, OledConfig, OledInterval, OledMetric, OledPlaybackState,
        };

        let dir = TempDir::new("oled-now-playing-scroll");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        harness.worker.environment.media_track = Some(OledNowPlaying {
            title: "Długość dźwięku samotności".to_owned(),
            artist: "Myslovitz".to_owned(),
            state: OledPlaybackState::Playing,
        });
        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                OledConfig::new(true, OledInterval::Ms2000, vec![OledMetric::NowPlaying]),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&Some(NOW_PLAYING_SCROLL_START_PAUSE))
        );

        // Advance through the one-shot scroll pass until it finishes.
        let mut elapsed = Duration::from_secs(1);
        for _ in 0..100 {
            let Some(Some(timeout)) = wait_timeouts(&harness).last().copied() else {
                break;
            };
            if timeout >= Duration::from_secs(60) {
                break;
            }
            elapsed += timeout;
            harness.turn_at(elapsed);
        }

        // More than one frame was drawn during the scroll, and once done the
        // worker returns to sleeping until the 5-minute burn-in shift.
        assert!(oled.frames().len() > 2);
        assert!(harness.worker.now_playing_scroll.is_none());
        assert!(
            wait_timeouts(&harness)
                .last()
                .copied()
                .flatten()
                .is_some_and(|timeout| timeout >= Duration::from_mins(4))
        );
    }

    #[test]
    fn oled_now_playing_scrolls_when_paused_track_starts_playing_and_not_again() {
        use crate::oled::{
            NOW_PLAYING_SCROLL_START_PAUSE, OledConfig, OledInterval, OledMetric, OledPlaybackState,
        };

        let dir = TempDir::new("oled-now-playing-paused-then-play");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let (keyboard, _oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        // Turn on while a long track is paused: no scroll yet.
        harness.worker.environment.media_track = Some(OledNowPlaying {
            title: "Długość dźwięku samotności".to_owned(),
            artist: "Myslovitz".to_owned(),
            state: OledPlaybackState::Paused,
        });
        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                OledConfig::new(true, OledInterval::Ms2000, vec![OledMetric::NowPlaying]),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert!(harness.worker.now_playing_scroll.is_none());

        // Press play on the same track: the one-shot scroll pass now starts.
        harness.worker.environment.media_track = Some(OledNowPlaying {
            title: "Długość dźwięku samotności".to_owned(),
            artist: "Myslovitz".to_owned(),
            state: OledPlaybackState::Playing,
        });
        harness.turn_at(Duration::from_secs(2));
        assert!(harness.worker.now_playing_scroll.is_some());
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&Some(NOW_PLAYING_SCROLL_START_PAUSE))
        );

        // Advance until the one-shot pass completes.
        let mut elapsed = Duration::from_secs(2);
        for _ in 0..100 {
            let Some(Some(timeout)) = wait_timeouts(&harness).last().copied() else {
                break;
            };
            if timeout >= Duration::from_secs(60) {
                break;
            }
            elapsed += timeout;
            harness.turn_at(elapsed);
        }
        assert!(harness.worker.now_playing_scroll.is_none());
        assert!(harness.worker.now_playing_scrolled);

        // Pausing and resuming the same track after its pass does not re-scroll.
        harness.worker.environment.media_track = Some(OledNowPlaying {
            title: "Długość dźwięku samotności".to_owned(),
            artist: "Myslovitz".to_owned(),
            state: OledPlaybackState::Paused,
        });
        elapsed += Duration::from_secs(1);
        harness.turn_at(elapsed);
        harness.worker.environment.media_track = Some(OledNowPlaying {
            title: "Długość dźwięku samotności".to_owned(),
            artist: "Myslovitz".to_owned(),
            state: OledPlaybackState::Playing,
        });
        elapsed += Duration::from_secs(1);
        harness.turn_at(elapsed);
        assert!(harness.worker.now_playing_scroll.is_none());
    }

    #[test]
    fn oled_picture_is_reported_only_while_its_drawing_is_in_view() {
        let dir = TempDir::new("oled-picture");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.set_telemetry(clock_at(30));
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        // Another tab of the same page: a new picture goes to the keyboard
        // only.
        harness.show(Shown::Device(OLED_KEY));
        harness.set_clock_on_oled(true);
        harness.turn_at(Duration::from_secs(1));
        harness.set_telemetry(clock_at(31));
        harness.turn_at(Duration::from_secs(61));
        assert_eq!(oled.frames().len(), 2);
        assert_eq!(harness.oled_pictures(), []);

        // The tab is opened: the keyboard gets nothing again.
        harness.look_at_oled(Some(OLED_KEY));
        harness.turn_at(Duration::from_secs(62));
        harness.turn_at(Duration::from_secs(63));
        assert_eq!(oled.frames().len(), 2);
        assert_eq!(harness.oled_pictures(), [Some(oled.frames()[1].clone())]);

        // The tab is left, the page stays.
        harness.look_at_oled(None);
        harness.set_telemetry(clock_at(32));
        harness.turn_at(Duration::from_secs(121));
        assert_eq!(oled.frames().len(), 3);
        assert_eq!(harness.oled_pictures().len(), 1);

        // Opened again: the current picture, not the one of before.
        harness.look_at_oled(Some(OLED_KEY));
        harness.turn_at(Duration::from_secs(122));
        assert_eq!(oled.frames().len(), 3);
        assert_eq!(
            harness.oled_pictures()[1..],
            [Some(oled.frames()[2].clone())]
        );

        harness.set_clock_on_oled(false);
        harness.turn_at(Duration::from_secs(123));
        assert_eq!(harness.oled_pictures()[2..], [None]);
    }

    #[test]
    fn oled_picture_of_keyboard_without_layout_is_not_reported() {
        for (layout, reported) in [(None, 0), (Some(&mygearpanel_devices::APEX_PRO_LAYOUT), 1)] {
            let dir = TempDir::new("oled-no-layout");
            let mut harness = Harness::new(&dir.file(), SettingsStore::default());
            harness.set_telemetry(clock_at(30));
            let (keyboard, oled) = FakeOledKeyboard::with_layout(layout);
            harness.will_find(vec![keyboard]);
            harness.worker.start(harness.start);

            let mut model = crate::app::Model::new(
                crate::app::Page::Main,
                mygearpanel_i18n::Language::English,
                Vec::new(),
                crate::preferences::Preferences::default(),
            );
            let views = vec![harness.last_view_for(OLED_KEY).unwrap()];
            crate::app::update(&mut model, Msg::DevicesChanged(views));
            // With a layout it has the tab "Keys" before the one of the display.
            let keys = usize::from(layout.is_some());
            crate::app::update(&mut model, Msg::SelectTab(keys));
            crate::app::update(&mut model, Msg::WindowVisible(true));
            harness.show(crate::app::shown(&model));
            harness.look_at_oled(crate::app::oled_in_view(&model));
            harness.set_clock_on_oled(true);
            harness.turn_at(Duration::from_secs(1));

            assert_eq!(oled.frames().len(), 1);
            assert_eq!(harness.oled_pictures().len(), reported);
        }
    }

    #[test]
    fn device_with_layout_can_be_controlled_only_if_its_driver_can() {
        let dir = TempDir::new("oled-layout-no-control");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.will_find(vec![FakeOledKeyboard::boxed().0]);
        harness.worker.start(harness.start);
        let view = harness.last_view_for(OLED_KEY).unwrap();
        assert!(view.layout.is_some());
        assert_eq!(view.control, None);

        let dir = TempDir::new("kept-layout-control");
        let (harness, _state) = kept_harness(&dir, false);
        let view = harness.kept_view();
        assert!(view.layout.is_some());
        assert_eq!(view.control, Some(KeptState::EVERYTHING));
    }

    #[test]
    fn device_without_layout_cannot_be_controlled() {
        let dir = TempDir::new("control-no-layout");
        let state = KeptState {
            has_no_layout: true,
            ..KeptState::default()
        };
        let (harness, _state) = kept_harness_with(&dir, false, state);

        assert_eq!(harness.kept_view().control, None);
    }

    #[test]
    fn shortcut_lock_needs_a_keyboard_that_hands_over_its_keys() {
        let dir = TempDir::new("control-lock-without-keys");
        let can = ControlCapabilities {
            keys: false,
            ..KeptState::EVERYTHING
        };
        let (harness, _state) = limited_harness(&dir, can);

        let expected = ControlCapabilities {
            shortcut_lock: false,
            ..can
        };
        assert_eq!(harness.kept_view().control, Some(expected));
    }

    #[test]
    fn oled_pauses_while_session_locked_and_resumes_on_unlock() {
        let dir = TempDir::new("oled-lock-pause");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.set_telemetry(WorkerTelemetrySample {
            ram_percent: Some(40),
            ..WorkerTelemetrySample::default()
        });
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);
        harness.look_at_oled(Some(OLED_KEY));

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::RamUsage],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(oled.frames().len(), 1);

        harness
            .commands
            .send(Command::SetSession(SessionState::Locked))
            .unwrap();
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(oled.clears(), 1);
        let picture = Some(oled.frames()[0].clone());
        assert_eq!(harness.oled_pictures(), [picture.clone(), None]);
        assert_eq!(wait_timeouts(&harness).last().copied(), Some(None));
        assert!(harness.telemetry_released() >= 1);

        // Telemetry is unchanged on unlock/resume, yet the frame is sent again
        // because pausing cleared the display (and sleep may reset it too).
        harness
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        harness.turn_at(Duration::from_secs(3));
        assert_eq!(oled.frames().len(), 2);
        assert_eq!(oled.frames()[0], oled.frames()[1]);
        assert_eq!(harness.oled_pictures()[2..], [picture]);
        assert_eq!(
            wait_timeouts(&harness).last().copied(),
            Some(Some(Duration::from_secs(2)))
        );
    }

    #[test]
    fn oled_battery_only_clears_on_pause_and_redraws_unchanged_level_on_resume() {
        let dir = TempDir::new("oled-battery-pause-resume");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        let (mouse, _mouse_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![mouse, keyboard]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::DeviceBattery],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(oled.frames().len(), 1);
        assert_eq!(oled.clears(), 0);

        // Lock / sleep clears the display and keeps zero timer wakeups.
        harness
            .commands
            .send(Command::SetSession(SessionState::Locked))
            .unwrap();
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(oled.clears(), 1);
        assert_eq!(wait_timeouts(&harness).last().copied(), Some(None));

        // Unlock / wake with the same battery level must re-send the frame.
        harness
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        harness.turn_at(Duration::from_secs(3));
        assert_eq!(oled.frames().len(), 2);
        assert_eq!(oled.frames()[0], oled.frames()[1]);
        assert_eq!(
            wait_timeouts(&harness).last().copied(),
            Some(Some(OLED_SHIFT_INTERVAL))
        );
    }

    #[test]
    fn oled_clears_on_disable_and_stops_on_unplug() {
        let dir = TempDir::new("oled-disable-unplug");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.set_telemetry(WorkerTelemetrySample {
            ram_percent: Some(40),
            ..WorkerTelemetrySample::default()
        });
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);
        harness.look_at_oled(Some(OLED_KEY));

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::RamUsage],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(oled.frames().len(), 1);

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::default(),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(oled.clears(), 1);
        let pictures = [Some(oled.frames()[0].clone()), None];
        assert_eq!(harness.oled_pictures(), pictures);
        assert_eq!(wait_timeouts(&harness).last().copied(), Some(None));

        // Re-enable and simulate cable unplug mid-write.
        oled.disconnect();
        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::RamUsage],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(3));
        // Keyboard handle is dropped; worker plans rescan retry (not OLED tick).
        assert_eq!(
            harness
                .last_view_for(OLED_KEY)
                .and_then(|view| view.connection),
            None
        );
        assert_eq!(harness.oled_pictures(), pictures, "nothing was drawn");
    }

    #[test]
    fn oled_stays_lit_and_scheduled_across_a_rescan() {
        let dir = TempDir::new("oled-rescan");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.set_telemetry(WorkerTelemetrySample {
            ram_percent: Some(42),
            ..WorkerTelemetrySample::default()
        });
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::RamUsage],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(oled.frames().len(), 1);
        let released_before = harness.telemetry_released();

        // Trigger a rescan (e.g. a mouse was plugged in).
        harness.device_arrives_at(Duration::from_secs(2));

        assert_eq!(oled.clears(), 0, "rescan must not clear an active OLED");
        assert_eq!(
            harness.telemetry_released(),
            released_before,
            "rescan must not tear down active telemetry"
        );
        assert!(
            wait_timeouts(&harness).last().copied().flatten().is_some(),
            "OLED schedule must stay active after rescan"
        );
    }

    #[test]
    fn oled_protocol_error_advances_deadline_instead_of_busy_looping() {
        let dir = TempDir::new("oled-protocol-err");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.set_telemetry(WorkerTelemetrySample {
            ram_percent: Some(42),
            ..WorkerTelemetrySample::default()
        });
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        oled.fail_protocol();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::RamUsage],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));

        assert_eq!(wait_timeouts(&harness), [Some(Duration::from_secs(2))]);
    }

    #[test]
    fn oled_battery_only_redraws_placeholder_when_mouse_disconnects() {
        let dir = TempDir::new("oled-battery-disconnect");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (mouse, mouse_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![mouse, keyboard]);
        harness.worker.start(harness.start);
        harness.look_at_oled(Some(OLED_KEY));

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::DeviceBattery],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(oled.frames().len(), 1);

        mouse_script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.turn_at(Duration::from_secs(2));

        assert_eq!(oled.frames().len(), 2);
        assert_ne!(oled.frames()[0], oled.frames()[1]);
        let drawn = oled.frames().into_iter().map(Some);
        assert_eq!(harness.oled_pictures(), drawn.collect::<Vec<_>>());
        assert_eq!(
            wait_timeouts(&harness).last().copied(),
            Some(Some(Duration::from_secs(299)))
        );
    }

    #[test]
    fn oled_write_link_error_rescans_on_next_turn_and_recovers_keyboard() {
        let dir = TempDir::new("oled-write-rescan");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.set_telemetry(WorkerTelemetrySample {
            ram_percent: Some(42),
            ..WorkerTelemetrySample::default()
        });
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        oled.disconnect();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);
        harness.look_at_oled(Some(OLED_KEY));

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::RamUsage],
                ),
            ))
            .unwrap();
        // Fail after RETRY_QUIET (60 s) so `drop_handle` hits `RetryStep::Now`
        // (`rescan_due = true`, `retries.due = None`). Without checking
        // `rescan_due`, the worker would sleep until `FORGET_AFTER` (10 min).
        harness.turn_at(Duration::from_secs(65));

        assert_eq!(
            wait_timeouts(&harness).last().copied(),
            Some(Some(Duration::ZERO))
        );

        let (recovered, recovered_oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![recovered]);
        harness.turn_at(Duration::from_secs(65));

        assert_eq!(
            harness
                .last_view_for(OLED_KEY)
                .and_then(|view| view.connection),
            Some(Connection::Wired)
        );
        assert_eq!(recovered_oled.frames().len(), 1);
        let picture = Some(recovered_oled.frames()[0].clone());
        assert_eq!(harness.oled_pictures(), std::slice::from_ref(&picture));

        // Lost again while its picture is in view: the page shows none.
        recovered_oled.disconnect();
        harness.set_telemetry(WorkerTelemetrySample {
            ram_percent: Some(43),
            ..WorkerTelemetrySample::default()
        });
        harness.turn_at(Duration::from_secs(67));
        assert_eq!(harness.oled_pictures(), [picture, None]);
    }

    #[test]
    fn oled_battery_event_redraws_from_cached_telemetry_without_resampling() {
        let dir = TempDir::new("oled-battery-no-resample");
        let mut harness = Harness::new(&dir.file(), saved_store());
        harness.set_telemetry(WorkerTelemetrySample {
            cpu_load_percent: Some(35),
            ..WorkerTelemetrySample::default()
        });
        let (mouse, mouse_script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![mouse, keyboard]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![
                        crate::oled::OledMetric::CpuLoad,
                        crate::oled::OledMetric::DeviceBattery,
                    ],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(harness.telemetry_calls(), 1);
        assert_eq!(oled.frames().len(), 1);

        // Battery changes 0.5 s later: redraw immediately without sampling CPU again.
        mouse_script
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Battery(
                Battery::new(60, false).unwrap(),
            ))));
        harness.turn_at(Duration::from_millis(1500));
        assert_eq!(harness.telemetry_calls(), 1);
        assert_eq!(oled.frames().len(), 2);
        assert_eq!(
            wait_timeouts(&harness).last().copied(),
            Some(Some(Duration::from_millis(1500)))
        );

        // At t = 3.0 s (2 s after the first sample), telemetry is read again.
        harness.turn_at(Duration::from_secs(3));
        assert_eq!(harness.telemetry_calls(), 2);
    }

    #[test]
    fn oled_cpu_baseline_schedules_first_refresh_after_two_seconds() {
        let dir = TempDir::new("oled-cpu-warmup");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        // First sample has no CPU percent yet (only stored the baseline).
        harness.set_telemetry(WorkerTelemetrySample::default());
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms10000,
                    vec![crate::oled::OledMetric::CpuLoad],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(oled.frames().len(), 1);
        // First follow-up is after 2 s instead of waiting the full 10 s.
        assert_eq!(wait_timeouts(&harness), [Some(Duration::from_secs(2))]);

        // Once CPU percent is available, subsequent refreshes use the 10 s interval.
        harness.set_telemetry(WorkerTelemetrySample {
            cpu_load_percent: Some(44),
            ..WorkerTelemetrySample::default()
        });
        harness.turn_at(Duration::from_secs(3));
        assert_eq!(oled.frames().len(), 2);
        assert_eq!(
            wait_timeouts(&harness).last().copied(),
            Some(Some(Duration::from_secs(10)))
        );
    }

    #[test]
    fn oled_clears_when_config_change_and_disable_arrive_in_one_turn() {
        let dir = TempDir::new("oled-change-then-disable");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.set_telemetry(WorkerTelemetrySample {
            ram_percent: Some(42),
            ..WorkerTelemetrySample::default()
        });
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        harness.will_find(vec![keyboard]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![crate::oled::OledMetric::RamUsage],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(oled.frames().len(), 1);
        assert_eq!(oled.clears(), 0);

        // User changes the interval (which clears `oled_last_frame` to force a
        // redraw) and immediately turns live stats off before the next turn.
        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms5000,
                    vec![crate::oled::OledMetric::RamUsage],
                ),
            ))
            .unwrap();
        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::default(),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(2));

        assert_eq!(oled.clears(), 1);
        assert_eq!(wait_timeouts(&harness).last().copied(), Some(None));
    }

    /// A write-only keyboard whose `read()` returns `Ok(None)` for lighting and brightness.
    struct WriteOnlyLightingKeyboard {
        info: DeviceInfo,
        applied: Arc<Mutex<Vec<Setting>>>,
    }

    impl WriteOnlyLightingKeyboard {
        fn boxed() -> (Box<dyn Device + Send>, Arc<Mutex<Vec<Setting>>>) {
            let applied = Arc::new(Mutex::new(Vec::new()));
            let device = Self {
                info: DeviceInfo {
                    vendor_id: 0x1038,
                    product_id: 0x1610,
                    name: "Apex Pro".to_owned(),
                    kind: DeviceKind::Keyboard,
                },
                applied: Arc::clone(&applied),
            };
            (Box::new(device), applied)
        }
    }

    impl Device for WriteOnlyLightingKeyboard {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[SettingKind::Brightness, SettingKind::Lighting]
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            self.applied.lock().unwrap().push(setting);
            Ok(())
        }

        fn connection(&self) -> Connection {
            Connection::Wired
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Ok(Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: false,
                oled: None,
                lighting: Some(LightingCapabilities {
                    static_color: true,
                    onboard: true,
                    brightness: mygearpanel_core::BrightnessControl::StaticColorOnly,
                    stored: None,
                }),
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            })
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            match kind {
                SettingKind::Lighting | SettingKind::Brightness => Ok(None),
                other => Err(Error::UnsupportedSetting(other)),
            }
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            Ok(None)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }
    }

    #[test]
    fn write_only_setting_read_none_leaves_device_and_store_untouched() {
        let dir = TempDir::new("write-only-lighting");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let (keyboard, applied) = WriteOnlyLightingKeyboard::boxed();
        harness.will_find(vec![keyboard]);

        harness.worker.start(harness.start);

        assert!(applied.lock().unwrap().is_empty());
        assert!(harness.worker.save_due.is_none());
        assert!(
            !harness
                .messages
                .lock()
                .unwrap()
                .iter()
                .any(|msg| matches!(msg, Msg::ApplyFailed(_)))
        );
        harness.worker.finish();
        assert_eq!(
            SettingsStore::load(&dir.file()).content,
            SettingsStore::default()
        );
        assert_eq!(harness.last_views()[0].settings, Vec::new());
    }

    #[test]
    fn write_only_lighting_is_saved_and_restored_in_supported_order() {
        let dir = TempDir::new("write-only-restore");
        let mut store = SettingsStore::default();
        let brightness = Setting::Brightness(mygearpanel_core::Brightness::new(50).unwrap());
        let lighting = Setting::Lighting(Lighting::Static(mygearpanel_core::RgbColor::new(
            0x00, 0xCC, 0xFF,
        )));
        store.set(OLED_KEY, lighting, None);
        store.set(OLED_KEY, brightness, None);
        let mut harness = Harness::new(&dir.file(), store);
        let (keyboard, applied) = WriteOnlyLightingKeyboard::boxed();
        harness.will_find(vec![keyboard]);

        harness.worker.start(harness.start);

        assert_eq!(*applied.lock().unwrap(), vec![brightness, lighting]);
    }

    #[test]
    fn steelseries_gg_exit_reapplies_saved_lighting_settings() {
        let dir = TempDir::new("steelseries-gg-exit-sync");
        let mut store = SettingsStore::default();
        let brightness = Setting::Brightness(mygearpanel_core::Brightness::new(60).unwrap());
        let lighting = Setting::Lighting(Lighting::Static(mygearpanel_core::RgbColor::new(
            0xFF, 0x33, 0x00,
        )));
        store.set(OLED_KEY, brightness, None);
        store.set(OLED_KEY, lighting, None);
        let mut harness = Harness::new(&dir.file(), store);
        harness.steelseries_gg.store(true, Ordering::SeqCst);
        let (keyboard, applied) = WriteOnlyLightingKeyboard::boxed();
        harness.will_find(vec![keyboard]);

        harness.worker.start(harness.start);
        assert_eq!(*applied.lock().unwrap(), vec![brightness, lighting]);
        applied.lock().unwrap().clear();

        harness.steelseries_gg_exits();
        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(1));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        assert_eq!(*applied.lock().unwrap(), vec![brightness, lighting]);
    }

    #[test]
    fn session_resume_reapplies_saved_lighting_and_leaves_unsaved_untouched() {
        let dir = TempDir::new("session-resume-lighting");
        let mut store = SettingsStore::default();
        let brightness = Setting::Brightness(mygearpanel_core::Brightness::new(75).unwrap());
        let lighting = Setting::Lighting(Lighting::Static(mygearpanel_core::RgbColor::new(
            0x00, 0xAA, 0xFF,
        )));
        store.set(OLED_KEY, brightness, None);
        store.set(OLED_KEY, lighting, None);
        let mut harness = Harness::new(&dir.file(), store);
        let (keyboard, applied) = WriteOnlyLightingKeyboard::boxed();
        harness.will_find(vec![keyboard]);

        harness.worker.start(harness.start);
        assert_eq!(*applied.lock().unwrap(), vec![brightness, lighting]);
        applied.lock().unwrap().clear();

        harness
            .commands
            .send(Command::SetSession(SessionState::Locked))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        assert!(applied.lock().unwrap().is_empty());

        harness
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        harness.turn_at(Duration::from_secs(2));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        assert_eq!(*applied.lock().unwrap(), vec![brightness, lighting]);

        // Without saved lighting, resuming leaves the keyboard untouched.
        let fresh_dir = TempDir::new("session-resume-lighting-fresh");
        let mut fresh = Harness::new(&fresh_dir.file(), SettingsStore::default());
        let (fresh_keyboard, fresh_applied) = WriteOnlyLightingKeyboard::boxed();
        fresh.will_find(vec![fresh_keyboard]);
        fresh.worker.start(fresh.start);
        fresh
            .commands
            .send(Command::SetSession(SessionState::Locked))
            .unwrap();
        fresh.turn_at(Duration::from_secs(1));
        fresh
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        fresh.turn_at(Duration::from_secs(2));
        assert!(fresh_applied.lock().unwrap().is_empty());
    }

    /// Device key of the simulated headset.
    const HEADSET_KEY: DeviceKey = DeviceKey::new(0x10F5, 0x2287);

    /// The handle the fake Swarm II watch returns.
    const SWARM_HANDLE: WaitHandle = WaitHandle(103);

    /// What a [`FakeHeadset`] is and was asked, shared with the test.
    #[derive(Default)]
    struct HeadsetState {
        /// Every question and every change, oldest first.
        calls: Vec<String>,
        /// Whether it is switched off.
        off: bool,
        /// Whether its transmitter was unplugged.
        unplugged: bool,
        battery: u8,
        monitoring: u8,
        /// How often its changes were collected.
        collected: u32,
        /// Its spare battery; `None`: it does not answer that.
        spare_battery: Option<SpareBattery>,
        /// How often it was asked for that.
        spare_asked: u32,
        /// Whether it should be read again then.
        outdated: bool,
        /// Runs during every question.
        during_call: Option<Box<dyn FnMut() + Send>>,
        /// Live events returned by [`FakeHeadset::poll_event`], oldest first.
        events: VecDeque<DeviceEvent>,
    }

    /// A headset that keeps its settings and must be asked.
    struct FakeHeadset {
        info: DeviceInfo,
        state: Arc<Mutex<HeadsetState>>,
    }

    impl FakeHeadset {
        fn boxed() -> (Box<dyn Device + Send>, Arc<Mutex<HeadsetState>>) {
            let state = Arc::new(Mutex::new(HeadsetState {
                battery: 90,
                ..HeadsetState::default()
            }));
            let headset = Self {
                info: DeviceInfo {
                    vendor_id: 0x10F5,
                    product_id: 0x2287,
                    name: "Stealth Pro II".to_owned(),
                    kind: DeviceKind::Headset,
                },
                state: Arc::clone(&state),
            };
            (Box::new(headset), state)
        }

        fn call(
            &self,
            name: &str,
        ) -> mygearpanel_core::Result<std::sync::MutexGuard<'_, HeadsetState>> {
            let mut state = self.state.lock().unwrap();
            state.calls.push(name.to_owned());
            if let Some(during_call) = state.during_call.as_mut() {
                during_call();
            }
            if state.off {
                return Err(Error::Timeout);
            }
            Ok(state)
        }
    }

    impl Device for FakeHeadset {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            const KINDS: [SettingKind; 1] =
                [SettingKind::Headset(HeadsetSettingKind::MicMonitoring)];
            &KINDS
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            let mut state = self.call("apply")?;
            if let Setting::Headset(HeadsetSetting::MicMonitoring(level)) = setting {
                state.monitoring = level.get();
            }
            Ok(())
        }

        fn connection(&self) -> Connection {
            Connection::Wireless
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Ok(Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: true,
                oled: None,
                lighting: None,
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            })
        }

        fn read(&mut self, _kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            Ok(Some(monitoring(self.state.lock().unwrap().monitoring)))
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            let state = self.call("battery")?;
            Battery::new(state.battery, false).map(Some)
        }

        fn keeps_settings(&self) -> bool {
            true
        }

        fn must_be_asked(&self) -> bool {
            true
        }

        fn refresh(&mut self) -> mygearpanel_core::Result<()> {
            self.call("refresh").map(|_| ())
        }

        fn spare_battery(&mut self) -> mygearpanel_core::Result<Option<SpareBattery>> {
            let mut state = self.state.lock().unwrap();
            state.spare_asked += 1;
            state.spare_battery.map(Some).ok_or(Error::Timeout)
        }

        fn take_changes(&mut self) -> mygearpanel_core::Result<bool> {
            let mut state = self.state.lock().unwrap();
            state.collected += 1;
            if state.unplugged {
                return Err(Error::Disconnected);
            }
            Ok(state.outdated)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            let mut state = self.state.lock().unwrap();
            if state.unplugged {
                return Err(Error::Disconnected);
            }
            Ok(state.events.pop_front())
        }
    }

    fn monitoring(percent: u8) -> Setting {
        Setting::Headset(HeadsetSetting::MicMonitoring(Level::new(percent).unwrap()))
    }

    fn take_calls(state: &Arc<Mutex<HeadsetState>>) -> Vec<String> {
        mem::take(&mut state.lock().unwrap().calls)
    }

    impl Harness {
        /// Tells the worker what the user sees from its next turn on.
        fn show(&self, shown: Shown) {
            self.commands.send(Command::SetShown(shown)).unwrap();
        }

        /// Tells the worker whose drawing of the display the user sees from
        /// its next turn on.
        fn look_at_oled(&self, device: Option<DeviceKey>) {
            self.commands.send(Command::SetOledInView(device)).unwrap();
        }

        /// Switches the clock on the display of [`FakeOledKeyboard`].
        fn set_clock_on_oled(&self, is_on: bool) {
            let metrics = vec![crate::oled::OledMetric::Clock];
            let config =
                crate::oled::OledConfig::new(is_on, crate::oled::OledInterval::Ms2000, metrics);
            let command = Command::SetOled(OLED_KEY, config);
            self.commands.send(command).unwrap();
        }

        /// Returns the pictures reported for the page so far.
        fn oled_pictures(&self) -> Vec<Option<Vec<u8>>> {
            let messages = self.messages.lock().unwrap();
            let pictures = messages.iter().filter_map(|msg| match msg {
                Msg::OledChanged(picture) => Some(picture.as_ref().map(|it| it.dots.to_vec())),
                _ => None,
            });
            pictures.collect()
        }
    }

    /// Starts a worker with a headset and runs its first turn, at 0.
    fn headset_harness(dir: &TempDir) -> (Harness, Arc<Mutex<HeadsetState>>) {
        let (headset, state) = FakeHeadset::boxed();
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.will_find(vec![headset]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);
        (harness, state)
    }

    #[test]
    fn headset_is_read_on_connect_and_nothing_is_sent_or_saved() {
        let dir = TempDir::new("headset-connect");
        let (mut harness, state) = headset_harness(&dir);

        let view = harness.last_view_for(HEADSET_KEY).unwrap();

        assert_eq!(take_calls(&state), ["battery", "refresh"]);
        assert_eq!(view.connection, Some(Connection::Wireless));
        assert_eq!(view.battery.map(|battery| battery.percent), Some(90));
        assert_eq!(view.settings, [monitoring(0)]);
        harness.worker.finish();
        assert_eq!(fs::read_to_string(&harness.path).unwrap(), "");
    }

    #[test]
    fn headset_in_between_is_asked_only_for_the_battery() {
        let dir = TempDir::new("headset-battery");
        let (mut harness, state) = headset_harness(&dir);
        take_calls(&state);
        state.lock().unwrap().battery = 89;

        harness.turn_at(
            ASK_BATTERY_EVERY
                .checked_sub(Duration::from_secs(1))
                .unwrap(),
        );
        assert_eq!(take_calls(&state), Vec::<String>::new());
        let timeout = harness
            .worker
            .environment
            .waits
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .timeout;
        assert_eq!(timeout, Some(Duration::from_secs(1)));
        harness.turn_at(ASK_BATTERY_EVERY);

        assert_eq!(take_calls(&state), ["battery"]);
        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.battery.map(|battery| battery.percent), Some(89));
    }

    #[test]
    fn headset_is_read_again_when_the_window_is_shown() {
        let dir = TempDir::new("headset-window");
        let (mut harness, state) = headset_harness(&dir);
        take_calls(&state);
        state.lock().unwrap().monitoring = 30;

        harness.show(Shown::Window);
        harness.turn_at(Duration::from_secs(5));

        assert_eq!(take_calls(&state), ["battery", "refresh"]);
        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.settings, [monitoring(30)]);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn headset_is_left_alone_while_the_session_is_locked() {
        let dir = TempDir::new("headset-locked");
        let (mut harness, state) = headset_harness(&dir);
        take_calls(&state);

        harness
            .commands
            .send(Command::SetSession(SessionState::Locked))
            .unwrap();
        harness.turn_at(Duration::from_secs(5));
        harness.turn_at(ASK_BATTERY_EVERY * 3);
        assert_eq!(take_calls(&state), Vec::<String>::new());
        let timeout = harness
            .worker
            .environment
            .waits
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .timeout;
        assert_eq!(timeout, None, "nothing wakes the worker");
        harness
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        harness.turn_at(ASK_BATTERY_EVERY * 3);

        assert_eq!(take_calls(&state), ["battery", "refresh"]);
    }

    #[test]
    fn headset_is_left_alone_while_its_vendor_app_runs() {
        let dir = TempDir::new("headset-vendor-app");
        let (mut harness, state) = headset_harness(&dir);
        take_calls(&state);

        // Nothing tells that it started: the next question finds out.
        harness.swarm.store(true, Ordering::SeqCst);
        harness.turn_at(ASK_BATTERY_EVERY);
        harness.turn_at(ASK_BATTERY_EVERY * 3);
        harness
            .commands
            .send(Command::Apply(HEADSET_KEY, monitoring(30)))
            .unwrap();
        harness.turn_at(ASK_BATTERY_EVERY * 3);
        assert_eq!(take_calls(&state), Vec::<String>::new());
        assert_eq!(harness.last_view_for(HEADSET_KEY).unwrap().connection, None);

        harness.swarm.store(false, Ordering::SeqCst);
        *harness.signalled.lock().unwrap() = vec![SWARM_HANDLE];
        harness.turn_at(ASK_BATTERY_EVERY * 4);
        harness.turn_at(ASK_BATTERY_EVERY * 4);

        assert_eq!(take_calls(&state), ["battery", "refresh"]);
        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.connection, Some(Connection::Wireless));
    }

    #[test]
    fn headset_found_while_its_vendor_app_runs_is_listed_but_not_asked() {
        let dir = TempDir::new("headset-vendor-app-first");
        let (headset, state) = FakeHeadset::boxed();
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.will_find(vec![headset]);
        harness.swarm.store(true, Ordering::SeqCst);

        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);

        assert_eq!(take_calls(&state), Vec::<String>::new());
        assert_eq!(harness.last_view_for(HEADSET_KEY).unwrap().connection, None);
    }

    #[test]
    fn headset_switched_off_is_not_connected_until_it_answers() {
        let dir = TempDir::new("headset-off");
        let (mut harness, state) = headset_harness(&dir);
        take_calls(&state);

        state.lock().unwrap().off = true;
        harness.turn_at(ASK_BATTERY_EVERY);
        // Asked twice, as one answer can get lost.
        assert_eq!(take_calls(&state), ["battery", "battery"]);
        assert_eq!(harness.last_view_for(HEADSET_KEY).unwrap().connection, None);
        harness.turn_at(ASK_BATTERY_EVERY * 2);
        assert_eq!(take_calls(&state), ["battery"]);
        state.lock().unwrap().off = false;
        harness.turn_at(ASK_BATTERY_EVERY * 3);

        assert_eq!(take_calls(&state), ["battery", "refresh"]);
        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.connection, Some(Connection::Wireless));
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1, "no rescans");
    }

    #[test]
    fn headset_switched_on_while_its_page_is_shown_is_noticed_at_once() {
        let dir = TempDir::new("headset-on");
        let (mut harness, state) = headset_harness(&dir);
        state.lock().unwrap().off = true;
        harness.show(Shown::Device(HEADSET_KEY));
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(harness.last_view_for(HEADSET_KEY).unwrap().connection, None);

        state.lock().unwrap().off = false;
        harness.turn_at(Duration::from_secs(1) + ASK_SHOWN_DEVICE_EVERY);

        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.connection, Some(Connection::Wireless));
    }

    #[test]
    fn headset_is_asked_as_often_as_the_user_can_see_it() {
        let dir = TempDir::new("headset-shown");
        let (mut harness, state) = headset_harness(&dir);
        let mut at = Duration::ZERO;

        for (shown, every) in [
            (Shown::Device(HEADSET_KEY), ASK_SHOWN_DEVICE_EVERY),
            (Shown::Window, ASK_WHILE_WINDOW_SHOWN_EVERY),
            (Shown::Device(KEY), ASK_WHILE_WINDOW_SHOWN_EVERY),
            (Shown::Nothing, ASK_BATTERY_EVERY),
        ] {
            harness.show(shown);
            harness.turn_at(at);
            take_calls(&state);

            harness.turn_at(at + every.checked_sub(Duration::from_millis(1)).unwrap());
            assert_eq!(take_calls(&state), Vec::<String>::new(), "{shown:?}");
            at += every;
            harness.turn_at(at);
            assert_eq!(take_calls(&state), ["battery"], "{shown:?}");
        }
    }

    fn spare(percent: u8) -> Option<SpareBattery> {
        Level::new(percent).map(SpareBattery::Charge)
    }

    #[test]
    fn spare_battery_is_read_only_while_the_page_of_the_headset_is_shown() {
        let dir = TempDir::new("headset-spare");
        let (mut harness, state) = headset_harness(&dir);
        state.lock().unwrap().spare_battery = spare(85);
        let mut at = Duration::from_secs(1);
        for shown in [Shown::Window, Shown::Device(KEY), Shown::Nothing] {
            harness.show(shown);
            harness.turn_at(at);
            at += ASK_BATTERY_EVERY;
            harness.turn_at(at);
        }
        assert_eq!(state.lock().unwrap().spare_asked, 0);

        harness.show(Shown::Device(HEADSET_KEY));
        harness.turn_at(at);
        let first = harness.last_view_for(HEADSET_KEY).unwrap().spare_battery;
        state.lock().unwrap().spare_battery = spare(86);
        harness.turn_at(at + ASK_SHOWN_DEVICE_EVERY);

        assert_eq!(first, spare(85));
        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.spare_battery, spare(86));
        assert_eq!(state.lock().unwrap().spare_asked, 2);
    }

    #[test]
    fn spare_battery_goes_without_an_answer_or_when_the_headset_is_away() {
        let dir = TempDir::new("headset-spare-away");
        let (mut harness, state) = headset_harness(&dir);
        state.lock().unwrap().spare_battery = spare(85);
        harness.show(Shown::Device(HEADSET_KEY));
        let mut at = Duration::from_secs(1);
        harness.turn_at(at);

        state.lock().unwrap().spare_battery = None;
        at += ASK_SHOWN_DEVICE_EVERY;
        harness.turn_at(at);
        let silent = harness.last_view_for(HEADSET_KEY).unwrap();
        state.lock().unwrap().spare_battery = spare(85);
        at += ASK_SHOWN_DEVICE_EVERY;
        harness.turn_at(at);
        let back = harness.last_view_for(HEADSET_KEY).unwrap();
        state.lock().unwrap().off = true;
        at += ASK_SHOWN_DEVICE_EVERY;
        harness.turn_at(at);
        let away = harness.last_view_for(HEADSET_KEY).unwrap();

        // Only the battery tells whether it is there.
        assert_eq!(silent.connection, Some(Connection::Wireless));
        assert_eq!(silent.spare_battery, None);
        assert_eq!(back.spare_battery, spare(85));
        assert_eq!((away.connection, away.spare_battery), (None, None));
        // Back while another page is shown, it was not asked again.
        state.lock().unwrap().off = false;
        harness.show(Shown::Window);
        harness.turn_at(at + ASK_WHILE_WINDOW_SHOWN_EVERY);
        let returned = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(returned.connection, Some(Connection::Wireless));
        assert_eq!(returned.spare_battery, None);
    }

    #[test]
    fn spare_battery_that_did_not_change_is_not_reported_again() {
        let dir = TempDir::new("headset-spare-same");
        let (mut harness, state) = headset_harness(&dir);
        state.lock().unwrap().spare_battery = spare(85);
        harness.show(Shown::Device(HEADSET_KEY));
        let at = Duration::from_secs(1);
        harness.turn_at(at);
        let count = |harness: &Harness| harness.messages.lock().unwrap().len();
        let before = count(&harness);

        harness.turn_at(at + ASK_SHOWN_DEVICE_EVERY);

        assert_eq!(state.lock().unwrap().spare_asked, 2);
        assert_eq!(count(&harness), before);
    }

    #[test]
    fn headset_change_appears_on_its_page_without_a_question() {
        let dir = TempDir::new("headset-change");
        let (mut harness, state) = headset_harness(&dir);
        harness.show(Shown::Device(HEADSET_KEY));
        harness.turn_at(Duration::from_secs(1));
        take_calls(&state);
        state.lock().unwrap().monitoring = 30;
        let checks = harness.g_hub_checks();

        harness.turn_at(Duration::from_secs(1) + COLLECT_CHANGES_EVERY);

        // Looking for the vendor app costs much more than collecting.
        assert_eq!(harness.g_hub_checks(), checks);
        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.settings, [monitoring(30)]);
        assert_eq!(take_calls(&state), Vec::<String>::new());
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&Some(COLLECT_CHANGES_EVERY))
        );
    }

    #[test]
    fn headset_that_answers_another_program_is_left_alone() {
        let dir = TempDir::new("headset-shared");
        let (mut harness, state) = headset_harness(&dir);
        harness.show(Shown::Device(KEY));
        let asked = Duration::from_secs(1);
        harness.turn_at(asked);
        take_calls(&state);
        harness.swarm.store(true, Ordering::SeqCst);
        state.lock().unwrap().outdated = true;

        // Nothing more is taken from the other program until it is looked for.
        for halves in 1..=6 {
            harness.turn_at(asked + COLLECT_CHANGES_EVERY * halves);
        }

        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.connection, None);
        assert_eq!(take_calls(&state), Vec::<String>::new());
        assert_eq!(state.lock().unwrap().collected, 1);
    }

    #[test]
    fn headset_with_missed_values_is_read_again_but_not_all_the_time() {
        let dir = TempDir::new("headset-read-again");
        let (mut harness, state) = headset_harness(&dir);
        harness.show(Shown::Device(KEY));
        harness.turn_at(Duration::from_secs(1));
        take_calls(&state);
        state.lock().unwrap().outdated = true;

        for halves in 1..=12 {
            harness.turn_at(Duration::from_secs(1) + COLLECT_CHANGES_EVERY * halves);
        }

        assert_eq!(
            take_calls(&state),
            ["battery", "refresh", "battery", "refresh"]
        );
    }

    #[test]
    fn headset_is_read_when_the_window_opens_on_another_page_in_the_same_turn() {
        let dir = TempDir::new("headset-shown-twice");
        let (mut harness, state) = headset_harness(&dir);
        take_calls(&state);

        harness.show(Shown::Window);
        harness.show(Shown::Device(KEY));
        harness.turn_at(Duration::from_secs(1));

        assert_eq!(take_calls(&state), ["battery", "refresh"]);
    }

    #[test]
    fn headset_changes_are_collected_only_while_the_window_is_shown_and_it_is_on() {
        let dir = TempDir::new("headset-collect");
        let (mut harness, state) = headset_harness(&dir);
        let mut at = Duration::from_secs(1);
        let mut collected = |harness: &mut Harness| {
            harness.turn_at(at);
            state.lock().unwrap().collected = 0;
            for _ in 0..4 {
                at += COLLECT_CHANGES_EVERY;
                harness.turn_at(at);
            }
            state.lock().unwrap().collected
        };

        for (shown, times) in [
            (Shown::Device(HEADSET_KEY), 4),
            (Shown::Device(KEY), 4),
            (Shown::Window, 4),
            (Shown::Nothing, 0),
            (Shown::Window, 4),
        ] {
            harness.show(shown);
            assert_eq!(collected(&mut harness), times, "{shown:?}");
        }
        harness.show(Shown::Device(HEADSET_KEY));
        harness
            .commands
            .send(Command::SetSession(SessionState::Locked))
            .unwrap();
        assert_eq!(collected(&mut harness), 0, "locked");
        harness
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        state.lock().unwrap().off = true;
        assert_eq!(collected(&mut harness), 0, "switched off");
        harness.show(Shown::Device(KEY));
        assert_eq!(collected(&mut harness), 0, "switched off, another page");
    }

    #[test]
    fn headset_is_read_when_its_page_is_opened_but_not_when_it_is_left() {
        let dir = TempDir::new("headset-page");
        let (mut harness, state) = headset_harness(&dir);
        harness.show(Shown::Window);
        harness.turn_at(Duration::from_secs(1));
        take_calls(&state);

        harness.show(Shown::Device(HEADSET_KEY));
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(take_calls(&state), ["battery", "refresh"]);
        harness.show(Shown::Window);
        harness.turn_at(Duration::from_secs(3));

        assert_eq!(take_calls(&state), Vec::<String>::new());
    }

    #[test]
    fn headset_is_not_asked_for_its_page_while_the_session_is_locked() {
        let dir = TempDir::new("headset-page-locked");
        let (mut harness, state) = headset_harness(&dir);
        take_calls(&state);
        harness
            .commands
            .send(Command::SetSession(SessionState::Locked))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));

        harness.show(Shown::Device(HEADSET_KEY));
        harness.turn_at(Duration::from_secs(2));
        harness.turn_at(ASK_BATTERY_EVERY);

        assert_eq!(take_calls(&state), Vec::<String>::new());
    }

    #[test]
    fn headset_that_moves_to_its_other_transmitter_stays_one_device() {
        let dir = TempDir::new("headset-moves");
        let (mut harness, state) = headset_harness(&dir);
        let curve = "own".to_owned();
        let store = &mut harness.worker.store;
        store.set_custom_curve(HEADSET_KEY, Equalizer::Game, curve);
        state.lock().unwrap().unplugged = true;
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(harness.last_view_for(HEADSET_KEY).unwrap().connection, None);

        // It is found behind the other one, where it has other values.
        let (headset, state) = FakeHeadset::boxed();
        state.lock().unwrap().monitoring = 40;
        harness.will_find(vec![headset]);
        harness.device_arrives_at(Duration::from_secs(2));

        assert_eq!(harness.worker.slots.len(), 1);
        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.connection, Some(Connection::Wireless));
        assert_eq!(view.settings, [monitoring(40)]);
        assert_eq!(view.custom_curves, [Equalizer::Game]);
    }

    #[test]
    fn headset_whose_transmitter_is_unplugged_is_looked_for_again() {
        let dir = TempDir::new("headset-unplugged");
        let (mut harness, state) = headset_harness(&dir);
        take_calls(&state);

        state.lock().unwrap().unplugged = true;
        harness.turn_at(Duration::from_secs(30));

        assert_eq!(harness.last_view_for(HEADSET_KEY).unwrap().connection, None);
        assert_eq!(take_calls(&state), Vec::<String>::new());
        assert!(harness.worker.slots[0].device.is_none());

        // The question that was planned must not keep the worker awake.
        let waits = wait_timeouts(&harness).len();
        harness.turn_at(ASK_BATTERY_EVERY + Duration::from_secs(1));
        assert!(wait_timeouts(&harness).len() > waits);
        assert_ne!(wait_timeouts(&harness).last(), Some(&Some(Duration::ZERO)));
    }

    #[test]
    fn headset_gets_no_change_while_its_vendor_app_runs() {
        let dir = TempDir::new("headset-apply-vendor-app");
        let (mut harness, state) = headset_harness(&dir);
        take_calls(&state);

        harness.swarm.store(true, Ordering::SeqCst);
        harness
            .commands
            .send(Command::Apply(HEADSET_KEY, monitoring(30)))
            .unwrap();
        harness.turn_at(Duration::from_secs(5));

        assert_eq!(take_calls(&state), Vec::<String>::new());
        assert_eq!(harness.last_view_for(HEADSET_KEY).unwrap().connection, None);
    }

    #[test]
    fn change_of_a_mouse_is_on_disk_before_a_headset_is_asked() {
        let dir = TempDir::new("headset-save-first");
        let (mouse, _script) =
            ScriptedDevice::boxed(Connection::Wireless, &[Setting::Dpi(dpi(800))]);
        let (headset, state) = FakeHeadset::boxed();
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.will_find(vec![mouse, headset]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);
        harness.turn_at(SAVE_DELAY);
        let path = harness.path.clone();
        let on_disk = Arc::new(Mutex::new(None));
        let seen = Arc::clone(&on_disk);
        state.lock().unwrap().during_call = Some(Box::new(move || {
            let store = SettingsStore::load(&path).content;
            *seen.lock().unwrap() = store.get(KEY, SettingKind::Dpi, None);
        }));

        harness.apply(Setting::Dpi(dpi(1600)));
        harness.turn_at(ASK_BATTERY_EVERY);

        assert_eq!(*on_disk.lock().unwrap(), Some(Setting::Dpi(dpi(1600))));
    }

    #[test]
    fn oled_batteries_keep_device_icon_and_index_while_another_device_sleeps() {
        let dir = TempDir::new("headset-oled-battery");
        let (mouse, _script) = ScriptedDevice::boxed(Connection::Wireless, &[]);
        let (mut harness, _state) = headset_harness(&dir);
        assert_eq!(
            harness.worker.oled_batteries(),
            vec![OledBattery {
                kind: mygearpanel_core::DeviceKind::Headset,
                same_kind_index: None,
                percent: 90,
            }],
            "the only battery device has its own icon too"
        );

        harness.will_find(vec![mouse]);
        harness.device_arrives_at(Duration::from_secs(5));
        assert_eq!(
            harness.worker.oled_batteries(),
            vec![
                OledBattery {
                    kind: mygearpanel_core::DeviceKind::Headset,
                    same_kind_index: None,
                    percent: 90,
                },
                OledBattery {
                    kind: mygearpanel_core::DeviceKind::Mouse,
                    same_kind_index: None,
                    percent: 80,
                },
            ]
        );
        // When the mouse falls asleep, the headset keeps its device icon.
        harness.worker.mark_disconnected(1);
        assert_eq!(
            harness.worker.oled_batteries(),
            vec![OledBattery {
                kind: mygearpanel_core::DeviceKind::Headset,
                same_kind_index: None,
                percent: 90,
            }]
        );

        // With a second mouse known, sleeping mouse 1 keeps mouse 2 numbered 2.
        let (second_mouse, _script2) =
            ScriptedDevice::boxed_with_id(0x40AA, Connection::Wireless, &[]);
        harness.will_find(vec![second_mouse]);
        harness.device_arrives_at(Duration::from_secs(10));
        assert_eq!(
            harness.worker.oled_batteries(),
            vec![
                OledBattery {
                    kind: mygearpanel_core::DeviceKind::Headset,
                    same_kind_index: None,
                    percent: 90,
                },
                OledBattery {
                    kind: mygearpanel_core::DeviceKind::Mouse,
                    same_kind_index: Some(2),
                    percent: 80,
                },
            ]
        );
    }

    #[test]
    fn oled_battery_cycles_when_two_devices_connected_and_pauses_on_media_or_lock() {
        let dir = TempDir::new("oled-battery-cycle");
        let (mouse, _script) = ScriptedDevice::boxed(Connection::Wireless, &[]);
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        let (mut harness, _state) = headset_harness(&dir);
        harness.will_find(vec![mouse, keyboard]);
        harness.device_arrives_at(Duration::from_secs(1));

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![
                        crate::oled::OledMetric::DeviceBattery,
                        crate::oled::OledMetric::NowPlaying,
                    ],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(oled.frames().len(), 1);
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&Some(OLED_BATTERY_CYCLE_INTERVAL))
        );

        // After 5 s it advances to the second device and draws a different frame.
        harness.turn_at(Duration::from_secs(7));
        assert_eq!(oled.frames().len(), 2);
        assert_ne!(oled.frames()[0], oled.frames()[1]);

        // While a media track is shown on this OLED, battery cycling stops so
        // no 5 s timer wakes the worker for nothing.
        harness.worker.environment.media_track = Some(OledNowPlaying {
            title: "Short".to_owned(),
            artist: "Artist".to_owned(),
            state: crate::oled::OledPlaybackState::Playing,
        });
        harness.turn_at(Duration::from_secs(8));
        assert_eq!(harness.worker.oled_battery_cycle_due, None);
        assert!(!harness.worker.oled_battery_cycle_wakes);

        // When media stops, battery cycling resumes; locking clears it again.
        harness.worker.environment.media_track = None;
        harness.turn_at(Duration::from_secs(9));
        assert!(harness.worker.oled_battery_cycle_due.is_some());

        harness
            .commands
            .send(Command::SetSession(SessionState::Locked))
            .unwrap();
        harness.turn_at(Duration::from_secs(10));
        assert_eq!(harness.worker.oled_battery_cycle_due, None);

        // Disconnecting the mouse drops back to 1 connected battery device with
        // no cycling timer.
        harness
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        harness.worker.mark_disconnected(1);
        harness.turn_at(Duration::from_secs(11));
        assert_eq!(harness.worker.oled_battery_cycle_due, None);
    }

    #[test]
    fn oled_battery_cycle_reuses_polled_wakeup_without_extra_timer() {
        let dir = TempDir::new("oled-battery-cycle-polled");
        let (mouse, _script) = ScriptedDevice::boxed(Connection::Wireless, &[]);
        let (keyboard, oled) = FakeOledKeyboard::boxed();
        let (mut harness, _state) = headset_harness(&dir);
        harness.set_telemetry(WorkerTelemetrySample {
            cpu_load_percent: Some(25),
            ..WorkerTelemetrySample::default()
        });
        harness.will_find(vec![mouse, keyboard]);
        harness.device_arrives_at(Duration::from_secs(1));

        harness
            .commands
            .send(Command::SetOled(
                OLED_KEY,
                crate::oled::OledConfig::new(
                    true,
                    crate::oled::OledInterval::Ms2000,
                    vec![
                        crate::oled::OledMetric::DeviceBattery,
                        crate::oled::OledMetric::CpuLoad,
                    ],
                ),
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(2));
        assert!(!harness.worker.oled_battery_cycle_wakes);
        assert_eq!(
            wait_timeouts(&harness).last(),
            Some(&Some(Duration::from_secs(2)))
        );
        let initial_frames = oled.frames().len();

        harness.turn_at(Duration::from_secs(4));
        harness.turn_at(Duration::from_secs(6));
        harness.turn_at(Duration::from_secs(8));
        assert!(oled.frames().len() > initial_frames);
        assert!(!harness.worker.oled_battery_cycle_wakes);
    }

    #[test]
    fn headset_takes_a_change_that_is_shown_but_not_saved() {
        let dir = TempDir::new("headset-apply");
        let (mut harness, state) = headset_harness(&dir);
        take_calls(&state);

        harness
            .commands
            .send(Command::Apply(HEADSET_KEY, monitoring(30)))
            .unwrap();
        harness.turn_at(Duration::from_secs(5));
        let last = harness.messages.lock().unwrap().last().cloned();
        harness.worker.finish();

        // After the report of its values, so the page never shows the old one.
        assert_eq!(last, Some(Msg::SettingTaken(HEADSET_KEY, monitoring(30))));
        assert_eq!(take_calls(&state), ["apply"]);
        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.settings, [monitoring(30)]);
        assert_eq!(fs::read_to_string(&harness.path).unwrap(), "");
    }

    /// Device key of the fake keyboard that keeps its settings.
    const KEPT_KEY: DeviceKey = DeviceKey::new(0x1B1C, 0x1B7D);

    /// The handle the fake iCUE watch returns.
    const ICUE_HANDLE: WaitHandle = WaitHandle(103);

    #[derive(Default)]
    #[expect(
        clippy::struct_excessive_bools,
        reason = "independent faults, set by the tests"
    )]
    struct KeptState {
        /// The version of its firmware, and how often that was read; `None`: its driver tells
        /// none.
        firmware: Option<&'static str>,
        firmware_reads: usize,
        brightness: u8,
        rate: Option<PollingRate>,
        /// Whether it left the bus.
        gone: bool,
        /// How many reads get no answer.
        silent_reads: u32,
        /// How many replies to another program wait.
        foreign: u32,
        applied: Vec<Setting>,
        reads: u32,
        /// The calls that concern the control, in order.
        control: Vec<&'static str>,
        /// The picture shown last.
        frame: Option<LightFrame>,
        /// Errors of the next `start` calls; success after them.
        start_errors: VecDeque<Error>,
        /// Whether the keyboard took its control back.
        control_lost: bool,
        /// What the user does with the keys and the wheel.
        inputs: VecDeque<InputEvent>,
        /// The typing keys that are down.
        down: Vec<PartId>,
        /// The keys that do not type, once told.
        taken: Option<Vec<PartId>>,
        /// Whether it reports the keys that type.
        is_watched: bool,
        /// The typing keys whose release it reports.
        watched_releases: Vec<PartId>,
        /// How long it needs for a picture.
        show_time: Duration,
        /// How every `show` fails but the first one after a start.
        moving_error: Option<fn() -> Error>,
        /// How often the control was taken or tried to be.
        starts: usize,
        /// Whether a picture was shown since the start.
        has_shown: bool,
        /// How every `stop` fails.
        stop_error: Option<fn() -> Error>,
        /// Errors of the next `show` calls; success after them.
        show_errors: VecDeque<Error>,
        /// The shortcuts that do not work, once told.
        locked: Option<Vec<Shortcut>>,
        /// Whether it knows no lock.
        refuses_lock: bool,
        /// Whether it types every key itself.
        refuses_keys: bool,
        /// How many of the next `take_keys` work without an answer.
        late_keys: u32,
        /// What a program can run on it; everything if `None`.
        can: Option<ControlCapabilities>,
        /// Whether it stays in the control of the computer without a sign of life.
        needs_no_sign_of_life: bool,
        /// Whether its driver does not know where the keys are.
        has_no_layout: bool,
    }

    impl KeptState {
        /// What a program can run on the K100 RGB.
        const EVERYTHING: ControlCapabilities = ControlCapabilities {
            typing: true,
            keys: true,
            fixed_keys: true,
            shortcut_lock: true,
        };

        fn can(&self) -> ControlCapabilities {
            self.can.unwrap_or(Self::EVERYTHING)
        }

        /// Writes `call` down if the keyboard did not say that it can do that.
        fn note_unless(&mut self, can: bool, call: &'static str) {
            if !can {
                self.control.push(call);
            }
        }
    }

    /// How often the fake keyboard must hear from the computer.
    const SIGN_OF_LIFE: Duration = Duration::from_secs(50);

    /// A keyboard that keeps its settings and is left alone while iCUE runs.
    struct FakeKeptKeyboard {
        info: DeviceInfo,
        state: Arc<Mutex<KeptState>>,
    }

    fn kept_keyboard(state: &Arc<Mutex<KeptState>>) -> Box<dyn Device + Send> {
        Box::new(FakeKeptKeyboard {
            info: DeviceInfo {
                vendor_id: 0x1B1C,
                product_id: 0x1B7D,
                name: "K100 RGB".to_owned(),
                kind: DeviceKind::Keyboard,
            },
            state: Arc::clone(state),
        })
    }

    impl Device for FakeKeptKeyboard {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[SettingKind::PollingRate, SettingKind::Brightness]
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            state.applied.push(setting);
            match setting {
                Setting::Brightness(brightness) => state.brightness = brightness.get(),
                // Like the real one, it leaves the bus.
                Setting::PollingRate(rate) => {
                    state.rate = Some(rate);
                    state.gone = true;
                }
                _ => {}
            }
            Ok(())
        }

        fn connection(&self) -> Connection {
            Connection::Wired
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Ok(Capabilities {
                dpi: None,
                polling_rates: PollingRate::ALL.to_vec(),
                battery: false,
                oled: None,
                lighting: Some(LightingCapabilities {
                    static_color: false,
                    onboard: false,
                    brightness: mygearpanel_core::BrightnessControl::Independent,
                    stored: None,
                }),
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            })
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            let mut state = self.state.lock().unwrap();
            state.reads += 1;
            if state.gone {
                return Err(Error::Disconnected);
            }
            if state.silent_reads > 0 {
                state.silent_reads -= 1;
                return Err(Error::Timeout);
            }
            Ok(match kind {
                SettingKind::PollingRate => state.rate.map(Setting::PollingRate),
                _ => Some(brightness(state.brightness)),
            })
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            Ok(None)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            let mut state = self.state.lock().unwrap();
            if state.gone {
                return Err(Error::Disconnected);
            }
            if state.foreign > 0 {
                state.foreign -= 1;
                return Ok(Some(DeviceEvent::OtherProgram));
            }
            Ok(state.inputs.pop_front().map(DeviceEvent::Input))
        }

        fn tells_firmware(&self) -> bool {
            self.state.lock().unwrap().firmware.is_some()
        }

        fn firmware(&mut self) -> mygearpanel_core::Result<Vec<FirmwareVersion>> {
            let mut state = self.state.lock().unwrap();
            state.firmware_reads += 1;
            let version = state.firmware.map(|version| FirmwareVersion {
                part: FirmwarePart::Device,
                version: version.to_owned(),
            });
            Ok(version.into_iter().collect())
        }

        fn keeps_settings(&self) -> bool {
            true
        }

        fn keyboard_layout(&self) -> Option<&'static KeyboardLayout> {
            let has_layout = !self.state.lock().unwrap().has_no_layout;
            has_layout.then_some(&mygearpanel_devices::K100_LAYOUT)
        }

        fn computer_control(&mut self) -> Option<&mut dyn ComputerControl> {
            Some(self)
        }
    }

    impl ComputerControl for FakeKeptKeyboard {
        fn control_capabilities(&self) -> ControlCapabilities {
            self.state.lock().unwrap().can()
        }

        fn keep_alive_every(&self) -> Option<Duration> {
            let state = self.state.lock().unwrap();
            (!state.needs_no_sign_of_life).then_some(SIGN_OF_LIFE)
        }

        fn start(&mut self) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            state.control.push("start");
            state.control_lost = false;
            state.has_shown = false;
            state.starts += 1;
            state.start_errors.pop_front().map_or(Ok(()), Err)
        }

        fn stop(&mut self) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            state.control.push("stop");
            state.is_watched = false;
            state.watched_releases.clear();
            if let Some(error) = state.stop_error {
                return Err(error());
            }
            // It keeps its table: nobody measured that the handover clears it.
            if state.refuses_keys && state.taken.as_ref().is_some_and(|keys| !keys.is_empty()) {
                return Err(Error::Protocol {
                    message: "no such resource".to_owned(),
                });
            }
            state.taken = None;
            Ok(())
        }

        fn keep_alive(&mut self) -> mygearpanel_core::Result<bool> {
            let mut state = self.state.lock().unwrap();
            state.control.push("alive");
            state.is_watched &= !state.control_lost;
            Ok(!state.control_lost)
        }

        fn show(&mut self, frame: &LightFrame) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            state.control.push("show");
            thread::sleep(state.show_time);
            if let Some(error) = state.show_errors.pop_front() {
                return Err(error);
            }
            let has_shown = mem::replace(&mut state.has_shown, true);
            if let Some(error) = state.moving_error
                && has_shown
            {
                return Err(error());
            }
            state.frame = Some(frame.clone());
            Ok(())
        }

        fn take_keys(&mut self, keys: &[PartId]) -> mygearpanel_core::Result<Vec<PartId>> {
            let mut state = self.state.lock().unwrap();
            let can = state.can();
            state.note_unless(can.keys, "take keys");
            if state.late_keys > 0 {
                state.late_keys -= 1;
                state.taken = Some(keys.to_vec());
                return Err(Error::Timeout);
            }
            if state.refuses_keys {
                return Err(Error::Protocol {
                    message: "no such resource".to_owned(),
                });
            }
            let before = state.taken.replace(keys.to_vec()).unwrap_or_default();
            let is_new = |key: &&PartId| keys.contains(key) && !before.contains(key);
            Ok(state.down.iter().filter(is_new).copied().collect())
        }

        fn may_have_silent_keys(&self) -> bool {
            let state = self.state.lock().unwrap();
            state.taken.as_ref().is_some_and(|keys| !keys.is_empty())
        }

        fn watch_typing(&mut self, is_on: bool) {
            let mut state = self.state.lock().unwrap();
            let can = state.can();
            state.note_unless(can.typing, "watch typing");
            state.is_watched = is_on;
        }

        fn watch_releases(&mut self, keys: &[PartId]) {
            let mut state = self.state.lock().unwrap();
            let can = state.can();
            state.note_unless(can.typing, "watch releases");
            state.watched_releases = keys.to_vec();
        }

        fn lock_shortcuts(&mut self, shortcuts: &[Shortcut]) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            let can = state.can();
            state.note_unless(can.shortcut_lock, "lock");
            if state.refuses_lock {
                return Err(Error::Protocol {
                    message: "no such property".to_owned(),
                });
            }
            state.locked = Some(shortcuts.to_vec());
            Ok(())
        }
    }

    fn brightness(percent: u8) -> Setting {
        Setting::Brightness(mygearpanel_core::Brightness::new(percent).unwrap())
    }

    /// Starts a worker with the keyboard, while iCUE runs or not, and runs
    /// its first turn, at 0.
    fn kept_harness(dir: &TempDir, icue: bool) -> (Harness, Arc<Mutex<KeptState>>) {
        kept_harness_with(dir, icue, KeptState::default())
    }

    /// The same without iCUE and with a keyboard that needs no sign of life, on
    /// which a program can run only its lights and what `can` says.
    fn limited_harness(
        dir: &TempDir,
        can: ControlCapabilities,
    ) -> (Harness, Arc<Mutex<KeptState>>) {
        let state = KeptState {
            can: Some(can),
            needs_no_sign_of_life: true,
            ..KeptState::default()
        };
        kept_harness_with(dir, false, state)
    }

    fn kept_harness_with(
        dir: &TempDir,
        icue: bool,
        state: KeptState,
    ) -> (Harness, Arc<Mutex<KeptState>>) {
        let state = Arc::new(Mutex::new(KeptState {
            brightness: 92,
            rate: Some(PollingRate::Hz8000),
            ..state
        }));
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.icue().store(icue, Ordering::SeqCst);
        harness.will_find(vec![kept_keyboard(&state)]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);
        (harness, state)
    }

    impl Harness {
        fn icue(&self) -> &AtomicBool {
            &self.worker.environment.icue
        }

        fn kept_view(&self) -> DeviceView {
            self.last_view_for(KEPT_KEY).unwrap()
        }

        fn apply_to_kept(&self, setting: Setting) {
            self.commands
                .send(Command::Apply(KEPT_KEY, setting))
                .unwrap();
        }
    }

    #[test]
    fn kept_keyboard_is_read_on_connect_and_nothing_is_sent() {
        let dir = TempDir::new("kept-connect");
        let (mut harness, state) = kept_harness(&dir, false);

        let view = harness.kept_view();

        assert!(view.keeps_settings);
        assert_eq!(view.connection, Some(Connection::Wired));
        assert_eq!(
            view.settings,
            [Setting::PollingRate(PollingRate::Hz8000), brightness(92)]
        );
        assert_eq!(state.lock().unwrap().applied, []);
        harness.worker.finish();
        assert_eq!(fs::read_to_string(&harness.path).unwrap(), "");
    }

    #[test]
    fn check_accepts_a_sleep_time_only_for_a_device_that_has_one() {
        let sleep = Setting::Sleep(mygearpanel_core::SleepTime::NEVER);
        let state = Arc::new(Mutex::new(KeptState::default()));
        let capabilities = kept_keyboard(&state).capabilities().unwrap();

        assert!(check(sleep, &capabilities, &[SettingKind::Sleep]).is_ok());
        assert!(matches!(
            check(sleep, &capabilities, &[SettingKind::Brightness]),
            Err(Error::UnsupportedSetting(SettingKind::Sleep))
        ));
        assert_eq!(scope(SettingKind::Sleep, Connection::Wireless), None);
    }

    #[test]
    fn check_accepts_only_a_debounce_level_that_the_device_has() {
        let level = |level| Setting::Debounce(DebounceLevel::new(level).unwrap());
        let kinds = [SettingKind::Debounce];
        let state = Arc::new(Mutex::new(KeptState::default()));
        let mut capabilities = kept_keyboard(&state).capabilities().unwrap();
        let without = check(level(1), &capabilities, &kinds);
        capabilities.debounce_levels = Some(3);

        assert!(matches!(
            without,
            Err(Error::UnsupportedSetting(SettingKind::Debounce))
        ));
        assert!(matches!(
            check(level(1), &capabilities, &[SettingKind::Sleep]),
            Err(Error::UnsupportedSetting(SettingKind::Debounce))
        ));
        assert!(check(level(3), &capabilities, &kinds).is_ok());
        assert!(matches!(
            check(level(4), &capabilities, &kinds),
            Err(Error::InvalidValue {
                setting: SettingKind::Debounce,
                ..
            })
        ));
        assert_eq!(scope(SettingKind::Debounce, Connection::Wireless), None);
    }

    #[test]
    fn check_accepts_only_a_light_that_the_device_offers() {
        let light = |text: &str| Setting::StoredLight(text.parse().unwrap());
        let wave = light("on wave 100 3 right rainbow");
        let state = Arc::new(Mutex::new(KeptState::default()));
        let mut capabilities = kept_keyboard(&state).capabilities().unwrap();
        let without = check(wave, &capabilities, &[SettingKind::StoredLight]);
        capabilities.lighting = capabilities.lighting.map(|caps| LightingCapabilities {
            stored: Some(StoredEffects {
                effects: &[EffectOptions {
                    effect: StoredEffect::Wave,
                    has_speed: true,
                    directions: &[Direction::Right],
                    has_color: true,
                }],
                brightness_step: 20,
                key_colors: false,
            }),
            ..caps
        });

        assert!(matches!(
            without,
            Err(Error::UnsupportedSetting(SettingKind::StoredLight))
        ));
        assert!(matches!(
            check(wave, &capabilities, &[SettingKind::Sleep]),
            Err(Error::UnsupportedSetting(SettingKind::StoredLight))
        ));
        assert!(check(wave, &capabilities, &[SettingKind::StoredLight]).is_ok());
        assert!(matches!(
            check(
                light("on flowing 100 3 right rainbow"),
                &capabilities,
                &[SettingKind::StoredLight]
            ),
            Err(Error::InvalidValue {
                setting: SettingKind::StoredLight,
                ..
            })
        ));
        for connection in [Connection::Wireless, Connection::Wired] {
            assert_eq!(scope(SettingKind::StoredLight, connection), None);
        }
    }

    impl Harness {
        fn set_control(&self, enabled: bool, wheel: WheelAction) {
            self.send_control(ControlConfig {
                source: if enabled { Source::App } else { Source::Device },
                wheel,
                ..ControlConfig::default()
            });
        }

        fn send_control(&self, config: ControlConfig) {
            self.commands
                .send(Command::SetControl(KEPT_KEY, config))
                .unwrap();
        }

        /// Returns what was sent to Windows since the last call.
        fn take_outputs(&mut self) -> Vec<Output> {
            mem::take(&mut self.worker.environment.outputs)
        }
    }

    /// Starts a worker that took the control over the keyboard at one second.
    fn controlled_harness(dir: &TempDir, wheel: WheelAction) -> (Harness, Arc<Mutex<KeptState>>) {
        let (mut harness, state) = kept_harness(dir, false);
        harness.set_control(true, wheel);
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(take_control_calls(&state), ["start", "show"]);
        (harness, state)
    }

    fn take_control_calls(state: &Mutex<KeptState>) -> Vec<&'static str> {
        mem::take(&mut state.lock().unwrap().control)
    }

    /// Puts what the user does into the keyboard and runs a turn at `offset`.
    fn play(
        harness: &mut Harness,
        state: &Mutex<KeptState>,
        inputs: &[InputEvent],
        offset: Duration,
    ) {
        state.lock().unwrap().inputs.extend(inputs);
        harness.turn_at(offset);
    }

    #[test]
    fn control_of_lights_alone_asks_for_nothing_else() {
        let dir = TempDir::new("control-lights");
        let (mut harness, state) = limited_harness(&dir, ControlCapabilities::default());
        harness.send_control(ControlConfig {
            source: Source::App,
            effect: LightEffect {
                kind: EffectKind::KeyGlow,
                ..LightEffect::default()
            },
            indicators: Indicators::default().with(Indicator::CapsLock, true),
            ..ControlConfig::default()
        });

        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(2));

        assert_eq!(take_control_calls(&state), ["start", "show"]);
    }

    #[test]
    fn control_without_a_sign_of_life_sleeps() {
        let dir = TempDir::new("control-sleeps");
        let (mut harness, state) = limited_harness(&dir, ControlCapabilities::default());
        harness.set_control(true, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(take_control_calls(&state), ["start", "show"]);

        assert_eq!(harness.worker.slots[0].work_wakes_at(), None);
        harness.turn_at(Duration::from_secs(3600));

        assert_eq!(take_control_calls(&state), [""; 0]);
    }

    #[test]
    fn recording_on_a_keyboard_without_keys_ends_at_once() {
        let dir = TempDir::new("control-no-keys");
        let (mut harness, state) = limited_harness(&dir, ControlCapabilities::default());
        harness.set_control(true, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(1));
        harness.take_messages();

        start_recording(&mut harness);

        assert_eq!(take_recorded(&harness), ["once quick"]);
        assert_eq!(take_control_calls(&state), ["start", "show"]);
    }

    #[test]
    fn lock_button_locks_nothing_without_a_lock() {
        let dir = TempDir::new("control-no-lock");
        let can = ControlCapabilities {
            shortcut_lock: false,
            ..KeptState::EVERYTHING
        };
        let (mut harness, state) = limited_harness(&dir, can);
        harness.set_control(true, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(1));
        let lock_color = |state: &Mutex<KeptState>| {
            let state = state.lock().unwrap();
            state.frame.as_ref().map(|frame| frame.color(PartId(114)))
        };
        let before = lock_color(&state);

        play(&mut harness, &state, &LOCK_PRESS, Duration::from_secs(2));

        assert!(!harness.worker.slots[0].controlled.is_locked());
        assert!(!harness.worker.events_waiting, "nothing is left to do");
        harness.turn_at(Duration::from_millis(2100));
        assert!(before.is_some());
        assert_eq!(lock_color(&state), before);
        assert_eq!(take_control_calls(&state), ["start", "show"]);
    }

    #[test]
    fn control_is_not_taken_unless_the_user_wants_it() {
        let dir = TempDir::new("control-off");
        let (mut harness, state) = kept_harness(&dir, false);

        play(
            &mut harness,
            &state,
            &[InputEvent::Down(PartId(131)), InputEvent::Wheel(1)],
            Duration::from_secs(1),
        );
        harness.turn_at(Duration::from_secs(100));

        assert_eq!(take_control_calls(&state), [""; 0]);
        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn control_shows_a_color_only_when_it_changes() {
        let dir = TempDir::new("control-color");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let red = RgbColor::new(255, 0, 0);

        harness.turn_at(Duration::from_secs(2));
        assert_eq!(take_control_calls(&state), [""; 0]);
        let config = ControlConfig {
            source: Source::App,
            color: red,
            wheel: WheelAction::Nothing,
            ..ControlConfig::default()
        };
        harness
            .commands
            .send(Command::SetControl(KEPT_KEY, config))
            .unwrap();
        harness.turn_at(Duration::from_secs(3));

        assert_eq!(take_control_calls(&state), ["show"]);
        assert_eq!(state.lock().unwrap().frame, Some(LightFrame::filled(red)));
    }

    #[test]
    fn control_is_given_back_when_switched_off_asleep_or_at_the_exit() {
        let dir = TempDir::new("control-stop");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);

        harness
            .commands
            .send(Command::SetSession(SessionState::Asleep))
            .unwrap();
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(take_control_calls(&state), ["stop"]);
        harness
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        harness.turn_at(Duration::from_secs(3));
        assert_eq!(take_control_calls(&state), ["start", "show"]);
        harness.set_control(false, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(4));
        assert_eq!(take_control_calls(&state), ["stop"]);
        harness.set_control(true, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(5));
        take_control_calls(&state);
        harness.worker.finish();

        assert_eq!(take_control_calls(&state), ["stop"]);
    }

    const fn asleep_if(is_asleep: bool) -> SessionState {
        if is_asleep {
            SessionState::Asleep
        } else {
            SessionState::Active
        }
    }

    const fn locked_if(is_locked: bool) -> SessionState {
        if is_locked {
            SessionState::Locked
        } else {
            SessionState::Active
        }
    }

    impl Harness {
        /// Runs a turn at `offset`, from which the session is in `state`.
        fn enter_session(&mut self, state: SessionState, offset: Duration) {
            self.commands.send(Command::SetSession(state)).unwrap();
            self.worker.environment.refuses_output = !state.is_active();
            self.turn_at(offset);
        }
    }

    #[test]
    fn locked_desktop_keeps_the_lights_and_every_key_types_as_usual() {
        let dir = TempDir::new("locked-keys");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        harness.send_control(with_key(PartId(4), "key:42"));
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(state.lock().unwrap().taken, Some(vec![PartId(4)]));
        let frame = state.lock().unwrap().frame.clone();
        take_control_calls(&state);

        harness.enter_session(SessionState::Locked, Duration::from_secs(3));
        assert_eq!(state.lock().unwrap().taken, Some(vec![]));
        assert!(!take_control_calls(&state).contains(&"stop"));
        assert_eq!(state.lock().unwrap().frame, frame);
        harness.turn_at(Duration::from_secs(1) + SIGN_OF_LIFE);
        assert_eq!(take_control_calls(&state), ["alive"]);

        harness.enter_session(SessionState::Active, Duration::from_secs(60));
        assert_eq!(state.lock().unwrap().taken, Some(vec![PartId(4)]));
        assert!(!take_control_calls(&state).contains(&"stop"));
    }

    #[test]
    fn locked_desktop_after_sleep_shows_the_lights_but_takes_no_key() {
        let dir = TempDir::new("locked-woken");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        harness.send_control(with_key(PartId(4), "key:42"));
        harness.turn_at(Duration::from_secs(2));
        harness.enter_session(SessionState::Locked, Duration::from_secs(3));
        take_control_calls(&state);

        harness.enter_session(SessionState::Asleep, Duration::from_secs(4));
        assert_eq!(take_control_calls(&state), ["stop"]);
        harness.enter_session(SessionState::Locked, Duration::from_secs(5));

        assert_eq!(take_control_calls(&state), ["start", "show"]);
        assert_eq!(state.lock().unwrap().taken, Some(vec![]));
    }

    #[test]
    fn locked_desktop_lets_go_of_the_keys_and_gets_no_others() {
        let dir = TempDir::new("locked-outputs");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Volume);
        let g1 = [InputEvent::Down(PartId(131)), InputEvent::Up(PartId(131))];
        play(&mut harness, &state, &g1[..1], Duration::from_secs(2));
        assert_eq!(harness.take_outputs(), [Output::KeyDown(0x7C)]);

        harness
            .commands
            .send(Command::SetSession(SessionState::Locked))
            .unwrap();
        harness.turn_at(Duration::from_secs(3));
        assert_eq!(harness.take_outputs(), [Output::KeyUp(0x7C)]);
        play(&mut harness, &state, &g1, Duration::from_secs(4));
        play(
            &mut harness,
            &state,
            &[InputEvent::Wheel(3)],
            Duration::from_secs(5),
        );
        harness.turn_at(Duration::from_secs(6));

        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn keys_of_the_locked_desktop_do_nothing_when_heard_after_the_unlock() {
        let dir = TempDir::new("locked-late");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Volume);
        harness.enter_session(SessionState::Locked, Duration::from_secs(2));

        let g1 = InputEvent::Down(PartId(131));
        state
            .lock()
            .unwrap()
            .inputs
            .extend([g1, InputEvent::Wheel(3)]);
        harness.enter_session(SessionState::Active, Duration::from_secs(3));
        harness.turn_at(Duration::from_secs(4));

        assert_eq!(harness.take_outputs(), []);
        play(&mut harness, &state, &[g1], Duration::from_secs(5));
        assert_eq!(harness.take_outputs(), [Output::KeyDown(0x7C)]);
    }

    #[test]
    fn nothing_is_recorded_on_a_locked_desktop() {
        let dir = TempDir::new("locked-record");
        let (mut harness, state) = macro_harness(&dir, &[]);
        harness.enter_session(SessionState::Locked, Duration::from_millis(2500));

        start_recording(&mut harness);

        assert_eq!(state.lock().unwrap().taken, Some(vec![]));
        let is_over = |msg: &Msg| matches!(msg, Msg::MacroRecorded(_, G1, made) if made.is_empty());
        assert!(harness.take_messages().iter().any(is_over));
    }

    #[test]
    fn wheel_changes_the_brightness_on_a_locked_desktop() {
        let dir = TempDir::new("locked-wheel");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::KeyBrightness);
        harness.enter_session(SessionState::Locked, Duration::from_secs(2));

        play(
            &mut harness,
            &state,
            &[InputEvent::Wheel(-1)],
            Duration::from_secs(3),
        );
        harness.turn_at(Duration::from_secs(4));
        harness.turn_at(Duration::from_secs(5));

        assert_eq!(state.lock().unwrap().applied, [brightness(87)]);
    }

    #[test]
    fn locked_desktop_hides_from_the_lights_what_is_typed() {
        for text in ["glow 3", "ripple 3", "sparks 3", "heat"] {
            let dir = TempDir::new("locked-typed");
            let (mut harness, state) = effect_harness(&dir, text);
            assert!(state.lock().unwrap().is_watched, "{text}");

            harness.enter_session(SessionState::Locked, Duration::from_secs(3));
            assert!(!state.lock().unwrap().is_watched, "{text}");
            // One that was still on its way.
            let typed = [InputEvent::Typed(PartId(4))];
            play(&mut harness, &state, &typed, Duration::from_secs(4));
            let shown = run_timers(&mut harness, &state, 4001, 6000);
            assert_eq!(shown, 0, "{text}");

            harness.enter_session(SessionState::Active, Duration::from_secs(7));
            assert!(state.lock().unwrap().is_watched, "{text}");
        }
    }

    #[test]
    fn wave_and_music_go_on_while_the_desktop_is_locked() {
        for text in ["wave", "music"] {
            let dir = TempDir::new("locked-moves");
            let (mut harness, state) = effect_harness(&dir, text);

            harness.enter_session(SessionState::Locked, Duration::from_secs(3));

            assert_eq!(harness.is_listening(), text == "music");
            if text == "wave" {
                assert!(run_timers(&mut harness, &state, 3001, 5000) > 10);
            }
        }
    }

    #[test]
    fn caps_lock_is_not_shown_on_a_locked_desktop() {
        let dir = TempDir::new("locked-caps-lock");
        let (mut harness, state) = caps_lock_harness(&dir, "static");
        let own = color_of_caps_lock(&state);
        harness.worker.environment.caps_lock = true;
        let released = [InputEvent::Released(CAPS_LOCK)];
        play(&mut harness, &state, &released, Duration::from_secs(3));
        run_timers(&mut harness, &state, 3001, 4000);
        assert_ne!(color_of_caps_lock(&state), own);
        harness.take_caps_lock_reads();

        harness.enter_session(SessionState::Locked, Duration::from_secs(5));
        assert_eq!(color_of_caps_lock(&state), own);
        assert_eq!(harness.take_caps_lock_reads(), 0);
        harness.enter_session(SessionState::Active, Duration::from_secs(6));

        assert_ne!(color_of_caps_lock(&state), own);
    }

    #[test]
    fn control_sends_a_sign_of_life_and_sleeps_in_between() {
        let dir = TempDir::new("control-alive");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let started = Duration::from_secs(1);

        harness.turn_at(started + SIGN_OF_LIFE.checked_sub(Duration::from_secs(1)).unwrap());
        assert_eq!(take_control_calls(&state), [""; 0]);
        harness.turn_at(started + SIGN_OF_LIFE);
        assert_eq!(take_control_calls(&state), ["alive"]);
        harness.turn_at(started + SIGN_OF_LIFE);

        assert_eq!(
            harness.worker.slots[0].work_wakes_at(),
            Some(harness.start + started + SIGN_OF_LIFE * 2)
        );
        state.lock().unwrap().control_lost = true;
        harness.turn_at(started + SIGN_OF_LIFE * 2);
        assert_eq!(take_control_calls(&state), ["alive", "start", "show"]);
    }

    #[test]
    fn g_key_is_released_when_the_keyboard_took_the_control_back() {
        let dir = TempDir::new("control-lost-key");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let down = [InputEvent::Down(PartId(131))];
        play(&mut harness, &state, &down, Duration::from_secs(2));
        harness.take_outputs();

        state.lock().unwrap().control_lost = true;
        harness.turn_at(Duration::from_secs(1) + SIGN_OF_LIFE);

        assert_eq!(harness.take_outputs(), [Output::KeyUp(0x7C)]);
    }

    #[test]
    fn worker_looks_for_events_that_came_during_a_request() {
        let dir = TempDir::new("control-during");
        let (mut harness, _state) = controlled_harness(&dir, WheelAction::Nothing);
        assert!(harness.worker.events_waiting, "after the colors");
        harness.turn_at(Duration::from_secs(2));
        assert!(!harness.worker.events_waiting);

        harness.turn_at(Duration::from_secs(1) + SIGN_OF_LIFE);

        assert!(harness.worker.events_waiting, "after the sign of life");
    }

    #[test]
    fn control_that_fails_with_the_link_does_not_keep_the_worker_awake() {
        for icue in [false, true] {
            let name = if icue {
                "control-link-icue"
            } else {
                "control-link"
            };
            let dir = TempDir::new(name);
            let (mut harness, state) = kept_harness(&dir, false);
            state.lock().unwrap().start_errors = [Error::Disconnected].into();
            harness.set_control(true, WheelAction::Nothing);
            harness.turn_at(Duration::from_secs(1));
            assert_eq!(take_control_calls(&state), ["start"], "{icue}");

            harness.icue().store(icue, Ordering::SeqCst);
            harness.commands.send(Command::WindowShown).unwrap();
            harness.turn_at(Duration::from_secs(2));

            assert_eq!(harness.worker.slots[0].work_wakes_at(), None);
        }
    }

    #[test]
    fn g_keys_press_f_keys_and_never_stay_down() {
        let dir = TempDir::new("control-g-keys");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let g2 = PartId(132);

        // An ordinary key is none of our business.
        let typed = [InputEvent::Down(PartId(4)), InputEvent::Up(PartId(4))];
        play(&mut harness, &state, &typed, Duration::from_secs(2));
        assert_eq!(harness.take_outputs(), []);
        let pressed = [InputEvent::Down(g2), InputEvent::Up(g2)];
        play(&mut harness, &state, &pressed, Duration::from_secs(3));
        assert_eq!(
            harness.take_outputs(),
            [Output::KeyDown(0x7D), Output::KeyUp(0x7D)]
        );
        play(&mut harness, &state, &pressed[..1], Duration::from_secs(4));
        harness.set_control(false, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(5));

        assert_eq!(
            harness.take_outputs(),
            [Output::KeyDown(0x7D), Output::KeyUp(0x7D)]
        );
    }

    /// Returns choices that keep the control, where `part` does `action`.
    fn with_key(part: PartId, action: &str) -> ControlConfig {
        ControlConfig {
            source: Source::App,
            keys: [(part, parse_action(action).unwrap())].into(),
            ..ControlConfig::default()
        }
    }

    #[test]
    fn changed_key_opens_the_calculator_once_however_long_it_is_held() {
        let dir = TempDir::new("control-calculator");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        harness.send_control(with_key(PartId(57), "calculator"));
        harness.turn_at(Duration::from_secs(2));
        harness.take_outputs();

        let down = [InputEvent::Down(PartId(57))];
        play(&mut harness, &state, &down, Duration::from_secs(3));
        harness.turn_at(Duration::from_secs(4));

        assert_eq!(
            harness.take_outputs(),
            [Output::KeyDown(0xB7), Output::KeyUp(0xB7)]
        );
    }

    #[test]
    fn changed_key_presses_a_shortcut_and_repeats_only_its_key() {
        let dir = TempDir::new("control-shortcut");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        assert_eq!(state.lock().unwrap().taken, Some(vec![]));
        let caps_lock = PartId(57);
        state.lock().unwrap().down = vec![PartId(4), caps_lock];
        harness.send_control(with_key(caps_lock, "key:ctrl+43"));
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(state.lock().unwrap().taken, Some(vec![caps_lock]));
        // It is held just now, and Windows would not hear its release.
        assert_eq!(harness.take_outputs(), [Output::KeyUp(0x14)]);

        let (down, up) = ([InputEvent::Down(caps_lock)], [InputEvent::Up(caps_lock)]);
        play(&mut harness, &state, &down, Duration::from_secs(3));
        assert_eq!(
            harness.take_outputs(),
            [Output::KeyDown(0xA2), Output::KeyDown(0x43)]
        );
        let repeats_at = Duration::from_millis(3500);
        assert_eq!(
            harness.worker.slots[0].work_wakes_at(),
            Some(harness.start + repeats_at)
        );
        harness.turn_at(repeats_at);
        assert_eq!(harness.take_outputs(), [Output::KeyDown(0x43)]);
        play(&mut harness, &state, &up, Duration::from_secs(4));

        assert_eq!(
            harness.take_outputs(),
            [Output::KeyUp(0x43), Output::KeyUp(0xA2)]
        );
        assert!(
            harness.worker.slots[0].work_wakes_at() > Some(harness.start + Duration::from_secs(5))
        );
    }

    #[test]
    fn changed_key_lets_go_when_it_gets_other_work() {
        let dir = TempDir::new("control-other-work");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        harness.send_control(with_key(PartId(57), "key:ctrl+43"));
        harness.turn_at(Duration::from_secs(2));
        let down = [InputEvent::Down(PartId(57))];
        play(&mut harness, &state, &down, Duration::from_secs(3));
        harness.take_outputs();

        harness.set_control(true, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(4));

        assert_eq!(
            harness.take_outputs(),
            [Output::KeyUp(0x43), Output::KeyUp(0xA2)]
        );
        assert_eq!(state.lock().unwrap().taken, Some(vec![]));
    }

    #[test]
    fn key_held_by_two_buttons_goes_up_with_the_last_one() {
        let dir = TempDir::new("control-two-buttons");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let (g1, g2) = (PartId(131), PartId(132));
        harness.send_control(ControlConfig {
            source: Source::App,
            keys: [
                (g1, parse_action("key:ctrl+43").unwrap()),
                (g2, parse_action("key:ctrl+56").unwrap()),
            ]
            .into(),
            ..ControlConfig::default()
        });
        harness.turn_at(Duration::from_secs(2));

        let both = [InputEvent::Down(g1), InputEvent::Down(g2)];
        play(&mut harness, &state, &both, Duration::from_secs(3));
        harness.take_outputs();
        let first = [InputEvent::Up(g1)];
        play(&mut harness, &state, &first, Duration::from_millis(3100));
        assert_eq!(harness.take_outputs(), [Output::KeyUp(0x43)]);
        let second = [InputEvent::Up(g2)];
        play(&mut harness, &state, &second, Duration::from_millis(3200));

        assert_eq!(
            harness.take_outputs(),
            [Output::KeyUp(0x56), Output::KeyUp(0xA2)]
        );
    }

    #[test]
    fn lock_button_locks_the_shortcuts_also_after_a_break() {
        let dir = TempDir::new("control-lock");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        assert_eq!(locked(&state), Some(vec![]));
        let press = [InputEvent::Down(PartId(114)), InputEvent::Up(PartId(114))];

        play(&mut harness, &state, &press, Duration::from_secs(2));
        harness.turn_at(Duration::from_secs(3));
        assert_eq!(locked(&state), Some(vec![Shortcut::WindowsKey]));
        let frame = state.lock().unwrap().frame.clone().unwrap();
        assert_eq!(frame.color(PartId(114)), RgbColor::new(255, 0, 0));

        for paused in [true, false] {
            state.lock().unwrap().locked = None;
            let command = Command::SetSession(asleep_if(paused));
            harness.commands.send(command).unwrap();
            harness.turn_at(Duration::from_secs(if paused { 4 } else { 5 }));
        }
        assert_eq!(locked(&state), Some(vec![Shortcut::WindowsKey]));

        play(&mut harness, &state, &press, Duration::from_secs(6));
        harness.turn_at(Duration::from_secs(7));
        assert_eq!(locked(&state), Some(vec![]));
        assert_eq!(harness.take_outputs(), []);
    }

    /// The shortcut lock goes down and up.
    const LOCK_PRESS: [InputEvent; 2] =
        [InputEvent::Down(PartId(114)), InputEvent::Up(PartId(114))];

    fn locked(state: &Mutex<KeptState>) -> Option<Vec<Shortcut>> {
        state.lock().unwrap().locked.clone()
    }

    /// Presses the lock button at two seconds.
    fn press_lock(harness: &mut Harness, state: &Mutex<KeptState>) {
        play(harness, state, &LOCK_PRESS, Duration::from_secs(2));
        harness.turn_at(Duration::from_millis(2100));
    }

    #[test]
    fn lock_ends_when_no_key_is_left_to_unlock() {
        let dir = TempDir::new("control-lock-gone");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        press_lock(&mut harness, &state);
        assert_eq!(locked(&state), Some(vec![Shortcut::WindowsKey]));

        harness.send_control(with_key(PartId(114), "mute"));
        harness.turn_at(Duration::from_secs(3));
        assert_eq!(locked(&state), Some(vec![]));
        harness.set_control(true, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(4));

        assert_eq!(locked(&state), Some(vec![]));
    }

    #[test]
    fn lock_button_without_shortcuts_changes_nothing() {
        let dir = TempDir::new("control-lock-empty");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        harness.send_control(ControlConfig {
            source: Source::App,
            shortcuts: BTreeSet::new(),
            ..ControlConfig::default()
        });
        press_lock(&mut harness, &state);

        harness.set_control(true, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(3));

        assert_eq!(locked(&state), Some(vec![]));
    }

    #[test]
    fn lock_without_shortcuts_does_not_come_back_with_the_next_one() {
        let dir = TempDir::new("control-lock-emptied");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        press_lock(&mut harness, &state);
        let with = |shortcuts: &[Shortcut]| ControlConfig {
            source: Source::App,
            shortcuts: shortcuts.iter().copied().collect(),
            ..ControlConfig::default()
        };

        harness.send_control(with(&[]));
        harness.turn_at(Duration::from_secs(10));
        harness.send_control(with(&[Shortcut::AltTab]));
        harness.turn_at(Duration::from_secs(11));

        assert_eq!(locked(&state), Some(vec![]));
    }

    #[test]
    fn lock_the_keyboard_refuses_shows_no_red_light() {
        let dir = TempDir::new("control-lock-refused");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        state.lock().unwrap().refuses_lock = true;

        press_lock(&mut harness, &state);

        let frame = state.lock().unwrap().frame.clone().unwrap();
        assert_ne!(frame.color(PartId(114)), RgbColor::new(255, 0, 0));
        assert!(!harness.worker.slots[0].controlled.is_locked());
        // The next press tries to lock again.
        state.lock().unwrap().refuses_lock = false;
        play(&mut harness, &state, &LOCK_PRESS, Duration::from_secs(3));
        harness.turn_at(Duration::from_secs(4));
        assert_eq!(locked(&state), Some(vec![Shortcut::WindowsKey]));
    }

    #[test]
    fn lock_outlives_a_keyboard_that_was_unplugged() {
        let dir = TempDir::new("control-lock-unplugged");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        press_lock(&mut harness, &state);
        state.lock().unwrap().gone = true;
        harness.turn_at(Duration::from_secs(3));
        {
            let mut state = state.lock().unwrap();
            state.gone = false;
            state.locked = None;
        }

        harness.will_find(vec![kept_keyboard(&state)]);
        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(Duration::from_secs(4));
        harness.turn_at(Duration::from_secs(5));

        assert_eq!(locked(&state), Some(vec![Shortcut::WindowsKey]));
    }

    #[test]
    fn locked_shortcut_is_not_pressed_by_a_key_either() {
        let dir = TempDir::new("control-lock-key");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let g1 = PartId(131);
        harness.send_control(with_key(g1, "key:win+44"));
        harness.turn_at(Duration::from_millis(1500));
        press_lock(&mut harness, &state);
        let pressed = [InputEvent::Down(g1), InputEvent::Up(g1)];

        play(&mut harness, &state, &pressed, Duration::from_secs(3));
        assert_eq!(harness.take_outputs(), []);
        play(&mut harness, &state, &LOCK_PRESS, Duration::from_secs(4));
        harness.turn_at(Duration::from_secs(5));
        play(&mut harness, &state, &pressed, Duration::from_secs(6));

        assert_eq!(harness.take_outputs().len(), 4);
    }

    #[test]
    fn control_goes_on_when_the_keyboard_keeps_its_keys() {
        let dir = TempDir::new("control-no-keys");
        let (mut harness, state) = kept_harness(&dir, false);
        let log = dir.0.join("log.txt");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        state.lock().unwrap().refuses_keys = true;

        for (second, part) in [(1, 57), (2, 58)] {
            harness.send_control(with_key(PartId(part), "mute"));
            harness.turn_at(Duration::from_secs(second));
        }
        assert_eq!(take_control_calls(&state), ["start", "show", "show"]);
        assert_eq!(harness.take_outputs(), []);
        let g1 = [InputEvent::Down(PartId(131)), InputEvent::Up(PartId(131))];
        play(&mut harness, &state, &g1, Duration::from_secs(3));

        assert_eq!(
            harness.take_outputs(),
            [Output::KeyDown(0x7C), Output::KeyUp(0x7C)]
        );
        let text = fs::read_to_string(&log).unwrap();
        assert_eq!(text.matches("take keys").count(), 1, "{text}");
        let messages = harness.messages.lock().unwrap();
        let is_failure = |msg: &Msg| matches!(msg, Msg::ApplyFailed(_));
        assert!(!messages.iter().any(is_failure));
    }

    #[test]
    fn key_up_that_windows_did_not_take_is_sent_after_the_unlock() {
        let dir = TempDir::new("control-unsent");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let down = [InputEvent::Down(PartId(131))];
        play(&mut harness, &state, &down, Duration::from_secs(2));
        harness.take_outputs();

        harness.worker.environment.refuses_output = true;
        for (second, paused) in [(3, true), (4, false)] {
            let command = Command::SetSession(locked_if(paused));
            harness.commands.send(command).unwrap();
            harness.worker.environment.refuses_output = paused;
            harness.turn_at(Duration::from_secs(second));
        }
        assert_eq!(harness.take_outputs(), [Output::KeyUp(0x7C)]);
        harness.turn_at(Duration::from_secs(5));

        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn button_up_that_windows_refused_is_sent_later() {
        let dir = TempDir::new("control-unsent-button");
        let (mut harness, _state) = controlled_harness(&dir, WheelAction::Nothing);
        let up = Output::ButtonUp(PointerButton::Left);
        let down = Output::ButtonDown(PointerButton::Left);
        harness.worker.send_to_windows(&[down]);
        assert_eq!(harness.take_outputs(), [down]);

        harness.worker.environment.refuses_output = true;
        harness.worker.send_to_windows(&[up]);
        harness.worker.send_to_windows(&[up]);
        harness.worker.environment.refuses_output = false;
        harness.worker.send_unsent_ups();

        assert_eq!(harness.take_outputs(), [up]);
        harness.worker.send_to_windows(&[down, up]);
        assert_eq!(harness.take_outputs(), [down, up], "it is up again");
    }

    #[test]
    fn button_whose_press_windows_refused_is_never_let_go() {
        let dir = TempDir::new("control-refused-button");
        let (mut harness, _state) = controlled_harness(&dir, WheelAction::Nothing);
        let up = Output::ButtonUp(PointerButton::Right);
        let down = Output::ButtonDown(PointerButton::Right);

        for is_refused_later in [true, false] {
            harness.worker.environment.refuses_output = true;
            harness.worker.send_to_windows(&[down]);
            harness.worker.environment.refuses_output = is_refused_later;
            harness.worker.send_to_windows(&[up]);
            harness.worker.environment.refuses_output = false;
            harness.worker.send_unsent_ups();

            assert_eq!(harness.take_outputs(), [], "{is_refused_later}");
        }
    }

    #[test]
    fn button_that_is_down_is_not_pressed_again() {
        let dir = TempDir::new("control-button-twice");
        let (mut harness, _state) = controlled_harness(&dir, WheelAction::Nothing);
        let down = Output::ButtonDown(PointerButton::Left);

        harness.worker.send_to_windows(&[down]);
        harness.worker.send_to_windows(&[down]);

        assert_eq!(harness.take_outputs(), [down]);
    }

    #[test]
    fn held_keys_are_let_go_when_their_part_gets_other_work() {
        let dir = TempDir::new("control-other-work");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        for (millis, part) in [(2000, G1), (2100, G2)] {
            let press = [InputEvent::Down(part)];
            play(&mut harness, &state, &press, Duration::from_millis(millis));
        }
        assert_eq!(
            harness.take_outputs(),
            [Output::KeyDown(0x7C), Output::KeyDown(0x7D)]
        );

        harness.send_control(with_key(G1, "mute"));
        harness.turn_at(Duration::from_millis(2200));
        assert_eq!(harness.take_outputs(), [Output::KeyUp(0x7C)]);

        for (millis, part) in [(2300, G1), (2400, G2)] {
            let release = [InputEvent::Up(part)];
            play(
                &mut harness,
                &state,
                &release,
                Duration::from_millis(millis),
            );
        }
        assert_eq!(harness.take_outputs(), [Output::KeyUp(0x7D)]);
    }

    #[test]
    fn held_key_repeats_no_more_when_it_gets_other_work() {
        let dir = TempDir::new("control-repeat-other-work");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        harness.send_control(with_key(G1, "volume_up"));
        harness.turn_at(Duration::from_secs(2));
        let press = [InputEvent::Down(G1)];
        play(&mut harness, &state, &press, Duration::from_secs(3));
        harness.take_outputs();

        harness.send_control(with_key(G1, "mute"));
        harness.turn_at(Duration::from_secs(4));
        harness.turn_at(Duration::from_secs(5));

        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn button_is_let_go_later_when_windows_took_only_a_part() {
        let dir = TempDir::new("control-cut-batch");
        let (mut harness, _state) = controlled_harness(&dir, WheelAction::Nothing);
        let up = Output::ButtonUp(PointerButton::Left);
        let down = Output::ButtonDown(PointerButton::Left);
        let double_click = [down, up, down, up];

        for (taken, later) in [(1, &[up][..]), (2, &[]), (3, &[up])] {
            harness.worker.environment.takes_only = Some(taken);
            harness.worker.send_to_windows(&double_click);
            harness.worker.environment.takes_only = None;
            assert_eq!(harness.take_outputs(), double_click[..taken]);

            harness.worker.send_unsent_ups();

            assert_eq!(harness.take_outputs(), later, "{taken}");
        }
    }

    #[test]
    fn key_up_that_windows_did_not_take_is_sent_before_the_next_key() {
        let dir = TempDir::new("control-unsent-next");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let g1 = [InputEvent::Down(PartId(131)), InputEvent::Up(PartId(131))];
        play(&mut harness, &state, &g1[..1], Duration::from_secs(2));
        harness.take_outputs();
        harness.worker.environment.refuses_output = true;
        play(&mut harness, &state, &g1[1..], Duration::from_secs(3));
        harness.worker.environment.refuses_output = false;

        let g2 = [InputEvent::Down(PartId(132))];
        play(&mut harness, &state, &g2, Duration::from_secs(4));

        assert_eq!(
            harness.take_outputs(),
            [Output::KeyUp(0x7C), Output::KeyDown(0x7D)]
        );
    }

    #[test]
    fn brightness_key_repeats_slowly_in_bigger_steps() {
        let dir = TempDir::new("control-held-brightness");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let g1 = PartId(131);
        harness.send_control(with_key(g1, "dimmer_keys"));
        harness.turn_at(Duration::from_secs(2));

        let down = [InputEvent::Down(g1)];
        play(&mut harness, &state, &down, Duration::from_secs(3));
        for millis in [3000, 3499, 3500, 3500, 3749, 3750, 3750] {
            harness.turn_at(Duration::from_millis(millis));
        }

        assert_eq!(
            state.lock().unwrap().applied,
            [brightness(87), brightness(77), brightness(67)]
        );
    }

    #[test]
    fn changed_key_is_let_go_when_the_keyboard_took_the_control_back() {
        let dir = TempDir::new("control-lost-changed");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let caps_lock = PartId(57);
        harness.send_control(with_key(caps_lock, "key:43"));
        press_lock(&mut harness, &state);
        let lost_at = Duration::from_secs(1) + SIGN_OF_LIFE;
        let down = [InputEvent::Down(caps_lock)];
        let pressed_at = lost_at.checked_sub(Duration::from_millis(100)).unwrap();
        play(&mut harness, &state, &down, pressed_at);
        harness.take_outputs();
        take_control_calls(&state);
        {
            let mut state = state.lock().unwrap();
            state.control_lost = true;
            state.down = vec![caps_lock];
            state.taken = None;
            state.locked = None;
        }

        harness.turn_at(lost_at);

        assert_eq!(
            harness.take_outputs(),
            [Output::KeyUp(0x43), Output::KeyUp(0x14)]
        );
        assert_eq!(take_control_calls(&state), ["alive", "start", "show"]);
        assert_eq!(state.lock().unwrap().taken, Some(vec![caps_lock]));
        assert_eq!(locked(&state), Some(vec![Shortcut::WindowsKey]));
        harness.turn_at(lost_at + Duration::from_secs(2));
        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn control_goes_on_when_the_keyboard_knows_no_lock() {
        let dir = TempDir::new("control-no-lock");
        let (mut harness, state) = kept_harness(&dir, false);
        state.lock().unwrap().refuses_lock = true;
        harness.set_control(true, WheelAction::Nothing);

        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(2));

        assert_eq!(take_control_calls(&state), ["start", "show"]);
    }

    #[test]
    fn g_key_is_released_when_the_keyboard_is_gone_or_icue_starts() {
        for icue in [false, true] {
            let dir = TempDir::new(if icue { "control-icue" } else { "control-gone" });
            let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
            let down = [InputEvent::Down(PartId(131))];
            play(&mut harness, &state, &down, Duration::from_secs(2));
            harness.take_outputs();

            if icue {
                harness.icue().store(true, Ordering::SeqCst);
                harness.commands.send(Command::WindowShown).unwrap();
            } else {
                state.lock().unwrap().gone = true;
            }
            harness.turn_at(Duration::from_secs(3));

            assert_eq!(harness.take_outputs(), [Output::KeyUp(0x7C)], "{icue}");
            assert_eq!(take_control_calls(&state), [""; 0], "{icue}");
        }
    }

    #[test]
    fn wheel_acts_once_its_steps_are_gathered() {
        let dir = TempDir::new("control-wheel");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Volume);
        let steps = [1, 1, -1].map(InputEvent::Wheel);
        let turned = Duration::from_secs(2);

        play(&mut harness, &state, &steps, turned);
        assert_eq!(harness.take_outputs(), []);
        harness.turn_at(turned + WHEEL_GATHER);
        assert_eq!(
            harness.take_outputs(),
            [Output::KeyDown(0xAF), Output::KeyUp(0xAF)]
        );
        harness.turn_at(Duration::from_secs(3));

        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn wheel_changes_the_brightness_of_the_keyboard() {
        let dir = TempDir::new("control-brightness");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::KeyBrightness);
        let turned = Duration::from_secs(2);

        play(&mut harness, &state, &[InputEvent::Wheel(3)], turned);
        harness.turn_at(turned + WheelAction::KeyBrightness.gather());
        harness.turn_at(Duration::from_secs(3));

        assert_eq!(state.lock().unwrap().applied, [brightness(100)]);
        assert_eq!(harness.take_outputs(), []);
    }

    /// Returns how often the user heard that the control was not taken.
    fn control_reports(harness: &Harness) -> usize {
        let messages = harness.messages.lock().unwrap();
        let is_report = |msg: &&Msg| {
            matches!(msg, Msg::ApplyFailed(failure)
                if failure.action == FailedAction::TakeControl)
        };
        messages.iter().filter(is_report).count()
    }

    #[test]
    fn control_that_fails_is_retried_twice_and_then_reported_once() {
        let dir = TempDir::new("control-fails");
        let (mut harness, state) = kept_harness(&dir, false);
        let refused = || Error::Protocol {
            message: "refused".to_owned(),
        };
        state.lock().unwrap().start_errors = (0..3).map(|_| refused()).collect();

        harness.set_control(true, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(control_reports(&harness), 0);
        harness.turn_at(Duration::from_secs(7));
        harness.turn_at(Duration::from_secs(60));
        assert_eq!(take_control_calls(&state), ["start"; 3]);
        assert_eq!(control_reports(&harness), 1);
        assert_eq!(harness.worker.slots[0].work_wakes_at(), None);
        harness.set_control(true, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(61));

        assert_eq!(take_control_calls(&state), ["start", "show"]);
    }

    #[test]
    fn log_never_tells_of_a_key() {
        let dir = TempDir::new("control-log");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Volume);
        let log = dir.0.join("log.txt");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        let before = fs::read_to_string(&log).unwrap();
        let inputs = [
            InputEvent::Down(PartId(4)),
            InputEvent::Down(PartId(131)),
            InputEvent::Up(PartId(131)),
            InputEvent::Wheel(1),
        ];

        play(&mut harness, &state, &inputs, Duration::from_secs(2));
        harness.turn_at(Duration::from_secs(3));

        assert_eq!(fs::read_to_string(&log).unwrap(), before);
    }

    const G1: PartId = PartId(131);
    const G2: PartId = PartId(132);
    const CAPS_LOCK: PartId = PartId(57);
    const PROFILE: PartId = PartId(128);
    /// Ctrl + C with the pauses of a slow hand.
    const COPY: &str = "recorded a2+0 43+100 43-50 a2-20";

    /// Returns choices that keep the control, where the `keys` play macros.
    fn with_macros(keys: &[(PartId, &str)]) -> ControlConfig {
        ControlConfig {
            source: Source::App,
            wheel: WheelAction::Volume,
            keys: keys
                .iter()
                .map(|&(part, _)| (part, KeyAction::Macro(())))
                .collect(),
            macros: keys
                .iter()
                .map(|&(part, text)| (part, text.parse().unwrap()))
                .collect(),
            ..ControlConfig::default()
        }
    }

    /// Starts a worker whose `keys` play macros, two seconds after its start.
    fn macro_harness(dir: &TempDir, keys: &[(PartId, &str)]) -> (Harness, Arc<Mutex<KeptState>>) {
        let (mut harness, state) = controlled_harness(dir, WheelAction::Volume);
        harness.show(Shown::Device(KEPT_KEY));
        harness.send_control(with_macros(keys));
        harness.turn_at(Duration::from_secs(2));
        harness.take_outputs();
        harness.take_messages();
        take_control_calls(&state);
        (harness, state)
    }

    /// Starts recording the macro of G1 at three seconds.
    fn start_recording(harness: &mut Harness) {
        let command = Command::StartRecording(KEPT_KEY, G1);
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_secs(3));
        harness.take_outputs();
    }

    /// Returns the keys that are down after `outputs`.
    fn keys_down(outputs: &[Output]) -> Vec<u16> {
        let mut down = Vec::new();
        for output in outputs {
            match *output {
                Output::KeyDown(code) => down.push(code),
                Output::KeyUp(code) => down.retain(|&held| held != code),
                _ => {}
            }
        }
        down
    }

    /// Takes the macros whose recording ended, as text.
    fn take_recorded(harness: &Harness) -> Vec<String> {
        let messages = harness.take_messages().into_iter();
        messages
            .filter_map(|msg| match msg {
                Msg::MacroRecorded(key, part, recorded) => {
                    assert_eq!((key, part), (KEPT_KEY, G1));
                    Some(recorded.to_string())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn profile_key_tells_the_app_and_changes_nothing_itself() {
        let dir = TempDir::new("profile-key");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Volume);
        // The window is closed to the tray.
        harness.show(Shown::Nothing);
        harness.take_messages();
        let next = |harness: &Harness| {
            let messages = harness.take_messages().into_iter();
            messages
                .filter(|msg| *msg == Msg::Profile(KEPT_KEY, ProfileMsg::Next))
                .count()
        };
        let press = |part| [InputEvent::Down(part), InputEvent::Up(part)];

        play(
            &mut harness,
            &state,
            &press(PROFILE),
            Duration::from_secs(2),
        );
        assert_eq!(next(&harness), 1);
        // Held, it does not go on to the one after that.
        let down = [InputEvent::Down(PROFILE)];
        play(&mut harness, &state, &down, Duration::from_secs(3));
        harness.turn_at(Duration::from_secs(5));
        assert_eq!(next(&harness), 1);
        assert_eq!(harness.take_outputs(), []);
        assert_eq!(take_control_calls(&state), [""; 0]);

        // The button gets other work, and another key this one.
        let mut config = with_key(CAPS_LOCK, "next_profile");
        config.keys.insert(PROFILE, KeyAction::Nothing);
        harness.send_control(config);
        play(
            &mut harness,
            &state,
            &press(PROFILE),
            Duration::from_secs(6),
        );
        assert_eq!(next(&harness), 0);
        let caps_lock = press(CAPS_LOCK);
        play(&mut harness, &state, &caps_lock, Duration::from_secs(7));
        assert_eq!(next(&harness), 1);
    }

    #[test]
    fn profile_switch_lets_go_of_every_key_and_stops_the_macros() {
        let dir = TempDir::new("profile-switch");
        let endless = "until_pressed quick 41+0 41-0";
        let (mut harness, state) = macro_harness(&dir, &[(G1, endless)]);
        // Both profiles say the same, so no key changes its work.
        let mut config = with_macros(&[(G1, endless)]);
        config
            .keys
            .insert(CAPS_LOCK, parse_action("key:ctrl+43").unwrap());
        harness.send_control(config.clone());
        harness.turn_at(Duration::from_secs(3));
        harness.take_outputs();
        let down = [InputEvent::Down(CAPS_LOCK), InputEvent::Down(G1)];
        play(&mut harness, &state, &down, Duration::from_secs(4));
        let mut outputs = harness.take_outputs();
        assert!(outputs.contains(&Output::KeyDown(0x43)));

        let command = Command::SwitchProfile(KEPT_KEY, config);
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_millis(4001));

        outputs.extend(harness.take_outputs());
        assert_eq!(keys_down(&outputs), [0; 0]);
        // Nothing repeats, and the late releases do nothing.
        harness.turn_at(Duration::from_secs(6));
        let up = [InputEvent::Up(CAPS_LOCK), InputEvent::Up(G1)];
        play(&mut harness, &state, &up, Duration::from_secs(7));
        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn profile_switch_drops_the_wheel_steps_of_the_last_profile() {
        let dir = TempDir::new("profile-wheel");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::KeyBrightness);
        let turned = [InputEvent::Wheel(-2)];
        play(&mut harness, &state, &turned, Duration::from_secs(2));

        let config = with_macros(&[]);
        assert_eq!(config.wheel, WheelAction::Volume);
        let command = Command::SwitchProfile(KEPT_KEY, config);
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_millis(2010));
        harness.turn_at(Duration::from_secs(3));

        assert_eq!(harness.take_outputs(), []);
        assert_eq!(state.lock().unwrap().applied, []);
    }

    #[test]
    fn profile_switch_ends_a_recording_and_the_keys_come_back() {
        let dir = TempDir::new("profile-recording");
        let (mut harness, state) = macro_harness(&dir, &[(G1, "once quick")]);
        start_recording(&mut harness);
        harness.take_messages();

        let command = Command::SwitchProfile(KEPT_KEY, with_key(CAPS_LOCK, "mute"));
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_secs(4));

        assert_eq!(take_recorded(&harness).len(), 1);
        assert_eq!(state.lock().unwrap().taken, Some(vec![CAPS_LOCK]));
    }

    /// Something that ends the control or the look at the page.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum WayOut {
        SwitchedOff,
        ComputerAsleep,
        KeyboardGone,
        VendorAppStarted,
        ControlLost,
        Exit,
    }

    impl WayOut {
        const ALL: [Self; 6] = [
            Self::SwitchedOff,
            Self::ComputerAsleep,
            Self::KeyboardGone,
            Self::VendorAppStarted,
            Self::ControlLost,
            Self::Exit,
        ];

        /// Takes this way at 51 seconds, when the sign of life is due.
        fn take(self, harness: &mut Harness, state: &Mutex<KeptState>) {
            match self {
                Self::SwitchedOff => harness.set_control(false, WheelAction::Nothing),
                Self::ComputerAsleep => {
                    let command = Command::SetSession(SessionState::Asleep);
                    harness.commands.send(command).unwrap();
                }
                Self::KeyboardGone => state.lock().unwrap().gone = true,
                Self::VendorAppStarted => {
                    harness.icue().store(true, Ordering::SeqCst);
                    harness.commands.send(Command::WindowShown).unwrap();
                }
                Self::ControlLost => state.lock().unwrap().control_lost = true,
                Self::Exit => {
                    harness.worker.finish();
                    return;
                }
            }
            harness.turn_at(Duration::from_secs(1) + SIGN_OF_LIFE);
        }
    }

    #[test]
    fn recording_takes_every_key_and_types_nothing() {
        let dir = TempDir::new("macro-record");
        let mut keys = with_macros(&[(CAPS_LOCK, "once quick 41+0 41-0")]);
        keys.keys.insert(G2, parse_action("mute").unwrap());
        let (mut harness, state) = macro_harness(&dir, &[]);
        harness.send_control(keys);
        harness.turn_at(Duration::from_millis(2500));
        start_recording(&mut harness);
        let taken = state.lock().unwrap().taken.clone().unwrap();
        assert!(taken.contains(&PartId(4)) && taken.contains(&PartId(111)));
        assert!(!taken.contains(&PartId(122)), "Fn works in the keyboard");

        // Ctrl + C, around Fn, a changed key, a function and the wheel.
        for (millis, input) in [
            (3100, InputEvent::Down(PartId(105))),
            (3110, InputEvent::Down(PartId(122))),
            (3120, InputEvent::Up(PartId(122))),
            (3150, InputEvent::Down(G2)),
            (3160, InputEvent::Up(G2)),
            (3170, InputEvent::Wheel(1)),
            (3200, InputEvent::Down(CAPS_LOCK)),
            (3230, InputEvent::Up(CAPS_LOCK)),
            (3240, InputEvent::Up(PartId(105))),
        ] {
            play(
                &mut harness,
                &state,
                &[input],
                Duration::from_millis(millis),
            );
        }
        harness.turn_at(Duration::from_secs(4));
        assert_eq!(harness.take_outputs(), []);
        assert_eq!(take_recorded(&harness), [""; 0]);
        harness.commands.send(Command::StopRecording).unwrap();
        harness.turn_at(Duration::from_secs(5));

        assert_eq!(
            take_recorded(&harness),
            ["once quick a2+0 14+100 14-30 a2-10"]
        );
        assert_eq!(state.lock().unwrap().taken, Some(vec![CAPS_LOCK]));
        // The keys do their work again.
        let caps_lock = [InputEvent::Down(CAPS_LOCK), InputEvent::Up(CAPS_LOCK)];
        play(&mut harness, &state, &caps_lock, Duration::from_secs(6));
        assert_eq!(harness.take_outputs(), [Output::KeyDown(0x41)]);
    }

    #[test]
    fn recording_lets_go_of_the_keys_held_at_its_start() {
        let dir = TempDir::new("macro-record-held");
        let (mut harness, state) = macro_harness(&dir, &[(G1, "until_pressed recorded 41+0 41-9")]);
        let down = [InputEvent::Down(G1), InputEvent::Down(G2)];
        play(&mut harness, &state, &down, Duration::from_millis(2500));
        assert_eq!(
            harness.take_outputs(),
            [Output::KeyDown(0x41), Output::KeyDown(0x7D)]
        );

        // Enter started the recording and is still down.
        state.lock().unwrap().down = vec![PartId(40)];
        let command = Command::StartRecording(KEPT_KEY, G1);
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_secs(3));

        assert_eq!(
            harness.take_outputs(),
            [
                Output::KeyUp(0x7D),
                Output::KeyUp(0x41),
                Output::KeyUp(0x0D)
            ]
        );
        harness.turn_at(Duration::from_secs(4));
        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn recording_ends_with_every_way_out_and_the_keys_come_back() {
        for way in WayOut::ALL {
            let dir = TempDir::new(&format!("macro-record-{way:?}"));
            let (mut harness, state) = macro_harness(&dir, &[(CAPS_LOCK, "once quick")]);
            start_recording(&mut harness);
            let typed = [InputEvent::Down(PartId(4))];
            play(&mut harness, &state, &typed, Duration::from_secs(4));

            way.take(&mut harness, &state);

            assert_eq!(take_recorded(&harness), ["once quick 41+0 41-0"], "{way:?}");
            let state = state.lock().unwrap();
            match way {
                WayOut::ControlLost => {
                    assert_eq!(state.taken, Some(vec![CAPS_LOCK]));
                }
                WayOut::KeyboardGone | WayOut::VendorAppStarted => {}
                _ => assert_eq!(state.control.last(), Some(&"stop"), "{way:?}"),
            }
        }
    }

    #[test]
    fn recording_ends_when_the_keyboard_is_found_anew_at_once() {
        let dir = TempDir::new("macro-record-replugged");
        let (mut harness, state) = macro_harness(&dir, &[]);
        start_recording(&mut harness);
        // The next turn finds it lost and looks for it again.
        harness.signal_arrival();
        harness.turn_at(Duration::from_millis(3500));
        state.lock().unwrap().gone = true;
        let again = Arc::new(Mutex::new(KeptState::default()));
        harness.will_find(vec![kept_keyboard(&again)]);

        harness.turn_at(Duration::from_secs(4));

        assert_eq!(take_recorded(&harness), ["once quick"]);
        assert_eq!(again.lock().unwrap().taken, Some(vec![]));
    }

    #[test]
    fn recording_ends_when_its_page_is_not_shown() {
        let other = Shown::Device(KEY);
        for (at, shown) in [Shown::Nothing, Shown::Window, other]
            .into_iter()
            .enumerate()
        {
            let dir = TempDir::new(&format!("macro-record-shown-{at}"));
            let (mut harness, state) = macro_harness(&dir, &[]);
            start_recording(&mut harness);

            harness.show(shown);
            harness.turn_at(Duration::from_secs(4));

            assert_eq!(take_recorded(&harness), ["once quick"]);
            assert_eq!(state.lock().unwrap().taken, Some(vec![]));
        }
    }

    #[test]
    fn recording_ends_by_itself_after_a_minute() {
        let dir = TempDir::new("macro-record-long");
        let (mut harness, state) = macro_harness(&dir, &[]);
        start_recording(&mut harness);
        let started = Duration::from_secs(3);

        harness.turn_at(started + SIGN_OF_LIFE);
        assert_eq!(take_recorded(&harness), [""; 0]);
        let ends_at = started + MAX_RECORDING;
        assert_eq!(
            harness.worker.slots[0].work_wakes_at(),
            Some(harness.start + ends_at)
        );
        harness.turn_at(ends_at);

        assert_eq!(take_recorded(&harness), ["once quick"]);
        assert_eq!(state.lock().unwrap().taken, Some(vec![]));
        assert!(harness.worker.slots[0].work_wakes_at() > Some(harness.start + ends_at));
    }

    #[test]
    fn recording_ends_when_the_macro_is_full() {
        let dir = TempDir::new("macro-record-full");
        let (mut harness, state) = macro_harness(&dir, &[]);
        start_recording(&mut harness);
        let press = [InputEvent::Down(PartId(4)), InputEvent::Up(PartId(4))];

        for turn in 0..=u64::try_from(MAX_STEPS / 10).unwrap() {
            let at = Duration::from_millis(3000 + turn);
            play(&mut harness, &state, &press.repeat(5), at);
        }

        let recorded = take_recorded(&harness);
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].split(' ').count(), 2 + MAX_STEPS);
        assert_eq!(state.lock().unwrap().taken, Some(vec![]));
    }

    #[test]
    fn recording_that_cannot_start_ends_at_once() {
        let dir = TempDir::new("macro-record-not");
        let (mut harness, state) = macro_harness(&dir, &[]);
        state.lock().unwrap().refuses_keys = true;
        start_recording(&mut harness);
        assert_eq!(take_recorded(&harness), ["once quick"]);

        harness.set_control(false, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(4));
        let command = Command::StartRecording(KEPT_KEY, G1);
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_secs(5));

        assert_eq!(take_recorded(&harness), ["once quick"]);
    }

    /// Ends a recording at four seconds, while the keyboard refuses every change
    /// of its keys, the first time perhaps without an answer.
    fn refused_harness(dir: &TempDir, late_keys: u32) -> (Harness, Arc<Mutex<KeptState>>) {
        let (mut harness, state) = macro_harness(dir, &[(CAPS_LOCK, "once quick 41+0 41-0")]);
        start_recording(&mut harness);
        state.lock().unwrap().refuses_keys = true;
        state.lock().unwrap().late_keys = late_keys;
        take_control_calls(&state);
        harness.take_messages();
        harness.commands.send(Command::StopRecording).unwrap();
        harness.turn_at(Duration::from_secs(4));
        (harness, state)
    }

    /// Returns how often the user heard that the control is not possible.
    fn control_failures(harness: &Harness) -> usize {
        let failures = failures(&harness.take_messages()).into_iter();
        failures
            .filter(|failure| failure.action == FailedAction::TakeControl)
            .count()
    }

    #[test]
    fn keys_that_do_not_come_back_end_the_control_after_the_usual_tries() {
        for late_keys in [0, 1] {
            let dir = TempDir::new(&format!("keys-refused-{late_keys}"));
            let (mut harness, state) = refused_harness(&dir, late_keys);
            assert_eq!(take_control_calls(&state), ["stop"], "{late_keys}");
            assert_eq!(control_failures(&harness), 0, "{late_keys}");

            for second in 5..60 {
                harness.turn_at(Duration::from_secs(second));
            }

            let tries = ["start", "stop", "start", "stop"];
            assert_eq!(take_control_calls(&state), tries, "{late_keys}");
            assert_eq!(control_failures(&harness), 1, "{late_keys}");
            assert_eq!(harness.take_outputs(), [], "{late_keys}");
            // Without power it forgets the keys, so a refusal does no harm.
            state.lock().unwrap().gone = true;
            harness.turn_at(Duration::from_secs(61));
            state.lock().unwrap().gone = false;
            state.lock().unwrap().taken = None;
            harness.will_find(vec![kept_keyboard(&state)]);
            harness.device_arrives_at(Duration::from_secs(80));
            harness.turn_at(Duration::from_secs(81));
            assert_eq!(take_control_calls(&state), ["start", "show"], "{late_keys}");
        }
    }

    #[test]
    fn failed_control_is_over_when_it_works_or_is_switched_off() {
        for is_switched_off in [false, true] {
            let dir = TempDir::new(&format!("control-over-{is_switched_off}"));
            let (mut harness, state) = refused_harness(&dir, 0);
            for second in 5..60 {
                harness.turn_at(Duration::from_secs(second));
            }
            let messages = harness.take_messages();
            let failed = failures(&messages);
            assert_eq!(failed.len(), 1, "{failed:?}");
            assert_eq!(ended(&messages), [], "a start alone proves nothing");

            if is_switched_off {
                harness.set_control(false, WheelAction::Nothing);
            } else {
                state.lock().unwrap().refuses_keys = false;
                harness.set_control(true, WheelAction::Nothing);
            }
            harness.turn_at(Duration::from_secs(60));

            assert_eq!(ended(&harness.take_messages()), failed);
        }
    }

    #[test]
    fn failed_control_is_over_with_the_next_sign_of_life() {
        let dir = TempDir::new("control-over-alive");
        let (mut harness, _state) = effect_harness(&dir, "wave rainbow right 3");
        let failure = DeviceFailure {
            device: harness.worker.slots[0].key,
            action: FailedAction::TakeControl,
            setting: None,
            reason: FailureReason::TimedOut,
        };
        harness.turn_at(Duration::from_secs(3) + SIGN_OF_LIFE);
        harness.worker.report_failure(failure);
        harness.turn_at(Duration::from_millis(3010) + SIGN_OF_LIFE);
        assert_eq!(ended(&harness.take_messages()), []);

        harness.turn_at(Duration::from_secs(4) + 2 * SIGN_OF_LIFE);

        assert_eq!(ended(&harness.take_messages()), [failure]);
    }

    #[test]
    fn keys_come_back_when_the_keyboard_refuses_them_only_for_a_moment() {
        let dir = TempDir::new("keys-refused-once");
        let (mut harness, state) = refused_harness(&dir, 0);
        state.lock().unwrap().refuses_keys = false;

        harness.turn_at(Duration::from_secs(5));

        assert_eq!(state.lock().unwrap().taken, Some(vec![CAPS_LOCK]));
        assert_eq!(take_control_calls(&state), ["stop", "start", "show"]);
        // All keys are known again, so it may refuse a later recording.
        harness.set_control(true, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(6));
        state.lock().unwrap().refuses_keys = true;
        harness.send_control(with_key(CAPS_LOCK, "mute"));
        harness.turn_at(Duration::from_secs(7));
        assert!(!take_control_calls(&state).contains(&"stop"));
    }

    #[test]
    fn keys_that_may_be_silent_are_remembered_for_a_new_handle() {
        let dir = TempDir::new("keys-refused-handle");
        // Two lost replies: the handle is closed, but nothing was unplugged.
        let (mut harness, state) = refused_harness(&dir, 2);
        assert!(harness.worker.slots[0].device.is_none());
        // A change meanwhile finds no keyboard, which is no unplugging either.
        harness.apply_to_kept(brightness(50));
        harness.will_find(vec![kept_keyboard(&state)]);
        take_control_calls(&state);

        for second in 5..60 {
            harness.turn_at(Duration::from_secs(second));
        }

        let calls = take_control_calls(&state);
        assert!(calls.contains(&"start"), "{calls:?}");
        assert!(!calls.contains(&"show"), "{calls:?}");
        assert_eq!(control_failures(&harness), 1);
    }

    #[test]
    fn log_does_not_claim_that_silent_keys_came_back() {
        for is_exit in [false, true] {
            let dir = TempDir::new(&format!("keys-refused-log-{is_exit}"));
            let (mut harness, state) = macro_harness(&dir, &[(CAPS_LOCK, "once quick 41+0 41-0")]);
            let log = dir.0.join("log.txt");
            harness.worker.log_to(&log, LOG_LIMIT).unwrap();
            state.lock().unwrap().refuses_keys = true;

            if is_exit {
                harness.worker.finish();
            } else {
                harness.set_control(false, WheelAction::Nothing);
                harness.turn_at(Duration::from_secs(3));
            }

            let text = fs::read_to_string(&log).unwrap();
            assert!(text.contains("stop control: failed"), "{text}");
            assert!(text.contains("some keys may not type"), "{text}");
        }
    }

    #[test]
    fn recording_ends_when_the_keyboard_refuses_its_keys() {
        // With a key taken before, or with a first try that may have worked.
        let macros = [(CAPS_LOCK, "once quick 41+0 41-0")];
        for (keys, late_keys) in [(&macros[..], 0), (&macros[..], 1), (&[], 1)] {
            let dir = TempDir::new(&format!("macro-record-start-{}-{late_keys}", keys.len()));
            let (mut harness, state) = macro_harness(&dir, keys);
            state.lock().unwrap().refuses_keys = true;
            state.lock().unwrap().late_keys = late_keys;

            start_recording(&mut harness);

            assert_eq!(take_recorded(&harness), ["once quick"]);
            assert_eq!(take_control_calls(&state), ["stop"]);
            state.lock().unwrap().refuses_keys = false;
            harness.turn_at(Duration::from_secs(4));
            let taken: Vec<PartId> = keys.iter().map(|&(part, _)| part).collect();
            assert_eq!(state.lock().unwrap().taken, Some(taken));
            assert_eq!(take_recorded(&harness), [""; 0]);
        }
    }

    #[test]
    fn every_recording_asks_a_keyboard_that_refused_its_keys_again() {
        let dir = TempDir::new("macro-record-again");
        let (mut harness, state) = macro_harness(&dir, &[]);
        state.lock().unwrap().refuses_keys = true;
        start_recording(&mut harness);
        assert_eq!(take_recorded(&harness), ["once quick"]);

        start_recording(&mut harness);

        assert_eq!(take_recorded(&harness), ["once quick"]);
        assert!(!take_control_calls(&state).contains(&"stop"));
    }

    #[test]
    fn macro_once_plays_to_the_end_without_its_key() {
        let dir = TempDir::new("macro-once");
        let copy = format!("once {COPY}");
        let (mut harness, state) = macro_harness(&dir, &[(G1, &copy)]);
        let press = [InputEvent::Down(G1), InputEvent::Up(G1)];

        play(&mut harness, &state, &press, Duration::from_secs(3));
        assert_eq!(harness.take_outputs(), [Output::KeyDown(0xA2)]);
        // Pressed again meanwhile it does nothing.
        play(&mut harness, &state, &press, Duration::from_millis(3050));
        assert_eq!(harness.take_outputs(), []);
        assert_eq!(
            harness.worker.slots[0].work_wakes_at(),
            Some(harness.start + Duration::from_millis(3100))
        );
        for millis in [3100, 3150, 3170] {
            harness.turn_at(Duration::from_millis(millis));
        }

        assert_eq!(
            harness.take_outputs(),
            [
                Output::KeyDown(0x43),
                Output::KeyUp(0x43),
                Output::KeyUp(0xA2)
            ]
        );
        // The timer ends with it.
        assert_eq!(
            harness.worker.slots[0].work_wakes_at(),
            Some(harness.start + Duration::from_secs(1) + SIGN_OF_LIFE)
        );
        play(&mut harness, &state, &press, Duration::from_secs(4));
        assert_eq!(harness.take_outputs(), [Output::KeyDown(0xA2)]);
    }

    #[test]
    fn macro_that_repeats_stops_at_the_release_or_the_second_press() {
        let (down, up) = (InputEvent::Down(G1), InputEvent::Up(G1));
        for (mode, start, stop) in [
            ("while_held", vec![down], vec![up]),
            ("until_pressed", vec![down, up], vec![down, up]),
            ("times:255", vec![down, up], vec![down, up]),
        ] {
            let dir = TempDir::new(&format!("macro-{}", mode.replace(':', "-")));
            let (mut harness, state) = macro_harness(&dir, &[(G1, &format!("{mode} {COPY}"))]);

            play(&mut harness, &state, &start, Duration::from_secs(3));
            for millis in [3100, 3150, 3170, 3180, 3280] {
                harness.turn_at(Duration::from_millis(millis));
            }
            assert_eq!(
                harness.take_outputs()[4..],
                [Output::KeyDown(0xA2), Output::KeyDown(0x43)],
                "{mode} starts over"
            );
            play(&mut harness, &state, &stop, Duration::from_millis(3290));

            assert_eq!(
                harness.take_outputs(),
                [Output::KeyUp(0x43), Output::KeyUp(0xA2)],
                "{mode}"
            );
            harness.turn_at(Duration::from_secs(4));
            assert_eq!(harness.take_outputs(), [], "{mode}");
        }
    }

    #[test]
    fn macro_that_plays_several_times_ends_by_itself() {
        let dir = TempDir::new("macro-times");
        let tap = "times:3 recorded 43+0 43-50";
        let (mut harness, state) = macro_harness(&dir, &[(G1, tap)]);
        let press = [InputEvent::Down(G1), InputEvent::Up(G1)];
        play(&mut harness, &state, &press, Duration::from_secs(3));

        for millis in [3050, 3060, 3110, 3120, 3170] {
            harness.turn_at(Duration::from_millis(millis));
        }

        let tap = [Output::KeyDown(0x43), Output::KeyUp(0x43)];
        assert_eq!(harness.take_outputs(), tap.repeat(3));
        // The timer ends with it.
        assert_eq!(
            harness.worker.slots[0].work_wakes_at(),
            Some(harness.start + Duration::from_secs(1) + SIGN_OF_LIFE)
        );
        // The next press plays all of them again.
        play(&mut harness, &state, &press, Duration::from_secs(4));
        for millis in [4050, 4060, 4110, 4120, 4170, 4500] {
            harness.turn_at(Duration::from_millis(millis));
        }
        assert_eq!(harness.take_outputs(), tap.repeat(3));
    }

    /// Shift and W, let go of before D goes down, and W once more.
    const RUN: &str = "held_down recorded a0+0 57+10 57-50 a0-20 44+30 44-10 57+10 57-10";

    #[test]
    fn macro_that_holds_its_keys_lets_them_go_at_the_second_press() {
        let dir = TempDir::new("macro-held-down");
        let (mut harness, state) = macro_harness(&dir, &[(G1, RUN)]);
        let press = [InputEvent::Down(G1), InputEvent::Up(G1)];

        play(&mut harness, &state, &press, Duration::from_secs(3));
        harness.turn_at(Duration::from_millis(3010));
        harness.turn_at(Duration::from_millis(3110));

        assert_eq!(
            harness.take_outputs(),
            [0xA0, 0x57, 0x44].map(Output::KeyDown)
        );
        // Only the sign of life is left to wake the worker.
        assert_eq!(
            harness.worker.slots[0].work_wakes_at(),
            Some(harness.start + Duration::from_secs(1) + SIGN_OF_LIFE)
        );
        harness.turn_at(Duration::from_secs(20));
        assert_eq!(harness.take_outputs(), []);
        play(&mut harness, &state, &press, Duration::from_secs(21));
        assert_eq!(
            harness.take_outputs(),
            [0x44, 0x57, 0xA0].map(Output::KeyUp)
        );
        harness.turn_at(Duration::from_secs(22));
        assert_eq!(harness.take_outputs(), []);

        // The third press starts anew.
        play(&mut harness, &state, &press, Duration::from_secs(23));
        assert_eq!(harness.take_outputs(), [Output::KeyDown(0xA0)]);
    }

    #[test]
    fn macro_that_holds_its_keys_ends_before_all_are_down() {
        let dir = TempDir::new("macro-held-down-early");
        let (mut harness, state) = macro_harness(&dir, &[(G1, RUN)]);
        let press = [InputEvent::Down(G1), InputEvent::Up(G1)];
        play(&mut harness, &state, &press, Duration::from_secs(3));
        harness.turn_at(Duration::from_millis(3010));
        harness.take_outputs();

        play(&mut harness, &state, &press, Duration::from_millis(3050));

        assert_eq!(harness.take_outputs(), [0x57, 0xA0].map(Output::KeyUp));
        harness.turn_at(Duration::from_secs(4));
        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn macros_that_hold_the_same_key_let_it_go_with_the_last_one() {
        let dir = TempDir::new("macro-held-down-shared");
        let walk = "held_down recorded 57+0 57-50";
        let tap = "once recorded 57+0 57-50";
        let caps = CAPS_LOCK;
        let macros = [
            (G1, "held_down quick a0+0 57+0 57-0 a0-0"),
            (G2, walk),
            (caps, tap),
        ];
        let (mut harness, state) = macro_harness(&dir, &macros);
        let press = |part| [InputEvent::Down(part), InputEvent::Up(part)];
        play(&mut harness, &state, &press(G1), Duration::from_secs(3));
        harness.turn_at(Duration::from_millis(3010));
        play(&mut harness, &state, &press(G2), Duration::from_secs(4));
        harness.take_outputs();

        // One that plays once does not let go of it either.
        play(&mut harness, &state, &press(caps), Duration::from_secs(5));
        harness.turn_at(Duration::from_millis(5050));
        assert_eq!(harness.take_outputs(), [Output::KeyDown(0x57)]);
        play(&mut harness, &state, &press(G1), Duration::from_secs(6));
        assert_eq!(harness.take_outputs(), [Output::KeyUp(0xA0)]);
        play(&mut harness, &state, &press(G2), Duration::from_secs(7));
        assert_eq!(harness.take_outputs(), [Output::KeyUp(0x57)]);
    }

    /// Starts a worker whose G1 holds Shift and W down since three seconds after its
    /// start, or only Shift yet if not `all_down`.
    fn holding_harness(dir: &TempDir, all_down: bool) -> (Harness, Arc<Mutex<KeptState>>) {
        let hold = "held_down recorded a0+0 57+100 57-9 a0-9";
        let (mut harness, state) = macro_harness(dir, &[(G1, hold)]);
        let press = [InputEvent::Down(G1), InputEvent::Up(G1)];
        play(&mut harness, &state, &press, Duration::from_secs(3));
        if all_down {
            harness.turn_at(Duration::from_millis(3100));
        }
        assert_eq!(harness.take_outputs().len(), 1 + usize::from(all_down));
        (harness, state)
    }

    #[test]
    fn macro_that_holds_its_keys_lets_go_with_every_command_that_ends_it() {
        let hold = "held_down recorded a0+0 57+100 57-9 a0-9";
        let mut other_work = with_macros(&[(G1, hold)]);
        other_work.keys.insert(G1, KeyAction::Nothing);
        for (name, command) in [
            (
                "profile",
                Command::SwitchProfile(KEPT_KEY, with_macros(&[(G1, hold)])),
            ),
            ("recording", Command::StartRecording(KEPT_KEY, G1)),
            ("lock", Command::SetSession(locked_if(true))),
            ("work", Command::SetControl(KEPT_KEY, other_work)),
        ] {
            for all_down in [true, false] {
                let dir = TempDir::new(&format!("macro-held-down-{name}-{all_down}"));
                let (mut harness, _) = holding_harness(&dir, all_down);

                harness.commands.send(command.clone()).unwrap();
                harness.turn_at(Duration::from_millis(3101));

                let ups = [Output::KeyUp(0x57), Output::KeyUp(0xA0)];
                let down = if all_down { &ups[..] } else { &ups[1..] };
                assert_eq!(harness.take_outputs(), down, "{name}, {all_down}");
                harness.turn_at(Duration::from_secs(5));
                assert_eq!(harness.take_outputs(), [], "{name}, {all_down}");
            }
        }
    }

    #[test]
    fn macros_play_at_once_and_share_their_keys() {
        let dir = TempDir::new("macro-shared");
        let (mut harness, state) = macro_harness(
            &dir,
            &[
                (G1, "once recorded a2+0 a2-100"),
                (G2, "while_held recorded a2+0 41+10 41-900 a2-0"),
            ],
        );

        let both = [InputEvent::Down(G1), InputEvent::Down(G2)];
        play(&mut harness, &state, &both, Duration::from_secs(3));
        harness.turn_at(Duration::from_millis(3010));
        harness.take_outputs();
        harness.turn_at(Duration::from_millis(3100));
        assert_eq!(harness.take_outputs(), [], "the other one holds Ctrl");
        let up = [InputEvent::Up(G2)];
        play(&mut harness, &state, &up, Duration::from_millis(3200));

        assert_eq!(
            harness.take_outputs(),
            [Output::KeyUp(0x41), Output::KeyUp(0xA2)]
        );
    }

    #[test]
    fn macro_leaves_a_key_down_that_a_button_holds() {
        let dir = TempDir::new("macro-button");
        let (mut harness, state) = macro_harness(&dir, &[(G1, "once recorded 7d+0 7d-100")]);

        // G2 is F14 until it is changed.
        let both = [InputEvent::Down(G2), InputEvent::Down(G1)];
        play(&mut harness, &state, &both, Duration::from_secs(3));
        harness.take_outputs();
        harness.turn_at(Duration::from_millis(3100));
        assert_eq!(harness.take_outputs(), []);
        let up = [InputEvent::Up(G2)];
        play(&mut harness, &state, &up, Duration::from_millis(3200));

        assert_eq!(harness.take_outputs(), [Output::KeyUp(0x7D)]);
    }

    #[test]
    fn key_with_other_work_lets_go_of_its_macro_first() {
        for action in ["key:43", "mute", "nothing"] {
            let dir = TempDir::new(&format!("macro-new-work-{}", action.replace(':', "-")));
            let slow = "once recorded a2+0 41+9000 41-0 a2-0";
            let (mut harness, state) = macro_harness(&dir, &[(G1, slow)]);
            let press = [InputEvent::Down(G1), InputEvent::Up(G1)];
            play(&mut harness, &state, &press, Duration::from_secs(3));
            assert_eq!(harness.take_outputs(), [Output::KeyDown(0xA2)]);

            // The new work and the next press come in one turn.
            harness.send_control(with_key(G1, action));
            play(&mut harness, &state, &press, Duration::from_secs(4));
            harness.turn_at(Duration::from_secs(5));

            let outputs = harness.take_outputs();
            assert_eq!(outputs[0], Output::KeyUp(0xA2), "{action}");
            let downs = |out: &&Output| matches!(out, Output::KeyDown(_));
            let ups = outputs.len() - outputs.iter().filter(downs).count();
            assert_eq!(ups, outputs.iter().filter(downs).count() + 1, "{action}");
        }
    }

    #[test]
    fn macro_lets_go_with_every_way_out() {
        let modes = ["until_pressed", "held_down"];
        for (way, mode) in WayOut::ALL
            .into_iter()
            .flat_map(|way| modes.map(|mode| (way, mode)))
        {
            let dir = TempDir::new(&format!("macro-out-{way:?}-{mode}"));
            let endless = format!("{mode} recorded a2+0 43+0 43-10000 a2-0");
            let (mut harness, state) = macro_harness(&dir, &[(G1, &endless)]);
            let press = [InputEvent::Down(G1), InputEvent::Up(G1)];
            play(&mut harness, &state, &press, Duration::from_millis(50_900));
            harness.turn_at(Duration::from_millis(50_910));
            assert_eq!(harness.take_outputs().len(), 2);

            way.take(&mut harness, &state);

            assert_eq!(
                harness.take_outputs(),
                [Output::KeyUp(0x43), Output::KeyUp(0xA2)],
                "{way:?}, {mode}"
            );
            harness.turn_at(Duration::from_secs(70));
            assert_eq!(harness.take_outputs(), [], "{way:?}, {mode}");
        }
    }

    #[test]
    fn macro_stops_only_when_it_is_changed_itself() {
        // The second one has its key down and nothing left to send.
        for mode in ["until_pressed", "held_down"] {
            let endless = format!("{mode} recorded 43+0 43-10000");
            let same = with_macros(&[(G1, &endless)]);
            let mut other_color = same.clone();
            other_color.color = RgbColor::new(255, 0, 0);
            let mut other_work = same.clone();
            other_work.keys.insert(G1, KeyAction::Nothing);
            let other_mode = with_macros(&[(G1, "once recorded 43+0 43-10000")]);
            let shorter = PressChange::HeldFor(Duration::from_millis(50));
            let corrected = same.clone().with(ControlChange::MacroPress(G1, 0, shorter));
            let removed = ControlChange::MacroPress(G1, 0, PressChange::Remove);
            let removed = same.clone().with(removed);
            let recorded = with_macros(&[(G1, &format!("{mode} recorded 41+0 41-10000"))]);
            let mut other_key = same.clone();
            other_key.keys.insert(CAPS_LOCK, KeyAction::Nothing);
            for (name, config, stops) in [
                ("key", other_key, false),
                ("color", other_color, false),
                ("work", other_work, true),
                ("mode", other_mode, true),
                ("press", corrected, true),
                ("removed", removed, true),
                ("recorded", recorded, true),
            ] {
                let dir = TempDir::new(&format!("macro-changed-{mode}-{name}"));
                let (mut harness, state) = macro_harness(&dir, &[(G1, &endless)]);
                let press = [InputEvent::Down(G1), InputEvent::Up(G1)];
                play(&mut harness, &state, &press, Duration::from_secs(3));
                harness.take_outputs();

                harness.send_control(config);
                harness.turn_at(Duration::from_secs(4));

                let expected = if stops {
                    vec![Output::KeyUp(0x43)]
                } else {
                    Vec::new()
                };
                assert_eq!(harness.take_outputs(), expected, "{mode}, {name}");
            }
        }
    }

    #[test]
    fn macro_makes_no_locked_shortcut() {
        let dir = TempDir::new("macro-locked");
        let mut config = with_macros(&[
            (G1, "once recorded a4+0 09+0 09-0 a4-0"),
            (G2, "once recorded 5b+0 44+0 44-0 5b-0"),
        ]);
        config.shortcuts = [Shortcut::AltTab, Shortcut::WindowsKey].into();
        let (mut harness, state) = macro_harness(&dir, &[]);
        harness.send_control(config);
        press_lock(&mut harness, &state);
        harness.take_outputs();

        let down = [InputEvent::Down(G1), InputEvent::Down(G2)];
        play(&mut harness, &state, &down, Duration::from_secs(3));
        for pause in [10, 20, 30] {
            harness.turn_at(Duration::from_millis(3000 + pause));
        }

        assert_eq!(
            harness.take_outputs(),
            [
                Output::KeyDown(0xA4),
                Output::KeyDown(0x44),
                Output::KeyUp(0x44),
                Output::KeyUp(0xA4),
            ]
        );
    }

    #[test]
    fn held_key_makes_no_locked_shortcut_with_a_macro() {
        let dir = TempDir::new("macro-locked-repeat");
        let mut config = with_macros(&[(G1, "until_pressed recorded 41+0 41-900 a4+0 a4-9000")]);
        config.keys.insert(G2, parse_action("key:09").unwrap());
        config.shortcuts = [Shortcut::AltTab].into();
        let (mut harness, state) = macro_harness(&dir, &[]);
        harness.send_control(config);
        press_lock(&mut harness, &state);
        harness.take_outputs();

        // Tab repeats from 3.5 seconds on, Alt goes down at 3.91 seconds.
        let down = [InputEvent::Down(G1), InputEvent::Down(G2)];
        play(&mut harness, &state, &down, Duration::from_secs(3));
        harness.turn_at(Duration::from_millis(3500));
        assert_eq!(harness.take_outputs().last(), Some(&Output::KeyDown(0x09)));
        harness.turn_at(Duration::from_millis(3900));
        harness.turn_at(Duration::from_millis(3910));
        assert_eq!(harness.take_outputs().last(), Some(&Output::KeyDown(0xA4)));
        harness.turn_at(Duration::from_millis(4000));

        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn macro_key_up_that_windows_did_not_take_is_sent_after_the_unlock() {
        let dir = TempDir::new("macro-unsent");
        let endless = "until_pressed recorded 43+0 43-10000";
        let (mut harness, state) = macro_harness(&dir, &[(G1, endless)]);
        let down = [InputEvent::Down(G1)];
        play(&mut harness, &state, &down, Duration::from_secs(3));
        harness.take_outputs();

        for (second, paused) in [(4, true), (5, false)] {
            let command = Command::SetSession(locked_if(paused));
            harness.commands.send(command).unwrap();
            harness.worker.environment.refuses_output = paused;
            harness.turn_at(Duration::from_secs(second));
        }

        assert_eq!(harness.take_outputs(), [Output::KeyUp(0x43)]);
    }

    #[test]
    fn log_never_tells_of_a_macro() {
        let dir = TempDir::new("macro-log");
        let (mut harness, state) = macro_harness(&dir, &[(G1, &format!("once {COPY}"))]);
        let log = dir.0.join("log.txt");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        let before = fs::read_to_string(&log).unwrap();

        let press = [InputEvent::Down(G1), InputEvent::Up(G1)];
        play(&mut harness, &state, &press, Duration::from_millis(2500));
        start_recording(&mut harness);
        let typed = [InputEvent::Down(PartId(4)), InputEvent::Up(PartId(4))];
        play(&mut harness, &state, &typed, Duration::from_secs(4));
        harness.commands.send(Command::StopRecording).unwrap();
        harness.turn_at(Duration::from_secs(5));

        assert_eq!(take_recorded(&harness).len(), 1);
        assert_eq!(fs::read_to_string(&log).unwrap(), before);
    }

    const A: PartId = PartId(4);

    /// Returns choices that keep the control, with the effect `text`.
    fn with_effect(text: &str) -> ControlConfig {
        ControlConfig {
            source: Source::App,
            effect: text.parse().unwrap(),
            wheel: WheelAction::Nothing,
            ..ControlConfig::default()
        }
    }

    /// Starts a worker whose keyboard shows the effect `text` since two
    /// seconds after its start.
    fn effect_harness(dir: &TempDir, text: &str) -> (Harness, Arc<Mutex<KeptState>>) {
        let (mut harness, state) = controlled_harness(dir, WheelAction::Nothing);
        harness.send_control(with_effect(text));
        harness.turn_at(Duration::from_secs(2));
        take_control_calls(&state);
        (harness, state)
    }

    /// Runs the worker from `from` to `to` in milliseconds as its timers wake
    /// it. Returns how many pictures the keyboard got.
    fn run_timers(harness: &mut Harness, state: &Mutex<KeptState>, from: u64, to: u64) -> usize {
        take_control_calls(state);
        let end = harness.start + Duration::from_millis(to);
        harness.turn_at(Duration::from_millis(from));
        while let Some(at) = harness.worker.slots[0]
            .work_wakes_at()
            .filter(|&at| at < end)
        {
            harness.turn_at(at - harness.start);
        }
        let calls = take_control_calls(state);
        calls.into_iter().filter(|&call| call == "show").count()
    }

    fn color_of_a(state: &Mutex<KeptState>) -> RgbColor {
        state.lock().unwrap().frame.as_ref().unwrap().color(A)
    }

    #[test]
    fn moving_effect_sends_at_most_20_pictures_a_second() {
        for (effect, most) in [
            ("static", 0),
            ("breathing 3", 10),
            ("cycle 1", 5),
            ("wave rainbow right 3", 20),
            ("glow 3", 0),
            ("ripple 3", 0),
            ("rain 3", 20),
            ("sweep 3", 20),
            ("spiral 3", 20),
            ("twinkle 3", 10),
            ("fire 3", 20),
            ("aurora 3", 10),
            ("gradient", 0),
            ("heat", 0),
            ("sparks 3", 0),
            ("music", 0),
        ] {
            let dir = TempDir::new("effect-rate");
            let (mut harness, state) = effect_harness(&dir, effect);

            let shown = run_timers(&mut harness, &state, 2001, 7001);

            assert!(shown <= 5 * most, "{effect}: {shown}");
            assert!(shown >= 5 * most * 4 / 5, "{effect}: {shown}");
            assert!(state.lock().unwrap().taken.iter().all(Vec::is_empty));
        }
    }

    /// Returns choices with the effect `text` and a rainbow around the keys.
    fn with_rainbow(text: &str) -> ControlConfig {
        ControlConfig {
            edge: EdgeLight::Rainbow,
            ..with_effect(text)
        }
    }

    #[test]
    fn rainbow_of_the_edge_has_a_timer_also_with_still_keys() {
        for text in ["static", "gradient", "heat"] {
            let dir = TempDir::new("edge-rainbow");
            let (mut harness, state) = effect_harness(&dir, text);
            let keys = color_of_a(&state);
            harness.send_control(with_rainbow(text));

            let shown = run_timers(&mut harness, &state, 2500, 7500);

            assert!((45..=51).contains(&shown), "{text}: {shown}");
            assert_eq!(color_of_a(&state), keys, "{text}");
            harness.send_control(with_effect(text));
            harness.turn_at(Duration::from_secs(8));
            assert_eq!(run_timers(&mut harness, &state, 8001, 12_000), 0, "{text}");
        }
    }

    #[test]
    fn rainbow_of_the_edge_goes_on_with_another_speed_effect_or_profile() {
        let dir = TempDir::new("edge-goes-on");
        let (mut harness, state) = effect_harness(&dir, "static");
        harness.send_control(with_rainbow("wave rainbow right 2"));
        run_timers(&mut harness, &state, 2100, 9500);
        for (number, text) in ["wave rainbow right 3", "static", "fire 1"]
            .iter()
            .enumerate()
        {
            let at = Duration::from_millis(9500 + 10 * u64::try_from(number).unwrap());
            harness.turn_at(at);
            let last = state.lock().unwrap().frame.clone().unwrap();

            let command = Command::SwitchProfile(KEPT_KEY, with_rainbow(text));
            harness.commands.send(command).unwrap();
            harness.turn_at(at + Duration::from_millis(1));

            let first = state.lock().unwrap().frame.clone().unwrap();
            // Lights of the edge, the ring and the logo.
            for part in [138, 150, 160, 175, 182, 190].map(PartId) {
                let (one, other) = (last.color(part), first.color(part));
                let step = one.r.abs_diff(other.r).max(one.g.abs_diff(other.g));
                assert!(step < 30, "{text}: {one} to {other}");
            }
        }
    }

    #[test]
    fn pressed_key_shows_at_once_beside_the_rainbow_of_the_edge() {
        for (text, is_at_once) in [
            ("glow 2", true),
            ("ripple 2", true),
            ("sparks 2", true),
            // It has enough time.
            ("heat", false),
        ] {
            let dir = TempDir::new("edge-press");
            let (mut harness, state) = effect_harness(&dir, text);
            harness.send_control(with_rainbow(text));
            // Also when the last key is dark, but not forgotten yet.
            for until in [3000, 5000] {
                run_timers(&mut harness, &state, until - 900, until);
                let before = color_of_a(&state);
                let next = harness.worker.slots[0].work_wakes_at().unwrap();
                let next = next - harness.start;

                let typed = [InputEvent::Typed(A)];
                let at = next.saturating_sub(Duration::from_millis(40));
                play(&mut harness, &state, &typed, at);

                assert_eq!(color_of_a(&state) != before, is_at_once, "{text}");
                harness.turn_at(next);
                harness.turn_at(next + Duration::from_millis(20));
                assert_ne!(color_of_a(&state), before, "{text}");
            }
        }
    }

    #[test]
    fn effect_without_movement_has_no_timer() {
        for effect in [
            "static", "gradient", "glow 2", "ripple 2", "sparks 2", "heat",
        ] {
            let dir = TempDir::new("effect-still");
            let (mut harness, _state) = effect_harness(&dir, effect);
            harness.turn_at(Duration::from_millis(2010));

            assert_eq!(
                harness.worker.slots[0].work_wakes_at(),
                Some(harness.start + Duration::from_secs(1) + SIGN_OF_LIFE),
                "{effect}: only the sign of life"
            );
        }
    }

    #[test]
    fn late_turn_skips_pictures() {
        let dir = TempDir::new("effect-late");
        let (mut harness, state) = effect_harness(&dir, "wave rainbow right 3");

        harness.turn_at(Duration::from_secs(12));
        harness.turn_at(Duration::from_secs(12));

        assert_eq!(take_control_calls(&state), ["show"]);
    }

    #[test]
    fn slow_keyboard_gets_time_between_two_pictures() {
        let dir = TempDir::new("effect-slow");
        let (mut harness, state) = effect_harness(&dir, "wave rainbow right 3");
        state.lock().unwrap().show_time = Duration::from_millis(60);

        harness.turn_at(Duration::from_secs(3));

        assert!(harness.worker.events_waiting, "the keys come first");
        let next = harness.worker.slots[0].work_wakes_at().unwrap();
        assert!(next >= harness.start + Duration::from_millis(3120));
    }

    #[test]
    fn picture_without_an_answer_is_tried_once_more_after_the_keys() {
        let dir = TempDir::new("effect-timeout");
        let (mut harness, state) = effect_harness(&dir, "wave rainbow right 3");
        state.lock().unwrap().show_errors = [Error::Timeout].into();

        harness.turn_at(Duration::from_secs(3));
        assert_eq!(take_control_calls(&state), ["show"], "not at once");
        let press = [InputEvent::Down(PartId(131)), InputEvent::Up(PartId(131))];
        play(&mut harness, &state, &press, Duration::from_millis(3100));
        assert_eq!(harness.take_outputs().len(), 2);
        assert_eq!(take_control_calls(&state), [""; 0]);
        assert!(run_timers(&mut harness, &state, 3200, 6000) > 10);

        state.lock().unwrap().show_errors = [Error::Timeout, Error::Timeout].into();
        harness.turn_at(Duration::from_secs(7));
        harness.turn_at(Duration::from_secs(9));

        assert_eq!(take_control_calls(&state), ["show", "show", "stop"]);
        assert!(harness.worker.slots[0].connected);
    }

    #[test]
    fn link_is_lost_only_if_stop_gets_no_answer_after_late_pictures() {
        let no_reply: fn() -> Error = || Error::Timeout;
        let refused: fn() -> Error = || Error::Protocol {
            message: "refused".to_owned(),
        };
        for (error, is_connected) in [(no_reply, false), (refused, true)] {
            let dir = TempDir::new("effect-stop");
            let (mut harness, state) = effect_harness(&dir, "wave rainbow right 3");
            state.lock().unwrap().show_errors = [Error::Timeout, Error::Timeout].into();
            state.lock().unwrap().stop_error = Some(error);

            harness.turn_at(Duration::from_secs(3));
            harness.turn_at(Duration::from_secs(5));

            assert_eq!(take_control_calls(&state), ["show", "show", "stop"]);
            assert_eq!(harness.worker.slots[0].connected, is_connected);
        }
    }

    #[test]
    fn keyboard_whose_moving_pictures_fail_is_given_up_with_one_message() {
        let no_reply: fn() -> Error = || Error::Timeout;
        let refused: fn() -> Error = || Error::Protocol {
            message: "refused".to_owned(),
        };
        for (error, name) in [(no_reply, "no-reply"), (refused, "refused")] {
            let dir = TempDir::new(&format!("effect-{name}"));
            let (mut harness, state) = kept_harness(&dir, false);
            state.lock().unwrap().moving_error = Some(error);
            harness.send_control(with_effect("wave rainbow right 3"));

            run_timers(&mut harness, &state, 1000, 300_000);

            let starts = state.lock().unwrap().starts;
            assert_eq!(starts, 3, "{name}");
            assert_eq!(control_reports(&harness), 1, "{name}");
            assert_eq!(harness.worker.slots[0].work_wakes_at(), None);

            // The user tries another one.
            state.lock().unwrap().moving_error = None;
            harness.send_control(with_effect("wave rainbow right 2"));
            assert!(run_timers(&mut harness, &state, 301_000, 302_000) > 10);
        }
    }

    #[test]
    fn failures_are_forgotten_after_ten_good_seconds_or_a_sign_of_life() {
        for (effect, good_until, starts) in [
            ("wave rainbow right 3", 5_000, 3),
            ("wave rainbow right 3", 14_000, 4),
            ("glow 2", 40_000, 3),
            ("glow 2", 54_000, 4),
            ("rainbow around static", 5_000, 3),
            ("rainbow around static", 14_000, 4),
        ] {
            let dir = TempDir::new("effect-forgiven");
            let (mut harness, state) = kept_harness(&dir, false);
            let refused = || Error::Protocol {
                message: "refused".to_owned(),
            };
            state.lock().unwrap().start_errors = [refused()].into();
            let still = effect.strip_prefix("rainbow around ");
            harness.send_control(still.map_or_else(|| with_effect(effect), with_rainbow));
            run_timers(&mut harness, &state, 1000, good_until);

            state.lock().unwrap().moving_error = Some(refused);
            for second in 0..30 {
                let from = good_until + second * 1000;
                state.lock().unwrap().inputs.push_back(InputEvent::Typed(A));
                run_timers(&mut harness, &state, from, from + 1000);
            }

            let state = state.lock().unwrap();
            assert_eq!(state.starts, starts, "{effect} until {good_until}");
        }
    }

    #[test]
    fn sign_of_life_comes_on_time_during_a_fast_wave() {
        let dir = TempDir::new("effect-alive");
        let (mut harness, state) = effect_harness(&dir, "wave rainbow right 3");
        let due = Duration::from_secs(1) + SIGN_OF_LIFE;
        let mut alive_at = Vec::new();
        let mut at = Duration::from_millis(2001);

        while at < due * 2 {
            harness.turn_at(at);
            if take_control_calls(&state).contains(&"alive") {
                alive_at.push(at);
            }
            let next = harness.worker.slots[0].work_wakes_at().unwrap();
            at = next - harness.start;
        }

        assert_eq!(alive_at, [due, due + SIGN_OF_LIFE]);
    }

    /// Returns the largest difference of one key's color between two pictures.
    fn jump(one: &LightFrame, other: &LightFrame) -> u8 {
        let parts = mygearpanel_devices::K100_LAYOUT.parts();
        let difference = |part: &mygearpanel_core::KeyboardPart| {
            let (a, b) = (one.color(part.id), other.color(part.id));
            let channels = [(a.r, b.r), (a.g, b.g), (a.b, b.b)];
            channels.map(|(a, b)| a.abs_diff(b)).into_iter().max()
        };
        parts.filter_map(difference).max().unwrap()
    }

    #[test]
    fn changed_option_or_profile_of_the_same_kind_goes_on_without_a_jump() {
        for (before, after, step) in [
            ("breathing 2", "breathing 3", 12),
            ("breathing 1", "breathing 1 left #112233", 12),
            ("breathing 3", "breathing 1", 12),
            ("cycle 1", "cycle 3", 20),
            ("wave rainbow right 2", "wave rainbow right 1", 30),
            ("wave rainbow right 1", "wave rainbow right 3", 30),
            ("rain 1", "rain 3", 64),
            ("rain 3", "rain 1", 64),
            ("sweep 3", "sweep 1", 64),
            ("spiral 1", "spiral 3", 40),
            ("twinkle 3", "twinkle 2", 64),
            ("twinkle 1", "twinkle 3", 64),
            ("fire 1", "fire 3", 64),
            ("fire 3", "fire 2", 64),
            ("aurora 1", "aurora 3", 16),
            ("aurora 3", "aurora 1", 16),
        ] {
            for is_profile in [false, true] {
                let dir = TempDir::new("effect-continues");
                let (mut harness, state) = effect_harness(&dir, before);
                // In the middle of a breath, when it is darkest.
                run_timers(&mut harness, &state, 2001, 4500);
                harness.turn_at(Duration::from_millis(4500));
                let last = state.lock().unwrap().frame.clone().unwrap();

                let config = with_effect(after);
                harness
                    .commands
                    .send(if is_profile {
                        Command::SwitchProfile(KEPT_KEY, config)
                    } else {
                        Command::SetControl(KEPT_KEY, config)
                    })
                    .unwrap();
                harness.turn_at(Duration::from_millis(4501));
                let first = state.lock().unwrap().frame.clone().unwrap();

                let jump = jump(&last, &first);
                assert!(jump <= step, "{before} to {after}: {jump}");
            }
        }
    }

    #[test]
    fn fn_lights_up_like_a_key_that_types_and_does_nothing_else() {
        const FN: PartId = PartId(122);
        let mut lights = Vec::new();
        for input in [InputEvent::Typed(FN), InputEvent::Down(FN)] {
            let dir = TempDir::new("glow-fn");
            let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
            let mut config = with_effect("glow #ff0000 3");
            // Only a file changed by hand gives it work.
            config.keys.insert(FN, parse_action("key:43").unwrap());
            harness.send_control(config);
            harness.turn_at(Duration::from_secs(2));
            harness.take_outputs();

            let inputs = [input, InputEvent::Up(FN)];
            play(&mut harness, &state, &inputs, Duration::from_millis(3000));
            harness.turn_at(Duration::from_millis(3050));

            assert_eq!(harness.take_outputs(), []);
            lights.push(state.lock().unwrap().frame.clone().unwrap());
        }
        assert_eq!(lights[0], lights[1]);
        assert_ne!(lights[0].color(FN), lights[0].color(PartId(4)), "it is lit");
    }

    #[test]
    fn glow_goes_on_at_another_speed() {
        let dir = TempDir::new("glow-speed");
        let (mut harness, state) = effect_harness(&dir, "glow #ff0000 3");
        play(
            &mut harness,
            &state,
            &[InputEvent::Typed(A)],
            Duration::from_secs(3),
        );
        harness.turn_at(Duration::from_millis(3200));
        let last = state.lock().unwrap().frame.clone().unwrap();

        harness.send_control(with_effect("glow #ff0000 1"));
        harness.turn_at(Duration::from_millis(3201));

        let first = state.lock().unwrap().frame.clone().unwrap();
        assert!(jump(&last, &first) <= 3);
        // Half of the slow time is left.
        run_timers(&mut harness, &state, 3202, 3900);
        assert_ne!(color_of_a(&state), ControlConfig::default().color);
        run_timers(&mut harness, &state, 3901, 4100);
        assert_eq!(color_of_a(&state), ControlConfig::default().color);
    }

    #[test]
    fn press_after_the_glow_ended_waits_for_the_pause() {
        let dir = TempDir::new("glow-pause");
        let (mut harness, state) = effect_harness(&dir, "glow 3");
        let typed = [InputEvent::Typed(A)];
        play(&mut harness, &state, &typed, Duration::from_secs(3));
        // The last picture of the glow; the keyboard was slow.
        state.lock().unwrap().show_time = Duration::from_millis(60);
        harness.turn_at(Duration::from_millis(3500));
        state.lock().unwrap().show_time = Duration::ZERO;
        take_control_calls(&state);

        play(&mut harness, &state, &typed, Duration::from_millis(3510));

        assert_eq!(take_control_calls(&state), [""; 0]);
        let next = harness.worker.slots[0].work_wakes_at().unwrap();
        let pause = next - (harness.start + Duration::from_millis(3500));
        assert!(pause >= Duration::from_millis(120), "{pause:?}");
        harness.turn_at(next - harness.start);
        assert_eq!(take_control_calls(&state), ["show"]);
    }

    #[test]
    fn moving_effect_stops_with_every_way_out() {
        for way in WayOut::ALL {
            let dir = TempDir::new("effect-way-out");
            let (mut harness, state) = effect_harness(&dir, "wave rainbow right 3");

            way.take(&mut harness, &state);

            if way == WayOut::ControlLost {
                assert!(run_timers(&mut harness, &state, 51_100, 52_100) > 10);
                continue;
            }
            take_control_calls(&state);
            let session_is_over = harness.worker.slots[0].work_wakes_at().is_none();
            assert!(session_is_over, "{way:?}");
            if way != WayOut::Exit {
                harness.turn_at(Duration::from_secs(60));
                assert!(!take_control_calls(&state).contains(&"show"), "{way:?}");
            }
        }
    }

    #[test]
    fn key_glow_shows_a_typed_key_and_nothing_else_happens() {
        let dir = TempDir::new("glow-typed");
        let (mut harness, state) = effect_harness(&dir, "glow #ff0000 3");
        let log = dir.0.join("log.txt");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        let before = fs::read_to_string(&log).unwrap();
        harness.take_messages();
        let own = color_of_a(&state);
        assert!(state.lock().unwrap().is_watched);
        assert_eq!(state.lock().unwrap().taken, Some(vec![]), "all keys type");

        play(
            &mut harness,
            &state,
            &[InputEvent::Typed(A)],
            Duration::from_secs(3),
        );
        assert_eq!(color_of_a(&state), RgbColor::new(255, 0, 0));
        let shown = run_timers(&mut harness, &state, 3001, 4000);
        assert!((6..=8).contains(&shown), "{shown}");
        assert_eq!(color_of_a(&state), own);

        assert_eq!(harness.take_outputs(), []);
        assert_eq!(harness.take_messages(), []);
        assert_eq!(fs::read_to_string(&log).unwrap(), before);
        let next = harness.worker.slots[0].work_wakes_at();
        let sign_of_life = harness.start + Duration::from_secs(1) + SIGN_OF_LIFE;
        assert_eq!(next, Some(sign_of_life), "the timer ended");
    }

    #[test]
    fn ripple_shows_a_typed_key_and_its_timer_ends() {
        let dir = TempDir::new("ripple-typed");
        let (mut harness, state) = effect_harness(&dir, "ripple #ff0000 3");
        let log = dir.0.join("log.txt");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        let before = fs::read_to_string(&log).unwrap();
        harness.take_messages();
        let own = state.lock().unwrap().frame.clone();
        assert!(state.lock().unwrap().is_watched);

        let typed = [InputEvent::Typed(A)];
        play(&mut harness, &state, &typed, Duration::from_secs(3));
        assert_eq!(color_of_a(&state), RgbColor::new(255, 0, 0));
        let shown = run_timers(&mut harness, &state, 3001, 5000);

        assert!((15..=18).contains(&shown), "{shown}");
        assert_eq!(state.lock().unwrap().frame, own);
        // The ring is over; one more turn forgets the key.
        let next = harness.worker.slots[0].work_wakes_at();
        let forgotten = harness.start + Duration::from_millis(3000 + 2620);
        assert_eq!(next, Some(forgotten));
        assert_eq!(run_timers(&mut harness, &state, 5001, 6000), 0);
        let next = harness.worker.slots[0].work_wakes_at();
        let sign_of_life = harness.start + Duration::from_secs(1) + SIGN_OF_LIFE;
        assert_eq!(next, Some(sign_of_life), "the timer ended");
        assert_eq!(harness.take_outputs(), []);
        assert_eq!(harness.take_messages(), []);
        assert_eq!(fs::read_to_string(&log).unwrap(), before);
    }

    /// The third ring within a second leaves some of its color behind, also when
    /// all was dark for a moment before it.
    #[test]
    fn ripple_remembers_the_rings_of_the_last_second() {
        let dir = TempDir::new("ripple-remembers");
        let (mut harness, state) = effect_harness(&dir, "ripple #ff0000 3");
        let own = color_of_a(&state);
        let typed = [InputEvent::Typed(A)];
        for at in [3000, 3050] {
            play(&mut harness, &state, &typed, Duration::from_millis(at));
        }
        run_timers(&mut harness, &state, 3051, 3985);
        assert_eq!(color_of_a(&state), own);

        play(&mut harness, &state, &typed, Duration::from_millis(3990));
        run_timers(&mut harness, &state, 3991, 4300);

        assert_ne!(color_of_a(&state), own);
    }

    /// Types A `times` times, starting three seconds after the start.
    fn type_a(harness: &mut Harness, state: &Mutex<KeptState>, times: u64) {
        for time in 0..times {
            let at = Duration::from_millis(3000 + time * 10);
            play(harness, state, &[InputEvent::Typed(A)], at);
        }
    }

    #[test]
    fn heat_map_counts_keys_until_they_are_cold_and_tells_nobody() {
        let dir = TempDir::new("heat-typed");
        let (mut harness, state) = effect_harness(&dir, "heat #00ff00 #ff0000");
        let log = dir.0.join("log.txt");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        let before = fs::read_to_string(&log).unwrap();
        harness.take_messages();
        let own = state.lock().unwrap().frame.clone();

        type_a(&mut harness, &state, 1);
        assert_eq!(color_of_a(&state), RgbColor::new(0, 255, 0));
        type_a(&mut harness, &state, 10);
        let shown = run_timers(&mut harness, &state, 3100, 8100);
        assert!((20..=26).contains(&shown), "five a second: {shown}");
        assert!(color_of_a(&state).r > 100, "{}", color_of_a(&state));

        // Also while the keyboard hears a sign of life.
        run_timers(&mut harness, &state, 8101, 70_000);
        assert_eq!(state.lock().unwrap().frame, own);
        assert_eq!(run_timers(&mut harness, &state, 70_001, 90_000), 0);
        assert_eq!(harness.take_outputs(), []);
        assert_eq!(harness.take_messages(), []);
        assert_eq!(fs::read_to_string(&log).unwrap(), before);
    }

    #[test]
    fn heat_map_forgets_its_counts_with_another_effect() {
        let dir = TempDir::new("heat-forgets");
        let (mut harness, state) = effect_harness(&dir, "heat");
        type_a(&mut harness, &state, 10);

        for (second, text) in [(4, "static"), (5, "heat")] {
            harness.send_control(with_effect(text));
            harness.turn_at(Duration::from_secs(second));
        }

        assert_eq!(color_of_a(&state), ControlConfig::default().color);
        let next = harness.worker.slots[0].work_wakes_at();
        let sign_of_life = harness.start + Duration::from_secs(1) + SIGN_OF_LIFE;
        assert_eq!(next, Some(sign_of_life));
    }

    #[test]
    fn heat_map_keeps_its_counts_in_a_profile_with_a_heat_map() {
        let dir = TempDir::new("heat-profile");
        let (mut harness, state) = effect_harness(&dir, "heat #00ff00 #ff0000");
        type_a(&mut harness, &state, 10);
        harness.turn_at(Duration::from_millis(3300));
        let before = color_of_a(&state);
        assert!(before.r > 200, "{before}");

        let command = Command::SwitchProfile(KEPT_KEY, with_effect("heat #00ff00 #ffff00"));
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_millis(3600));

        let after = color_of_a(&state);
        assert!(after.r > 200 && after.g > 200, "{after}");
    }

    #[test]
    fn sparks_show_a_typed_key_and_their_timer_ends() {
        let dir = TempDir::new("sparks-typed");
        let (mut harness, state) = effect_harness(&dir, "sparks #ff0000 #00ff00 3");
        let own = state.lock().unwrap().frame.clone();

        type_a(&mut harness, &state, 1);
        assert_eq!(color_of_a(&state), RgbColor::new(255, 0, 0));
        let shown = run_timers(&mut harness, &state, 3001, 5000);

        assert!((17..=21).contains(&shown), "{shown}");
        assert_eq!(state.lock().unwrap().frame, own);
        let next = harness.worker.slots[0].work_wakes_at();
        let sign_of_life = harness.start + Duration::from_secs(1) + SIGN_OF_LIFE;
        assert_eq!(next, Some(sign_of_life), "the timer ended");
    }

    impl Harness {
        /// Tells the worker whether the page shows the effect, in the window
        /// with the keyboard focus, from its next turn on.
        fn look_at_lights(&self, is_in_view: bool) {
            let command = Command::SetLightsInView(is_in_view.then_some(KEPT_KEY));
            self.commands.send(command).unwrap();
        }

        /// Takes the lights reported for the page since the last call.
        fn take_lights(&self) -> Vec<Option<LightFrame>> {
            let messages = self.take_messages().into_iter();
            let pictures = messages.filter_map(|msg| match msg {
                Msg::LightsChanged(picture) => Some(picture.map(|picture| *picture.frame)),
                _ => None,
            });
            pictures.collect()
        }
    }

    /// Starts a worker whose keyboard shows the effect `text`, with that on the
    /// page, and presses A at three seconds.
    fn pressed_harness(dir: &TempDir, text: &str) -> (Harness, Arc<Mutex<KeptState>>) {
        let (mut harness, state) = effect_harness(dir, text);
        harness.look_at_lights(true);
        harness.turn_at(Duration::from_millis(2500));
        type_a(&mut harness, &state, 1);
        assert_eq!(harness.take_lights().len(), 1);
        (harness, state)
    }

    #[test]
    fn page_gets_the_lights_of_the_keyboard_after_a_press() {
        for text in ["glow 3", "ripple 1", "sparks 2", "heat #00ff00 #ff0000"] {
            let dir = TempDir::new("page-lights");
            let (mut harness, state) = effect_harness(&dir, text);
            let log = dir.0.join("log.txt");
            harness.worker.log_to(&log, LOG_LIMIT).unwrap();
            let before = fs::read_to_string(&log).unwrap();
            let own = state.lock().unwrap().frame.clone();
            harness.look_at_lights(true);
            run_timers(&mut harness, &state, 2100, 2900);
            assert_eq!(harness.take_lights(), [], "{text}: no key was pressed");

            type_a(&mut harness, &state, 1);

            assert_eq!(harness.take_lights(), [state.lock().unwrap().frame.clone()]);
            let mut pictures = 0;
            for step in 1..1400 {
                let shown = run_timers(&mut harness, &state, 3000 + step * 50, 3001 + step * 50);
                let lights = harness.take_lights();
                assert_eq!(lights.len(), shown, "{text}: only what is new");
                if let Some(last) = lights.last() {
                    assert_eq!(*last, state.lock().unwrap().frame, "{text}");
                }
                pictures += shown;
            }
            assert!(pictures > 5, "{text}: {pictures}");
            assert_eq!(state.lock().unwrap().frame, own, "{text}");
            assert_eq!(fs::read_to_string(&log).unwrap(), before);
        }
    }

    #[test]
    fn page_gets_no_lights_while_the_user_does_not_type_on_it() {
        type Prepare = fn(&mut Harness);
        let ways: [(&str, Prepare); 6] = [
            ("nothing in view", |_| {}),
            ("another tab, page or window", |harness| {
                harness.show(Shown::Device(KEPT_KEY));
                harness.look_at_lights(true);
                harness.turn_at(Duration::from_millis(2100));
                harness.look_at_lights(false);
            }),
            ("another keyboard", |harness| {
                let command = Command::SetLightsInView(Some(OLED_KEY));
                harness.commands.send(command).unwrap();
            }),
            ("the focus is lost, but not yet reported", |harness| {
                harness.look_at_lights(true);
                harness.worker.environment.is_behind = true;
            }),
            ("no animations in Windows", |harness| {
                harness.look_at_lights(true);
                harness.worker.environment.stands_still = true;
            }),
            ("locked", |harness| {
                harness.look_at_lights(true);
                let command = Command::SetSession(SessionState::Locked);
                harness.commands.send(command).unwrap();
            }),
        ];
        for (way, prepare) in ways {
            for text in ["glow 3", "ripple 3", "sparks 3", "heat"] {
                let dir = TempDir::new("page-no-lights");
                let (mut harness, state) = effect_harness(&dir, text);
                prepare(&mut harness);
                harness.turn_at(Duration::from_millis(2200));

                type_a(&mut harness, &state, 5);
                run_timers(&mut harness, &state, 3100, 4000);

                assert_eq!(harness.take_lights(), [], "{text}: {way}");
            }
        }
    }

    #[test]
    fn page_gets_no_lights_of_effects_that_do_not_follow_the_keys() {
        for text in ["static", "wave", "rain", "twinkle"] {
            let dir = TempDir::new("page-other-lights");
            let (mut harness, state) = effect_harness(&dir, text);
            harness.look_at_lights(true);
            harness.turn_at(Duration::from_millis(2500));

            type_a(&mut harness, &state, 3);
            run_timers(&mut harness, &state, 3100, 4000);

            assert_eq!(harness.take_lights(), [], "{text}");
        }
    }

    #[test]
    fn lights_for_the_page_stop_at_once_and_wait_for_the_next_press_there() {
        let dir = TempDir::new("page-lights-stop");
        let (mut harness, state) = pressed_harness(&dir, "ripple 1");

        harness.look_at_lights(false);
        type_a(&mut harness, &state, 2);
        assert!(run_timers(&mut harness, &state, 3050, 3500) > 3);
        assert_eq!(harness.take_lights(), [None]);
        assert_eq!(harness.worker.lights_reported, None);

        // Back before the rings are gone: they were made elsewhere.
        harness.look_at_lights(true);
        run_timers(&mut harness, &state, 3500, 3600);
        play(
            &mut harness,
            &state,
            &[InputEvent::Typed(A)],
            Duration::from_millis(3700),
        );
        run_timers(&mut harness, &state, 3750, 4900);
        assert_eq!(harness.take_lights(), []);
        run_timers(&mut harness, &state, 5100, 9000);
        harness.take_lights();
        play(
            &mut harness,
            &state,
            &[InputEvent::Typed(A)],
            Duration::from_secs(9),
        );
        assert_eq!(harness.take_lights(), [state.lock().unwrap().frame.clone()]);
    }

    #[test]
    fn lights_for_the_page_are_taken_back_when_they_end_in_view() {
        type End = fn(&mut Harness);
        let ways: [(&str, End); 4] = [
            ("control given back", |harness| {
                harness.set_control(false, WheelAction::Nothing);
            }),
            ("locked", |harness| {
                let command = Command::SetSession(SessionState::Locked);
                harness.commands.send(command).unwrap();
            }),
            ("another window", |harness| {
                harness.worker.environment.is_behind = true;
            }),
            ("another effect", |harness| {
                harness.send_control(with_effect("glow 1"));
            }),
        ];
        for (way, end) in ways {
            let dir = TempDir::new("page-lights-end");
            let (mut harness, state) = pressed_harness(&dir, "ripple 1");

            end(&mut harness);
            run_timers(&mut harness, &state, 3100, 4000);

            assert_eq!(harness.take_lights(), [None], "{way}");
        }
    }

    #[test]
    fn lights_for_the_page_never_tell_what_was_typed_elsewhere() {
        let dir = TempDir::new("page-lights-elsewhere");
        let (mut harness, state) = effect_harness(&dir, "heat");
        type_a(&mut harness, &state, 10);
        harness.look_at_lights(true);
        harness.turn_at(Duration::from_millis(3900));
        let other = [InputEvent::Typed(PartId(5))];

        play(&mut harness, &state, &other, Duration::from_secs(4));
        run_timers(&mut harness, &state, 4050, 30_000);
        assert_eq!(harness.take_lights(), []);

        // The keys from elsewhere are cold.
        run_timers(&mut harness, &state, 30_001, 62_000);
        harness.take_lights();
        play(&mut harness, &state, &other, Duration::from_secs(63));
        let shown = harness.take_lights().pop().flatten().unwrap();
        assert_eq!(shown.color(A), ControlConfig::default().color);
        assert_ne!(shown.color(PartId(5)), ControlConfig::default().color);
    }

    #[test]
    fn keys_typed_elsewhere_stay_private_at_a_slower_speed() {
        let dir = TempDir::new("page-lights-speed");
        let (mut harness, state) = effect_harness(&dir, "ripple 3");
        type_a(&mut harness, &state, 1);
        harness.look_at_lights(true);
        harness.send_control(with_effect("ripple 1"));
        harness.turn_at(Duration::from_millis(3050));
        let typed = [InputEvent::Typed(PartId(5))];
        play(&mut harness, &state, &typed, Duration::from_millis(3100));

        run_timers(&mut harness, &state, 3150, 5200);
        play(&mut harness, &state, &typed, Duration::from_millis(5200));
        run_timers(&mut harness, &state, 5201, 7500);

        assert_eq!(harness.take_lights(), []);
    }

    #[test]
    fn keys_typed_elsewhere_stay_private_as_long_as_they_change_a_picture() {
        // With the time after which the first key does not show by itself.
        for (text, faded) in [
            ("glow 1", 1500),
            ("glow 2", 800),
            ("glow 3", 400),
            ("ripple 1", 2000),
            ("ripple 2", 1400),
            ("ripple 3", 900),
        ] {
            let dir = TempDir::new("page-lights-wake");
            let (mut harness, state) = effect_harness(&dir, text);
            harness.look_at_lights(true);
            harness.turn_at(Duration::from_millis(2500));
            harness.worker.environment.is_behind = true;
            let other = [InputEvent::Typed(PartId(5))];
            play(&mut harness, &state, &other, Duration::from_secs(3));
            harness.worker.environment.is_behind = false;
            let typed = [InputEvent::Typed(A)];
            let limit = with_effect(text).effect.press_time();
            let limit = 3000 + u64::try_from(limit.as_millis()).unwrap();

            let early = 3000 + faded + 50;
            play(&mut harness, &state, &typed, Duration::from_millis(early));
            run_timers(&mut harness, &state, early + 1, limit - 1);
            assert_eq!(harness.take_lights(), [], "{text}");

            play(
                &mut harness,
                &state,
                &typed,
                Duration::from_millis(limit + 60),
            );
            assert!(!harness.take_lights().is_empty(), "{text}");
        }
    }

    #[test]
    fn keys_typed_before_the_page_came_into_view_stay_private() {
        for (was_in_view, presses) in [
            (false, 1),
            (false, DRAIN_LIMIT + 1),
            (true, 1),
            (true, DRAIN_LIMIT + 1),
        ] {
            let dir = TempDir::new("page-lights-late");
            let (mut harness, state) = effect_harness(&dir, "ripple 1");
            harness.look_at_lights(was_in_view);
            harness.turn_at(Duration::from_millis(2500));
            let typed = vec![InputEvent::Typed(PartId(5)); presses];

            // The worker was busy while the user typed in another window and
            // came back.
            harness.look_at_lights(false);
            harness.look_at_lights(true);
            play(&mut harness, &state, &typed, Duration::from_secs(3));
            run_timers(&mut harness, &state, 3001, 9000);

            let way = format!("{presses} presses, in view before: {was_in_view}");
            assert_eq!(harness.take_lights(), [], "{way}");
            let typed = [InputEvent::Typed(A)];
            play(&mut harness, &state, &typed, Duration::from_secs(9));
            assert_eq!(harness.take_lights().len(), 1, "{way}");
        }
    }

    #[test]
    fn keys_typed_while_the_worker_was_busy_stay_private() {
        let busy = LATE_EVENTS + Duration::from_millis(1);
        for is_same_turn in [false, true] {
            let dir = TempDir::new("page-lights-busy");
            let (mut harness, state) = effect_harness(&dir, "ripple 1");
            harness.look_at_lights(true);
            harness.turn_at(Duration::from_millis(2500));
            harness.worker.environment.turn_time = busy;
            if !is_same_turn {
                harness.turn_at(Duration::from_millis(2900));
                harness.worker.environment.turn_time = Duration::ZERO;
            }

            type_a(&mut harness, &state, 1);
            harness.worker.environment.turn_time = Duration::ZERO;
            run_timers(&mut harness, &state, 3001, 9000);

            assert_eq!(harness.take_lights(), [], "same turn: {is_same_turn}");
            let typed = [InputEvent::Typed(A)];
            play(&mut harness, &state, &typed, Duration::from_secs(9));
            assert_eq!(harness.take_lights().len(), 1);
        }
    }

    #[test]
    fn worker_that_was_busy_looks_for_late_keys_before_it_sleeps() {
        let dir = TempDir::new("page-lights-no-sleep");
        let (mut harness, _state) = effect_harness(&dir, "ripple 1");
        let last_timeout = |harness: &Harness| {
            let waits = harness.worker.environment.waits.lock().unwrap();
            waits.last().unwrap().timeout
        };
        harness.worker.environment.turn_time = LATE_EVENTS + Duration::from_millis(1);
        harness.turn_at(Duration::from_millis(2100));
        assert_ne!(last_timeout(&harness), Some(Duration::ZERO), "no page");

        harness.look_at_lights(true);
        harness.turn_at(Duration::from_millis(2200));
        assert_eq!(last_timeout(&harness), Some(Duration::ZERO));

        harness.worker.environment.turn_time = Duration::ZERO;
        harness.turn_at(Duration::from_millis(2300));
        assert_ne!(last_timeout(&harness), Some(Duration::ZERO));

        // A page of a keyboard that is gone keeps nobody awake.
        let command = Command::SetLightsInView(Some(OLED_KEY));
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_millis(2400));
        assert_ne!(last_timeout(&harness), Some(Duration::ZERO));
    }

    #[test]
    fn lights_are_taken_back_when_the_page_was_left_for_a_moment() {
        let dir = TempDir::new("page-lights-moment");
        let (mut harness, state) = pressed_harness(&dir, "ripple 1");

        harness.look_at_lights(false);
        harness.look_at_lights(true);
        harness.turn_at(Duration::from_millis(3100));
        run_timers(&mut harness, &state, 3150, 4000);

        assert_eq!(harness.take_lights(), [None]);
    }

    #[test]
    fn lights_for_the_page_go_on_with_other_options_and_hide_their_colors() {
        let dir = TempDir::new("page-lights-options");
        let (mut harness, _state) = pressed_harness(&dir, "ripple 1");

        harness.send_control(with_effect("ripple #00ff00 1"));
        harness.turn_at(Duration::from_millis(3200));

        let messages = harness.take_messages();
        assert_eq!(
            format!("{messages:?}"),
            "[LightsChanged(Some(LightsPicture))]"
        );
    }

    impl Harness {
        /// Lets the computer play this loud, from 0.0 to 1.0, from `from` to `to`
        /// in milliseconds, with a new level every 50 ms. As in the app the
        /// worker wakes for one only if it waits. Returns how many pictures the
        /// keyboard got.
        fn hear(
            &mut self,
            state: &Mutex<KeptState>,
            from: u64,
            to: u64,
            level: impl Fn(u64) -> f32,
        ) -> usize {
            let mut shown = 0;
            for at in (from..to).step_by(50) {
                self.worker.environment.levels = Levels::all(level(at));
                let is_awaited = mem::take(&mut self.worker.environment.is_sound_awaited);
                let wakes_at = self.worker.slots[0].work_wakes_at();
                let now = self.start + Duration::from_millis(at);
                if is_awaited || wakes_at.is_some_and(|due| due <= now) {
                    shown += run_timers(self, state, at, at + 50);
                }
            }
            shown
        }

        fn is_listening(&self) -> bool {
            self.worker.environment.is_listening
        }

        fn listening_starts(&self) -> usize {
            self.worker.environment.listening_starts
        }
    }

    /// Up and down once a second.
    fn beat(at: u64) -> f32 {
        if at % 1000 < 500 { 0.9 } else { 0.2 }
    }

    #[test]
    fn sound_is_not_listened_to_without_control() {
        let dir = TempDir::new("sound-no-control");
        let (mut harness, _state) = kept_harness(&dir, false);
        harness.send_control(ControlConfig {
            source: Source::Device,
            ..with_effect("music")
        });

        harness.turn_at(Duration::from_secs(1));

        assert_eq!(harness.listening_starts(), 0);
    }

    #[test]
    fn sound_is_not_listened_to_for_another_effect() {
        for kind in EffectKind::ALL {
            let dir = TempDir::new("sound-other-effect");
            let effect = LightEffect {
                kind,
                ..LightEffect::default()
            };
            let (harness, _state) = effect_harness(&dir, &effect.to_string());

            let starts = usize::from(kind == EffectKind::Music);
            assert_eq!(harness.listening_starts(), starts, "{kind:?}");
            assert_eq!(harness.is_listening(), starts == 1, "{kind:?}");
        }
    }

    #[test]
    fn sound_is_not_listened_to_while_the_computer_sleeps() {
        let dir = TempDir::new("sound-asleep");
        let (mut harness, _state) = controlled_harness(&dir, WheelAction::Nothing);
        let pause = |is_paused| Command::SetSession(asleep_if(is_paused));
        harness.commands.send(pause(true)).unwrap();
        harness.send_control(with_effect("music"));

        harness.turn_at(Duration::from_secs(2));
        assert_eq!(harness.listening_starts(), 0);

        harness.commands.send(pause(false)).unwrap();
        harness.turn_at(Duration::from_secs(3));
        assert!(harness.is_listening());
    }

    #[test]
    fn sound_is_not_listened_to_any_more_with_every_way_out() {
        for way in WayOut::ALL {
            let dir = TempDir::new("sound-way-out");
            let (mut harness, state) = effect_harness(&dir, "music");
            assert!(harness.is_listening(), "{way:?}");

            way.take(&mut harness, &state);

            // Taken back at once, the control goes on.
            assert_eq!(
                harness.is_listening(),
                way == WayOut::ControlLost,
                "{way:?}"
            );
            assert_eq!(harness.listening_starts(), 1, "{way:?}");
        }
    }

    #[test]
    fn sound_is_not_listened_to_any_more_with_another_effect_or_profile() {
        type Leave = fn(ControlConfig) -> Command;
        let ways: [Leave; 2] = [
            |config| Command::SetControl(KEPT_KEY, config),
            |config| Command::SwitchProfile(KEPT_KEY, config),
        ];
        for leave in ways {
            for level in [0.0, 0.8] {
                let dir = TempDir::new("sound-other-choice");
                let (mut harness, state) = effect_harness(&dir, "music");
                harness.hear(&state, 2050, 2500, |_| level);

                harness.commands.send(leave(with_effect("static"))).unwrap();
                harness.turn_at(Duration::from_secs(3));

                assert!(!harness.is_listening());
                assert_eq!(color_of_a(&state), ControlConfig::default().color);
                assert_eq!(run_timers(&mut harness, &state, 3001, 9000), 0);
                harness.commands.send(leave(with_effect("music"))).unwrap();
                harness.turn_at(Duration::from_secs(10));
                assert!(harness.is_listening());
                assert_eq!(harness.listening_starts(), 2);
            }
        }
    }

    #[test]
    fn music_sends_nothing_and_has_no_timer_in_silence() {
        let dir = TempDir::new("music-silence");
        let (mut harness, state) = effect_harness(&dir, "music");
        let own = ControlConfig::default().color;
        assert_ne!(color_of_a(&state), own, "dimmed");

        assert_eq!(run_timers(&mut harness, &state, 2100, 40_000), 0);

        let next = harness.worker.slots[0].work_wakes_at();
        let sign_of_life = harness.start + Duration::from_secs(1) + SIGN_OF_LIFE;
        assert_eq!(next, Some(sign_of_life));
        assert!(harness.worker.environment.is_sound_awaited);
    }

    #[test]
    fn music_follows_the_sound_and_rests_after_it() {
        let dir = TempDir::new("music-follows");
        let (mut harness, state) = effect_harness(&dir, "music two #ff0000 #ff0000");
        let log = dir.0.join("log.txt");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        let before = fs::read_to_string(&log).unwrap();
        harness.take_messages();
        let resting = state.lock().unwrap().frame.clone();

        let shown = harness.hear(&state, 3000, 8000, beat);

        assert!((50..=100).contains(&shown), "{shown}");
        assert_ne!(state.lock().unwrap().frame, resting);
        // The lights come down a moment after the sound, then all is still.
        let after = harness.hear(&state, 8000, 10_000, |_| 0.0);
        assert!((5..=20).contains(&after), "{after}");
        assert_eq!(state.lock().unwrap().frame, resting);
        assert_eq!(run_timers(&mut harness, &state, 10_001, 40_000), 0);
        assert!(harness.worker.environment.is_sound_awaited);
        assert_eq!(harness.take_messages(), [], "nobody looks at the page");
        assert_eq!(harness.take_outputs(), []);
        assert_eq!(fs::read_to_string(&log).unwrap(), before);
    }

    #[test]
    fn music_does_not_wake_the_worker_for_a_steady_sound_or_beside_its_timer() {
        let dir = TempDir::new("music-steady");
        let (mut harness, state) = effect_harness(&dir, "music");

        harness.hear(&state, 3000, 3100, |_| 0.7);
        assert!(
            !harness.worker.environment.is_sound_awaited,
            "the timer runs"
        );
        harness.hear(&state, 3100, 5000, |_| 0.7);

        assert!(harness.worker.environment.is_sound_awaited);
        assert_eq!(run_timers(&mut harness, &state, 5001, 20_000), 0);
    }

    #[test]
    fn music_starts_at_once_beside_the_rainbow_of_the_edge() {
        let dir = TempDir::new("music-rainbow");
        let (mut harness, state) = effect_harness(&dir, "static");
        harness.send_control(with_rainbow("music two #ff0000 #ff0000"));
        harness.turn_at(Duration::from_secs(3));
        run_timers(&mut harness, &state, 3001, 4060);

        assert!(harness.worker.environment.is_sound_awaited);
        let shown = harness.hear(&state, 4100, 4150, |_| 1.0);
        assert_eq!(shown, 1);
        assert!(color_of_a(&state).r > 20);
    }

    #[test]
    fn keys_and_wheel_work_during_the_music() {
        let dir = TempDir::new("music-keys");
        let (mut harness, state) = effect_harness(&dir, "music");
        harness.send_control(ControlConfig {
            wheel: WheelAction::Volume,
            ..with_effect("music")
        });
        harness.hear(&state, 3000, 4000, beat);

        play(
            &mut harness,
            &state,
            &[InputEvent::Down(PartId(131))],
            Duration::from_millis(4010),
        );
        assert_eq!(keys_down(&harness.take_outputs()).len(), 1);
        play(
            &mut harness,
            &state,
            &[InputEvent::Up(PartId(131))],
            Duration::from_millis(4020),
        );
        assert_eq!(keys_down(&harness.take_outputs()).len(), 0);
        assert!(
            !state.lock().unwrap().is_watched,
            "no typed key is reported"
        );
    }

    /// A lost output just gets silent; the levels fall.
    #[test]
    fn music_stays_calm_when_listening_cannot_start_and_tries_with_the_next_choice() {
        type Event = fn(&mut Harness);
        let events: [(&str, Event); 4] = [
            ("the next profile", |harness| {
                let next = Command::SwitchProfile(KEPT_KEY, with_effect("music"));
                harness.commands.send(next).unwrap();
            }),
            ("the effect again", |harness| {
                harness.send_control(with_effect("static"));
                harness.turn_at(Duration::from_secs(41));
                harness.send_control(with_effect("music"));
            }),
            ("the control again", |harness| {
                harness.set_control(false, WheelAction::Nothing);
                harness.turn_at(Duration::from_secs(41));
                harness.send_control(with_effect("music"));
            }),
            ("the unlock", |harness| {
                harness
                    .commands
                    .send(Command::SetSession(SessionState::Asleep))
                    .unwrap();
                harness.turn_at(Duration::from_secs(41));
                harness
                    .commands
                    .send(Command::SetSession(SessionState::Active))
                    .unwrap();
            }),
        ];
        for (name, event) in events {
            let dir = TempDir::new("music-deaf");
            let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
            harness.worker.environment.is_deaf = true;
            harness.send_control(with_effect("music"));
            harness.turn_at(Duration::from_secs(2));

            assert_eq!(run_timers(&mut harness, &state, 2100, 40_000), 0, "{name}");
            harness.send_control(with_effect("music rainbow"));
            harness.turn_at(Duration::from_secs(40));
            assert_eq!(harness.listening_starts(), 1, "{name}: no other try");
            assert_eq!(failures(&harness.take_messages()), [], "{name}");
            harness.worker.environment.is_deaf = false;
            event(&mut harness);
            harness.turn_at(Duration::from_secs(42));

            assert_eq!(harness.listening_starts(), 2, "{name}");
            assert!(harness.hear(&state, 42_050, 43_000, beat) > 5, "{name}");
        }
    }

    /// Starts a worker with two keyboards that it may control.
    fn two_keyboards_harness(dir: &TempDir) -> Harness {
        let keyboards = [0x1B7D, OTHER_KEPT_ID].map(|product_id| -> Box<dyn Device + Send> {
            Box::new(FakeKeptKeyboard {
                info: DeviceInfo {
                    vendor_id: 0x1B1C,
                    product_id,
                    name: "K100 RGB".to_owned(),
                    kind: DeviceKind::Keyboard,
                },
                state: Arc::default(),
            })
        });
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.will_find(keyboards.into());
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);
        harness
    }

    const OTHER_KEPT_ID: u16 = 0x1B7C;
    const OTHER_KEPT_KEY: DeviceKey = DeviceKey::new(0x1B1C, OTHER_KEPT_ID);

    #[test]
    fn sound_is_listened_to_until_the_last_keyboard_leaves_the_music() {
        let dir = TempDir::new("sound-two-keyboards");
        let mut harness = two_keyboards_harness(&dir);
        let steps = [
            (KEPT_KEY, "music", true),
            (OTHER_KEPT_KEY, "music", true),
            (KEPT_KEY, "static", true),
            (OTHER_KEPT_KEY, "static", false),
        ];
        for (at, (key, effect, is_listening)) in (1..).zip(steps) {
            let command = Command::SetControl(key, with_effect(effect));
            harness.commands.send(command).unwrap();
            harness.turn_at(Duration::from_secs(at));

            assert_eq!(harness.is_listening(), is_listening, "step {at}");
        }
    }

    #[test]
    fn control_of_another_keyboard_tries_again_to_listen() {
        let dir = TempDir::new("sound-second-start");
        let mut harness = two_keyboards_harness(&dir);
        harness.worker.environment.is_deaf = true;
        harness.send_control(with_effect("music"));
        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(2));
        assert_eq!(harness.listening_starts(), 1);

        harness.worker.environment.is_deaf = false;
        let command = Command::SetControl(OTHER_KEPT_KEY, with_effect("music"));
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_secs(3));

        assert_eq!(harness.listening_starts(), 2);
        assert!(harness.is_listening());
    }

    /// Listening may have ended without a word, as with an output that another
    /// program took for itself.
    #[test]
    fn next_profile_listens_anew_only_in_silence() {
        for (level, starts) in [(0.0, 2), (0.6, 1)] {
            let dir = TempDir::new("music-anew");
            let (mut harness, state) = effect_harness(&dir, "music");
            harness.hear(&state, 3000, 4000, |_| level);

            let next = Command::SwitchProfile(KEPT_KEY, with_effect("music"));
            harness.commands.send(next).unwrap();
            harness.turn_at(Duration::from_secs(4));

            assert!(harness.is_listening());
            assert_eq!(harness.listening_starts(), starts, "{level}");
        }
    }

    #[test]
    fn music_goes_on_without_a_jump_with_other_colors_or_the_next_profile() {
        let dir = TempDir::new("music-goes-on");
        let (mut harness, state) = effect_harness(&dir, "music two #ff0000 #ff0000");
        harness.hear(&state, 3000, 4000, |_| 0.9);
        let before = color_of_a(&state);
        assert_eq!(before, RgbColor::new(255, 0, 0));

        let next = Command::SwitchProfile(KEPT_KEY, with_effect("music two #ff0000 #ff0000"));
        harness.commands.send(next).unwrap();
        harness.turn_at(Duration::from_secs(4));

        assert_eq!(color_of_a(&state), before);
    }

    #[test]
    fn page_gets_the_music_as_the_keyboard_shows_it_whatever_is_typed_elsewhere() {
        let dir = TempDir::new("music-page");
        let (mut harness, state) = effect_harness(&dir, "music");
        harness.look_at_lights(true);
        run_timers(&mut harness, &state, 2100, 3000);
        assert_eq!(harness.take_lights(), [], "no sound yet");
        // As after typing in another window.
        harness.worker.environment.turn_time = LATE_EVENTS * 2;

        let shown = harness.hear(&state, 3000, 5000, beat);

        let lights = harness.take_lights();
        assert_eq!(lights.len(), shown, "only what is new");
        assert!(shown > 20);
        assert_eq!(*lights.last().unwrap(), state.lock().unwrap().frame);
        // The resting keys too.
        harness.hear(&state, 5000, 8000, |_| 0.0);
        let last = harness.take_lights().pop().unwrap();
        assert_eq!(last, state.lock().unwrap().frame);
        harness.look_at_lights(false);
        harness.turn_at(Duration::from_secs(8));
        assert_eq!(harness.take_lights(), [None]);
        assert!(harness.hear(&state, 8050, 9000, beat) > 5);
        assert_eq!(harness.take_lights(), [], "not in view");
        // Back while it plays.
        harness.look_at_lights(true);
        harness.hear(&state, 9000, 9200, beat);
        assert!(harness.take_lights().last().is_some_and(Option::is_some));
    }

    #[test]
    fn page_gets_no_music_without_animations_in_windows() {
        let dir = TempDir::new("music-still-page");
        let (mut harness, state) = effect_harness(&dir, "music");
        harness.look_at_lights(true);
        harness.worker.environment.stands_still = true;

        assert!(harness.hear(&state, 3000, 4000, beat) > 5);

        assert_eq!(harness.take_lights(), []);
    }

    #[test]
    fn typed_key_with_an_action_of_its_own_does_not_do_it() {
        // The event came just before the user changed the key.
        let dir = TempDir::new("glow-action");
        let (mut harness, state) = effect_harness(&dir, "glow 2");
        let mut config = with_effect("glow 2");
        config.keys.insert(A, parse_action("mute").unwrap());
        harness.send_control(config);

        play(
            &mut harness,
            &state,
            &[InputEvent::Typed(A)],
            Duration::from_secs(3),
        );

        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn key_glow_also_shows_g_keys_and_changed_keys_that_work() {
        let dir = TempDir::new("glow-g-key");
        let (mut harness, state) = effect_harness(&dir, "glow #ff0000 2");

        play(
            &mut harness,
            &state,
            &[InputEvent::Down(G1)],
            Duration::from_secs(3),
        );

        let frame = state.lock().unwrap().frame.clone().unwrap();
        assert_eq!(frame.color(G1), RgbColor::new(255, 0, 0));
        assert_eq!(harness.take_outputs(), [Output::KeyDown(0x7C)]);
    }

    #[test]
    fn only_effects_that_follow_the_keys_listen_to_typing() {
        let dir = TempDir::new("glow-only");
        let (mut harness, state) = effect_harness(&dir, "glow 2");
        let mut second = 3;
        let mut is_watched_with = |config| {
            harness.send_control(config);
            harness.turn_at(Duration::from_secs(second));
            second += 1;
            state.lock().unwrap().is_watched
        };

        for text in [
            "static",
            "breathing 2",
            "cycle 2",
            "wave",
            "rain",
            "sweep",
            "spiral",
            "twinkle",
            "fire",
            "aurora",
            "gradient",
        ] {
            assert!(!is_watched_with(with_effect(text)), "{text}");
            assert!(is_watched_with(with_effect("glow 2")), "{text}");
            assert!(!is_watched_with(with_effect(text)), "{text}");
            assert!(is_watched_with(with_effect("ripple 2")), "{text}");
            assert!(!is_watched_with(with_effect(text)), "{text}");
            assert!(is_watched_with(with_effect("sparks 2")), "{text}");
            assert!(!is_watched_with(with_effect(text)), "{text}");
            assert!(is_watched_with(with_effect("heat")), "{text}");
        }
    }

    #[test]
    fn key_glow_listens_again_when_the_control_was_lost() {
        let dir = TempDir::new("glow-lost");
        let (mut harness, state) = effect_harness(&dir, "glow 2");

        WayOut::ControlLost.take(&mut harness, &state);

        assert!(state.lock().unwrap().is_watched);
    }

    #[test]
    fn recording_and_glow_do_not_disturb_each_other() {
        let dir = TempDir::new("glow-recording");
        let (mut harness, state) = effect_harness(&dir, "glow #ff0000 2");
        let mut config = with_effect("glow #ff0000 2");
        config.keys.insert(CAPS_LOCK, parse_action("mute").unwrap());
        harness.show(Shown::Device(KEPT_KEY));
        harness.send_control(config);
        harness.turn_at(Duration::from_millis(2500));
        let before = state.lock().unwrap().taken.clone();
        assert_eq!(before, Some(vec![CAPS_LOCK]));
        let own = color_of_a(&state);

        start_recording(&mut harness);
        // The first one was on its way when the recording started.
        let typed = [
            InputEvent::Typed(PartId(5)),
            InputEvent::Down(A),
            InputEvent::Up(A),
        ];
        play(&mut harness, &state, &typed, Duration::from_secs(4));
        assert_eq!(color_of_a(&state), RgbColor::new(255, 0, 0));
        assert_eq!(harness.take_outputs(), []);
        run_timers(&mut harness, &state, 4001, 4900);
        assert_eq!(color_of_a(&state), own);
        harness.take_messages();
        harness.commands.send(Command::StopRecording).unwrap();
        harness.turn_at(Duration::from_secs(5));

        let recorded = take_recorded(&harness);
        assert_eq!(recorded.len(), 1);
        assert!(recorded[0].contains("41+") && !recorded[0].contains("42+"));
        assert_eq!(state.lock().unwrap().taken, before);
        assert!(state.lock().unwrap().is_watched);
        play(
            &mut harness,
            &state,
            &[InputEvent::Typed(A)],
            Duration::from_secs(6),
        );
        assert_eq!(color_of_a(&state), RgbColor::new(255, 0, 0));
        assert_eq!(harness.take_outputs(), []);
    }

    #[test]
    fn profile_switch_starts_the_effect_of_the_next_profile_at_once() {
        let dir = TempDir::new("effect-profile");
        let (mut harness, state) = effect_harness(&dir, "static");

        let command = Command::SwitchProfile(KEPT_KEY, with_effect("cycle 3"));
        harness.commands.send(command).unwrap();
        harness.turn_at(Duration::from_secs(8));

        // The cycle starts with red.
        assert_eq!(color_of_a(&state), RgbColor::new(255, 0, 0));
        assert!(run_timers(&mut harness, &state, 8001, 9001) > 5);
        let command = Command::SwitchProfile(KEPT_KEY, with_effect("static"));
        harness.commands.send(command).unwrap();
        assert_eq!(run_timers(&mut harness, &state, 9100, 12_000), 1);
        assert_eq!(color_of_a(&state), ControlConfig::default().color);
    }

    #[test]
    fn lock_and_wheel_work_during_an_effect() {
        let dir = TempDir::new("effect-lock");
        let (mut harness, state) = effect_harness(&dir, "static");
        let config = ControlConfig {
            edge: EdgeLight::LikeKeys,
            wheel: WheelAction::KeyBrightness,
            ..with_effect("wave two #000000 #0000ff right 3")
        };
        harness.send_control(config);
        play(&mut harness, &state, &LOCK_PRESS, Duration::from_secs(3));
        for millis in (3000..5000).step_by(50) {
            harness.turn_at(Duration::from_millis(millis));
            let frame = state.lock().unwrap().frame.clone().unwrap();
            let is_red = frame.color(PartId(114)) == RgbColor::new(255, 0, 0);
            assert!(is_red || millis == 3000, "{millis}");
        }

        play(
            &mut harness,
            &state,
            &[InputEvent::Wheel(-1)],
            Duration::from_secs(5),
        );
        run_timers(&mut harness, &state, 5001, 5500);
        assert_eq!(state.lock().unwrap().applied, [brightness(87)]);
    }

    #[test]
    fn kept_keyboard_shows_its_new_rate_while_it_is_off_the_bus() {
        let dir = TempDir::new("kept-rate");
        let (mut harness, state) = kept_harness(&dir, false);

        harness.apply_to_kept(Setting::PollingRate(PollingRate::Hz1000));
        harness.turn_at(Duration::from_secs(1));
        let away = harness.kept_view();
        state.lock().unwrap().gone = false;
        harness.will_find(vec![kept_keyboard(&state)]);
        harness.device_arrives_at(Duration::from_secs(2));
        let back = harness.kept_view();

        let settings = |view: &DeviceView| {
            let mut settings = view.settings.clone();
            settings.sort_by_key(|setting| setting.kind() == SettingKind::Brightness);
            settings
        };
        let expected = [Setting::PollingRate(PollingRate::Hz1000), brightness(92)];
        assert_eq!(away.connection, None);
        assert!(away.restarts);
        assert_eq!(settings(&away), expected);
        assert_eq!(back.connection, Some(Connection::Wired));
        assert!(!back.restarts);
        assert!(
            harness.worker.restart.is_none(),
            "unplugging it now is no restart"
        );
        assert_eq!(settings(&back), expected);
        assert_eq!(
            state.lock().unwrap().applied,
            [Setting::PollingRate(PollingRate::Hz1000)],
            "sent once, not again after the reconnect"
        );
    }

    #[test]
    fn kept_keyboard_that_does_not_come_back_counts_as_not_connected() {
        let dir = TempDir::new("kept-rate-lost");
        let (mut harness, _state) = kept_harness(&dir, false);

        harness.apply_to_kept(Setting::PollingRate(PollingRate::Hz1000));
        harness.turn_at(Duration::from_secs(1));
        assert!(harness.kept_view().restarts);
        harness.turn_at(Duration::from_secs(1) + RESTART_TIME);

        let view = harness.kept_view();
        assert_eq!(view.connection, None);
        assert!(!view.restarts);
    }

    #[test]
    fn kept_keyboard_gets_nothing_once_icue_runs() {
        let dir = TempDir::new("kept-gate");
        let (mut harness, state) = kept_harness(&dir, false);
        harness.icue().store(true, Ordering::SeqCst);

        harness.apply_to_kept(brightness(50));
        harness.turn_at(Duration::from_secs(1));

        assert_eq!(state.lock().unwrap().applied, []);
        assert_eq!(harness.kept_view().connection, None);
        assert!(harness.worker.slots[0].device.is_none(), "handle closed");
        assert!(
            harness
                .take_messages()
                .iter()
                .any(|msg| matches!(msg, Msg::ApplyFailed(_)))
        );
    }

    #[test]
    fn kept_keyboard_is_closed_when_another_program_is_noticed() {
        let dir = TempDir::new("kept-noticed");
        let (mut harness, state) = kept_harness(&dir, false);
        harness.icue().store(true, Ordering::SeqCst);
        state.lock().unwrap().foreign = 1;

        harness.turn_at(Duration::from_secs(1));

        assert!(harness.worker.slots[0].device.is_none());
        assert!(
            harness
                .take_messages()
                .contains(&Msg::VendorAppsRunning(vec![VendorApp::CorsairIcue]))
        );
    }

    #[test]
    fn unknown_program_at_a_kept_keyboard_does_not_cause_many_checks() {
        let dir = TempDir::new("kept-unknown");
        let (mut harness, state) = kept_harness(&dir, false);
        let before = harness.g_hub_checks();

        for turn in 0..4 {
            state.lock().unwrap().foreign = 3;
            harness.turn_at(Duration::from_secs(1) + Duration::from_millis(turn * 40));
        }

        assert_eq!(harness.g_hub_checks(), before + 1);
        assert_eq!(harness.kept_view().connection, Some(Connection::Wired));
    }

    /// Lets another program get a reply of the keyboard at `offset`.
    fn talk_to_kept(harness: &mut Harness, state: &Mutex<KeptState>, offset: Duration) {
        state.lock().unwrap().foreign = 1;
        harness.turn_at(offset);
    }

    #[test]
    fn value_another_program_sets_shows_on_the_open_page() {
        let dir = TempDir::new("kept-set-elsewhere");
        let (mut harness, state) = kept_harness(&dir, false);
        harness.show(Shown::Device(KEPT_KEY));
        harness.turn_at(Duration::from_secs(1));

        // The tool first asks, then changes, and is gone.
        talk_to_kept(&mut harness, &state, Duration::from_secs(2));
        state.lock().unwrap().brightness = 40;
        talk_to_kept(&mut harness, &state, Duration::from_millis(2300));
        let due = harness.start + Duration::from_millis(2300) + OTHER_PROGRAM_QUIET;
        assert_eq!(harness.worker.next_deadline(), Some(due));
        assert!(harness.kept_view().settings.contains(&brightness(92)));
        harness.turn_at(due - harness.start);

        assert!(harness.kept_view().settings.contains(&brightness(40)));
        assert_eq!(harness.worker.next_deadline(), None);
    }

    #[test]
    fn values_are_not_read_again_for_a_hidden_page_or_a_program_that_goes_on() {
        let dir = TempDir::new("kept-set-hidden");
        let (mut harness, state) = kept_harness(&dir, false);
        let reads = state.lock().unwrap().reads;
        talk_to_kept(&mut harness, &state, Duration::from_secs(1));
        assert_eq!(harness.worker.next_deadline(), None);
        harness.turn_at(Duration::from_secs(5));
        assert_eq!(state.lock().unwrap().reads, reads);

        harness.show(Shown::Device(KEPT_KEY));
        harness.turn_at(Duration::from_secs(6));
        let reads = state.lock().unwrap().reads;
        // iCUE talks like this, 25 times a second.
        for turn in 0..500 {
            let offset = Duration::from_secs(7) + Duration::from_millis(40) * turn;
            talk_to_kept(&mut harness, &state, offset);
        }
        assert_eq!(state.lock().unwrap().reads, reads);
    }

    #[test]
    fn program_that_talks_now_and_then_causes_few_reads() {
        let dir = TempDir::new("kept-set-often");
        let (mut harness, state) = kept_harness(&dir, false);
        harness.show(Shown::Device(KEPT_KEY));
        harness.turn_at(Duration::from_secs(1));
        let before = state.lock().unwrap().reads;

        // Once a second, for 20 seconds.
        for turn in 0..40 {
            let offset = Duration::from_secs(2) + Duration::from_millis(500) * turn;
            state.lock().unwrap().foreign = u32::from(turn % 2 == 0);
            harness.turn_at(offset);
        }

        // Each time the brightness and the polling rate.
        let reads = state.lock().unwrap().reads - before;
        assert!((2..=10).contains(&reads), "{reads}");
    }

    #[test]
    fn program_that_talks_after_a_quiet_minute_is_logged_again() {
        let dir = TempDir::new("kept-talking-again");
        let (mut harness, state) = kept_harness(&dir, false);
        let log = dir.0.join("log.txt");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        // The pauses count, not the time since the first message.
        let mut lines = Vec::new();
        for second in [1, 40, 80, 139, 199] {
            state.lock().unwrap().foreign = 1;
            harness.turn_at(Duration::from_secs(second));
            assert_eq!(harness.worker.next_deadline(), None);
            let text = fs::read_to_string(&log).unwrap();
            lines.push(text.matches("another program talks to it").count());
        }

        assert_eq!(lines, [1, 1, 1, 1, 2]);
    }

    #[test]
    fn program_that_keeps_talking_is_logged_once_until_the_keyboard_is_found_again() {
        let dir = TempDir::new("kept-talking");
        let (mut harness, state) = kept_harness(&dir, false);
        let log = dir.0.join("log.txt");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        let lines = || {
            let text = fs::read_to_string(&log).unwrap();
            text.matches("another program talks to it").count()
        };
        let before = harness.g_hub_checks();

        for turn in 0..4 {
            state.lock().unwrap().foreign = 3;
            harness.turn_at(OTHER_PROGRAM_PAUSE * turn);
        }

        assert_eq!(lines(), 1);
        // iCUE may have started meanwhile, and nothing else would tell.
        assert_eq!(harness.g_hub_checks(), before + 4);
        harness.icue().store(true, Ordering::SeqCst);
        state.lock().unwrap().foreign = 1;
        harness.turn_at(OTHER_PROGRAM_PAUSE * 4);
        assert!(harness.worker.slots[0].device.is_none());
        harness.icue().store(false, Ordering::SeqCst);
        harness.will_find(vec![kept_keyboard(&state)]);
        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(OTHER_PROGRAM_PAUSE * 5);
        harness.turn_at(OTHER_PROGRAM_PAUSE * 5);
        state.lock().unwrap().foreign = 1;
        harness.turn_at(OTHER_PROGRAM_PAUSE * 6);
        assert_eq!(lines(), 2);
    }

    #[test]
    fn kept_keyboard_is_listed_but_not_read_while_icue_runs() {
        let dir = TempDir::new("kept-icue");
        let (mut harness, state) = kept_harness(&dir, true);
        let view = harness.kept_view();
        let scans = harness.scans.load(Ordering::SeqCst);

        // Neither forgotten nor looked for.
        harness.turn_at(FORGET_AFTER * 2);

        assert_eq!(view.connection, None);
        assert_eq!(state.lock().unwrap().reads, 0);
        assert_eq!(harness.scans.load(Ordering::SeqCst), scans);
        assert_eq!(harness.kept_view().connection, None);
    }

    #[test]
    fn kept_keyboard_comes_back_when_icue_exits() {
        let dir = TempDir::new("kept-exit");
        let (mut harness, state) = kept_harness(&dir, true);
        harness.icue().store(false, Ordering::SeqCst);
        *harness.signalled.lock().unwrap() = vec![ICUE_HANDLE];
        harness.will_find(vec![kept_keyboard(&state)]);

        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(1));

        let view = harness.kept_view();
        assert_eq!(view.connection, Some(Connection::Wired));
        assert!(view.settings.contains(&brightness(92)));
    }

    #[test]
    fn kept_keyboard_comes_back_when_a_protected_icue_is_gone() {
        let dir = TempDir::new("kept-protected");
        let (mut harness, state) = kept_harness(&dir, false);
        let protected = &harness.worker.environment.icue_protected;
        protected.store(true, Ordering::SeqCst);
        harness.icue().store(true, Ordering::SeqCst);
        state.lock().unwrap().foreign = 1;
        harness.turn_at(Duration::from_secs(1));
        let closed = harness.worker.slots[0].device.is_none();

        // Nothing tells that it exited, so the next look at the window does.
        harness.icue().store(false, Ordering::SeqCst);
        harness.will_find(vec![kept_keyboard(&state)]);
        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(Duration::from_secs(20));
        harness.turn_at(Duration::from_secs(20));

        assert!(closed);
        assert_eq!(harness.kept_view().connection, Some(Connection::Wired));
    }

    #[test]
    fn kept_keyboard_is_not_read_after_an_unlock_while_icue_runs() {
        let dir = TempDir::new("kept-unlock");
        let (mut harness, state) = kept_harness(&dir, false);
        let pause = |paused| Command::SetSession(locked_if(paused));
        harness.commands.send(pause(true)).unwrap();
        harness.turn_at(Duration::from_secs(1));
        let reads = state.lock().unwrap().reads;
        harness.icue().store(true, Ordering::SeqCst);

        harness.commands.send(pause(false)).unwrap();
        harness.turn_at(Duration::from_secs(2));

        assert_eq!(state.lock().unwrap().reads, reads);
        assert!(harness.worker.slots[0].device.is_none());
    }

    #[test]
    fn kept_keyboard_that_is_silent_at_first_is_connected_again() {
        let dir = TempDir::new("kept-silent");
        let state = Arc::new(Mutex::new(KeptState {
            brightness: 92,
            silent_reads: 1,
            ..KeptState::default()
        }));
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.will_find(vec![kept_keyboard(&state)]);
        harness.worker.start(harness.start);
        harness.will_find(vec![kept_keyboard(&state)]);

        harness.turn_at(Duration::from_secs(60));
        harness.turn_at(Duration::from_secs(60));

        let view = harness.kept_view();
        assert_eq!(view.connection, Some(Connection::Wired));
        assert!(view.settings.contains(&brightness(92)));
    }

    #[test]
    fn kept_keyboard_is_read_again_when_its_page_is_opened() {
        let dir = TempDir::new("kept-page");
        let (mut harness, state) = kept_harness(&dir, false);
        harness.show(Shown::Window);
        harness.turn_at(Duration::from_secs(1));
        state.lock().unwrap().brightness = 33;

        harness.show(Shown::Device(KEPT_KEY));
        harness.turn_at(Duration::from_secs(2));

        assert!(harness.kept_view().settings.contains(&brightness(33)));
    }

    /// Device key of the fake wireless keyboard that keeps its settings.
    const SLEEPER_KEY: DeviceKey = DeviceKey::new(0x0C45, 0x80CC);

    #[derive(Default)]
    #[expect(
        clippy::struct_excessive_bools,
        reason = "independent faults, set by the tests"
    )]
    struct SleeperState {
        brightness: u8,
        percent: u8,
        /// Whether it answers nothing.
        is_silent: bool,
        /// What it has stored, for a backup; `None`: it has none to make.
        stored: Option<&'static str>,
        /// Whether it falls asleep right after the next change.
        sleeps_after_change: bool,
        /// The light it shows, if its light is what can be changed.
        light: Option<StoredLight>,
        /// Whether it tells the color of that, because it was chosen with Fn.
        tells_color: bool,
        /// How the next change of the light fails, although it is made.
        light_error: Option<Error>,
        /// The colors of its keys, if it stores them.
        key_colors: Option<KeyColors>,
        /// Whether reads of a table get no answer, unlike everything else.
        has_silent_table: bool,
        /// How the next change of the key colors fails, although it is made.
        key_colors_error: Option<Error>,
        /// What it was asked to change of them.
        changed_colors: Vec<KeyColors>,
        /// What its light is changed to with Fn during the next change of them.
        fn_light: Option<StoredLight>,
        /// Its pairs of keys, if it stores them.
        key_pairs: Option<KeyPairs>,
        /// How the next change of a pair fails, although it is made.
        key_pair_error: Option<Error>,
        /// Whether changes of pairs find that the keys were changed meanwhile.
        has_other_pairs: bool,
        /// What it was asked to change of them.
        changed_pairs: Vec<PairChange>,
        /// What its keys do on each layer, if it stores that.
        stored_keys: BTreeMap<KeyLayer, StoredKeys>,
        /// How the next change of a key fails, although it is made.
        key_error: Option<Error>,
        /// Whether a change of a key that fails is not stored.
        keeps_keys: bool,
        /// The work that a key has from the factory: it is stored as the default.
        reads_as_default: Option<mygearpanel_core::KeyWork>,
        /// What it was asked to change of them.
        changed_keys: Vec<KeyChange>,
        /// The layer that is read with an odd reply.
        odd_layer: Option<KeyLayer>,
        /// How long every change of a table takes.
        change_time: Duration,
        /// How long all of them have taken.
        busy: Arc<Mutex<Duration>>,
        /// Runs during the next change of a pair or a key, as if the UI did something.
        during_change: Option<Box<dyn FnOnce() + Send>>,
        /// Whether its pairs are read with an odd reply.
        has_odd_pairs: bool,
        /// What it reports while it is asked next.
        during_request: Vec<DeviceEvent>,
        /// How often it is asked, if not as [`FakeSleeper`] says.
        schedule: Option<mygearpanel_core::AskSchedule>,
        /// Results of the next `poll_event` calls; `Ok(None)` after them.
        events: VecDeque<mygearpanel_core::Result<Option<DeviceEvent>>>,
        /// Everything it was asked for, in order.
        requests: Vec<&'static str>,
        /// Whether nothing can be sent to it any more.
        is_unplugged: bool,
        /// How often it was asked whether it is awake.
        awake_questions: usize,
    }

    impl SleeperState {
        /// Answers a change of its pairs, which `make` makes.
        fn change_pairs(
            &mut self,
            change: PairChange,
            make: impl FnOnce(&mut Vec<KeyPair>),
        ) -> mygearpanel_core::Result<TableOutcome> {
            self.ask("change key pair")?;
            self.spend_change();
            self.changed_pairs.push(change);
            if self.has_other_pairs {
                return Ok(TableOutcome::ChangedMeanwhile);
            }
            if let Some(stored) = self.key_pairs.as_mut() {
                make(&mut stored.pairs);
                // In the order of its table.
                stored.pairs.sort_by_key(|pair| pair.first);
            }
            self.key_pair_error
                .take()
                .map_or(Ok(TableOutcome::Stored), Err)
        }

        /// Lets the time of a change of a table pass, and what happens meanwhile.
        fn spend_change(&mut self) {
            *self.busy.lock().unwrap() += self.change_time;
            if let Some(during_change) = self.during_change.take() {
                during_change();
            }
            self.is_silent = self.sleeps_after_change;
        }

        /// Notes the request `name`; it fails while the keyboard is silent.
        fn ask(&mut self, name: &'static str) -> mygearpanel_core::Result<()> {
            self.requests.push(name);
            let events = mem::take(&mut self.during_request);
            self.events
                .extend(events.into_iter().map(|event| Ok(Some(event))));
            if self.is_silent {
                Err(Error::Timeout)
            } else {
                Ok(())
            }
        }
    }

    /// A wireless keyboard that keeps its settings, answers nothing while it
    /// sleeps and reports when it wakes up.
    struct FakeSleeper {
        info: DeviceInfo,
        connection: Connection,
        state: Arc<Mutex<SleeperState>>,
        /// Whether it was silent when it was found.
        waiting: bool,
        reports_waking: bool,
    }

    impl FakeSleeper {
        fn boxed(connection: Connection, state: &Arc<Mutex<SleeperState>>) -> Box<Self> {
            Box::new(Self {
                info: DeviceInfo {
                    vendor_id: 0x0C45,
                    product_id: 0x80CC,
                    name: "Wireless keyboard".to_owned(),
                    kind: DeviceKind::Keyboard,
                },
                connection,
                state: Arc::clone(state),
                waiting: false,
                reports_waking: connection != Connection::Wired,
            })
        }

        /// Returns the keyboard as a rescan finds it while it sleeps.
        fn waiting() -> Box<dyn Device + Send> {
            Self::waiting_with(&Arc::default())
        }

        fn waiting_with(state: &Arc<Mutex<SleeperState>>) -> Box<dyn Device + Send> {
            Box::new(Self {
                waiting: true,
                ..*Self::boxed(Connection::Wireless, state)
            })
        }

        /// Returns one that does not promise to report when it wakes up.
        fn without_promise(state: &Arc<Mutex<SleeperState>>) -> Box<dyn Device + Send> {
            Box::new(Self {
                reports_waking: false,
                ..*Self::boxed(Connection::Wireless, state)
            })
        }
    }

    impl Device for FakeSleeper {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            if self.state.lock().unwrap().light.is_some() {
                &[SettingKind::StoredLight]
            } else {
                &[SettingKind::Brightness]
            }
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            state.ask("apply")?;
            state.is_silent = state.sleeps_after_change;
            match setting {
                Setting::Brightness(brightness) => state.brightness = brightness.get(),
                Setting::StoredLight(light) => {
                    state.light = Some(light);
                    state.tells_color = false;
                }
                _ => {}
            }
            state.light_error.take().map_or(Ok(()), Err)
        }

        fn connection(&self) -> Connection {
            self.connection
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            let state = self.state.lock().unwrap();
            Ok(Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: true,
                oled: None,
                lighting: Some(LightingCapabilities {
                    static_color: false,
                    onboard: false,
                    brightness: mygearpanel_core::BrightnessControl::Independent,
                    stored: state.light.map(|_| StoredEffects {
                        key_colors: state.key_colors.is_some(),
                        ..STORED_EFFECTS
                    }),
                }),
                key_pairs: state.key_pairs.as_ref().map(|_| 40),
                stored_keys: (!state.stored_keys.is_empty()).then_some(StoredKeysSpec {
                    kinds: &[],
                    functions: &[],
                    mouse: &[],
                    has_fn_layer: state.stored_keys.contains_key(&KeyLayer::WithFn),
                    fixed: &[],
                    macros: None,
                }),
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            })
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            if !self.takes_settings() {
                return Err(Error::UnsupportedSetting(kind));
            }
            let mut state = self.state.lock().unwrap();
            state.ask("read")?;
            Ok(Some(state.light.map_or_else(
                || brightness(state.brightness),
                |light| Setting::StoredLight(told(light, state.tells_color)),
            )))
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            let mut state = self.state.lock().unwrap();
            state.ask("battery")?;
            Battery::new(state.percent, false).map(Some)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            let mut state = self.state.lock().unwrap();
            state.events.pop_front().unwrap_or(Ok(None))
        }

        fn keeps_settings(&self) -> bool {
            true
        }

        fn backup(&mut self) -> mygearpanel_core::Result<Option<String>> {
            let mut state = self.state.lock().unwrap();
            if state.stored.is_some() {
                state.ask("backup")?;
            }
            Ok(state.stored.map(str::to_owned))
        }

        fn has_backup(&self) -> bool {
            self.state.lock().unwrap().stored.is_some()
        }

        fn key_colors(&mut self) -> mygearpanel_core::Result<KeyColors> {
            let mut state = self.state.lock().unwrap();
            state.ask("key colors")?;
            if state.has_silent_table {
                return Err(Error::Timeout);
            }
            state.key_colors.clone().ok_or_else(odd_reply)
        }

        fn change_key_colors(&mut self, colors: &KeyColors) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            state.ask("change key colors")?;
            *state.busy.lock().unwrap() += state.change_time;
            state.is_silent = state.sleeps_after_change;
            state.changed_colors.push(colors.clone());
            if let Some(stored) = state.key_colors.as_mut() {
                stored.merge(colors.clone());
            }
            state.light = state.fn_light.take().or(state.light);
            state.key_colors_error.take().map_or(Ok(()), Err)
        }

        fn key_pairs(&mut self) -> mygearpanel_core::Result<KeyPairs> {
            let mut state = self.state.lock().unwrap();
            state.ask("key pairs")?;
            if state.has_silent_table {
                return Err(Error::Timeout);
            }
            let pairs = state.key_pairs.clone().filter(|_| !state.has_odd_pairs);
            pairs.ok_or_else(odd_reply)
        }

        fn set_key_pair(&mut self, pair: &KeyPair) -> mygearpanel_core::Result<TableOutcome> {
            let mut state = self.state.lock().unwrap();
            state.change_pairs(PairChange::Set(*pair), |pairs| {
                pairs.retain(|old| old.first != pair.first);
                pairs.push(*pair);
            })
        }

        fn separate_keys(
            &mut self,
            first: PartId,
            second: PartId,
        ) -> mygearpanel_core::Result<TableOutcome> {
            let mut state = self.state.lock().unwrap();
            state.change_pairs(PairChange::Separate(first, second), |pairs| {
                pairs.retain(|old| old.first != first);
            })
        }

        fn stored_keys(&mut self, layer: KeyLayer) -> mygearpanel_core::Result<StoredKeys> {
            let mut state = self.state.lock().unwrap();
            state.ask(match layer {
                KeyLayer::Plain => "keys",
                KeyLayer::WithFn => "keys with Fn",
            })?;
            if state.has_silent_table {
                return Err(Error::Timeout);
            }
            let is_odd = state.odd_layer == Some(layer);
            let keys = state.stored_keys.get(&layer).filter(|_| !is_odd);
            keys.cloned().ok_or_else(odd_reply)
        }

        fn change_key(&mut self, change: &KeyChange) -> mygearpanel_core::Result<TableOutcome> {
            let mut state = self.state.lock().unwrap();
            state.ask("change key")?;
            state.spend_change();
            state.changed_keys.push(*change);
            let factory = state.reads_as_default;
            let wanted = change.wanted.filter(|work| factory != Some(*work));
            let wanted = wanted.map_or(StoredWork::Default, StoredWork::Set);
            let error = state.key_error.take();
            let is_stored = error.is_none() || !state.keeps_keys;
            let works = state.stored_keys.get_mut(&change.layer);
            let works = &mut works.ok_or_else(odd_reply)?.works;
            let now = works[&change.part];
            if now != change.seen && now != wanted {
                return Ok(TableOutcome::ChangedMeanwhile);
            }
            if is_stored {
                works.insert(change.part, wanted);
            }
            error.map_or(Ok(TableOutcome::Stored), Err)
        }

        fn takes_settings(&self) -> bool {
            self.connection != Connection::Bluetooth
        }

        fn is_waiting(&self) -> bool {
            self.waiting
        }

        fn reports_waking(&self) -> bool {
            self.reports_waking
        }

        fn ask_schedule(&self) -> Option<mygearpanel_core::AskSchedule> {
            let has_times = self.reports_waking || self.connection == Connection::Wired;
            let schedule = self.state.lock().unwrap().schedule;
            has_times.then_some(schedule.unwrap_or(mygearpanel_core::AskSchedule {
                hidden: Duration::from_mins(1),
                window: Duration::from_mins(1),
                page: Duration::from_secs(20),
            }))
        }

        fn can_miss_waking(&self) -> bool {
            self.reports_waking && self.connection == Connection::Wireless
        }

        fn ask_if_awake(&mut self) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            state.awake_questions += 1;
            if state.is_unplugged {
                return Err(Error::Disconnected);
            }
            if !state.is_silent {
                state.events.push_back(Ok(Some(DeviceEvent::Heard)));
            }
            Ok(())
        }

        fn try_battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            let mut state = self.state.lock().unwrap();
            state.ask("try")?;
            Battery::new(state.percent, false).map(Some)
        }
    }

    /// What a [`FakeSleeper`] with a light offers.
    const STORED_EFFECTS: StoredEffects = StoredEffects {
        effects: &[
            EffectOptions {
                effect: StoredEffect::Wave,
                has_speed: true,
                directions: &[Direction::Right, Direction::Left],
                has_color: true,
            },
            EffectOptions {
                effect: StoredEffect::Snow,
                has_speed: true,
                directions: &[],
                has_color: true,
            },
            EffectOptions {
                effect: StoredEffect::ColorCycle,
                has_speed: true,
                directions: &[],
                has_color: false,
            },
        ],
        brightness_step: 20,
        key_colors: false,
    };

    /// Returns what a keyboard tells of its `light`: its color only if `tells_color`,
    /// and while it is off not its effect.
    fn told(light: StoredLight, tells_color: bool) -> StoredLight {
        StoredLight {
            effect: light.effect.filter(|_| light.is_on),
            direction: light.direction.filter(|_| light.is_on),
            color: match light.color {
                StoredColor::One(_) if !tells_color => StoredColor::Unknown,
                color => color,
            },
            ..light
        }
    }

    /// Starts a worker with the keyboard on `connection`, awake, with 92 % of
    /// light and 80 % of battery, and forgets what it was asked until then.
    fn sleeper_harness(
        dir: &TempDir,
        connection: Connection,
    ) -> (Harness, Arc<Mutex<SleeperState>>) {
        harness_with(dir, |state| FakeSleeper::boxed(connection, state))
    }

    /// Starts a worker like [`sleeper_harness`] with the keyboard that `keyboard`
    /// makes.
    fn harness_with(
        dir: &TempDir,
        keyboard: impl FnOnce(&Arc<Mutex<SleeperState>>) -> Box<dyn Device + Send>,
    ) -> (Harness, Arc<Mutex<SleeperState>>) {
        let state = Arc::new(Mutex::new(SleeperState {
            brightness: 92,
            percent: 80,
            ..SleeperState::default()
        }));
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.will_find(vec![keyboard(&state)]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);
        take_requests(&state);
        (harness, state)
    }

    fn take_requests(state: &Mutex<SleeperState>) -> Vec<&'static str> {
        mem::take(&mut state.lock().unwrap().requests)
    }

    fn report(state: &Mutex<SleeperState>, event: DeviceEvent) {
        let mut state = state.lock().unwrap();
        state.events.push_back(Ok(Some(event)));
    }

    /// Lets the keyboard fall asleep, which it reports, at 1 second.
    fn fall_asleep(harness: &mut Harness, state: &Mutex<SleeperState>) {
        fall_asleep_at(harness, state, Duration::from_secs(1));
    }

    fn fall_asleep_at(harness: &mut Harness, state: &Mutex<SleeperState>, at: Duration) {
        state.lock().unwrap().is_silent = true;
        report(state, DeviceEvent::Disconnected);
        harness.turn_at(at);
        assert_eq!(harness.sleeper_view().connection, None);
    }

    impl Harness {
        fn sleeper_view(&self) -> DeviceView {
            self.last_view_for(SLEEPER_KEY).unwrap()
        }

        fn apply_to_sleeper(&self, setting: Setting) {
            let command = Command::Apply(SLEEPER_KEY, setting);
            self.commands.send(command).unwrap();
        }

        /// Checks that the silent keyboard is only listed as not connected: its
        /// handle is there, and nothing looks for it after `scans` scans.
        fn assert_waits_for_sleeper(&self, scans: usize) {
            assert_eq!(self.sleeper_view().connection, None);
            assert!(self.worker.slots[0].device.is_some(), "handle kept");
            assert!(!self.worker.rescan_due);
            assert_eq!(self.worker.retries.due, None);
            assert_eq!(self.scans.load(Ordering::SeqCst), scans);
        }
    }

    #[test]
    fn window_shown_while_a_keyboard_sleeps_looks_for_it_once() {
        let dir = TempDir::new("sleeper-window");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        fall_asleep(&mut harness, &state);
        harness.will_find(vec![FakeSleeper::waiting()]);

        harness.commands.send(Command::WindowShown).unwrap();
        harness.show(Shown::Window);
        for at in 2..100 {
            harness.turn_at(Duration::from_secs(at));
        }

        assert_eq!(take_requests(&state), [""; 0]);
        harness.assert_waits_for_sleeper(2);
        assert_eq!(harness.sleeper_view().settings, [brightness(92)]);
    }

    #[test]
    fn keyboard_whose_waking_was_not_heard_is_found_by_the_next_action() {
        #[derive(Debug, Clone, Copy)]
        enum Action {
            ShowWindow,
            Unlock,
            Resume,
        }
        for action in [Action::ShowWindow, Action::Unlock, Action::Resume] {
            let dir = TempDir::new("sleeper-unheard");
            let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
            fall_asleep(&mut harness, &state);
            state.lock().unwrap().is_silent = false;
            harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);

            match action {
                Action::ShowWindow => harness.show(Shown::Window),
                Action::Unlock => harness.session(SessionState::Locked),
                Action::Resume => harness.session(SessionState::Asleep),
            }
            harness.turn_at(Duration::from_secs(2));
            harness.session(SessionState::Active);
            harness.turn_at(Duration::from_secs(3));

            let view = harness.sleeper_view();
            assert_eq!(view.connection, Some(Connection::Wireless), "{action:?}");
            assert_eq!(harness.scans.load(Ordering::SeqCst), 2, "{action:?}");
        }
    }

    #[test]
    fn opening_the_page_of_a_headset_looks_for_the_vendor_application_once() {
        let dir = TempDir::new("headset-page-checks");
        let (mut harness, _headset) = headset_harness(&dir);
        harness.show(Shown::Window);
        harness.turn_at(Duration::from_secs(1));
        let before = harness.g_hub_checks();

        harness.show(Shown::Device(HEADSET_KEY));
        harness.turn_at(Duration::from_secs(2));

        assert_eq!(harness.g_hub_checks(), before + 1);
    }

    /// Starts a worker with the keyboard and a mouse, which are both asleep.
    fn sleeper_and_mouse_harness(dir: &TempDir) -> (Harness, Arc<Mutex<SleeperState>>, Shared) {
        let (mut harness, state) = sleeper_harness(dir, Connection::Wireless);
        let (mouse, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![mouse]);
        harness.device_arrives_at(Duration::ZERO);
        let asleep = Ok(Some(DeviceEvent::Disconnected));
        script.lock().unwrap().events.push_back(asleep);
        // Long after the arrival, which would explain a lost link.
        harness.turn_at(Duration::from_secs(20));
        fall_asleep_at(&mut harness, &state, Duration::from_secs(21));
        take_requests(&state);
        harness.connects.lock().unwrap().clear();
        (harness, state, script)
    }

    #[test]
    fn window_shown_looks_for_a_mouse_and_a_sleeping_keyboard_in_one_scan() {
        let dir = TempDir::new("sleeper-and-mouse");
        let (mut harness, state, _script) = sleeper_and_mouse_harness(&dir);
        let scans = harness.scans.load(Ordering::SeqCst);
        let (mouse, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![mouse, FakeSleeper::waiting()]);

        harness.commands.send(Command::WindowShown).unwrap();
        harness.show(Shown::Window);
        harness.turn_at(Duration::from_secs(22));

        assert_eq!(take_requests(&state), [""; 0]);
        harness.assert_waits_for_sleeper(scans + 1);
        let mouse = harness.last_view_for(KEY).unwrap();
        assert_eq!(mouse.connection, Some(Connection::Wireless));
    }

    #[test]
    fn opening_the_page_of_a_silent_keyboard_looks_only_for_it() {
        let dir = TempDir::new("sleeper-page-mouse");
        let (mut harness, _state, _script) = sleeper_and_mouse_harness(&dir);
        let (mouse, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![mouse, FakeSleeper::waiting()]);

        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at(Duration::from_secs(22));

        assert_eq!(*harness.connects.lock().unwrap(), [0x80CC]);
        assert_eq!(harness.last_view_for(KEY).unwrap().connection, None);
    }

    #[test]
    fn opening_the_page_of_a_silent_keyboard_looks_for_it_once() {
        let dir = TempDir::new("sleeper-page");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1, "it is connected");
        harness.show(Shown::Window);
        fall_asleep(&mut harness, &state);
        take_requests(&state);
        // Not even a failed probe is tried again.
        harness.worker.environment.timeouts = vec!["probe timed out".to_owned()];
        harness.will_find(vec![FakeSleeper::waiting()]);
        let before = harness.sleeper_view();
        let attempts = harness.worker.retries.attempts;

        harness.show(Shown::Device(SLEEPER_KEY));
        for at in [2, 3, 100] {
            harness.turn_at(Duration::from_secs(at));
        }

        harness.assert_waits_for_sleeper(2);
        assert_eq!(harness.sleeper_view(), before);
        assert_eq!(harness.worker.retries.attempts, attempts);
        assert!(!harness.worker.retries.failed);
        assert_eq!(take_requests(&state), [""; 0]);
        // The old handle is still the one that tells of the wake.
        state.lock().unwrap().is_silent = false;
        report(&state, DeviceEvent::Connected);
        harness.turn_at(Duration::from_secs(101));
        assert_eq!(take_requests(&state), ["read", "battery"]);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn awake_keyboard_that_was_missed_comes_back_when_its_page_is_opened() {
        let dir = TempDir::new("sleeper-missed");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        state.lock().unwrap().is_silent = true;
        harness.show(Shown::Window);
        harness.turn_at(Duration::from_secs(20));
        harness.assert_waits_for_sleeper(1);
        take_requests(&state);
        {
            let mut state = state.lock().unwrap();
            (state.is_silent, state.brightness, state.percent) = (false, 40, 60);
        }
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);

        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at(Duration::from_secs(21));
        harness.turn_at(Duration::from_secs(22));

        assert_eq!(take_requests(&state), ["battery", "read"]);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wireless));
        assert_eq!(view.settings, [brightness(40)]);
        assert_eq!(view.battery, Some(Battery::new(60, false).unwrap()));
    }

    #[test]
    fn unlock_while_a_keyboard_sleeps_looks_for_it_once() {
        let dir = TempDir::new("sleeper-unlock");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        fall_asleep(&mut harness, &state);
        harness.will_find(vec![FakeSleeper::waiting()]);

        for (is_locked, at, scans) in [(true, 2, 1), (false, 3, 2), (false, 100, 2)] {
            let command = Command::SetSession(locked_if(is_locked));
            harness.commands.send(command).unwrap();
            harness.turn_at(Duration::from_secs(at));

            assert_eq!(take_requests(&state), [""; 0]);
            harness.assert_waits_for_sleeper(scans);
        }
    }

    #[test]
    fn keyboard_that_times_out_is_disconnected_and_keeps_its_handle() {
        let dir = TempDir::new("sleeper-timeout");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        // It does not always report that it falls asleep.
        state.lock().unwrap().is_silent = true;

        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at(Duration::from_secs(100));
        harness.turn_at(Duration::from_secs(101));

        assert_eq!(take_requests(&state), ["read"]);
        harness.assert_waits_for_sleeper(1);
        let view = harness.sleeper_view();
        assert_eq!(view.settings, [brightness(92)]);
        assert_eq!(view.battery, Some(Battery::new(80, false).unwrap()));
    }

    #[test]
    fn keyboard_that_wakes_is_connected_again_and_read() {
        let dir = TempDir::new("sleeper-wakes");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        fall_asleep(&mut harness, &state);
        {
            let mut state = state.lock().unwrap();
            (state.is_silent, state.brightness, state.percent) = (false, 40, 60);
        }

        report(&state, DeviceEvent::Connected);
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["read", "battery"]);
        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wireless));
        assert_eq!(view.settings, [brightness(40)]);
        assert_eq!(view.battery, Some(Battery::new(60, false).unwrap()));
    }

    #[test]
    fn keyboard_that_reports_waking_while_connected_is_read_again() {
        let dir = TempDir::new("sleeper-wakes-twice");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        harness.take_messages();
        state.lock().unwrap().brightness = 40;

        report(&state, DeviceEvent::Connected);
        report(&state, DeviceEvent::Connected);
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(
            take_requests(&state),
            ["read", "battery", "read", "battery"]
        );
        assert_eq!(device_lists(&harness.take_messages()), 1, "one change");
        let slot = &harness.worker.slots[0];
        assert!(slot.connected && slot.device.is_some());
        assert_eq!(slot.kept, vec![brightness(40)]);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn keyboard_that_wakes_during_a_read_without_an_answer_is_read_again() {
        let dir = TempDir::new("sleeper-wakes-meanwhile");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        {
            let mut state = state.lock().unwrap();
            state.is_silent = true;
            state.during_request = vec![DeviceEvent::Connected];
        }
        harness.show(Shown::Window);
        harness.turn_at(Duration::from_secs(20));
        harness.assert_waits_for_sleeper(1);
        assert!(harness.worker.events_waiting, "it does not sleep on them");

        state.lock().unwrap().is_silent = false;
        harness.turn_at(Duration::from_secs(21));

        assert_eq!(take_requests(&state), ["read", "read", "battery"]);
        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wireless));
    }

    #[test]
    fn device_without_the_promise_to_report_waking_is_looked_for_after_a_timeout() {
        let dir = TempDir::new("sleeper-no-promise");
        let (mut harness, state) = harness_with(&dir, FakeSleeper::without_promise);
        state.lock().unwrap().is_silent = true;

        harness.show(Shown::Window);
        harness.turn_at(Duration::from_secs(20));

        assert!(harness.worker.slots[0].device.is_none());
        assert!(harness.worker.retries.due.is_some());
        state.lock().unwrap().is_silent = false;
        harness.will_find(vec![FakeSleeper::without_promise(&state)]);
        harness.turn_at(Duration::from_secs(21));

        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wireless));
    }

    #[test]
    fn device_that_reports_its_level_is_only_asked_for_its_settings() {
        let dir = TempDir::new("sleeper-no-battery");
        let (mut harness, state) = harness_with(&dir, FakeSleeper::without_promise);
        let mut requests = Vec::new();

        report(&state, DeviceEvent::Connected);
        harness.turn_at_second(20);
        requests.push(take_requests(&state));
        for shown in [Shown::Window, Shown::Device(SLEEPER_KEY)] {
            harness.show(shown);
            harness.turn_at_second(21);
            requests.push(take_requests(&state));
        }
        harness.session(SessionState::Locked);
        harness.session(SessionState::Active);
        harness.turn_at_second(22);
        requests.push(take_requests(&state));

        assert_eq!(requests, vec![vec!["read"]; 4]);
    }

    #[test]
    fn keyboard_that_falls_silent_right_after_it_was_found_is_asked_once() {
        let dir = TempDir::new("sleeper-attach");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        fall_asleep(&mut harness, &state);
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);

        harness.device_arrives_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["battery"]);
        harness.assert_waits_for_sleeper(2);
        let view = harness.sleeper_view();
        assert_eq!(view.settings, [brightness(92)]);
        assert_eq!(view.battery, Some(Battery::new(80, false).unwrap()));
    }

    #[test]
    fn keyboard_that_woke_and_missed_the_look_is_looked_for_again() {
        let dir = TempDir::new("sleeper-woke-missed");
        let (mut harness, state) = harness_with(&dir, FakeSleeper::waiting_with);
        harness.will_find(vec![FakeSleeper::waiting_with(&state)]);
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);

        report(&state, DeviceEvent::Connected);
        harness.turn_at(Duration::from_secs(20));
        assert_eq!(harness.sleeper_view().connection, None);
        harness.turn_at(Duration::from_secs(21));

        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wireless));
        for at in [22, 30, 100] {
            harness.turn_at(Duration::from_secs(at));
        }
        assert_eq!(harness.scans.load(Ordering::SeqCst), 3);
        assert_eq!(harness.worker.retries.due, None);
    }

    #[test]
    fn keyboard_that_woke_and_stays_silent_is_looked_for_a_few_times_only() {
        let dir = TempDir::new("sleeper-woke-silent");
        let (mut harness, state) = harness_with(&dir, FakeSleeper::waiting_with);
        for _ in 0..20 {
            harness.will_find(vec![FakeSleeper::waiting_with(&state)]);
        }

        report(&state, DeviceEvent::Connected);
        for at in 20..200 {
            harness.turn_at(Duration::from_secs(at));
        }

        // The start, the look for the report and one after each delay.
        let looks = 2 + RETRY_DELAYS.len();
        harness.assert_waits_for_sleeper(looks);
        // A look for another reason plans no more of them.
        harness.device_arrives_at(Duration::from_secs(300));
        for at in 300..400 {
            harness.turn_at(Duration::from_secs(at));
        }
        harness.assert_waits_for_sleeper(looks + 1);
    }

    #[test]
    fn keyboard_that_woke_and_fell_asleep_again_plans_no_more_looks() {
        let dir = TempDir::new("sleeper-woke-slept");
        let (mut harness, state) = harness_with(&dir, FakeSleeper::waiting_with);
        for _ in 0..20 {
            harness.will_find(vec![FakeSleeper::waiting_with(&state)]);
        }

        report(&state, DeviceEvent::Connected);
        harness.turn_at(Duration::from_secs(20));
        report(&state, DeviceEvent::Disconnected);
        for at in 21..100 {
            harness.turn_at(Duration::from_secs(at));
        }

        // The look for the report, and the one that was planned already.
        harness.assert_waits_for_sleeper(3);
    }

    #[test]
    fn keyboard_asleep_when_it_is_found_is_looked_for_once_more() {
        let dir = TempDir::new("sleeper-start");
        let (mut harness, state) = harness_with(&dir, FakeSleeper::waiting_with);
        for _ in 0..20 {
            harness.will_find(vec![FakeSleeper::waiting_with(&state)]);
        }

        harness.turn_at(Duration::from_secs(1));
        harness.assert_waits_for_sleeper(1);
        assert!(wait_timeouts(&harness).last().unwrap().is_some(), "wakes");
        for at in 2..100 {
            harness.turn_at(Duration::from_secs(at));
        }
        harness.assert_waits_for_sleeper(2);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None), "no timer");

        // Its receiver is pulled out and plugged in again: it is found anew.
        let gone = Err(Error::Disconnected);
        state.lock().unwrap().events.push_back(gone);
        for at in 100..200 {
            harness.turn_at(Duration::from_secs(at));
        }
        harness.assert_waits_for_sleeper(4);
    }

    #[test]
    fn awake_keyboard_that_missed_its_only_try_is_found_a_little_later() {
        let dir = TempDir::new("sleeper-missed-try");
        let (mut harness, state) = harness_with(&dir, FakeSleeper::waiting_with);
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);

        for at in 1..100 {
            harness.turn_at(Duration::from_secs(at));
        }

        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wireless));
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn keyboard_that_reports_waking_twice_is_awaited_once() {
        let dir = TempDir::new("sleeper-awaited");
        let (mut harness, state) = harness_with(&dir, FakeSleeper::waiting_with);
        harness.will_find(vec![FakeSleeper::waiting_with(&state)]);

        report(&state, DeviceEvent::Connected);
        report(&state, DeviceEvent::Connected);
        harness.turn_at(Duration::from_secs(1));

        assert_eq!(harness.worker.retries.awaited, [SLEEPER_KEY]);
    }

    #[test]
    fn change_on_a_silent_keyboard_is_tried_once() {
        let dir = TempDir::new("sleeper-change");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        state.lock().unwrap().is_silent = true;
        let failure = |reason| DeviceFailure {
            device: SLEEPER_KEY,
            action: FailedAction::Apply,
            setting: Some(SettingKind::Brightness),
            reason,
        };

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["apply"]);
        assert_eq!(
            failures(&harness.take_messages()),
            [failure(FailureReason::TimedOut)]
        );
        // Now it is known to sleep, so the next one is not even sent.
        harness.apply_to_sleeper(brightness(60));
        harness.turn_at(Duration::from_secs(21));

        assert_eq!(take_requests(&state), [""; 0]);
        assert_eq!(
            failures(&harness.take_messages()),
            [failure(FailureReason::NotConnected)]
        );
        let slot = &harness.worker.slots[0];
        assert!(!slot.connected && slot.device.is_some());
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn keyboard_that_falls_asleep_after_a_change_is_disconnected() {
        let dir = TempDir::new("sleeper-after-change");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        state.lock().unwrap().sleeps_after_change = true;

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["apply", "read"]);
        harness.assert_waits_for_sleeper(1);
        assert_eq!(harness.sleeper_view().settings, [brightness(50)]);
    }

    #[test]
    fn battery_of_a_keyboard_is_read_when_the_window_is_shown() {
        let dir = TempDir::new("sleeper-battery");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        state.lock().unwrap().percent = 70;

        harness.show(Shown::Window);
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["read", "battery"]);
        let view = harness.sleeper_view();
        assert_eq!(view.battery, Some(Battery::new(70, false).unwrap()));
        assert_eq!(
            harness.readings(SLEEPER_KEY).len(),
            2,
            "like a reported one"
        );
    }

    #[test]
    fn sleeping_keyboard_is_forgotten_after_its_receiver_is_pulled_out() {
        let dir = TempDir::new("sleeper-receiver");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        fall_asleep(&mut harness, &state);
        let sleeps_long = Duration::from_secs(1) + FORGET_AFTER * 2;
        harness.turn_at(sleeps_long);
        harness.assert_waits_for_sleeper(1);

        let gone = Err(Error::Disconnected);
        state.lock().unwrap().events.push_back(gone);
        harness.turn_at(sleeps_long);
        assert!(harness.worker.slots[0].device.is_none());
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2, "looked for");
        harness.turn_at(sleeps_long + FORGET_AFTER);

        assert_eq!(harness.last_views(), []);
        assert!(harness.worker.slots.is_empty());
    }

    #[test]
    fn keyboard_on_its_cable_that_times_out_keeps_its_handle_and_is_asked_again() {
        let dir = TempDir::new("sleeper-cable");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wired);
        state.lock().unwrap().is_silent = true;

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["apply", "apply"]);
        harness.assert_waits_for_sleeper(1);
        assert_eq!(harness.battery_reads(&state, 21..=150), [80, 140]);
        // The next change is not even sent.
        harness.apply_to_sleeper(brightness(60));
        harness.turn_at_second(151);
        assert_eq!(take_requests(&state), [""; 0]);
        harness.assert_waits_for_sleeper(1);
    }

    impl Harness {
        /// Runs a turn at each of `seconds` and returns those at which the battery
        /// of the keyboard was read on the timer; it is asked nothing else.
        fn battery_reads(
            &mut self,
            state: &Mutex<SleeperState>,
            seconds: impl IntoIterator<Item = u64>,
        ) -> Vec<u64> {
            let mut reads = Vec::new();
            for at in seconds {
                self.turn_at_second(at);
                let requests = take_requests(state);
                assert!(requests.iter().all(|name| *name == "try"), "{requests:?}");
                assert!(requests.len() <= 1, "{requests:?}");
                reads.extend(requests.iter().map(|_| at));
            }
            reads
        }
    }

    #[test]
    fn battery_that_is_not_reported_is_read_every_minute() {
        for connection in [Connection::Wireless, Connection::Wired] {
            let dir = TempDir::new("read-minute");
            let (mut harness, state) = sleeper_harness(&dir, connection);
            state.lock().unwrap().percent = 70;
            let checks = harness.g_hub_checks();

            assert_eq!(harness.battery_reads(&state, 1..60), [0_u64; 0]);
            let last_wait = wait_timeouts(&harness).last().copied().flatten();
            assert_eq!(last_wait, Some(Duration::from_secs(1)));
            assert_eq!(harness.battery_reads(&state, 60..=180), [60, 120, 180]);

            let view = harness.sleeper_view();
            assert_eq!(view.battery, Some(Battery::new(70, false).unwrap()));
            // Nobody makes a program for it, so none is looked for.
            assert_eq!(harness.g_hub_checks(), checks);
            assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        }
    }

    #[test]
    fn battery_is_read_more_often_while_the_page_of_the_keyboard_is_shown() {
        let dir = TempDir::new("read-page");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);

        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at_second(10);
        assert_eq!(take_requests(&state), ["read", "battery"]);
        assert_eq!(harness.battery_reads(&state, 11..=50), [30, 50]);
        harness.show(Shown::Window);

        assert_eq!(harness.battery_reads(&state, 51..=130), [70, 130]);
    }

    /// Times of a keyboard that is asked more often than the others.
    const OFTEN: mygearpanel_core::AskSchedule = mygearpanel_core::AskSchedule {
        hidden: Duration::from_mins(1),
        window: Duration::from_secs(20),
        page: Duration::from_secs(5),
    };

    #[test]
    fn keyboard_that_is_asked_often_sleeps_after_three_misses_and_is_asked_less_then() {
        // On the cable it is asked on, but a try can hold up the others for seconds.
        for (connection, misses, silent) in [
            (Connection::Wireless, [15, 17, 19], &[][..]),
            (Connection::Wired, [15, 20, 25], &[45_u64, 65]),
        ] {
            let dir = TempDir::new("read-often");
            let (mut harness, state) = harness_with(&dir, |state| {
                state.lock().unwrap().schedule = Some(OFTEN);
                FakeSleeper::boxed(connection, state)
            });
            harness.show(Shown::Device(SLEEPER_KEY));
            harness.turn_at_second(5);
            take_requests(&state);
            assert_eq!(harness.battery_reads(&state, 6..=14), [10]);

            state.lock().unwrap().is_silent = true;
            assert_eq!(harness.battery_reads(&state, 15..misses[2]), misses[..2]);
            assert_eq!(harness.sleeper_view().connection, Some(connection));
            assert_eq!(harness.battery_reads(&state, [misses[2]]), [misses[2]]);

            assert_eq!(harness.sleeper_view().connection, None);
            assert_eq!(harness.battery_reads(&state, misses[2] + 1..=70), silent);

            if connection == Connection::Wired {
                state.lock().unwrap().is_silent = false;
                harness.turn_at_second(85);
                assert_eq!(harness.sleeper_view().connection, Some(connection));
                take_requests(&state);
                assert_eq!(harness.battery_reads(&state, 86..=96), [90, 95]);
            }
        }
    }

    #[test]
    fn another_read_of_the_battery_starts_the_time_anew() {
        let dir = TempDir::new("read-anew");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);

        harness.show(Shown::Window);
        harness.turn_at_second(30);
        assert_eq!(take_requests(&state), ["read", "battery"]);
        assert_eq!(harness.battery_reads(&state, 31..=90), [90]);
        report(&state, DeviceEvent::Connected);
        harness.turn_at_second(100);
        assert_eq!(take_requests(&state), ["read", "battery"]);

        assert_eq!(harness.battery_reads(&state, 101..=160), [160]);
    }

    #[test]
    fn missed_answer_that_is_followed_by_a_good_one_changes_nothing() {
        let dir = TempDir::new("read-missed");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        harness.take_messages();

        state.lock().unwrap().is_silent = true;
        assert_eq!(harness.battery_reads(&state, 1..=62), [60, 62]);
        state.lock().unwrap().is_silent = false;
        assert_eq!(harness.battery_reads(&state, 63..=130), [64, 124]);
        // The misses before do not count any more.
        state.lock().unwrap().is_silent = true;
        assert_eq!(harness.battery_reads(&state, 131..=187), [184, 186]);

        assert_eq!(device_lists(&harness.take_messages()), 0);
        let slot = &harness.worker.slots[0];
        assert!(slot.connected && slot.device.is_some());
    }

    #[test]
    fn keyboard_that_misses_three_reads_sleeps_until_it_reports_waking() {
        let dir = TempDir::new("read-asleep");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        state.lock().unwrap().is_silent = true;

        assert_eq!(harness.battery_reads(&state, 1..=70), [60, 62, 64]);

        harness.assert_waits_for_sleeper(1);
        assert_eq!(harness.battery_reads(&state, 71..=600), [0_u64; 0]);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None), "no timer");
        harness.assert_waits_for_sleeper(1);
        state.lock().unwrap().is_silent = false;
        report(&state, DeviceEvent::Connected);
        harness.turn_at_second(1000);
        assert_eq!(take_requests(&state), ["read", "battery"]);
        assert_eq!(harness.battery_reads(&state, 1001..=1060), [1060]);
    }

    #[test]
    fn keyboard_that_falls_asleep_during_a_question_for_its_level_is_not_asked_again() {
        let dir = TempDir::new("read-told");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        {
            let mut state = state.lock().unwrap();
            state.is_silent = true;
            state.during_request = vec![DeviceEvent::Disconnected];
        }

        assert_eq!(harness.battery_reads(&state, 1..=600), [60]);

        harness.assert_waits_for_sleeper(1);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None), "no timer");
    }

    impl Harness {
        /// Tells the worker that the taskbar shows the keyboard, or no device.
        fn show_sleeper_on_taskbar(&self, is_shown: bool) {
            let devices = is_shown.then_some(SLEEPER_KEY).into_iter().collect();
            self.commands.send(Command::SetOnTaskbar(devices)).unwrap();
        }

        /// Runs one turn at each of `seconds` and returns those in which the
        /// keyboard was asked whether it is awake.
        fn awake_questions(
            &mut self,
            state: &Mutex<SleeperState>,
            seconds: impl IntoIterator<Item = u64>,
        ) -> Vec<u64> {
            let mut asked = Vec::new();
            for at in seconds {
                self.turn_at_second(at);
                let count = mem::take(&mut state.lock().unwrap().awake_questions);
                assert!(count <= 1, "{count} questions at once");
                asked.extend((count == 1).then_some(at));
            }
            asked
        }
    }

    /// The times of the ALU104 Onionite.
    const REAL_TIMES: mygearpanel_core::AskSchedule = mygearpanel_core::AskSchedule {
        hidden: Duration::from_mins(1),
        window: Duration::from_secs(20),
        page: Duration::from_secs(5),
    };

    /// Starts a worker with the keyboard on its receiver, which reported that it
    /// fell asleep at 1 second, while the taskbar shows it.
    fn asleep_on_taskbar(dir: &TempDir) -> (Harness, Arc<Mutex<SleeperState>>) {
        let (mut harness, state) = sleeper_harness(dir, Connection::Wireless);
        harness.show_sleeper_on_taskbar(true);
        fall_asleep(&mut harness, &state);
        (harness, state)
    }

    #[test]
    fn keyboard_on_the_taskbar_is_asked_as_with_an_open_window() {
        for (connection, reads) in [
            (Connection::Wireless, [21, 41, 61].as_slice()),
            (Connection::Wired, &[60]),
            (Connection::Bluetooth, &[60]),
        ] {
            let dir = TempDir::new("taskbar-reads");
            let (mut harness, state) = harness_with(&dir, |state| {
                state.lock().unwrap().schedule = Some(REAL_TIMES);
                FakeSleeper::boxed(connection, state)
            });
            harness.show_sleeper_on_taskbar(true);

            assert_eq!(harness.battery_reads(&state, 1..=61), reads);
        }
    }

    #[test]
    fn keyboard_that_leaves_the_taskbar_is_asked_every_minute_again() {
        let dir = TempDir::new("taskbar-minute");
        let (mut harness, state) = harness_with(&dir, |state| {
            state.lock().unwrap().schedule = Some(REAL_TIMES);
            FakeSleeper::boxed(Connection::Wireless, state)
        });
        harness.show_sleeper_on_taskbar(true);
        assert_eq!(harness.battery_reads(&state, 1..=41), [21, 41]);

        harness.show_sleeper_on_taskbar(false);

        // The question that was planned already comes in its time.
        assert_eq!(harness.battery_reads(&state, 42..=121), [61, 121]);
    }

    #[test]
    fn sleeping_keyboard_that_leaves_the_taskbar_is_not_asked() {
        let dir = TempDir::new("taskbar-left");
        let (mut harness, state) = asleep_on_taskbar(&dir);
        assert_eq!(harness.awake_questions(&state, 2..=25), [11, 21]);

        harness.show_sleeper_on_taskbar(false);

        assert_eq!(harness.awake_questions(&state, 26..=200), [0_u64; 0]);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None), "no timer");
    }

    #[test]
    fn sleeping_keyboard_on_bluetooth_is_not_asked() {
        let dir = TempDir::new("taskbar-bluetooth");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Bluetooth);
        harness.show_sleeper_on_taskbar(true);
        fall_asleep(&mut harness, &state);

        assert_eq!(harness.awake_questions(&state, 2..=100), [0_u64; 0]);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None), "no timer");
    }

    #[test]
    fn sleeping_keyboard_whose_receiver_was_pulled_out_is_asked_once() {
        let dir = TempDir::new("taskbar-unplugged");
        let (mut harness, state) = asleep_on_taskbar(&dir);
        state.lock().unwrap().is_unplugged = true;

        assert_eq!(harness.awake_questions(&state, 2..=100), [11]);
        assert!(harness.worker.slots[0].device.is_none());
    }

    #[test]
    fn keyboard_that_woke_without_a_report_is_found_by_a_question() {
        let dir = TempDir::new("taskbar-woke");
        let (mut harness, state) = asleep_on_taskbar(&dir);
        assert_eq!(harness.awake_questions(&state, 2..=30), [11, 21]);
        assert_eq!(take_requests(&state), [""; 0], "nothing waits for it");
        assert_eq!(harness.sleeper_view().connection, None);

        state.lock().unwrap().is_silent = false;
        assert_eq!(harness.awake_questions(&state, 31..=100), [31]);

        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wireless));
    }

    #[test]
    fn sleeping_keyboard_is_asked_only_while_somebody_uses_the_computer() {
        let dir = TempDir::new("taskbar-idle");
        let (mut harness, state) = asleep_on_taskbar(&dir);
        harness.worker.environment.idle = Some(Duration::from_mins(5));
        assert_eq!(harness.awake_questions(&state, 2..=60), [0_u64; 0]);

        harness.worker.environment.idle = Some(Duration::from_secs(3));

        assert_eq!(harness.awake_questions(&state, 61..=71), [61, 71]);
    }

    #[test]
    fn sleeping_keyboard_is_not_asked_on_a_locked_desktop() {
        let dir = TempDir::new("taskbar-locked");
        let (mut harness, state) = asleep_on_taskbar(&dir);
        harness.session(SessionState::Locked);

        assert_eq!(harness.awake_questions(&state, 2..=100), [0_u64; 0]);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None), "no timer");
    }

    #[test]
    fn late_answer_clears_the_misses_and_connects_a_silent_keyboard() {
        for (connection, pause) in [(Connection::Wireless, 2), (Connection::Wired, 5)] {
            let missed = [0, 1, 2, 3, 4].map(|misses| 60 + misses * pause);
            let dir = TempDir::new("read-heard");
            let (mut harness, state) = sleeper_harness(&dir, connection);
            state.lock().unwrap().is_silent = true;
            assert_eq!(harness.battery_reads(&state, 1..=missed[1]), missed[..2]);

            report(&state, DeviceEvent::Heard);
            let next = missed[1] + 1..=missed[3];
            assert_eq!(harness.battery_reads(&state, next), missed[2..4]);
            assert_eq!(harness.sleeper_view().connection, Some(connection));
            let last = missed[3] + 1..=81;
            assert_eq!(harness.battery_reads(&state, last), missed[4..]);
            assert_eq!(harness.sleeper_view().connection, None);

            state.lock().unwrap().is_silent = false;
            report(&state, DeviceEvent::Heard);
            report(&state, DeviceEvent::Heard);
            harness.turn_at_second(82);
            assert_eq!(take_requests(&state), ["read", "battery"]);
            assert_eq!(harness.sleeper_view().connection, Some(connection));
            assert_eq!(harness.battery_reads(&state, 83..=142), [142]);
            assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
        }
    }

    #[test]
    fn silent_keyboard_on_its_cable_is_asked_by_the_schedule_until_it_answers() {
        let dir = TempDir::new("read-cable");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wired);
        state.lock().unwrap().is_silent = true;

        assert_eq!(
            harness.battery_reads(&state, 1..=190),
            [60, 65, 70, 130, 190]
        );
        harness.assert_waits_for_sleeper(1);
        harness.show(Shown::Window);
        assert_eq!(harness.battery_reads(&state, 200..=260), [200, 260]);
        harness.show(Shown::Device(SLEEPER_KEY));
        assert_eq!(harness.battery_reads(&state, 261..=301), [261, 281, 301]);
        harness.assert_waits_for_sleeper(1);
        {
            let mut state = state.lock().unwrap();
            (state.is_silent, state.brightness, state.percent) = (false, 40, 60);
        }
        harness.turn_at_second(321);

        assert_eq!(take_requests(&state), ["try", "read"]);
        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wired));
        assert_eq!(view.settings, [brightness(40)]);
        assert_eq!(view.battery, Some(Battery::new(60, false).unwrap()));
        assert_eq!(harness.battery_reads(&state, 322..=341), [341]);
        assert_eq!(harness.scans.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn silent_keyboard_on_its_cable_is_asked_once_after_unlocking() {
        let dir = TempDir::new("read-cable-locked");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wired);
        state.lock().unwrap().is_silent = true;
        harness.battery_reads(&state, 1..=70);

        harness.session(SessionState::Locked);
        assert_eq!(harness.battery_reads(&state, 71..=600), [0_u64; 0]);
        harness.session(SessionState::Active);

        assert_eq!(harness.battery_reads(&state, 601..=661), [601, 661]);
        harness.assert_waits_for_sleeper(1);
    }

    #[test]
    fn keyboard_on_its_cable_that_falls_silent_when_it_is_found_is_asked_once() {
        let dir = TempDir::new("read-cable-found");
        let state = Arc::new(Mutex::new(SleeperState {
            is_silent: true,
            ..SleeperState::default()
        }));
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wired, &state)]);
        harness.worker.start(harness.start);

        harness.turn_at_second(0);

        assert_eq!(take_requests(&state), ["battery"]);
        harness.assert_waits_for_sleeper(1);
        assert_eq!(harness.battery_reads(&state, 1..=60), [60]);
    }

    #[test]
    fn silent_keyboard_whose_cable_is_pulled_out_is_looked_for() {
        let dir = TempDir::new("read-cable-pulled");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wired);
        state.lock().unwrap().is_silent = true;
        harness.battery_reads(&state, 1..=70);

        let gone = Err(Error::Disconnected);
        state.lock().unwrap().events.push_back(gone);
        harness.turn_at_second(71);

        assert!(harness.worker.slots[0].device.is_none());
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn keyboard_that_wakes_on_the_lock_screen_has_no_timer_until_the_unlock() {
        let dir = TempDir::new("read-lock-screen");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        fall_asleep(&mut harness, &state);
        harness.session(SessionState::Locked);
        state.lock().unwrap().is_silent = false;

        report(&state, DeviceEvent::Connected);
        harness.turn_at_second(20);
        assert_eq!(take_requests(&state), ["read", "battery"]);

        // Not even the turn after it.
        assert_eq!(harness.battery_reads(&state, [21]), [0_u64; 0]);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None), "no timer");
        harness.session(SessionState::Active);
        harness.turn_at_second(601);
        assert_eq!(take_requests(&state), ["read", "battery"]);
        assert_eq!(harness.battery_reads(&state, 602..=661), [661]);
    }

    #[test]
    fn battery_is_not_read_while_locked_or_asleep() {
        for paused in [SessionState::Locked, SessionState::Asleep] {
            let dir = TempDir::new("read-locked");
            let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);

            harness.session(paused);
            assert_eq!(harness.battery_reads(&state, 1..=600), [0_u64; 0]);
            assert_eq!(wait_timeouts(&harness).last(), Some(&None), "no timer");
            harness.session(SessionState::Active);
            harness.turn_at_second(601);
            assert_eq!(take_requests(&state), ["read", "battery"]);

            assert_eq!(harness.battery_reads(&state, 602..=661), [661]);
        }
    }

    #[test]
    fn battery_is_not_read_while_the_program_of_the_vendor_runs() {
        let dir = TempDir::new("read-vendor");
        let (mut harness, state) = harness_with(&dir, |state| {
            let mut keyboard = FakeSleeper::boxed(Connection::Wireless, state);
            keyboard.info.vendor_id = VendorApp::TurtleBeachSwarm.vendor_id();
            keyboard
        });

        // Nothing tells of the start; it is looked for before the read.
        harness.swarm.store(true, Ordering::SeqCst);
        assert_eq!(harness.battery_reads(&state, 1..=600), [0_u64; 0]);
        assert_eq!(wait_timeouts(&harness).last(), Some(&None), "no timer");
        harness.swarm.store(false, Ordering::SeqCst);
        harness.signalled.lock().unwrap().push(SWARM_HANDLE);

        let reads = harness.battery_reads(&state, 601..=662);
        assert_eq!(reads.len(), 2, "{reads:?}");
    }

    #[test]
    fn battery_is_read_when_another_device_is_asked_anyway() {
        let dir = TempDir::new("read-together");
        let (mut harness, headset, state) = headset_and_sleeper_harness(&dir, 10);

        let reads = harness.battery_reads(&state, 11..=420);

        // The headset is asked every five minutes.
        assert_eq!(reads, [70, 130, 190, 250, 300, 360, 420]);
        assert_eq!(take_calls(&headset), ["battery"]);
    }

    /// Starts a worker with the headset, and with the keyboard from `arrives` on.
    fn headset_and_sleeper_harness(
        dir: &TempDir,
        arrives: u64,
    ) -> (Harness, Arc<Mutex<HeadsetState>>, Arc<Mutex<SleeperState>>) {
        let (mut harness, headset) = headset_harness(dir);
        let state = Arc::new(Mutex::new(SleeperState::default()));
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);
        harness.device_arrives_at(Duration::from_secs(arrives));
        take_requests(&state);
        take_calls(&headset);
        (harness, headset, state)
    }

    #[test]
    fn question_comes_early_by_at_most_a_quarter_of_its_time() {
        let dir = TempDir::new("early-quarter");
        let (mut harness, headset) = headset_harness(&dir);
        let state = Arc::new(Mutex::new(SleeperState {
            schedule: Some(OFTEN),
            ..SleeperState::default()
        }));
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);
        harness.device_arrives_at(Duration::from_secs(1));
        harness.show(Shown::Device(HEADSET_KEY));
        harness.turn_at_second(2);
        take_requests(&state);
        take_calls(&headset);

        // The headset is asked every three seconds.
        let reads = harness.battery_reads(&state, 3..=70);

        assert_eq!(reads, [17, 32, 47, 62]);
    }

    #[test]
    fn question_that_comes_early_looks_for_the_program_of_its_vendor_first() {
        let dir = TempDir::new("early-vendor");
        let (mut harness, headset, state) = headset_and_sleeper_harness(&dir, 235);
        harness.swarm.store(true, Ordering::SeqCst);

        // The headset would be asked at 300 s.
        assert_eq!(harness.battery_reads(&state, [295]), [295]);

        assert_eq!(take_calls(&headset), Vec::<String>::new());
    }

    #[test]
    fn keyboard_whose_page_is_shown_is_never_asked_early() {
        let dir = TempDir::new("early-page");
        let (mut harness, headset, state) = headset_and_sleeper_harness(&dir, 10);
        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at_second(20);
        report(&state, DeviceEvent::Connected);
        harness.turn_at_second(25);
        take_requests(&state);
        take_calls(&headset);

        // The headset is asked at 80 s.
        assert_eq!(harness.battery_reads(&state, 26..=85), [45, 65, 85]);
        assert_eq!(take_calls(&headset), ["battery"]);
    }

    /// Lets the keyboard, whose level is 80 % at the start, lose a point when it
    /// wakes at `at`, and returns what is written down of it.
    fn readings_after_waking(
        harness: &mut Harness,
        state: &Mutex<SleeperState>,
        at: u64,
    ) -> Vec<String> {
        {
            let mut state = state.lock().unwrap();
            (state.is_silent, state.percent) = (false, 79);
        }
        report(state, DeviceEvent::Connected);
        harness.turn_at_second(at);
        harness.readings(SLEEPER_KEY)
    }

    #[test]
    fn battery_use_leaves_out_what_was_not_confirmed_before_the_keyboard_woke() {
        let dir = TempDir::new("use-woke");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        harness.battery_reads(&state, 1..=130);

        // It slept from some moment after the read at 120 s and told nothing.
        let readings = readings_after_waking(&mut harness, &state, 170);

        assert_eq!(readings, ["0 80 battery - - 92", "170 79 battery 120 - 92"]);
    }

    #[test]
    fn battery_use_leaves_out_what_was_not_confirmed_before_a_timeout() {
        let dir = TempDir::new("use-timeout");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        harness.battery_reads(&state, 1..=60);
        state.lock().unwrap().is_silent = true;
        harness.battery_reads(&state, 61..=200);
        assert_eq!(harness.sleeper_view().connection, None);

        let readings = readings_after_waking(&mut harness, &state, 5000);

        assert_eq!(readings[1], "5000 79 battery 60 - 92");
    }

    #[test]
    fn battery_use_is_not_known_when_nothing_was_heard_for_long() {
        let dir = TempDir::new("use-unknown");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        harness.battery_reads(&state, 1..=60);

        let readings = readings_after_waking(&mut harness, &state, 1000);

        assert_eq!(readings[1], "1000 79 battery - - 92");
    }

    #[test]
    fn battery_use_counts_until_the_keyboard_reports_that_it_sleeps() {
        let dir = TempDir::new("use-reported");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        harness.battery_reads(&state, 1..=60);
        report(&state, DeviceEvent::Disconnected);
        harness.turn_at_second(100);

        let readings = readings_after_waking(&mut harness, &state, 5000);

        assert_eq!(readings[1], "5000 79 battery 100 - 92");
    }

    #[test]
    fn battery_use_of_a_keyboard_ends_when_nobody_may_ask_it() {
        let dir = TempDir::new("use-locked");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        harness.battery_reads(&state, 1..=60);
        harness.session(SessionState::Locked);
        harness.battery_reads(&state, 90..=1000);
        harness.session(SessionState::Active);

        let readings = readings_after_waking(&mut harness, &state, 5000);

        assert_eq!(
            readings,
            [
                "0 80 battery - - 92",
                "90 80 battery 60 - 92",
                "5000 79 battery - - 92"
            ]
        );
    }

    /// Device key of [`CurveHeadset`].
    const CURVE_KEY: DeviceKey = DeviceKey::new(0x1038, 0x22A1);

    /// What a [`CurveHeadset`] has and was sent, shared with the test.
    struct CurveState {
        preset: GamePreset,
        /// The curve that is in use while the preset is "Custom".
        curve: String,
        /// Every change it took, oldest first.
        taken: Vec<String>,
        /// How many questions for its curve it does not answer.
        unanswered: u32,
        /// Whether it goes off while a curve is written, and keeps "part" of it.
        breaks_off: bool,
        /// The settings file, and what it held at every change.
        file: PathBuf,
        file_at_change: Vec<String>,
    }

    impl CurveState {
        fn note_file(&mut self) {
            let text = fs::read_to_string(&self.file).unwrap_or_default();
            self.file_at_change.push(text);
        }
    }

    /// A headset that keeps its settings and forgets its curve when a preset is
    /// chosen.
    struct CurveHeadset {
        info: DeviceInfo,
        supported: [SettingKind; 2],
        state: Arc<Mutex<CurveState>>,
    }

    impl CurveHeadset {
        fn boxed(state: &Arc<Mutex<CurveState>>) -> Box<dyn Device + Send> {
            Box::new(Self {
                info: DeviceInfo {
                    vendor_id: 0x1038,
                    product_id: 0x22A1,
                    name: "Arctis Nova 7 Wireless".to_owned(),
                    kind: DeviceKind::Headset,
                },
                supported: [
                    Equalizer::Game.preset_kind(),
                    first_band(Equalizer::Game).kind(),
                ],
                state: Arc::clone(state),
            })
        }
    }

    impl Device for CurveHeadset {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &self.supported
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            match setting {
                Setting::Headset(HeadsetSetting::GamePreset(preset)) => {
                    state.taken.push(format!("{preset:?}"));
                    state.preset = preset;
                }
                // The preset becomes a curve that is not the user's own.
                Setting::Headset(HeadsetSetting::EqualizerBand { gain, .. }) => {
                    let name = |text: &str| match gain.get() {
                        0 => text.to_owned(),
                        gain => format!("{text} {gain}"),
                    };
                    state.taken.push(name("band"));
                    state.preset = GamePreset::Custom;
                    state.curve = name("changed");
                }
                _ => return Err(Error::UnsupportedSetting(setting.kind())),
            }
            state.note_file();
            Ok(())
        }

        fn connection(&self) -> Connection {
            Connection::Wireless
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            let presets = vec![GamePreset::Flat, GamePreset::Bass];
            Ok(Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: false,
                oled: None,
                lighting: None,
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: vec![mygearpanel_core::EqualizerSpec {
                    equalizer: Equalizer::Game,
                    frequencies: [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000],
                    max_gain: 120,
                    presets: mygearpanel_core::EqualizerPresets::Game(presets),
                }],
            })
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            let preset = game_preset(self.state.lock().unwrap().preset);
            Ok((kind == preset.kind()).then_some(preset))
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            Ok(None)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }

        fn keeps_settings(&self) -> bool {
            true
        }

        fn custom_curve(
            &mut self,
            _equalizer: Equalizer,
        ) -> mygearpanel_core::Result<Option<String>> {
            let mut state = self.state.lock().unwrap();
            if state.unanswered > 0 {
                state.unanswered -= 1;
                return Err(Error::Timeout);
            }
            Ok((state.preset == GamePreset::Custom).then(|| state.curve.clone()))
        }

        fn set_custom_curve(
            &mut self,
            equalizer: Equalizer,
            curve: &str,
        ) -> mygearpanel_core::Result<()> {
            if curve == "damaged" {
                return Err(Error::InvalidValue {
                    setting: equalizer.preset_kind(),
                    reason: "the saved curve is damaged".to_owned(),
                });
            }
            let mut state = self.state.lock().unwrap();
            state.taken.push(format!("curve {curve}"));
            state.preset = GamePreset::Custom;
            state.note_file();
            if state.breaks_off {
                "part".clone_into(&mut state.curve);
                return Err(Error::Timeout);
            }
            curve.clone_into(&mut state.curve);
            Ok(())
        }
    }

    fn game_preset(preset: GamePreset) -> Setting {
        Setting::Headset(HeadsetSetting::GamePreset(preset))
    }

    fn first_band(equalizer: Equalizer) -> Setting {
        first_band_at(equalizer, 0)
    }

    fn first_band_at(equalizer: Equalizer, tenths: i8) -> Setting {
        Setting::Headset(HeadsetSetting::EqualizerBand {
            equalizer,
            band: mygearpanel_core::Band::all().next().unwrap(),
            gain: mygearpanel_core::Gain::new(tenths).unwrap(),
            frequency_hz: None,
        })
    }

    /// Starts a worker with a [`CurveHeadset`] that uses the curve "own" and with
    /// `saved` in the settings.
    fn curve_harness(
        dir: &TempDir,
        preset: GamePreset,
        saved: Option<&str>,
    ) -> (Harness, Arc<Mutex<CurveState>>) {
        let state = Arc::new(Mutex::new(CurveState {
            preset,
            curve: "own".to_owned(),
            taken: Vec::new(),
            unanswered: 0,
            breaks_off: false,
            file: dir.file(),
            file_at_change: Vec::new(),
        }));
        let mut store = SettingsStore::default();
        if let Some(curve) = saved {
            store.set_custom_curve(CURVE_KEY, Equalizer::Game, curve.to_owned());
        }
        let mut harness = Harness::new(&dir.file(), store);
        harness.will_find(vec![CurveHeadset::boxed(&state)]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);
        (harness, state)
    }

    impl Harness {
        fn choose_preset(&mut self, preset: GamePreset, at: u64) {
            let command = Command::Apply(CURVE_KEY, game_preset(preset));
            self.commands.send(command).unwrap();
            self.turn_at(Duration::from_secs(at));
        }

        fn save_curve(&mut self, at: u64) {
            let command = Command::SaveCurve(CURVE_KEY, Equalizer::Game);
            self.commands.send(command).unwrap();
            self.turn_at(Duration::from_secs(at));
        }

        fn move_band(&mut self, at: u64) {
            let command = Command::Apply(CURVE_KEY, first_band(Equalizer::Game));
            self.commands.send(command).unwrap();
            self.turn_at(Duration::from_secs(at));
        }
    }

    #[test]
    fn preset_saves_the_own_curve_and_custom_brings_it_back() {
        let dir = TempDir::new("curve-back");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Custom, None);
        assert_eq!(harness.last_view_for(CURVE_KEY).unwrap().custom_curves, []);

        harness.choose_preset(GamePreset::Bass, 1);
        let view = harness.last_view_for(CURVE_KEY).unwrap();
        assert_eq!(view.custom_curves, [Equalizer::Game]);
        assert_eq!(view.settings, [game_preset(GamePreset::Bass)]);
        // From one preset to the next, the saved curve stays.
        harness.choose_preset(GamePreset::Flat, 2);
        harness.choose_preset(GamePreset::Custom, 3);

        assert_eq!(state.lock().unwrap().taken, ["Bass", "Flat", "curve own"]);
        let view = harness.last_view_for(CURVE_KEY).unwrap();
        assert_eq!(view.settings, [game_preset(GamePreset::Custom)]);
        assert_eq!(failure_reasons(&harness), []);
        harness.worker.finish();
        assert_eq!(
            fs::read_to_string(&harness.path).unwrap(),
            "1038:22a1.custom_curve.game = own\n"
        );
    }

    #[test]
    fn saved_curve_is_not_sent_on_connect() {
        let dir = TempDir::new("curve-connect");

        let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("saved"));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(state.lock().unwrap().taken, [""; 0]);
        let view = harness.last_view_for(CURVE_KEY).unwrap();
        assert_eq!(view.custom_curves, [Equalizer::Game]);
    }

    #[test]
    fn custom_chosen_right_after_a_preset_keeps_the_curve_in_use() {
        let dir = TempDir::new("curve-quick");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Custom, Some("older"));

        // The second one replaces the first one before it is sent.
        let command = Command::Apply(CURVE_KEY, game_preset(GamePreset::Bass));
        harness.commands.send(command).unwrap();
        harness.choose_preset(GamePreset::Custom, 1);

        assert_eq!(state.lock().unwrap().taken, ["curve own"]);
    }

    #[test]
    fn preset_is_not_sent_when_the_curve_cannot_be_read() {
        // One lost answer is asked for again.
        for (unanswered, taken) in [(1, vec!["Bass"]), (2, vec![])] {
            let dir = TempDir::new("curve-silent");
            let (mut harness, state) = curve_harness(&dir, GamePreset::Custom, None);
            state.lock().unwrap().unanswered = unanswered;

            harness.choose_preset(GamePreset::Bass, 1);

            assert_eq!(state.lock().unwrap().taken, taken);
            assert_eq!(
                failure_reasons(&harness).len(),
                usize::from(taken.is_empty())
            );
        }
    }

    const SAVED_CURVE: &str = "1038:22a1.custom_curve.game = own\n";
    const UNFINISHED: &str = "1038:22a1.custom_curve.game.unfinished = yes\n";

    #[test]
    fn curve_is_in_the_file_before_the_headset_forgets_it() {
        let dir = TempDir::new("curve-first");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Custom, None);

        harness.choose_preset(GamePreset::Bass, 1);
        harness.choose_preset(GamePreset::Custom, 2);
        harness.turn_at(Duration::from_secs(20));

        let unfinished = format!("{SAVED_CURVE}{UNFINISHED}");
        assert_eq!(
            state.lock().unwrap().file_at_change,
            [SAVED_CURVE, &unfinished]
        );
        assert_eq!(fs::read_to_string(&harness.path).unwrap(), SAVED_CURVE);
    }

    #[test]
    fn part_of_a_curve_never_replaces_the_whole_one() {
        // Also after a restart of the app.
        for restarts in [false, true] {
            let dir = TempDir::new("curve-part");
            let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
            state.lock().unwrap().breaks_off = true;
            harness.choose_preset(GamePreset::Custom, 1);
            assert_eq!(failure_reasons(&harness).len(), 1);
            let text = fs::read_to_string(&harness.path).unwrap();
            assert_eq!(text, format!("{SAVED_CURVE}{UNFINISHED}"));
            state.lock().unwrap().breaks_off = false;
            state.lock().unwrap().taken.clear();
            if restarts {
                harness = Harness::new(&dir.file(), SettingsStore::load(&dir.file()).content);
            }
            harness.will_find(vec![CurveHeadset::boxed(&state)]);
            harness.worker.start(harness.start);
            harness.turn_at(Duration::from_secs(2));
            let view = harness.last_view_for(CURVE_KEY).unwrap();
            assert_eq!(view.settings, [game_preset(GamePreset::Custom)]);
            assert_eq!(view.unfinished_curves, [Equalizer::Game]);

            harness.choose_preset(GamePreset::Flat, 3);
            let view = harness.last_view_for(CURVE_KEY).unwrap();
            assert_eq!(view.unfinished_curves, []);
            harness.choose_preset(GamePreset::Custom, 4);

            assert_eq!(state.lock().unwrap().taken, ["Flat", "curve own"]);
        }
    }

    #[test]
    fn change_finishes_the_curve_of_its_own_equalizer_only() {
        let band = |equalizer| HeadsetSetting::EqualizerBand {
            equalizer,
            band: mygearpanel_core::Band::all().next().unwrap(),
            gain: mygearpanel_core::Gain::ZERO,
            frequency_hz: None,
        };
        let mic_preset = HeadsetSetting::MicPreset(mygearpanel_core::MicPreset::Flat);
        for (setting, left) in [
            (mic_preset, Equalizer::Game),
            (band(Equalizer::Mic), Equalizer::Game),
            (band(Equalizer::Game), Equalizer::Mic),
        ] {
            let dir = TempDir::new("curve-equalizers");
            let (mut harness, _state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
            let store = &mut harness.worker.store;
            store.set_custom_curve(CURVE_KEY, Equalizer::Mic, "voice".to_owned());
            for equalizer in Equalizer::ALL {
                store.set_curve_unfinished(CURVE_KEY, equalizer, true);
            }

            harness.worker.finish_curve(0, Setting::Headset(setting));

            let store = &harness.worker.store;
            let mut unfinished = Equalizer::ALL.to_vec();
            unfinished.retain(|&it| store.is_curve_unfinished(CURVE_KEY, it));
            assert_eq!(unfinished, [left], "{setting:?}");
        }
    }

    #[test]
    fn custom_chosen_right_before_the_exit_is_left_out() {
        let dir = TempDir::new("curve-exit-custom");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
        let custom = Change::Setting(game_preset(GamePreset::Custom));
        harness.worker.pending.push((CURVE_KEY, custom));

        harness.worker.finish();

        assert_eq!(state.lock().unwrap().taken, [""; 0]);
    }

    #[test]
    fn custom_without_a_whole_saved_curve_sends_nothing_and_says_so() {
        for saved in [None, Some("damaged")] {
            let dir = TempDir::new("curve-damaged");
            let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, saved);

            harness.choose_preset(GamePreset::Custom, 1);

            assert_eq!(state.lock().unwrap().taken, [""; 0], "{saved:?}");
            assert_eq!(
                failure_reasons(&harness),
                [FailureReason::InvalidValue],
                "{saved:?}"
            );
        }
    }

    #[test]
    fn preset_chosen_right_before_the_exit_saves_the_curve() {
        let dir = TempDir::new("curve-exit");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Custom, None);
        let bass = Change::Setting(game_preset(GamePreset::Bass));
        harness.worker.pending.push((CURVE_KEY, bass));

        harness.worker.finish();

        assert_eq!(state.lock().unwrap().taken, ["Bass"]);
        assert_eq!(
            fs::read_to_string(&harness.path).unwrap(),
            format!("{SAVED_CURVE}1038:22a1.custom_curve.game.in_use = no\n")
        );
    }

    #[test]
    fn preset_changed_right_before_the_exit_never_replaces_the_saved_curve() {
        let dir = TempDir::new("curve-exit-changed");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Custom, Some("own"));
        for setting in [game_preset(GamePreset::Bass), first_band(Equalizer::Game)] {
            let change = Change::Setting(setting);
            harness.worker.pending.push((CURVE_KEY, change));
        }

        curve_restart(&mut harness, &state);
        assert_eq!(state.lock().unwrap().taken, ["Bass", "band"]);
        harness.choose_preset(GamePreset::Flat, 1);

        assert_eq!(curve_in_file(&mut harness).as_deref(), Some("own"));
    }

    #[test]
    fn custom_over_a_changed_preset_needs_an_answer_first() {
        let dir = TempDir::new("curve-changed-silent");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
        harness.move_band(1);
        state.lock().unwrap().unanswered = 2;

        harness.choose_preset(GamePreset::Custom, 2);

        assert_eq!(state.lock().unwrap().taken, ["band"]);
        assert_eq!(failure_reasons(&harness).len(), 1);
        let store = &harness.worker.store;
        assert!(!store.is_curve_unfinished(CURVE_KEY, Equalizer::Game));
        assert!(!store.is_curve_in_use(CURVE_KEY, Equalizer::Game));
    }

    #[test]
    fn changed_preset_never_replaces_the_saved_curve() {
        let dir = TempDir::new("curve-changed");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Custom, Some("own"));
        harness.choose_preset(GamePreset::Bass, 1);

        harness.move_band(2);
        harness.choose_preset(GamePreset::Flat, 3);
        harness.choose_preset(GamePreset::Custom, 4);

        assert_eq!(
            state.lock().unwrap().taken,
            ["Bass", "band", "Flat", "curve own"]
        );
        harness.worker.finish();
        assert_eq!(fs::read_to_string(&harness.path).unwrap(), SAVED_CURVE);
    }

    /// Returns the saved curve once the settings are written.
    fn curve_in_file(harness: &mut Harness) -> Option<String> {
        harness.worker.finish();
        let store = SettingsStore::load(&harness.path).content;
        let curve = store.custom_curve(CURVE_KEY, Equalizer::Game);
        curve.map(ToOwned::to_owned)
    }

    /// Starts the app anew with its file and the same headset.
    fn curve_restart(harness: &mut Harness, state: &Arc<Mutex<CurveState>>) {
        harness.worker.finish();
        *harness = Harness::new(&harness.path, SettingsStore::load(&harness.path).content);
        harness.will_find(vec![CurveHeadset::boxed(state)]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);
    }

    #[test]
    fn changed_preset_is_known_after_a_restart() {
        let dir = TempDir::new("curve-changed-restart");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
        harness.worker.save_now();
        harness.move_band(1);

        curve_restart(&mut harness, &state);
        harness.choose_preset(GamePreset::Flat, 1);
        harness.choose_preset(GamePreset::Custom, 2);

        assert_eq!(state.lock().unwrap().taken, ["band", "Flat", "curve own"]);
        assert_eq!(curve_in_file(&mut harness).as_deref(), Some("own"));
    }

    #[test]
    fn custom_brings_the_saved_curve_back_over_a_changed_preset() {
        let dir = TempDir::new("curve-changed-custom");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Flat, Some("own"));
        harness.choose_preset(GamePreset::Bass, 1);

        harness.move_band(2);
        harness.choose_preset(GamePreset::Custom, 3);

        assert_eq!(state.lock().unwrap().taken, ["Bass", "band", "curve own"]);
        assert_eq!(curve_in_file(&mut harness).as_deref(), Some("own"));
    }

    #[test]
    fn own_curve_follows_a_moved_band() {
        let dir = TempDir::new("curve-follows");
        let (mut harness, _state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
        harness.choose_preset(GamePreset::Custom, 1);

        harness.move_band(2);
        harness.choose_preset(GamePreset::Flat, 3);

        assert_eq!(curve_in_file(&mut harness).as_deref(), Some("changed"));
    }

    #[test]
    fn first_changed_preset_becomes_the_own_curve() {
        let dir = TempDir::new("curve-first-changed");
        let (mut harness, _state) = curve_harness(&dir, GamePreset::Flat, None);
        harness.choose_preset(GamePreset::Bass, 1);

        harness.move_band(2);
        harness.choose_preset(GamePreset::Flat, 3);

        assert_eq!(curve_in_file(&mut harness).as_deref(), Some("changed"));
    }

    #[test]
    fn damaged_or_broken_off_curve_is_not_in_use() {
        for (before, saved, restarts) in [
            (GamePreset::Bass, "damaged", false),
            (GamePreset::Bass, "own", false),
            (GamePreset::Bass, "own", true),
            // The own curve was in use, and a part of it was written over it.
            (GamePreset::Custom, "own", false),
            (GamePreset::Custom, "own", true),
        ] {
            let dir = TempDir::new("curve-not-in-use");
            let (mut harness, state) = curve_harness(&dir, before, Some(saved));
            state.lock().unwrap().breaks_off = true;
            harness.choose_preset(GamePreset::Custom, 1);
            assert_eq!(failure_reasons(&harness).len(), 1);
            state.lock().unwrap().breaks_off = false;
            if restarts {
                curve_restart(&mut harness, &state);
            } else {
                harness.will_find(vec![CurveHeadset::boxed(&state)]);
                harness.worker.start(harness.start);
            }

            harness.move_band(2);
            harness.choose_preset(GamePreset::Flat, 3);

            let taken = state.lock().unwrap().taken.clone();
            assert!(taken.ends_with(&["band".to_owned(), "Flat".to_owned()]));
            let curve = curve_in_file(&mut harness);
            assert_eq!(curve.as_deref(), Some(saved), "{before:?} {restarts}");
        }
    }

    #[test]
    fn file_without_the_line_counts_as_in_use() {
        let dir = TempDir::new("curve-old-file");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Custom, Some("own"));
        state.lock().unwrap().curve = "changed".to_owned();
        harness.worker.save_now();
        assert_eq!(fs::read_to_string(&harness.path).unwrap(), SAVED_CURVE);

        curve_restart(&mut harness, &state);
        harness.choose_preset(GamePreset::Flat, 1);

        assert_eq!(curve_in_file(&mut harness).as_deref(), Some("changed"));
    }

    #[test]
    fn preset_of_one_equalizer_leaves_the_curve_of_the_other_alone() {
        let dir = TempDir::new("curve-mic");
        let (mut harness, _state) = curve_harness(&dir, GamePreset::Custom, Some("own"));
        let voice = "voice".to_owned();
        let worker = &mut harness.worker;
        worker
            .store
            .set_custom_curve(CURVE_KEY, Equalizer::Mic, voice);
        let preset = HeadsetSetting::MicPreset(mygearpanel_core::MicPreset::Flat);
        worker.slots[0].kept.push(Setting::Headset(preset));

        worker.follow_reported_presets();

        assert!(worker.store.is_curve_in_use(CURVE_KEY, Equalizer::Game));
        assert!(!worker.store.is_curve_in_use(CURVE_KEY, Equalizer::Mic));
    }

    #[test]
    fn saved_changed_preset_is_what_custom_brings_back() {
        let dir = TempDir::new("curve-save");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
        let changed = |harness: &Harness| {
            let view = harness.last_view_for(CURVE_KEY).unwrap();
            view.changed_presets
        };
        assert_eq!(changed(&harness), []);
        harness.move_band(1);
        assert_eq!(changed(&harness), [Equalizer::Game]);

        harness.save_curve(2);

        assert_eq!(changed(&harness), []);
        assert_eq!(state.lock().unwrap().taken, ["band"]);
        let text = fs::read_to_string(&harness.path).unwrap();
        assert_eq!(text, "1038:22a1.custom_curve.game = changed\n");
        harness.choose_preset(GamePreset::Flat, 3);
        harness.choose_preset(GamePreset::Custom, 4);
        assert_eq!(
            state.lock().unwrap().taken,
            ["band", "Flat", "curve changed"]
        );
    }

    #[test]
    fn saved_changed_preset_follows_the_next_band() {
        let dir = TempDir::new("curve-save-follows");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
        harness.move_band(1);
        harness.save_curve(2);
        // Another band, which makes another curve.
        state.lock().unwrap().curve = "later".to_owned();

        harness.choose_preset(GamePreset::Flat, 3);

        assert_eq!(curve_in_file(&mut harness).as_deref(), Some("later"));
    }

    /// Moves a band, saves the curve and moves the same band again, before the worker does
    /// anything of it.
    fn band_save_band(harness: &Harness) {
        for command in [
            Command::Apply(CURVE_KEY, first_band_at(Equalizer::Game, 10)),
            Command::SaveCurve(CURVE_KEY, Equalizer::Game),
            Command::Apply(CURVE_KEY, first_band_at(Equalizer::Game, 20)),
        ] {
            harness.commands.send(command).unwrap();
        }
    }

    #[test]
    fn saved_curve_has_the_bands_moved_before_the_click_and_no_later_one() {
        let dir = TempDir::new("curve-save-order");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
        harness.move_band(1);

        band_save_band(&harness);
        harness.turn_at(Duration::from_secs(2));

        let taken = state.lock().unwrap().taken.clone();
        assert_eq!(taken, ["band", "band 10", "band 20"]);
        assert_eq!(curve_in_file(&mut harness).as_deref(), Some("changed 10"));
    }

    #[test]
    fn curve_saved_right_before_the_exit_has_the_bands_moved_before_the_click() {
        let dir = TempDir::new("curve-save-exit");
        let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
        harness.move_band(1);
        band_save_band(&harness);
        for command in harness.receiver.try_iter() {
            harness.worker.queue(command);
        }

        let curve = curve_in_file(&mut harness);

        let taken = state.lock().unwrap().taken.clone();
        assert_eq!(taken, ["band", "band 10", "band 20"]);
        assert_eq!(curve.as_deref(), Some("changed 10"));
    }

    #[test]
    fn curve_that_cannot_be_read_is_not_saved() {
        // One lost answer is asked for again.
        for (unanswered, curve) in [(1, "changed"), (2, "own")] {
            let dir = TempDir::new("curve-save-silent");
            let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
            harness.move_band(1);
            state.lock().unwrap().unanswered = unanswered;

            harness.save_curve(2);

            let failures = failures(&harness.take_messages());
            let kinds: Vec<_> = failures.iter().map(|it| it.setting).collect();
            let kind = Some(Equalizer::Game.preset_kind());
            assert_eq!(kinds, vec![kind; usize::from(curve == "own")]);
            assert_eq!(curve_in_file(&mut harness).as_deref(), Some(curve));
        }
    }

    #[test]
    fn only_a_changed_preset_is_saved_as_the_own_curve() {
        // A part of a curve, and a preset that came back meanwhile.
        for is_unfinished in [true, false] {
            let dir = TempDir::new("curve-save-other");
            let (mut harness, state) = curve_harness(&dir, GamePreset::Bass, Some("own"));
            harness.move_band(1);
            if is_unfinished {
                let store = &mut harness.worker.store;
                store.set_curve_unfinished(CURVE_KEY, Equalizer::Game, true);
            } else {
                state.lock().unwrap().preset = GamePreset::Bass;
            }

            harness.save_curve(2);

            if !is_unfinished {
                let view = harness.last_view_for(CURVE_KEY).unwrap();
                assert_eq!(view.changed_presets, []);
                // The button goes, because the page shows the preset.
                assert_eq!(view.settings, [game_preset(GamePreset::Bass)]);
            }
            assert_eq!(failure_reasons(&harness), []);
            assert_eq!(curve_in_file(&mut harness).as_deref(), Some("own"));
        }
    }

    /// What the keyboard has stored, as a whole backup.
    const STORED: &str = "mygearpanel-keyboard-backup 1 0c45:80cc\nsettings 03\nend\n";

    /// Starts a worker like [`sleeper_harness`] with a keyboard that has a backup
    /// to make, and returns where the backup belongs.
    fn backup_harness(
        dir: &TempDir,
        connection: Connection,
    ) -> (Harness, Arc<Mutex<SleeperState>>, PathBuf) {
        let (mut harness, state) = sleeper_harness(dir, connection);
        state.lock().unwrap().stored = Some(STORED);
        let folder = dir.0.join("backups");
        harness.worker.set_backup_folder(folder.clone());
        let file = folder.join("keyboard-0c45-80cc.bak");
        (harness, state, file)
    }

    /// Returns the reasons of the failures reported since the last call.
    fn failure_reasons(harness: &Harness) -> Vec<FailureReason> {
        let failures = failures(&harness.take_messages());
        failures.iter().map(|failure| failure.reason).collect()
    }

    #[test]
    fn first_change_saves_a_backup_before_it_writes() {
        let dir = TempDir::new("backup-first");
        let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["backup", "apply", "read"]);
        assert_eq!(fs::read_to_string(&file).unwrap(), STORED);
        // No temporary file is left beside it.
        let folder = file.parent().unwrap();
        assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
        assert_eq!(harness.sleeper_view().settings, [brightness(50)]);
        assert_eq!(failure_reasons(&harness), []);
    }

    #[test]
    fn change_to_the_stored_value_saves_a_backup_too() {
        let dir = TempDir::new("backup-same-value");
        let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);

        harness.apply_to_sleeper(brightness(92));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["backup", "apply", "read"]);
        assert!(file.exists());
    }

    #[test]
    fn second_change_makes_no_second_backup() {
        let dir = TempDir::new("backup-second");
        let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);
        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));
        take_requests(&state);
        state.lock().unwrap().stored = Some("changed\n");

        harness.apply_to_sleeper(brightness(60));
        harness.turn_at(Duration::from_secs(21));

        assert_eq!(take_requests(&state), ["apply", "read"]);
        assert_eq!(fs::read_to_string(&file).unwrap(), STORED);
    }

    #[test]
    fn whole_backup_of_an_earlier_run_counts() {
        let dir = TempDir::new("backup-earlier");
        let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);
        let earlier = STORED.replace("03", "07");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, &earlier).unwrap();

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["apply", "read"]);
        assert_eq!(fs::read_to_string(&file).unwrap(), earlier);
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn file_that_is_no_whole_backup_is_left_alone_and_a_new_one_is_saved_beside_it() {
        let cut_at_a_line_end = STORED.strip_suffix("end\n").unwrap();
        for content in ["", "\0\0\0\0", cut_at_a_line_end] {
            let dir = TempDir::new("backup-damaged");
            let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let second = file.with_file_name("keyboard-0c45-80cc-2.bak");
            let third = file.with_file_name("keyboard-0c45-80cc-3.bak");
            fs::write(&file, content).unwrap();
            fs::write(&second, content).unwrap();

            harness.apply_to_sleeper(brightness(50));
            harness.turn_at(Duration::from_secs(20));

            assert_eq!(take_requests(&state), ["backup", "apply", "read"]);
            assert_eq!(fs::read_to_string(&file).unwrap(), content);
            assert_eq!(fs::read_to_string(&second).unwrap(), content);
            assert_eq!(fs::read_to_string(&third).unwrap(), STORED);
        }
    }

    #[test]
    fn whole_second_file_counts_as_the_backup() {
        let dir = TempDir::new("backup-second-file");
        let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let second = file.with_file_name("keyboard-0c45-80cc-2.bak");
        fs::write(&file, "").unwrap();
        fs::write(&second, STORED).unwrap();

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["apply", "read"]);
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 2);
    }

    #[test]
    fn backup_that_cannot_be_read_refuses_the_change() {
        let dir = TempDir::new("backup-unreadable");
        let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);
        // Reading a folder fails, and not because nothing is there.
        fs::create_dir_all(&file).unwrap();

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["backup"]);
        assert_eq!(failure_reasons(&harness), [FailureReason::NoBackup]);
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn change_without_a_backup_is_refused_and_put_back() {
        let dir = TempDir::new("backup-refused");
        let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);
        // A file stands where the folder should be.
        fs::write(file.parent().unwrap(), "").unwrap();
        harness.take_messages();

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["backup"]);
        let refused = DeviceFailure {
            device: SLEEPER_KEY,
            action: FailedAction::Apply,
            setting: Some(SettingKind::Brightness),
            reason: FailureReason::NoBackup,
        };
        assert_eq!(failures(&harness.take_messages()), [refused]);
        let slot = &harness.worker.slots[0];
        assert!(slot.connected && slot.device.is_some());
        assert_eq!(slot.kept, vec![brightness(92)]);
        // The next change tries again.
        fs::remove_file(file.parent().unwrap()).unwrap();
        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(21));

        assert_eq!(take_requests(&state), ["backup", "apply", "read"]);
        assert!(file.exists());
    }

    #[test]
    fn change_without_a_folder_for_backups_is_refused_only_if_there_is_one_to_make() {
        for (stored, requests, reasons) in [
            (
                Some(STORED),
                &["backup"][..],
                &[FailureReason::NoBackup][..],
            ),
            (None, &["apply", "read"], &[]),
        ] {
            let dir = TempDir::new("backup-no-folder");
            let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
            state.lock().unwrap().stored = stored;

            harness.apply_to_sleeper(brightness(50));
            harness.turn_at(Duration::from_secs(20));

            assert_eq!(take_requests(&state), requests);
            assert_eq!(failure_reasons(&harness), reasons);
        }
    }

    #[test]
    fn device_without_a_backup_to_make_gets_no_file() {
        let dir = TempDir::new("backup-none");
        let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);
        state.lock().unwrap().stored = None;

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), ["apply", "read"]);
        assert!(!file.parent().unwrap().exists());
    }

    #[test]
    fn keyboard_silent_during_the_backup_gets_no_change_and_no_file() {
        for connection in [Connection::Wireless, Connection::Wired] {
            let dir = TempDir::new("backup-silent");
            let (mut harness, state, file) = backup_harness(&dir, connection);
            state.lock().unwrap().is_silent = true;

            harness.apply_to_sleeper(brightness(50));
            harness.turn_at(Duration::from_secs(20));

            assert_eq!(take_requests(&state), ["backup"]);
            assert!(!file.exists());
            assert_eq!(harness.sleeper_view().connection, None);
            assert_eq!(failure_reasons(&harness), [FailureReason::TimedOut]);
        }
    }

    #[test]
    fn asleep_keyboard_refuses_a_change_and_sends_nothing_later() {
        let dir = TempDir::new("backup-asleep");
        let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);
        fall_asleep(&mut harness, &state);
        take_requests(&state);

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert_eq!(take_requests(&state), [""; 0]);
        assert_eq!(failure_reasons(&harness), [FailureReason::NotConnected]);

        state.lock().unwrap().is_silent = false;
        report(&state, DeviceEvent::Connected);
        harness.turn_at(Duration::from_secs(21));
        harness.turn_at(Duration::from_secs(40));

        let requests = take_requests(&state);
        assert!(requests.contains(&"read"), "it is awake");
        assert!(!requests.contains(&"backup") && !requests.contains(&"apply"));
        assert!(!file.exists());
        assert_eq!(harness.sleeper_view().settings, [brightness(92)]);
    }

    #[test]
    fn change_at_the_exit_is_left_out_only_without_a_needed_backup() {
        for (stored, in_file, requests) in [
            (Some(STORED), None, &[][..]),
            (Some(STORED), Some(""), &[]),
            (Some(STORED), Some(STORED), &["apply"]),
            (None, None, &["apply"]),
        ] {
            let dir = TempDir::new("backup-exit");
            let (mut harness, state, file) = backup_harness(&dir, Connection::Wireless);
            state.lock().unwrap().stored = stored;
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            if let Some(content) = in_file {
                fs::write(&file, content).unwrap();
            }
            harness.worker.pending = vec![(SLEEPER_KEY, Change::Setting(brightness(50)))];

            harness.worker.finish();

            assert_eq!(take_requests(&state), requests);
            assert_eq!(file.exists(), in_file.is_some());
        }
    }

    #[test]
    fn log_tells_of_a_backup_but_not_what_is_in_it() {
        let dir = TempDir::new("backup-log");
        let (mut harness, _state, file) = backup_harness(&dir, Connection::Wireless);
        let log = dir.0.join("test.log");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();

        harness.apply_to_sleeper(brightness(50));
        harness.turn_at(Duration::from_secs(20));

        assert!(file.exists());
        let text = fs::read_to_string(&log).unwrap();
        assert!(
            text.contains("backup of Wireless keyboard: saved"),
            "{text}"
        );
        assert!(!text.contains("settings 03"), "{text}");
    }

    #[test]
    fn keyboard_moved_to_the_cable_is_one_wired_device() {
        // The receiver tells of the move within a second of the arrival, before or
        // after it, or while a request waits for its answer, or not at all.
        #[derive(Debug, Clone, Copy, PartialEq)]
        enum Told {
            BeforeArrival,
            AfterArrival,
            DuringRequest,
            Never,
        }
        for told in [
            Told::BeforeArrival,
            Told::AfterArrival,
            Told::DuringRequest,
            Told::Never,
        ] {
            let dir = TempDir::new("sleeper-moved");
            let (mut harness, state, _file) = backup_harness(&dir, Connection::Wireless);
            let on_cable = Arc::new(Mutex::new(SleeperState {
                brightness: 40,
                percent: 81,
                ..SleeperState::default()
            }));
            let moved = Duration::from_hours(1);
            if told == Told::BeforeArrival {
                fall_asleep_at(&mut harness, &state, moved);
            }
            state.lock().unwrap().is_silent = true;
            if told == Told::DuringRequest {
                state.lock().unwrap().during_request = vec![DeviceEvent::Disconnected];
                harness.apply_to_sleeper(brightness(50));
                harness.turn_at(moved);
            }

            harness.will_find(vec![FakeSleeper::boxed(Connection::Wired, &on_cable)]);
            harness.device_arrives_at(moved + Duration::from_millis(500));
            let wired = Some(Connection::Wired);
            assert_eq!(harness.sleeper_view().connection, wired, "{told:?}");
            // The old handle is gone, so its report changes nothing.
            if told == Told::AfterArrival {
                report(&state, DeviceEvent::Disconnected);
            }
            for _ in 0..2 {
                harness.turn_at(moved + Duration::from_secs(1));
            }
            assert_eq!(harness.scans.load(Ordering::SeqCst), 2, "{told:?}");

            assert_eq!(harness.worker.slots.len(), 1, "{told:?}");
            assert_eq!(harness.last_views().len(), 1, "{told:?}");
            let view = harness.sleeper_view();
            assert_eq!(view.connection, Some(Connection::Wired), "{told:?}");
            assert_eq!(view.settings, [brightness(40)], "{told:?}");
            assert!(!take_requests(&on_cable).contains(&"apply"), "{told:?}");
        }
    }

    #[test]
    fn keyboard_whose_cable_arrives_twice_stays_on_the_cable() {
        // Measured: the cable device goes away after a second and comes again, and the
        // receiver tells of the move only seconds later.
        let dir = TempDir::new("sleeper-moved-twice");
        let (mut harness, on_receiver) = sleeper_harness(&dir, Connection::Wireless);
        on_receiver.lock().unwrap().is_silent = true;
        let first = Arc::new(Mutex::new(SleeperState::default()));
        let second = Arc::new(Mutex::new(SleeperState::default()));
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wired, &first)]);
        harness.device_arrives_at(Duration::from_secs(20));
        let wired = Some(Connection::Wired);
        assert_eq!(harness.sleeper_view().connection, wired);

        let gone = Err(Error::Disconnected);
        first.lock().unwrap().events.push_back(gone);
        harness.will_find(vec![FakeSleeper::waiting_with(&on_receiver)]);
        for at in [21, 22] {
            harness.turn_at_second(at);
        }
        assert_eq!(harness.sleeper_view().connection, None);
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wired, &second)]);
        harness.device_arrives_at(Duration::from_secs(22));
        assert_eq!(harness.sleeper_view().connection, wired);
        harness.take_messages();
        report(&on_receiver, DeviceEvent::Disconnected);
        for at in 23..60 {
            harness.turn_at_second(at);
        }

        assert_eq!(device_lists(&harness.take_messages()), 0, "nothing changed");
        assert_eq!(harness.worker.slots.len(), 1);
        assert!(harness.worker.slots[0].connected);
    }

    #[test]
    fn keyboard_that_reports_twice_that_it_is_back_on_its_receiver_is_found_once() {
        let dir = TempDir::new("sleeper-back-twice");
        let (mut harness, on_cable) = sleeper_harness(&dir, Connection::Wired);
        let state = Arc::new(Mutex::new(SleeperState::default()));
        let gone = Err(Error::Disconnected);
        on_cable.lock().unwrap().events.push_back(gone);
        harness.will_find(vec![FakeSleeper::waiting_with(&state)]);
        harness.turn_at_second(20);
        harness.turn_at_second(21);
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);

        report(&state, DeviceEvent::Connected);
        report(&state, DeviceEvent::Connected);
        for at in 22..60 {
            harness.turn_at_second(at);
        }

        assert_eq!(harness.last_views().len(), 1);
        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wireless));
        assert_eq!(harness.scans.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn arrival_of_another_device_asks_a_connected_keyboard_nothing() {
        let dir = TempDir::new("sleeper-other-arrival");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        let (mouse, _script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![
            mouse,
            FakeSleeper::boxed(Connection::Wireless, &state),
        ]);
        harness.connects.lock().unwrap().clear();

        harness.device_arrives_at(Duration::from_secs(20));

        assert_eq!(*harness.connects.lock().unwrap(), [KEY_PRODUCT_ID]);
        assert_eq!(take_requests(&state), [""; 0]);
        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wireless));
    }

    #[test]
    fn keyboard_that_misses_its_first_try_on_the_cable_is_found_by_the_retries() {
        let dir = TempDir::new("sleeper-moved-missed");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        harness.worker.environment.timeouts = vec!["probe timed out".to_owned()];
        harness.device_arrives_at(Duration::from_secs(20));
        assert_eq!(harness.scans.load(Ordering::SeqCst), 2);
        harness.worker.environment.timeouts.clear();
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wired, &state)]);

        for at in 21..60 {
            harness.turn_at(Duration::from_secs(at));
        }

        assert_eq!(harness.scans.load(Ordering::SeqCst), 3);
        assert_eq!(harness.last_views().len(), 1);
        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wired));
    }

    #[test]
    fn keyboard_moved_back_to_its_receiver_is_one_wireless_device() {
        let dir = TempDir::new("sleeper-moved-back");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wired);
        // As long as the cable answers, the receiver is not asked.
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);
        harness.device_arrives_at(Duration::from_secs(20));
        assert_eq!(take_requests(&state), [""; 0]);

        let gone = Err(Error::Disconnected);
        state.lock().unwrap().events.push_back(gone);
        harness.will_find(vec![FakeSleeper::boxed(Connection::Wireless, &state)]);
        for at in 21..60 {
            harness.turn_at(Duration::from_secs(at));
        }

        assert_eq!(harness.last_views().len(), 1);
        let view = harness.sleeper_view();
        assert_eq!(view.connection, Some(Connection::Wireless));
        assert_eq!(harness.scans.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn keyboard_that_falls_silent_after_an_arrival_is_looked_for_however_late() {
        for is_told in [false, true] {
            let dir = TempDir::new("sleeper-moved-late");
            let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
            // The cable is not ready when the arrival is looked at.
            harness.device_arrives_at(Duration::from_secs(10));
            state.lock().unwrap().is_silent = true;
            let on_cable = Arc::new(Mutex::new(SleeperState::default()));
            harness.will_find(vec![FakeSleeper::boxed(Connection::Wired, &on_cable)]);

            if is_told {
                harness.turn_at_second(50);
                report(&state, DeviceEvent::Disconnected);
            }
            for at in 51..80 {
                harness.turn_at_second(at);
            }

            assert_eq!(harness.scans.load(Ordering::SeqCst), 3, "{is_told}");
            let view = harness.sleeper_view();
            assert_eq!(view.connection, Some(Connection::Wired), "{is_told}");
        }
    }

    #[test]
    fn keyboard_that_answered_after_an_arrival_is_not_looked_for_when_it_falls_silent() {
        let dir = TempDir::new("sleeper-not-moved");
        let (mut harness, state) = sleeper_harness(&dir, Connection::Wireless);
        harness.device_arrives_at(Duration::from_secs(10));
        assert_eq!(harness.battery_reads(&state, 11..=60), [60]);

        state.lock().unwrap().is_silent = true;
        harness.battery_reads(&state, 61..=600);

        harness.assert_waits_for_sleeper(2);
    }

    #[test]
    fn answers_to_another_program_do_not_look_for_a_waiting_keyboard_without_end() {
        let dir = TempDir::new("sleeper-heard-often");
        let (mut harness, state) = harness_with(&dir, FakeSleeper::waiting_with);
        for _ in 0..100 {
            harness.will_find(vec![FakeSleeper::waiting_with(&state)]);
        }

        for at in 6..60 {
            report(&state, DeviceEvent::Heard);
            harness.turn_at_second(at);
        }

        // The start, the look a little later, one after each delay and the last one.
        assert_eq!(harness.scans.load(Ordering::SeqCst), 3 + RETRY_DELAYS.len());
    }

    /// Milliseconds after the release of Caps Lock when its state was read.
    const SETTLED: u64 = 60;

    /// Starts a worker whose keyboard shows Caps Lock and what `text` says.
    fn caps_lock_harness(dir: &TempDir, text: &str) -> (Harness, Arc<Mutex<KeptState>>) {
        let (mut harness, state) = controlled_harness(dir, WheelAction::Nothing);
        assert_eq!(harness.take_caps_lock_reads(), 0, "it is not shown");
        harness.send_control(with_caps_lock(text));
        harness.turn_at(Duration::from_secs(2));
        harness.turn_at(Duration::from_millis(2000 + SETTLED));
        take_control_calls(&state);
        (harness, state)
    }

    /// Returns choices with the effect `text` and the indicator of Caps Lock.
    fn with_caps_lock(text: &str) -> ControlConfig {
        with_effect(text).with(ControlChange::Indicator(Indicator::CapsLock, true))
    }

    fn color_of_caps_lock(state: &Mutex<KeptState>) -> RgbColor {
        let state = state.lock().unwrap();
        state.frame.as_ref().unwrap().color(CAPS_LOCK)
    }

    impl Harness {
        fn take_caps_lock_reads(&mut self) -> usize {
            self.worker.environment.caps_lock_reads.take()
        }

        /// Takes the states of the indicators reported since the last call.
        fn take_indicators(&self) -> Vec<(bool, bool)> {
            let messages = self.take_messages().into_iter();
            let states = messages.filter_map(|msg| match msg {
                Msg::IndicatorsChanged(KEPT_KEY, states) => {
                    Some((states.caps_lock, states.shortcut_lock))
                }
                _ => None,
            });
            states.collect()
        }
    }

    #[test]
    fn caps_lock_is_read_at_the_start_and_once_after_its_release() {
        let dir = TempDir::new("caps-lock");
        let (mut harness, state) = caps_lock_harness(&dir, "static");
        let white = Indicator::CapsLock.color();
        assert_eq!(harness.take_caps_lock_reads(), 2, "at once and settled");
        assert_eq!(state.lock().unwrap().watched_releases, [CAPS_LOCK]);

        // Nothing is read or sent on a timer or because of other keys.
        harness.worker.environment.caps_lock = true;
        play(
            &mut harness,
            &state,
            &[InputEvent::Released(A), InputEvent::Down(G1)],
            Duration::from_secs(3),
        );
        play(
            &mut harness,
            &state,
            &[InputEvent::Up(G1)],
            Duration::from_secs(4),
        );
        assert_eq!(harness.take_caps_lock_reads(), 0);
        let released = [InputEvent::Released(CAPS_LOCK)];
        play(&mut harness, &state, &released, Duration::from_secs(5));
        assert_eq!(harness.take_caps_lock_reads(), 0, "Windows needs a moment");
        assert_eq!(take_control_calls(&state), [""; 0]);

        let shown = run_timers(&mut harness, &state, 5001, 9000);
        assert_eq!((shown, harness.take_caps_lock_reads()), (1, 1));
        assert_eq!(color_of_caps_lock(&state), white);

        // Without a change nothing is sent.
        play(&mut harness, &state, &released, Duration::from_secs(10));
        let shown = run_timers(&mut harness, &state, 10_001, 12_000);
        assert_eq!((shown, harness.take_caps_lock_reads()), (0, 1));
        let next = harness.worker.slots[0].work_wakes_at();
        let sign_of_life = harness.start + Duration::from_secs(1) + SIGN_OF_LIFE;
        assert_eq!(next, Some(sign_of_life), "no timer stays");
        assert_eq!(harness.take_outputs().len(), 2, "only G1");
    }

    #[test]
    fn caps_lock_is_read_a_second_time_soon_after_every_start() {
        let dir = TempDir::new("caps-lock-second");
        let (mut harness, state) = caps_lock_harness(&dir, "static");
        let pause = |harness: &mut Harness, is_paused, at| {
            let command = Command::SetSession(asleep_if(is_paused));
            harness.commands.send(command).unwrap();
            harness.turn_at(Duration::from_secs(at));
        };
        // Windows may still give the old answer right after the unlock.
        pause(&mut harness, true, 3);
        harness.take_caps_lock_reads();
        pause(&mut harness, false, 5);
        assert_eq!(harness.take_caps_lock_reads(), 1);
        assert_ne!(color_of_caps_lock(&state), Indicator::CapsLock.color());
        harness.worker.environment.caps_lock = true;

        let shown = run_timers(&mut harness, &state, 5001, 9000);

        assert_eq!((shown, harness.take_caps_lock_reads()), (1, 1));
        assert_eq!(color_of_caps_lock(&state), Indicator::CapsLock.color());
        let next = harness.worker.slots[0].work_wakes_at();
        let sign_of_life = harness.start + Duration::from_secs(5) + SIGN_OF_LIFE;
        assert_eq!(next, Some(sign_of_life), "no timer stays");

        // Locked again before the second read: nothing is read then.
        pause(&mut harness, true, 10);
        pause(&mut harness, false, 11);
        pause(&mut harness, true, 11);
        harness.take_caps_lock_reads();
        harness.turn_at(Duration::from_secs(12));
        assert_eq!(harness.take_caps_lock_reads(), 0);
    }

    #[test]
    fn caps_lock_is_read_again_after_the_unlock_and_a_lost_control() {
        let dir = TempDir::new("caps-lock-unlock");
        let (mut harness, state) = caps_lock_harness(&dir, "static");
        let own = color_of_caps_lock(&state);
        harness.take_caps_lock_reads();
        let pause = |harness: &mut Harness, is_paused, at| {
            let command = Command::SetSession(asleep_if(is_paused));
            harness.commands.send(command).unwrap();
            harness.turn_at(Duration::from_secs(at));
        };

        pause(&mut harness, true, 3);
        harness.worker.environment.caps_lock = true;
        harness.turn_at(Duration::from_secs(4));
        assert_eq!(harness.take_caps_lock_reads(), 0, "while it is locked");
        pause(&mut harness, false, 5);
        assert_eq!(harness.take_caps_lock_reads(), 1);
        assert_eq!(color_of_caps_lock(&state), Indicator::CapsLock.color());
        assert_eq!(state.lock().unwrap().watched_releases, [CAPS_LOCK]);

        harness.worker.environment.caps_lock = false;
        state.lock().unwrap().control_lost = true;
        state.lock().unwrap().watched_releases.clear();
        harness.turn_at(Duration::from_secs(5) + SIGN_OF_LIFE);
        assert_eq!(harness.take_caps_lock_reads(), 1);
        assert_eq!(color_of_caps_lock(&state), own);
        assert_eq!(state.lock().unwrap().watched_releases, [CAPS_LOCK]);
    }

    #[test]
    fn caps_lock_without_its_indicator_is_never_read() {
        let dir = TempDir::new("caps-lock-off");
        let (mut harness, state) = caps_lock_harness(&dir, "static");
        harness.worker.environment.caps_lock = true;
        let released = [InputEvent::Released(CAPS_LOCK)];
        play(&mut harness, &state, &released, Duration::from_secs(3));
        run_timers(&mut harness, &state, 3001, 4000);
        assert_eq!(color_of_caps_lock(&state), Indicator::CapsLock.color());
        harness.take_caps_lock_reads();

        play(&mut harness, &state, &released, Duration::from_secs(5));
        harness.send_control(with_effect("static"));
        run_timers(&mut harness, &state, 5001, 6000);
        assert_ne!(color_of_caps_lock(&state), Indicator::CapsLock.color());
        play(&mut harness, &state, &released, Duration::from_secs(7));
        run_timers(&mut harness, &state, 7001, 9000);

        assert_eq!(harness.take_caps_lock_reads(), 0);
        assert_eq!(state.lock().unwrap().watched_releases, []);
    }

    #[test]
    fn caps_lock_sent_by_another_key_is_read_too() {
        // On Caps Lock itself, on a G key and as a macro.
        let ways: [(PartId, &str, &str); 4] = [
            (CAPS_LOCK, "key:14", ""),
            (CAPS_LOCK, "nothing", ""),
            (G1, "key:14", ""),
            (G1, "macro", "once quick 14+0 14-0"),
        ];
        for (key, action, recorded) in ways {
            let dir = TempDir::new("caps-lock-sent");
            let (mut harness, state) = caps_lock_harness(&dir, "static");
            let mut config = with_caps_lock("static");
            config.keys.insert(key, parse_action(action).unwrap());
            if !recorded.is_empty() {
                config.macros.insert(key, recorded.parse().unwrap());
            }
            harness.send_control(config);
            harness.turn_at(Duration::from_secs(3));
            harness.worker.environment.caps_lock = true;
            harness.take_caps_lock_reads();

            play(
                &mut harness,
                &state,
                &[InputEvent::Down(key)],
                Duration::from_secs(4),
            );
            play(
                &mut harness,
                &state,
                &[InputEvent::Up(key)],
                Duration::from_millis(4100),
            );
            run_timers(&mut harness, &state, 4101, 5000);

            assert!(
                (1..=2).contains(&harness.take_caps_lock_reads()),
                "{action}"
            );
            let white = Indicator::CapsLock.color();
            assert_eq!(color_of_caps_lock(&state), white, "{action}");
        }
    }

    #[test]
    fn caps_lock_released_while_a_macro_is_recorded_is_read() {
        let dir = TempDir::new("caps-lock-recording");
        let (mut harness, state) = caps_lock_harness(&dir, "static");
        harness.worker.environment.caps_lock = true;
        harness.take_caps_lock_reads();

        start_recording(&mut harness);
        // It went down before the recording.
        play(
            &mut harness,
            &state,
            &[InputEvent::Up(CAPS_LOCK)],
            Duration::from_secs(4),
        );
        run_timers(&mut harness, &state, 4001, 5000);

        assert_eq!(harness.take_caps_lock_reads(), 1);
        assert_eq!(color_of_caps_lock(&state), Indicator::CapsLock.color());
    }

    #[test]
    fn indicators_lie_over_effects_on_the_keyboard_and_on_the_page() {
        for text in ["wave rainbow right 3", "glow 3", "ripple 1", "heat"] {
            let dir = TempDir::new("indicators-effect");
            let (mut harness, state) = caps_lock_harness(&dir, text);
            harness.worker.environment.caps_lock = true;
            harness.look_at_lights(true);
            harness.turn_at(Duration::from_millis(2500));
            harness.take_lights();

            let used = [
                InputEvent::Typed(CAPS_LOCK),
                InputEvent::Released(CAPS_LOCK),
            ];
            play(&mut harness, &state, &used, Duration::from_secs(3));
            run_timers(&mut harness, &state, 3001, 3000 + SETTLED);
            harness.take_lights();
            play(
                &mut harness,
                &state,
                &LOCK_PRESS,
                Duration::from_millis(3100),
            );
            run_timers(&mut harness, &state, 3200, 3600);

            let (white, red) = (Indicator::CapsLock.color(), Indicator::ShortcutLock.color());
            let colors = |frame: &LightFrame| (frame.color(CAPS_LOCK), frame.color(PartId(114)));
            let frame = state.lock().unwrap().frame.clone().unwrap();
            assert_eq!(colors(&frame), (white, red), "{text}");
            if text != "wave rainbow right 3" {
                let last = harness.take_lights().pop().flatten().expect(text);
                assert_eq!(colors(&last), (white, red), "{text}");
            }
        }
    }

    #[test]
    fn page_hears_what_the_indicators_show_only_while_it_is_shown() {
        let dir = TempDir::new("indicators-page");
        let (mut harness, state) = caps_lock_harness(&dir, "static");
        harness.worker.environment.caps_lock = true;
        let released = [InputEvent::Released(CAPS_LOCK)];
        play(&mut harness, &state, &released, Duration::from_secs(3));
        run_timers(&mut harness, &state, 3001, 4000);
        assert_eq!(harness.take_indicators(), [], "hidden");

        // Another program may have the keyboard focus.
        harness.worker.environment.is_behind = true;
        harness.show(Shown::Device(KEPT_KEY));
        harness.turn_at(Duration::from_secs(5));
        assert_eq!(harness.take_indicators(), [(true, false)]);
        harness.turn_at(Duration::from_secs(6));
        assert_eq!(harness.take_indicators(), [], "only what is new");
        play(&mut harness, &state, &LOCK_PRESS, Duration::from_secs(7));
        harness.turn_at(Duration::from_millis(7100));
        assert_eq!(harness.take_indicators(), [(true, true)]);
        // Without the control nobody knows them.
        let pause = |harness: &mut Harness, is_paused, at| {
            let command = Command::SetSession(asleep_if(is_paused));
            harness.commands.send(command).unwrap();
            harness.turn_at(Duration::from_millis(at));
        };
        pause(&mut harness, true, 7300);
        assert_eq!(harness.take_indicators(), [(false, false)]);
        pause(&mut harness, false, 7500);
        assert_eq!(harness.take_indicators(), [(true, true)]);
        harness.set_control(false, WheelAction::Nothing);
        harness.turn_at(Duration::from_secs(8));
        assert_eq!(harness.take_indicators(), [(false, false)]);
    }

    #[test]
    fn lock_without_its_indicator_works_but_shows_no_red_light() {
        let dir = TempDir::new("lock-no-indicator");
        let (mut harness, state) = controlled_harness(&dir, WheelAction::Nothing);
        let config = with_effect("static");
        harness.send_control(config.with(ControlChange::Indicator(Indicator::ShortcutLock, false)));
        harness.turn_at(Duration::from_secs(2));
        let before = state.lock().unwrap().frame.clone();
        take_control_calls(&state);

        press_lock(&mut harness, &state);

        assert_eq!(locked(&state), Some(vec![Shortcut::WindowsKey]));
        assert_eq!(state.lock().unwrap().frame, before);
        assert_eq!(take_control_calls(&state), [""; 0]);
    }

    #[test]
    fn log_never_tells_of_caps_lock() {
        let dir = TempDir::new("caps-lock-log");
        let (mut harness, state) = caps_lock_harness(&dir, "static");
        let log = dir.0.join("log.txt");
        harness.worker.log_to(&log, LOG_LIMIT).unwrap();
        let before = fs::read_to_string(&log).unwrap();

        harness.worker.environment.caps_lock = true;
        let released = [InputEvent::Released(CAPS_LOCK)];
        play(&mut harness, &state, &released, Duration::from_secs(3));
        run_timers(&mut harness, &state, 3001, 4000);

        assert_eq!(color_of_caps_lock(&state), Indicator::CapsLock.color());
        assert_eq!(fs::read_to_string(&log).unwrap(), before);
    }

    impl Harness {
        /// Runs one turn `seconds` after the start, by both clocks.
        fn turn_at_second(&mut self, seconds: u64) {
            self.worker.environment.unix = seconds;
            self.turn_at(Duration::from_secs(seconds));
        }

        fn session(&self, state: SessionState) {
            self.commands.send(Command::SetSession(state)).unwrap();
        }

        /// Returns the last past of a battery that was reported.
        fn battery_past(&self) -> Option<BatteryPast> {
            let messages = self.messages.lock().unwrap();
            messages.iter().rev().find_map(|msg| match msg {
                Msg::BatteryPast(past) => Some(past.clone()),
                _ => None,
            })
        }

        /// Returns whether the last report has a level from that moment.
        fn is_measured(&self) -> bool {
            let past = self.battery_past().unwrap();
            past.readings
                .last()
                .is_some_and(|last| last.time == past.now)
        }

        /// Returns the readings of `device` so far, as they are in the file.
        fn readings(&mut self, device: DeviceKey) -> Vec<String> {
            self.worker.set_battery_in_view(Some(device));
            self.worker.environment.unix = u64::from(u32::MAX);
            self.worker.report_battery();
            let past = self.battery_past().unwrap();
            let readings = past
                .readings
                .iter()
                .filter(|reading| reading.time != past.now);
            readings
                .map(|reading| format!("{} {reading}", reading.time - 7200))
                .collect()
        }
    }

    /// Starts a worker with a mouse of 80 percent at 8000 Hz and runs its first
    /// turn.
    fn battery_harness(dir: &TempDir) -> (Harness, Shared) {
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (mouse, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        harness.will_find(vec![mouse]);
        harness.worker.start(harness.start);
        harness.turn_at_second(0);
        (harness, script)
    }

    fn tell(script: &Shared, event: DeviceEvent) {
        script.lock().unwrap().events.push_back(Ok(Some(event)));
    }

    fn level(percent: u8, charging: bool) -> DeviceEvent {
        DeviceEvent::Battery(Battery::new(percent, charging).unwrap())
    }

    #[test]
    fn battery_is_written_down_only_when_something_changed() {
        let dir = TempDir::new("battery-changes");
        let (mut harness, script) = battery_harness(&dir);

        harness.turn_at_second(100);
        tell(&script, level(80, false));
        harness.turn_at_second(200);
        tell(&script, level(79, false));
        harness.turn_at_second(300);
        harness.apply(Setting::PollingRate(PollingRate::Hz1000));
        harness.turn_at_second(400);
        tell(&script, level(79, true));
        harness.turn_at_second(500);

        assert_eq!(
            harness.readings(KEY),
            [
                "0 80 battery - 8000",
                "300 79 battery 300 8000",
                "400 79 battery 100 1000",
                "500 79 charging 100 1000",
            ]
        );
    }

    #[test]
    fn battery_use_stands_still_while_the_mouse_or_the_computer_sleeps() {
        let dir = TempDir::new("battery-sleep");
        let (mut harness, script) = battery_harness(&dir);

        tell(&script, DeviceEvent::Disconnected);
        harness.turn_at_second(100);
        tell(&script, DeviceEvent::Connected);
        harness.turn_at_second(1000);
        harness.session(SessionState::Locked);
        harness.turn_at_second(1010);
        harness.session(SessionState::Asleep);
        harness.turn_at_second(1020);
        harness.session(SessionState::Active);
        harness.worker.environment.slept = 7980;
        harness.turn_at_second(9000);
        tell(&script, level(79, false));
        harness.turn_at_second(9005);

        // 100 s before the mouse slept, 20 s until the computer did, 5 s after.
        assert_eq!(harness.readings(KEY)[1], "9005 79 battery 125 8000");
    }

    #[test]
    fn battery_use_leaves_out_a_sleep_that_is_noticed_afterwards() {
        for news in [
            &[SessionState::Asleep][..],
            &[SessionState::Asleep, SessionState::Active],
        ] {
            let dir = TempDir::new("battery-late-sleep");
            let (mut harness, script) = battery_harness(&dir);

            harness.worker.environment.slept = 8900;
            for &state in news {
                harness.session(state);
            }
            harness.turn_at_second(9000);
            harness.session(SessionState::Active);
            tell(&script, level(79, false));
            harness.turn_at_second(9000);

            assert_eq!(harness.readings(KEY)[1], "9000 79 battery 100 8000");
        }
    }

    #[test]
    fn battery_use_of_a_charge_is_not_known_after_a_sleep() {
        let dir = TempDir::new("battery-charge-sleep");
        let (mut harness, script) = battery_harness(&dir);
        tell(&script, level(80, true));
        harness.turn_at_second(100);

        harness.worker.environment.slept = 8000;
        harness.turn_at_second(9000);
        tell(&script, level(100, true));
        harness.turn_at_second(9005);

        assert_eq!(harness.readings(KEY)[2], "9005 100 charging - 8000");
    }

    #[test]
    fn battery_of_a_headset_that_is_off_is_not_measured() {
        let dir = TempDir::new("battery-headset");
        let (mut harness, state) = headset_harness(&dir);
        let minutes = |count: u64| count * ASK_BATTERY_EVERY.as_secs();

        state.lock().unwrap().off = true;
        harness.turn_at_second(minutes(1));
        harness.worker.set_battery_in_view(Some(HEADSET_KEY));
        harness.turn_at_second(minutes(2));
        assert!(!harness.is_measured());
        state.lock().unwrap().off = false;
        state.lock().unwrap().battery = 89;
        harness.turn_at_second(minutes(3));
        assert!(harness.is_measured());
        harness.session(SessionState::Locked);
        harness.turn_at_second(minutes(4));
        harness.session(SessionState::Active);
        harness.turn_at_second(minutes(5));

        assert_eq!(
            harness.readings(HEADSET_KEY),
            [
                "0 90 battery - -",
                "300 90 battery 300 -",
                "900 89 battery - -",
                "1200 89 battery 300 -",
                "1500 89 battery - -",
            ]
        );
    }

    #[test]
    fn battery_read_at_the_exit_is_in_the_file_for_the_next_run() {
        let dir = TempDir::new("battery-exit");
        let (mut harness, _) = battery_harness(&dir);
        let path = dir.0.join("battery.dat");
        harness
            .worker
            .set_battery_history(BatteryHistory::load(&path, 0));
        harness.turn_at_second(10);

        // It waited for long before it was told to stop.
        harness.worker.environment.turn_time = Duration::from_mins(1);
        harness.worker.environment.unix = 70;
        harness.worker.finish();
        harness.worker.finish();

        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, "70 046d:40a9 80 battery 70 8000\n");
        harness
            .worker
            .set_battery_history(BatteryHistory::load(&path, 100));
        assert_eq!(harness.readings(KEY), ["70 80 battery 70 8000"]);
    }

    #[test]
    fn battery_of_a_mouse_that_failed_to_answer_is_not_written_down() {
        let dir = TempDir::new("battery-fails");
        let mut harness = Harness::new(&dir.file(), saved_store());
        let (mouse, script) = ScriptedDevice::boxed(Connection::Wireless, &factory_values());
        script.lock().unwrap().battery_fails = true;
        harness.will_find(vec![mouse]);
        harness.worker.start(harness.start);
        harness.turn_at_second(0);

        assert_eq!(harness.readings(KEY), Vec::<String>::new());
        assert!(!harness.is_measured());
    }

    #[test]
    fn battery_past_is_reported_only_while_it_is_in_view_and_new() {
        let dir = TempDir::new("battery-view");
        let (mut harness, script) = battery_harness(&dir);
        tell(&script, level(79, false));
        harness.turn_at_second(100);
        assert_eq!(harness.battery_past(), None);

        let look = Command::SetBatteryInView(Some(KEY));
        harness.commands.send(look).unwrap();
        harness.turn_at_second(200);
        let past = harness.battery_past().unwrap();
        assert_eq!((past.device, past.now), (KEY, 7400));
        assert!(harness.is_measured());
        // The last one is from now.
        assert_eq!(past.readings.len(), 3);
        assert_eq!(past.readings[2].used, Some(100));
        harness.take_messages();

        harness.turn_at_second(230);
        assert_eq!(harness.battery_past(), None);
        // The time on the page gets old, and this turn runs anyway.
        harness.turn_at_second(300);
        assert_eq!(harness.battery_past().unwrap().now, 7500);
        harness.take_messages();
        tell(&script, level(78, false));
        harness.turn_at_second(400);
        assert_eq!(harness.battery_past().unwrap().readings.len(), 4);
        harness.take_messages();

        let look = Command::SetBatteryInView(None);
        harness.commands.send(look).unwrap();
        tell(&script, level(77, false));
        harness.turn_at_second(500);
        assert_eq!(harness.battery_past(), None);
        // Nothing of this ever wakes the worker.
        assert!(wait_timeouts(&harness).iter().all(Option::is_none));
    }

    #[test]
    fn headset_setting_changed_event_updates_kept_settings_and_publishes() {
        let dir = TempDir::new("headset-setting-changed");
        let (mut harness, state) = headset_harness(&dir);
        harness.take_messages();

        let muted = Setting::Headset(HeadsetSetting::MicMuted(true));
        state
            .lock()
            .unwrap()
            .events
            .push_back(DeviceEvent::SettingChanged(muted));
        harness.turn_at(Duration::from_secs(1));

        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.settings, [monitoring(0), muted]);

        harness.take_messages();
        let unmuted = Setting::Headset(HeadsetSetting::MicMuted(false));
        state
            .lock()
            .unwrap()
            .events
            .push_back(DeviceEvent::SettingChanged(unmuted));
        harness.turn_at(Duration::from_secs(2));

        let view = harness.last_view_for(HEADSET_KEY).unwrap();
        assert_eq!(view.settings, [monitoring(0), unmuted]);
    }

    fn stored_light(text: &str) -> Setting {
        Setting::StoredLight(text.parse().unwrap())
    }

    /// Starts a worker with the file in `dir` as an earlier run left it, and with
    /// an awake keyboard that shows `light`.
    fn light_harness(dir: &TempDir, light: &str) -> (Harness, Arc<Mutex<SleeperState>>) {
        light_harness_on(Connection::Wireless, dir, light)
    }

    fn light_harness_on(
        connection: Connection,
        dir: &TempDir,
        light: &str,
    ) -> (Harness, Arc<Mutex<SleeperState>>) {
        let state = Arc::new(Mutex::new(SleeperState {
            percent: 80,
            light: Some(light.parse().unwrap()),
            schedule: Some(OFTEN),
            ..SleeperState::default()
        }));
        let store = SettingsStore::load(&dir.file()).content;
        let mut harness = Harness::new(&dir.file(), store);
        harness.will_find(vec![FakeSleeper::boxed(connection, &state)]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);
        (harness, state)
    }

    impl Harness {
        /// Changes the light of the keyboard to `light` at `second`.
        fn change_light(&mut self, light: &str, second: u64) {
            self.apply_to_sleeper(stored_light(light));
            self.turn_at(Duration::from_secs(second));
        }

        /// Lets the page show the light of the keyboard at `second`, or not any more.
        fn look_at_light(&mut self, is_in_view: bool, second: u64) {
            let device = is_in_view.then_some(SLEEPER_KEY);
            let command = Command::SetStoredLightInView(device);
            self.commands.send(command).unwrap();
            self.turn_at_second(second);
        }

        /// Returns at which of the `seconds` the light was read.
        fn light_reads(
            &mut self,
            state: &Mutex<SleeperState>,
            seconds: impl IntoIterator<Item = u64>,
        ) -> Vec<u64> {
            take_requests(state);
            let mut reads = Vec::new();
            for at in seconds {
                self.turn_at_second(at);
                if take_requests(state).contains(&"read") {
                    reads.push(at);
                }
            }
            reads
        }

        /// Checks which light the UI is told.
        fn assert_light(&self, light: &str) {
            assert_eq!(self.sleeper_view().settings, [stored_light(light)]);
        }

        /// The light in the settings file as it is now.
        fn light_on_disk(&self) -> Option<Setting> {
            let store = SettingsStore::load(&self.path).content;
            store.get(SLEEPER_KEY, SettingKind::StoredLight, None)
        }
    }

    #[test]
    fn changed_light_is_written_down_with_the_battery() {
        let dir = TempDir::new("light-battery");
        let (mut harness, state) = light_harness(&dir, "on wave 100 3 right 00ccff");
        harness.change_light("on wave 40 3 right 00ccff", 10);
        // The color does not matter.
        harness.change_light("on wave 40 3 right ff0000", 20);
        harness.change_light("off wave 40 3 right ff0000", 30);
        take_requests(&state);

        let readings = harness.readings(SLEEPER_KEY);

        let lights: Vec<_> = readings
            .iter()
            .filter_map(|line| line.split(' ').nth(5))
            .collect();
        assert_eq!(lights, ["100", "40", "0"], "{readings:?}");
        assert_eq!(take_requests(&state), Vec::<&str>::new());
    }

    #[test]
    fn light_stays_known_on_bluetooth() {
        // No settings can be read there. The last reading is newer than what the
        // app saved.
        for (history, light) in [("", "100"), ("0 0c45:80cc 81 battery - - 40\n", "40")] {
            let dir = TempDir::new("light-battery-bluetooth");
            let mut store = SettingsStore::default();
            store.set(
                SLEEPER_KEY,
                stored_light("on wave 100 3 right 00ccff"),
                None,
            );
            let state = Arc::new(Mutex::new(SleeperState {
                percent: 80,
                light: Some("on wave 100 3 right 00ccff".parse().unwrap()),
                ..SleeperState::default()
            }));
            let path = dir.0.join("battery.dat");
            fs::write(&path, history).unwrap();
            let mut harness = Harness::new(&dir.file(), store);
            harness
                .worker
                .set_battery_history(BatteryHistory::load(&path, 100));
            harness.will_find(vec![FakeSleeper::boxed(Connection::Bluetooth, &state)]);
            harness.worker.start(harness.start);
            harness.turn_at_second(0);

            let readings = harness.readings(SLEEPER_KEY);

            let last = readings.last().unwrap();
            assert_eq!(last, &format!("0 80 battery - - {light}"));
        }
    }

    #[test]
    fn change_is_not_sent_where_settings_cannot_be_changed() {
        let dir = TempDir::new("light-bluetooth");
        let (mut harness, _state) = light_harness(&dir, "on snow 100 3 - rainbow");
        harness.change_light("on wave 100 3 right 00ccff", 1);
        harness.turn_at_second(60);
        drop(harness);
        let saved = std::fs::read_to_string(dir.file()).unwrap();
        assert!(saved.contains("00ccff"), "{saved}");
        let (mut harness, state) =
            light_harness_on(Connection::Bluetooth, &dir, "on wave 100 3 right 00ccff");
        take_requests(&state);
        let view = harness.last_view().unwrap();
        assert!(view.connection.is_some() && !view.can_change());
        harness.take_messages();

        harness.change_light("on wave 100 3 right ff0000", 1);
        harness.turn_at_second(60);

        assert!(!take_requests(&state).contains(&"apply"));
        let reasons: Vec<FailureReason> = failures(&harness.take_messages())
            .iter()
            .map(|failure| failure.reason)
            .collect();
        assert_eq!(reasons, [FailureReason::Unsupported]);
        assert_eq!(std::fs::read_to_string(dir.file()).unwrap(), saved);
    }

    #[test]
    fn moved_goes_from_the_receiver_over_bluetooth_to_the_cable() {
        use Connection::{Bluetooth, Wired, Wireless};
        let all = [Wireless, Bluetooth, Wired];

        let moves: Vec<_> = all
            .into_iter()
            .flat_map(|held| all.map(|found| (held, found)))
            .filter(|&(held, found)| moved(held, found))
            .collect();

        let wanted = [(Wireless, Bluetooth), (Wireless, Wired), (Bluetooth, Wired)];
        assert_eq!(moves, wanted);
    }

    #[test]
    fn light_in_view_is_read_with_the_level_for_a_while() {
        let dir = TempDir::new("light-in-view");
        let (mut harness, state) = light_harness(&dir, "on snow 100 3 - rainbow");
        harness.change_light("on wave 100 3 right 00ccff", 1);
        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at_second(2);
        harness.look_at_light(true, 3);
        harness.take_messages();

        assert_eq!(harness.light_reads(&state, 4..=30), [7, 12, 17, 22, 27]);
        assert_eq!(device_lists(&harness.take_messages()), 0, "nothing changed");

        // Changed with Fn, which the keyboard does not tell.
        state.lock().unwrap().light = Some("on wave 40 3 right 00ccff".parse().unwrap());
        assert_eq!(harness.light_reads(&state, [32]), [32]);
        harness.assert_light("on wave 40 3 right 00ccff");
        // From then on for as long again, and no longer: the keyboard could not sleep.
        let reads = [37, 42, 47, 52, 57, 62];
        assert_eq!(harness.light_reads(&state, 33..=120), reads);

        // The user comes back to the window, and goes to another tab.
        harness.look_at_light(false, 121);
        harness.look_at_light(true, 122);
        assert_eq!(harness.light_reads(&state, 123..=130), [127]);
        harness.look_at_light(false, 131);
        assert_eq!(harness.light_reads(&state, 132..=140), [0_u64; 0]);
    }

    #[test]
    fn light_in_view_of_a_silent_keyboard_is_not_read() {
        let dir = TempDir::new("light-silent");
        let light = "on snow 100 3 - rainbow";
        let (mut harness, state) = light_harness(&dir, light);
        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at_second(1);
        harness.look_at_light(true, 2);
        state.lock().unwrap().is_silent = true;

        assert_eq!(harness.light_reads(&state, 3..=30), [0_u64; 0]);
    }

    #[test]
    fn color_of_a_light_that_was_never_set_stays_unknown_and_nothing_is_sent() {
        let dir = TempDir::new("light-first");
        let (mut harness, state) = light_harness(&dir, "on wave 100 3 right 00ccff");

        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at(Duration::from_secs(1));
        harness.worker.finish();

        harness.assert_light("on wave 100 3 right unknown");
        assert!(!take_requests(&state).contains(&"apply"));
        assert_eq!(harness.light_on_disk(), None);
    }

    #[test]
    fn color_of_a_light_is_known_after_a_change_a_reconnect_and_a_restart() {
        let dir = TempDir::new("light-color");
        let light = "on wave 100 3 right 00ccff";
        let (mut harness, state) = light_harness(&dir, "on snow 100 3 - rainbow");
        harness.assert_light("on snow 100 3 - rainbow");

        harness.change_light(light, 1);
        harness.assert_light(light);
        take_requests(&state);
        fall_asleep_at(&mut harness, &state, Duration::from_secs(2));
        state.lock().unwrap().is_silent = false;
        report(&state, DeviceEvent::Connected);
        harness.turn_at(Duration::from_secs(20));

        harness.assert_light(light);
        assert_eq!(harness.light_on_disk(), Some(stored_light(light)));
        assert_eq!(take_requests(&state), ["read", "battery"]);
        drop(harness);
        let (harness, state) = light_harness(&dir, light);
        harness.assert_light(light);
        assert!(!take_requests(&state).contains(&"apply"));
    }

    #[test]
    fn light_that_is_off_has_its_effect_after_a_restart() {
        let dir = TempDir::new("light-off");
        let off = "off wave 60 3 left 00ccff";
        let (mut harness, _state) = light_harness(&dir, "on snow 60 3 - rainbow");

        harness.change_light(off, 1);
        harness.assert_light(off);
        harness.worker.finish();
        drop(harness);

        let (mut harness, state) = light_harness(&dir, off);
        harness.assert_light(off);
        assert!(!take_requests(&state).contains(&"apply"));
        harness.change_light("on wave 80 3 left 00ccff", 1);
        harness.assert_light("on wave 80 3 left 00ccff");
    }

    #[test]
    fn light_changed_on_the_keyboard_is_shown_with_the_color_set_last() {
        let dir = TempDir::new("light-fn");
        let (mut harness, state) = light_harness(&dir, "on wave 100 3 right rainbow");
        harness.change_light("on wave 100 3 right 00ccff", 1);
        // Another program changed its color too, which the keyboard does not tell.
        state.lock().unwrap().light = Some("on snow 40 5 - ff0000".parse().unwrap());

        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at(Duration::from_secs(2));

        harness.assert_light("on snow 40 5 - 00ccff");
    }

    /// Changes the light with Fn to `light`, whose color the keyboard then tells.
    fn press_fn(state: &Mutex<SleeperState>, light: &str) {
        let mut state = state.lock().unwrap();
        state.light = Some(light.parse().unwrap());
        state.tells_color = true;
    }

    #[test]
    fn color_chosen_with_fn_is_followed_in_view_and_saved_without_sending() {
        let dir = TempDir::new("light-fn-color");
        let (mut harness, state) = light_harness(&dir, "on wave 100 3 right rainbow");
        harness.change_light("on wave 100 3 right 00ccff", 1);
        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at_second(2);
        harness.look_at_light(true, 3);

        press_fn(&state, "on wave 100 3 right ff8000");
        assert_eq!(harness.light_reads(&state, 4..=7), [7]);
        harness.assert_light("on wave 100 3 right ff8000");
        // A new color counts as a change: the light is followed for as long from then.
        let reads = [12, 17, 22, 27, 32, 37];
        assert_eq!(harness.light_reads(&state, 8..=120), reads);
        let saved = stored_light("on wave 100 3 right ff8000");
        assert_eq!(harness.light_on_disk(), Some(saved));

        // Another brightness keeps it, also once the keyboard does not tell it any more.
        harness.change_light("on wave 40 3 right ff8000", 121);
        harness.assert_light("on wave 40 3 right ff8000");
        // The next effect begins with all colors.
        press_fn(&state, "on snow 40 5 - rainbow");
        harness.look_at_light(true, 122);
        harness.turn_at_second(127);
        harness.assert_light("on snow 40 5 - rainbow");
    }

    #[test]
    fn color_chosen_with_fn_is_known_when_the_keyboard_is_back() {
        let dir = TempDir::new("light-fn-back");
        let (mut harness, state) = light_harness(&dir, "on wave 100 3 right rainbow");
        harness.change_light("on wave 100 3 right 00ccff", 1);
        fall_asleep_at(&mut harness, &state, Duration::from_secs(2));
        press_fn(&state, "on wave 100 3 right ff8000");
        state.lock().unwrap().is_silent = false;
        report(&state, DeviceEvent::Connected);

        harness.turn_at_second(20);

        harness.assert_light("on wave 100 3 right ff8000");
    }

    #[test]
    fn change_of_something_else_keeps_a_color_that_the_page_does_not_show_yet() {
        let blue = "on wave 100 3 right 00ccff";
        for (asked, expected) in [
            ("on wave 40 3 right 00ccff", "on wave 40 3 right ff8000"),
            ("on snow 100 3 - 00ccff", "on snow 100 3 - ff8000"),
            // The user chooses a color, also the one that is shown.
            ("on wave 100 3 right 00ff00", "on wave 100 3 right 00ff00"),
            (blue, blue),
        ] {
            let dir = TempDir::new("light-fn-unseen");
            let (mut harness, state) = light_harness(&dir, "on wave 100 3 right rainbow");
            harness.change_light(blue, 1);
            // Nobody looks, so nothing is read.
            press_fn(&state, "on wave 100 3 right ff8000");

            harness.change_light(asked, 2);

            let light = state.lock().unwrap().light;
            assert_eq!(light, Some(expected.parse().unwrap()), "{asked}");
            harness.assert_light(expected);
            // The page waits for the answer to what it asked for.
            let taken = Msg::SettingTaken(SLEEPER_KEY, stored_light(asked));
            let messages = harness.messages.lock().unwrap();
            assert!(messages.contains(&taken), "{asked}");
        }
    }

    #[test]
    fn color_chosen_with_fn_before_the_app_has_set_any_is_known_after_a_restart() {
        let dir = TempDir::new("light-fn-first");
        let (mut harness, state) = light_harness(&dir, "on wave 100 3 right rainbow");
        press_fn(&state, "on wave 100 3 right ff8000");
        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at_second(2);
        harness.assert_light("on wave 100 3 right ff8000");
        assert!(!take_requests(&state).contains(&"apply"));
        harness.worker.finish();
        drop(harness);

        // The new keyboard does not tell the color.
        let (harness, _state) = light_harness(&dir, "on wave 100 3 right ff8000");

        harness.assert_light("on wave 100 3 right ff8000");
    }

    #[test]
    fn failed_change_after_a_color_from_fn_makes_only_another_color_unknown() {
        for (new, expected) in [
            ("on wave 60 3 right ff8000", "on wave 60 3 right ff8000"),
            ("on wave 60 3 right 00ff00", "on wave 60 3 right unknown"),
        ] {
            let dir = TempDir::new("light-fn-failed");
            let (mut harness, state) = light_harness(&dir, "on wave 100 3 right rainbow");
            harness.change_light("on wave 100 3 right 00ccff", 1);
            press_fn(&state, "on wave 100 3 right ff8000");
            harness.show(Shown::Device(SLEEPER_KEY));
            harness.turn_at_second(2);
            state.lock().unwrap().light_error = Some(odd_reply());

            // The keyboard took it all the same.
            harness.change_light(new, 3);

            harness.assert_light(expected);
            assert_eq!(failures(&harness.messages.lock().unwrap()).len(), 1);
        }
    }

    #[test]
    fn light_without_a_color_of_its_own_keeps_the_saved_color() {
        let dir = TempDir::new("light-colorless");
        let (mut harness, state) = light_harness(&dir, "on wave 100 3 right rainbow");
        harness.change_light("on wave 100 3 right 00ccff", 1);

        harness.change_light("on color_cycle 100 3 - unknown", 2);

        harness.assert_light("on color_cycle 100 3 - 00ccff");
        state.lock().unwrap().light = Some("on snow 100 3 - 00ccff".parse().unwrap());
        harness.show(Shown::Device(SLEEPER_KEY));
        harness.turn_at(Duration::from_secs(3));
        harness.assert_light("on snow 100 3 - 00ccff");
        harness.worker.finish();
        assert_eq!(
            harness.light_on_disk(),
            Some(stored_light("on color_cycle 100 3 - 00ccff"))
        );
    }

    /// Returns a keyboard's reply that makes no sense.
    fn odd_reply() -> Error {
        Error::Protocol {
            message: "odd reply".to_owned(),
        }
    }

    #[test]
    fn failed_change_to_another_color_makes_the_color_unknown() {
        for (new, falls_asleep, expected) in [
            ("on wave 100 3 right ff0000", false, "unknown"),
            ("on wave 100 3 right ff0000", true, "unknown"),
            ("on wave 100 3 right 00ccff", false, "00ccff"),
            ("on wave 100 3 right 00ccff", true, "00ccff"),
        ] {
            let dir = TempDir::new("light-failed");
            let (mut harness, state) = light_harness(&dir, "on wave 100 3 right rainbow");
            harness.change_light("on wave 60 3 right 00ccff", 1);
            {
                let mut state = state.lock().unwrap();
                state.sleeps_after_change = falls_asleep;
                let error = if falls_asleep {
                    Error::Timeout
                } else {
                    odd_reply()
                };
                state.light_error = Some(error);
            }

            harness.change_light(new, 2);

            let brightness = if falls_asleep { 60 } else { 100 };
            harness.assert_light(&format!("on wave {brightness} 3 right {expected}"));
            assert_eq!(failures(&harness.messages.lock().unwrap()).len(), 1);
            state.lock().unwrap().is_silent = false;
            report(&state, DeviceEvent::Connected);
            harness.turn_at(Duration::from_secs(20));
            let light = format!("on wave 100 3 right {expected}");
            harness.assert_light(&light);
            harness.worker.finish();
            drop(harness);
            let (harness, _state) = light_harness(&dir, new);
            harness.assert_light(&light);
        }
    }

    #[test]
    fn change_that_is_never_sent_keeps_the_color() {
        let dir = TempDir::new("light-unsent");
        let light = "on wave 100 3 right 00ccff";
        let saved = format!("0c45:80cc.stored_light = {light}\n");
        fs::write(dir.file(), saved).unwrap();
        let (mut harness, state) = light_harness(&dir, light);

        // Not an effect of this keyboard, then no folder for the backup.
        harness.change_light("on rings 100 3 - ff0000", 2);
        state.lock().unwrap().stored = Some(STORED);
        harness.change_light("on wave 100 3 right ff0000", 3);

        assert!(!take_requests(&state).contains(&"apply"));
        harness.assert_light(light);
        harness.worker.finish();
        assert_eq!(harness.light_on_disk(), Some(stored_light(light)));
    }

    #[test]
    fn light_changed_at_the_exit_is_saved_once_it_was_taken() {
        for (error, expected) in [
            (None, "on wave 100 3 right ff0000"),
            (Some(Error::Timeout), "on snow 60 3 - unknown"),
        ] {
            let dir = TempDir::new("light-exit");
            let (mut harness, state) = light_harness(&dir, "on snow 60 3 - rainbow");
            harness.change_light("on snow 60 3 - 00ccff", 1);
            state.lock().unwrap().light_error = error;
            let change = Change::Setting(stored_light("on wave 100 3 right ff0000"));
            harness.worker.pending.push((SLEEPER_KEY, change));

            harness.worker.finish();

            assert_eq!(harness.light_on_disk(), Some(stored_light(expected)));
        }
    }

    #[test]
    fn file_of_an_older_version_gets_the_light_beside_its_other_lines() {
        let dir = TempDir::new("light-older-file");
        let older = "046d:40a9.dpi = 1600\n";
        fs::write(dir.file(), older).unwrap();
        let (mut harness, _state) = light_harness(&dir, "on snow 60 3 - 00ccff");
        harness.assert_light("on snow 60 3 - unknown");

        harness.change_light("on snow 60 3 - ff0000", 1);
        harness.worker.finish();

        assert_eq!(
            fs::read_to_string(dir.file()).unwrap(),
            format!("{older}0c45:80cc.stored_light = on snow 60 3 - ff0000\n")
        );
    }

    #[test]
    fn equalizer_band_above_device_max_gain_is_rejected_without_writing() {
        let band = mygearpanel_core::Band::all().next().unwrap();
        let kind = SettingKind::Headset(HeadsetSettingKind::EqualizerBand(
            mygearpanel_core::Equalizer::Game,
            band,
        ));
        let capabilities = Capabilities {
            dpi: None,
            polling_rates: Vec::new(),
            battery: true,
            oled: None,
            lighting: None,
            key_pairs: None,
            stored_keys: None,
            debounce_levels: None,
            level_steps: Vec::new(),
            equalizers: vec![mygearpanel_core::EqualizerSpec {
                equalizer: mygearpanel_core::Equalizer::Game,
                frequencies: [32, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000],
                max_gain: 90,
                presets: mygearpanel_core::EqualizerPresets::Game(vec![
                    mygearpanel_core::GamePreset::Flat,
                    mygearpanel_core::GamePreset::Bass,
                ]),
            }],
        };
        let too_high = Setting::Headset(HeadsetSetting::EqualizerBand {
            equalizer: mygearpanel_core::Equalizer::Game,
            band,
            gain: mygearpanel_core::Gain::new(95).unwrap(),
            frequency_hz: None,
        });
        let too_low = Setting::Headset(HeadsetSetting::EqualizerBand {
            equalizer: mygearpanel_core::Equalizer::Game,
            band,
            gain: mygearpanel_core::Gain::new(-95).unwrap(),
            frequency_hz: None,
        });
        let allowed = Setting::Headset(HeadsetSetting::EqualizerBand {
            equalizer: mygearpanel_core::Equalizer::Game,
            band,
            gain: mygearpanel_core::Gain::new(-90).unwrap(),
            frequency_hz: None,
        });

        assert!(matches!(
            check(too_high, &capabilities, &[kind]),
            Err(Error::InvalidValue { setting, .. }) if setting == kind
        ));
        assert!(matches!(
            check(too_low, &capabilities, &[kind]),
            Err(Error::InvalidValue { setting, .. }) if setting == kind
        ));
        assert!(check(allowed, &capabilities, &[kind]).is_ok());

        let preset_kind = SettingKind::Headset(HeadsetSettingKind::GamePreset);
        assert!(matches!(
            check(
                Setting::Headset(HeadsetSetting::GamePreset(
                    mygearpanel_core::GamePreset::Signature
                )),
                &capabilities,
                &[preset_kind],
            ),
            Err(Error::InvalidValue { setting, .. }) if setting == preset_kind
        ));
        assert!(
            check(
                Setting::Headset(HeadsetSetting::GamePreset(
                    mygearpanel_core::GamePreset::Flat
                )),
                &capabilities,
                &[preset_kind],
            )
            .is_ok()
        );
    }

    struct DeferredSaveState {
        saved_limiter: bool,
        live_limiter: bool,
        unsaved: bool,
        save_calls: usize,
        save_error: Option<Error>,
        events: VecDeque<mygearpanel_core::Result<Option<DeviceEvent>>>,
    }

    struct DeferredSaveDevice {
        info: DeviceInfo,
        supported: Vec<SettingKind>,
        state: Arc<Mutex<DeferredSaveState>>,
    }

    impl DeferredSaveDevice {
        fn boxed(
            vendor_id: u16,
            product_id: u16,
            initial_limiter: bool,
        ) -> (Box<dyn Device + Send>, Arc<Mutex<DeferredSaveState>>) {
            let state = Arc::new(Mutex::new(DeferredSaveState {
                saved_limiter: initial_limiter,
                live_limiter: initial_limiter,
                unsaved: false,
                save_calls: 0,
                save_error: None,
                events: VecDeque::new(),
            }));
            let device = Self {
                info: DeviceInfo {
                    vendor_id,
                    product_id,
                    name: "Deferred Headset".to_owned(),
                    kind: DeviceKind::Headset,
                },
                supported: vec![SettingKind::Headset(HeadsetSettingKind::VolumeLimiter)],
                state: Arc::clone(&state),
            };
            (Box::new(device), state)
        }
    }

    impl Device for DeferredSaveDevice {
        fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &self.supported
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            let Setting::Headset(HeadsetSetting::VolumeLimiter(enabled)) = setting else {
                return Err(Error::UnsupportedSetting(setting.kind()));
            };
            let mut state = self.state.lock().unwrap();
            state.live_limiter = enabled;
            state.unsaved = true;
            Ok(())
        }

        fn connection(&self) -> Connection {
            Connection::Wireless
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Ok(Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: true,
                oled: None,
                lighting: None,
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            })
        }

        fn read(&mut self, kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            if kind != SettingKind::Headset(HeadsetSettingKind::VolumeLimiter) {
                return Err(Error::UnsupportedSetting(kind));
            }
            let state = self.state.lock().unwrap();
            Ok(Some(Setting::Headset(HeadsetSetting::VolumeLimiter(
                state.live_limiter,
            ))))
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            Ok(Some(Battery::new(80, false).unwrap()))
        }

        fn keeps_settings(&self) -> bool {
            true
        }

        fn has_unsaved_changes(&self) -> bool {
            self.state.lock().unwrap().unsaved
        }

        fn save_changes(&mut self) -> mygearpanel_core::Result<()> {
            let mut state = self.state.lock().unwrap();
            if !state.unsaved {
                return Ok(());
            }
            state.save_calls += 1;
            if let Some(error) = state.save_error.take() {
                return Err(error);
            }
            state.saved_limiter = state.live_limiter;
            state.unsaved = false;
            Ok(())
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            let mut state = self.state.lock().unwrap();
            let event = state.events.pop_front().transpose()?.flatten();
            if event == Some(DeviceEvent::Disconnected) {
                state.unsaved = false;
                state.live_limiter = state.saved_limiter;
            }
            Ok(event)
        }
    }

    #[test]
    fn deferred_device_save_batches_changes_and_sets_no_timer_when_idle() {
        let dir = TempDir::new("deferred-save-batch");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let key = DeviceKey::new(0x1038, 0x22A1);
        let (device, state) = DeferredSaveDevice::boxed(0x1038, 0x22A1, false);
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        // Idle: no timer is scheduled and nothing is saved.
        harness.turn_at(Duration::from_millis(10));
        assert_eq!(state.lock().unwrap().save_calls, 0);
        assert_eq!(harness.worker.next_deadline(), None);

        // First change schedules a save 2 seconds later.
        harness
            .commands
            .send(Command::Apply(
                key,
                Setting::Headset(HeadsetSetting::VolumeLimiter(true)),
            ))
            .unwrap();
        harness.turn_at(Duration::from_millis(100));
        assert_eq!(state.lock().unwrap().save_calls, 0);
        assert_eq!(
            harness.worker.next_deadline(),
            Some(harness.start + Duration::from_millis(100) + DEVICE_SAVE_DELAY)
        );

        // Second change before the deadline moves it 2 seconds from the last change.
        harness
            .commands
            .send(Command::Apply(
                key,
                Setting::Headset(HeadsetSetting::VolumeLimiter(false)),
            ))
            .unwrap();
        harness.turn_at(Duration::from_millis(1500));
        assert_eq!(state.lock().unwrap().save_calls, 0);
        assert_eq!(
            harness.worker.next_deadline(),
            Some(harness.start + Duration::from_millis(1500) + DEVICE_SAVE_DELAY)
        );

        // Once 2 seconds pass after the last change, save runs once and no timer stays.
        harness.turn_at(Duration::from_millis(1500) + DEVICE_SAVE_DELAY);
        assert_eq!(state.lock().unwrap().save_calls, 1);
        assert!(!state.lock().unwrap().unsaved);
        assert_eq!(harness.worker.next_deadline(), None);
    }

    #[test]
    fn deferred_device_save_sends_nothing_without_a_change() {
        let dir = TempDir::new("deferred-save-clean");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let (device, state) = DeferredSaveDevice::boxed(0x1B1C, 0x1B7C, false);
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::from_millis(10));

        harness
            .commands
            .send(Command::SetSession(SessionState::Asleep))
            .unwrap();
        harness.turn_at(Duration::from_millis(20));

        harness
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        harness.turn_at(Duration::from_millis(30));

        harness
            .worker
            .environment
            .icue
            .store(true, Ordering::SeqCst);
        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(Duration::from_millis(40));

        harness.worker.finish();
        assert_eq!(state.lock().unwrap().save_calls, 0);
    }

    #[test]
    fn deferred_device_save_flushes_at_exit() {
        let dir = TempDir::new("deferred-save-exit");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let key = DeviceKey::new(0x1038, 0x22A1);
        let (device, state) = DeferredSaveDevice::boxed(0x1038, 0x22A1, false);
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::Apply(
                key,
                Setting::Headset(HeadsetSetting::VolumeLimiter(true)),
            ))
            .unwrap();
        harness.turn_at(Duration::from_millis(100));
        assert_eq!(state.lock().unwrap().save_calls, 0);

        harness.worker.finish();
        assert_eq!(state.lock().unwrap().save_calls, 1);
        assert!(state.lock().unwrap().saved_limiter);
    }

    #[test]
    fn deferred_device_save_flushes_before_sleep() {
        let dir = TempDir::new("deferred-save-sleep");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let key = DeviceKey::new(0x1038, 0x22A1);
        let (device, state) = DeferredSaveDevice::boxed(0x1038, 0x22A1, false);
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::Apply(
                key,
                Setting::Headset(HeadsetSetting::VolumeLimiter(true)),
            ))
            .unwrap();
        harness.turn_at(Duration::from_millis(100));
        assert_eq!(state.lock().unwrap().save_calls, 0);

        harness
            .commands
            .send(Command::SetSession(SessionState::Asleep))
            .unwrap();
        harness.turn_at(Duration::from_millis(200));
        assert_eq!(state.lock().unwrap().save_calls, 1);
        assert_eq!(harness.worker.next_deadline(), None);
    }

    #[test]
    fn deferred_device_save_flushes_before_closing_for_vendor_app() {
        let dir = TempDir::new("deferred-save-vendor-app");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let key = DeviceKey::new(0x1B1C, 0x1B7C);
        let (device, state) = DeferredSaveDevice::boxed(0x1B1C, 0x1B7C, false);
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::Apply(
                key,
                Setting::Headset(HeadsetSetting::VolumeLimiter(true)),
            ))
            .unwrap();
        harness.turn_at(Duration::from_millis(100));
        assert_eq!(state.lock().unwrap().save_calls, 0);

        harness
            .worker
            .environment
            .icue
            .store(true, Ordering::SeqCst);
        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(Duration::from_millis(200));
        assert_eq!(state.lock().unwrap().save_calls, 1);
        assert!(state.lock().unwrap().saved_limiter);
    }

    #[test]
    fn deferred_device_save_forgotten_on_disconnect_and_reloaded_on_reconnect() {
        let dir = TempDir::new("deferred-save-disconnect");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let key = DeviceKey::new(0x1038, 0x22A1);
        let (device, state) = DeferredSaveDevice::boxed(0x1038, 0x22A1, false);
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::Apply(
                key,
                Setting::Headset(HeadsetSetting::VolumeLimiter(true)),
            ))
            .unwrap();
        harness.turn_at(Duration::from_millis(100));
        assert_eq!(state.lock().unwrap().save_calls, 0);

        // Headset switched off before 2 s: pending save is forgotten.
        state
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Disconnected)));
        harness.turn_at(Duration::from_millis(500));
        assert_eq!(state.lock().unwrap().save_calls, 0);
        assert_eq!(harness.worker.next_deadline(), None);

        // Advancing past 2 s does not try to save.
        harness.turn_at(Duration::from_millis(100) + DEVICE_SAVE_DELAY);
        assert_eq!(state.lock().unwrap().save_calls, 0);

        // Reconnect reads back the previously saved value (false).
        state
            .lock()
            .unwrap()
            .events
            .push_back(Ok(Some(DeviceEvent::Connected)));
        harness.turn_at(Duration::from_secs(4));
        let views = harness.last_views();
        let headset = views.iter().find(|view| view.key == key).unwrap();
        assert!(
            headset
                .settings
                .contains(&Setting::Headset(HeadsetSetting::VolumeLimiter(false)))
        );
    }

    #[test]
    fn deferred_device_save_failure_is_reported_without_retrying_in_loop() {
        let dir = TempDir::new("deferred-save-failure");
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let key = DeviceKey::new(0x1038, 0x22A1);
        let (device, state) = DeferredSaveDevice::boxed(0x1038, 0x22A1, false);
        harness.will_find(vec![device]);
        harness.worker.start(harness.start);

        harness
            .commands
            .send(Command::Apply(
                key,
                Setting::Headset(HeadsetSetting::VolumeLimiter(true)),
            ))
            .unwrap();
        harness.turn_at(Duration::from_millis(100));

        state.lock().unwrap().save_error = Some(Error::Protocol {
            message: "flash busy".to_owned(),
        });
        harness.turn_at(Duration::from_millis(100) + DEVICE_SAVE_DELAY);

        assert_eq!(state.lock().unwrap().save_calls, 1);
        assert_eq!(harness.worker.next_deadline(), None);
        let failure = DeviceFailure {
            device: key,
            action: FailedAction::Save,
            setting: None,
            reason: FailureReason::Protocol,
        };
        assert!(harness.take_messages().contains(&Msg::ApplyFailed(failure)));

        // The next change is saved, and with it the one from before.
        let limiter = Setting::Headset(HeadsetSetting::VolumeLimiter(false));
        harness.commands.send(Command::Apply(key, limiter)).unwrap();
        harness.turn_at(Duration::from_secs(10));
        assert_eq!(ended(&harness.take_messages()), []);
        harness.turn_at(Duration::from_secs(10) + DEVICE_SAVE_DELAY);
        assert_eq!(ended(&harness.take_messages()), [failure]);
    }

    #[derive(Default)]
    struct StaticAndControlledState {
        applied: Vec<Setting>,
        apply_errors: VecDeque<Error>,
        starts: usize,
        stops: usize,
        frames: Vec<LightFrame>,
    }

    struct FakeStaticAndControlledKeyboard(Arc<Mutex<StaticAndControlledState>>, DeviceInfo);

    impl Device for FakeStaticAndControlledKeyboard {
        fn info(&self) -> &DeviceInfo {
            &self.1
        }

        fn supported_settings(&self) -> &[SettingKind] {
            &[SettingKind::Brightness, SettingKind::Lighting]
        }

        fn apply(&mut self, setting: Setting) -> mygearpanel_core::Result<()> {
            let mut state = self.0.lock().unwrap();
            if let Some(error) = state.apply_errors.pop_front() {
                return Err(error);
            }
            state.applied.push(setting);
            Ok(())
        }

        fn connection(&self) -> Connection {
            Connection::Wired
        }

        fn capabilities(&mut self) -> mygearpanel_core::Result<Capabilities> {
            Ok(Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                battery: false,
                oled: None,
                lighting: Some(mygearpanel_core::LightingCapabilities {
                    static_color: true,
                    onboard: true,
                    brightness: mygearpanel_core::BrightnessControl::StaticColorOnly,
                    stored: None,
                }),
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            })
        }

        fn read(&mut self, _kind: SettingKind) -> mygearpanel_core::Result<Option<Setting>> {
            Ok(None)
        }

        fn battery(&mut self) -> mygearpanel_core::Result<Option<Battery>> {
            Ok(None)
        }

        fn poll_event(
            &mut self,
            _timeout: Duration,
        ) -> mygearpanel_core::Result<Option<DeviceEvent>> {
            Ok(None)
        }

        fn keyboard_layout(&self) -> Option<&'static KeyboardLayout> {
            Some(&mygearpanel_devices::APEX_PRO_LAYOUT)
        }

        fn computer_control(&mut self) -> Option<&mut dyn ComputerControl> {
            Some(self)
        }
    }

    impl ComputerControl for FakeStaticAndControlledKeyboard {
        fn control_capabilities(&self) -> ControlCapabilities {
            ControlCapabilities::default()
        }

        fn keep_alive_every(&self) -> Option<Duration> {
            None
        }

        fn start(&mut self) -> mygearpanel_core::Result<()> {
            self.0.lock().unwrap().starts += 1;
            Ok(())
        }

        fn stop(&mut self) -> mygearpanel_core::Result<()> {
            self.0.lock().unwrap().stops += 1;
            Ok(())
        }

        fn show(&mut self, frame: &LightFrame) -> mygearpanel_core::Result<()> {
            self.0.lock().unwrap().frames.push(frame.clone());
            Ok(())
        }
    }

    #[test]
    fn controlled_keyboard_skips_static_lighting_on_sync_and_restores_it_only_on_user_stop() {
        let dir = TempDir::new("static-and-controlled");
        let key = DeviceKey::new(0x1038, 0x1610);
        let saved_color = RgbColor::new(0x11, 0x22, 0x33);
        let saved_brightness = mygearpanel_core::Brightness::new(60).unwrap();
        let mut store = SettingsStore::default();
        store.set(key, Setting::Brightness(saved_brightness), None);
        store.set(key, Setting::Lighting(Lighting::Static(saved_color)), None);

        let state = Arc::new(Mutex::new(StaticAndControlledState::default()));
        let device = FakeStaticAndControlledKeyboard(
            Arc::clone(&state),
            DeviceInfo {
                vendor_id: 0x1038,
                product_id: 0x1610,
                name: "Apex Pro".to_owned(),
                kind: DeviceKind::Keyboard,
            },
        );

        let mut harness = Harness::new(&dir.file(), store);
        let enabled = ControlConfig {
            source: Source::App,
            ..ControlConfig::default()
        };
        harness.worker.control_configs.insert(key, enabled.clone());
        harness.will_find(vec![Box::new(device)]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::from_millis(1));

        // On connect while controlled: brightness was restored, static lighting
        // was skipped, and computer control started and showed a frame.
        {
            let recorded = state.lock().unwrap();
            assert_eq!(recorded.applied, [Setting::Brightness(saved_brightness)]);
            assert_eq!(recorded.starts, 1);
            assert_eq!(recorded.frames.len(), 1);
        }

        // Going to sleep stops control without restoring static lighting (onboard stays active).
        harness
            .commands
            .send(Command::SetSession(SessionState::Asleep))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        {
            let recorded = state.lock().unwrap();
            assert_eq!(recorded.stops, 1);
            assert_eq!(recorded.applied.len(), 1);
        }

        // Waking re-syncs brightness (still skipping static lighting) and resumes control.
        harness
            .commands
            .send(Command::SetSession(SessionState::Active))
            .unwrap();
        harness.turn_at(Duration::from_secs(2));
        {
            let recorded = state.lock().unwrap();
            assert_eq!(recorded.starts, 2);
            assert_eq!(
                recorded.applied,
                [
                    Setting::Brightness(saved_brightness),
                    Setting::Brightness(saved_brightness),
                ]
            );
        }

        // Switching back to keyboard control in the UI stops control and restores saved static color.
        harness
            .commands
            .send(Command::SetControl(
                key,
                ControlConfig {
                    source: Source::Device,
                    ..enabled
                },
            ))
            .unwrap();
        harness.turn_at(Duration::from_secs(3));
        let recorded = state.lock().unwrap();
        assert_eq!(recorded.stops, 2);
        assert_eq!(
            recorded.applied,
            [
                Setting::Brightness(saved_brightness),
                Setting::Brightness(saved_brightness),
                Setting::Lighting(Lighting::Static(saved_color)),
            ]
        );
    }

    #[test]
    fn restore_lighting_after_control_reports_failure_and_drops_handle_on_link_error() {
        let dir = TempDir::new("restore-after-control-failure");
        let key = DeviceKey::new(0x1038, 0x1610);
        let saved_color = RgbColor::new(0x11, 0x22, 0x33);
        let mut store = SettingsStore::default();
        store.set(key, Setting::Lighting(Lighting::Static(saved_color)), None);

        let state = Arc::new(Mutex::new(StaticAndControlledState::default()));
        let device = FakeStaticAndControlledKeyboard(
            Arc::clone(&state),
            DeviceInfo {
                vendor_id: 0x1038,
                product_id: 0x1610,
                name: "Apex Pro".to_owned(),
                kind: DeviceKind::Keyboard,
            },
        );

        let mut harness = Harness::new(&dir.file(), store);
        let enabled = ControlConfig {
            source: Source::App,
            ..ControlConfig::default()
        };
        let disabled = ControlConfig {
            source: Source::Device,
            ..enabled.clone()
        };
        harness.worker.control_configs.insert(key, enabled.clone());
        harness.will_find(vec![Box::new(device)]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::from_millis(1));
        harness.take_messages();

        // A protocol error while restoring static lighting reports the failure and keeps the link.
        state
            .lock()
            .unwrap()
            .apply_errors
            .push_back(Error::Protocol {
                message: "rejected".to_owned(),
            });
        harness
            .commands
            .send(Command::SetControl(key, disabled.clone()))
            .unwrap();
        harness.turn_at(Duration::from_secs(1));
        let protocol_failure = DeviceFailure {
            device: key,
            action: FailedAction::Restore,
            setting: Some(SettingKind::Lighting),
            reason: FailureReason::Protocol,
        };
        assert!(
            harness
                .take_messages()
                .contains(&Msg::ApplyFailed(protocol_failure))
        );
        assert!(harness.worker.slots[0].device.is_some());

        // Switching back on and then off again successfully clears the reported failure.
        harness
            .commands
            .send(Command::SetControl(key, enabled.clone()))
            .unwrap();
        harness.turn_at(Duration::from_secs(2));
        harness.take_messages();
        harness
            .commands
            .send(Command::SetControl(key, disabled.clone()))
            .unwrap();
        harness.turn_at(Duration::from_secs(3));
        assert_eq!(ended(&harness.take_messages()), [protocol_failure]);

        // A timeout (a link error, both attempts) reports the failure and drops the handle.
        harness
            .commands
            .send(Command::SetControl(key, enabled))
            .unwrap();
        harness.turn_at(Duration::from_secs(4));
        harness.take_messages();
        state
            .lock()
            .unwrap()
            .apply_errors
            .extend([Error::Timeout, Error::Timeout]);
        harness
            .commands
            .send(Command::SetControl(key, disabled))
            .unwrap();
        harness.turn_at(Duration::from_secs(5));
        let timeout_failure = DeviceFailure {
            device: key,
            action: FailedAction::Restore,
            setting: Some(SettingKind::Lighting),
            reason: FailureReason::TimedOut,
        };
        assert!(
            harness
                .take_messages()
                .contains(&Msg::ApplyFailed(timeout_failure))
        );
        assert!(harness.worker.slots[0].device.is_none());
    }

    /// Starts a worker with an Apex Pro that can be controlled, with one color saved for it and
    /// what the user chose about its control, while SteelSeries GG runs or not. It ran its
    /// first turn, at 0.
    fn apex_harness(
        dir: &TempDir,
        source: Source,
        gg: bool,
    ) -> (Harness, Arc<Mutex<StaticAndControlledState>>) {
        let mut store = SettingsStore::default();
        let color = RgbColor::new(0x11, 0x22, 0x33);
        store.set(OLED_KEY, Setting::Lighting(Lighting::Static(color)), None);
        let mut harness = Harness::new(&dir.file(), store);
        if source != Source::Unchosen {
            let config = ControlConfig {
                source,
                ..ControlConfig::default()
            };
            harness.worker.control_configs.insert(OLED_KEY, config);
        }
        harness.steelseries_gg.store(gg, Ordering::SeqCst);
        let state = Arc::new(Mutex::new(StaticAndControlledState::default()));
        let info = DeviceInfo {
            vendor_id: 0x1038,
            product_id: 0x1610,
            name: "Apex Pro".to_owned(),
            kind: DeviceKind::Keyboard,
        };
        let device = FakeStaticAndControlledKeyboard(Arc::clone(&state), info);
        harness.will_find(vec![Box::new(device)]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);
        (harness, state)
    }

    /// Returns how often the control of the keyboard began and ended, and how many settings it
    /// got.
    fn counts(state: &Mutex<StaticAndControlledState>) -> [usize; 3] {
        let state = state.lock().unwrap();
        [state.starts, state.stops, state.applied.len()]
    }

    fn is_controlled(harness: &Harness) -> bool {
        harness.last_view_for(OLED_KEY).unwrap().is_controlled
    }

    /// Starts a worker with a K100 RGB for which the user never chose, and runs its first turn.
    fn never_chosen_harness(dir: &TempDir) -> (Harness, Arc<Mutex<KeptState>>) {
        never_chosen_harness_with(dir, false)
    }

    /// The same, where choices were lost if `are_choices_lost`.
    fn never_chosen_harness_with(
        dir: &TempDir,
        are_choices_lost: bool,
    ) -> (Harness, Arc<Mutex<KeptState>>) {
        let state = Arc::new(Mutex::new(KeptState {
            brightness: 92,
            rate: Some(PollingRate::Hz8000),
            ..KeptState::default()
        }));
        let mut harness = Harness::new(&dir.file(), SettingsStore::default());
        let worker = &mut harness.worker;
        worker.set_control_configs(BTreeMap::new(), are_choices_lost);
        harness.will_find(vec![kept_keyboard(&state)]);
        harness.worker.start(harness.start);
        harness.turn_at(Duration::ZERO);
        (harness, state)
    }

    #[test]
    fn keyboard_never_chosen_is_controlled_on_connect() {
        let dir = TempDir::new("never-chosen");
        let (harness, state) = never_chosen_harness(&dir);

        assert_eq!(take_control_calls(&state), ["start", "show"]);
        assert!(harness.kept_view().is_controlled);
    }

    #[test]
    fn control_by_default_sets_no_setting() {
        let dir = TempDir::new("never-chosen-settings");
        let (mut harness, state) = never_chosen_harness(&dir);
        assert_eq!(state.lock().unwrap().starts, 1);

        harness.worker.finish();

        assert_eq!(state.lock().unwrap().applied, []);
        assert_eq!(fs::read_to_string(&harness.path).unwrap(), "");
    }

    #[test]
    fn keyboard_on_its_memory_is_never_taken() {
        let dir = TempDir::new("on-its-memory");
        let (mut harness, state) = apex_harness(&dir, Source::Device, true);

        harness.steelseries_gg_exits();
        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(2));
        for (second, session) in [(3, SessionState::Asleep), (4, SessionState::Active)] {
            let command = Command::SetSession(session);
            harness.commands.send(command).unwrap();
            harness.turn_at(Duration::from_secs(second));
        }

        assert_eq!(counts(&state)[..2], [0, 0]);
        assert!(!is_controlled(&harness));
    }

    #[test]
    fn never_chosen_waits_while_its_vendor_app_runs() {
        let dir = TempDir::new("never-chosen-waits");

        let (harness, state) = apex_harness(&dir, Source::Unchosen, true);

        assert_eq!(counts(&state), [0, 0, 0], "nor is its saved light shown");
        assert!(!is_controlled(&harness));
    }

    #[test]
    fn never_chosen_starts_when_the_vendor_app_ends() {
        let dir = TempDir::new("never-chosen-starts");
        let (mut harness, state) = apex_harness(&dir, Source::Unchosen, true);

        harness.steelseries_gg_exits();
        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(1));

        assert_eq!(counts(&state), [1, 0, 0]);
        assert!(is_controlled(&harness));
    }

    #[test]
    fn never_chosen_is_left_alone_when_choices_were_lost() {
        let dir = TempDir::new("choices-lost");
        let (mut harness, state) = never_chosen_harness_with(&dir, true);

        harness.turn_at(LATE_VENDOR_CHECK);

        assert_eq!(state.lock().unwrap().starts, 0);
        assert!(!harness.kept_view().is_controlled);
    }

    /// The page says that the keyboard has the color chosen there.
    #[test]
    fn saved_light_is_sent_when_choices_were_lost() {
        let dir = TempDir::new("choices-lost-light");
        let (mut harness, state) = apex_harness(&dir, Source::Unchosen, true);
        assert_eq!(state.lock().unwrap().applied, []);
        harness.worker.set_control_configs(BTreeMap::new(), true);

        harness.steelseries_gg_exits();
        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(1));

        let color = RgbColor::new(0x11, 0x22, 0x33);
        let light = Setting::Lighting(Lighting::Static(color));
        assert_eq!(state.lock().unwrap().applied, [light]);
        assert_eq!(counts(&state)[0], 0);
    }

    /// `csrss.exe` always runs, and only an administrator may wait for it.
    #[cfg(windows)]
    #[test]
    fn vendor_app_of_a_controlled_keyboard_counts_when_it_cannot_be_waited_for() {
        for app in [VendorApp::SteelSeriesGg, VendorApp::CorsairIcue] {
            let running = running_apps(&[(&["csrss.exe"], app)]);

            assert_eq!(running.len(), 1, "{app:?}");
        }
    }

    #[test]
    fn light_picked_while_held_back_is_the_one_after_the_vendor_app() {
        let dir = TempDir::new("picked-held-back");
        let (mut harness, state) = apex_harness(&dir, Source::Unchosen, true);
        let red = RgbColor::new(0xFF, 0, 0);
        let config = ControlConfig {
            color: red,
            ..ControlConfig::default()
        };
        let setting = Setting::Lighting(Lighting::Static(red));
        for command in [
            Command::SetControl(OLED_KEY, config),
            Command::Apply(OLED_KEY, setting),
        ] {
            harness.commands.send(command).unwrap();
        }
        harness.turn_at(Duration::from_secs(1));
        assert_eq!(state.lock().unwrap().applied, [setting]);

        harness.steelseries_gg_exits();
        harness.turn_at(Duration::from_secs(2));
        harness.turn_at(Duration::from_secs(2));

        assert_eq!(state.lock().unwrap().frames, [LightFrame::filled(red)]);
    }

    /// The saved light would be painted over the one of the other program.
    #[test]
    fn never_chosen_gives_back_when_the_vendor_app_comes() {
        let dir = TempDir::new("never-chosen-gives-back");
        let (mut harness, state) = apex_harness(&dir, Source::Unchosen, false);
        assert_eq!(counts(&state), [1, 0, 0]);

        harness.steelseries_gg.store(true, Ordering::SeqCst);
        harness.commands.send(Command::WindowShown).unwrap();
        harness.turn_at(Duration::from_secs(1));
        harness.turn_at(Duration::from_secs(1));

        assert_eq!(counts(&state), [1, 1, 0]);
        assert!(!is_controlled(&harness));
    }

    #[test]
    fn chosen_app_runs_beside_the_vendor_app() {
        let dir = TempDir::new("chosen-beside");

        let (harness, state) = apex_harness(&dir, Source::App, true);

        assert_eq!(counts(&state), [1, 0, 0]);
        assert!(is_controlled(&harness));
    }

    #[test]
    fn never_chosen_keyboard_of_lights_sleeps_without_a_deadline() {
        let dir = TempDir::new("never-chosen-sleeps");
        let (mut harness, state) = apex_harness(&dir, Source::Unchosen, false);
        harness.turn_at(LATE_VENDOR_CHECK);

        assert_eq!(harness.worker.slots[0].work_wakes_at(), None);
        assert_eq!(harness.worker.next_deadline(), None);
        assert_eq!(counts(&state), [1, 0, 0]);
    }

    #[test]
    fn vendor_app_that_starts_after_us_is_found_by_one_late_check() {
        let dir = TempDir::new("late-check");
        let (mut harness, state) = apex_harness(&dir, Source::Unchosen, false);
        let due = harness.start + LATE_VENDOR_CHECK;
        assert_eq!(harness.worker.next_deadline(), Some(due));
        harness.steelseries_gg.store(true, Ordering::SeqCst);

        harness.turn_at(LATE_VENDOR_CHECK / 2);
        assert_eq!(counts(&state), [1, 0, 0]);
        harness.turn_at(LATE_VENDOR_CHECK);

        assert_eq!(counts(&state), [1, 1, 0]);
        assert_eq!(harness.worker.next_deadline(), None, "it is used up");
    }

    #[test]
    fn chosen_keyboard_needs_no_late_check() {
        for source in [Source::App, Source::Device] {
            let dir = TempDir::new("no-late-check");
            let (mut harness, _) = apex_harness(&dir, source, false);
            let checks = harness.g_hub_checks();

            assert_eq!(harness.worker.next_deadline(), None, "{source:?}");
            harness.turn_at(LATE_VENDOR_CHECK);

            assert_eq!(harness.g_hub_checks(), checks, "{source:?}");
        }
    }
}
