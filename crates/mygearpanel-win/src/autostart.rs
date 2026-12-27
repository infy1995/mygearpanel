//! Starting the app when the user signs in to Windows.
//!
//! The app registers itself in the `Run` key of the current user
//! (`HKEY_CURRENT_USER`), so no admin rights are needed. The value is the
//! command line Windows runs at sign-in.

use std::path::Path;

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::Error;

/// The key Windows reads at sign-in, under `HKEY_CURRENT_USER`.
const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

/// Where Windows notes, under `HKEY_CURRENT_USER`, whether the user switched an entry of
/// [`RUN_KEY`] off in Task Manager or the Windows settings.
const APPROVED_KEY: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");

/// Size of a note: a number, then the time when the entry was switched off.
const NOTE_LEN: u32 = 12;

/// Registers `exe` to start at sign-in with the extra `arguments` (e.g.
/// `--hidden`), under the name `name`. An earlier registration of the same
/// name is replaced.
///
/// # Errors
///
/// Returns [`Error::Windows`] if the registry cannot be written.
pub fn register_autostart(name: &str, exe: &Path, arguments: &str) -> Result<(), Error> {
    let command = command_line(exe, arguments);
    // The registry stores a null-terminated UTF-16 string.
    let data: Vec<u16> = command.encode_utf16().chain(Some(0)).collect();
    let size = u32::try_from(data.len() * size_of::<u16>())
        .map_err(|_| windows::core::Error::from(windows::Win32::Foundation::ERROR_INVALID_DATA))?;
    // SAFETY: `data` is alive for the call and `size` is its length in
    // bytes; the strings are null-terminated.
    let result = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            &HSTRING::from(name),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            size,
        )
    };
    Ok(result.ok()?)
}

/// Removes the registration `name`. Not being registered is not an error.
///
/// # Errors
///
/// Returns [`Error::Windows`] if the registry cannot be written.
pub fn unregister_autostart(name: &str) -> Result<(), Error> {
    // SAFETY: the strings are null-terminated and alive for the call.
    let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, &HSTRING::from(name)) };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    Ok(result.ok()?)
}

/// Whether something is registered to start at sign-in under `name`. When the
/// registry cannot be read, nothing is.
#[must_use]
pub fn autostart_registered(name: &str) -> bool {
    // SAFETY: only the size is asked for (no data buffer); the strings are
    // null-terminated and alive for the call.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            None,
            None,
        )
    }
    .is_ok()
}

/// Whether the user switched the registration `name` off in Windows, so it does not
/// start. When that cannot be read, it is not.
#[must_use]
pub fn autostart_blocked(name: &str) -> bool {
    let mut note = [0_u8; NOTE_LEN as usize];
    let mut size = NOTE_LEN;
    // SAFETY: `note` has room for `size` bytes; the strings are null-terminated and
    // alive for the call.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED_KEY,
            &HSTRING::from(name),
            RRF_RT_REG_BINARY,
            None,
            Some(note.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    let len = usize::try_from(size).unwrap_or(0);
    result.is_ok() && note.get(..len).is_some_and(is_blocked)
}

/// Whether `note` says that an entry is switched off. Microsoft does not describe it: 2
/// stands for an entry that starts, 3 for one that is switched off (compared on Windows
/// 11; <https://windowsir.blogspot.com/2022/07/startupapprovedrun-pt-ii.html>). Anything
/// else counts as one that starts.
const fn is_blocked(note: &[u8]) -> bool {
    note.len() == NOTE_LEN as usize && matches!(note, [3, 0, 0, 0, ..])
}

/// Builds the command line: the quoted path, then the arguments.
fn command_line(exe: &Path, arguments: &str) -> String {
    let mut line = format!("\"{}\"", exe.display());
    if !arguments.is_empty() {
        line.push(' ');
        line.push_str(arguments);
    }
    line
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Registry::REG_BINARY;

    use super::*;

    /// Removes the test value even when an assertion fails.
    struct Cleanup(String);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = unregister_autostart(&self.0);
        }
    }

    /// Reads back the command line stored under `name`, if there is one.
    fn registered_command(name: &str) -> Option<String> {
        let name = HSTRING::from(name);
        let mut bytes = 0_u32;
        // SAFETY: only the size is asked for (no data buffer); the strings
        // are null-terminated and alive for the call.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                &name,
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&raw mut bytes),
            )
        }
        .ok()
        .ok()?;
        let mut data = vec![0_u16; usize::try_from(bytes).ok()?.div_ceil(2)];
        // SAFETY: `data` has room for `bytes` bytes, as the first call said.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                &name,
                RRF_RT_REG_SZ,
                None,
                Some(data.as_mut_ptr().cast()),
                Some(&raw mut bytes),
            )
        }
        .ok()
        .ok()?;
        let end = data
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(data.len());
        Some(String::from_utf16_lossy(&data[..end]))
    }

    #[test]
    fn autostart_register_then_unregister_round_trips() {
        let name = format!("MyGearPanelTest-{}", std::process::id());
        let _cleanup = Cleanup(name.clone());

        register_autostart(&name, Path::new(r"C:\Test Dir\MyGearPanel.exe"), "--hidden").unwrap();
        let stored = registered_command(&name);
        let registered = autostart_registered(&name);
        unregister_autostart(&name).unwrap();
        let after = registered_command(&name);

        assert_eq!(
            stored.as_deref(),
            Some(r#""C:\Test Dir\MyGearPanel.exe" --hidden"#)
        );
        assert!(registered);
        assert_eq!(after, None);
        assert!(!autostart_registered(&name));
        assert!(unregister_autostart(&name).is_ok());
    }

    #[test]
    fn is_blocked_only_for_a_whole_note_with_number_3() {
        const TIME: [u8; 8] = [0x10, 0x32, 0x54, 0x76, 0x98, 0xBA, 0xDC, 0x01];
        let note = |number: u32| [&number.to_le_bytes()[..], &TIME].concat();

        assert!(is_blocked(&note(3)));
        for number in [0, 2, 6, 7, 0x103] {
            assert!(!is_blocked(&note(number)), "{number}");
        }
        assert!(!is_blocked(&[]));
        assert!(!is_blocked(&note(3)[..4]));
        assert!(!is_blocked(&[&note(3)[..], &[0]].concat()));
    }

    #[test]
    fn autostart_blocked_reads_the_note_of_its_name() {
        struct Note(HSTRING);

        impl Drop for Note {
            fn drop(&mut self) {
                // SAFETY: the strings are null-terminated and alive for the call.
                let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED_KEY, &self.0) };
            }
        }

        let name = format!("MyGearPanelTest-note-{}", std::process::id());
        let note = Note(HSTRING::from(&name));
        let before = autostart_blocked(&name);
        let data = [3_u8, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];

        // SAFETY: `data` is alive for the call and 12 bytes long; the strings are
        // null-terminated.
        let written = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                APPROVED_KEY,
                &note.0,
                REG_BINARY.0,
                Some(data.as_ptr().cast()),
                12,
            )
        };
        let while_noted = autostart_blocked(&name);
        drop(note);

        assert!(written.is_ok());
        assert_eq!((before, while_noted), (false, true));
        assert!(!autostart_blocked(&name));
    }

    #[test]
    fn command_line_quotes_path_and_appends_arguments() {
        let line = command_line(
            Path::new(r"C:\Program Files\MyGearPanel\MyGearPanel.exe"),
            "--hidden",
        );

        assert_eq!(
            line,
            r#""C:\Program Files\MyGearPanel\MyGearPanel.exe" --hidden"#
        );
    }

    #[test]
    fn command_line_without_arguments_is_only_the_path() {
        let line = command_line(Path::new(r"C:\MyGearPanel.exe"), "");

        assert_eq!(line, r#""C:\MyGearPanel.exe""#);
    }
}
