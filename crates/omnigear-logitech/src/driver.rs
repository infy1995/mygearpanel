//! [`LogitechMouse`]: the [`Device`] driver for HID++ 2.0 mice.
//!
//! It works from the features the mouse reports, not from a per-model
//! table: feature indexes and every limit are read from the mouse on each
//! connect. Byte layouts live in `protocol.rs`; the facts behind them, in
//! `docs/protocols/logitech.md`.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use omnigear_core::{
    Battery, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, Dpi, DpiRange, Error,
    LiftOff, PollingRate, Result, Setting, SettingKind, Transport, WaitHandle,
};

use crate::models::{MODELS, Model, VENDOR_ID};
use crate::protocol::{
    ADJUSTABLE_DPI_EXT, DEVICE_NAME, Notification, ONBOARD_PROFILES, OnboardMode, REPORT_RATE_EXT,
    Request, Response, UNIFIED_BATTERY, WIRELESS_DEVICE_STATUS, decode_battery, decode_dpi,
    decode_dpi_ranges, decode_get_feature, decode_lift_off, decode_name, decode_name_length,
    decode_notification, decode_onboard_mode, decode_rate, decode_rate_list, decode_response,
    decode_sensor_capabilities, dpi_list_page_data, encode_get_dpi, encode_get_dpi_list,
    encode_get_feature, encode_get_rate, encode_get_sensor_capabilities, encode_request,
    encode_set_dpi, encode_set_lift_off, encode_set_onboard_mode, encode_set_rate, is_reply_to,
    name_part,
};

/// Software ID of OmniGear's requests; replies echo it (1..=15, see logitech.md).
const SOFTWARE_ID: u8 = 0x0A;
/// How long one request waits for its reply.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(1);
/// Largest report the driver reads (a long report has 20 bytes).
const READ_BUFFER_LEN: usize = 64;
/// Notifications kept while a request waits; the oldest is dropped beyond this.
const MAX_QUEUED_NOTIFICATIONS: usize = 16;
/// The sensor every 0x2202 request addresses; these mice have one.
const SENSOR: u8 = 0;
/// Axis argument of getDpiList for X (the Y list was equal in the capture).
const AXIS_X: u8 = 0;
/// Pages of the DPI list read before giving up on its end marker.
const MAX_DPI_LIST_PAGES: u8 = 8;

/// Feature index of the root feature, the same on every device.
pub(crate) const FEATURE_ROOT_INDEX: u8 = 0;
/// Root (0x0000) getFeature.
const ROOT_GET_FEATURE: u8 = 0;
/// 0x2202 getSensorCapabilities.
const DPI_GET_SENSOR_CAPABILITIES: u8 = 1;
/// 0x2202 getDpiList.
const DPI_GET_LIST: u8 = 2;
/// 0x2202 getDpi.
const DPI_GET: u8 = 5;
/// 0x2202 setDpi.
const DPI_SET: u8 = 6;
/// 0x8061 getRateList.
const RATE_GET_LIST: u8 = 1;
/// 0x8061 getRate.
const RATE_GET: u8 = 2;
/// 0x8061 setRate.
const RATE_SET: u8 = 3;
/// 0x1004 getStatus.
const BATTERY_GET_STATUS: u8 = 1;
/// Event number of the 0x1004 status event.
const BATTERY_EVENT: u8 = 0;
/// 0x0005 getCount: the length of the name.
const NAME_GET_COUNT: u8 = 0;
/// 0x0005 getDeviceName: up to 16 name bytes from an offset.
const NAME_GET: u8 = 1;
/// 0x8100 setOnboardMode, the only write OmniGear sends to this feature.
const ONBOARD_SET_MODE: u8 = 1;
/// 0x8100 getOnboardMode.
const ONBOARD_GET_MODE: u8 = 2;
/// Event number of the 0x1D4B status event.
const WIRELESS_STATUS_EVENT: u8 = 0;
/// The 0x1D4B parameter that is 1 when the device asks to be configured
/// again (logitech.md, "Events after a (re)connect").
const CONFIGURE_AGAIN: usize = 1;
/// Reconnect signals closer together than this are one reconnect: a wake
/// sends a link-up and two 0x1D4B events within about a second
/// (logitech.md, "Sleep and wake").
const RECONNECT_WINDOW: Duration = Duration::from_secs(2);

/// A HID++ 2.0 mouse, behind a receiver or on a cable.
///
/// Created by [`LogitechMouse::connect`], which reads everything the driver
/// needs from the mouse. Every request waits up to one second for its reply
/// and skips reports that are not that reply; events seen meanwhile are kept
/// for [`Device::poll_event`].
#[derive(Debug)]
pub struct LogitechMouse<T: Transport> {
    transport: T,
    device_index: u8,
    connection: Connection,
    info: DeviceInfo,
    features: Features,
    capabilities: Capabilities,
    supported: Vec<SettingKind>,
    notifications: VecDeque<Notification>,
    /// Raw bytes of the notifications seen, for [`Device::take_notes`].
    notes: VecDeque<String>,
    link_up: bool,
    /// When the last [`DeviceEvent::Connected`] was reported.
    last_connected: Option<Instant>,
}

impl<T: Transport> LogitechMouse<T> {
    /// Connects to the mouse and reads what it can do.
    ///
    /// `device_index` is the receiver slot (1 and up) or `0xFF` on a cable.
    /// Looks up the feature indexes, switches the mouse to host mode if it
    /// uses its onboard profiles, reads the DPI range, the report rates of
    /// this connection and whether lift-off can be set. `model` gives the
    /// IDs and the name; a mouse that is not a [`MODELS`] row is named by
    /// itself (0x0005) when it can be read.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Disconnected`] if the mouse is asleep or out of
    /// range, [`Error::Timeout`] if it does not answer, and
    /// [`Error::Protocol`] if it lacks a required feature or answers in a
    /// way the protocol does not allow.
    pub fn connect(
        transport: T,
        device_index: u8,
        model: &Model,
        connection: Connection,
    ) -> Result<Self> {
        let mut mouse = Self {
            transport,
            device_index,
            connection,
            info: DeviceInfo {
                vendor_id: VENDOR_ID,
                product_id: model.product_id(),
                name: model.name.to_owned(),
                kind: model.kind,
            },
            features: Features::default(),
            capabilities: Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                lift_off: false,
                dpi_xy: false,
                battery: false,
            },
            supported: Vec::new(),
            notifications: VecDeque::new(),
            notes: VecDeque::new(),
            // A successful connect proves the link is up.
            link_up: true,
            last_connected: None,
        };
        mouse.features = mouse.look_up_features()?;
        mouse.ensure_host_mode()?;
        mouse.read_capabilities()?;
        if !MODELS.contains(model) {
            // A name that cannot be read keeps the generic one: the mouse
            // works without it.
            if let Ok(Some(name)) = mouse.read_name() {
                mouse.info.name = name;
            }
        }
        Ok(mouse)
    }

    /// Looks up the feature indexes; the DPI and rate features are required.
    fn look_up_features(&mut self) -> Result<Features> {
        Ok(Features {
            dpi: self.require_feature(ADJUSTABLE_DPI_EXT, "extended adjustable DPI")?,
            rate: self.require_feature(REPORT_RATE_EXT, "extended adjustable report rate")?,
            battery: self.feature_index(UNIFIED_BATTERY)?,
            onboard: self.feature_index(ONBOARD_PROFILES)?,
            wireless_status: self.feature_index(WIRELESS_DEVICE_STATUS)?,
        })
    }

    fn require_feature(&mut self, feature_id: u16, name: &str) -> Result<u8> {
        self.feature_index(feature_id)?
            .ok_or_else(|| Error::Protocol {
                message: format!("the mouse has no feature 0x{feature_id:04x} ({name})"),
            })
    }

    fn feature_index(&mut self, feature_id: u16) -> Result<Option<u8>> {
        let reply = self.request(
            FEATURE_ROOT_INDEX,
            ROOT_GET_FEATURE,
            &encode_get_feature(feature_id),
        )?;
        Ok(decode_get_feature(&reply.params))
    }

    /// Switches to host mode if the mouse uses its onboard profiles.
    ///
    /// Host mode is a single flag; the profile memory is never touched
    /// (logitech.md, "Decisions").
    fn ensure_host_mode(&mut self) -> Result<()> {
        let Some(onboard) = self.features.onboard else {
            return Ok(());
        };
        let reply = self.request(onboard, ONBOARD_GET_MODE, &[])?;
        if decode_onboard_mode(&reply.params)? == OnboardMode::Onboard {
            self.request(
                onboard,
                ONBOARD_SET_MODE,
                &encode_set_onboard_mode(OnboardMode::Host),
            )?;
        }
        Ok(())
    }

    fn read_capabilities(&mut self) -> Result<()> {
        let dpi = self.features.dpi;
        let reply = self.request(
            dpi,
            DPI_GET_SENSOR_CAPABILITIES,
            &encode_get_sensor_capabilities(SENSOR),
        )?;
        let sensor = decode_sensor_capabilities(&reply.params)?;
        let range = self.read_dpi_range()?;
        let reply = self.request(self.features.rate, RATE_GET_LIST, &[])?;
        let polling_rates = decode_rate_list(&reply.params)?;

        self.capabilities = Capabilities {
            dpi: Some(range),
            polling_rates,
            lift_off: sensor.lift_off,
            dpi_xy: sensor.dpi_xy,
            battery: self.features.battery.is_some(),
        };
        self.supported = [
            (SettingKind::Dpi, true),
            (SettingKind::DpiXy, sensor.dpi_xy),
            (SettingKind::PollingRate, true),
            (SettingKind::LiftOff, sensor.lift_off),
        ]
        .into_iter()
        .filter_map(|(kind, supported)| supported.then_some(kind))
        .collect();
        Ok(())
    }

    /// Reads the name the mouse gives itself, or `None` if it has no
    /// 0x0005 feature or an empty name.
    fn read_name(&mut self) -> Result<Option<String>> {
        let Some(index) = self.feature_index(DEVICE_NAME)? else {
            return Ok(None);
        };
        let reply = self.request(index, NAME_GET_COUNT, &[])?;
        let length = decode_name_length(&reply.params)?;
        let mut name = Vec::with_capacity(length);
        while name.len() < length {
            let offset = u8::try_from(name.len()).map_err(|_| Error::Protocol {
                message: format!("device name of {length} bytes is too long"),
            })?;
            let reply = self.request(index, NAME_GET, &[offset])?;
            name.extend_from_slice(name_part(&reply.params, length - name.len()));
        }
        let name = decode_name(&name);
        Ok((!name.is_empty()).then_some(name))
    }

    /// Reads DPI list pages until they decode, at most [`MAX_DPI_LIST_PAGES`].
    fn read_dpi_range(&mut self) -> Result<DpiRange> {
        let mut list = Vec::new();
        let mut last_error = None;
        for page in 0..MAX_DPI_LIST_PAGES {
            let reply = self.request(
                self.features.dpi,
                DPI_GET_LIST,
                &encode_get_dpi_list(SENSOR, AXIS_X, page),
            )?;
            list.extend_from_slice(dpi_list_page_data(&reply.params)?);
            match decode_dpi_ranges(&list) {
                Ok(range) => return Ok(range),
                Err(error) => last_error = Some(error),
            }
        }
        Err(Error::Protocol {
            message: format!(
                "DPI list does not end within {MAX_DPI_LIST_PAGES} pages: {}",
                last_error.map_or_else(String::new, |error| error.to_string())
            ),
        })
    }

    /// Reads the current X and Y DPI and the lift-off distance.
    fn read_dpi(&mut self) -> Result<Response> {
        self.request(self.features.dpi, DPI_GET, &encode_get_dpi(SENSOR))
    }

    /// Checks DPI values against the list the mouse reported, before
    /// anything is sent.
    fn check_dpi(&self, setting: SettingKind, values: &[Dpi]) -> Result<()> {
        let Some(range) = &self.capabilities.dpi else {
            return Err(Error::UnsupportedSetting(setting));
        };
        values.iter().try_for_each(|&dpi| range.check(setting, dpi))
    }

    /// Sets X and Y DPI, keeping the lift-off distance the mouse has now.
    fn set_dpi(&mut self, x: Dpi, y: Dpi) -> Result<()> {
        let current = self.read_dpi()?;
        let lift_off = decode_lift_off(&current.params)?;
        self.request(
            self.features.dpi,
            DPI_SET,
            &encode_set_dpi(SENSOR, x, y, lift_off)?,
        )?;
        Ok(())
    }

    /// Sets the lift-off distance, keeping the DPI the mouse has now.
    fn set_lift_off(&mut self, lift_off: LiftOff) -> Result<()> {
        let current = self.read_dpi()?;
        let (x, y) = decode_dpi(&current.params)?;
        self.request(
            self.features.dpi,
            DPI_SET,
            &encode_set_lift_off(SENSOR, x, y, lift_off)?,
        )?;
        Ok(())
    }

    fn set_rate(&mut self, rate: PollingRate) -> Result<()> {
        if !self.capabilities.polling_rates.contains(&rate) {
            return Err(Error::InvalidValue {
                setting: SettingKind::PollingRate,
                reason: format!("{rate} is not offered on this connection"),
            });
        }
        self.request(self.features.rate, RATE_SET, &encode_set_rate(rate))?;
        Ok(())
    }

    /// Sends one request and waits for its reply.
    ///
    /// Other programs' replies and anything else that is not the answer are
    /// skipped; notifications among them are kept for `poll_event`.
    fn request(&mut self, feature_index: u8, function: u8, params: &[u8]) -> Result<Response> {
        let request = Request {
            device_index: self.device_index,
            feature_index,
            function,
            params: params.to_vec(),
        };
        let device_index = self.device_index;
        let notifications = &mut self.notifications;
        let notes = &mut self.notes;
        let answer = exchange(&mut self.transport, &request, |report| {
            if let Some(notification) = decode_notification(report, device_index) {
                queue(notifications, notification);
                note(notes, report);
            }
        })?;
        decode_response(&answer)
    }

    /// Turns a notification into an event, or `None` if it means nothing here.
    ///
    /// The link starts up (connect succeeded); a change of the link state is
    /// [`DeviceEvent::Connected`] or [`DeviceEvent::Disconnected`], a repeat
    /// of the same state is nothing. A battery event that does not decode is
    /// skipped like an unknown one. The 0x1D4B "configure me again" event
    /// is a reconnect too (the mouse sends it on wake, in onboard mode);
    /// reconnect signals within [`RECONNECT_WINDOW`] count once, unless the
    /// link went down between them.
    fn event_of(&mut self, notification: Notification) -> Option<DeviceEvent> {
        match notification {
            Notification::Link { up } => {
                let was_up = std::mem::replace(&mut self.link_up, up);
                match (was_up, up) {
                    (false, true) => self.reconnected(),
                    (true, false) => {
                        // A new reconnect starts here: signals of the
                        // previous one must not swallow it.
                        self.last_connected = None;
                        Some(DeviceEvent::Disconnected)
                    }
                    _ => None,
                }
            }
            Notification::Event {
                feature_index,
                function: WIRELESS_STATUS_EVENT,
                params,
            } if Some(feature_index) == self.features.wireless_status => {
                if params[CONFIGURE_AGAIN] != 1 {
                    return None;
                }
                self.link_up = true;
                self.reconnected()
            }
            Notification::Event {
                feature_index,
                function: BATTERY_EVENT,
                params,
            } if Some(feature_index) == self.features.battery => {
                decode_battery(&params).ok().map(DeviceEvent::Battery)
            }
            Notification::Event { .. } => None,
        }
    }

    /// Returns [`DeviceEvent::Connected`] unless one was reported within
    /// [`RECONNECT_WINDOW`].
    fn reconnected(&mut self) -> Option<DeviceEvent> {
        let now = Instant::now();
        if self
            .last_connected
            .is_some_and(|last| now.duration_since(last) < RECONNECT_WINDOW)
        {
            return None;
        }
        self.last_connected = Some(now);
        Some(DeviceEvent::Connected)
    }
}

impl<T: Transport> Device for LogitechMouse<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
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
            Setting::Dpi(dpi) => {
                self.check_dpi(kind, &[dpi])?;
                self.set_dpi(dpi, dpi)
            }
            Setting::DpiXy { x, y } => {
                self.check_dpi(kind, &[x, y])?;
                self.set_dpi(x, y)
            }
            Setting::PollingRate(rate) => self.set_rate(rate),
            Setting::LiftOff(lift_off) => self.set_lift_off(lift_off),
        }
    }

    fn connection(&self) -> Connection {
        self.connection
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(self.capabilities.clone())
    }

    /// Reads one setting. For [`SettingKind::Dpi`] it returns the X DPI.
    fn read(&mut self, kind: SettingKind) -> Result<Setting> {
        if !self.supported.contains(&kind) {
            return Err(Error::UnsupportedSetting(kind));
        }
        match kind {
            SettingKind::Dpi => {
                let (x, _) = decode_dpi(&self.read_dpi()?.params)?;
                Ok(Setting::Dpi(x))
            }
            SettingKind::DpiXy => {
                let (x, y) = decode_dpi(&self.read_dpi()?.params)?;
                Ok(Setting::DpiXy { x, y })
            }
            SettingKind::PollingRate => {
                let reply = self.request(
                    self.features.rate,
                    RATE_GET,
                    &encode_get_rate(self.connection),
                )?;
                Ok(Setting::PollingRate(decode_rate(&reply.params)?))
            }
            SettingKind::LiftOff => {
                Ok(Setting::LiftOff(decode_lift_off(&self.read_dpi()?.params)?))
            }
        }
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        let Some(battery) = self.features.battery else {
            return Ok(None);
        };
        let reply = self.request(battery, BATTERY_GET_STATUS, &[])?;
        decode_battery(&reply.params).map(Some)
    }

    fn take_control(&mut self) -> Result<()> {
        self.ensure_host_mode()
    }

    fn take_notes(&mut self) -> Vec<String> {
        self.notes.drain(..).collect()
    }

    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        let deadline = Instant::now() + timeout;
        let mut buf = [0; READ_BUFFER_LEN];
        loop {
            while let Some(notification) = self.notifications.pop_front() {
                if let Some(event) = self.event_of(notification) {
                    return Ok(Some(event));
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            // After the timeout (at once for a zero timeout) the reports that
            // already arrived are still read, all of them: one left in the
            // transport may have no OS event to announce it, and a caller
            // sleeping on `wait_handles` would not see it. Each such read
            // takes one report, and the first `Timeout` ends the loop.
            let len = match self.transport.read(&mut buf, remaining) {
                Ok(len) => len,
                Err(Error::Timeout) => return Ok(None),
                Err(error) => return Err(error),
            };
            let report = buf.get(..len).unwrap_or_default();
            if let Some(notification) = decode_notification(report, self.device_index) {
                queue(&mut self.notifications, notification);
                note(&mut self.notes, report);
            }
        }
    }
}

/// The device's runtime indexes of the features the driver uses.
#[derive(Debug, Default, Clone, Copy)]
struct Features {
    dpi: u8,
    rate: u8,
    battery: Option<u8>,
    onboard: Option<u8>,
    wireless_status: Option<u8>,
}

/// Sends one request and waits for its answer, at most [`REQUEST_TIMEOUT`].
///
/// Returns the answer report (a reply or an error reply, still to be
/// decoded). Every other report read meanwhile is handed to `skipped`.
pub(crate) fn exchange<T: Transport>(
    transport: &mut T,
    request: &Request,
    skipped: impl FnMut(&[u8]),
) -> Result<Vec<u8>> {
    let report = encode_request(request, SOFTWARE_ID)?;
    exchange_report(
        transport,
        &report,
        |answer| is_reply_to(&report, answer),
        skipped,
    )
}

/// Writes a whole report and waits for the report `is_answer` accepts, at
/// most [`REQUEST_TIMEOUT`]; like [`exchange`], also for reports that are
/// not HID++ 2.0 requests (the receiver's HID++ 1.0 registers).
pub(crate) fn exchange_report<T: Transport>(
    transport: &mut T,
    report: &[u8],
    is_answer: impl Fn(&[u8]) -> bool,
    mut skipped: impl FnMut(&[u8]),
) -> Result<Vec<u8>> {
    transport.write(report)?;

    let deadline = Instant::now() + REQUEST_TIMEOUT;
    let mut buf = [0; READ_BUFFER_LEN];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(Error::Timeout);
        }
        let len = transport.read(&mut buf, remaining)?;
        let answer = buf.get(..len).unwrap_or_default();
        if is_answer(answer) {
            return Ok(answer.to_vec());
        }
        skipped(answer);
    }
}

/// Keeps a notification for `poll_event`, dropping the oldest when full.
fn queue(notifications: &mut VecDeque<Notification>, notification: Notification) {
    if notifications.len() == MAX_QUEUED_NOTIFICATIONS {
        notifications.pop_front();
    }
    notifications.push_back(notification);
}

/// Keeps the raw bytes of a notification as hex for a log, dropping the
/// oldest when full. These reports carry no serial number or other unit ID.
fn note(notes: &mut VecDeque<String>, report: &[u8]) {
    if notes.len() == MAX_QUEUED_NOTIFICATIONS {
        notes.pop_front();
    }
    let hex: Vec<String> = report.iter().map(|byte| format!("{byte:02x}")).collect();
    notes.push_back(hex.join(" "));
}
