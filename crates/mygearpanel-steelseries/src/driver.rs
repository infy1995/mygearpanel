//! [`SteelSeriesKeyboard`] and [`SteelSeriesHeadset`]: [`Device`] drivers for
//! SteelSeries Apex keyboards and Arctis Nova 7 wireless headsets.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    Battery, Brightness, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, Error,
    HeadsetSetting, HeadsetSettingKind, KeyboardLayout, Lighting, Result, Setting, SettingKind,
    Transport, WaitHandle,
};

use crate::models::{KeyIdRange, Model};
use crate::protocol::{
    HEADSET_REPORT_LEN, HeadsetAudioSettings, HeadsetBluetoothSettings, HeadsetNotification,
    HeadsetPowerSettings, HeadsetStatus, OLED_PIXELS_LEN, decode_headset_audio,
    decode_headset_bluetooth, decode_headset_mic_muted, decode_headset_notification,
    decode_headset_power, decode_headset_status, encode_direct_lighting, encode_headset_audio_read,
    encode_headset_auto_shut_off, encode_headset_bluetooth_call_attenuation,
    encode_headset_bluetooth_on_power_up, encode_headset_mic_volume, encode_headset_mute_led,
    encode_headset_power_read, encode_headset_save, encode_headset_sidetone,
    encode_headset_status_request, encode_headset_volume_limiter, encode_oled_frame,
    encode_onboard_lighting, is_headset_audio_reply, is_headset_power_reply,
    is_headset_status_reply,
};

/// How long to wait for a `0xB0`, `0x20`, or `0xA0` reply from the Arctis Nova 7 transmitter.
const HEADSET_STATUS_TIMEOUT: Duration = Duration::from_millis(500);

/// Maximum diagnostic note lines kept between [`Device::take_notes`] calls.
const MAX_NOTES: usize = 32;

/// Settings supported by [`SteelSeriesHeadset`].
const HEADSET_SETTINGS: &[SettingKind] = &[
    SettingKind::Headset(HeadsetSettingKind::VolumeLimiter),
    SettingKind::Headset(HeadsetSettingKind::MicMuted),
    SettingKind::Headset(HeadsetSettingKind::MicSensitivity),
    SettingKind::Headset(HeadsetSettingKind::MicMonitoring),
    SettingKind::Headset(HeadsetSettingKind::AutoShutOff),
    SettingKind::Headset(HeadsetSettingKind::MuteLedBrightness),
    SettingKind::Headset(HeadsetSettingKind::BluetoothOnPowerUp),
    SettingKind::Headset(HeadsetSettingKind::BluetoothCallAttenuation),
];

/// A connected SteelSeries Apex keyboard.
#[derive(Debug)]
pub struct SteelSeriesKeyboard<T: Transport> {
    transport: T,
    info: DeviceInfo,
    capabilities: Capabilities,
    supported: Vec<SettingKind>,
    lighting_key_ranges: &'static [KeyIdRange],
    layout: Option<&'static KeyboardLayout>,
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
                battery: model.battery,
                oled: model.oled,
                lighting: model.lighting,
                level_steps: Vec::new(),
            },
            supported,
            lighting_key_ranges: model.lighting_key_ranges,
            layout: model.layout,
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
            | Setting::Sleep(_)
            | Setting::StoredLight(_)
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

    fn keyboard_layout(&self) -> Option<&'static KeyboardLayout> {
        self.layout
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }
}

/// A SteelSeries Arctis Nova 7 wireless headset behind its USB transmitter.
///
/// Reads and applies onboard settings over `MI_03` (`0x20`, `0xA0`, `0xB0`,
/// `0x37`, `0x39`, `0x3A`, `0xA3`, `0xAE`, `0xB2`, `0xB3`, `0x09`) and listens
/// passively for connection, battery, charging, and microphone mute
/// notifications on `MI_05`.
#[derive(Debug)]
pub struct SteelSeriesHeadset<T: Transport> {
    transport: T,
    info: DeviceInfo,
    connection: Connection,
    has_battery: bool,
    connected: bool,
    waiting: bool,
    battery: Option<Battery>,
    mic_muted: Option<bool>,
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
        match status {
            HeadsetStatus::Connected(battery) => {
                headset.connected = true;
                headset.waiting = false;
                headset.battery = Some(battery);
                // Notifications read ahead of a connected 0xB0 reply are
                // superseded by the status reply itself.
                headset.pending_events.clear();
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
            connection: model.connection,
            has_battery: model.battery,
            connected: false,
            waiting: true,
            battery: None,
            mic_muted: None,
            pending_events: VecDeque::new(),
            notes: Vec::new(),
        }
    }

    /// Sends `request` and waits for the matching reply until
    /// [`HEADSET_STATUS_TIMEOUT`] elapses, preserving any status notifications
    /// that arrive ahead of it.
    fn query_reply(
        &mut self,
        request: &[u8; HEADSET_REPORT_LEN],
        is_reply: impl Fn(&[u8]) -> bool,
    ) -> Result<([u8; HEADSET_REPORT_LEN], usize)> {
        self.transport.write(request)?;
        let deadline = Instant::now() + HEADSET_STATUS_TIMEOUT;
        let mut buf = [0_u8; HEADSET_REPORT_LEN];
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Timeout);
            }
            let len = self.transport.read(&mut buf, remaining)?;
            let report = &buf[..len];
            if is_reply(report) {
                return Ok((buf, len));
            }
            if let Some(notification) = decode_headset_notification(report) {
                self.record_note(report);
                if let Some(event) = self.event_of(notification) {
                    self.pending_events.push_back(event);
                }
            }
        }
    }

    /// Sends `0xB0` and decodes the headset connection and battery reply.
    fn query_status(&mut self) -> Result<HeadsetStatus> {
        let request = encode_headset_status_request();
        let (buf, len) = self.query_reply(&request, is_headset_status_reply)?;
        decode_headset_status(&buf[..len])
    }

    /// Sends `0xB0` and decodes the current Bluetooth settings.
    fn query_bluetooth(&mut self) -> Result<HeadsetBluetoothSettings> {
        let request = encode_headset_status_request();
        let (buf, len) = self.query_reply(&request, is_headset_status_reply)?;
        decode_headset_bluetooth(&buf[..len])
    }

    /// Sends `0xB0` and decodes the current microphone mute state.
    fn query_mic_muted(&mut self) -> Result<bool> {
        let request = encode_headset_status_request();
        let (buf, len) = self.query_reply(&request, is_headset_status_reply)?;
        decode_headset_mic_muted(&buf[..len])
    }

    /// Sends `0x20` and decodes the current microphone settings.
    fn query_audio(&mut self) -> Result<HeadsetAudioSettings> {
        let request = encode_headset_audio_read();
        let (buf, len) = self.query_reply(&request, is_headset_audio_reply)?;
        decode_headset_audio(&buf[..len])
    }

    /// Sends `0xA0` and decodes the current power settings.
    fn query_power(&mut self) -> Result<HeadsetPowerSettings> {
        let request = encode_headset_power_read();
        let (buf, len) = self.query_reply(&request, is_headset_power_reply)?;
        decode_headset_power(&buf[..len])
    }

    /// Updates internal state from a decoded `MI_05` notification and returns
    /// the corresponding [`DeviceEvent`], if the state changed.
    fn event_of(&mut self, notification: HeadsetNotification) -> Option<DeviceEvent> {
        match notification {
            HeadsetNotification::Connected => {
                if self.waiting || !self.connected {
                    self.waiting = false;
                    self.connected = true;
                    Some(DeviceEvent::Connected)
                } else {
                    None
                }
            }
            HeadsetNotification::Disconnected => {
                if self.connected {
                    self.connected = false;
                    self.mic_muted = None;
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
            HeadsetNotification::MicMuted(muted) => {
                if !self.connected || self.waiting || self.mic_muted == Some(muted) {
                    return None;
                }
                self.mic_muted = Some(muted);
                Some(DeviceEvent::SettingChanged(Setting::Headset(
                    HeadsetSetting::MicMuted(muted),
                )))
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
        HEADSET_SETTINGS
    }

    fn keeps_settings(&self) -> bool {
        true
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        let report = match setting {
            Setting::Headset(HeadsetSetting::VolumeLimiter(enabled)) => {
                encode_headset_volume_limiter(enabled)
            }
            Setting::Headset(HeadsetSetting::MicSensitivity(level)) => {
                encode_headset_mic_volume(level)
            }
            Setting::Headset(HeadsetSetting::MicMonitoring(level)) => {
                encode_headset_sidetone(level)
            }
            Setting::Headset(HeadsetSetting::AutoShutOff(after)) => {
                encode_headset_auto_shut_off(after)
            }
            Setting::Headset(HeadsetSetting::MuteLedBrightness(level)) => {
                encode_headset_mute_led(level)
            }
            Setting::Headset(HeadsetSetting::BluetoothOnPowerUp(enabled)) => {
                encode_headset_bluetooth_on_power_up(enabled)
            }
            Setting::Headset(HeadsetSetting::BluetoothCallAttenuation(mode)) => {
                encode_headset_bluetooth_call_attenuation(mode)
            }
            Setting::Headset(HeadsetSetting::MicMuted(_)) => {
                return Err(Error::InvalidValue {
                    setting: setting.kind(),
                    reason: "the headset changes microphone mute itself".to_owned(),
                });
            }
            _ => return Err(Error::UnsupportedSetting(setting.kind())),
        };
        if self.waiting || !self.connected {
            return Err(Error::Disconnected);
        }
        self.transport.write(&report)?;
        self.transport.write(&encode_headset_save())?;
        Ok(())
    }

    fn connection(&self) -> Connection {
        self.connection
    }

    fn is_waiting(&self) -> bool {
        self.waiting
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            dpi: None,
            polling_rates: Vec::new(),
            battery: self.has_battery,
            oled: None,
            lighting: None,
            level_steps: vec![
                (HeadsetSettingKind::MicSensitivity, 7),
                (HeadsetSettingKind::MicMonitoring, 3),
            ],
        })
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        if !HEADSET_SETTINGS.contains(&kind) {
            return Err(Error::UnsupportedSetting(kind));
        }
        if self.waiting || !self.connected {
            return Ok(None);
        }
        match kind {
            SettingKind::Headset(HeadsetSettingKind::VolumeLimiter) => {
                let audio = self.query_audio()?;
                Ok(Some(Setting::Headset(HeadsetSetting::VolumeLimiter(
                    audio.volume_limiter,
                ))))
            }
            SettingKind::Headset(HeadsetSettingKind::MicMuted) => {
                let muted = self.query_mic_muted()?;
                self.mic_muted = Some(muted);
                Ok(Some(Setting::Headset(HeadsetSetting::MicMuted(muted))))
            }
            SettingKind::Headset(HeadsetSettingKind::MicSensitivity) => {
                let audio = self.query_audio()?;
                Ok(Some(Setting::Headset(HeadsetSetting::MicSensitivity(
                    audio.mic_sensitivity,
                ))))
            }
            SettingKind::Headset(HeadsetSettingKind::MicMonitoring) => {
                let audio = self.query_audio()?;
                Ok(Some(Setting::Headset(HeadsetSetting::MicMonitoring(
                    audio.mic_monitoring,
                ))))
            }
            SettingKind::Headset(HeadsetSettingKind::AutoShutOff) => {
                let power = self.query_power()?;
                Ok(Some(Setting::Headset(HeadsetSetting::AutoShutOff(
                    power.auto_shut_off,
                ))))
            }
            SettingKind::Headset(HeadsetSettingKind::MuteLedBrightness) => {
                let power = self.query_power()?;
                Ok(Some(Setting::Headset(HeadsetSetting::MuteLedBrightness(
                    power.mute_led,
                ))))
            }
            SettingKind::Headset(HeadsetSettingKind::BluetoothOnPowerUp) => {
                let bluetooth = self.query_bluetooth()?;
                Ok(Some(Setting::Headset(HeadsetSetting::BluetoothOnPowerUp(
                    bluetooth.on_power_up,
                ))))
            }
            SettingKind::Headset(HeadsetSettingKind::BluetoothCallAttenuation) => {
                let bluetooth = self.query_bluetooth()?;
                Ok(Some(Setting::Headset(
                    HeadsetSetting::BluetoothCallAttenuation(bluetooth.call_attenuation),
                )))
            }
            _ => Err(Error::UnsupportedSetting(kind)),
        }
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
                if self.connected {
                    self.connected = false;
                    self.mic_muted = None;
                    self.pending_events.push_back(DeviceEvent::Disconnected);
                }
                Ok(None)
            }
        }
    }

    fn take_control(&mut self) -> Result<()> {
        match self.query_status()? {
            HeadsetStatus::Connected(battery) => {
                self.connected = true;
                self.battery = Some(battery);
                self.pending_events.push_back(DeviceEvent::Battery(battery));
                Ok(())
            }
            HeadsetStatus::Disconnected => {
                if self.connected {
                    self.connected = false;
                    self.mic_muted = None;
                    self.pending_events.push_back(DeviceEvent::Disconnected);
                }
                Ok(())
            }
        }
    }

    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        if let Some(event) = self.pending_events.pop_front() {
            if event == DeviceEvent::Connected {
                self.waiting = false;
                self.connected = true;
            }
            return Ok(Some(event));
        }
        let mut buf = [0_u8; HEADSET_REPORT_LEN];
        let mut wait = timeout;
        loop {
            let len = match self.transport.read(&mut buf, wait) {
                Ok(len) => len,
                Err(Error::Timeout) => return Ok(None),
                Err(error) => return Err(error),
            };
            wait = Duration::ZERO;
            let report = &buf[..len];
            if let Some(notification) = decode_headset_notification(report) {
                self.record_note(report);
                if let Some(event) = self.event_of(notification) {
                    return Ok(Some(event));
                }
            }
        }
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }
}
