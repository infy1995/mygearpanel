//! Core types and traits of OmniGear.
//!
//! This crate knows nothing about specific vendors or the operating system.
//! It defines the shared vocabulary every other crate speaks:
//!
//! - [`Setting`] and its validated value types ([`Dpi`], [`PollingRate`], [`LiftOff`]):
//!   *what* can be changed on a device,
//! - [`Device`]: a driver for one physical device,
//! - [`Transport`]: the only way a driver may send and receive bytes,
//! - [`connected_devices`]: the devices every frontend shows,
//! - [`Error`] and [`Result`]: the error type used across the project.
//!
//! # Examples
//!
//! ```
//! use omnigear_core::{Dpi, Setting, SettingKind};
//!
//! let setting = Setting::Dpi(Dpi::new(1600)?);
//! assert_eq!(setting.kind(), SettingKind::Dpi);
//! # Ok::<(), omnigear_core::Error>(())
//! ```

#![forbid(unsafe_code)]

mod battery;
mod capabilities;
mod device;
mod discovery;
mod error;
mod setting;
mod transport;

pub use battery::Battery;
pub use capabilities::{Capabilities, DpiRange, DpiSegment};
pub use device::{Connection, Device, DeviceEvent, DeviceInfo, DeviceKind};
pub use discovery::connected_devices;
pub use error::{Error, Result};
pub use setting::{Dpi, LiftOff, PollingRate, Setting, SettingKind};
#[cfg(any(test, feature = "testing"))]
pub use transport::MockTransport;
pub use transport::Transport;
