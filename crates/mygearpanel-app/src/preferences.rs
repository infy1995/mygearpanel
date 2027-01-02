//! The options of the app itself, as opposed to the settings of a device.
//!
//! They live in a small text file, `%APPDATA%\MyGearPanel\app.ini`, one
//! `key = value` per line:
//!
//! ```text
//! close_to_tray = true
//! start_with_windows = true
//! taskbar.046d:40a9 = false
//! last_colors = #1ec8ff #7a00ff
//! gradient = across 0:#ffdc3c 100:#aa0014
//! own_gradient = across 0:#ffdc3c 100:#aa0014
//! ```
//!
//! The first profile of a keyboard that MyGearPanel controls has the lines
//! `control.<vid:pid>.<field>`, the others `control.<vid:pid>.p2.<field>`;
//! `control.<vid:pid>.profile = 2` says which one is in force, if not the
//! first. `control.<vid:pid>.enabled` says whether MyGearPanel controls it, and is missing as long as
//! the user did not choose. `choices_lost = true` stays from the start on at which this file was
//! damaged or could not be read, or `settings.ini` was: a keyboard without that choice works
//! from its own memory then, because the user may have said so.
//!
//! `taskbar.<vid:pid> = false` is written only for devices whose widget is
//! hidden, `low_battery.<vid:pid> = 15` only for those whose battery is low at
//! another level than usual, `charged.<vid:pid> = 80` (or `off`) only for those
//! of which the user is not told when they are full. `last_colors` are the colors that the user chose
//! last, newest first; `gradient` is the blend of colors used last and `own_gradient` the last
//! one that is no theme ([`crate::gradient`]). Blank lines and `#` comments are skipped; any other line this
//! version does not understand is kept and written back, so a newer
//! version's options survive. Reading never fails: a missing file gives the
//! defaults, a damaged one the lines that can be read ([`crate::data_file`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use mygearpanel_core::{Lighting, PartId, RgbColor, Shortcut};
use mygearpanel_ui::widget::LOW_BATTERY_PERCENT;

use crate::charged::ChargeNotice;
use crate::color_picker::is_ready_color;
use crate::control::{ControlChange, ControlConfig, Source};
use crate::data_file::{DataFile, FileProblem, Loaded, SAVE_RETRY_PAUSES, app_data_file};
use crate::effects::{EdgeLight, LightEffect, parse_color};
use crate::gradient::Gradient;
use crate::indicators::Indicators;
use crate::key_actions::{KeyAction, action_text, parse_action};
use crate::oled::{OledConfig, OledInterval, OledMetric};
use crate::profiles::{ControlProfiles, MAX_PROFILES};
use crate::settings_store::{DeviceKey, SettingsStore};

const CLOSE_TO_TRAY_KEY: &str = "close_to_tray";
const START_WITH_WINDOWS_KEY: &str = "start_with_windows";
const CHOICES_LOST_KEY: &str = "choices_lost";
const TASKBAR_PREFIX: &str = "taskbar.";
const LOW_BATTERY_PREFIX: &str = "low_battery.";
const CHARGED_PREFIX: &str = "charged.";
const OLED_PREFIX: &str = "oled.";
const CONTROL_PREFIX: &str = "control.";
const LAST_COLORS_KEY: &str = "last_colors";
const GRADIENT_KEY: &str = "gradient";
const OWN_GRADIENT_KEY: &str = "own_gradient";

/// How many of the colors used last are kept.
pub(crate) const MAX_LAST_COLORS: usize = 7;

/// The options of the app.
///
/// # Examples
///
/// ```
/// use mygearpanel_app::preferences::Preferences;
/// use mygearpanel_app::settings_store::DeviceKey;
///
/// let mouse = DeviceKey::new(0x046D, 0x40A9);
/// let mut preferences = Preferences::default();
/// assert!(preferences.close_to_tray);
/// assert!(preferences.start_with_windows);
/// assert!(preferences.show_on_taskbar(mouse));
///
/// preferences.set_show_on_taskbar(mouse, false);
///
/// assert!(!preferences.show_on_taskbar(mouse));
/// assert_eq!(Preferences::parse(&preferences.to_text()), preferences);
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct Preferences {
    /// Closing the window keeps the app running in the background.
    pub close_to_tray: bool,
    /// The app starts, hidden, when the user signs in to Windows.
    pub start_with_windows: bool,
    /// Devices whose taskbar widget the user switched off.
    hidden_widgets: BTreeSet<DeviceKey>,
    /// The low battery level of devices for which the user chose one.
    low_battery: BTreeMap<DeviceKey, u8>,
    /// When the user is told that a device is charged, if not when it is full.
    charge_notices: BTreeMap<DeviceKey, ChargeNotice>,
    /// Per-device OLED live display settings.
    oled: BTreeMap<DeviceKey, OledConfig>,
    /// Who controls the keyboards, and how MyGearPanel does it.
    control: BTreeMap<DeviceKey, ControlProfiles>,
    /// The colors used last, newest first ([`remember_color`]); one list for
    /// all devices.
    pub last_colors: Vec<RgbColor>,
    /// The blend of colors used last; one for all devices.
    pub gradient: Gradient,
    /// The last blend that is no theme, which the user made; one for all devices.
    pub own_gradient: Option<Gradient>,
    /// Lines this version does not understand, kept as they were read.
    unknown_lines: Vec<String>,
    /// Whether choices about the keyboards were lost with a file that was damaged or could not be
    /// read, now or at an earlier start.
    are_choices_lost: bool,
}

/// Returns how `notice` is written in the file.
const fn notice_value(notice: ChargeNotice) -> &'static str {
    match notice {
        ChargeNotice::Off => "off",
        ChargeNotice::At80 => "80",
        ChargeNotice::Full => "full",
    }
}

/// Without the lines that were not understood: one may be a macro, which is
/// what the user typed.
impl fmt::Debug for Preferences {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            close_to_tray,
            start_with_windows,
            hidden_widgets,
            low_battery,
            charge_notices,
            oled,
            control,
            last_colors,
            gradient,
            own_gradient,
            unknown_lines,
            are_choices_lost,
        } = self;
        f.debug_struct("Preferences")
            .field("close_to_tray", close_to_tray)
            .field("start_with_windows", start_with_windows)
            .field("hidden_widgets", hidden_widgets)
            .field("low_battery", low_battery)
            .field("charge_notices", charge_notices)
            .field("oled", oled)
            .field("control", control)
            .field("last_colors", last_colors)
            .field("gradient", gradient)
            .field("own_gradient", own_gradient)
            .field("unknown_lines", &unknown_lines.len())
            .field("are_choices_lost", are_choices_lost)
            .finish()
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            start_with_windows: true,
            hidden_widgets: BTreeSet::new(),
            low_battery: BTreeMap::new(),
            charge_notices: BTreeMap::new(),
            oled: BTreeMap::new(),
            control: BTreeMap::new(),
            last_colors: Vec::new(),
            gradient: Gradient::default(),
            own_gradient: None,
            unknown_lines: Vec::new(),
            are_choices_lost: false,
        }
    }
}

impl Preferences {
    /// Returns the path of the file, `%APPDATA%\MyGearPanel\app.ini`, or `None`
    /// if `APPDATA` is not set or empty.
    #[must_use]
    pub fn default_path() -> Option<PathBuf> {
        app_data_file("app.ini")
    }

    /// Loads the file. A missing or unreadable file gives the defaults, a
    /// damaged one what its other lines say.
    ///
    /// When a file is there but does not tell whether the app starts with
    /// Windows, `starts_now` does: it returns whether the app is registered,
    /// so the user's choice stays as it is.
    #[must_use]
    pub fn load(path: &Path, starts_now: impl FnOnce() -> bool) -> Loaded<Self> {
        let loaded = DataFile::read(path);
        let mut preferences = Self::default();
        let exists = loaded.problem.is_some() || path.exists();
        if exists {
            preferences.start_with_windows = starts_now();
        }
        // The app never writes an empty file.
        let empty = exists && loaded.problem.is_none() && loaded.content.trim().is_empty();
        let (preferences, damaged) = preferences.with_text(&loaded.content);
        let mut loaded = loaded.map(|_| preferences);
        if empty {
            loaded.set_problem(FileProblem::Damaged, "it is empty");
        }
        for line in damaged {
            loaded.set_problem(FileProblem::Damaged, &format!("{line:?} is not understood"));
        }
        loaded.content.are_choices_lost |= loaded.problem.is_some();
        loaded
    }
    /// Writes the file atomically, the same way the device settings are
    /// written. The folder is created if it does not exist.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the folder or file cannot be written.
    pub fn save(&self, file: &mut DataFile) -> io::Result<()> {
        file.write(&self.to_text())
    }

    /// Reads the file text. Never fails: damaged lines are left out, and
    /// lines of a newer version are kept in order and written back by
    /// [`to_text`](Self::to_text). A later `close_to_tray` or `taskbar.` line
    /// overrides an earlier one.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        Self::default().with_text(text).0
    }

    /// Returns these preferences changed by the lines of `text`, and the
    /// lines that are damaged.
    fn with_text(mut self, text: &str) -> (Self, Vec<String>) {
        let mut damaged = Vec::new();
        let mut control = BTreeMap::new();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || self.apply(trimmed, &mut control) {
                continue;
            }
            if is_damaged(trimmed) {
                damaged.push(trimmed.to_owned());
            } else {
                // The user chose something, but nobody knows what.
                self.are_choices_lost |= is_about_choice(trimmed);
                self.unknown_lines.push(line.to_owned());
            }
        }
        // An older version wrote no line for it.
        if self.own_gradient.is_none() && !self.gradient.is_theme() {
            self.own_gradient = Some(self.gradient.clone());
        }
        let control = control.into_iter();
        self.control
            .extend(control.map(|(device, read)| (device, read.finish())));
        (self, damaged)
    }
    /// Applies one `key = value` line; `false` if it is not understood. What
    /// is said of the keyboards goes to `control` until every line is read.
    fn apply(&mut self, line: &str, control: &mut BTreeMap<DeviceKey, ReadProfiles>) -> bool {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        let (key, value) = (key.trim(), value.trim());
        if let Some(rest) = key.strip_prefix(OLED_PREFIX) {
            return self.apply_oled(rest, value);
        }
        if let Some(rest) = key.strip_prefix(CONTROL_PREFIX) {
            return apply_control(control, rest, value).is_some();
        }
        if key == LAST_COLORS_KEY {
            self.last_colors = parse_last_colors(value);
            return true;
        }
        if key == GRADIENT_KEY {
            let Ok(gradient) = value.parse() else {
                return false;
            };
            self.gradient = gradient;
            return true;
        }
        if key == OWN_GRADIENT_KEY {
            let Ok(gradient) = value.parse() else {
                return false;
            };
            self.own_gradient = Some(gradient);
            return true;
        }
        if let Some(device) = key.strip_prefix(LOW_BATTERY_PREFIX) {
            let percent = value.parse().ok().filter(|percent| *percent <= 100);
            let Some((device, percent)) = device.parse().ok().zip(percent) else {
                return false;
            };
            self.set_low_battery(device, percent);
            return true;
        }
        if let Some(device) = key.strip_prefix(CHARGED_PREFIX) {
            let mut notices = ChargeNotice::ALL.into_iter();
            let notice = notices.find(|&notice| notice_value(notice) == value);
            let Some((device, notice)) = device.parse().ok().zip(notice) else {
                return false;
            };
            self.set_charge_notice(device, notice);
            return true;
        }
        let Some(on) = parse_bool(value) else {
            return false;
        };
        if key == CHOICES_LOST_KEY {
            self.are_choices_lost = on;
            return true;
        }
        if key == CLOSE_TO_TRAY_KEY {
            self.close_to_tray = on;
            return true;
        }
        if key == START_WITH_WINDOWS_KEY {
            self.start_with_windows = on;
            return true;
        }
        let Some(device) = key
            .strip_prefix(TASKBAR_PREFIX)
            .and_then(|text| text.parse::<DeviceKey>().ok())
        else {
            return false;
        };
        self.set_show_on_taskbar(device, on);
        true
    }

    /// Applies one `oled.<vid:pid>.<field> = <value>` entry.
    fn apply_oled(&mut self, rest: &str, value: &str) -> bool {
        let Some((device_text, field)) = rest.split_once('.') else {
            return false;
        };
        let Ok(device) = device_text.parse::<DeviceKey>() else {
            return false;
        };
        match field {
            "enabled" => {
                let Some(enabled) = parse_bool(value) else {
                    return false;
                };
                self.oled.entry(device).or_default().enabled = enabled;
                true
            }
            "interval_ms" => {
                let Some(interval) = value
                    .parse::<u64>()
                    .ok()
                    .and_then(OledInterval::from_millis)
                else {
                    return false;
                };
                self.oled.entry(device).or_default().interval = interval;
                true
            }
            "metrics" => {
                if value.is_empty() {
                    self.oled.entry(device).or_default().set_metrics([]);
                    return true;
                }
                let mut parsed = Vec::new();
                for token in value.split(',').map(str::trim).filter(|t| !t.is_empty()) {
                    let Ok(metric) = token.parse::<OledMetric>() else {
                        return false;
                    };
                    parsed.push(metric);
                }
                self.oled.entry(device).or_default().set_metrics(parsed);
                true
            }
            _ => false,
        }
    }

    /// Renders the file text: `close_to_tray`, `start_with_windows`, the
    /// hidden devices, the low battery levels and the charge notices sorted, per-device OLED and control settings sorted,
    /// then the lines that were not understood.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "{CLOSE_TO_TRAY_KEY} = {}\n{START_WITH_WINDOWS_KEY} = {}\n",
            self.close_to_tray, self.start_with_windows
        );
        for device in &self.hidden_widgets {
            // Writing to a `String` cannot fail.
            let _ = writeln!(text, "{TASKBAR_PREFIX}{device} = false");
        }
        for (device, percent) in &self.low_battery {
            let _ = writeln!(text, "{LOW_BATTERY_PREFIX}{device} = {percent}");
        }
        for (device, notice) in &self.charge_notices {
            let _ = writeln!(text, "{CHARGED_PREFIX}{device} = {}", notice_value(*notice));
        }
        for (device, config) in &self.oled {
            let _ = writeln!(text, "{OLED_PREFIX}{device}.enabled = {}", config.enabled);
            let _ = writeln!(
                text,
                "{OLED_PREFIX}{device}.interval_ms = {}",
                config.interval.as_millis()
            );
            let metrics: Vec<&str> = config.metrics().iter().map(|m| m.as_key()).collect();
            let _ = writeln!(
                text,
                "{OLED_PREFIX}{device}.metrics = {}",
                metrics.join(",")
            );
        }
        if self.are_choices_lost {
            let _ = writeln!(text, "{CHOICES_LOST_KEY} = true");
        }
        for (device, profiles) in &self.control {
            let start = profile_start(*device, 1);
            // Without the line nobody chose, also for a version that did not know that.
            if profiles.source() != Source::Unchosen {
                let is_app = profiles.source() == Source::App;
                let _ = writeln!(text, "{start}.enabled = {is_app}");
            }
            if profiles.active() > 0 {
                let _ = writeln!(text, "{start}.profile = {}", profiles.active() + 1);
            }
            if let [only] = profiles.all()
                && profiles.source() != Source::Unchosen
                && *only == ControlConfig::default().with(ControlChange::Source(only.source))
            {
                // The choice alone: all that a mouse has.
                continue;
            }
            for (number, config) in (1..).zip(profiles.all()) {
                write_profile(&mut text, &profile_start(*device, number), config);
            }
        }
        if !self.last_colors.is_empty() {
            let colors: Vec<String> = self.last_colors.iter().map(ToString::to_string).collect();
            let _ = writeln!(text, "{LAST_COLORS_KEY} = {}", colors.join(" "));
        }
        if self.gradient != Gradient::default() {
            let _ = writeln!(text, "{GRADIENT_KEY} = {}", self.gradient);
        }
        if let Some(own) = &self.own_gradient {
            let _ = writeln!(text, "{OWN_GRADIENT_KEY} = {own}");
        }
        for line in &self.unknown_lines {
            text.push_str(line);
            text.push('\n');
        }
        text
    }

    /// Returns the OLED configuration of `device` (default: off).
    #[must_use]
    pub fn oled_config(&self, device: DeviceKey) -> OledConfig {
        self.oled.get(&device).cloned().unwrap_or_default()
    }

    /// Saves the OLED configuration of `device`.
    pub fn set_oled_config(&mut self, device: DeviceKey, config: OledConfig) {
        self.oled.insert(device, config);
    }

    /// Returns every stored per-device OLED configuration.
    #[must_use]
    pub const fn oled_configs(&self) -> &BTreeMap<DeviceKey, OledConfig> {
        &self.oled
    }

    /// Returns who controls `device` (default: never chosen) and how MyGearPanel does it,
    /// from the profile in force.
    #[must_use]
    pub fn control_config(&self, device: DeviceKey) -> ControlConfig {
        let profiles = self.control.get(&device);
        ControlConfig {
            source: self.control_source(device),
            ..profiles.map_or_else(ControlConfig::default, ControlProfiles::current)
        }
    }

    /// Returns who controls `device`, as the user chose it: its own memory if that choice may be
    /// [lost](Self::are_choices_lost).
    #[must_use]
    pub fn control_source(&self, device: DeviceKey) -> Source {
        self.stored_source(device)
            .or_memory_if(self.are_choices_lost)
    }

    /// Returns who controls `device`, as it is stored: never chosen also if that choice may be
    /// [lost](Self::are_choices_lost).
    pub(crate) fn stored_source(&self, device: DeviceKey) -> Source {
        let profiles = self.control.get(&device);
        profiles.map_or_default(ControlProfiles::source)
    }

    /// Returns whether choices about the keyboards were lost with a file that was damaged or could
    /// not be read, now or at an earlier start.
    #[must_use]
    pub const fn are_choices_lost(&self) -> bool {
        self.are_choices_lost
    }

    /// Follows the light saved in `settings` for each keyboard without an
    /// entry here, and remembers it if the `settings` were damaged or could not be read.
    ///
    /// The former comes out the same at every start, so nobody has to save it.
    pub fn start_sources(&mut self, settings: &Loaded<SettingsStore>) {
        self.are_choices_lost |= settings.problem.is_some();
        for (device, light) in settings.content.saved_lights() {
            if !self.control.contains_key(&device) {
                self.follow_light(device, light);
            }
        }
    }

    /// Takes over the `light` that the user chose for `device` without the control, if they never
    /// chose who controls it: its color becomes the one of the profile in force, and the light of
    /// its own memory means that memory.
    pub(crate) fn follow_light(&mut self, device: DeviceKey, light: Lighting) {
        // As stored: one whose choice may be lost is not chosen either.
        let profiles = self.control.get(&device);
        let config = profiles.map_or_else(ControlConfig::default, ControlProfiles::current);
        if config.source != Source::Unchosen {
            return;
        }
        let change = match light {
            Lighting::Static(color) => ControlChange::Color(color),
            Lighting::Onboard => ControlChange::Source(Source::Device),
        };
        self.set_control_config(device, config.with(change));
    }

    /// Saves who controls `device` and how MyGearPanel does it, in the profile in
    /// force.
    pub fn set_control_config(&mut self, device: DeviceKey, config: ControlConfig) {
        self.control.entry(device).or_default().set_current(config);
    }

    /// Returns for every device with stored choices those in force, each with its source as it is
    /// stored: what a [lost](Self::are_choices_lost) one means, the worker decides.
    #[must_use]
    pub fn control_configs(&self) -> BTreeMap<DeviceKey, ControlConfig> {
        let devices = self.control.keys();
        devices
            .map(|&device| {
                let source = self.stored_source(device);
                let config = self.control_config(device);
                (device, ControlConfig { source, ..config })
            })
            .collect()
    }

    /// Returns the profiles of `device`.
    #[must_use]
    pub fn control_profiles(&self, device: DeviceKey) -> ControlProfiles {
        let profiles = self.control.get(&device).cloned().unwrap_or_default();
        profiles.with_source(self.control_source(device))
    }

    /// Saves the profiles of `device`.
    pub fn set_control_profiles(&mut self, device: DeviceKey, profiles: ControlProfiles) {
        self.control.insert(device, profiles);
    }

    /// Deletes the profile in force of `device`, with the kept lines that are
    /// about it: one may be a damaged macro, which is what the user typed.
    /// Those of the profiles after it get their new numbers. Returns `false`
    /// if it is the only profile.
    pub fn delete_control_profile(&mut self, device: DeviceKey) -> bool {
        let mut profiles = self.control_profiles(device);
        let deleted = profiles.active() + 1;
        if !profiles.delete() {
            return false;
        }
        self.control.insert(device, profiles);
        self.unknown_lines.retain_mut(|line| {
            let Some((number, entry)) = split_profile_line(line, device) else {
                return true;
            };
            if number > deleted {
                let start = profile_start(device, number - 1);
                *line = format!("{start}.{entry}");
            }
            number != deleted
        });
        true
    }

    /// Whether `device` gets a widget on the taskbar (on unless switched
    /// off).
    #[must_use]
    pub fn show_on_taskbar(&self, device: DeviceKey) -> bool {
        !self.hidden_widgets.contains(&device)
    }

    /// Switches the taskbar widget of `device` on or off.
    pub fn set_show_on_taskbar(&mut self, device: DeviceKey, on: bool) {
        if on {
            self.hidden_widgets.remove(&device);
        } else {
            self.hidden_widgets.insert(device);
        }
    }

    /// Returns the level in percent from which down the battery of `device`
    /// is low ([`LOW_BATTERY_PERCENT`] unless the user chose another one).
    #[must_use]
    pub fn low_battery(&self, device: DeviceKey) -> u8 {
        let chosen = self.low_battery.get(&device).copied();
        chosen.unwrap_or(LOW_BATTERY_PERCENT)
    }

    /// Sets the level in percent from which down the battery of `device` is
    /// low.
    pub fn set_low_battery(&mut self, device: DeviceKey, percent: u8) {
        if percent == LOW_BATTERY_PERCENT {
            self.low_battery.remove(&device);
        } else {
            self.low_battery.insert(device, percent);
        }
    }

    /// Returns when the user is told that `device` is charged (default: when it is
    /// full).
    #[must_use]
    pub fn charge_notice(&self, device: DeviceKey) -> ChargeNotice {
        self.charge_notices
            .get(&device)
            .copied()
            .unwrap_or_default()
    }

    /// Sets when the user is told that `device` is charged.
    pub fn set_charge_notice(&mut self, device: DeviceKey, notice: ChargeNotice) {
        if notice == ChargeNotice::default() {
            self.charge_notices.remove(&device);
        } else {
            self.charge_notices.insert(device, notice);
        }
    }
}

/// Puts `color` first among the colors used last, unless it is a ready color
/// or black (the light off). One that is already there keeps its place, so
/// none moves under the pointer. Returns whether the list changed.
pub fn remember_color(colors: &mut Vec<RgbColor>, color: RgbColor) -> bool {
    if !belongs_to_last_colors(colors, color) {
        return false;
    }
    colors.insert(0, color);
    colors.truncate(MAX_LAST_COLORS);
    true
}

/// Tells whether `color` is one to add to the colors used last.
fn belongs_to_last_colors(colors: &[RgbColor], color: RgbColor) -> bool {
    !is_ready_color(color) && !colors.contains(&color)
}

/// Reads the colors used last: `#1ec8ff #102030`, newest first. An entry that
/// is no such color is left out, so the others are not lost with it.
fn parse_last_colors(text: &str) -> Vec<RgbColor> {
    let mut colors = Vec::new();
    for color in text.split_whitespace().filter_map(parse_color) {
        if belongs_to_last_colors(&colors, color) {
            colors.push(color);
        }
    }
    colors.truncate(MAX_LAST_COLORS);
    colors
}

/// What the lines read so far say of one keyboard.
#[derive(Debug, Clone, Default)]
struct ReadProfiles {
    source: Source,
    /// The number of the profile in force.
    chosen: Option<usize>,
    /// The profiles by their number, from 1.
    profiles: BTreeMap<usize, ControlConfig>,
}

impl ReadProfiles {
    /// Returns the profiles without the gaps that a line removed by hand
    /// leaves. A chosen one that is not there gives way to the last one.
    fn finish(mut self) -> ControlProfiles {
        self.profiles.entry(1).or_default();
        let chosen = self.chosen.unwrap_or(1);
        let active = self.profiles.keys().position(|&number| number == chosen);
        ControlProfiles::new(
            self.source,
            active.unwrap_or(usize::MAX),
            self.profiles.into_values().collect(),
        )
    }
}

/// Starts the thread that writes preferences to `file`, so the UI never
/// waits for the disk.
///
/// It writes what arrives at `receiver`, skipping what a newer one already
/// replaced. It ends, after the last write, once the sender is dropped. A
/// failed write goes to stderr and is tried again a few times and at the end;
/// when no try is left, `failed` is told.
///
/// # Errors
///
/// Returns the I/O error if the thread cannot be started.
pub fn spawn_saver(
    mut file: DataFile,
    receiver: Receiver<Preferences>,
    failed: impl Fn(io::ErrorKind) + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("preferences".to_owned())
        .spawn(move || save_all(&mut file, &receiver, failed, &SAVE_RETRY_PAUSES))
}

/// Writes to `file` what arrives at `receiver`, until the sender is dropped (see
/// [`spawn_saver`]). `pauses` are the times until a failed write is tried again.
fn save_all(
    file: &mut DataFile,
    receiver: &Receiver<Preferences>,
    failed: impl Fn(io::ErrorKind),
    pauses: &[Duration],
) {
    // The preferences that could not be written, and how often that failed.
    let mut unsaved: Option<(Preferences, usize)> = None;
    loop {
        let pause = unsaved
            .as_ref()
            .and_then(|(_, tries)| pauses.get(tries - 1));
        let next = match pause {
            Some(&pause) => receiver.recv_timeout(pause),
            None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let is_last = next == Err(RecvTimeoutError::Disconnected);
        let (newest, failures) = match (next, unsaved.take()) {
            (Ok(first), _) => (receiver.try_iter().last().unwrap_or(first), 0),
            (Err(_), Some(unsaved)) => unsaved,
            (Err(_), None) => return,
        };
        if let Err(err) = newest.save(file) {
            eprintln!("error: cannot save {}: {err}", file.path().display());
            if is_last || failures == pauses.len() {
                failed(err.kind());
            }
            unsaved = Some((newest, failures + 1));
        }
        if is_last {
            return;
        }
    }
}

/// Whether a line that was not understood is damaged, not one of a newer
/// version: it is no `key = value`, or a switch that is neither on nor off.
fn is_damaged(line: &str) -> bool {
    line.split_once('=')
        .is_none_or(|(key, _)| [CLOSE_TO_TRAY_KEY, START_WITH_WINDOWS_KEY].contains(&key.trim()))
}

/// Whether `line`, which was not understood, tells who controls a keyboard or that this was lost.
fn is_about_choice(line: &str) -> bool {
    let key = line.split_once('=').map_or(line, |(key, _)| key).trim();
    let field = key
        .strip_prefix(CONTROL_PREFIX)
        .and_then(|rest| rest.split_once('.'));
    key == CHOICES_LOST_KEY || field.is_some_and(|(_, field)| field == "enabled")
}

/// Applies one `control.<vid:pid>.<field> = <value>` entry; `None` if it is
/// not understood.
fn apply_control(
    control: &mut BTreeMap<DeviceKey, ReadProfiles>,
    rest: &str,
    value: &str,
) -> Option<()> {
    let (device, field) = rest.split_once('.')?;
    let device = device.parse::<DeviceKey>().ok()?;
    // An entry that is not understood must not leave a profile behind.
    let mut read = control.get(&device).cloned().unwrap_or_default();
    match field {
        "enabled" if parse_bool(value)? => read.source = Source::App,
        "enabled" => read.source = Source::Device,
        "profile" => read.chosen = Some(value.parse().ok()?),
        _ => {
            let (number, field) = field
                .split_once('.')
                .and_then(|(profile, field)| Some((parse_profile_number(profile)?, field)))
                .unwrap_or((1, field));
            apply_profile(read.profiles.entry(number).or_default(), field, value)?;
        }
    }
    control.insert(device, read);
    Some(())
}

/// Applies one field of a profile; `None` if it is not understood.
fn apply_profile(config: &mut ControlConfig, field: &str, value: &str) -> Option<()> {
    match field {
        "color" => config.color = parse_color(value)?,
        "colors" => config.colors = parse_part_colors(value),
        "effect" => config.effect = value.parse().ok()?,
        "effect_all" => config.edge = value.parse().ok()?,
        "indicators" => config.indicators = value.parse().ok()?,
        "wheel" => config.wheel = value.parse().ok()?,
        "keys" => config.keys = parse_keys(value),
        "shortcuts" => config.shortcuts = parse_shortcuts(value)?,
        _ => {
            let part = field.strip_prefix("macro.")?.parse().ok()?;
            config.macros.insert(PartId(part), value.parse().ok()?);
        }
    }
    Some(())
}

/// Reads the number of a profile after the first: `p2`.
fn parse_profile_number(text: &str) -> Option<usize> {
    let number = text.strip_prefix('p')?.parse().ok()?;
    (2..=MAX_PROFILES).contains(&number).then_some(number)
}

/// Returns what the lines of a profile of `device` start with; the first one
/// has no number.
fn profile_start(device: DeviceKey, number: usize) -> String {
    if number == 1 {
        format!("{CONTROL_PREFIX}{device}")
    } else {
        format!("{CONTROL_PREFIX}{device}.p{number}")
    }
}

/// Returns the number of the profile of `device` that `line` is about, and
/// the line without its start. `None` for a line of another device or of no
/// profile.
fn split_profile_line(line: &str, device: DeviceKey) -> Option<(usize, &str)> {
    let (of, entry) = line.trim().strip_prefix(CONTROL_PREFIX)?.split_once('.')?;
    if of.parse() != Ok(device) {
        return None;
    }
    let field = entry.split_once('=')?.0.trim();
    match field.split_once('.') {
        None => (!["enabled", "profile"].contains(&field)).then_some((1, entry)),
        Some(("macro", _)) => Some((1, entry)),
        Some((profile, _)) => {
            let (_, entry) = entry.split_once('.')?;
            Some((parse_profile_number(profile)?, entry))
        }
    }
}

/// Writes the choices of one profile to `text`, a line each after `start`.
fn write_profile(text: &mut String, start: &str, config: &ControlConfig) {
    // Writing to a `String` cannot fail.
    let _ = writeln!(text, "{start}.color = {}", config.color);
    if !config.colors.is_empty() {
        let colors: Vec<String> = config
            .colors
            .iter()
            .map(|(part, color)| format!("{}:{color}", part.0))
            .collect();
        let _ = writeln!(text, "{start}.colors = {}", colors.join(" "));
    }
    if config.effect != LightEffect::default() {
        let _ = writeln!(text, "{start}.effect = {}", config.effect);
    }
    if config.edge != EdgeLight::Own {
        // An older version reads "true", and keeps the line of a rainbow.
        let _ = writeln!(text, "{start}.effect_all = {}", config.edge.as_key());
    }
    if config.indicators != Indicators::default() {
        let _ = writeln!(text, "{start}.indicators = {}", config.indicators);
    }
    let _ = writeln!(text, "{start}.wheel = {}", config.wheel.as_key());
    if !config.keys.is_empty() {
        let keys: Vec<String> = config
            .keys
            .iter()
            .map(|(part, &action)| format!("{}:{}", part.0, action_text(action)))
            .collect();
        let _ = writeln!(text, "{start}.keys = {}", keys.join(" "));
    }
    for (part, recorded) in &config.macros {
        let _ = writeln!(text, "{start}.macro.{} = {recorded}", part.0);
    }
    let shortcuts: Vec<&str> = config
        .shortcuts
        .iter()
        .map(|&shortcut| shortcut_key(shortcut))
        .collect();
    let _ = writeln!(text, "{start}.shortcuts = {}", shortcuts.join(" "));
}

/// Reads what keys do: `131:nothing 132:key:ctrl+43`. An entry it does not
/// understand is left out, so the others are not lost with it.
fn parse_keys(text: &str) -> BTreeMap<PartId, KeyAction> {
    text.split_whitespace()
        .filter_map(|entry| {
            let (part, action) = entry.split_once(':')?;
            Some((PartId(part.parse().ok()?), parse_action(action)?))
        })
        .collect()
}

const fn shortcut_key(shortcut: Shortcut) -> &'static str {
    match shortcut {
        Shortcut::WindowsKey => "win",
        Shortcut::AltTab => "alt_tab",
        Shortcut::AltF4 => "alt_f4",
        Shortcut::ShiftTab => "shift_tab",
    }
}

/// Reads the shortcuts that the lock is for: `win alt_tab`, or nothing.
fn parse_shortcuts(text: &str) -> Option<BTreeSet<Shortcut>> {
    text.split_whitespace()
        .map(|name| {
            let mut all = Shortcut::ALL.into_iter();
            all.find(|&shortcut| shortcut_key(shortcut) == name)
        })
        .collect()
}

/// Reads the colors of parts: `4:#ff0000 5:#00ff00`. An entry it does not
/// understand is left out, so the others are not lost with it.
fn parse_part_colors(text: &str) -> BTreeMap<PartId, RgbColor> {
    text.split_whitespace()
        .filter_map(|entry| {
            let (part, color) = entry.split_once(':')?;
            Some((PartId(part.parse().ok()?), parse_color(color)?))
        })
        .collect()
}

fn parse_bool(text: &str) -> Option<bool> {
    match text {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Returns whether `app.ini` is written at the start, by what went wrong with it and with
/// `settings.ini`. One that could not be read may be whole and only held by another program, so
/// it waits for a change of the user.
#[must_use]
pub const fn is_saved_at_start(
    preferences: Option<FileProblem>,
    settings: Option<FileProblem>,
) -> bool {
    match preferences {
        Some(FileProblem::Unreadable) => false,
        Some(FileProblem::Damaged) => true,
        None => settings.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc;

    use mygearpanel_core::Setting;

    use super::*;
    use crate::effects::EffectKind;
    use crate::gradient::{GradientDirection, GradientTheme};
    use crate::indicators::Indicator;

    const MOUSE: DeviceKey = DeviceKey::new(0x046d, 0x40a9);
    const HEADSET: DeviceKey = DeviceKey::new(0x1038, 0x12e0);

    #[test]
    fn oled_preferences_round_trip_and_clamp_malformed_metrics() {
        let keyboard = DeviceKey::new(0x1038, 0x1610);
        let mut preferences = Preferences::default();
        let config = crate::oled::OledConfig::new(
            true,
            crate::oled::OledInterval::Ms5000,
            vec![
                crate::oled::OledMetric::Clock,
                crate::oled::OledMetric::GpuTemp,
                crate::oled::OledMetric::NowPlaying,
            ],
        );
        preferences.set_oled_config(keyboard, config.clone());

        let reparsed = Preferences::parse(&preferences.to_text());
        assert_eq!(reparsed.oled_config(keyboard), config);

        let messy = "\
            oled.1038:1610.enabled = true\n\
            oled.1038:1610.interval_ms = 10000\n\
            oled.1038:1610.metrics = clock,clock,gpu_temp,ram,cpu_load,battery\n";
        let loaded = Preferences::parse(messy).oled_config(keyboard);
        assert!(loaded.enabled);
        assert_eq!(loaded.interval, crate::oled::OledInterval::Ms10000);
        assert_eq!(
            loaded.metrics(),
            [
                crate::oled::OledMetric::Clock,
                crate::oled::OledMetric::GpuTemp,
                crate::oled::OledMetric::RamUsage,
                crate::oled::OledMetric::CpuLoad,
            ]
        );
    }

    fn blue(level: u8) -> RgbColor {
        RgbColor::new(0, 1, level)
    }

    #[test]
    fn colors_used_last_are_seven_newest_first() {
        let mut colors = Vec::new();
        for level in 1..=9 {
            assert!(remember_color(&mut colors, blue(level)));
        }

        let newest: Vec<RgbColor> = (3..=9).rev().map(blue).collect();
        assert_eq!(colors, newest);
    }

    #[test]
    fn color_used_again_keeps_its_place() {
        let mut colors = vec![blue(2), blue(1)];

        assert!(!remember_color(&mut colors, blue(1)));

        assert_eq!(colors, [blue(2), blue(1)]);
    }

    #[test]
    fn ready_colors_and_off_are_not_used_last() {
        let mut colors = Vec::new();

        for ready in [RgbColor::new(0xFF, 0, 0), RgbColor::new(0, 0, 0)] {
            assert!(!remember_color(&mut colors, ready), "{ready}");
        }

        assert_eq!(colors, []);
    }

    #[test]
    fn colors_of_every_key_round_trip() {
        let layout = &mygearpanel_devices::K100_LAYOUT;
        let colors = Gradient::default().colors(layout, &BTreeSet::new());
        let change = crate::control::ControlChange::PaintEach(colors);
        let config = ControlConfig::default().with(change);
        assert_eq!(config.colors.len(), layout.parts().count());
        let device = DeviceKey::new(0x1B1C, 0x1B7D);
        let mut preferences = Preferences::default();
        preferences.set_control_config(device, config);

        assert_eq!(Preferences::parse(&preferences.to_text()), preferences);
    }

    #[test]
    fn own_gradient_round_trips_and_a_bad_one_is_kept_as_a_line() {
        let own = "own_gradient = down 0:#ffdc3c 100:#aa0014\n";
        let preferences = Preferences::parse(own);
        assert_eq!(preferences.gradient, Gradient::default());
        let read = preferences.own_gradient.as_ref().unwrap();
        assert_eq!(read.to_string(), "down 0:#ffdc3c 100:#aa0014");
        assert!(preferences.to_text().contains(own));
        assert_eq!(Preferences::parse(&preferences.to_text()), preferences);

        let bad = "own_gradient = down 0:#ffdc3c\n";
        let preferences = Preferences::parse(bad);
        assert_eq!(preferences.own_gradient, None);
        assert!(preferences.to_text().contains(bad));
    }

    #[test]
    fn gradient_of_an_older_version_is_the_own_one_unless_it_is_a_theme() {
        let preferences = Preferences::parse("gradient = down 0:#ffdc3c 100:#aa0014");
        assert_eq!(
            preferences.own_gradient.as_ref(),
            Some(&preferences.gradient)
        );

        let ocean = GradientTheme::Ocean.gradient(GradientDirection::Down);
        let preferences = Preferences::parse(&format!("gradient = {ocean}"));
        assert_eq!(preferences.gradient, ocean);
        assert_eq!(preferences.own_gradient, None);
    }

    #[test]
    fn gradient_used_last_round_trips_and_a_bad_one_is_kept_as_a_line() {
        let mut preferences = Preferences::default();
        assert!(!preferences.to_text().contains("gradient"));
        let text = "gradient = down 0:#ffdc3c 100:#aa0014\n";
        preferences.gradient = "down 0:#ffdc3c 100:#aa0014".parse().unwrap();
        preferences.own_gradient = Some(preferences.gradient.clone());
        assert!(preferences.to_text().contains(text));
        assert_eq!(Preferences::parse(&preferences.to_text()), preferences);

        let bad = "gradient = across 0:#ffdc3c\n";
        let preferences = Preferences::parse(bad);
        assert_eq!(preferences.gradient, Gradient::default());
        assert!(preferences.to_text().contains(bad));

        // The bad line is written after the good one, and does not take its place.
        let preferences = Preferences::parse(&format!("{text}{bad}"));
        assert_eq!(
            preferences.gradient.to_string(),
            "down 0:#ffdc3c 100:#aa0014"
        );
        assert_eq!(Preferences::parse(&preferences.to_text()), preferences);
    }

    #[test]
    fn colors_used_last_round_trip() {
        let mut preferences = Preferences::default();
        assert!(!preferences.to_text().contains("last_colors"));
        preferences.last_colors = vec![blue(0xff), blue(0x10)];

        let text = preferences.to_text();

        assert!(text.contains("last_colors = #0001ff #000110\n"), "{text}");
        assert_eq!(Preferences::parse(&text), preferences);
    }

    #[test]
    fn broken_color_used_last_is_left_out_and_the_others_are_kept() {
        // Edited by hand: broken, doubled, ready, off and too many.
        let text = "close_to_tray = false\n\
            last_colors = #000101 #12 nonsense #000101 #ff0000 #000000 #000102 \
            #000103 #000104 #000105 #000106 #000107 #000108\n";

        let preferences = Preferences::parse(text);

        let kept: Vec<RgbColor> = (1..=7).map(blue).collect();
        assert_eq!(preferences.last_colors, kept);
        assert!(!preferences.close_to_tray);
    }

    #[test]
    fn control_preferences_round_trip() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let config = ControlConfig {
            source: Source::App,
            color: RgbColor::new(0x01, 0xAB, 0xFF),
            colors: [(PartId(4), RgbColor::new(255, 0, 0))].into(),
            effect: "wave two #ff0000 #0000ff up 3".parse().unwrap(),
            edge: EdgeLight::Rainbow,
            indicators: "caps_lock shortcut_lock".parse().unwrap(),
            wheel: crate::control::WheelAction::Zoom,
            keys: [
                (PartId(57), parse_action("key:ctrl+43").unwrap()),
                (PartId(131), KeyAction::Nothing),
                (PartId(132), KeyAction::Macro(())),
            ]
            .into(),
            macros: [
                (PartId(131), "while_held quick".parse().unwrap()),
                (
                    PartId(132),
                    "once recorded a2+0 43+100 43-50 a2-20".parse().unwrap(),
                ),
            ]
            .into(),
            shortcuts: BTreeSet::new(),
        };
        let mut preferences = Preferences::default();
        preferences.set_control_config(keyboard, config.clone());

        let text = preferences.to_text();

        assert!(
            text.contains("control.1b1c:1b7d.color = #01abff\n"),
            "{text}"
        );
        assert!(
            text.contains("control.1b1c:1b7d.macro.132 = once recorded a2+0 43+100 43-50 a2-20\n"),
            "{text}"
        );
        assert_eq!(Preferences::parse(&text).control_config(keyboard), config);
    }

    /// Returns the preferences read from `lines` about the keyboard.
    fn read_control(lines: &[&str]) -> Preferences {
        let lines = lines
            .iter()
            .map(|line| format!("control.1b1c:1b7d.{line}\n"));
        Preferences::parse(&lines.collect::<String>())
    }

    /// Returns the color of each profile, and the index of the one in force.
    fn colors_of(preferences: &Preferences) -> (Vec<String>, usize) {
        let profiles = preferences.control_profiles(DeviceKey::new(0x1B1C, 0x1B7D));
        let colors = profiles.all().iter().map(|one| one.color.to_string());
        (colors.collect(), profiles.active())
    }

    #[test]
    fn control_preferences_without_profiles_are_read_and_written_as_before() {
        let text = "close_to_tray = true\nstart_with_windows = true\n\
                    control.1b1c:1b7d.enabled = true\n\
                    control.1b1c:1b7d.color = #01abff\n\
                    control.1b1c:1b7d.colors = 4:#ff0000\n\
                    control.1b1c:1b7d.wheel = zoom\n\
                    control.1b1c:1b7d.keys = 57:key:ctrl+43 132:macro\n\
                    control.1b1c:1b7d.macro.132 = once quick 43+0 43-0\n\
                    control.1b1c:1b7d.shortcuts = win alt_tab\n";

        let preferences = Preferences::parse(text);

        assert_eq!(preferences.to_text(), text);
        assert_eq!(colors_of(&preferences), (vec!["#01abff".to_owned()], 0));
        assert_eq!(
            preferences.control_source(DeviceKey::new(0x1B1C, 0x1B7D)),
            Source::App
        );
    }

    /// Returns the source in `lines` of a keyboard, and what is written of it.
    fn source_in(lines: &[&str]) -> (Source, String) {
        let preferences = read_control(lines);
        let source = preferences.control_source(DeviceKey::new(0x1B1C, 0x1B7D));
        (source, preferences.to_text())
    }

    #[test]
    fn never_chosen_has_no_line() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let mut preferences = Preferences::default();
        let red = ControlChange::Color(RgbColor::new(255, 0, 0));
        preferences.set_control_config(keyboard, ControlConfig::default().with(red));

        let text = preferences.to_text();

        assert!(text.contains("control.1b1c:1b7d.color = #ff0000\n"));
        assert!(!text.contains("enabled"), "{text}");
    }

    /// A mouse has nothing else to choose, so its entry names no colors and no wheel.
    #[test]
    fn choice_alone_is_one_line() {
        for (source, line) in [(Source::Device, "false"), (Source::App, "true")] {
            let mouse = DeviceKey::new(0x046D, 0x40A9);
            let mut preferences = Preferences::default();
            let chosen = ControlConfig::default().with(ControlChange::Source(source));
            preferences.set_control_config(mouse, chosen.clone());

            let text = preferences.to_text();

            let lines: Vec<&str> = text
                .lines()
                .filter(|it| it.starts_with("control."))
                .collect();
            assert_eq!(lines, [format!("control.046d:40a9.enabled = {line}")]);
            assert_eq!(Preferences::parse(&text).control_config(mouse), chosen);
        }
    }

    /// What a lost choice means differs by kind of device, which only the worker knows.
    #[test]
    fn worker_gets_the_choices_as_they_are_stored() {
        let text = "choices_lost = true\ncontrol.046d:40a9.color = #ff0000\n";

        let preferences = Preferences::parse(text);

        let mouse = DeviceKey::new(0x046D, 0x40A9);
        assert_eq!(preferences.control_source(mouse), Source::Device);
        assert_eq!(
            preferences.control_configs()[&mouse].source,
            Source::Unchosen
        );
    }

    #[test]
    fn old_no_stays_no() {
        let (source, text) = source_in(&["enabled = false", "color = #ff0000"]);

        assert_eq!(source, Source::Device);
        assert!(text.contains("control.1b1c:1b7d.enabled = false\n"));
    }

    #[test]
    fn old_yes_stays_yes() {
        let (source, text) = source_in(&["enabled = true", "color = #ff0000"]);

        assert_eq!(source, Source::App);
        assert!(text.contains("control.1b1c:1b7d.enabled = true\n"));
    }

    /// The user chose something, and nobody knows what.
    #[test]
    fn damaged_choice_counts_as_lost() {
        let folder = empty_folder("prefs-damaged-choice");
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let source_after = |line: &str| {
            fs::write(
                folder.join("app.ini"),
                format!("close_to_tray = true\n{line}\n"),
            )
            .unwrap();
            let start = start_in(&folder);
            assert!(start.content.to_text().contains(line), "{line}");
            start.content.control_source(keyboard)
        };

        assert_eq!(
            source_after("control.1b1c:1b7d.enabled = fal"),
            Source::Device
        );
        assert_eq!(source_after("choices_lost = tr"), Source::Device);

        let color = "control.1b1c:1b7d.color = #ff0000";
        assert_eq!(source_after(color), Source::Unchosen);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn file_without_the_line_round_trips() {
        let (source, text) = source_in(&["color = #ff0000", "wheel = zoom", "shortcuts = win"]);

        assert_eq!(source, Source::Unchosen);
        assert_eq!(Preferences::parse(&text).to_text(), text);
        assert!(!text.contains("enabled"), "{text}");
    }

    #[test]
    fn control_preferences_round_trip_with_profiles() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let mut profiles = ControlProfiles::default();
        for red in 1..=3 {
            profiles.set_current(ControlConfig {
                source: Source::App,
                color: RgbColor::new(red, 0, 0),
                macros: [(PartId(131), "once quick 43+0 43-0".parse().unwrap())].into(),
                ..ControlConfig::default()
            });
            if red < 3 {
                profiles.add();
            }
        }
        profiles.choose(1);
        let mut preferences = Preferences::default();
        preferences.set_control_profiles(keyboard, profiles.clone());

        let text = preferences.to_text();

        for line in [
            "control.1b1c:1b7d.profile = 2\n",
            "control.1b1c:1b7d.color = #010000\n",
            "control.1b1c:1b7d.p2.color = #020000\n",
            "control.1b1c:1b7d.p3.macro.131 = once quick 43+0 43-0\n",
        ] {
            assert!(text.contains(line), "{line} in {text}");
        }
        assert_eq!(text.matches(".enabled = ").count(), 1, "{text}");
        assert_eq!(
            Preferences::parse(&text).control_profiles(keyboard),
            profiles
        );
    }

    #[test]
    fn control_preferences_close_a_gap_between_profiles() {
        let read = |lines: &[&str]| colors_of(&read_control(lines));
        let of = |colors: &[&str]| -> Vec<String> {
            colors.iter().map(|&color| color.to_owned()).collect()
        };
        let (one, three) = ("color = #010000", "p3.color = #030000");
        let both = of(&["#010000", "#030000"]);

        assert_eq!(read(&[three, one]), (both.clone(), 0));
        // The number is the one in the file.
        assert_eq!(read(&[one, "profile = 3", three]), (both.clone(), 1));
        for number in ["0", "2", "9"] {
            let profile = format!("profile = {number}");
            assert_eq!(read(&[&profile, one, three]), (both.clone(), 1), "{number}");
        }
        assert_eq!(read(&[one, "profile = 4"]), (of(&["#010000"]), 0));
    }

    #[test]
    fn control_preferences_keep_profile_lines_they_do_not_understand() {
        for line in [
            "p2.wheel = warp",
            "p2.enabled = true",
            "p1.color = #010000",
            "p6.color = #010000",
            "px.color = #010000",
            "profile = two",
        ] {
            let preferences = read_control(&[line]);

            assert_eq!(colors_of(&preferences).0.len(), 1, "{line}");
            assert!(preferences.to_text().contains(line), "{line}");
        }
    }

    #[test]
    fn deleted_profile_takes_its_kept_lines_with_it() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        // Damaged macros, a field of a newer version and lines of no profile.
        let of_none = "control.1b1c:1b7d.enabled = maybe\n\
                       control.1b1c:1b7d.profile = two\n\
                       control.1b1c:1b7d.p6.effect = snow\n\
                       control.1b1c:1b7e.macro.131 = once quick 44+0\n\
                       control.1b1c:1b7e.p2.macro.131 = once quick 45+0\n\
                       effect = snow\n";
        let text = |lines: &[&str]| {
            let lines = lines
                .iter()
                .map(|line| format!("control.1b1c:1b7d.{line}\n"));
            lines.collect::<String>()
        };
        let kept = text(&[
            "macro.131 = once quick 41+0",
            "p2.macro.131 = once quick 42+0",
            "p3.macro.131 = once quick 43+0",
            "p3.effect = snow",
        ]);
        let known = text(&["p2.color = #020000", "p3.color = #030000"]);
        let kept_after = |index| {
            let mut preferences = Preferences::parse(&format!("{known}{of_none}{kept}"));
            let mut profiles = preferences.control_profiles(keyboard);
            profiles.choose(index);
            preferences.set_control_profiles(keyboard, profiles);
            assert!(preferences.delete_control_profile(keyboard));
            assert_eq!(preferences.control_profiles(keyboard).all().len(), 2);
            preferences.unknown_lines.join("\n") + "\n"
        };

        let (a, b) = ("macro.131 = once quick 41+0", "macro.131 = once quick 42+0");
        let (c, effect) = ("p2.macro.131 = once quick 43+0", "p2.effect = snow");
        assert_eq!(kept_after(0), of_none.to_owned() + &text(&[b, c, effect]));
        assert_eq!(kept_after(1), of_none.to_owned() + &text(&[a, c, effect]));
        let second = format!("p2.{b}");
        assert_eq!(kept_after(2), of_none.to_owned() + &text(&[a, &second]));
    }

    #[test]
    fn the_only_profile_and_its_kept_lines_stay() {
        let mut preferences = read_control(&["macro.131 = once quick 41+0"]);
        let before = preferences.clone();

        assert!(!preferences.delete_control_profile(DeviceKey::new(0x1B1C, 0x1B7D)));

        assert_eq!(preferences, before);
    }

    #[test]
    fn control_preferences_keep_the_effect_of_each_profile() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let lines = [
            "control.1b1c:1b7d.effect = wave rainbow right 2\n",
            "control.1b1c:1b7d.effect_all = true\n",
            "control.1b1c:1b7d.p2.effect = glow #ff0000 3\n",
            "control.1b1c:1b7d.p2.effect_all = rainbow\n",
            "control.1b1c:1b7d.p3.effect = rain #ff0000 #0000ff 1\n",
            "control.1b1c:1b7d.p4.effect = spiral rainbow 2\n",
            "control.1b1c:1b7d.p5.effect = music two #00cc44 #ff0000\n",
        ];

        let preferences = Preferences::parse(&lines.concat());

        let profiles = preferences.control_profiles(keyboard);
        let effects = profiles.all().iter();
        let effects: Vec<_> = effects.map(|one| (one.effect.kind, one.edge)).collect();
        assert_eq!(
            effects,
            [
                (EffectKind::Wave, EdgeLight::LikeKeys),
                (EffectKind::KeyGlow, EdgeLight::Rainbow),
                (EffectKind::Rain, EdgeLight::Own),
                (EffectKind::Spiral, EdgeLight::Own),
                (EffectKind::Music, EdgeLight::Own),
            ]
        );
        let text = preferences.to_text();
        assert!(lines.iter().all(|line| text.contains(line)), "{text}");
        assert_eq!(Preferences::parse(&text), preferences);
        assert!(
            !Preferences::parse("control.1b1c:1b7d.enabled = true\n")
                .to_text()
                .contains("effect")
        );
    }

    #[test]
    fn control_preferences_keep_each_choice_for_the_edge() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        for edge in EdgeLight::ALL {
            let mut preferences = Preferences::default();
            preferences.set_control_config(
                keyboard,
                ControlConfig {
                    edge,
                    ..ControlConfig::default()
                },
            );

            let text = preferences.to_text();

            assert_eq!(text.contains("effect_all"), edge != EdgeLight::Own);
            assert_eq!(
                Preferences::parse(&text).control_config(keyboard).edge,
                edge
            );
        }
        // The lines of the switch that was there once.
        for (word, edge) in [("true", EdgeLight::LikeKeys), ("false", EdgeLight::Own)] {
            let preferences = read_control(&[&format!("effect_all = {word}")]);
            assert_eq!(preferences.control_config(keyboard).edge, edge);
        }
    }

    #[test]
    fn control_preferences_keep_the_indicators_of_each_profile() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let lines = [
            "control.1b1c:1b7d.indicators = caps_lock num_lock\n",
            "control.1b1c:1b7d.p2.indicators = \n",
            "control.1b1c:1b7d.p3.color = #00ff00\n",
        ];

        let mut preferences = Preferences::parse(&lines.concat());

        let profiles = preferences.control_profiles(keyboard);
        let chosen = profiles
            .all()
            .iter()
            .map(|one| Indicator::ALL.map(|indicator| one.indicators.has(indicator)));
        // Without a line only the lock is shown, as before there was a choice.
        assert_eq!(
            chosen.collect::<Vec<_>>(),
            [[true, false], [false, false], [false, true]]
        );
        let text = preferences.to_text();
        assert!(lines.iter().all(|line| text.contains(line)), "{text}");
        assert!(!text.contains("p3.indicators"), "{text}");
        assert_eq!(Preferences::parse(&text), preferences);

        // A word of a newer version outlives a change on the page.
        let config = preferences.control_config(keyboard);
        let change = ControlChange::Indicator(Indicator::ShortcutLock, true);
        preferences.set_control_config(keyboard, config.with(change));
        let line = "control.1b1c:1b7d.indicators = caps_lock shortcut_lock num_lock\n";
        assert!(preferences.to_text().contains(line));
    }

    #[test]
    fn unknown_action_leaves_the_other_keys() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let text = "control.1b1c:1b7d.keys = \
                    4:launch 5:key:ctrl+01 6:left 57:key:ctrl+43 131:macro 300:mute 114:mute\n";

        let mut preferences = Preferences::parse(text);
        let config = preferences.control_config(keyboard);
        preferences.set_control_config(keyboard, config.with(ControlChange::Key(PartId(4), None)));

        let line = "control.1b1c:1b7d.keys = 57:key:ctrl+43 114:mute 131:macro\n";
        assert!(preferences.to_text().contains(line));
    }

    #[test]
    fn control_preferences_leave_out_a_damaged_macro_only() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let text = "control.1b1c:1b7d.keys = 131:macro 132:macro\n\
                    control.1b1c:1b7d.macro.131 = once quick 43+0\n\
                    control.1b1c:1b7d.macro.300 = once quick\n\
                    control.1b1c:1b7d.macro.132 = once quick 43+0 43-0\n";

        let config = Preferences::parse(text).control_config(keyboard);

        assert_eq!(config.keys.len(), 2);
        let kept: Vec<PartId> = config.macros.into_keys().collect();
        assert_eq!(kept, [PartId(132)]);
    }

    #[test]
    fn control_preferences_keep_values_they_do_not_understand() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        for line in [
            "control.1b1c:1b7d.wheel = warp\n",
            "control.1b1c:1b7d.color = #+12345\n",
            "control.1b1c:1b7d.effect = wave sideways\n",
            "control.1b1c:1b7d.effect_all = maybe\n",
            "control.1b1c:1b7d.color = 01abff\n",
        ] {
            let parsed = Preferences::parse(line);

            assert_eq!(parsed.control_config(keyboard), ControlConfig::default());
            assert!(parsed.to_text().contains(line), "{line}");
        }
    }

    #[test]
    fn preferences_debug_output_shows_no_line_that_is_not_understood() {
        // The keys of a damaged macro are what the user typed.
        let line = "control.1b1c:1b7d.macro.131 = once quick 43+0";

        let text = format!("{:?}", Preferences::parse(line));

        assert!(!text.contains("43+0"), "{text}");
        assert!(text.contains("unknown_lines: 1"), "{text}");
    }

    #[test]
    fn oled_preferences_preserves_unknown_metric_lines_and_allows_empty() {
        let keyboard = DeviceKey::new(0x1038, 0x1610);
        let future = "oled.1038:1610.metrics = clock,future_metric\n";
        let parsed = Preferences::parse(future);

        // Unknown token line is kept verbatim for forward compatibility.
        assert!(parsed.to_text().contains(future));
        // Empty value explicitly clears metrics to [].
        let cleared = Preferences::parse("oled.1038:1610.metrics = \n");
        assert_eq!(cleared.oled_config(keyboard).metrics(), []);
    }

    #[test]
    fn preferences_default_closes_to_tray_and_shows_every_device() {
        let preferences = Preferences::default();

        assert!(preferences.close_to_tray);
        assert!(preferences.show_on_taskbar(MOUSE));
        assert!(preferences.start_with_windows);
        assert_eq!(
            preferences.to_text(),
            "close_to_tray = true\nstart_with_windows = true\n"
        );
    }

    #[test]
    fn preferences_without_start_line_start_with_windows() {
        let preferences = Preferences::parse("close_to_tray = false\ncolor = red\n");

        assert!(preferences.start_with_windows);
        assert!(preferences.to_text().contains("color = red\n"));
    }

    #[test]
    fn preferences_round_trip() {
        let mut preferences = Preferences {
            close_to_tray: false,
            start_with_windows: false,
            ..Preferences::default()
        };
        preferences.set_show_on_taskbar(MOUSE, false);
        preferences.set_show_on_taskbar(HEADSET, false);
        preferences.set_show_on_taskbar(HEADSET, true);

        let text = preferences.to_text();
        let parsed = Preferences::parse(&text);

        assert_eq!(
            text,
            "close_to_tray = false\nstart_with_windows = false\ntaskbar.046d:40a9 = false\n"
        );
        assert_eq!(parsed, preferences);
        assert!(!parsed.show_on_taskbar(MOUSE));
        assert!(parsed.show_on_taskbar(HEADSET));
    }

    #[test]
    fn preferences_keep_unknown_and_bad_lines() {
        let preferences = Preferences::parse("color = red\ntaskbar.zz = false\n");

        assert_eq!(
            preferences.close_to_tray,
            Preferences::default().close_to_tray
        );
        let text = preferences.to_text();
        assert!(text.contains("color = red\n"));
        assert!(text.contains("taskbar.zz = false\n"));
        assert!(text.starts_with("close_to_tray = true\nstart_with_windows = true\n"));
    }

    #[test]
    fn preferences_skip_comments_and_blank_lines_and_let_later_lines_win() {
        let preferences = Preferences::parse(
            "# note\n\nclose_to_tray = false\nclose_to_tray = maybe\n\
             taskbar.046d:40a9 = false\ntaskbar.046d:40a9 = true\n",
        );

        assert!(!preferences.close_to_tray);
        assert!(preferences.show_on_taskbar(MOUSE));
        assert_eq!(
            preferences.to_text(),
            "close_to_tray = false\nstart_with_windows = true\n"
        );
    }

    #[test]
    fn preferences_load_missing_file_is_default() {
        let path =
            std::env::temp_dir().join(format!("mygearpanel-prefs-missing-{}", std::process::id()));

        assert_eq!(
            Preferences::load(&path, || true).content,
            Preferences::default()
        );
    }

    #[test]
    fn preferences_load_unreadable_file_keeps_the_start_with_windows() {
        // A folder in place of the file cannot be read as text.
        let path =
            std::env::temp_dir().join(format!("mygearpanel-prefs-folder-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();

        let loaded = Preferences::load(&path, || false);

        assert_eq!(loaded.problem, Some(FileProblem::Unreadable));
        assert!(!loaded.content.start_with_windows);
        assert!(loaded.content.close_to_tray);
        let _ = fs::remove_dir_all(&path);
    }

    #[test]
    fn damaged_file_keeps_its_good_lines_and_the_start_with_windows() {
        let path =
            std::env::temp_dir().join(format!("mygearpanel-prefs-damaged-{}", std::process::id()));
        let load = |text: &[u8], starts_now: bool| {
            fs::write(&path, text).unwrap();
            let loaded = Preferences::load(&path, || starts_now);
            let content = loaded.content;
            (
                loaded.problem,
                content.close_to_tray,
                content.start_with_windows,
            )
        };

        let damaged = Some(FileProblem::Damaged);
        let lost = b"close_to_tray = false\n\0\0\0\0";
        assert_eq!(load(lost, false), (damaged, false, false));
        assert_eq!(load(lost, true), (damaged, false, true));
        let known = b"start_with_windows = true\n\xff\xff";
        assert_eq!(load(known, false), (damaged, true, true));
        for cut in [
            &b"close_to_tray = false\nstart_with_win"[..],
            b"close_to_tray = false\nstart_with_windows = fal",
        ] {
            assert_eq!(load(cut, false), (damaged, false, false));
        }
        assert_eq!(load(b"", false), (damaged, true, false));
        // Without damage, but without the choice.
        assert_eq!(
            load(b"close_to_tray = false\n", false),
            (None, false, false)
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn spawn_saver_reports_a_failed_save() {
        // A file where the folder should be.
        let blocker =
            std::env::temp_dir().join(format!("mygearpanel-prefs-blocker-{}", std::process::id()));
        fs::write(&blocker, "").unwrap();
        let (failures, failed) = mpsc::channel();
        let (sender, receiver) = mpsc::channel();
        let file = DataFile::new(blocker.join("app.ini"));

        let handle = spawn_saver(file, receiver, move |kind| failures.send(kind).unwrap()).unwrap();
        sender.send(Preferences::default()).unwrap();
        drop(sender);
        handle.join().unwrap();

        assert_eq!(failed.iter().count(), 1);
        let _ = fs::remove_file(&blocker);
    }

    /// Runs the saver over a file that cannot be written until `free` is done, and
    /// returns what is on disk then and how many failures were told.
    fn save_over_a_busy_file(name: &str, wait: Duration, pauses: &[Duration]) -> (bool, usize) {
        let blocker =
            std::env::temp_dir().join(format!("mygearpanel-{name}-{}", std::process::id()));
        fs::write(&blocker, "").unwrap();
        let path = blocker.join("app.ini");
        let (failures, failed) = mpsc::channel();
        let (sender, receiver) = mpsc::channel();
        let preferences = Preferences {
            close_to_tray: false,
            ..Preferences::default()
        };
        sender.send(preferences.clone()).unwrap();
        let free = {
            let blocker = blocker.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(100));
                fs::remove_file(blocker).unwrap();
                thread::sleep(wait);
                drop(sender);
            })
        };

        save_all(
            &mut DataFile::new(&path),
            &receiver,
            |kind| failures.send(kind).unwrap(),
            pauses,
        );

        free.join().unwrap();
        let is_saved = Preferences::load(&path, || true).content == preferences;
        let _ = fs::remove_dir_all(&blocker);
        drop(failures);
        (is_saved, failed.iter().count())
    }

    #[test]
    fn failed_save_of_the_preferences_is_tried_again() {
        let pauses = [Duration::from_millis(300)];

        let result = save_over_a_busy_file("prefs-again", Duration::from_millis(600), &pauses);

        assert_eq!(result, (true, 0));
    }

    #[test]
    fn failed_save_of_the_preferences_is_tried_again_at_exit() {
        let pauses = [Duration::from_mins(5)];

        let result = save_over_a_busy_file("prefs-exit", Duration::ZERO, &pauses);

        assert_eq!(result, (true, 0));
    }

    #[test]
    fn spawn_saver_writes_the_last_preferences_before_it_ends() {
        let folder =
            std::env::temp_dir().join(format!("mygearpanel-prefs-saver-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let path = folder.join("app.ini");
        let mut preferences = Preferences::default();

        let (sender, receiver) = mpsc::channel();
        let handle = spawn_saver(DataFile::new(&path), receiver, |kind| panic!("{kind}")).unwrap();
        preferences.close_to_tray = false;
        sender.send(preferences.clone()).unwrap();
        preferences.set_show_on_taskbar(MOUSE, false);
        sender.send(preferences.clone()).unwrap();
        drop(sender);
        handle.join().unwrap();

        assert_eq!(Preferences::load(&path, || true).content, preferences);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn low_battery_only_another_level_is_written_and_read_back() {
        let mouse = DeviceKey::new(0x046d, 0x40a9);
        let mut preferences = Preferences::default();
        assert_eq!(preferences.low_battery(mouse), 20);

        preferences.set_low_battery(mouse, 15);
        let text = preferences.to_text();

        assert!(text.contains("low_battery.046d:40a9 = 15"), "{text}");
        assert_eq!(Preferences::parse(&text), preferences);

        preferences.set_low_battery(mouse, 20);

        assert_eq!(preferences, Preferences::default());
    }

    #[test]
    fn charge_notice_only_another_choice_is_written_and_read_back() {
        let mouse = DeviceKey::new(0x046d, 0x40a9);
        let mut preferences = Preferences::default();
        assert_eq!(preferences.charge_notice(mouse), ChargeNotice::Full);

        for (notice, value) in [(ChargeNotice::Off, "off"), (ChargeNotice::At80, "80")] {
            preferences.set_charge_notice(mouse, notice);
            let text = preferences.to_text();

            let line = format!("charged.046d:40a9 = {value}");
            assert!(text.contains(&line), "{text}");
            assert_eq!(Preferences::parse(&text), preferences);
        }

        preferences.set_charge_notice(mouse, ChargeNotice::Full);

        assert_eq!(preferences, Preferences::default());
        let line = "charged.046d:40a9 = 90";
        let newer = Preferences::parse(line);
        assert_eq!(newer.charge_notice(mouse), ChargeNotice::Full);
        assert!(newer.to_text().contains(line));
    }

    #[test]
    fn low_battery_level_that_is_no_percent_is_kept_but_not_used() {
        let line = "low_battery.046d:40a9 = 200";

        let preferences = Preferences::parse(line);

        assert_eq!(preferences.low_battery(DeviceKey::new(0x046d, 0x40a9)), 20);
        assert!(preferences.to_text().contains(line));
    }

    #[test]
    fn preferences_save_then_load_round_trips_and_leaves_no_temp_file() {
        let folder =
            std::env::temp_dir().join(format!("mygearpanel-prefs-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let path = folder.join("MyGearPanel").join("app.ini");
        let mut preferences = Preferences::parse("future = 1\n");
        preferences.close_to_tray = false;
        preferences.set_show_on_taskbar(MOUSE, false);

        preferences.save(&mut DataFile::new(&path)).unwrap();

        assert_eq!(Preferences::load(&path, || true).content, preferences);
        let leftovers = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter(|entry| {
                entry
                    .as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".tmp")
            })
            .count();
        assert_eq!(leftovers, 0);
        let _ = fs::remove_dir_all(&folder);
    }

    /// Returns the preferences of `lines` after the start with `light` saved for the keyboard,
    /// whose choices are returned too.
    fn started_with(lines: &[&str], light: Lighting) -> (Preferences, ControlConfig) {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let mut settings = SettingsStore::default();
        settings.set(keyboard, Setting::Lighting(light), None);
        let mut preferences = read_control(lines);
        preferences.start_sources(&loaded(settings, None));
        let config = preferences.control_config(keyboard);
        (preferences, config)
    }

    fn loaded(content: SettingsStore, problem: Option<FileProblem>) -> Loaded<SettingsStore> {
        Loaded {
            content,
            file: DataFile::new("settings.ini"),
            problem,
        }
    }

    /// Loads `app.ini` from `folder`, as at a start.
    fn start_in(folder: &Path) -> Loaded<Preferences> {
        Preferences::load(&folder.join("app.ini"), || false)
    }

    fn empty_folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("mygearpanel-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// The choice may have been in the lines that are gone.
    #[test]
    fn keyboard_stays_on_its_memory_after_its_choice_was_lost() {
        let folder = empty_folder("prefs-lost");
        let [never, yes] = [
            DeviceKey::new(0x1B1C, 0x1B7D),
            DeviceKey::new(0x1038, 0x1610),
        ];
        assert_eq!(
            start_in(&folder).content.control_source(never),
            Source::Unchosen
        );
        for text in [&b"\0\0\0\0"[..], b"", b"close_to_tray = true\n\xff\xff"] {
            fs::write(folder.join("app.ini"), text).unwrap();
            let mut first = start_in(&folder);
            assert_eq!(first.content.control_source(never), Source::Device);
            let chosen = ControlConfig::default().with(ControlChange::Source(Source::App));
            first.content.set_control_config(yes, chosen);
            first.content.save(&mut first.file).unwrap();

            let later = start_in(&folder);

            assert_eq!(later.problem, None);
            assert_eq!(later.content.control_source(never), Source::Device);
            assert_eq!(later.content.control_config(never).source, Source::Device);
            assert_eq!(
                later.content.control_profiles(never).source(),
                Source::Device
            );
            assert_eq!(later.content.control_source(yes), Source::App);
        }
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn file_that_can_never_be_read_makes_room_for_a_new_one() {
        let folder = empty_folder("prefs-never-read");
        // A folder in place of the file cannot be read.
        fs::create_dir(folder.join("app.ini")).unwrap();
        let mut first = start_in(&folder);

        first.content.save(&mut first.file).unwrap();

        assert!(folder.join("app.ini.bad").is_dir());
        let later = start_in(&folder);
        assert_eq!(later.problem, None);
        assert!(later.content.are_choices_lost());
        let _ = fs::remove_dir_all(&folder);
    }

    /// The light in them may have said that the keyboard stays with its memory.
    #[test]
    fn choices_are_lost_with_settings_that_are_damaged_or_cannot_be_read() {
        let mut first = Preferences::default();
        first.start_sources(&loaded(SettingsStore::default(), None));
        assert!(!first.are_choices_lost(), "a first start");

        for problem in [FileProblem::Damaged, FileProblem::Unreadable] {
            let mut preferences = Preferences::default();
            preferences.start_sources(&loaded(SettingsStore::default(), Some(problem)));

            assert!(preferences.are_choices_lost(), "{problem:?}");
            assert!(Preferences::parse(&preferences.to_text()).are_choices_lost());
        }
    }

    #[test]
    fn saved_color_becomes_the_color_of_the_first_profile() {
        let color = RgbColor::new(1, 2, 3);

        let (preferences, config) = started_with(&[], Lighting::Static(color));

        assert_eq!((config.source, config.color), (Source::Unchosen, color));
        assert!(!preferences.to_text().contains("enabled"));
    }

    /// A later switch to MyGearPanel shows it then.
    #[test]
    fn saved_color_is_taken_over_when_choices_were_lost() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let color = RgbColor::new(1, 2, 3);
        let mut settings = SettingsStore::default();
        settings.set(keyboard, Setting::Lighting(Lighting::Static(color)), None);
        let mut preferences = Preferences::default();

        preferences.start_sources(&loaded(settings, Some(FileProblem::Damaged)));

        let config = preferences.control_config(keyboard);
        assert_eq!((config.source, config.color), (Source::Device, color));
        assert!(
            !preferences.to_text().contains("enabled"),
            "no choice of the user"
        );
    }

    #[test]
    fn saved_onboard_light_means_the_memory() {
        let (_, config) = started_with(&[], Lighting::Onboard);

        assert_eq!(config.source, Source::Device);
    }

    #[test]
    fn entry_is_left_alone() {
        let color = RgbColor::new(1, 2, 3);
        for light in [Lighting::Onboard, Lighting::Static(color)] {
            for line in ["enabled = false", "enabled = true", "color = #ff0000"] {
                let before = read_control(&[line]);

                let (after, _) = started_with(&[line], light);

                assert_eq!(after, before, "{line} {light:?}");
            }
        }
    }

    /// A backup that holds both files for a moment must not cost the user their profiles.
    #[test]
    fn unreadable_choices_are_not_replaced_at_the_start() {
        let [damaged, unreadable] = [FileProblem::Damaged, FileProblem::Unreadable].map(Some);

        assert!(!is_saved_at_start(unreadable, unreadable));
        assert!(!is_saved_at_start(unreadable, None));
        assert!(is_saved_at_start(damaged, None));
        assert!(is_saved_at_start(None, unreadable));
        assert!(!is_saved_at_start(None, None));
    }
}
