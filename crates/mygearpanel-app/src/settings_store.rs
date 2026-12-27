//! The settings MyGearPanel remembers for each device.
//!
//! They live in a small text file, `%APPDATA%\MyGearPanel\settings.txt`, one
//! setting per line:
//!
//! ```text
//! 046d:40a9.dpi = 1600
//! 046d:40a9.dpi_xy = 800,1600
//! 046d:40a9.polling_rate.wired = 4000
//! 046d:40a9.polling_rate.wireless = 1000
//! 046d:40a9.lift_off = low
//! 0c45:80cc.stored_light = on wave 100 3 right rainbow
//! ```
//!
//! The part before the first dot is the device key (`vendor_id:product_id`,
//! lower case hex), then the setting, then, for settings that differ per
//! connection, the connection. Empty lines and lines starting with `#` are
//! ignored. A line with an unknown setting name, an unknown connection or
//! extra parts may come from a newer version: it is not corruption, it is
//! kept as it is and written back on the next save. A value that is not
//! understood counts as damaged, also the name of a newer version's effect.
//! If a key appears twice, the last line wins. A leading UTF-8 byte order mark
//! is ignored.
//!
//! The worker applies these values on every (re)connect, except a stored light,
//! which only completes what the keyboard tells. So the file must never stop the app
//! from starting: a line that cannot be understood costs only itself, and the damaged
//! file is kept as a copy ([`crate::data_file`]).
//! Temporary files an interrupted save of an earlier run left next to it
//! (`settings.txt.<pid>.<n>.tmp`) are removed when the file is loaded.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use mygearpanel_core::{
    Brightness, Connection, Dpi, LiftOff, Lighting, PollingRate, Setting, SettingKind, SleepTime,
    StoredLight,
};

use crate::data_file::{DataFile, FileProblem, Loaded, app_data_file, sweep_temp_files};

/// The sleep time of a device that never sleeps, in the file.
const SLEEP_NEVER: &str = "never";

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
    /// Lines this version does not understand, kept as they were read.
    unknown_lines: Vec<String>,
}

impl SettingsStore {
    /// Returns the path of the settings file, `%APPDATA%\MyGearPanel\settings.txt`,
    /// or `None` if `APPDATA` is not set or empty.
    #[must_use]
    pub fn default_path() -> Option<PathBuf> {
        app_data_file("settings.txt")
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

    /// Remembers `setting` for `device`, replacing an earlier value of the
    /// same kind and connection. A headset keeps its settings itself, so
    /// they are not remembered.
    pub fn set(&mut self, device: DeviceKey, setting: Setting, connection: Option<Connection>) {
        if matches!(setting, Setting::Headset(_)) {
            return;
        }
        let key = entry_key(device, setting.kind(), connection);
        self.entries.insert(key, setting);
    }

    /// Renders the file text.
    fn to_text(&self) -> String {
        let mut text = String::new();
        for (key, setting) in &self.entries {
            text.push_str(key);
            text.push_str(" = ");
            text.push_str(&value_text(*setting));
            text.push('\n');
        }
        for line in &self.unknown_lines {
            text.push_str(line);
            text.push('\n');
        }
        text
    }
}

/// The name of a setting in the file.
const fn kind_name(kind: SettingKind) -> &'static str {
    match kind {
        SettingKind::Dpi => "dpi",
        SettingKind::DpiXy => "dpi_xy",
        SettingKind::PollingRate => "polling_rate",
        SettingKind::LiftOff => "lift_off",
        SettingKind::Lighting => "lighting",
        SettingKind::Brightness => "brightness",
        SettingKind::Sleep => "sleep",
        SettingKind::StoredLight => "stored_light",
        SettingKind::Headset(_) => "headset",
    }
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

/// The text right of ` = `.
fn value_text(setting: Setting) -> String {
    match setting {
        Setting::Dpi(dpi) => dpi.get().to_string(),
        Setting::DpiXy { x, y } => format!("{},{}", x.get(), y.get()),
        Setting::PollingRate(rate) => rate.as_hz().to_string(),
        Setting::LiftOff(lift_off) => lift_off.to_string(),
        Setting::Lighting(lighting) => lighting.to_string(),
        Setting::Brightness(brightness) => brightness.get().to_string(),
        Setting::Sleep(time) => time
            .minutes()
            .map_or_else(|| SLEEP_NEVER.to_owned(), |minutes| minutes.to_string()),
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
    store.set(device, parse_value(kind, value)?, connection);
    Ok(())
}
fn kind_from_name(name: &str) -> Option<SettingKind> {
    [
        SettingKind::Dpi,
        SettingKind::DpiXy,
        SettingKind::PollingRate,
        SettingKind::LiftOff,
        SettingKind::Lighting,
        SettingKind::Brightness,
        SettingKind::Sleep,
        SettingKind::StoredLight,
    ]
    .into_iter()
    .find(|kind| kind_name(*kind) == name)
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

fn parse_value(kind: SettingKind, value: &str) -> Result<Setting, LineError> {
    let number = |text: &str| {
        text.trim()
            .parse::<u32>()
            .map_err(|_| format!("{text:?} is not a number"))
    };
    let dpi = |text: &str| Dpi::new(number(text)?).map_err(|err| err.to_string());
    match kind {
        SettingKind::Dpi => Ok(Setting::Dpi(dpi(value)?)),
        SettingKind::DpiXy => {
            let (x, y) = value
                .split_once(',')
                .ok_or_else(|| format!("{value:?} is not x,y"))?;
            Ok(Setting::DpiXy {
                x: dpi(x)?,
                y: dpi(y)?,
            })
        }
        SettingKind::PollingRate => PollingRate::from_hz(number(value)?)
            .map(Setting::PollingRate)
            .map_err(|err| err.to_string()),
        SettingKind::LiftOff => value
            .parse::<LiftOff>()
            .map(Setting::LiftOff)
            .map_err(|err| err.to_string()),
        SettingKind::Lighting => value
            .parse::<Lighting>()
            .map(Setting::Lighting)
            .map_err(|err| err.to_string()),
        SettingKind::Brightness => {
            let raw = number(value)?;
            let percent = u8::try_from(raw).map_err(|_| {
                format!("{raw} is outside {}..={}", Brightness::MIN, Brightness::MAX)
            })?;
            Brightness::new(percent)
                .map(Setting::Brightness)
                .map_err(|err| err.to_string())
        }
        SettingKind::Sleep if value == SLEEP_NEVER => Ok(Setting::Sleep(SleepTime::NEVER)),
        SettingKind::Sleep => {
            let raw = number(value)?;
            let minutes = u8::try_from(raw)
                .map_err(|_| format!("{raw} is outside {}..={}", SleepTime::MIN, SleepTime::MAX))?;
            SleepTime::after_minutes(minutes)
                .map(Setting::Sleep)
                .map_err(|err| err.to_string())
        }
        SettingKind::StoredLight => value
            .parse::<StoredLight>()
            .map(Setting::StoredLight)
            .map_err(|err| err.to_string()),
        SettingKind::Headset(_) => Err("headset settings are not saved".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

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
            self.0.join("settings.txt")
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
    fn load_removes_temp_files_of_earlier_runs_only() {
        let dir = TempDir::new("sweep");
        let path = dir.file();
        let stale = dir.0.join("settings.txt.4000000001.7.tmp");
        let own = dir
            .0
            .join(format!("settings.txt.{}.7.tmp", std::process::id()));
        let unrelated = [
            dir.0.join("other.txt.4000000001.7.tmp"),
            dir.0.join("settings.txt.notes.tmp"),
            dir.0.join("settings.txt.bad"),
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
    fn sleep_time_is_read_as_minutes_or_never() {
        let parse = |value| parse_value(SettingKind::Sleep, value);

        assert_eq!(parse("never"), Ok(Setting::Sleep(SleepTime::NEVER)));
        assert_eq!(
            parse("30"),
            Ok(Setting::Sleep(SleepTime::after_minutes(30).unwrap()))
        );
        assert_eq!(value_text(Setting::Sleep(SleepTime::NEVER)), "never");
        for bad in ["0", "31", "300", "soon"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn stored_light_with_an_effect_of_a_newer_version_is_damaged() {
        let light = "0c45:80cc.stored_light = off - 60 3 - 00ccff";
        let newer = "0c45:80cc.stored_light = on laser 100 3 right rainbow";

        let (store, errors) = parse(&format!("{light}\n{newer}\n"));

        assert_eq!(store.to_text(), format!("{light}\n"));
        assert_eq!(
            errors,
            ["line 2: invalid value for light effect: \"laser\" is not an effect"]
        );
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
            &b"046d:40a9.polling_rate.wired = fast"[..],
            b"1038:1610.lighting = rainbow",
            b"1038:1610.brightness = 150",
            b"garbage",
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
        let path = dir.0.join("MyGearPanel").join("settings.txt");
        let mut store = SettingsStore::default();
        store.set(KEY, Setting::Dpi(dpi(800)), None);
        store.save(&mut DataFile::new(&path)).unwrap();
        store.set(KEY, Setting::Dpi(dpi(3200)), None);

        store.save(&mut DataFile::new(&path)).unwrap();

        assert_eq!(SettingsStore::load(&path).content, store);
        assert_no_temp_files(path.parent().unwrap());
    }
}
