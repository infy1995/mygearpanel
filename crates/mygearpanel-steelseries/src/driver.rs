//! [`SteelSeriesKeyboard`] and [`SteelSeriesHeadset`]: [`Device`] drivers for
//! SteelSeries Apex keyboards and Arctis Nova 7 wireless headsets.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    Battery, Brightness, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, Error,
    Lighting, Result, Setting, SettingKind, Transport, WaitHandle,
};

use crate::models::{KeyIdRange, Model};
use crate::protocol::{
    HEADSET_REPORT_LEN, HeadsetNotification, HeadsetStatus, OLED_PIXELS_LEN,
    decode_headset_notification, decode_headset_status, encode_direct_lighting,
    encode_headset_status_request, encode_oled_frame, encode_onboard_lighting,
    is_headset_status_reply,
};

/// How long to wait for a `0xB0` status reply from the Arctis Nova 7 transmitter.
const HEADSET_STATUS_TIMEOUT: Duration = Duration::from_millis(500);

/// Maximum unrelated reports skipped while waiting for a status reply or notification.
const MAX_SKIP_REPORTS: usize = 16;

/// Maximum diagnostic note lines kept between [`Device::take_notes`] calls.
const MAX_NOTES: usize = 32;

/// A connected SteelSeries Apex keyboard.
#[derive(Debug)]
pub struct SteelSeriesKeyboard<T: Transport> {
    transport: T,
    info: DeviceInfo,
    capabilities: Capabilities,
    supported: Vec<SettingKind>,
    lighting_key_ranges: &'static [KeyIdRange],
    lighting: Lighting,
    brightness: Brightness,
}

impl<T: Transport> SteelSeriesKeyboard<T> {
    /// Wraps an already opened transport for a known SteelSeries `model`.
    #[must_use]
    pub fn new(transport: T, model: &Model) -> Self {
        // Brightness comes before Lighting so restoring both saved settings on
        // connect applies the saved brightness once, in the single direct-RGB
        // report, without a 100% flash.
        let mut supported = Vec::new();
        if let Some(lighting) = model.lighting {
            if lighting.brightness.is_supported() {
                supported.push(SettingKind::Brightness);
            }
            if lighting.static_color || lighting.onboard {
                supported.push(SettingKind::Lighting);
            }
        }
        Self {
            transport,
            info: DeviceInfo {
                vendor_id: crate::VENDOR_ID,
                product_id: model.product_id,
                name: model.name.to_owned(),
                kind: model.kind,
            },
            capabilities: Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                lift_off: false,
                dpi_xy: false,
                battery: model.battery,
                oled: model.oled,
                lighting: model.lighting,
            },
            supported,
            lighting_key_ranges: model.lighting_key_ranges,
            lighting: Lighting::Onboard,
            brightness: Brightness::FULL,
        }
    }
}

impl<T: Transport> Device for SteelSeriesKeyboard<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &self.supported
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        let kind = setting.kind();
        if !self.supported.contains(&kind) {
            return Err(Error::UnsupportedSetting(kind));
        }
        match setting {
            Setting::Lighting(Lighting::Static(color)) => {
                if !self
                    .capabilities
                    .lighting
                    .is_some_and(|caps| caps.static_color)
                {
                    return Err(Error::InvalidValue {
                        setting: kind,
                        reason: "static color is not supported by this device".to_owned(),
                    });
                }
                let report =
                    encode_direct_lighting(self.lighting_key_ranges, color, self.brightness)?;
                self.transport.write_feature(&report)?;
                self.lighting = Lighting::Static(color);
                Ok(())
            }
            Setting::Lighting(Lighting::Onboard) => {
                if !self.capabilities.lighting.is_some_and(|caps| caps.onboard) {
                    return Err(Error::InvalidValue {
                        setting: kind,
                        reason: "onboard lighting is not supported by this device".to_owned(),
                    });
                }
                let report = encode_onboard_lighting();
                self.transport.write(&report)?;
                self.lighting = Lighting::Onboard;
                Ok(())
            }
            Setting::Brightness(brightness) => {
                if let Lighting::Static(color) = self.lighting {
                    let report =
                        encode_direct_lighting(self.lighting_key_ranges, color, brightness)?;
                    self.transport.write_feature(&report)?;
                }
                self.brightness = brightness;
                Ok(())
            }
            Setting::Dpi(_)
            | Setting::DpiXy { .. }
            | Setting::PollingRate(_)
            | Setting::LiftOff(_)
            | Setting::Headset(_) => Err(Error::UnsupportedSetting(kind)),
        }
    }

    fn connection(&self) -> Connection {
        Connection::Wired
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(self.capabilities.clone())
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        if !self.supported.contains(&kind) {
            return Err(Error::UnsupportedSetting(kind));
        }
        // Apex Pro Gen 1 does not report its current direct RGB color or
        // brightness back over HID.
        Ok(None)
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        Ok(None)
    }

    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        let mut buf = [0_u8; 65];
        match self.transport.read(&mut buf, timeout) {
            Ok(_) | Err(Error::Timeout) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn write_oled(&mut self, pixels: &[u8]) -> Result<()> {
        if self.capabilities.oled.is_none() {
            return Err(Error::Transport {
                message: "OLED display is not supported by this device".to_owned(),
            });
        }
        let report = encode_oled_frame(pixels)?;
        self.transport.write_feature(&report)
    }

    fn clear_oled(&mut self) -> Result<()> {
        self.write_oled(&[0_u8; OLED_PIXELS_LEN])
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }
}

/// A SteelSeries Arctis Nova 7 wireless headset behind its USB transmitter.
///
/// Only reads status (`0xB0`) and listens for connection, battery, and
/// charging notifications on `MI_05`. No settings are written.
#[derive(Debug)]
pub struct SteelSeriesHeadset<T: Transport> {
    transport: T,
    info: DeviceInfo,
    connected: bool,
    waiting: bool,
    battery: Option<Battery>,
    pending_events: VecDeque<DeviceEvent>,
    notes: Vec<String>,
}

impl<T: Transport> SteelSeriesHeadset<T> {
    /// Connects to the headset behind `transport` by sending a read-only
    /// status query (`0xB0`).
    ///
    /// A switched-off headset returns an `Ok` driver with
    /// [`Device::is_waiting`] set to `true`; its `MI_05` link-up notification
    /// (`0xB9 0x03`) will arrive as [`DeviceEvent::Connected`].
    ///
    /// # Errors
    ///
    /// Returns a transport or protocol error if the transmitter cannot be
    /// queried or replies with an invalid status report.
    pub fn connect(transport: T, model: &Model) -> Result<Self> {
        let mut headset = Self::waiting(transport, model);
        let status = headset.query_status()?;
        // Notifications that arrived ahead of the initial 0xB0 reply are
        // superseded by the status reply itself.
        headset.pending_events.clear();
        match status {
            HeadsetStatus::Connected(battery) => {
                headset.connected = true;
                headset.waiting = false;
                headset.battery = Some(battery);
            }
            HeadsetStatus::Disconnected => {
                headset.connected = false;
                headset.waiting = true;
                headset.battery = None;
            }
        }
        Ok(headset)
    }

    /// Keeps the transmitter open for a switched-off headset without sending
    /// anything.
    #[must_use]
    pub fn waiting(transport: T, model: &Model) -> Self {
        Self {
            transport,
            info: DeviceInfo {
                vendor_id: crate::VENDOR_ID,
                product_id: model.product_id,
                name: model.name.to_owned(),
                kind: model.kind,
            },
            connected: false,
            waiting: true,
            battery: None,
            pending_events: VecDeque::new(),
            notes: Vec::new(),
        }
    }

    /// Sends `0xB0` and waits for its reply while preserving any status
    /// notifications that arrive ahead of it.
    fn query_status(&mut self) -> Result<HeadsetStatus> {
        let request = encode_headset_status_request();
        self.transport.write(&request)?;
        let deadline = Instant::now() + HEADSET_STATUS_TIMEOUT;
        let mut buf = [0_u8; HEADSET_REPORT_LEN];
        for _ in 0..MAX_SKIP_REPORTS {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Timeout);
            }
            let len = self.transport.read(&mut buf, remaining)?;
            let report = &buf[..len];
            if is_headset_status_reply(report) {
                return decode_headset_status(report);
            }
            if let Some(notification) = decode_headset_notification(report) {
                self.record_note(report);
                if let Some(event) = self.event_of(notification) {
                    self.pending_events.push_back(event);
                }
            }
        }
        Err(Error::Timeout)
    }

    /// Updates internal state from a decoded `MI_05` notification and returns
    /// the corresponding [`DeviceEvent`], if the state changed.
    fn event_of(&mut self, notification: HeadsetNotification) -> Option<DeviceEvent> {
        match notification {
            HeadsetNotification::Connected => {
                if self.waiting {
                    Some(DeviceEvent::Connected)
                } else if !self.connected {
                    self.connected = true;
                    Some(DeviceEvent::Connected)
                } else {
                    None
                }
            }
            HeadsetNotification::Disconnected => {
                if self.connected {
                    self.connected = false;
                    Some(DeviceEvent::Disconnected)
                } else {
                    None
                }
            }
            HeadsetNotification::BatteryPercent(percent) => {
                if !self.connected || self.waiting {
                    return None;
                }
                let charging = self.battery.is_some_and(|battery| battery.charging);
                let next = Battery::new(percent, charging).ok()?;
                if self.battery == Some(next) {
                    return None;
                }
                self.battery = Some(next);
                Some(DeviceEvent::Battery(next))
            }
            HeadsetNotification::Charging(charging) => {
                if !self.connected || self.waiting {
                    return None;
                }
                let current = self.battery?;
                let next = Battery::new(current.percent, charging).ok()?;
                if self.battery == Some(next) {
                    return None;
                }
                self.battery = Some(next);
                Some(DeviceEvent::Battery(next))
            }
        }
    }

    fn record_note(&mut self, report: &[u8]) {
        if self.notes.len() >= MAX_NOTES {
            return;
        }
        let shown = report.len().min(4);
        let mut line = String::with_capacity(shown * 3);
        for (index, byte) in report[..shown].iter().enumerate() {
            if index > 0 {
                line.push(' ');
            }
            let _ = write!(line, "{byte:02x}");
        }
        self.notes.push(line);
    }
}

impl<T: Transport> Device for SteelSeriesHeadset<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &[]
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        Err(Error::UnsupportedSetting(setting.kind()))
    }

    fn connection(&self) -> Connection {
        Connection::Wireless
    }

    fn is_waiting(&self) -> bool {
        self.waiting
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            dpi: None,
            polling_rates: Vec::new(),
            lift_off: false,
            dpi_xy: false,
            battery: true,
            oled: None,
            lighting: None,
        })
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        Err(Error::UnsupportedSetting(kind))
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        if self.waiting {
            return Ok(None);
        }
        match self.query_status()? {
            HeadsetStatus::Connected(battery) => {
                self.connected = true;
                self.battery = Some(battery);
                Ok(Some(battery))
            }
            HeadsetStatus::Disconnected => {
                self.connected = false;
                Ok(None)
            }
        }
    }

    fn take_control(&mut self) -> Result<()> {
        match self.query_status() {
            Ok(HeadsetStatus::Connected(battery)) => {
                self.connected = true;
                self.battery = Some(battery);
                self.pending_events.push_back(DeviceEvent::Battery(battery));
                Ok(())
            }
            Ok(HeadsetStatus::Disconnected) | Err(Error::Timeout) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        if let Some(event) = self.pending_events.pop_front() {
            return Ok(Some(event));
        }
        let mut buf = [0_u8; HEADSET_REPORT_LEN];
        for attempt in 0..MAX_SKIP_REPORTS {
            let wait = if attempt == 0 {
                timeout
            } else {
                Duration::ZERO
            };
            let len = match self.transport.read(&mut buf, wait) {
                Ok(len) => len,
                Err(Error::Timeout) => return Ok(None),
                Err(error) => return Err(error),
            };
            let report = &buf[..len];
            if let Some(notification) = decode_headset_notification(report) {
                self.record_note(report);
                if let Some(event) = self.event_of(notification) {
                    return Ok(Some(event));
                }
            }
        }
        Ok(None)
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }
}
