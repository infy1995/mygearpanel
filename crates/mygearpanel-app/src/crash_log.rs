//! What the diagnostic log says when the app cannot run or crashes.
//!
//! The lines go past the device worker, which writes the rest of the log: it may
//! be what crashed, or not have started yet.

use std::panic::{self, PanicHookInfo};
use std::path::Path;

use crate::data_file::DataFile;
use crate::devices::{log_path, unix_time, utc_text};

/// Writes to the diagnostic log that the app cannot run, and the `reason`. A
/// failure to write is ignored: there is nowhere left to tell it.
pub fn note_failure(reason: &str) {
    note(log_path().as_deref(), &format!("cannot run: {reason}"));
}

/// Makes a crash write its place and message to the diagnostic log, before what
/// happens anyway.
pub fn note_crashes() {
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |crash| {
        note(log_path().as_deref(), &crash_text(crash));
        before(crash);
    }));
}

/// Adds a line with the time and `text` to the log at `path`.
fn note(path: Option<&Path>, text: &str) {
    if let Some(path) = path {
        let line = format!("--- MyGearPanel {text} ({})\n", utc_text(unix_time()));
        let _ = DataFile::new(path).append(&line);
    }
}

fn crash_text(crash: &PanicHookInfo<'_>) -> String {
    let payload = crash.payload();
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or_default();
    let place = crash.location().map(ToString::to_string);
    format!(
        "crashed at {}: {}",
        place.as_deref().unwrap_or("an unknown place"),
        without_quotes(message)
    )
}

/// Starts of messages of the standard library whose quotes hold nothing of the user.
const KNOWN_MESSAGES: [&str; 5] = [
    "called `Option::unwrap()` on a `None` value",
    "called `Result::unwrap()` on an `Err` value",
    "called `Result::unwrap_err()` on an `Ok` value",
    "assertion `left == right` failed",
    "assertion `left != right` failed",
];

/// Returns `message` up to its first line end or quote. What is quoted may be
/// something the user typed, e.g. a macro, and logs are attached to bug reports. One of
/// [`KNOWN_MESSAGES`] is kept whole, without what follows it.
fn without_quotes(message: &str) -> &str {
    if let Some(known) = KNOWN_MESSAGES.iter().find(|it| message.starts_with(**it)) {
        return known;
    }
    let end = message.find(['"', '\'', '`', '\n', '\r']);
    message[..end.unwrap_or(message.len())].trim_end()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn quoted_text_is_left_out() {
        for (message, expected) in [
            ("attempt to divide by zero", "attempt to divide by zero"),
            ("cannot read \"my password\"", "cannot read"),
            (
                "byte index 1 is inside 'é' of `é secret`",
                "byte index 1 is inside",
            ),
            ("first\nleft: 1", "first"),
            (
                "called `Option::unwrap()` on a `None` value",
                "called `Option::unwrap()` on a `None` value",
            ),
            (
                "called `Result::unwrap()` on an `Err` value: my secret",
                "called `Result::unwrap()` on an `Err` value",
            ),
            (
                "assertion `left == right` failed: my secret\n  left: 1",
                "assertion `left == right` failed",
            ),
            ("", ""),
        ] {
            assert_eq!(without_quotes(message), expected);
        }
    }

    #[test]
    fn note_is_added_after_what_the_log_has() {
        let folder =
            std::env::temp_dir().join(format!("mygearpanel-crash-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let path = folder.join("mygearpanel.log");

        note(Some(&path), "cannot run: no window");
        note(Some(&path), "crashed at a.rs:1:2: reason");

        let log = fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), 2, "{log}");
        assert!(lines[0].starts_with("--- MyGearPanel cannot run: no window ("));
        assert!(lines[1].starts_with("--- MyGearPanel crashed at a.rs:1:2: reason ("));
        assert!(lines[1].ends_with(" UTC)"));
        let _ = fs::remove_dir_all(&folder);
    }
}
