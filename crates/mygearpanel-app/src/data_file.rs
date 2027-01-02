//! The small text files MyGearPanel keeps in `%APPDATA%\MyGearPanel`, and the
//! care that nothing in them is lost.
//!
//! Loading changes nothing on disk. A file that is damaged or cannot be read
//! never stops the app from starting: what can be read is used. Before such a
//! file is written over, it is copied to `<name>.bad` (or the next free
//! `<name>.bad.1`, ...); without the copy it is not written over. Nor is one
//! that another program holds at that moment.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;
/// How many `.bad` files are kept before the last one is replaced.
const MAX_BAD_FILES: u32 = 100;

/// How often a file is read before it counts as unreadable.
const READ_TRIES: u32 = 5;

/// The time between two tries to read a file.
const READ_PAUSE: Duration = Duration::from_millis(50);

/// How long after a failed save the file is written again, once after each: it
/// may only be busy for a moment. The app also tries once more when it exits.
pub(crate) const SAVE_RETRY_PAUSES: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(15),
];

/// Saves in this process take turns, so the last one to start is the last
/// one to finish and its full content is what ends up in the file.
static SAVE_LOCK: Mutex<()> = Mutex::new(());

/// Counts saves, to give each one its own temporary file.
static SAVE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// What went wrong when a file was loaded; the worse problem is the greater
/// one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileProblem {
    /// Some lines could not be understood; the others are used.
    Damaged,
    /// The file could not be read at all, e.g. because another program
    /// holds it.
    Unreadable,
}

/// The content of a file, and the file to save it to.
#[derive(Debug)]
pub struct Loaded<T> {
    /// What the readable lines say.
    pub content: T,
    /// Where to save the content.
    pub file: DataFile,
    /// What went wrong, if anything.
    pub problem: Option<FileProblem>,
}

/// A file to save to, which knows whether its content on disk must be kept.
#[derive(Debug)]
pub struct DataFile {
    path: PathBuf,
    /// The file on disk holds something the app could not read, so it is
    /// copied before the next write.
    copy_first: bool,
}

impl DataFile {
    /// Returns the file at `path`, to be written over without a copy.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            copy_first: false,
        }
    }

    /// Returns where the file is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the file at `path`; a missing one is empty. A line that is not
    /// text is left out and makes the file [`FileProblem::Damaged`]. A UTF-8
    /// byte order mark at the start is ignored.
    pub(crate) fn read(path: &Path) -> Loaded<String> {
        let mut loaded = Loaded {
            content: String::new(),
            file: Self::new(path),
            problem: None,
        };
        match read_patiently(path) {
            Ok(bytes) => {
                let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
                for line in bytes.split(|&byte| byte == b'\n') {
                    match std::str::from_utf8(line) {
                        // A power cut can leave a file full of zeros.
                        Ok(line) if !line.contains('\0') => {
                            loaded.content.push_str(line);
                            loaded.content.push('\n');
                        }
                        _ => loaded.set_problem(FileProblem::Damaged, "a line is not text"),
                    }
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => loaded.set_problem(FileProblem::Unreadable, &err.to_string()),
        }
        loaded
    }

    /// Writes `text` to the file so that a crash in the middle leaves the
    /// old content intact: the text goes to a temporary file of its own in
    /// the same folder, is flushed to disk and is renamed over the file.
    /// Content the app could not read is kept as a copy. Saves in the same
    /// process run one at a time. The folder is created if it does not exist.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the copy or the file cannot be written. The
    /// old content stays in place then.
    pub(crate) fn write(&mut self, text: &str) -> io::Result<()> {
        if let Some(folder) = self
            .path
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
        {
            fs::create_dir_all(folder)?;
        }
        let number = SAVE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = with_suffix(&self.path, &format!(".{}.{number}.tmp", std::process::id()));
        let _turn = SAVE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let saved = write_synced(&temp, text).and_then(|()| self.replace_with(&temp));
        if saved.is_err() {
            // Do not leave the temporary file behind; the error to report is
            // the one that made the save fail.
            let _ = fs::remove_file(&temp);
        }
        saved
    }

    /// Adds `text` at the end of the file. Nothing already there is touched,
    /// so no copy is kept. The folder is created if it does not exist.
    ///
    /// # Errors
    ///
    /// Returns the I/O error if the file cannot be written; a part of `text`
    /// may be there then.
    pub(crate) fn append(&self, text: &str) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut options = File::options();
        let mut file = options.create(true).append(true).open(&self.path)?;
        file.write_all(text.as_bytes())
    }

    /// Renames `temp` over the file, after keeping a copy when it needs one.
    fn replace_with(&mut self, temp: &Path) -> io::Result<()> {
        let kept = if self.copy_first {
            self.keep_copy()?
        } else {
            None
        };
        if let Err(err) = fs::rename(temp, &self.path) {
            // The next try keeps a copy again, so take this one back.
            let _ = match kept {
                Some(Kept::Copied(bad)) => fs::remove_file(bad),
                Some(Kept::Moved(bad)) => fs::rename(bad, &self.path),
                None => Ok(()),
            };
            return Err(err);
        }
        self.copy_first = false;
        if let Some(Kept::Copied(bad) | Kept::Moved(bad)) = kept {
            eprintln!(
                "mygearpanel: kept the old {} as {}",
                self.path.display(),
                bad.display()
            );
        }
        Ok(())
    }

    /// Keeps the content on disk under the next free `.bad` name; `None` if
    /// there is no file any more.
    fn keep_copy(&self) -> io::Result<Option<Kept>> {
        let bad = free_bad_path(&self.path);
        match fs::copy(&self.path, &bad) {
            Ok(_) => Ok(Some(Kept::Copied(bad))),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => {
                // A full disk or a lock can leave a part of the copy.
                let _ = fs::remove_file(&bad);
                if is_held(&err) {
                    return Err(err);
                }
                // What cannot be copied can often still be moved.
                fs::rename(&self.path, &bad)?;
                Ok(Some(Kept::Moved(bad)))
            }
        }
    }
}

/// Returns whether another program holds the file (`ERROR_SHARING_VIOLATION`,
/// `ERROR_LOCK_VIOLATION`). It may be whole, and is free again soon.
fn is_held(err: &io::Error) -> bool {
    cfg!(windows) && matches!(err.raw_os_error(), Some(32 | 33))
}

/// How the old content was kept, and where.
enum Kept {
    Copied(PathBuf),
    Moved(PathBuf),
}
impl<T> Loaded<T> {
    /// Remembers `problem`, so the file is copied before the next write, and
    /// tells the `reason` on stderr.
    pub(crate) fn set_problem(&mut self, problem: FileProblem, reason: &str) {
        eprintln!(
            "mygearpanel: {} is damaged or cannot be read: {reason}",
            self.file.path.display()
        );
        self.problem = Some(problem);
        self.file.copy_first = true;
    }

    /// Returns the same file with its content turned into something else.
    pub(crate) fn map<U>(self, content: impl FnOnce(T) -> U) -> Loaded<U> {
        Loaded {
            content: content(self.content),
            file: self.file,
            problem: self.problem,
        }
    }
}
/// Returns `%APPDATA%\MyGearPanel\<name>`, or `None` if `APPDATA` is not set
/// or empty.
pub(crate) fn app_data_file(name: &str) -> Option<PathBuf> {
    app_data_folder().map(|folder| folder.join(name))
}

/// Returns `%APPDATA%\MyGearPanel`, or `None` if `APPDATA` is not set or empty.
pub(crate) fn app_data_folder() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA").filter(|value| !value.is_empty())?;
    Some(PathBuf::from(appdata).join("MyGearPanel"))
}

/// Reads the file at `path`. Another program, e.g. a virus scanner, may hold
/// it for a moment, so a failed read is tried again a few times.
pub(crate) fn read_patiently(path: &Path) -> io::Result<Vec<u8>> {
    for _ in 1..READ_TRIES {
        match fs::read(path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => thread::sleep(READ_PAUSE),
            result => return result,
        }
    }
    fs::read(path)
}

/// Writes `text` to a new file at `path` and flushes it to disk.
fn write_synced(path: &Path, text: &str) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// `settings.ini` -> `settings.ini.bad`
pub(crate) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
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
pub(crate) fn sweep_temp_files(path: &Path) {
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

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;

    use super::*;

    /// Lets others rename or delete the file, but not read it (`FILE_SHARE_DELETE`).
    const SHARE_DELETE: u32 = 4;

    /// A folder that is removed with the test, also when that fails.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("mygearpanel-data-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("app.ini")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// It may be whole: who holds it lets go of it soon.
    #[test]
    fn file_that_another_program_holds_is_not_replaced() {
        let dir = TempDir::new("held");
        let path = dir.file();
        fs::write(&path, "old").unwrap();
        let mut options = File::options();
        let held = options.read(true).share_mode(SHARE_DELETE).open(&path);
        let held = held.unwrap();
        let mut loaded = DataFile::read(&path);
        assert_eq!(loaded.problem, Some(FileProblem::Unreadable));

        assert!(loaded.file.write("new").is_err());

        drop(held);
        assert_eq!(fs::read_to_string(&path).unwrap(), "old");
        loaded.file.write("new").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        let bad = with_suffix(&path, ".bad");
        assert_eq!(fs::read_to_string(bad).unwrap(), "old");
    }

    /// A lock lets others open the file, so the copy is begun.
    #[test]
    fn copy_of_a_locked_file_leaves_nothing_behind() {
        let dir = TempDir::new("locked");
        let path = dir.file();
        fs::write(&path, "old").unwrap();
        let locked = File::options().read(true).write(true).open(&path).unwrap();
        locked.lock().unwrap();
        let mut loaded = DataFile::read(&path);
        assert_eq!(loaded.problem, Some(FileProblem::Unreadable));

        let error = loaded.file.write("new").unwrap_err();

        assert_eq!(error.raw_os_error(), Some(33));
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
        drop(locked);
        assert_eq!(fs::read_to_string(&path).unwrap(), "old");
    }
}
