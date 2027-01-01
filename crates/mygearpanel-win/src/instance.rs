//! Keeping one copy of the app running.
//!
//! Two copies would both talk to the same mouse and both write the settings
//! file. The first copy holds a named mutex; a second one sees that the
//! name is taken, brings the first copy's window to the front and exits.

use std::os::windows::io::{FromRawHandle, OwnedHandle};

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
use windows::core::HSTRING;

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
    /// process, or by a live [`SingleInstance`] of this one). One that runs as
    /// administrator does not let others open its name, which counts as taken.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Windows`] if the mutex cannot be created.
    pub fn acquire(name: &str) -> Result<Option<Self>, Error> {
        let name = HSTRING::from(name);
        // SAFETY: `name` is a valid wide string that outlives the call; no
        // security attributes.
        let handle = match unsafe { CreateMutexW(None, false, &name) } {
            Ok(handle) => handle,
            Err(err) if err.code() == ERROR_ACCESS_DENIED.to_hresult() => return Ok(None),
            Err(err) => return Err(err.into()),
        };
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

/// What [`show_running_window`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunningWindow {
    /// The window is in front.
    Shown,
    /// There is no window, e.g. because the other copy just starts or ends.
    Missing,
    /// Windows refuses to pass anything to the window: its copy runs as
    /// administrator and this one does not.
    Refused,
}

/// Brings the window titled `title` of a MyGearPanel that already runs to the front, shown
/// if it was hidden (closed to the background) and restored if it was
/// minimized.
///
/// Windows may refuse to switch the foreground window; it then flashes the
/// window's taskbar button instead.
#[must_use]
pub fn show_running_window(title: &str) -> RunningWindow {
    // SAFETY: the class name and the title are valid wide strings that outlive the call.
    let Ok(hwnd) = (unsafe { FindWindowW(WINDOW_CLASS, &HSTRING::from(title)) }) else {
        return RunningWindow::Missing;
    };
    // Here, not in the running copy: Windows lets the process the user
    // just started take the foreground.
    bring_to_front(hwnd);
    // Tells the running copy's app, which did not see the window shown.
    // SAFETY: posting a message never dereferences anything.
    let told = unsafe {
        PostMessageW(
            Some(hwnd),
            WM_APP_SHOWN_BY_ANOTHER_COPY,
            WPARAM(0),
            LPARAM(0),
        )
    };
    match told {
        Err(err) if err.code() == ERROR_ACCESS_DENIED.to_hresult() => RunningWindow::Refused,
        // Another failure only loses that notice.
        _ => RunningWindow::Shown,
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Security::{
        ACL, ACL_REVISION, InitializeAcl, InitializeSecurityDescriptor, PSECURITY_DESCRIPTOR,
        SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR, SetSecurityDescriptorDacl,
    };

    use super::*;

    /// `SECURITY_DESCRIPTOR_REVISION` (winnt.h), the only one there is.
    const DESCRIPTOR_REVISION: u32 = 1;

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
    fn name_of_a_copy_that_lets_nobody_in_is_taken() {
        let name = unique_name("refused");
        // No entry gives anybody a right, as if an administrator had made it.
        let mut nobody = ACL::default();
        let mut descriptor = SECURITY_DESCRIPTOR::default();
        let descriptor = PSECURITY_DESCRIPTOR((&raw mut descriptor).cast());
        let attributes = SECURITY_ATTRIBUTES {
            nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap(),
            lpSecurityDescriptor: descriptor.0,
            ..Default::default()
        };
        let wide_name = HSTRING::from(&name);
        let acl_size = u32::try_from(size_of::<ACL>()).unwrap();
        // SAFETY: `nobody` is writable and `acl_size` bytes long.
        unsafe { InitializeAcl(&raw mut nobody, acl_size, ACL_REVISION) }.unwrap();
        // SAFETY: `descriptor` points to a writable SECURITY_DESCRIPTOR.
        unsafe { InitializeSecurityDescriptor(descriptor, DESCRIPTOR_REVISION) }.unwrap();
        // SAFETY: both are initialized, and `nobody` outlives the descriptor.
        unsafe { SetSecurityDescriptorDacl(descriptor, true, Some(&raw const nobody), false) }
            .unwrap();
        // SAFETY: attributes and name are valid and outlive the call.
        let handle =
            unsafe { CreateMutexW(Some(&raw const attributes), false, &wide_name) }.unwrap();
        // SAFETY: `handle` is a new, valid handle that nothing else owns.
        let _held = unsafe { OwnedHandle::from_raw_handle(handle.0) };

        assert!(SingleInstance::acquire(&name).unwrap().is_none());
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
