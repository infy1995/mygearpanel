//! The options of the app itself, as opposed to the settings of a device.
//!
//! They live in a small text file, `%APPDATA%\MyGearPanel\app.txt`, one
//! `key = value` per line:
//!
//! ```text
//! close_to_tray = true
//! start_with_windows = true
//! taskbar.046d:40a9 = false
//! ```
//!
//! `taskbar.<vid:pid> = false` is written only for devices whose widget is
//! hidden. Blank lines and `#` comments are skipped; any other line this
//! version does not understand is kept and written back, so a newer
//! version's options survive. Reading never fails: a missing file gives the
//! defaults, a damaged one the lines that can be read ([`crate::data_file`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::thread::{self, JoinHandle};

use mygearpanel_core::{PartId, RgbColor, Shortcut};

use crate::control::ControlConfig;
use crate::data_file::{DataFile, FileProblem, Loaded, app_data_file};
use crate::key_actions::KeyAction;
use crate::oled::{OledConfig, OledInterval, OledMetric};
use crate::settings_store::DeviceKey;

const CLOSE_TO_TRAY_KEY: &str = "close_to_tray";
const START_WITH_WINDOWS_KEY: &str = "start_with_windows";
const TASKBAR_PREFIX: &str = "taskbar.";
const OLED_PREFIX: &str = "oled.";
const CONTROL_PREFIX: &str = "control.";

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
    /// Per-device OLED live display settings.
    oled: BTreeMap<DeviceKey, OledConfig>,
    /// Whether and how MyGearPanel controls the keyboards.
    control: BTreeMap<DeviceKey, ControlConfig>,
    /// Lines this version does not understand, kept as they were read.
    unknown_lines: Vec<String>,
}

/// Without the lines that were not understood: one may be a macro, which is
/// what the user typed.
impl fmt::Debug for Preferences {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            close_to_tray,
            start_with_windows,
            hidden_widgets,
            oled,
            control,
            unknown_lines,
        } = self;
        f.debug_struct("Preferences")
            .field("close_to_tray", close_to_tray)
            .field("start_with_windows", start_with_windows)
            .field("hidden_widgets", hidden_widgets)
            .field("oled", oled)
            .field("control", control)
            .field("unknown_lines", &unknown_lines.len())
            .finish()
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            start_with_windows: true,
            hidden_widgets: BTreeSet::new(),
            oled: BTreeMap::new(),
            control: BTreeMap::new(),
            unknown_lines: Vec::new(),
        }
    }
}

impl Preferences {
    /// Returns the path of the file, `%APPDATA%\MyGearPanel\app.txt`, or `None`
    /// if `APPDATA` is not set or empty.
    #[must_use]
    pub fn default_path() -> Option<PathBuf> {
        app_data_file("app.txt")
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
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || self.apply(trimmed) {
                continue;
            }
            if is_damaged(trimmed) {
                damaged.push(trimmed.to_owned());
            } else {
                self.unknown_lines.push(line.to_owned());
            }
        }
        (self, damaged)
    }
    /// Applies one `key = value` line; `false` if it is not understood.
    fn apply(&mut self, line: &str) -> bool {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        let (key, value) = (key.trim(), value.trim());
        if let Some(rest) = key.strip_prefix(OLED_PREFIX) {
            return self.apply_oled(rest, value);
        }
        if let Some(rest) = key.strip_prefix(CONTROL_PREFIX) {
            return self.apply_control(rest, value).is_some();
        }
        let Some(on) = parse_bool(value) else {
            return false;
        };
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

    /// Applies one `control.<vid:pid>.<field> = <value>` entry; `None` if it is
    /// not understood.
    fn apply_control(&mut self, rest: &str, value: &str) -> Option<()> {
        let (device, field) = rest.split_once('.')?;
        let device = device.parse::<DeviceKey>().ok()?;
        let mut config = self.control_config(device);
        match field {
            "enabled" => config.enabled = parse_bool(value)?,
            "color" => config.color = parse_color(value)?,
            "colors" => config.colors = parse_part_colors(value),
            "wheel" => config.wheel = value.parse().ok()?,
            "keys" => config.keys = parse_keys(value),
            "shortcuts" => config.shortcuts = parse_shortcuts(value)?,
            _ => {
                let part = field.strip_prefix("macro.")?.parse().ok()?;
                config.macros.insert(PartId(part), value.parse().ok()?);
            }
        }
        self.set_control_config(device, config);
        Some(())
    }

    /// Renders the file text: `close_to_tray`, `start_with_windows`, the
    /// hidden devices sorted, per-device OLED and control settings sorted,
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
        for (device, config) in &self.control {
            let start = format!("{CONTROL_PREFIX}{device}");
            let _ = writeln!(text, "{start}.enabled = {}", config.enabled);
            let _ = writeln!(text, "{start}.color = {}", config.color);
            if !config.colors.is_empty() {
                let colors: Vec<String> = config
                    .colors
                    .iter()
                    .map(|(part, color)| format!("{}:{color}", part.0))
                    .collect();
                let _ = writeln!(text, "{start}.colors = {}", colors.join(" "));
            }
            let _ = writeln!(text, "{start}.wheel = {}", config.wheel.as_key());
            if !config.keys.is_empty() {
                let keys: Vec<String> = config
                    .keys
                    .iter()
                    .map(|(part, action)| format!("{}:{action}", part.0))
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

    /// Returns whether and how MyGearPanel controls `device` (default: not).
    #[must_use]
    pub fn control_config(&self, device: DeviceKey) -> ControlConfig {
        self.control.get(&device).cloned().unwrap_or_default()
    }

    /// Saves whether and how MyGearPanel controls `device`.
    pub fn set_control_config(&mut self, device: DeviceKey, config: ControlConfig) {
        self.control.insert(device, config);
    }

    /// Returns every stored choice of how a keyboard is controlled.
    #[must_use]
    pub const fn control_configs(&self) -> &BTreeMap<DeviceKey, ControlConfig> {
        &self.control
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
}

/// Starts the thread that writes preferences to `file`, so the UI never
/// waits for the disk.
///
/// It writes what arrives at `receiver`, skipping what a newer one already
/// replaced. It ends, after the last write, once the sender is dropped. A
/// failed write goes to stderr and to `failed`.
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
        .spawn(move || {
            while let Ok(first) = receiver.recv() {
                let newest = receiver.try_iter().last().unwrap_or(first);
                if let Err(err) = newest.save(&mut file) {
                    eprintln!("error: cannot save {}: {err}", file.path().display());
                    failed(err.kind());
                }
            }
        })
}
/// Whether a line that was not understood is damaged, not one of a newer
/// version: it is no `key = value`, or a switch that is neither on nor off.
fn is_damaged(line: &str) -> bool {
    line.split_once('=')
        .is_none_or(|(key, _)| [CLOSE_TO_TRAY_KEY, START_WITH_WINDOWS_KEY].contains(&key.trim()))
}

/// Reads what keys do: `131:nothing 132:key:ctrl+43`. An entry it does not
/// understand is left out, so the others are not lost with it.
fn parse_keys(text: &str) -> BTreeMap<PartId, KeyAction> {
    text.split_whitespace()
        .filter_map(|entry| {
            let (part, action) = entry.split_once(':')?;
            Some((PartId(part.parse().ok()?), action.parse().ok()?))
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

/// Reads a color as [`RgbColor`] writes it: `#00ccff`.
fn parse_color(text: &str) -> Option<RgbColor> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some(RgbColor::new(r, g, b))
}

fn parse_bool(text: &str) -> Option<bool> {
    match text {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc;

    use super::*;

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

    #[test]
    fn control_preferences_round_trip() {
        let keyboard = DeviceKey::new(0x1B1C, 0x1B7D);
        let config = ControlConfig {
            enabled: true,
            color: RgbColor::new(0x01, 0xAB, 0xFF),
            colors: [(PartId(4), RgbColor::new(255, 0, 0))].into(),
            wheel: crate::control::WheelAction::Zoom,
            keys: [
                (PartId(57), "key:ctrl+43".parse().unwrap()),
                (PartId(131), KeyAction::Nothing),
                (PartId(132), KeyAction::Macro),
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
            "control.1b1c:1b7d.color = 01abff\n",
            "control.1b1c:1b7d.enabled = maybe\n",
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
        let file = DataFile::new(blocker.join("app.txt"));

        let handle = spawn_saver(file, receiver, move |kind| failures.send(kind).unwrap()).unwrap();
        sender.send(Preferences::default()).unwrap();
        drop(sender);
        handle.join().unwrap();

        assert_eq!(failed.iter().count(), 1);
        let _ = fs::remove_file(&blocker);
    }

    #[test]
    fn spawn_saver_writes_the_last_preferences_before_it_ends() {
        let folder =
            std::env::temp_dir().join(format!("mygearpanel-prefs-saver-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let path = folder.join("app.txt");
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
    fn preferences_save_then_load_round_trips_and_leaves_no_temp_file() {
        let folder =
            std::env::temp_dir().join(format!("mygearpanel-prefs-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let path = folder.join("MyGearPanel").join("app.txt");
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
}
