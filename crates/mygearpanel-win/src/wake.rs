//! Sleeping until a HID report arrives or another thread has work.
//!
//! The device worker waits on the read events of its HID collections
//! ([`mygearpanel_core::Device::wait_handles`]) and on one [`WakeEvent`] that
//! the UI thread sets after it sent a command, all at once
//! ([`wait_for_any`]).

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;

use mygearpanel_core::WaitHandle;
use windows::Win32::Foundation::{E_FAIL, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::core::PCWSTR;

use crate::Error;
use crate::hid::timeout_millis;

/// An event another thread sets to wake the thread that waits on it.
///
/// It resets itself when a wait returns because of it, so one wake-up is
/// seen once; wake-ups set while nobody waits are kept until the next
/// wait.
#[derive(Debug)]
pub struct WakeEvent {
    event: OwnedHandle,
}

impl WakeEvent {
    /// Creates an event that is not set.
    ///
    /// # Errors
    ///
    /// Returns the Windows error if the event cannot be created.
    pub fn new() -> Result<Self, Error> {
        // SAFETY: plain call; no security attributes and no name. Auto-reset:
        // a wait that returns because of the event resets it.
        let event = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }?;
        // SAFETY: `event` is a new handle that nothing else owns.
        let event = unsafe { OwnedHandle::from_raw_handle(event.0) };
        Ok(Self { event })
    }

    /// Sets the event: the thread waiting on it wakes up, or the next wait
    /// returns at once.
    pub fn set(&self) {
        // SAFETY: the event is open while `self` lives. Setting an open
        // event cannot fail.
        let _ = unsafe { SetEvent(self.raw()) };
    }

    /// Returns the handle for a Windows call that sets the event itself; valid
    /// while `self` lives.
    pub(crate) fn raw(&self) -> HANDLE {
        HANDLE(self.event.as_raw_handle())
    }

    /// Returns the handle to pass to [`wait_for_any`]; valid while `self`
    /// lives.
    #[must_use]
    pub fn handle(&self) -> WaitHandle {
        WaitHandle(self.event.as_raw_handle().expose_provenance())
    }
}

/// Sleeps until one of `handles` is signalled, or until `timeout` has
/// passed (`None`: no limit). Returns the index of the signalled handle
/// (the lowest one if several are), or `None` after the timeout.
///
/// Takes between 1 and 64 handles; every one must stay open during the
/// call.
///
/// # Errors
///
/// Returns the Windows error if the wait fails (a closed handle, no
/// handle or more than 64).
pub fn wait_for_any(
    handles: &[WaitHandle],
    timeout: Option<Duration>,
) -> Result<Option<usize>, Error> {
    let events: Vec<HANDLE> = handles
        .iter()
        .map(|handle| HANDLE(std::ptr::with_exposed_provenance_mut(handle.0)))
        .collect();
    let millis = timeout.map_or(INFINITE, timeout_millis);
    // SAFETY: `events` is a live local; the caller keeps every handle open
    // during the call. A closed handle makes the call fail, it touches no
    // memory of ours.
    let waited = unsafe { WaitForMultipleObjects(&events, false, millis) };
    if waited == WAIT_TIMEOUT {
        return Ok(None);
    }
    if waited == WAIT_FAILED {
        return Err(windows::core::Error::from_thread().into());
    }
    let index = waited.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    if index < events.len() {
        return Ok(Some(index));
    }
    // WAIT_ABANDONED_n: only mutexes are abandoned, and none is waited on.
    Err(windows::core::Error::new(E_FAIL, format!("unexpected wait result {:#x}", waited.0)).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_event_wakes_one_wait() {
        let first = WakeEvent::new().unwrap();
        let second = WakeEvent::new().unwrap();
        second.set();

        let woke = wait_for_any(&[first.handle(), second.handle()], None).unwrap();
        let again = wait_for_any(&[first.handle(), second.handle()], Some(Duration::ZERO));

        assert_eq!(woke, Some(1));
        assert_eq!(again.unwrap(), None);
    }

    #[test]
    fn wait_without_a_set_event_times_out() {
        let event = WakeEvent::new().unwrap();

        let woke = wait_for_any(&[event.handle()], Some(Duration::from_millis(1)));

        assert_eq!(woke.unwrap(), None);
    }
}
