//! [`SteelSeriesKeyboard`] and [`SteelSeriesHeadset`]: [`Device`] drivers for
//! SteelSeries Apex keyboards and Arctis Nova 7 wireless headsets.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    Band, Battery, Brightness, Capabilities, ComputerControl, Connection, ControlCapabilities,
    Device, DeviceEvent, DeviceInfo, Equalizer, EqualizerPresets, EqualizerSpec, Error,
    FirmwarePart, FirmwareVersion, GamePreset, HeadsetSetting, HeadsetSettingKind, KeyboardLayout,
    LightFrame, Lighting, MicPreset, Result, Setting, SettingKind, Transport, WaitHandle,
    backup_text,
};

use crate::models::{KeyIdRange, Model};
use crate::protocol::{
    HEADSET_EQ_BAND_COUNT, HEADSET_EQ_FREQUENCIES, HEADSET_REPORT_LEN, HeadsetAudioSettings,
    HeadsetBluetoothSettings, HeadsetEqBand, HeadsetNotification, HeadsetPowerSettings,
    HeadsetStatus, KEYBOARD_REPORT_LEN, OLED_PIXELS_LEN, decode_firmware_version,
    decode_headset_audio, decode_headset_bluetooth, decode_headset_eq, decode_headset_mic_muted,
    decode_headset_notification, decode_headset_power, decode_headset_status, encode_direct_frame,
    encode_direct_lighting, encode_firmware_version_request, encode_headset_audio_read,
    encode_headset_auto_shut_off, encode_headset_bluetooth_call_attenuation,
    encode_headset_bluetooth_on_power_up, encode_headset_eq_commit, encode_headset_eq_name_read,
    encode_headset_eq_name_write, encode_headset_eq_read, encode_headset_eq_write,
    encode_headset_mic_volume, encode_headset_mute_led, encode_headset_power_read,
    encode_headset_save, encode_headset_sidetone, encode_headset_status_request,
    encode_headset_volume_limiter, encode_oled_frame, encode_onboard_lighting, eq_curve_text,
    headset_game_preset_spec, headset_mic_preset_spec, is_headset_audio_reply,
    is_headset_eq_name_reply, is_headset_eq_reply, is_headset_power_reply, is_headset_status_reply,
    match_headset_game_preset, match_headset_mic_preset, parse_eq_curve,
};

/// How long to wait for a `0xB0`, `0x20`, `0x32`, or `0xA0` reply from the Arctis Nova 7 transmitter.
const HEADSET_STATUS_TIMEOUT: Duration = Duration::from_millis(500);

/// How long to wait for the firmware version of a keyboard.
const FIRMWARE_TIMEOUT: Duration = Duration::from_millis(500);

/// Highest equalizer gain supported by the Arctis Nova 7, in tenths of a
/// decibel (+12.0 dB).
const HEADSET_MAX_EQ_GAIN: i8 = 120;

/// Maximum diagnostic note lines kept between [`Device::take_notes`] calls.
const MAX_NOTES: usize = 32;

/// Base settings supported by [`SteelSeriesHeadset`] before the 10-band
/// game and microphone equalizers.
const HEADSET_BASE_SETTINGS: &[SettingKind] = &[
    SettingKind::Headset(HeadsetSettingKind::VolumeLimiter),
    SettingKind::Headset(HeadsetSettingKind::MicMuted),
    SettingKind::Headset(HeadsetSettingKind::MicSensitivity),
    SettingKind::Headset(HeadsetSettingKind::MicMonitoring),
    SettingKind::Headset(HeadsetSettingKind::AutoShutOff),
    SettingKind::Headset(HeadsetSettingKind::MuteLedBrightness),
    SettingKind::Headset(HeadsetSettingKind::BluetoothOnPowerUp),
    SettingKind::Headset(HeadsetSettingKind::BluetoothCallAttenuation),
];

fn headset_supported_settings() -> Vec<SettingKind> {
    let mut supported = HEADSET_BASE_SETTINGS.to_vec();
    for (equalizer, preset) in [
        (Equalizer::Game, HeadsetSettingKind::GamePreset),
        (Equalizer::Mic, HeadsetSettingKind::MicPreset),
    ] {
        for band in Band::all() {
            supported.push(SettingKind::Headset(HeadsetSettingKind::EqualizerBand(
                equalizer, band,
            )));
        }
        supported.push(SettingKind::Headset(preset));
    }
    supported
}

/// A connected SteelSeries Apex keyboard.
#[derive(Debug)]
pub struct SteelSeriesKeyboard<T: Transport> {
    transport: T,
    info: DeviceInfo,
    short_name: &'static str,
    capabilities: Capabilities,
    supported: Vec<SettingKind>,
    lighting_key_ranges: &'static [KeyIdRange],
    layout: Option<&'static KeyboardLayout>,
    lighting: Lighting,
    brightness: Brightness,
    controlled: bool,
    last_frame: Option<LightFrame>,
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
            short_name: model.short_name,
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
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            },
            supported,
            lighting_key_ranges: model.lighting_key_ranges,
            layout: model.layout,
            lighting: Lighting::Onboard,
            brightness: Brightness::FULL,
            controlled: false,
            last_frame: None,
        }
    }

    /// Asks for the firmware version and skips every report that is none.
    fn firmware_version(&mut self) -> Result<String> {
        self.transport.write(&encode_firmware_version_request())?;
        let deadline = Instant::now() + FIRMWARE_TIMEOUT;
        let mut buf = [0_u8; KEYBOARD_REPORT_LEN];
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Error::Timeout);
            }
            let len = self.transport.read(&mut buf, remaining)?;
            if let Some(version) = decode_firmware_version(buf.get(..len).unwrap_or_default()) {
                return Ok(version);
            }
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
                self.last_frame = None;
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
                self.last_frame = None;
                Ok(())
            }
            Setting::Brightness(brightness) => {
                if self.controlled {
                    if let Some(frame) = &self.last_frame {
                        let report =
                            encode_direct_frame(self.lighting_key_ranges, frame, brightness)?;
                        self.transport.write_feature(&report)?;
                    }
                } else if let Lighting::Static(color) = self.lighting {
                    let report =
                        encode_direct_lighting(self.lighting_key_ranges, color, brightness)?;
                    self.transport.write_feature(&report)?;
                }
                self.brightness = brightness;
                Ok(())
            }
            Setting::Dpi(_)
            | Setting::DpiXy { .. }
            | Setting::DpiLevels(_)
            | Setting::PollingRate(_)
            | Setting::LiftOff(_)
            | Setting::Surface(_)
            | Setting::Switches(_)
            | Setting::ScrollGuard(_)
            | Setting::Sleep(_)
            | Setting::Debounce(_)
            | Setting::StoredLight(_)
            | Setting::Headset(_) => Err(Error::UnsupportedSetting(kind)),
        }
    }

    fn short_name(&self) -> Option<&'static str> {
        Some(self.short_name)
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

    fn tells_firmware(&self) -> bool {
        true
    }

    fn firmware(&mut self) -> Result<Vec<FirmwareVersion>> {
        let version = self.firmware_version()?;
        Ok(vec![FirmwareVersion {
            part: FirmwarePart::Device,
            version,
        }])
    }

    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        let mut buf = [0_u8; KEYBOARD_REPORT_LEN];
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

    fn computer_control(&mut self) -> Option<&mut dyn ComputerControl> {
        let can_light = self
            .capabilities
            .lighting
            .is_some_and(|caps| caps.static_color);
        (self.layout.is_some() && can_light).then_some(self)
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }
}

impl<T: Transport> ComputerControl for SteelSeriesKeyboard<T> {
    fn control_capabilities(&self) -> ControlCapabilities {
        ControlCapabilities::default()
    }

    fn keep_alive_every(&self) -> Option<Duration> {
        None
    }

    fn start(&mut self) -> Result<()> {
        self.controlled = true;
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        if !self.controlled {
            return Ok(());
        }
        // Clear control before the write so a failed 0x3B does not leave
        // apply(Setting::Brightness) stuck in the controlled branch.
        self.controlled = false;
        self.last_frame = None;
        let report = encode_onboard_lighting();
        self.transport.write(&report)?;
        self.lighting = Lighting::Onboard;
        Ok(())
    }

    fn show(&mut self, frame: &LightFrame) -> Result<()> {
        if !self.controlled {
            return Err(Error::Protocol {
                message: "computer control is not active".to_owned(),
            });
        }
        let report = encode_direct_frame(self.lighting_key_ranges, frame, self.brightness)?;
        self.transport.write_feature(&report)?;
        self.last_frame = Some(frame.clone());
        Ok(())
    }
}

/// Link state of a [`SteelSeriesHeadset`] behind its USB transmitter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeadsetLink {
    /// Opened while switched off; waiting for the first `Connected` event.
    Waiting,
    /// Switched on and reachable over the wireless link.
    Connected,
    /// Switched off or out of range after having been connected.
    Disconnected,
}

/// A SteelSeries Arctis Nova 7 wireless headset behind its USB transmitter.
///
/// Reads and applies onboard settings over `MI_03` (`0x20`, `0x32`, `0xA0`,
/// `0xB0`, `0x33`, `0x37`, `0x39`, `0x3A`, `0xA3`, `0xA7`, `0xAE`, `0xB2`,
/// `0xB3`, `0x27`, `0x09`) and listens passively for connection, battery,
/// charging, and microphone mute notifications on `MI_05`.
#[derive(Debug)]
pub struct SteelSeriesHeadset<T: Transport> {
    transport: T,
    info: DeviceInfo,
    short_name: &'static str,
    connection: Connection,
    has_battery: bool,
    supported: Vec<SettingKind>,
    link: HeadsetLink,
    unsaved_changes: bool,
    battery: Option<Battery>,
    game_eq: Option<[HeadsetEqBand; HEADSET_EQ_BAND_COUNT]>,
    mic_eq: Option<[HeadsetEqBand; HEADSET_EQ_BAND_COUNT]>,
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
                headset.link = HeadsetLink::Connected;
                headset.battery = Some(battery);
                // Notifications read ahead of a connected 0xB0 reply are
                // superseded by the status reply itself.
                headset.pending_events.clear();
            }
            HeadsetStatus::Disconnected => {
                headset.link = HeadsetLink::Waiting;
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
            short_name: model.short_name,
            info: DeviceInfo {
                vendor_id: crate::VENDOR_ID,
                product_id: model.product_id,
                name: model.name.to_owned(),
                kind: model.kind,
            },
            connection: model.connection,
            has_battery: model.battery,
            supported: headset_supported_settings(),
            link: HeadsetLink::Waiting,
            unsaved_changes: false,
            battery: None,
            game_eq: None,
            mic_eq: None,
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

    /// Sends `0x32 <domain>` and decodes the current 10-band equalizer.
    fn query_eq(&mut self, equalizer: Equalizer) -> Result<[HeadsetEqBand; HEADSET_EQ_BAND_COUNT]> {
        let request = encode_headset_eq_read(equalizer);
        let (buf, len) =
            self.query_reply(&request, |report| is_headset_eq_reply(report, equalizer))?;
        decode_headset_eq(&buf[..len], equalizer)
    }

    /// Sends `0xA6 <domain>` and returns the raw preset name reply payload.
    fn query_eq_name_raw(&mut self, equalizer: Equalizer) -> Result<Vec<u8>> {
        let request = encode_headset_eq_name_read(equalizer);
        let (buf, len) = self.query_reply(&request, |report| {
            is_headset_eq_name_reply(report, equalizer)
        })?;
        Ok(buf[1..len].to_vec())
    }

    /// Sends `0x32 <domain>` and returns the raw equalizer bands reply payload.
    fn query_eq_raw(&mut self, equalizer: Equalizer) -> Result<Vec<u8>> {
        let request = encode_headset_eq_read(equalizer);
        let (buf, len) =
            self.query_reply(&request, |report| is_headset_eq_reply(report, equalizer))?;
        Ok(buf[1..len].to_vec())
    }

    fn eq_slot_mut(
        &mut self,
        equalizer: Equalizer,
    ) -> &mut Option<[HeadsetEqBand; HEADSET_EQ_BAND_COUNT]> {
        match equalizer {
            Equalizer::Game => &mut self.game_eq,
            Equalizer::Mic => &mut self.mic_eq,
        }
    }

    fn clear_eq_cache(&mut self) {
        self.game_eq = None;
        self.mic_eq = None;
    }

    fn read_eq_cached(
        &mut self,
        equalizer: Equalizer,
        force_query: bool,
    ) -> Result<[HeadsetEqBand; HEADSET_EQ_BAND_COUNT]> {
        if !force_query && let Some(cached) = *self.eq_slot_mut(equalizer) {
            return Ok(cached);
        }
        let fresh = self.query_eq(equalizer)?;
        *self.eq_slot_mut(equalizer) = Some(fresh);
        Ok(fresh)
    }

    fn write_eq(
        &mut self,
        equalizer: Equalizer,
        custom: bool,
        name: &str,
        bands: &[HeadsetEqBand; HEADSET_EQ_BAND_COUNT],
    ) -> Result<()> {
        if self.link != HeadsetLink::Connected {
            return Err(Error::Disconnected);
        }
        self.transport
            .write(&encode_headset_eq_name_write(equalizer, custom, name))?;
        self.transport
            .write(&encode_headset_eq_write(equalizer, bands))?;
        self.transport.write(&encode_headset_eq_commit())?;
        self.unsaved_changes = true;
        *self.eq_slot_mut(equalizer) = None;
        Ok(())
    }

    /// Updates internal state from a decoded `MI_05` notification and returns
    /// the corresponding [`DeviceEvent`], if the state changed.
    fn event_of(&mut self, notification: HeadsetNotification) -> Option<DeviceEvent> {
        match notification {
            HeadsetNotification::Connected => {
                if self.link == HeadsetLink::Connected {
                    None
                } else {
                    self.link = HeadsetLink::Connected;
                    Some(DeviceEvent::Connected)
                }
            }
            HeadsetNotification::Disconnected => {
                if self.link == HeadsetLink::Connected {
                    self.link = HeadsetLink::Disconnected;
                    self.unsaved_changes = false;
                    self.clear_eq_cache();
                    Some(DeviceEvent::Disconnected)
                } else {
                    None
                }
            }
            HeadsetNotification::BatteryPercent(percent) => {
                if self.link != HeadsetLink::Connected {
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
                if self.link != HeadsetLink::Connected {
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
                if self.link != HeadsetLink::Connected {
                    return None;
                }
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
        &self.supported
    }

    fn keeps_settings(&self) -> bool {
        true
    }

    fn has_unsaved_changes(&self) -> bool {
        self.unsaved_changes
    }

    fn save_changes(&mut self) -> Result<()> {
        if !self.unsaved_changes {
            return Ok(());
        }
        if self.link != HeadsetLink::Connected {
            self.unsaved_changes = false;
            return Err(Error::Disconnected);
        }
        self.transport.write(&encode_headset_save())?;
        self.unsaved_changes = false;
        Ok(())
    }

    fn custom_curve(&mut self, equalizer: Equalizer) -> Result<Option<String>> {
        if self.link != HeadsetLink::Connected {
            return Err(Error::Disconnected);
        }
        // Asked anew: another program may have changed it.
        let bands = self.read_eq_cached(equalizer, true)?;
        let is_custom = match equalizer {
            Equalizer::Game => match_headset_game_preset(&bands) == GamePreset::Custom,
            Equalizer::Mic => match_headset_mic_preset(&bands) == MicPreset::Custom,
        };
        Ok(is_custom.then(|| eq_curve_text(&bands)))
    }

    fn set_custom_curve(&mut self, equalizer: Equalizer, curve: &str) -> Result<()> {
        let bands = parse_eq_curve(curve).ok_or_else(|| Error::InvalidValue {
            setting: equalizer.preset_kind(),
            reason: "the saved curve is damaged".to_owned(),
        })?;
        self.write_eq(equalizer, true, "Custom", &bands)
    }

    fn has_backup(&self) -> bool {
        true
    }

    fn backup(&mut self) -> Result<Option<String>> {
        if self.link != HeadsetLink::Connected {
            return Err(Error::Disconnected);
        }
        let game_name = self.query_eq_name_raw(Equalizer::Game)?;
        let game_bands = self.query_eq_raw(Equalizer::Game)?;
        let mic_name = self.query_eq_name_raw(Equalizer::Mic)?;
        let mic_bands = self.query_eq_raw(Equalizer::Mic)?;
        Ok(Some(backup_text(
            &self.info,
            &[
                ("game_eq_name", game_name),
                ("game_eq_bands", game_bands),
                ("mic_eq_name", mic_name),
                ("mic_eq_bands", mic_bands),
            ],
        )))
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
            Setting::Headset(HeadsetSetting::EqualizerBand {
                equalizer,
                band,
                gain,
                ..
            }) => {
                if self.link != HeadsetLink::Connected {
                    return Err(Error::Disconnected);
                }
                let mut bands = self.query_eq(equalizer)?;
                let target = &mut bands[usize::from(band.index())];
                target.gain = gain;
                if target.filter_type == 0x00 && gain.get() != 0 {
                    target.filter_type = 0x01;
                }
                return self.write_eq(equalizer, true, "Custom", &bands);
            }
            Setting::Headset(HeadsetSetting::GamePreset(preset)) => {
                let Some((name, bands)) = headset_game_preset_spec(preset) else {
                    return Err(Error::InvalidValue {
                        setting: setting.kind(),
                        reason: "the headset chooses Custom when a band is changed".to_owned(),
                    });
                };
                return self.write_eq(Equalizer::Game, false, name, &bands);
            }
            Setting::Headset(HeadsetSetting::MicPreset(preset)) => {
                let Some((name, bands)) = headset_mic_preset_spec(preset) else {
                    return Err(Error::InvalidValue {
                        setting: setting.kind(),
                        reason: "the headset chooses Custom when a band is changed".to_owned(),
                    });
                };
                return self.write_eq(Equalizer::Mic, false, name, &bands);
            }
            Setting::Headset(HeadsetSetting::MicMuted(_)) => {
                return Err(Error::InvalidValue {
                    setting: setting.kind(),
                    reason: "the headset changes microphone mute itself".to_owned(),
                });
            }
            _ => return Err(Error::UnsupportedSetting(setting.kind())),
        };
        if self.link != HeadsetLink::Connected {
            return Err(Error::Disconnected);
        }
        self.transport.write(&report)?;
        self.unsaved_changes = true;
        Ok(())
    }

    fn short_name(&self) -> Option<&'static str> {
        Some(self.short_name)
    }

    fn connection(&self) -> Connection {
        self.connection
    }

    fn is_waiting(&self) -> bool {
        self.link == HeadsetLink::Waiting
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            dpi: None,
            polling_rates: Vec::new(),
            battery: self.has_battery,
            oled: None,
            lighting: None,
            key_pairs: None,
            stored_keys: None,
            debounce_levels: None,
            level_steps: vec![
                (HeadsetSettingKind::MicSensitivity, 7),
                (HeadsetSettingKind::MicMonitoring, 3),
            ],
            equalizers: vec![
                EqualizerSpec {
                    equalizer: Equalizer::Game,
                    frequencies: HEADSET_EQ_FREQUENCIES,
                    max_gain: HEADSET_MAX_EQ_GAIN,
                    presets: EqualizerPresets::Game(vec![
                        GamePreset::Flat,
                        GamePreset::Bass,
                        GamePreset::Smiley,
                        GamePreset::Focus,
                    ]),
                },
                EqualizerSpec {
                    equalizer: Equalizer::Mic,
                    frequencies: HEADSET_EQ_FREQUENCIES,
                    max_gain: HEADSET_MAX_EQ_GAIN,
                    presets: EqualizerPresets::Mic(vec![
                        MicPreset::Flat,
                        MicPreset::Full,
                        MicPreset::Clarity,
                        MicPreset::Balanced,
                    ]),
                },
            ],
        })
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        if !self.supported.contains(&kind) {
            return Err(Error::UnsupportedSetting(kind));
        }
        if self.link != HeadsetLink::Connected {
            return Ok(None);
        }
        match kind {
            SettingKind::Headset(HeadsetSettingKind::EqualizerBand(equalizer, band)) => {
                let bands = self.read_eq_cached(equalizer, band.index() == 0)?;
                let record = bands[usize::from(band.index())];
                Ok(Some(Setting::Headset(HeadsetSetting::EqualizerBand {
                    equalizer,
                    band,
                    gain: record.gain,
                    frequency_hz: Some(record.frequency_hz),
                })))
            }
            SettingKind::Headset(HeadsetSettingKind::GamePreset) => {
                let bands = self.read_eq_cached(Equalizer::Game, false)?;
                Ok(Some(Setting::Headset(HeadsetSetting::GamePreset(
                    match_headset_game_preset(&bands),
                ))))
            }
            SettingKind::Headset(HeadsetSettingKind::MicPreset) => {
                let bands = self.read_eq_cached(Equalizer::Mic, false)?;
                Ok(Some(Setting::Headset(HeadsetSetting::MicPreset(
                    match_headset_mic_preset(&bands),
                ))))
            }
            SettingKind::Headset(HeadsetSettingKind::VolumeLimiter) => {
                let audio = self.query_audio()?;
                Ok(Some(Setting::Headset(HeadsetSetting::VolumeLimiter(
                    audio.volume_limiter,
                ))))
            }
            SettingKind::Headset(HeadsetSettingKind::MicMuted) => {
                let muted = self.query_mic_muted()?;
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
        if self.link == HeadsetLink::Waiting {
            return Ok(None);
        }
        match self.query_status()? {
            HeadsetStatus::Connected(battery) => {
                self.link = HeadsetLink::Connected;
                self.battery = Some(battery);
                Ok(Some(battery))
            }
            HeadsetStatus::Disconnected => {
                if self.link == HeadsetLink::Connected {
                    self.link = HeadsetLink::Disconnected;
                    self.unsaved_changes = false;
                    self.clear_eq_cache();
                    self.pending_events.push_back(DeviceEvent::Disconnected);
                }
                Ok(None)
            }
        }
    }

    fn take_control(&mut self) -> Result<()> {
        match self.query_status()? {
            HeadsetStatus::Connected(battery) => {
                self.link = HeadsetLink::Connected;
                self.battery = Some(battery);
                self.pending_events.push_back(DeviceEvent::Battery(battery));
                Ok(())
            }
            HeadsetStatus::Disconnected => {
                if self.link == HeadsetLink::Connected {
                    self.link = HeadsetLink::Disconnected;
                    self.unsaved_changes = false;
                    self.clear_eq_cache();
                    self.pending_events.push_back(DeviceEvent::Disconnected);
                }
                Ok(())
            }
        }
    }

    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        if let Some(event) = self.pending_events.pop_front() {
            if event == DeviceEvent::Connected {
                self.link = HeadsetLink::Connected;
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
