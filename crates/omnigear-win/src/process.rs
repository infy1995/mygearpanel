//! Checking whether a program is running.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

use crate::window::size_of_u32;

/// Tells whether a process with the executable name `exe_name` (e.g.
/// `lghub.exe`) runs now, ignoring case.
///
/// Returns `false` if Windows cannot list the processes.
#[must_use]
pub fn is_process_running(exe_name: &str) -> bool {
    any_process_running(&[exe_name])
}

/// Tells whether a process with any of the executable names `exe_names`
/// runs now, ignoring case, from one list of the processes.
///
/// Returns `false` if Windows cannot list the processes.
#[must_use]
pub fn any_process_running(exe_names: &[&str]) -> bool {
    // SAFETY: plain call; process id 0 means "all processes".
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return false;
    };
    // Closed when `owned` drops, after the loop.
    // SAFETY: `snapshot` is a new, valid handle that nothing else owns.
    let owned = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let snapshot = HANDLE(owned.as_raw_handle());
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of_u32::<PROCESSENTRY32W>(),
        ..PROCESSENTRY32W::default()
    };
    // SAFETY: `snapshot` is open and `entry` a live local with its size set.
    let mut found = unsafe { Process32FirstW(snapshot, &raw mut entry) };
    while found.is_ok() {
        if exe_names
            .iter()
            .any(|name| exe_name_matches(&entry.szExeFile, name))
        {
            return true;
        }
        // SAFETY: as above.
        found = unsafe { Process32NextW(snapshot, &raw mut entry) };
    }
    false
}

/// Tells whether the null-terminated UTF-16 name `entry` is `wanted`,
/// ignoring case.
fn exe_name_matches(entry: &[u16], wanted: &str) -> bool {
    let end = entry
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(entry.len());
    String::from_utf16_lossy(&entry[..end]).to_lowercase() == wanted.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_name_matches_ignores_case_and_trailing_zeros() {
        let entry: Vec<u16> = "LGHUB.exe\0\0\0".encode_utf16().collect();

        let matches = exe_name_matches(&entry, "lghub.EXE");

        assert!(matches);
    }

    #[test]
    fn is_process_running_finds_current_exe() {
        let exe = std::env::current_exe().ok();
        let name = exe.as_deref().and_then(std::path::Path::file_name);
        let name = name.and_then(std::ffi::OsStr::to_str).unwrap_or_default();

        let running = is_process_running(&name.to_uppercase());

        assert!(running, "{name} not found");
    }

    #[test]
    fn any_process_running_finds_one_of_several_names() {
        let exe = std::env::current_exe().ok();
        let name = exe.as_deref().and_then(std::path::Path::file_name);
        let name = name.and_then(std::ffi::OsStr::to_str).unwrap_or_default();

        let running = any_process_running(&["no-such-program-omnigear.exe", name]);

        assert!(running, "{name} not found");
    }

    #[test]
    fn any_process_running_without_match_is_false() {
        let running = any_process_running(&["no-such-program-omnigear.exe", "nor-this-one.exe"]);

        assert!(!running);
    }

    #[test]
    fn is_process_running_unknown_is_false() {
        let running = is_process_running("no-such-program-omnigear.exe");

        assert!(!running);
    }
}
