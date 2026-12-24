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
//! ```
//!
//! The part before the first dot is the device key (`vendor_id:product_id`,
//! lower case hex), then the setting, then, for settings that differ per
//! connection, the connection. Empty lines and lines starting with `#` are
//! ignored. A line with an unknown setting name, an unknown connection or
//! extra parts may come from a newer version: it is not corruption, it is
//! kept as it is and written back on the next save. If a key appears twice,
//! the last line wins. A leading UTF-8 byte order mark is ignored.
//!
//! The worker applies these values on every (re)connect, so the file must
//! never stop the app from starting: a file that cannot be read or parsed is
//! renamed to `settings.txt.bad` (or the next free `settings.txt.bad.1`, ...)
//! and the app starts with empty settings. Temporary files an interrupted
//! save of an earlier run left next to it (`settings.txt.<pid>.<n>.tmp`)
//! are removed when the file is loaded.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use mygearpanel_core::{
    Brightness, Connection, Dpi, LiftOff, Lighting, PollingRate, Setting, SettingKind,
};

/// What a line of the file is wrong with. Only used to word the message
/// that goes to stderr when the file is set aside.
type LineError = String;

/// How many `.bad` files are kept before the last one is replaced.
const MAX_BAD_FILES: u32 = 100;

/// Saves in this process take turns, so the last one to start is the last
/// one to finish and its full content is what ends up in the file.
static SAVE_LOCK: Mutex<()> = Mutex::new(());

/// Counts saves, to give each one its own temporary file.
static SAVE_COUNTER: AtomicU64 = AtomicU64::new(0);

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
    /// A missing file gives an empty store. A file that cannot be read or has
    /// a line that cannot be understood is renamed to `<path>.bad` (the
    /// reason goes to stderr) and an empty store is returned, so a damaged
    /// file never stops the app from starting. An earlier `.bad` file is
    /// never replaced: the next free `.bad.1`, `.bad.2`, ... is used.
    /// Temporary files that other processes' saves left behind are removed
    /// first.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        sweep_temp_files(path);
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(err) => {
                set_aside(path, &format!("cannot read it: {err}"));
                return Self::default();
            }
        };
        match parse(text.strip_prefix('\u{feff}').unwrap_or(&text)) {
            Ok(store) => store,
            Err(reason) => {
                set_aside(path, &reason);
                Self::default()
            }
        }
    }

    /// Writes the settings to `path`.
    ///
    /// The text goes to a temporary file of its own in the same folder
    /// first, is flushed to disk and is then renamed over `path`, so a crash
    /// in the middle of a write leaves the old file intact. Saves in the same
    /// process run one at a time. The folder is created if it does not exist.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the folder or file cannot be written.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_atomically(path, &self.to_text())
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
    /// same kind and connection.
    pub fn set(&mut self, device: DeviceKey, setting: Setting, connection: Option<Connection>) {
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

/// Returns `%APPDATA%\MyGearPanel\<name>`, or `None` if `APPDATA` is not set
/// or empty.
pub(crate) fn app_data_file(name: &str) -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA").filter(|value| !value.is_empty())?;
    Some(PathBuf::from(appdata).join("MyGearPanel").join(name))
}

/// Writes `text` to `path` so that a crash in the middle leaves the old file
/// intact: the text goes to a temporary file of its own in the same folder,
/// is flushed to disk and is renamed over `path`. Saves in the same process
/// run one at a time. The folder is created if it does not exist.
pub(crate) fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        fs::create_dir_all(folder)?;
    }
    let number = SAVE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = with_suffix(path, &format!(".{}.{number}.tmp", std::process::id()));
    let _turn = SAVE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let saved = write_synced(&temp, text).and_then(|()| fs::rename(&temp, path));
    if saved.is_err() {
        // Do not leave the temporary file behind; the error to report is
        // the one that made the save fail.
        let _ = fs::remove_file(&temp);
    }
    saved
}

/// Writes `text` to a new file at `path` and flushes it to disk.
fn write_synced(path: &Path, text: &str) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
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
    }
}

/// The name of a connection in the file.
const fn connection_name(connection: Connection) -> &'static str {
    match connection {
        Connection::Wireless => "wireless",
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
    }
}

/// Parses the whole file. Fails on the first line that is not understood and
/// cannot be a newer version's.
fn parse(text: &str) -> Result<SettingsStore, LineError> {
    let mut store = SettingsStore::default();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let number = index + 1;
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {number}: no `=` in {line:?}"))?;
        let (key, value) = (key.trim(), value.trim());
        let parts: Vec<&str> = key.split('.').collect();
        let [device, name, rest @ ..] = parts.as_slice() else {
            return Err(format!("line {number}: {key:?} is not device.setting"));
        };
        let device: DeviceKey = device
            .parse()
            .map_err(|reason| format!("line {number}: {reason}"))?;
        // Anything else may be written by a newer version: keep it.
        let known = kind_from_name(name).and_then(|kind| match rest {
            [] => Some((kind, None)),
            [name] => connection_from_name(name).map(|connection| (kind, Some(connection))),
            _ => None,
        });
        let Some((kind, connection)) = known else {
            store.unknown_lines.push(line.to_owned());
            continue;
        };
        let setting =
            parse_value(kind, value).map_err(|reason| format!("line {number}: {reason}"))?;
        store
            .entries
            .insert(entry_key(device, kind, connection), setting);
    }
    Ok(store)
}

fn kind_from_name(name: &str) -> Option<SettingKind> {
    [
        SettingKind::Dpi,
        SettingKind::DpiXy,
        SettingKind::PollingRate,
        SettingKind::LiftOff,
        SettingKind::Lighting,
        SettingKind::Brightness,
    ]
    .into_iter()
    .find(|kind| kind_name(*kind) == name)
}

fn connection_from_name(name: &str) -> Option<Connection> {
    [Connection::Wireless, Connection::Wired]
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
    }
}

/// `settings.txt` -> `settings.txt.bad`
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

/// The first of `<path>.bad`, `<path>.bad.1`, ... that does not exist yet.
/// After [`MAX_BAD_FILES`] files the last name is reused.
fn free_bad_path(path: &Path) -> PathBuf {
    let bad = with_suffix(path, ".bad");
    if !bad.exists() {
        return bad;
    }
    let mut candidate = bad.clone();
    for number in 1..MAX_BAD_FILES {
        candidate = with_suffix(&bad, &format!(".{number}"));
        if !candidate.exists() {
            break;
        }
    }
    candidate
}

/// Removes the temporary files of saves that never finished
/// (`<path>.<pid>.<n>.tmp`, left by a crash or a power cut). Those of this
/// process are kept: one of its saves may be writing one now. A file that
/// cannot be removed stays; it is only clutter.
fn sweep_temp_files(path: &Path) {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let folder = if folder.as_os_str().is_empty() {
        Path::new(".")
    } else {
        folder
    };
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let prefix = format!("{}.", name.to_string_lossy());
    let own_pid = std::process::id().to_string();
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let middle = file_name
            .to_str()
            .and_then(|file_name| file_name.strip_prefix(&prefix))
            .and_then(|rest| rest.strip_suffix(".tmp"))
            .and_then(|middle| middle.split_once('.'));
        let Some((pid, number)) = middle else {
            continue;
        };
        let digits =
            |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        if digits(pid) && digits(number) && pid != own_pid {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Renames a file that cannot be used to the next free `.bad` name and says
/// why on stderr. The file is never deleted.
fn set_aside(path: &Path, reason: &str) {
    let bad = free_bad_path(path);
    match fs::rename(path, &bad) {
        Ok(()) => eprintln!(
            "mygearpanel: {} is damaged ({reason}); moved to {}, starting with empty settings",
            path.display(),
            bad.display()
        ),
        Err(err) => eprintln!(
            "mygearpanel: {} is damaged ({reason}) and could not be moved aside ({err}); starting with empty settings",
            path.display()
        ),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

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

        let store = SettingsStore::load(&path);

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

        let _ = SettingsStore::load(&path);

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

        store.save(&dir.file()).unwrap();
        let loaded = SettingsStore::load(&dir.file());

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
        assert_no_temp_files(&dir.0);
    }

    #[test]
    fn onboard_lighting_and_invalid_lighting_or_brightness_behave_as_expected() {
        let dir = TempDir::new("lighting-variants");
        let keyboard = DeviceKey::new(0x1038, 0x1610);
        let mut store = SettingsStore::default();
        store.set(keyboard, Setting::Lighting(Lighting::Onboard), None);
        store.set(
            keyboard,
            Setting::Brightness(Brightness::new(0).unwrap()),
            None,
        );
        store.save(&dir.file()).unwrap();

        assert_eq!(SettingsStore::load(&dir.file()), store);

        for bad in [
            "1038:1610.lighting = rainbow\n",
            "1038:1610.brightness = 150\n",
        ] {
            let bad_dir = TempDir::new("bad-lighting");
            fs::write(bad_dir.file(), bad).unwrap();

            assert_eq!(
                SettingsStore::load(&bad_dir.file()),
                SettingsStore::default()
            );
            assert!(with_suffix(&bad_dir.file(), ".bad").exists());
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

        let store = SettingsStore::load(&dir.file());

        assert_eq!(store, SettingsStore::default());
        assert!(!with_suffix(&dir.file(), ".bad").exists());
    }

    #[test]
    fn corrupt_line_renames_file_and_starts_empty() {
        let dir = TempDir::new("corrupt");
        let text = "046d:40a9.dpi = 1600\n046d:40a9.polling_rate.wired = fast\n";
        fs::write(dir.file(), text).unwrap();

        let store = SettingsStore::load(&dir.file());

        assert_eq!(store, SettingsStore::default());
        assert!(!dir.file().exists());
        assert_eq!(
            fs::read_to_string(with_suffix(&dir.file(), ".bad")).unwrap(),
            text
        );
    }

    #[test]
    fn line_without_equals_sign_is_corrupt() {
        let dir = TempDir::new("no-equals");
        fs::write(dir.file(), "garbage\n").unwrap();

        let store = SettingsStore::load(&dir.file());

        assert_eq!(store, SettingsStore::default());
        assert!(with_suffix(&dir.file(), ".bad").exists());
    }

    #[test]
    fn unreadable_file_is_set_aside() {
        let dir = TempDir::new("binary");
        fs::write(dir.file(), [0xff, 0xfe, 0x00, 0x80]).unwrap();

        let store = SettingsStore::load(&dir.file());

        assert_eq!(store, SettingsStore::default());
        assert!(with_suffix(&dir.file(), ".bad").exists());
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

        let mut store = SettingsStore::load(&dir.file());
        store.set(KEY, Setting::LiftOff(LiftOff::High), None);
        store.save(&dir.file()).unwrap();

        let saved = fs::read_to_string(dir.file()).unwrap();
        for line in unknown {
            assert!(saved.lines().any(|saved| saved == line), "lost {line}");
        }
        assert!(!with_suffix(&dir.file(), ".bad").exists());
        let reloaded = SettingsStore::load(&dir.file());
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
                        store.save(&path).unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }

        let loaded = SettingsStore::load(&path);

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
        fs::write(dir.file(), "first\n").unwrap();
        let _ = SettingsStore::load(&dir.file());
        fs::write(dir.file(), "second\n").unwrap();

        let _ = SettingsStore::load(&dir.file());

        let bad = with_suffix(&dir.file(), ".bad");
        assert_eq!(fs::read_to_string(&bad).unwrap(), "first\n");
        let bad_1 = with_suffix(&bad, ".1");
        assert_eq!(fs::read_to_string(bad_1).unwrap(), "second\n");
    }

    #[test]
    fn leading_byte_order_mark_is_ignored() {
        let dir = TempDir::new("bom");
        fs::write(dir.file(), "\u{feff}046d:40a9.dpi = 1600\n").unwrap();

        let store = SettingsStore::load(&dir.file());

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

        store.save(&dir.file()).unwrap();

        assert_eq!(SettingsStore::load(&dir.file()), store);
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
        store.save(&path).unwrap();
        store.set(KEY, Setting::Dpi(dpi(3200)), None);

        store.save(&path).unwrap();

        assert_eq!(SettingsStore::load(&path), store);
        assert_no_temp_files(path.parent().unwrap());
    }
}
