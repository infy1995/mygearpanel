//! The [`Transport`] trait: the only way drivers talk to hardware.
//!
//! Drivers never open devices themselves. They get a `Transport` and only
//! write and read raw reports. In production that is a HID handle (it lives in
//! `mygearpanel-win`, not in this crate); in tests it is `MockTransport` (enabled by the
//! `testing` feature), which lets us check the exact bytes a driver sends
//! without any device plugged in.

use std::time::Duration;

use crate::Result;

#[cfg(any(test, feature = "testing"))]
mod mock;

#[cfg(any(test, feature = "testing"))]
pub use mock::MockTransport;

/// A bidirectional channel of raw reports to and from one device.
pub trait Transport {
    /// Sends one report to the device.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Disconnected`](crate::Error::Disconnected) if the
    /// device is gone and [`Error::Transport`](crate::Error::Transport) if the
    /// report could not be sent for another reason.
    fn write(&mut self, report: &[u8]) -> Result<()>;

    /// Sends one HID feature report to the device.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Disconnected`](crate::Error::Disconnected) if the
    /// device is gone and [`Error::Transport`](crate::Error::Transport) if
    /// feature reports are not supported or sending fails.
    fn write_feature(&mut self, _report: &[u8]) -> Result<()> {
        Err(crate::Error::Transport {
            message: "feature reports are not supported".to_owned(),
        })
    }

    /// Waits up to `timeout` for one report and copies it into `buf`.
    ///
    /// Returns the number of bytes written into `buf`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Timeout`](crate::Error::Timeout) if no report arrived
    /// in time, [`Error::Disconnected`](crate::Error::Disconnected) if the
    /// device is gone, and [`Error::Transport`](crate::Error::Transport) if
    /// reading fails for another reason.
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize>;

    /// Asks the device for an input report and copies it into `buf`, whose
    /// first byte names the report ID.
    ///
    /// Only for a device that keeps its reports until it is asked; every
    /// other device sends them on its own ([`Self::read`]). Returns the number
    /// of bytes written into `buf`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Disconnected`](crate::Error::Disconnected) if the
    /// device is gone and [`Error::Transport`](crate::Error::Transport) if
    /// asking is not supported or fails for another reason.
    fn ask_input_report(&mut self, _buf: &mut [u8]) -> Result<usize> {
        Err(crate::Error::Transport {
            message: "asking for input reports is not supported".to_owned(),
        })
    }

    /// Returns the handles that become signalled when a report is ready to
    /// be read, one per input channel of the device, so a caller can sleep
    /// until the device speaks. The default has none: such a transport can
    /// only be polled.
    fn wait_handles(&self) -> Vec<WaitHandle> {
        Vec::new()
    }
}

/// An opaque operating system handle a caller can wait on.
///
/// The core crate does not know what it is; the platform crate that made
/// the handle and the code that waits on it agree on the meaning (on
/// Windows, an event handle).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitHandle(pub usize);
