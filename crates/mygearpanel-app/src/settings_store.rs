//! The settings MyGearPanel remembers for each device.
//!
//! They live in a small text file, `%APPDATA%\MyGearPanel\settings.ini`, one
//! setting per line:
//!
//! ```text
//! 046d:40a9.dpi = 1600
//! 046d:40a9.dpi_xy = 800,1600
//! 046d:40a9.dpi_levels = 400 [800,1600] 3200
//! 046d:40a9.polling_rate.wired = 4000
//! 046d:40a9.polling_rate.wireless = 1000
//! 046d:40a9.lift_off = low
//! 0c45:80cc.stored_light = on wave 100 3 right rainbow
//! 0c45:80cc.pairs_on = no
//! 1038:22a1.custom_curve.game = 20000100c302...
//! 1038:22a1.custom_curve.game.unfinished = yes
//! 1038:22a1.custom_curve.mic.in_use = no
//! ```
//!
//! The part before the first dot is the device key (`vendor_id:product_id`,
//! lower case hex), then the setting, then, for settings that differ per
//! connection, the connection. Empty lines and lines starting with `#` are
//! ignored. A line with an unknown setting name, an unknown connection or
//! extra parts may come from a newer version: it is not corruption, it is
//! kept as it is and written back on the next save. So is a known setting with a
//! value that is not understood, e.g. the name of a newer version's effect, until
//! the user changes that setting.
//! `pairs_on` is not a setting: it is whether the pairs of keys were switched on or off when the
//! keyboard told that last.
//! `custom_curve` is the last equalizer curve of the user's own, for a headset that
//! forgets it when a preset is chosen: a text of its driver, for the game sound
//! (`game`) or the microphone (`mic`). It is `unfinished` while it is written
//! to the headset, and after that failed: the headset may have a part of it.
//! It is not `in_use` after the headset used a preset: what it uses then is that preset,
//! also changed, and never takes the place of the curve. No line means that it is in use. An
//! unfinished curve has no such line: what comes after it tells anew.
//!
//! These lines are profile 1. For later profiles the parts `p<N>`, `profile` and `profiles` after
//! the device key are reserved, and this version keeps such lines as they are:
//!
//! ```text
//! 046d:40a9.p2.dpi = 3200
//! 046d:40a9.profile = 2
//! 046d:40a9.profiles = 1,2
//! ```
//!
//! What they mean: `docs/ARCHITECTURE.md`, "Profiles in `settings.ini`".
//!
//! If a key appears twice, the last line wins. A leading UTF-8 byte order mark
//! is ignored.
//!
//! The worker applies these values on every (re)connect, except a stored light,
//! which only completes what the keyboard tells, and a curve, which is sent only when
//! the user chooses it. So the file must never stop the app
//! from starting: a line that cannot be understood costs only itself, and the damaged
//! file is kept as a copy ([`crate::data_file`]).
//! Temporary files an interrupted save of an earlier run left next to it
//! (`settings.ini.<pid>.<n>.tmp`) are removed when the file is loaded.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use mygearpanel_core::{
    Brightness, Connection, DebounceLevel, DeviceKind, Dpi, Equalizer, Lighting, PollingRate,
    Setting, SettingKind, SleepTime,
};

use crate::data_file::{DataFile, FileProblem, Loaded, app_data_file, sweep_temp_files};

/// The sleep time of a device that never sleeps, in the file.
const SLEEP_NEVER: &str = "never";

/// The name of a curve of the user's own, in the file.
const CUSTOM_CURVE: &str = "custom_curve";
/// The name of the line that tells whether the pairs of keys are switched on.
const PAIRS_ON: &str = "pairs_on";

/// The last part of the name of the line that a curve is unfinished.
const UNFINISHED: &str = "unfinished";
/// The last part of the name of the line that a curve is not in use.
const IN_USE: &str = "in_use";

/// What a line of the file is wrong with. Only used to word the message
/// that goes to stderr.
type LineError = String;

/// Identifies a device in the settings file: `vendor_id:product_id`.
///
/// For the Logitech PRO X Superlight 2 the product id is always the wireless
/// one (`0x40A9`), on both connections.
///
/// # Examples
///
/// ```
/// use mygearpanel_app::settings_store::DeviceKey;
///
/// let key = DeviceKey::new(0x046D, 0x40A9);
///
/// assert_eq!(key.to_string(), "046d:40a9");
/// assert_eq!("046d:40a9".parse::<DeviceKey>(), Ok(key));
/// assert!("nope".parse::<DeviceKey>().is_err());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceKey {
    vendor_id: u16,
    product_id: u16,
}

impl DeviceKey {
    /// Creates the key of the device with these USB ids.
    #[must_use]
    pub const fn new(vendor_id: u16, product_id: u16) -> Self {
        Self {
            vendor_id,
            product_id,
        }
    }

    /// Returns both ids in one number: the vendor id in the high half, the
    /// product id in the low one.
    #[must_use]
    pub fn as_u32(self) -> u32 {
        (u32::from(self.vendor_id) << 16) | u32::from(self.product_id)
    }

    /// Returns the USB vendor id.
    #[must_use]
    pub const fn vendor_id(self) -> u16 {
        self.vendor_id
    }

    /// Returns the name of a file about this device, which is of `kind`, without its
    /// ending: `keyboard-0c45-80cc`.
    #[must_use]
    pub fn file_stem(self, kind: DeviceKind) -> String {
        let Self {
            vendor_id,
            product_id,
        } = self;
        format!("{}-{vendor_id:04x}-{product_id:04x}", kind.name())
    }
}

impl fmt::Display for DeviceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04x}:{:04x}", self.vendor_id, self.product_id)
    }
}

impl FromStr for DeviceKey {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let hex = |part: &str| {
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
            u16::from_str_radix(part, 16).ok()
        };
        text.split_once(':')
            .and_then(|(vendor, product)| Some(Self::new(hex(vendor)?, hex(product)?)))
            .ok_or_else(|| format!("{text:?} is not vendor_id:product_id"))
    }
}

/// Saved settings of all devices, keyed by device, setting and connection.
///
/// # Examples
///
/// ```
/// use mygearpanel_app::settings_store::{DeviceKey, SettingsStore};
/// use mygearpanel_core::{Dpi, Setting, SettingKind};
///
/// let key = DeviceKey::new(0x046D, 0x40A9);
/// let mut store = SettingsStore::default();
/// store.set(key, Setting::Dpi(Dpi::new(1600)?), None);
///
/// assert_eq!(
///     store.get(key, SettingKind::Dpi, None),
///     Some(Setting::Dpi(Dpi::new(1600)?)),
/// );
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsStore {
    /// The text left of ` = ` (`046d:40a9.polling_rate.wired`) -> value.
    /// Sorted, so the file is written in a stable order.
    entries: BTreeMap<String, Setting>,
    /// The same for values this version does not understand, as they were read.
    /// They are written back rather than what `entries` holds.
    unknown_values: BTreeMap<String, String>,
    /// The curves of the user's own, e.g. of `1038:22a1.custom_curve.game`.
    custom_curves: BTreeMap<String, String>,
    /// Those of them, by the same text, that the headset may have only in part.
    unfinished_curves: BTreeSet<String>,
    /// Those of them, by the same text, since whose last use the headset used a preset.
    unused_curves: BTreeSet<String>,
    /// Whether the pairs of keys are switched on, as each keyboard told last.
    pairs_on: BTreeMap<DeviceKey, bool>,
    /// Lines this version does not understand, kept as they were read.
    unknown_lines: Vec<String>,
}

impl SettingsStore {
    /// Returns the path of the settings file, `%APPDATA%\MyGearPanel\settings.ini`,
    /// or `None` if `APPDATA` is not set or empty.
    #[must_use]
    pub fn default_path() -> Option<PathBuf> {
        app_data_file("settings.ini")
    }

    /// Loads the settings file.
    ///
    /// A missing file gives an empty store. Lines that cannot be understood
    /// are left out (the reason goes to stderr), and so is a file that cannot
    /// be read; the caller learns it from [`Loaded::problem`]. Temporary files
    /// that other processes' saves left behind are removed first.
    #[must_use]
    pub fn load(path: &Path) -> Loaded<Self> {
        sweep_temp_files(path);
        let loaded = DataFile::read(path);
        let (store, errors) = parse(&loaded.content);
        let mut loaded = loaded.map(|_| store);
        for error in errors {
            loaded.set_problem(FileProblem::Damaged, &error);
        }
        loaded
    }

    /// Writes the settings to `file`.
    ///
    /// The text goes to a temporary file of its own in the same folder
    /// first, is flushed to disk and is then renamed over the file, so a
    /// crash in the middle of a write leaves the old file intact. Saves in
    /// the same process run one at a time. The folder is created if it does
    /// not exist.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the folder or file cannot be written.
    pub fn save(&self, file: &mut DataFile) -> io::Result<()> {
        file.write(&self.to_text())
    }
    /// Returns the saved setting of `kind` for `device`, if there is one.
    ///
    /// `connection` selects the per-connection value; pass `None` for
    /// settings that do not depend on it.
    #[must_use]
    pub fn get(
        &self,
        device: DeviceKey,
        kind: SettingKind,
        connection: Option<Connection>,
    ) -> Option<Setting> {
        self.entries
            .get(&entry_key(device, kind, connection))
            .copied()
    }

    /// Returns the light saved for each keyboard that has one.
    pub fn saved_lights(&self) -> impl Iterator<Item = (DeviceKey, Lighting)> {
        self.entries.iter().filter_map(|(key, setting)| {
            let Setting::Lighting(light) = setting else {
                return None;
            };
            let (device, _) = key.split_once('.')?;
            Some((device.parse().ok()?, *light))
        })
    }

    /// Tells whether a setting of `device` is saved, also one whose value this version does
    /// not understand.
    #[must_use]
    pub fn has_settings(&self, device: DeviceKey) -> bool {
        let of_device = format!("{device}.");
        let keys = self.entries.keys().chain(self.unknown_values.keys());
        keys.filter(|key| **key != pairs_key(device))
            .any(|key| key.starts_with(&of_device))
    }

    /// Remembers `setting` for `device`, replacing an earlier value of the
    /// same kind and connection. A headset keeps its settings itself, so
    /// they are not remembered; its curves are ([`set_custom_curve`](Self::set_custom_curve)).
    pub fn set(&mut self, device: DeviceKey, setting: Setting, connection: Option<Connection>) {
        if matches!(setting, Setting::Headset(_)) {
            return;
        }
        let key = entry_key(device, setting.kind(), connection);
        self.unknown_values.remove(&key);
        self.entries.insert(key, setting);
    }

    /// Remembers `setting` as [`set`](Self::set) does, but as what `device` has
    /// now and not as a choice of the user: a value in the file that this version
    /// does not understand stays there.
    pub fn set_read(
        &mut self,
        device: DeviceKey,
        setting: Setting,
        connection: Option<Connection>,
    ) {
        let key = entry_key(device, setting.kind(), connection);
        let unknown = self.unknown_values.remove(&key);
        self.set(device, setting, connection);
        self.unknown_values
            .extend(unknown.map(|value| (key, value)));
    }

    /// Returns the last curve of the user's own that `equalizer` of `device` had,
    /// if one is saved.
    #[must_use]
    pub fn custom_curve(&self, device: DeviceKey, equalizer: Equalizer) -> Option<&str> {
        let curve = self.custom_curves.get(&curve_key(device, equalizer));
        curve.map(String::as_str)
    }

    /// Remembers `curve`, one line of text, for `equalizer` of `device`. Returns
    /// whether it is another one than before.
    pub fn set_custom_curve(
        &mut self,
        device: DeviceKey,
        equalizer: Equalizer,
        curve: String,
    ) -> bool {
        let key = curve_key(device, equalizer);
        let is_new = self.custom_curves.get(&key) != Some(&curve);
        self.custom_curves.insert(key, curve);
        is_new
    }

    /// Tells whether `device` may have only a part of the curve of `equalizer` that
    /// is saved. Without a saved one there is nothing to keep.
    #[must_use]
    pub fn is_curve_unfinished(&self, device: DeviceKey, equalizer: Equalizer) -> bool {
        let key = curve_key(device, equalizer);
        self.custom_curves.contains_key(&key) && self.unfinished_curves.contains(&key)
    }

    /// Remembers whether `device` may have only a part of the saved curve of
    /// `equalizer`. Returns whether that is new.
    pub fn set_curve_unfinished(
        &mut self,
        device: DeviceKey,
        equalizer: Equalizer,
        is_unfinished: bool,
    ) -> bool {
        let key = curve_key(device, equalizer);
        if is_unfinished {
            self.unfinished_curves.insert(key)
        } else {
            self.unfinished_curves.remove(&key)
        }
    }

    /// Tells whether what `equalizer` of `device` has is the saved curve, also changed
    /// since then, and not a preset. Without a saved one there is nothing to keep.
    #[must_use]
    pub fn is_curve_in_use(&self, device: DeviceKey, equalizer: Equalizer) -> bool {
        let key = curve_key(device, equalizer);
        !(self.custom_curves.contains_key(&key) && self.unused_curves.contains(&key))
    }

    /// Remembers whether `equalizer` of `device` uses the saved curve. Returns whether
    /// that is new.
    pub fn set_curve_in_use(
        &mut self,
        device: DeviceKey,
        equalizer: Equalizer,
        is_in_use: bool,
    ) -> bool {
        let key = curve_key(device, equalizer);
        if is_in_use {
            self.unused_curves.remove(&key)
        } else {
            self.unused_curves.insert(key)
        }
    }

    /// Returns whether the pairs of keys of `device` are switched on, as it told last on
    /// any connection, or `None` if it never told.
    #[must_use]
    pub fn pairs_on(&self, device: DeviceKey) -> Option<bool> {
        self.pairs_on.get(&device).copied()
    }

    /// Remembers whether the pairs of keys of `device` are switched on. Returns whether
    /// that is new.
    pub fn set_pairs_on(&mut self, device: DeviceKey, are_on: bool) -> bool {
        self.unknown_values.remove(&pairs_key(device));
        self.pairs_on.insert(device, are_on) != Some(are_on)
    }

    /// Renders the file text.
    fn to_text(&self) -> String {
        let mut text = String::new();
        let known = self.entries.iter();
        let known = known.filter(|(key, _)| !self.unknown_values.contains_key(*key));
        for (key, setting) in known {
            let _ = writeln!(text, "{key} = {}", value_text(*setting));
        }
        for (key, value) in &self.unknown_values {
            let _ = writeln!(text, "{key} = {value}");
        }
        for (key, curve) in &self.custom_curves {
            let _ = writeln!(text, "{key} = {curve}");
        }
        for key in &self.unfinished_curves {
            let _ = writeln!(text, "{key}.{UNFINISHED} = yes");
        }
        for key in self.unused_curves.difference(&self.unfinished_curves) {
            let _ = writeln!(text, "{key}.{IN_USE} = no");
        }
        for (device, are_on) in &self.pairs_on {
            let value = if *are_on { "yes" } else { "no" };
            let _ = writeln!(text, "{} = {value}", pairs_key(*device));
        }
        for line in &self.unknown_lines {
            text.push_str(line);
            text.push('\n');
        }
        text
    }
}

/// Declares the name of every setting in the file, once for writing and reading: a new kind
/// does not compile without a name here, and with one it is read back.
macro_rules! setting_names {
    ($($kind:ident => $name:literal),+ $(,)?) => {
        /// The name of a setting in the file.
        const fn kind_name(kind: SettingKind) -> &'static str {
            match kind {
                $(SettingKind::$kind => $name,)+
                SettingKind::Headset(_) => "headset",
            }
        }

        /// Returns the kind of setting that has `name` in the file; no setting of a
        /// headset is read from it.
        fn kind_from_name(name: &str) -> Option<SettingKind> {
            match name {
                $($name => Some(SettingKind::$kind),)+
                _ => None,
            }
        }
    };
}

setting_names! {
    Dpi => "dpi",
    DpiXy => "dpi_xy",
    DpiLevels => "dpi_levels",
    PollingRate => "polling_rate",
    LiftOff => "lift_off",
    Surface => "surface",
    Switches => "switches",
    ScrollGuard => "scroll_guard",
    Lighting => "lighting",
    Brightness => "brightness",
    Sleep => "sleep",
    Debounce => "debounce",
    StoredLight => "stored_light",
}

/// The name of a connection in the file.
const fn connection_name(connection: Connection) -> &'static str {
    match connection {
        Connection::Wireless => "wireless",
        Connection::Bluetooth => "bluetooth",
        Connection::Wired => "wired",
    }
}

/// `046d:40a9.polling_rate.wired`
fn entry_key(device: DeviceKey, kind: SettingKind, connection: Option<Connection>) -> String {
    let mut key = format!("{device}.{}", kind_name(kind));
    if let Some(connection) = connection {
        key.push('.');
        key.push_str(connection_name(connection));
    }
    key
}

/// `0c45:80cc.pairs_on`
fn pairs_key(device: DeviceKey) -> String {
    format!("{device}.{PAIRS_ON}")
}

/// `1038:22a1.custom_curve.game`
fn curve_key(device: DeviceKey, equalizer: Equalizer) -> String {
    format!("{device}.{CUSTOM_CURVE}.{}", equalizer_name(equalizer))
}

/// The name of an equalizer in the file.
const fn equalizer_name(equalizer: Equalizer) -> &'static str {
    match equalizer {
        Equalizer::Game => "game",
        Equalizer::Mic => "mic",
    }
}

/// The text right of ` = `.
fn value_text(setting: Setting) -> String {
    match setting {
        Setting::Dpi(dpi) => dpi.get().to_string(),
        Setting::DpiXy { x, y } => format!("{},{}", x.get(), y.get()),
        Setting::DpiLevels(levels) => levels.to_string(),
        Setting::PollingRate(rate) => rate.as_hz().to_string(),
        Setting::LiftOff(lift_off) => lift_off.to_string(),
        Setting::Surface(mode) => mode.to_string(),
        Setting::Switches(mode) => mode.to_string(),
        Setting::ScrollGuard(guard) => guard.to_string(),
        Setting::Lighting(lighting) => lighting.to_string(),
        Setting::Brightness(brightness) => brightness.get().to_string(),
        Setting::Sleep(time) => time
            .minutes()
            .map_or_else(|| SLEEP_NEVER.to_owned(), |minutes| minutes.to_string()),
        Setting::Debounce(level) => level.to_string(),
        Setting::StoredLight(light) => light.to_string(),
        // Never in the store, see `SettingsStore::set`.
        Setting::Headset(_) => String::new(),
    }
}

/// Parses the whole file: the settings, and what is wrong with each line that
/// is not understood and cannot be a newer version's.
fn parse(text: &str) -> (SettingsStore, Vec<LineError>) {
    let mut store = SettingsStore::default();
    let mut errors = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Err(reason) = parse_line(&mut store, line) {
            errors.push(format!("line {}: {reason}", index + 1));
        }
    }
    (store, errors)
}

/// Adds what `line` says to `store`.
fn parse_line(store: &mut SettingsStore, line: &str) -> Result<(), LineError> {
    let (key, value) = line
        .split_once('=')
        .ok_or_else(|| format!("no `=` in {line:?}"))?;
    let (key, value) = (key.trim(), value.trim());
    let parts: Vec<&str> = key.split('.').collect();
    let [device, name, rest @ ..] = parts.as_slice() else {
        return Err(format!("{key:?} is not device.setting"));
    };
    let device: DeviceKey = device.parse()?;
    if *name == CUSTOM_CURVE
        && let [name, rest @ ..] = rest
        && let Some(equalizer) = Equalizer::ALL
            .into_iter()
            .find(|&it| equalizer_name(it) == *name)
    {
        if rest.is_empty() {
            store.set_custom_curve(device, equalizer, value.to_owned());
            return Ok(());
        }
        if *rest == [UNFINISHED] && value == "yes" {
            store.set_curve_unfinished(device, equalizer, true);
            return Ok(());
        }
        if *rest == [IN_USE] && value == "no" {
            store.set_curve_in_use(device, equalizer, false);
            return Ok(());
        }
    }
    if *name == PAIRS_ON && rest.is_empty() {
        let are_on = match value {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        };
        if let Some(are_on) = are_on {
            store.set_pairs_on(device, are_on);
        } else {
            store.pairs_on.remove(&device);
            store
                .unknown_values
                .insert(pairs_key(device), value.to_owned());
        }
        return Ok(());
    }
    // Anything else may be written by a newer version: keep it.
    let known = kind_from_name(name).and_then(|kind| match rest {
        [] => Some((kind, None)),
        [name] => connection_from_name(name).map(|connection| (kind, Some(connection))),
        _ => None,
    });
    let Some((kind, connection)) = known else {
        store.unknown_lines.push(line.to_owned());
        return Ok(());
    };
    if let Some(setting) = parse_value(kind, value) {
        store.set(device, setting, connection);
    } else {
        let key = entry_key(device, kind, connection);
        store.entries.remove(&key);
        store.unknown_values.insert(key, value.to_owned());
    }
    Ok(())
}

fn connection_from_name(name: &str) -> Option<Connection> {
    [
        Connection::Wireless,
        Connection::Bluetooth,
        Connection::Wired,
    ]
    .into_iter()
    .find(|connection| connection_name(*connection) == name)
}

/// Parses the value of a setting; `None` if this version does not understand it.
fn parse_value(kind: SettingKind, value: &str) -> Option<Setting> {
    let dpi = |text: &str| Dpi::new(text.trim().parse().ok()?).ok();
    match kind {
        SettingKind::Dpi => dpi(value).map(Setting::Dpi),
        SettingKind::DpiXy => {
            let (x, y) = value.split_once(',')?;
            Some(Setting::DpiXy {
                x: dpi(x)?,
                y: dpi(y)?,
            })
        }
        SettingKind::DpiLevels => value.parse().ok().map(Setting::DpiLevels),
        SettingKind::PollingRate => PollingRate::from_hz(value.parse().ok()?)
            .ok()
            .map(Setting::PollingRate),
        SettingKind::LiftOff => value.parse().ok().map(Setting::LiftOff),
        SettingKind::Surface => value.parse().ok().map(Setting::Surface),
        SettingKind::Switches => value.parse().ok().map(Setting::Switches),
        SettingKind::ScrollGuard => value.parse().ok().map(Setting::ScrollGuard),
        SettingKind::Lighting => value.parse().ok().map(Setting::Lighting),
        SettingKind::Brightness => Brightness::new(value.parse().ok()?)
            .ok()
            .map(Setting::Brightness),
        SettingKind::Sleep if value == SLEEP_NEVER => Some(Setting::Sleep(SleepTime::NEVER)),
        SettingKind::Sleep => SleepTime::after_minutes(value.parse().ok()?)
            .ok()
            .map(Setting::Sleep),
        SettingKind::Debounce => DebounceLevel::new(value.parse().ok()?)
            .ok()
            .map(Setting::Debounce),
        SettingKind::StoredLight => value.parse().ok().map(Setting::StoredLight),
        // Never in the file, see `SettingsStore::set`.
        SettingKind::Headset(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use mygearpanel_core::{LiftOff, Lighting, ScrollGuard};

    use super::*;
    use crate::data_file::with_suffix;

    const KEY: DeviceKey = DeviceKey::new(0x046d, 0x40a9);

    /// A fresh folder under the system temp folder; removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("mygearpanel-{name}-{}", std::process::id()));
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

    fn assert_no_temp_files(folder: &Path) {
        let leftovers: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().ends_with(".tmp"))
            .collect();

        assert!(leftovers.is_empty(), "left behind: {leftovers:?}");
    }

    fn dpi(value: u32) -> Dpi {
        Dpi::new(value).unwrap()
    }

    #[test]
    fn duplicate_key_keeps_the_last_line() {
        let dir = TempDir::new("duplicate");
        let path = dir.file();
        fs::write(&path, "046d:40a9.dpi = 800\n046d:40a9.dpi = 1600\n").unwrap();

        let store = SettingsStore::load(&path).content;

        assert_eq!(
            store.get(KEY, SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );
        // Not corruption: the file stays where it is.
        assert!(path.exists());
    }

    #[test]
    fn curves_are_read_and_written_back() {
        let headset = DeviceKey::new(0x1038, 0x22a1);
        let text = "1038:22a1.custom_curve.game = 2000\n1038:22a1.custom_curve.mic = 1f00\n";

        let (mut store, errors) = parse(text);

        assert_eq!(errors, [""; 0]);
        assert_eq!(store.custom_curve(headset, Equalizer::Game), Some("2000"));
        assert_eq!(store.custom_curve(headset, Equalizer::Mic), Some("1f00"));
        assert_eq!(store.custom_curve(KEY, Equalizer::Game), None);
        assert_eq!(store.to_text(), text);
        assert!(!store.set_custom_curve(headset, Equalizer::Game, "2000".to_owned()));
        assert!(store.set_custom_curve(headset, Equalizer::Game, "2100".to_owned()));
        assert_eq!(store.to_text(), text.replace("2000", "2100"));
    }

    #[test]
    fn unfinished_curve_is_read_and_written_back() {
        let headset = DeviceKey::new(0x1038, 0x22a1);
        let curve = "1038:22a1.custom_curve.game = 2000\n";
        let text = format!("{curve}1038:22a1.custom_curve.game.unfinished = yes\n");

        let (mut store, errors) = parse(&text);

        assert_eq!(errors, [""; 0]);
        assert_eq!(store.custom_curve(headset, Equalizer::Game), Some("2000"));
        assert!(store.is_curve_unfinished(headset, Equalizer::Game));
        assert!(!store.is_curve_unfinished(headset, Equalizer::Mic));
        assert_eq!(store.to_text(), text);
        assert!(!store.set_curve_unfinished(headset, Equalizer::Game, true));
        assert!(store.set_curve_unfinished(headset, Equalizer::Game, false));
        assert_eq!(store.to_text(), curve);

        let (store, _) = parse(&text.replace(curve, ""));
        assert!(!store.is_curve_unfinished(headset, Equalizer::Game));
    }

    #[test]
    fn curve_not_in_use_is_read_and_written_back() {
        let headset = DeviceKey::new(0x1038, 0x22A1);
        let curve = "1038:22a1.custom_curve.game = 2000\n";
        let text = format!("{curve}1038:22a1.custom_curve.game.in_use = no\n");

        let (mut store, errors) = parse(&text);

        assert_eq!(errors, Vec::<LineError>::new());
        assert!(!store.is_curve_in_use(headset, Equalizer::Game));
        assert!(store.is_curve_in_use(headset, Equalizer::Mic));
        assert_eq!(store.to_text(), text);
        assert!(!store.set_curve_in_use(headset, Equalizer::Game, false));
        assert!(store.set_curve_in_use(headset, Equalizer::Game, true));
        assert_eq!(store.to_text(), curve);
        // Alone it says nothing.
        let (store, _) = parse(&text.replace(curve, ""));
        assert!(store.is_curve_in_use(headset, Equalizer::Game));
    }

    #[test]
    fn switch_of_the_pairs_is_read_and_written_back() {
        let keyboard = DeviceKey::new(0x0c45, 0x80cc);
        for (value, are_on) in [("yes", true), ("no", false)] {
            let text = format!("0c45:80cc.pairs_on = {value}\n");

            let (mut store, errors) = parse(&text);

            assert_eq!(errors, [""; 0]);
            assert_eq!(store.pairs_on(keyboard), Some(are_on));
            assert_eq!(store.pairs_on(KEY), None);
            assert_eq!(store.to_text(), text);
            assert!(!store.set_pairs_on(keyboard, are_on));
            assert!(store.set_pairs_on(keyboard, !are_on));
            assert_eq!(store.pairs_on(keyboard), Some(!are_on));
        }
    }

    #[test]
    fn switch_of_the_pairs_that_is_not_understood_stays_until_the_next_report() {
        let keyboard = DeviceKey::new(0x0c45, 0x80cc);
        let broken = "0c45:80cc.pairs_on = maybe\n";
        let other = "0c45:80cc.pairs_on.usb = yes\n";
        let text = format!("{broken}{other}");

        let (mut store, errors) = parse(&text);

        assert_eq!(errors, [""; 0]);
        assert_eq!(store.pairs_on(keyboard), None);
        assert_eq!(store.to_text(), text);
        // The last line wins, as for every other entry.
        let (after, _) = parse(&format!("0c45:80cc.pairs_on = yes\n{text}"));
        assert_eq!(after, store);
        assert!(store.set_pairs_on(keyboard, false));
        assert_eq!(store.to_text(), format!("0c45:80cc.pairs_on = no\n{other}"));
    }

    #[test]
    fn curve_of_an_unknown_equalizer_stays_in_the_file() {
        let text = "1038:22a1.custom_curve.hub = 2000\n1038:22a1.custom_curve = 1\n";

        let (store, errors) = parse(text);

        assert_eq!(errors, [""; 0]);
        assert_eq!(store.to_text(), text);
    }

    #[test]
    fn load_removes_temp_files_of_earlier_runs_only() {
        let dir = TempDir::new("sweep");
        let path = dir.file();
        let stale = dir.0.join("settings.ini.4000000001.7.tmp");
        let own = dir
            .0
            .join(format!("settings.ini.{}.7.tmp", std::process::id()));
        let unrelated = [
            dir.0.join("other.txt.4000000001.7.tmp"),
            dir.0.join("settings.ini.notes.tmp"),
            dir.0.join("settings.ini.bad"),
        ];
        for file in std::iter::once(&stale).chain([&own]).chain(&unrelated) {
            fs::write(file, "").unwrap();
        }

        let _ = SettingsStore::load(&path).content;

        assert!(!stale.exists());
        assert!(own.exists());
        for file in &unrelated {
            assert!(file.exists(), "{}", file.display());
        }
    }

    #[test]
    fn round_trip_keeps_all_settings() {
        let dir = TempDir::new("round-trip");
        let mut store = SettingsStore::default();
        store.set(KEY, Setting::Dpi(dpi(1600)), None);
        store.set(
            KEY,
            Setting::DpiXy {
                x: dpi(800),
                y: dpi(1600),
            },
            None,
        );
        store.set(KEY, Setting::LiftOff(LiftOff::Low), None);
        store.set(
            KEY,
            Setting::PollingRate(PollingRate::Hz4000),
            Some(Connection::Wired),
        );
        store.set(
            KEY,
            Setting::PollingRate(PollingRate::Hz1000),
            Some(Connection::Bluetooth),
        );
        let keyboard = DeviceKey::new(0x1038, 0x1610);
        store.set(
            keyboard,
            Setting::Lighting(Lighting::Static(mygearpanel_core::RgbColor::new(
                0x00, 0xCC, 0xFF,
            ))),
            None,
        );
        store.set(
            keyboard,
            Setting::Brightness(Brightness::new(75).unwrap()),
            None,
        );
        let sleep = Setting::Sleep(SleepTime::after_minutes(5).unwrap());
        store.set(keyboard, sleep, None);
        let debounce = Setting::Debounce(DebounceLevel::new(4).unwrap());
        store.set(keyboard, debounce, None);
        let light = Setting::StoredLight("on wave 100 3 right 00ccff".parse().unwrap());
        store.set(keyboard, light, None);

        store.save(&mut DataFile::new(dir.file())).unwrap();
        let loaded = SettingsStore::load(&dir.file()).content;

        assert_eq!(loaded, store);
        assert_eq!(
            loaded.get(KEY, SettingKind::DpiXy, None),
            Some(Setting::DpiXy {
                x: dpi(800),
                y: dpi(1600)
            })
        );
        assert_eq!(
            loaded.get(keyboard, SettingKind::Lighting, None),
            Some(Setting::Lighting(Lighting::Static(
                mygearpanel_core::RgbColor::new(0x00, 0xCC, 0xFF)
            )))
        );
        assert_eq!(
            loaded.get(keyboard, SettingKind::Brightness, None),
            Some(Setting::Brightness(Brightness::new(75).unwrap()))
        );
        assert_eq!(loaded.get(keyboard, SettingKind::Sleep, None), Some(sleep));
        assert_eq!(
            loaded.get(keyboard, SettingKind::Debounce, None),
            Some(debounce)
        );
        assert_eq!(
            loaded.get(keyboard, SettingKind::StoredLight, None),
            Some(light)
        );
        assert_no_temp_files(&dir.0);
    }

    #[test]
    fn onboard_lighting_and_zero_brightness_survive_a_round_trip() {
        let dir = TempDir::new("lighting-variants");
        let keyboard = DeviceKey::new(0x1038, 0x1610);
        let mut store = SettingsStore::default();
        store.set(keyboard, Setting::Lighting(Lighting::Onboard), None);
        store.set(
            keyboard,
            Setting::Brightness(Brightness::new(0).unwrap()),
            None,
        );
        store.save(&mut DataFile::new(dir.file())).unwrap();

        assert_eq!(SettingsStore::load(&dir.file()).content, store);
    }

    #[test]
    fn every_new_setting_survives_a_round_trip() {
        use mygearpanel_core::{ScrollGuard, SurfaceMode, SwitchMode};

        let dir = TempDir::new("mouse-modes");
        for (surface, switches, guard) in [
            (SurfaceMode::Auto, SwitchMode::Hybrid, ScrollGuard::OFF),
            (
                SurfaceMode::Gaming,
                SwitchMode::Optical,
                ScrollGuard::DEFAULT,
            ),
            (
                SurfaceMode::Standard,
                SwitchMode::Hybrid,
                ScrollGuard::after_ms(1000).unwrap(),
            ),
        ] {
            let mut store = SettingsStore::default();
            store.set(KEY, Setting::Surface(surface), None);
            store.set(KEY, Setting::Switches(switches), None);
            store.set(KEY, Setting::ScrollGuard(guard), None);
            store.save(&mut DataFile::new(dir.file())).unwrap();

            let loaded = SettingsStore::load(&dir.file()).content;

            assert_eq!(loaded, store);
            assert_eq!(
                loaded.get(KEY, SettingKind::ScrollGuard, None),
                Some(Setting::ScrollGuard(guard))
            );
        }
        let text = fs::read_to_string(dir.file()).unwrap();
        for line in [
            "surface = standard",
            "switches = hybrid",
            "scroll_guard = 1000",
        ] {
            assert!(text.contains(line), "{text}");
        }
    }

    #[test]
    fn sleep_time_is_read_as_minutes_or_never() {
        let parse = |value| parse_value(SettingKind::Sleep, value);

        assert_eq!(parse("never"), Some(Setting::Sleep(SleepTime::NEVER)));
        assert_eq!(
            parse("30"),
            Some(Setting::Sleep(SleepTime::after_minutes(30).unwrap()))
        );
        assert_eq!(value_text(Setting::Sleep(SleepTime::NEVER)), "never");
        for bad in ["0", "31", "300", "soon"] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn debounce_level_is_read_as_its_number() {
        let parse = |value| parse_value(SettingKind::Debounce, value);
        let highest = Setting::Debounce(DebounceLevel::new(5).unwrap());

        assert_eq!(parse("5"), Some(highest));
        assert_eq!(value_text(highest), "5");
        for bad in ["0", "6", "300", "fast"] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn value_of_a_newer_version_is_kept_until_the_setting_changes() {
        let dir = TempDir::new("newer-value");
        for (line, setting, connection) in [
            (
                "046d:40a9.polling_rate.wired = 16000",
                Setting::PollingRate(PollingRate::Hz1000),
                Some(Connection::Wired),
            ),
            (
                "046d:40a9.lighting = rainbow",
                Setting::Lighting(Lighting::Onboard),
                None,
            ),
            (
                "046d:40a9.stored_light = on laser 100 3 right rainbow",
                Setting::StoredLight("on wave 100 3 right 00ccff".parse().unwrap()),
                None,
            ),
        ] {
            let text = format!("046d:40a9.dpi = 1600\n{line}\n");

            let (loaded, copy) = load_and_save(&dir, text.as_bytes());

            assert_eq!((loaded.problem, copy), (None, None), "{line}");
            assert_eq!(fs::read_to_string(dir.file()).unwrap(), text);
            let mut store = loaded.content;
            assert_eq!(store.get(KEY, setting.kind(), connection), None);

            // What the device has now is used, and the line stays.
            store.set_read(KEY, setting, connection);
            assert_eq!(store.get(KEY, setting.kind(), connection), Some(setting));
            assert_eq!(store.to_text(), text);

            store.set(KEY, setting, connection);
            assert!(!store.to_text().contains(line), "{}", store.to_text());
            assert!(store.to_text().contains(&value_text(setting)));
        }
    }

    #[test]
    fn levels_are_read_and_written_back() {
        let text = "046d:40a9.dpi = 1600\n046d:40a9.dpi_levels = 400 [800] 1600,1700\n";

        let (store, errors) = parse(text);

        assert_eq!(errors, [""; 0]);
        let levels = Setting::DpiLevels("400 [800] 1600,1700".parse().unwrap());
        assert_eq!(store.get(KEY, SettingKind::DpiLevels, None), Some(levels));
        assert_eq!(store.to_text(), text);
    }

    #[test]
    fn line_of_levels_that_is_not_understood_is_kept() {
        for value in ["400 800", "[400] [800]", "[10]", "[400] 1 2 3 4 5"] {
            let text = format!("046d:40a9.dpi_levels = {value}\n");

            let (mut store, errors) = parse(&text);

            assert_eq!(errors, [""; 0]);
            assert_eq!(store.get(KEY, SettingKind::DpiLevels, None), None);
            assert_eq!(store.to_text(), text);

            store.set(KEY, Setting::DpiLevels("[800]".parse().unwrap()), None);
            assert_eq!(store.to_text(), "046d:40a9.dpi_levels = [800]\n");
        }
    }

    #[test]
    fn last_line_of_a_setting_wins_also_with_an_unknown_value() {
        let (known, newer) = ("046d:40a9.lift_off = low", "046d:40a9.lift_off = tiny");
        for (first, last) in [(known, newer), (newer, known)] {
            let (store, errors) = parse(&format!("{first}\n{last}\n"));

            assert_eq!(store.to_text(), format!("{last}\n"));
            assert_eq!(errors, [""; 0]);
        }
    }

    #[test]
    fn polling_rate_is_kept_per_connection() {
        let mut store = SettingsStore::default();
        store.set(
            KEY,
            Setting::PollingRate(PollingRate::Hz8000),
            Some(Connection::Wired),
        );
        store.set(
            KEY,
            Setting::PollingRate(PollingRate::Hz1000),
            Some(Connection::Wireless),
        );

        assert_eq!(
            store.get(KEY, SettingKind::PollingRate, Some(Connection::Wired)),
            Some(Setting::PollingRate(PollingRate::Hz8000))
        );
        assert_eq!(
            store.get(KEY, SettingKind::PollingRate, Some(Connection::Wireless)),
            Some(Setting::PollingRate(PollingRate::Hz1000))
        );
        assert_eq!(store.get(KEY, SettingKind::PollingRate, None), None);
    }

    #[test]
    fn set_replaces_an_earlier_value() {
        let mut store = SettingsStore::default();
        store.set(KEY, Setting::Dpi(dpi(800)), None);

        store.set(KEY, Setting::Dpi(dpi(1600)), None);

        assert_eq!(
            store.get(KEY, SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );
    }

    #[test]
    fn missing_file_is_empty_store() {
        let dir = TempDir::new("missing");

        let store = SettingsStore::load(&dir.file()).content;

        assert_eq!(store, SettingsStore::default());
        assert!(!with_suffix(&dir.file(), ".bad").exists());
    }

    /// Writes `bytes` as the settings file, loads it and saves it again.
    /// Returns what was loaded and the content of the kept copy.
    fn load_and_save(dir: &TempDir, bytes: &[u8]) -> (Loaded<SettingsStore>, Option<Vec<u8>>) {
        fs::write(dir.file(), bytes).unwrap();
        let mut loaded = SettingsStore::load(&dir.file());
        assert_eq!(fs::read(dir.file()).unwrap(), bytes, "changed by loading");
        loaded.content.save(&mut loaded.file).unwrap();
        (loaded, fs::read(with_suffix(&dir.file(), ".bad")).ok())
    }

    #[test]
    fn damaged_line_costs_only_itself_and_the_file_is_copied() {
        for damage in [
            &b"garbage"[..],
            b"046d.dpi = 1600",
            b"\xff\xfe\x00\x80",
            b"\0\0\0\0",
        ] {
            let dir = TempDir::new("damaged");
            let bytes = [damage, b"\n046d:40a9.dpi = 1600\n"].concat();

            let (loaded, copy) = load_and_save(&dir, &bytes);

            let mut expected = SettingsStore::default();
            expected.set(KEY, Setting::Dpi(dpi(1600)), None);
            assert_eq!(loaded.content, expected);
            assert_eq!(loaded.problem, Some(FileProblem::Damaged));
            assert_eq!(copy, Some(bytes));
            // The damage is gone from the file, so it is reported once.
            let again = SettingsStore::load(&dir.file());
            assert_eq!(again.content, expected);
            assert_eq!(again.problem, None);
        }
    }

    #[test]
    fn only_the_first_save_copies_the_damaged_file() {
        let dir = TempDir::new("one-copy");
        let (mut loaded, _) = load_and_save(&dir, b"garbage\n");

        loaded.content.save(&mut loaded.file).unwrap();

        assert!(!with_suffix(&dir.file(), ".bad.1").exists());
    }

    #[test]
    fn what_cannot_be_copied_is_moved_aside() {
        let dir = TempDir::new("folder");
        // A folder in place of the file cannot be read or copied.
        fs::create_dir(dir.file()).unwrap();
        let mut loaded = SettingsStore::load(&dir.file());

        loaded.content.save(&mut loaded.file).unwrap();

        assert_eq!(loaded.problem, Some(FileProblem::Unreadable));
        assert!(dir.file().is_file());
        assert!(with_suffix(&dir.file(), ".bad").is_dir());
    }

    #[cfg(windows)]
    #[test]
    fn save_that_fails_leaves_the_damaged_file_and_no_copy() {
        use std::os::windows::fs::OpenOptionsExt;

        const FILE_SHARE_READ: u32 = 1;
        let dir = TempDir::new("replace-fails");
        fs::write(dir.file(), "garbage\n").unwrap();
        let mut loaded = SettingsStore::load(&dir.file());
        // The file can be read and copied, but not replaced.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(dir.file())
            .unwrap();

        assert!(loaded.content.save(&mut loaded.file).is_err());

        drop(held);
        let bad = with_suffix(&dir.file(), ".bad");
        assert!(!bad.exists());
        assert_eq!(fs::read_to_string(dir.file()).unwrap(), "garbage\n");
        assert_no_temp_files(&dir.0);
        // The next save still keeps the copy.
        loaded.content.save(&mut loaded.file).unwrap();
        assert_eq!(fs::read_to_string(bad).unwrap(), "garbage\n");
    }

    #[cfg(windows)]
    #[test]
    fn file_held_for_a_moment_is_read_after_all() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = TempDir::new("held-shortly");
        fs::write(dir.file(), "046d:40a9.dpi = 1600\n").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.file())
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            drop(held);
        });

        let loaded = SettingsStore::load(&dir.file());

        release.join().unwrap();
        assert_eq!(loaded.problem, None);
        assert_ne!(loaded.content, SettingsStore::default());
    }

    /// Another program that holds the file, e.g. a virus scanner.
    #[cfg(windows)]
    #[test]
    fn file_another_program_holds_is_never_written_over() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = TempDir::new("held");
        let text = "046d:40a9.dpi = 1600\n";
        fs::write(dir.file(), text).unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.file())
            .unwrap();
        let mut loaded = SettingsStore::load(&dir.file());
        let mut store = loaded.content;
        store.set(KEY, Setting::LiftOff(LiftOff::High), None);
        assert_eq!(loaded.problem, Some(FileProblem::Unreadable));
        assert!(store.save(&mut loaded.file).is_err());

        drop(held);
        assert_eq!(fs::read_to_string(dir.file()).unwrap(), text);
        store.save(&mut loaded.file).unwrap();

        let bad = with_suffix(&dir.file(), ".bad");
        assert_eq!(fs::read_to_string(bad).unwrap(), text);
        assert_eq!(SettingsStore::load(&dir.file()).content, store);
    }
    #[test]
    fn unknown_lines_are_kept_when_saving() {
        let dir = TempDir::new("unknown");
        let unknown = [
            "046d:40a9.sleep_timeout = 5",
            "046d:40a9.polling_rate.bluetooth = 125",
            "046d:40a9.dpi.wired.x = 1",
        ];
        let text = format!(
            "# comment\n\n046d:40a9.dpi = 1600\n{}\n",
            unknown.join("\n")
        );
        fs::write(dir.file(), text).unwrap();

        let mut store = SettingsStore::load(&dir.file()).content;
        store.set(KEY, Setting::LiftOff(LiftOff::High), None);
        store.save(&mut DataFile::new(dir.file())).unwrap();

        let saved = fs::read_to_string(dir.file()).unwrap();
        for line in unknown {
            assert!(saved.lines().any(|saved| saved == line), "lost {line}");
        }
        assert!(!with_suffix(&dir.file(), ".bad").exists());
        let reloaded = SettingsStore::load(&dir.file()).content;
        assert_eq!(
            reloaded.get(KEY, SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );
        assert_eq!(
            reloaded.get(KEY, SettingKind::LiftOff, None),
            Some(Setting::LiftOff(LiftOff::High))
        );
    }

    #[test]
    fn has_settings_tells_devices_apart() {
        for (line, expected) in [
            ("046d:40a9.dpi = 1600", true),
            ("046d:40a9.polling_rate.wired = 1000", true),
            ("046d:40a9.lift_off = tiny", true),
            ("046d:40aa.dpi = 1600", false),
            ("046d:40a9.custom_curve.game = 2000", false),
            ("046d:40a9.pairs_on = yes", false),
            ("046d:40a9.pairs_on = maybe", false),
            ("046d:40a9.sleep_timeout = 5", false),
            ("046d:40a9.p2.dpi = 3200", false),
            ("", false),
        ] {
            let (store, _) = parse(line);

            assert_eq!(store.has_settings(KEY), expected, "{line}");
        }
    }

    #[test]
    fn lines_of_later_profiles_are_kept_word_for_word() {
        let dir = TempDir::new("later-profiles");
        let text = "046d:40a9.dpi = 800\n046d:40a9.polling_rate.wireless = 1000\n\
                    046d:40a9.scroll_guard = off\n046d:40a9.p2.dpi = 3200\n\
                    046d:40a9.p2.polling_rate.wireless = 4000\n046d:40a9.profile = 2\n\
                    046d:40a9.profiles = 1,2\n";

        let (loaded, copy) = load_and_save(&dir, text.as_bytes());

        assert_eq!((loaded.problem, copy), (None, None));
        assert_eq!(fs::read_to_string(dir.file()).unwrap(), text);
        for (setting, connection) in [
            (Setting::Dpi(dpi(800)), None),
            (
                Setting::PollingRate(PollingRate::Hz1000),
                Some(Connection::Wireless),
            ),
            (Setting::ScrollGuard(ScrollGuard::OFF), None),
        ] {
            let saved = loaded.content.get(KEY, setting.kind(), connection);
            assert_eq!(saved, Some(setting));
        }
    }

    #[test]
    fn concurrent_saves_leave_one_complete_file() {
        let dir = TempDir::new("concurrent");
        let path = dir.file();
        let handles: Vec<_> = [800, 3200]
            .into_iter()
            .map(|value| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let mut store = SettingsStore::default();
                    store.set(KEY, Setting::Dpi(dpi(value)), None);
                    store.set(KEY, Setting::LiftOff(LiftOff::Low), None);
                    for _ in 0..50 {
                        store.save(&mut DataFile::new(&path)).unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }

        let loaded = SettingsStore::load(&path).content;

        let dpi_saved = loaded.get(KEY, SettingKind::Dpi, None);
        assert!(
            dpi_saved == Some(Setting::Dpi(dpi(800))) || dpi_saved == Some(Setting::Dpi(dpi(3200)))
        );
        assert!(loaded.get(KEY, SettingKind::LiftOff, None).is_some());
        assert!(!with_suffix(&path, ".bad").exists());
        assert_no_temp_files(&dir.0);
    }

    #[test]
    fn second_corruption_keeps_the_first_bad_file() {
        let dir = TempDir::new("two-bad");
        let _ = load_and_save(&dir, b"first\n");
        let _ = load_and_save(&dir, b"second\n");

        let bad = with_suffix(&dir.file(), ".bad");
        assert_eq!(fs::read_to_string(&bad).unwrap(), "first\n");
        let bad_1 = with_suffix(&bad, ".1");
        assert_eq!(fs::read_to_string(bad_1).unwrap(), "second\n");
    }

    #[test]
    fn leading_byte_order_mark_is_ignored() {
        let dir = TempDir::new("bom");
        fs::write(dir.file(), "\u{feff}046d:40a9.dpi = 1600\n").unwrap();

        let store = SettingsStore::load(&dir.file()).content;

        assert_eq!(
            store.get(KEY, SettingKind::Dpi, None),
            Some(Setting::Dpi(dpi(1600)))
        );
        assert!(!with_suffix(&dir.file(), ".bad").exists());
    }

    #[test]
    fn every_lift_off_and_polling_rate_survives_a_round_trip() {
        let dir = TempDir::new("variants");
        let mut store = SettingsStore::default();
        for (index, lift_off) in [LiftOff::Low, LiftOff::Medium, LiftOff::High]
            .into_iter()
            .enumerate()
        {
            let device = DeviceKey::new(0x046d, u16::try_from(index).unwrap());
            store.set(device, Setting::LiftOff(lift_off), None);
        }
        for rate in PollingRate::ALL {
            let device = DeviceKey::new(0x1234, u16::try_from(rate.as_hz()).unwrap());
            store.set(device, Setting::PollingRate(rate), Some(Connection::Wired));
        }

        store.save(&mut DataFile::new(dir.file())).unwrap();

        assert_eq!(SettingsStore::load(&dir.file()).content, store);
    }

    #[test]
    fn device_key_parses_only_what_it_prints() {
        assert_eq!("046d:40a9".parse::<DeviceKey>(), Ok(KEY));
        assert_eq!("46D:40A9".parse::<DeviceKey>(), Ok(KEY));
        for bad in [
            "",
            "046d",
            "046d:",
            ":40a9",
            "+46d:40a9",
            "12345:1",
            "xx:yy",
        ] {
            assert!(bad.parse::<DeviceKey>().is_err(), "accepted {bad:?}");
        }
    }
    #[test]
    fn save_replaces_an_existing_file_and_creates_the_folder() {
        let dir = TempDir::new("replace");
        let path = dir.0.join("MyGearPanel").join("settings.ini");
        let mut store = SettingsStore::default();
        store.set(KEY, Setting::Dpi(dpi(800)), None);
        store.save(&mut DataFile::new(&path)).unwrap();
        store.set(KEY, Setting::Dpi(dpi(3200)), None);

        store.save(&mut DataFile::new(&path)).unwrap();

        assert_eq!(SettingsStore::load(&path).content, store);
        assert_no_temp_files(path.parent().unwrap());
    }
}
