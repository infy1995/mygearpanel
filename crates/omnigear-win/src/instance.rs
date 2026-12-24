//! Keeping one copy of the app running.
//!
//! Two copies would both talk to the same mouse and both write the settings
//! file. The first copy holds a named mutex; a second one sees that the
//! name is taken, brings the first copy's window to the front and exits.

use std::os::windows::io::{FromRawHandle, OwnedHandle};

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
use windows::core::{HSTRING, PCWSTR};

use crate::Error;
use crate::window::{WINDOW_CLASS, WM_APP_SHOWN_BY_ANOTHER_COPY, bring_to_front};

/// Proof that this process holds a name no other process holds.
///
/// The name is a named mutex of the Windows session; it is released when
/// the value drops or the process ends, also after a crash.
#[derive(Debug)]
pub struct SingleInstance {
    /// Kept open for as long as the name is held.
    _mutex: OwnedHandle,
}

impl SingleInstance {
    /// Takes the name `name`, or returns `None` if it is taken (by another
    /// process, or by a live [`SingleInstance`] of this one).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Windows`] if the mutex cannot be created.
    pub fn acquire(name: &str) -> Result<Option<Self>, Error> {
        let name = HSTRING::from(name);
        // SAFETY: `name` is a valid wide string that outlives the call; no
        // security attributes.
        let handle = unsafe { CreateMutexW(None, false, &name) }?;
        // Read at once, before another call can change it.
        // SAFETY: plain call without pointers.
        let error = unsafe { GetLastError() };
        // Closed when dropped, so a taken name only costs a short-lived
        // handle.
        // SAFETY: `handle` is a new, valid handle that nothing else owns.
        let mutex = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        Ok((error != ERROR_ALREADY_EXISTS).then_some(Self { _mutex: mutex }))
    }
}

/// Brings the window of a MyGearPanel that already runs to the front, shown
/// if it was hidden (closed to the background) and restored if it was
/// minimized. Returns whether such a window was found.
///
/// Windows may refuse to switch the foreground window; it then flashes the
/// window's taskbar button instead.
#[must_use]
pub fn show_running_window() -> bool {
    // SAFETY: the class name is a static wide string; no title is given.
    let Ok(hwnd) = (unsafe { FindWindowW(WINDOW_CLASS, PCWSTR::null()) }) else {
        return false;
    };
    // Here, not in the running copy: Windows lets the process the user
    // just started take the foreground.
    bring_to_front(hwnd);
    // Tells the running copy's app, which did not see the window shown.
    // A failure only loses that notice.
    // SAFETY: posting a message never dereferences anything.
    let _ = unsafe {
        PostMessageW(
            Some(hwnd),
            WM_APP_SHOWN_BY_ANOTHER_COPY,
            WPARAM(0),
            LPARAM(0),
        )
    };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name no other test or program uses.
    fn unique_name(test: &str) -> String {
        format!("Local\\MyGearPanel-test-{test}-{}", std::process::id())
    }

    #[test]
    fn second_acquire_of_a_held_name_is_none() {
        let name = unique_name("held");

        let first = SingleInstance::acquire(&name).unwrap();
        let second = SingleInstance::acquire(&name).unwrap();

        assert!(first.is_some());
        assert!(second.is_none());
    }

    #[test]
    fn released_name_can_be_acquired_again() {
        let name = unique_name("released");
        let first = SingleInstance::acquire(&name).unwrap();
        drop(first);

        let again = SingleInstance::acquire(&name).unwrap();

        assert!(again.is_some());
    }
}
