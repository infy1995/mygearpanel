//! Device description and the [`Device`] trait every driver implements.

use std::time::Duration;

use crate::{Battery, Capabilities, Result, Setting, SettingKind, WaitHandle};

/// What sort of peripheral a device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceKind {
    /// A mouse.
    Mouse,
    /// A keyboard.
    Keyboard,
    /// A headset.
    Headset,
}

/// Static information that identifies a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// USB vendor ID, e.g. `0x046d` for Logitech.
    pub vendor_id: u16,
    /// USB product ID.
    pub product_id: u16,
    /// Human readable name, e.g. "PRO X SUPERLIGHT 2".
    pub name: String,
    /// What sort of peripheral this is.
    pub kind: DeviceKind,
}

/// How a device is connected to the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Connection {
    /// Through a radio receiver.
    Wireless,
    /// Through a cable.
    Wired,
}

/// Something a device reports on its own, without being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceEvent {
    /// The device came online (woke up or came into range).
    Connected,
    /// The device went offline (asleep or out of range).
    Disconnected,
    /// The battery state changed.
    Battery(Battery),
}

/// A driver for one connected device.
///
/// A driver translates high level [`Setting`]s into the vendor's byte
/// protocol and sends them through a [`Transport`](crate::Transport).
pub trait Device {
    /// Returns the identification of the device this driver controls.
    fn info(&self) -> &DeviceInfo;

    /// Returns the kinds of settings this device can change.
    fn supported_settings(&self) -> &[SettingKind];

    /// Applies one setting to the device.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnsupportedSetting`](crate::Error::UnsupportedSetting)
    /// if the device cannot change this setting, or a transport/protocol error
    /// if talking to the device fails.
    fn apply(&mut self, setting: Setting) -> Result<()>;

    /// Returns how the device is connected.
    fn connection(&self) -> Connection;

    /// Asks the device what it can do.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn capabilities(&mut self) -> Result<Capabilities>;

    /// Reads the current value of one setting from the device.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnsupportedSetting`](crate::Error::UnsupportedSetting)
    /// if the device does not have this setting, or a transport/protocol error
    /// if talking to the device fails.
    fn read(&mut self, kind: SettingKind) -> Result<Setting>;

    /// Reads the battery, or `None` if the device has none.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn battery(&mut self) -> Result<Option<Battery>>;

    /// Makes the device take its settings from the computer again after a
    /// reconnect, before saved settings are sent.
    ///
    /// Some devices fall back to settings stored in themselves when they
    /// wake up (a Logitech mouse returns to onboard mode). The default does
    /// nothing.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn take_control(&mut self) -> Result<()> {
        Ok(())
    }

    /// Takes the diagnostic notes gathered since the last call, oldest
    /// first, for a log: for example the raw bytes of each notification
    /// the device sent. The default has none.
    fn take_notes(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// Waits up to `timeout` for the device to report something on its own.
    /// A zero timeout does not wait, but still collects the reports that
    /// already arrived (the device's [`Device::wait_handles`] said so).
    ///
    /// Returns `None` if nothing happened in that time.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>>;

    /// Returns the handles that become signalled when the device has
    /// something to read, so a caller can sleep until then. A driver
    /// forwards its transport's handles. The default has none: a caller
    /// that sleeps (the app's device worker) then never wakes for the
    /// device's reports, and sees them only when it wakes for something
    /// else.
    fn wait_handles(&self) -> Vec<WaitHandle> {
        Vec::new()
    }
}
