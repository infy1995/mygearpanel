//! Checking whether a program is running, and waiting until it exits.

use std::ops::ControlFlow;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;

use mygearpanel_core::WaitHandle;
use windows::Win32::Foundation::{E_ACCESSDENIED, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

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
    find_process(exe_names, |_| Some(())).is_some()
}

/// A running process, held open so a wait on it ends when it exits.
///
/// Its handle is closed when the watch drops.
#[derive(Debug)]
pub struct ProcessWatch {
    process: OwnedHandle,
}

/// A running process found by [`ProcessWatch::find_groups`].
#[derive(Debug)]
pub enum FoundProcess {
    /// It can be waited for.
    Watched(ProcessWatch),
    /// Windows does not let this program wait for it: it belongs to another
    /// user or a higher integrity level.
    Protected,
}

impl ProcessWatch {
    /// Finds a process with any of the executable names `exe_names`,
    /// ignoring case, and opens it for waiting. A process that cannot be
    /// opened (it is gone, or belongs to another user or a higher
    /// integrity level) or that has already exited is skipped, so such a
    /// process counts as not running.
    ///
    /// Returns `None` if no such process runs or Windows cannot list the
    /// processes.
    #[must_use]
    pub fn find(exe_names: &[&str]) -> Option<Self> {
        find_process(exe_names, |id| match Self::open(id)? {
            FoundProcess::Watched(watch) => Some(watch),
            FoundProcess::Protected => None,
        })
    }

    /// Finds at most one running process per group in `groups`, ignoring case,
    /// from a single Windows process snapshot.
    ///
    /// The returned vector has the same length as `groups`; entry `i` is
    /// `Some` if a running process matched any executable name in `groups[i]`,
    /// preferably one that can be waited for.
    #[must_use]
    pub fn find_groups(groups: &[&[&str]]) -> Vec<Option<FoundProcess>> {
        let is_watched =
            |slot: &Option<FoundProcess>| matches!(slot, Some(FoundProcess::Watched(_)));
        let mut results: Vec<Option<FoundProcess>> = (0..groups.len()).map(|_| None).collect();
        if groups.is_empty() {
            return results;
        }
        for_each_process(|entry| {
            for (slot, names) in results.iter_mut().zip(groups.iter()) {
                if !is_watched(slot)
                    && names
                        .iter()
                        .any(|name| exe_name_matches(&entry.szExeFile, name))
                    && let Some(found) = Self::open(entry.th32ProcessID)
                {
                    *slot = Some(found);
                }
            }
            if results.iter().all(is_watched) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        results
    }

    /// Opens the process with the ID `process_id` for waiting; `None` if it
    /// is gone or has already exited (another handle may keep an exited
    /// process open).
    fn open(process_id: u32) -> Option<FoundProcess> {
        // SAFETY: plain call; the handle may only wait for the process.
        let process = match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process_id) } {
            Ok(process) => process,
            Err(error) if error.code() == E_ACCESSDENIED => return Some(FoundProcess::Protected),
            Err(_) => return None,
        };
        // SAFETY: `process` is a new, valid handle that nothing else owns.
        let process = unsafe { OwnedHandle::from_raw_handle(process.0) };
        let watch = Self { process };
        let exited = crate::wait_for_any(&[watch.wait_handle()], Some(Duration::ZERO));
        matches!(exited, Ok(None)).then_some(FoundProcess::Watched(watch))
    }

    /// Returns the handle to pass to [`crate::wait_for_any`]: it is
    /// signalled once the process has exited, and stays so. Valid while
    /// `self` lives.
    #[must_use]
    pub fn wait_handle(&self) -> WaitHandle {
        WaitHandle(self.process.as_raw_handle().expose_provenance())
    }
}

/// Lists the processes once and returns the first result of `accept` for
/// a process with any of the executable names `exe_names`, ignoring case;
/// `accept` gets its process ID.
fn find_process<T>(exe_names: &[&str], mut accept: impl FnMut(u32) -> Option<T>) -> Option<T> {
    let mut matched = None;
    for_each_process(|entry| {
        if exe_names
            .iter()
            .any(|name| exe_name_matches(&entry.szExeFile, name))
            && let Some(accepted) = accept(entry.th32ProcessID)
        {
            matched = Some(accepted);
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    matched
}

/// Takes one Windows process snapshot and hands each entry to `visit` until
/// `visit` breaks or the snapshot ends.
fn for_each_process(mut visit: impl FnMut(&PROCESSENTRY32W) -> ControlFlow<()>) {
    // SAFETY: plain call; process id 0 means "all processes".
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return;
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
        if visit(&entry).is_break() {
            break;
        }
        // SAFETY: as above.
        found = unsafe { Process32NextW(snapshot, &raw mut entry) };
    }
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

        let running = any_process_running(&["no-such-program-mygearpanel.exe", name]);

        assert!(running, "{name} not found");
    }

    #[test]
    fn any_process_running_without_match_is_false() {
        let running = any_process_running(&["no-such-program-mygearpanel.exe", "nor-this-one.exe"]);

        assert!(!running);
    }

    #[test]
    fn process_watch_wakes_a_wait_when_the_process_exits() {
        // About a second; it runs once `spawn` returns. Opened by its own
        // ID, so another ping on the machine cannot stand in for it.
        let mut child = std::process::Command::new("ping.exe")
            .args(["-n", "2", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let Some(FoundProcess::Watched(watch)) = ProcessWatch::open(child.id()) else {
            panic!("ping runs");
        };
        let running = crate::wait_for_any(&[watch.wait_handle()], Some(Duration::ZERO));
        assert_eq!(running.unwrap(), None);

        let exited = crate::wait_for_any(&[watch.wait_handle()], Some(Duration::from_secs(10)));

        assert_eq!(exited.unwrap(), Some(0));
        let _ = child.wait();
    }

    #[test]
    fn process_watch_skips_an_exited_process_still_held_open() {
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/C", "exit"])
            .spawn()
            .unwrap();
        let _ = child.wait();

        // `child` still holds its handle, so the process can be opened.
        let watch = ProcessWatch::open(child.id());

        assert!(watch.is_none());
    }

    #[test]
    fn process_watch_finds_the_current_exe_by_name() {
        let exe = std::env::current_exe().ok();
        let name = exe.as_deref().and_then(std::path::Path::file_name);
        let name = name.and_then(std::ffi::OsStr::to_str).unwrap_or_default();

        let watch = ProcessWatch::find(&["no-such-program-mygearpanel.exe", name]);

        assert!(watch.is_some(), "{name} not found");
    }

    #[test]
    fn process_watch_without_match_is_none() {
        let watch = ProcessWatch::find(&["no-such-program-mygearpanel.exe"]);

        assert!(watch.is_none());
    }

    #[test]
    fn process_watch_find_groups_matches_multiple_groups_in_one_snapshot() {
        let exe = std::env::current_exe().ok();
        let name = exe.as_deref().and_then(std::path::Path::file_name);
        let name = name.and_then(std::ffi::OsStr::to_str).unwrap_or_default();

        let watches = ProcessWatch::find_groups(&[&["no-such-program-mygearpanel.exe"], &[name]]);

        assert_eq!(watches.len(), 2);
        assert!(watches[0].is_none());
        assert!(watches[1].is_some(), "{name} not found");
    }

    #[test]
    fn is_process_running_unknown_is_false() {
        let running = is_process_running("no-such-program-mygearpanel.exe");

        assert!(!running);
    }
}
