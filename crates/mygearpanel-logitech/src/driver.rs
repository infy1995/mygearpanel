//! [`LogitechMouse`]: the [`Device`] driver for HID++ 2.0 mice.
//!
//! It works from the features the mouse reports, not from a per-model
//! table: feature indexes and every limit are read from the mouse on each
//! connect. Byte layouts live in `protocol.rs`; the facts behind them, in
//! `docs/protocols/logitech.md`.

use std::cell::Cell;
use std::collections::VecDeque;
use std::thread;
use std::time::{Duration, Instant};

use mygearpanel_core::{
    Battery, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, DeviceParts, Dpi,
    DpiLevels, DpiRange, Error, FirmwarePart, FirmwareVersion, LiftOff, OwnSettings, PollingRate,
    Result, ScrollGuard, Setting, SettingKind, Transport, WaitHandle,
};

use crate::models::{LIGHTSPEED_RECEIVER, MODELS, Model, VENDOR_ID};
use crate::protocol::{
    ADJUSTABLE_DPI_EXT, BUNNY_HOPPING, DEVICE_INFORMATION, DEVICE_NAME, INVALID_SUB_ID,
    MODE_STATUS, ModeStatus, Notification, ONBOARD_PROFILES, OnboardMode, PROFILE_FORMAT,
    REPORT_RATE_EXT, ReceiverFirmware, Request, Response, SECTOR_LEN, StoredProfile,
    UNIFIED_BATTERY, WIRELESS_DEVICE_STATUS, decode_active_profile, decode_battery, decode_dpi,
    decode_dpi_event, decode_dpi_ranges, decode_dpi_slot, decode_firmware, decode_get_feature,
    decode_lift_off, decode_mode_config, decode_mode_status, decode_name, decode_name_length,
    decode_notification, decode_onboard_mode, decode_profile, decode_profile_memory, decode_rate,
    decode_rate_list, decode_receiver_firmware, decode_response, decode_sensor_capabilities,
    dpi_list_page_data, encode_get_dpi, encode_get_dpi_list, encode_get_feature,
    encode_get_firmware, encode_get_rate, encode_get_sensor_capabilities, encode_read_sector,
    encode_receiver_firmware, encode_request, encode_scroll_guard, encode_set_dpi,
    encode_set_lift_off, encode_set_mode_status, encode_set_onboard_mode, encode_set_rate,
    firmware_text, is_busy, is_invalid_argument, is_register_reply_to, is_reply_to,
    is_sector_whole, name_part, raw_lift_off,
};

/// Software IDs of MyGearPanel's requests, used in turn; replies echo them, so
/// a late reply to a request that timed out never answers the next one.
/// The IDs left out belong to other programs (logitech.md, "Software ID").
const SOFTWARE_IDS: [u8; 9] = [0x0A, 0x0B, 1, 2, 3, 4, 5, 6, 7];
/// Start of the message for a mouse without a required feature.
const MISSING_FEATURE: &str = "the device has no feature";
/// How long one request waits for its reply.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(1);
/// How long each request waits that may be the first after a rest: the answer to it took
/// up to 1.8 s (logitech.md, "Slow first reply"). A mouse that is asleep fails at once.
const RESTED_TIMEOUT: Duration = Duration::from_millis(2500);
/// How long a mouse that is busy is left alone before it is asked once more.
const BUSY_PAUSE: Duration = Duration::from_millis(50);
/// Times a register of the receiver is asked for before an error counts as its answer
/// (logitech.md, "Decisions").
pub(crate) const REGISTER_ATTEMPTS: usize = 2;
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
/// 0x0003 function 1: name and version of one entity.
const FIRMWARE_GET: u8 = 1;
/// Entities asked for the main program; the recorded mouse has it as the second of two.
const MAX_FIRMWARE_ENTITIES: u8 = 4;
/// 0x0005 getCount: the length of the name.
const NAME_GET_COUNT: u8 = 0;
/// 0x0005 getDeviceName: up to 16 name bytes from an offset.
const NAME_GET: u8 = 1;
/// 0x8100 function 0: what the memory for profiles is like.
const ONBOARD_GET_MEMORY: u8 = 0;
/// 0x8100 setOnboardMode, the only request to this feature that changes something.
const ONBOARD_SET_MODE: u8 = 1;
/// 0x8100 getOnboardMode.
const ONBOARD_GET_MODE: u8 = 2;
/// 0x8100 function 4: the sector of the active profile.
const ONBOARD_GET_PROFILE: u8 = 4;
/// 0x8100 function 5: 16 bytes of a sector.
const ONBOARD_READ_SECTOR: u8 = 5;
/// 0x8100 function 11: the DPI slot in use.
const ONBOARD_GET_DPI_SLOT: u8 = 11;
/// Offset of the last read of a sector, which ends with it; the one before overlaps it.
const LAST_SECTOR_OFFSET: u16 = 239;
/// Times a sector is read before a wrong checksum counts.
const SECTOR_ATTEMPTS: usize = 2;
/// 0x8090 getModeStatus.
const MODE_GET: u8 = 0;
/// 0x8090 setModeStatus.
const MODE_SET: u8 = 1;
/// 0x8090 function 2: which modes the mouse has.
const MODE_GET_CONFIG: u8 = 2;
/// 0x80E0 function 2, which sets the filter; no request reads it.
const SCROLL_GUARD_SET: u8 = 2;
/// Event number of the 0x2202 event about a new DPI.
const DPI_EVENT: u8 = 0;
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
/// needs from the mouse. Every request waits up to one second for its reply,
/// 2.5 seconds within a change, for the version of its firmware and for its own
/// settings, and skips reports that are not that reply; events seen meanwhile are kept for
/// [`Device::poll_event`].
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a fact of its own"
)]
pub struct LogitechMouse<T: Transport> {
    transport: T,
    device_index: u8,
    /// How long a request waits for its reply now.
    timeout: Duration,
    /// After how long a request that the mouse was too busy for is sent once more, if at all.
    busy_pause: Option<Duration>,
    connection: Connection,
    /// Whether the mouse is behind a receiver whose firmware version is known to be right.
    has_known_receiver: bool,
    info: DeviceInfo,
    short_name: Option<&'static str>,
    parts: DeviceParts,
    /// Whether the model was tried ([`Model::tested`]).
    is_tested: bool,
    features: Features,
    capabilities: Capabilities,
    supported: Vec<SettingKind>,
    inbox: Inbox,
    link_up: bool,
    /// When the last [`DeviceEvent::Connected`] was reported.
    last_connected: Option<Instant>,
    /// The mouse is paired but asleep: see [`LogitechMouse::waiting`].
    waiting: bool,
}

impl<T: Transport> LogitechMouse<T> {
    /// Keeps the receiver open for a mouse that is paired but asleep.
    ///
    /// Nothing is sent. The mouse has no features, capabilities or
    /// settings, and [`Device::is_waiting`] is true; the link-up report the
    /// receiver sends when the mouse wakes is its
    /// [`DeviceEvent::Connected`], the caller's cue to connect again.
    /// `model` gives the IDs and the name, like for
    /// [`LogitechMouse::connect`].
    #[must_use]
    pub fn waiting(transport: T, device_index: u8, model: &Model, connection: Connection) -> Self {
        Self::new(transport, device_index, model, connection, false)
    }

    fn new(
        transport: T,
        device_index: u8,
        model: &Model,
        connection: Connection,
        connected: bool,
    ) -> Self {
        Self {
            transport,
            device_index,
            timeout: REQUEST_TIMEOUT,
            busy_pause: None,
            connection,
            has_known_receiver: false,
            short_name: model.short_name,
            parts: model.parts,
            is_tested: model.tested,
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
                battery: false,
                oled: None,
                lighting: None,
                key_pairs: None,
                stored_keys: None,
                debounce_levels: None,
                level_steps: Vec::new(),
                equalizers: Vec::new(),
            },
            supported: Vec::new(),
            inbox: Inbox::default(),
            // A successful connect proves the link is up.
            link_up: connected,
            last_connected: None,
            waiting: !connected,
        }
    }

    /// Connects to the mouse and reads what it can do.
    ///
    /// `device_index` is the receiver slot (1 and up) or `0xFF` on a cable.
    /// Looks up the feature indexes, reads the DPI range, the report rates of
    /// this connection and whether lift-off can be set. It changes nothing:
    /// [`take_control`](Device::take_control) and every write switch the mouse to
    /// host mode. `model` gives the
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
        let mut mouse = Self::new(transport, device_index, model, connection, true);
        mouse.set_up(model)?;
        Ok(mouse)
    }

    /// Connects like [`LogitechMouse::connect`], but a mouse that is asleep
    /// or out of range is returned as [`LogitechMouse::waiting`].
    ///
    /// The waiting mouse keeps the reports seen during the connect, so a
    /// link-up that came meanwhile still wakes the caller.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`LogitechMouse::connect`] except
    /// [`Error::Disconnected`].
    pub fn connect_or_wait(
        transport: T,
        device_index: u8,
        model: &Model,
        connection: Connection,
    ) -> Result<Self> {
        let mut mouse = Self::new(transport, device_index, model, connection, true);
        match mouse.set_up(model) {
            Ok(()) => Ok(mouse),
            Err(Error::Disconnected) => Ok(Self {
                inbox: mouse.inbox,
                ..Self::waiting(mouse.transport, device_index, model, connection)
            }),
            Err(error) => Err(error),
        }
    }

    /// Tells the driver the USB product ID of the receiver that the mouse is behind.
    #[must_use]
    pub(crate) fn behind_receiver(mut self, product_id: u16) -> Self {
        self.has_known_receiver = product_id == LIGHTSPEED_RECEIVER;
        self
    }

    /// Reads everything the driver needs from the mouse, and changes nothing.
    fn set_up(&mut self, model: &Model) -> Result<()> {
        self.features = self.look_up_features()?;
        self.read_capabilities()?;
        if !MODELS.contains(model) {
            // A name that cannot be read keeps the generic one: the mouse
            // works without it.
            if let Ok(Some(name)) = self.read_name() {
                self.info.name = name;
            }
        }
        Ok(())
    }

    /// Looks up the feature indexes; the DPI and rate features are required.
    fn look_up_features(&mut self) -> Result<Features> {
        Ok(Features {
            dpi: self.require_feature(ADJUSTABLE_DPI_EXT, "extended adjustable DPI")?,
            rate: self.require_feature(REPORT_RATE_EXT, "extended adjustable report rate")?,
            battery: self.feature_index(UNIFIED_BATTERY)?,
            onboard: self.feature_index(ONBOARD_PROFILES)?,
            wireless_status: self.feature_index(WIRELESS_DEVICE_STATUS)?,
            mode_status: self.feature_index(MODE_STATUS)?,
            scroll_guard: self.feature_index(BUNNY_HOPPING)?,
        })
    }

    fn require_feature(&mut self, feature_id: u16, name: &str) -> Result<u8> {
        self.feature_index(feature_id)?
            .ok_or_else(|| Error::Protocol {
                message: format!("{MISSING_FEATURE} 0x{feature_id:04x} ({name})"),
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

    /// Returns the index of the onboard profiles if the mouse works from them now.
    fn onboard_in_use(&mut self) -> Result<Option<u8>> {
        let Some(onboard) = self.features.onboard else {
            return Ok(None);
        };
        let reply = self.request(onboard, ONBOARD_GET_MODE, &[])?;
        let mode = decode_onboard_mode(&reply.params)?;
        Ok((mode == OnboardMode::Onboard).then_some(onboard))
    }

    /// Switches to host mode if the mouse uses its onboard profiles.
    ///
    /// Host mode is a single flag; the profile memory is never written
    /// (logitech.md, "Decisions").
    fn ensure_host_mode(&mut self) -> Result<()> {
        if let Some(onboard) = self.onboard_in_use()? {
            self.request(
                onboard,
                ONBOARD_SET_MODE,
                &encode_set_onboard_mode(OnboardMode::Host),
            )?;
        }
        Ok(())
    }

    /// Switches back to onboard mode if the mouse is in host mode, and checks that it is then.
    /// The profile memory is not written for that either.
    fn ensure_onboard_mode(&mut self) -> Result<()> {
        let Some(onboard) = self.features.onboard else {
            return Ok(());
        };
        if self.onboard_in_use()?.is_some() {
            return Ok(());
        }
        self.request(
            onboard,
            ONBOARD_SET_MODE,
            &encode_set_onboard_mode(OnboardMode::Onboard),
        )?;
        match self.onboard_in_use()? {
            Some(_) => Ok(()),
            None => Err(Error::Protocol {
                message: "the mouse stayed in host mode".to_owned(),
            }),
        }
    }

    /// Reads what the mouse uses in onboard mode: from its memory, or from the getters if
    /// the profile there cannot be used.
    fn read_own_settings(&mut self) -> Result<OwnSettings> {
        let onboard = self.onboard_in_use()?;
        // What it told of the DPI before is older than what is read now.
        let dpi = self.features.dpi;
        self.inbox.notifications.retain(|notification| {
            !matches!(
                notification,
                Notification::Event { feature_index, function: DPI_EVENT, .. }
                    if *feature_index == dpi
            )
        });
        let Some(onboard) = onboard else {
            return Ok(OwnSettings::default());
        };
        match self.read_stored_profile(onboard) {
            Ok(profile) => {
                let left_out = if profile.has_factory_buttons {
                    ""
                } else {
                    "; left out: buttons"
                };
                let levels = self.levels_of(&profile);
                let count = levels.map_or(0, |levels| levels.levels().len());
                self.inbox.notes.push(format!(
                    "stored profile: format {PROFILE_FORMAT}, {SECTOR_LEN} bytes, checksum right; levels: {count}{left_out}"
                ));
                let mut own = self.own_settings_of(&profile);
                own.settings
                    .extend(levels.map(|it| (Setting::DpiLevels(it), None)));
                // After the switch to host mode the getters may tell other values.
                let mut missing = vec![SettingKind::Dpi, SettingKind::DpiXy, SettingKind::LiftOff];
                missing.retain(|kind| own.settings.iter().all(|(own, _)| own.kind() != *kind));
                own.settings.extend(self.ask_for(&missing)?);
                Ok(own)
            }
            Err(Error::Protocol { message }) => {
                let note = format!("stored profile: not used: {message}");
                self.inbox.notes.push(note);
                let settings = self.ask_for(&[
                    SettingKind::Dpi,
                    SettingKind::DpiXy,
                    SettingKind::LiftOff,
                    SettingKind::PollingRate,
                ])?;
                Ok(OwnSettings {
                    settings,
                    left_out_buttons: false,
                })
            }
            Err(error) => Err(error),
        }
    }

    /// Reads the active profile, with the DPI slot in use. A profile that cannot be used is
    /// an [`Error::Protocol`].
    fn read_stored_profile(&mut self, onboard: u8) -> Result<StoredProfile> {
        let reply = self.request(onboard, ONBOARD_GET_MEMORY, &[])?;
        let memory = decode_profile_memory(&reply.params)?;
        if !memory.is_known() {
            return Err(Error::Protocol {
                message: format!(
                    "format {} with {} bytes is not known",
                    memory.format, memory.sector_size
                ),
            });
        }
        let reply = self.request(onboard, ONBOARD_GET_PROFILE, &[])?;
        let active = decode_active_profile(&reply.params)?;
        if !(1..=u16::from(memory.profiles)).contains(&active) {
            return Err(Error::Protocol {
                message: format!("sector 0x{active:04x} is no profile of the user"),
            });
        }
        let reply = self.request(onboard, ONBOARD_GET_DPI_SLOT, &[])?;
        let slot = decode_dpi_slot(&reply.params)?;
        for _ in 0..SECTOR_ATTEMPTS {
            let sector = self.read_sector(onboard, active)?;
            if is_sector_whole(&sector) {
                return decode_profile(&sector, slot);
            }
        }
        Err(Error::Protocol {
            message: format!("checksum wrong {SECTOR_ATTEMPTS} times"),
        })
    }

    /// Reads one sector. A reply does not tell its offset, so the caller checks the checksum.
    fn read_sector(&mut self, onboard: u8, sector: u16) -> Result<[u8; SECTOR_LEN]> {
        let mut bytes = [0; SECTOR_LEN];
        let offsets = (0..LAST_SECTOR_OFFSET).step_by(16);
        for offset in offsets.chain([LAST_SECTOR_OFFSET]) {
            let request = encode_read_sector(sector, offset);
            let part = self.request(onboard, ONBOARD_READ_SECTOR, &request)?.params;
            let start = usize::from(offset);
            bytes[start..start + part.len()].copy_from_slice(&part);
        }
        Ok(bytes)
    }

    /// Returns the settings of a stored profile that the mouse takes from the computer too.
    fn own_settings_of(&self, profile: &StoredProfile) -> OwnSettings {
        let dpi = profile
            .dpi
            .filter(|&(x, y)| self.check_dpi(SettingKind::DpiXy, &[x, y]).is_ok());
        // The list of rates is that of the connection in use.
        let rate = profile.wireless_rate.filter(|rate| {
            self.connection == Connection::Wired || self.capabilities.polling_rates.contains(rate)
        });
        let settings = [
            dpi.map(|(x, _)| (Setting::Dpi(x), None)),
            dpi.map(|(x, y)| (Setting::DpiXy { x, y }, None)),
            profile.lift_off.map(|own| (Setting::LiftOff(own), None)),
            profile
                .scroll_guard
                .map(|own| (Setting::ScrollGuard(own), None)),
            rate.map(|rate| (Setting::PollingRate(rate), Some(Connection::Wireless))),
        ];
        OwnSettings {
            settings: settings
                .into_iter()
                .flatten()
                .filter(|(setting, _)| self.supported.contains(&setting.kind()))
                .collect(),
            left_out_buttons: !profile.has_factory_buttons,
        }
    }

    /// Returns the DPI slots of a stored profile that are on and that the mouse takes from the
    /// computer too. `None` if the slot in use is none of them.
    fn levels_of(&self, profile: &StoredProfile) -> Option<DpiLevels> {
        let slots = profile.slots.into_iter().flatten();
        let levels: Vec<_> = slots
            .filter(|&(x, y)| self.check_dpi(SettingKind::DpiLevels, &[x, y]).is_ok())
            .collect();
        let used = levels.iter().position(|&dpi| Some(dpi) == profile.dpi)?;
        DpiLevels::new(&levels, used).ok()
    }

    /// Asks for the supported ones of `kinds`; one that the mouse refuses is left out.
    fn ask_for(&mut self, kinds: &[SettingKind]) -> Result<Vec<(Setting, Option<Connection>)>> {
        let mut settings = Vec::new();
        for &kind in kinds {
            if !self.supported.contains(&kind) {
                continue;
            }
            let connection = (kind == SettingKind::PollingRate).then_some(self.connection);
            match self.read(kind) {
                Ok(setting) => settings.extend(setting.map(|setting| (setting, connection))),
                Err(Error::Protocol { .. }) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(settings)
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
        let has_modes = self.has_modes()?;

        self.capabilities = Capabilities {
            dpi: Some(range),
            polling_rates,
            battery: self.features.battery.is_some(),
            oled: None,
            lighting: None,
            key_pairs: None,
            stored_keys: None,
            debounce_levels: None,
            level_steps: Vec::new(),
            equalizers: Vec::new(),
        };
        self.supported = [
            (SettingKind::Dpi, true),
            (SettingKind::DpiXy, sensor.dpi_xy),
            (SettingKind::PollingRate, true),
            (SettingKind::LiftOff, sensor.lift_off),
            (SettingKind::Surface, has_modes),
            (SettingKind::Switches, has_modes),
            (
                SettingKind::ScrollGuard,
                self.features.scroll_guard.is_some(),
            ),
        ]
        .into_iter()
        .filter_map(|(kind, supported)| supported.then_some(kind))
        .collect();
        Ok(())
    }

    /// Asks whether the mouse has the modes of 0x8090 as they are known. A mouse that
    /// refuses the question works without them.
    fn has_modes(&mut self) -> Result<bool> {
        let Some(index) = self.features.mode_status else {
            return Ok(false);
        };
        let config = self
            .request(index, MODE_GET_CONFIG, &[])
            .and_then(|reply| decode_mode_config(&reply.params));
        match config {
            Err(Error::Protocol { .. }) => Ok(false),
            config => config,
        }
    }

    /// Reads the surface mode and the switch mode.
    fn read_modes(&mut self) -> Result<ModeStatus> {
        let index = self.mode_status_index()?;
        decode_mode_status(&self.request(index, MODE_GET, &[])?.params)
    }

    fn mode_status_index(&self) -> Result<u8> {
        let index = self.features.mode_status;
        index.ok_or(Error::UnsupportedSetting(SettingKind::Surface))
    }

    /// Changes one mode and keeps the other. The mouse stores both for good, so a value
    /// that it has already is not written again.
    fn change_modes(&mut self, change: impl FnOnce(&mut ModeStatus)) -> Result<()> {
        let current = self.read_modes()?;
        let mut wanted = current;
        change(&mut wanted);
        if wanted == current {
            return Ok(());
        }
        let index = self.mode_status_index()?;
        self.request(index, MODE_SET, &encode_set_mode_status(wanted))?;
        // The reply to the change tells nothing.
        let stored = self.read_modes()?;
        if stored == wanted {
            Ok(())
        } else {
            Err(Error::Protocol {
                message: format!("the mouse has {stored:?} after it was set to {wanted:?}"),
            })
        }
    }

    fn set_scroll_guard(&mut self, guard: ScrollGuard) -> Result<()> {
        let Some(index) = self.features.scroll_guard else {
            return Err(Error::UnsupportedSetting(SettingKind::ScrollGuard));
        };
        let [sent] = encode_scroll_guard(guard);
        let taken = self.request(index, SCROLL_GUARD_SET, &[sent])?.params[0];
        if taken == sent {
            Ok(())
        } else {
            Err(Error::Protocol {
                message: format!("scroll filter 0x{sent:02x} answered with 0x{taken:02x}"),
            })
        }
    }

    /// Reads the version of the mouse's main program, or `None` if it does not tell one.
    fn mouse_firmware(&mut self) -> Result<Option<String>> {
        let Some(index) = self.feature_index(DEVICE_INFORMATION)? else {
            return Ok(None);
        };
        for entity in 0..MAX_FIRMWARE_ENTITIES {
            let answer = self.ask(index, FIRMWARE_GET, &encode_get_firmware(entity))?;
            // The mouse refuses the entity behind its last one.
            if entity > 0 && is_invalid_argument(&answer) {
                break;
            }
            let version = decode_firmware(&decode_response(&answer)?.params)?;
            if version.is_some() {
                return Ok(version);
            }
        }
        Ok(None)
    }

    /// Reads the version of the receiver's firmware, or `None` if it answers with an error
    /// or with something else.
    fn receiver_firmware(&mut self) -> Result<Option<String>> {
        let version = self.receiver_firmware_half(ReceiverFirmware::Version)?;
        let Some(version) = version else {
            return Ok(None);
        };
        let build = self.receiver_firmware_half(ReceiverFirmware::Build)?;
        Ok(build.map(|build| firmware_text(version, build)))
    }

    /// Reads one half of the version of the receiver's firmware.
    ///
    /// An error does not name the half it is for, so it may answer another program's
    /// request; the half is asked once more before it counts as refused.
    fn receiver_firmware_half(&mut self, half: ReceiverFirmware) -> Result<Option<[u8; 2]>> {
        let request = encode_receiver_firmware(half);
        for _ in 0..REGISTER_ATTEMPTS {
            let answer = exchange_report(
                &mut self.transport,
                &request,
                self.timeout,
                |answer| is_register_reply_to(&request, answer),
                |report| {
                    self.inbox.keep(report, self.device_index, self.features);
                },
            )?;
            if let Ok(bytes) = decode_receiver_firmware(&answer, half) {
                return Ok(Some(bytes));
            }
        }
        Ok(None)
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
        if self.supported.contains(&SettingKind::LiftOff) {
            decode_lift_off(&current.params)?;
        }
        let lift_off = raw_lift_off(&current.params)?;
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
        self.ensure_host_mode()?;
        self.request(self.features.rate, RATE_SET, &encode_set_rate(rate))?;
        Ok(())
    }

    /// Sends one supported setting, in host mode. The modes of the surface and of the
    /// switches do not belong to host mode, but no change of them in onboard mode was
    /// recorded.
    fn set(&mut self, setting: Setting) -> Result<()> {
        let kind = setting.kind();
        match setting {
            Setting::Dpi(dpi) => {
                self.check_dpi(kind, &[dpi])?;
                self.ensure_host_mode()?;
                self.set_dpi(dpi, dpi)
            }
            Setting::DpiXy { x, y } => {
                self.check_dpi(kind, &[x, y])?;
                self.ensure_host_mode()?;
                self.set_dpi(x, y)
            }
            Setting::PollingRate(rate) => self.set_rate(rate),
            Setting::LiftOff(lift_off) => {
                self.ensure_host_mode()?;
                self.set_lift_off(lift_off)
            }
            Setting::Surface(surface) => {
                self.ensure_host_mode()?;
                self.change_modes(|modes| modes.surface = surface)
            }
            Setting::Switches(switches) => {
                self.ensure_host_mode()?;
                self.change_modes(|modes| modes.switches = switches)
            }
            Setting::ScrollGuard(guard) => {
                self.ensure_host_mode()?;
                self.set_scroll_guard(guard)
            }
            Setting::DpiLevels(_)
            | Setting::Lighting(_)
            | Setting::Brightness(_)
            | Setting::Sleep(_)
            | Setting::Debounce(_)
            | Setting::StoredLight(_)
            | Setting::Headset(_) => Err(Error::UnsupportedSetting(kind)),
        }
    }

    /// Runs `work`, whose requests wait up to [`RESTED_TIMEOUT`], because the mouse may
    /// have rested.
    fn with_time_to_wake<R>(&mut self, work: impl FnOnce(&mut Self) -> Result<R>) -> Result<R> {
        self.timeout = RESTED_TIMEOUT;
        let result = work(self);
        self.timeout = REQUEST_TIMEOUT;
        result
    }

    /// Sends one request and waits for its reply.
    fn request(&mut self, feature_index: u8, function: u8, params: &[u8]) -> Result<Response> {
        let mut answer = self.ask(feature_index, function, params)?;
        if let Some(pause) = self.busy_pause
            && is_busy(&answer)
        {
            thread::sleep(pause);
            answer = self.ask(feature_index, function, params)?;
        }
        decode_response(&answer)
    }

    /// Sends one request and waits for its answer, a reply or an error reply, still to be
    /// decoded.
    ///
    /// Other programs' replies and anything else that is not the answer are
    /// skipped; notifications among them are kept for `poll_event`.
    fn ask(&mut self, feature_index: u8, function: u8, params: &[u8]) -> Result<Vec<u8>> {
        let request = Request {
            device_index: self.device_index,
            feature_index,
            function,
            params: params.to_vec(),
        };
        exchange(&mut self.transport, &request, self.timeout, |report| {
            self.inbox.keep(report, self.device_index, self.features);
        })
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
                let battery = decode_battery(&params).ok()?;
                Some(battery.map_or(DeviceEvent::BatteryUnknown, DeviceEvent::Battery))
            }
            Notification::Event {
                feature_index,
                function: DPI_EVENT,
                params,
            } if self.supported.contains(&SettingKind::DpiXy)
                && feature_index == self.features.dpi =>
            {
                let (x, y) = decode_dpi_event(&params).ok()?;
                Some(DeviceEvent::SettingChanged(Setting::DpiXy { x, y }))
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

    fn is_waiting(&self) -> bool {
        self.waiting
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &self.supported
    }

    /// The modes of 0x8090 outlast the power switch and the onboard mode; everything
    /// else belongs to host mode and is sent again.
    fn keeps_setting(&self, kind: SettingKind) -> bool {
        matches!(kind, SettingKind::Surface | SettingKind::Switches)
            && self.supported.contains(&kind)
    }

    /// Sends one setting, in host mode: in onboard mode it may have no effect.
    fn apply(&mut self, setting: Setting) -> Result<()> {
        let kind = setting.kind();
        if !self.supported.contains(&kind) {
            return Err(Error::UnsupportedSetting(kind));
        }
        self.with_time_to_wake(|mouse| mouse.set(setting))
    }

    fn short_name(&self) -> Option<&'static str> {
        self.short_name
    }

    fn parts(&self) -> DeviceParts {
        self.parts
    }

    fn connection(&self) -> Connection {
        self.connection
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(self.capabilities.clone())
    }

    /// Reads one setting. For [`SettingKind::Dpi`] it returns the X DPI.
    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        if !self.supported.contains(&kind) {
            return Err(Error::UnsupportedSetting(kind));
        }
        match kind {
            SettingKind::Dpi => {
                let (x, _) = decode_dpi(&self.read_dpi()?.params)?;
                Ok(Some(Setting::Dpi(x)))
            }
            SettingKind::DpiXy => {
                let (x, y) = decode_dpi(&self.read_dpi()?.params)?;
                Ok(Some(Setting::DpiXy { x, y }))
            }
            SettingKind::PollingRate => {
                let reply = self.request(
                    self.features.rate,
                    RATE_GET,
                    &encode_get_rate(self.connection),
                )?;
                Ok(Some(Setting::PollingRate(decode_rate(&reply.params)?)))
            }
            SettingKind::LiftOff => Ok(Some(Setting::LiftOff(decode_lift_off(
                &self.read_dpi()?.params,
            )?))),
            SettingKind::Surface => Ok(Some(Setting::Surface(self.read_modes()?.surface))),
            SettingKind::Switches => Ok(Some(Setting::Switches(self.read_modes()?.switches))),
            // No request for it is known.
            SettingKind::ScrollGuard => Ok(None),
            SettingKind::DpiLevels
            | SettingKind::Lighting
            | SettingKind::Brightness
            | SettingKind::Sleep
            | SettingKind::Debounce
            | SettingKind::StoredLight
            | SettingKind::Headset(_) => Err(Error::UnsupportedSetting(kind)),
        }
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        let Some(battery) = self.features.battery else {
            return Ok(None);
        };
        let reply = self.request(battery, BATTERY_GET_STATUS, &[])?;
        decode_battery(&reply.params)
    }

    fn tells_firmware(&self) -> bool {
        true
    }

    /// Reads the receiver after the mouse, and only over the air: on the cable the mouse
    /// does not use it. A receiver that does not answer in time only leaves its own version
    /// out.
    fn firmware(&mut self) -> Result<Vec<FirmwareVersion>> {
        if self.waiting {
            return Ok(Vec::new());
        }
        let mouse = self.with_time_to_wake(Self::mouse_firmware)?;
        let receiver = if self.has_known_receiver {
            match self.receiver_firmware() {
                Err(Error::Timeout) => None,
                version => version?,
            }
        } else {
            None
        };
        let versions = [
            (FirmwarePart::Device, mouse),
            (FirmwarePart::Receiver, receiver),
        ];
        let known = versions
            .into_iter()
            .filter_map(|(part, version)| version.map(|version| FirmwareVersion { part, version }));
        Ok(known.collect())
    }

    /// Reads the active profile from the memory of the mouse; in host mode there is nothing
    /// to read. They are read only once, so a mouse that is busy is asked again.
    fn own_settings(&mut self) -> Result<OwnSettings> {
        self.busy_pause = Some(BUSY_PAUSE);
        let own = self.with_time_to_wake(Self::read_own_settings);
        self.busy_pause = None;
        own
    }

    fn take_control(&mut self) -> Result<()> {
        self.with_time_to_wake(Self::ensure_host_mode)
    }

    /// Only for a model that was tried: of the others nobody knows that they go back.
    fn can_release_control(&self) -> bool {
        self.is_tested && self.features.onboard.is_some()
    }

    fn release_control(&mut self) -> Result<()> {
        self.with_time_to_wake(Self::ensure_onboard_mode)
    }

    fn take_notes(&mut self) -> Vec<String> {
        self.inbox.notes.lines.drain(..).collect()
    }

    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        let deadline = Instant::now() + timeout;
        let mut buf = [0; READ_BUFFER_LEN];
        loop {
            while let Some(notification) = self.inbox.notifications.pop_front() {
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
            self.inbox.keep(report, self.device_index, self.features);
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
    /// Surface mode and LIGHTFORCE (0x8090).
    mode_status: Option<u8>,
    /// The filter for a single scroll step (0x80E0).
    scroll_guard: Option<u8>,
}

impl Features {
    /// Returns whether the indexes were looked up; until then the required
    /// features have index 0, which is the root feature's.
    fn are_known(self) -> bool {
        self.dpi != FEATURE_ROOT_INDEX
    }

    /// Returns whether the events of the feature at `feature_index` may be noted, because
    /// the driver uses them. Those of 0x8090 and 0x80E0 are unknown and could tell what the
    /// user does.
    fn notes_events_of(self, feature_index: u8) -> bool {
        [
            Some(self.dpi),
            Some(self.rate),
            self.battery,
            self.onboard,
            self.wireless_status,
        ]
        .contains(&Some(feature_index))
    }
}

/// What the mouse and its receiver sent on their own and nobody collected yet.
#[derive(Debug, Default)]
struct Inbox {
    notifications: VecDeque<Notification>,
    /// What [`Device::take_notes`] hands out.
    notes: Notes,
}

impl Inbox {
    /// Keeps `report` if it is a notification of the device at `device_index`, dropping
    /// the oldest when full.
    fn keep(&mut self, report: &[u8], device_index: u8, features: Features) {
        let Some(notification) = decode_notification(report, device_index) else {
            return;
        };
        self.notes.record(features, &notification, report);
        if self.notifications.len() == MAX_QUEUED_NOTIFICATIONS {
            self.notifications.pop_front();
        }
        self.notifications.push_back(notification);
    }
}

/// The notes for a log, gathered from the notifications of one connection.
#[derive(Debug)]
struct Notes {
    /// The lines not taken yet; the oldest is dropped when full.
    lines: VecDeque<String>,
    /// Whether the unused feature at each index was named already.
    named: [bool; 256],
}

impl Notes {
    /// Keeps a notification of the link or of a used feature as hex. These
    /// reports carry no serial number or other unit ID.
    ///
    /// Of an unused feature only the index is kept, and only the first time:
    /// while G HUB runs, the mouse reports every press of a button, and what
    /// the user clicks and when does not belong in a log. The index still
    /// tells that a mouse reports something the driver does not know. Before
    /// the feature indexes are known only the link is noted.
    fn record(&mut self, features: Features, notification: &Notification, report: &[u8]) {
        if let Notification::Event { feature_index, .. } = *notification {
            if !features.are_known() {
                return;
            }
            if !features.notes_events_of(feature_index) {
                let named = &mut self.named[usize::from(feature_index)];
                if !std::mem::replace(named, true) {
                    self.push(format!(
                        "events of the unused feature index 0x{feature_index:02x}, noted once"
                    ));
                }
                return;
            }
        }
        let hex: Vec<String> = report.iter().map(|byte| format!("{byte:02x}")).collect();
        self.push(hex.join(" "));
    }

    fn push(&mut self, line: String) {
        if self.lines.len() == MAX_QUEUED_NOTIFICATIONS {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }
}

impl Default for Notes {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            named: [false; 256],
        }
    }
}

/// Tells whether `error` means that the device lacks a required feature or
/// does not speak HID++ 2.0 at all: it is no mouse the driver supports, and
/// asking again would not change that.
///
/// Core's [`Error`] has no kind of its own for it, because only discovery
/// tells it from the other protocol errors.
pub(crate) fn is_unsupported(error: &Error) -> bool {
    matches!(
        error,
        Error::Protocol { message }
            if message.starts_with(MISSING_FEATURE) || message.contains(INVALID_SUB_ID)
    )
}

/// Returns the software ID for the next request of this thread.
///
/// The turn belongs to the thread and not to one mouse, because a mouse
/// that did not answer in time is connected again as a new one.
fn next_software_id() -> u8 {
    thread_local! {
        static NEXT: Cell<usize> = const { Cell::new(0) };
    }
    let index = NEXT.get();
    NEXT.set((index + 1) % SOFTWARE_IDS.len());
    SOFTWARE_IDS[index]
}

/// Sends one request and waits for its answer, at most `timeout`.
///
/// Returns the answer report (a reply or an error reply, still to be
/// decoded). Every other report read meanwhile is handed to `skipped`.
pub(crate) fn exchange<T: Transport>(
    transport: &mut T,
    request: &Request,
    timeout: Duration,
    skipped: impl FnMut(&[u8]),
) -> Result<Vec<u8>> {
    let report = encode_request(request, next_software_id())?;
    exchange_report(
        transport,
        &report,
        timeout,
        |answer| is_reply_to(&report, answer),
        skipped,
    )
}

/// Writes a whole report and waits for the report `is_answer` accepts, at
/// most `timeout`; like [`exchange`], also for reports that are
/// not HID++ 2.0 requests (the receiver's HID++ 1.0 registers).
pub(crate) fn exchange_report<T: Transport>(
    transport: &mut T,
    report: &[u8],
    timeout: Duration,
    is_answer: impl Fn(&[u8]) -> bool,
    mut skipped: impl FnMut(&[u8]),
) -> Result<Vec<u8>> {
    transport.write(report)?;

    let deadline = Instant::now() + timeout;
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
