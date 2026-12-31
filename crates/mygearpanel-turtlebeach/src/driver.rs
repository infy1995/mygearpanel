//! [`TurtleBeachHeadset`]: the [`Device`] driver for Turtle Beach headsets.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mygearpanel_core::{
    Backup, BackupContents, Battery, Capabilities, Connection, Device, DeviceEvent, DeviceInfo,
    Equalizer, EqualizerPresets, EqualizerSpec, Error, FirmwareVersion, GamePreset, MicPreset,
    Result, Setting, SettingKind, SpareBattery, Transport, WaitHandle, backup_text,
};

use crate::backup::{blocks_of, decode_backup, is_of_equalizer, missing_in};
use crate::models::Model;
use crate::protocol::{
    INPUT_REPORT_ID, INPUT_REPORT_LEN, Message, OUTPUT_REPORT_LEN, decode_frame,
    decode_input_report, encode_read, encode_write, frame_start_after, is_answer,
    is_just_switched_on, message_start,
};
use crate::records::{
    BAND_COUNT, KEY_ANSWERING_PLACE, KEY_BATTERY, KEY_CHARGING, KEYS_HUB_LIGHT, Place, Record,
    address, band_keys, curve_text, decode_firmware, decode_places, decode_value, decode_values,
    encode_value, equalizer_in, equalizer_record, is_key_of, is_own_preset, parse_curve,
    preset_key, rounded_gain, setting_kinds,
};

/// The first preset of the headset, the same number for both equalizers.
const FIRST_PRESET: i16 = 1;

/// Pause before the headset is asked again for an answer that is not ready.
const ASK_INTERVAL: Duration = Duration::from_millis(10);

/// How many times the headset is asked for the next answer before the request
/// counts as not answered: about half a second, because Windows makes a pause
/// longer than [`ASK_INTERVAL`]. An answer takes up to 0.24 s.
const ASKS_PER_ANSWER: u32 = 32;

/// The same while the headset is silent, so one that is switched off keeps
/// the caller only for a moment. The battery is answered within 0.16 s.
const ASKS_WHILE_SILENT: u32 = 16;

/// How many records are read at once. In a test two and four were always
/// answered, but of eight one was sometimes left out (turtle-beach.md, [S3]).
const READS_AT_ONCE: usize = 2;

/// Most reports taken before a request; it only stops a headset that never
/// runs out of them.
const MAX_WAITING_REPORTS: u32 = 1000;

/// Start of every token, so the vendor application does not take a
/// notification for this program for one of its own.
const TOKEN_BASE: u64 = 0x4D47_5000_0000_0000;

/// A Turtle Beach headset behind its USB transmitter.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a fact of its own"
)]
pub struct TurtleBeachHeadset<T: Transport> {
    transport: T,
    /// For the log ([`Device::take_notes`]).
    notes: Vec<String>,
    info: DeviceInfo,
    short_name: &'static str,
    supported: Vec<SettingKind>,
    /// ID of the next request.
    next_id: u16,
    /// Received bytes that are not a whole frame yet.
    received: Vec<u8>,
    /// The last known numbers, by their key.
    values: BTreeMap<u16, i16>,
    /// What is at the places for transmitters, by their key.
    places: BTreeMap<u16, Place>,
    /// Whether the places of the transmitters that do not answer were read too.
    knows_other_places: bool,
    /// The firmware versions told since the last question for them.
    versions: Vec<FirmwareVersion>,
    /// Whether every record was read, so a missing value does not exist.
    refreshed: bool,
    /// Whether the last request got no answer.
    silent: bool,
    /// Whether [`Device::take_changes`] tells to read the values again.
    outdated: bool,
}

/// A request that waits for its answer.
struct Request {
    id: u16,
    report: [u8; OUTPUT_REPORT_LEN],
}

impl<T: Transport> TurtleBeachHeadset<T> {
    /// Wraps an already opened transport for a known Turtle Beach `model` behind the
    /// transmitter with the USB product ID `transmitter`; sends nothing.
    #[must_use]
    pub fn new(transport: T, model: &Model, transmitter: u16) -> Self {
        Self {
            transport,
            notes: vec![format!(
                "through transmitter {:04X}:{transmitter:04X}",
                crate::VENDOR_ID
            )],
            short_name: model.short_name,
            info: DeviceInfo {
                vendor_id: crate::VENDOR_ID,
                product_id: model.product_id,
                name: model.name.to_owned(),
                kind: model.kind,
            },
            supported: setting_kinds().map(SettingKind::Headset).collect(),
            next_id: first_id(),
            received: Vec::new(),
            values: BTreeMap::new(),
            places: BTreeMap::new(),
            knows_other_places: false,
            versions: Vec::new(),
            refreshed: false,
            silent: false,
            outdated: false,
        }
    }

    /// Reads `records` in one go. A record that the headset refuses is left
    /// out. Returns whether it refused none.
    fn fetch(&mut self, records: &[Record]) -> Result<bool> {
        let requests: Vec<Request> = records
            .iter()
            .map(|record| {
                let name = record.name();
                let id = self.take_id();
                // The same token every time, so reading again replaces the
                // subscription to the changes instead of adding one.
                let letters = name.iter().fold(0, |token, &it| token << 8 | u64::from(it));
                Request {
                    id,
                    report: encode_read(id, TOKEN_BASE | letters, name),
                }
            })
            .collect();
        self.exchange(&requests)
    }

    /// Reads the places of the transmitters that do not answer, where the charging hub is
    /// if it does not answer itself. Their changes are told from then on.
    fn fetch_other_places(&mut self) -> Result<()> {
        let mut records = Record::OTHER_PLACES.chunks(READS_AT_ONCE);
        records.try_for_each(|records| self.fetch(records).map(|_| ()))?;
        self.knows_other_places = true;
        Ok(())
    }

    /// Reads every record anew. A value that the headset does not give now is not known
    /// any more, not even one that was written; without an answer all stay.
    fn fetch_all(&mut self) -> Result<()> {
        self.outdated = false;
        let old = std::mem::take(&mut self.values);
        let old_places = std::mem::take(&mut self.places);
        let knew_other_places = std::mem::take(&mut self.knows_other_places);
        let mut records = Record::ALL.chunks(READS_AT_ONCE);
        let result = records.try_for_each(|records| self.fetch(records).map(|_| ()));
        if result.is_err() {
            for (key, value) in old {
                self.values.entry(key).or_insert(value);
            }
            for (key, place) in old_places {
                self.places.entry(key).or_insert(place);
            }
            self.knows_other_places = knew_other_places;
            return result;
        }
        self.refreshed = true;
        Ok(())
    }

    /// Reads `equalizer` anew. Returns whether it uses a curve that is no preset, and
    /// the gains of its bands.
    fn fetch_equalizer(&mut self, equalizer: Equalizer) -> Result<(bool, [i16; BAND_COUNT])> {
        // Without the old values, which are no answer.
        let old = self.values.clone();
        self.values.retain(|&key, _| !is_key_of(equalizer, key));
        let result = self.fetch(&[equalizer_record(equalizer)]).and_then(|_| {
            equalizer_in(equalizer, &self.values).ok_or_else(|| Error::Protocol {
                message: "the headset did not send its whole equalizer".to_owned(),
            })
        });
        if result.is_err() {
            for (key, value) in old {
                self.values.entry(key).or_insert(value);
            }
        }
        result
    }

    /// Sends `requests` and waits until every one is answered. Returns
    /// whether the headset accepted all of them.
    fn exchange(&mut self, requests: &[Request]) -> Result<bool> {
        self.take_waiting_reports()?;
        for request in requests {
            self.transport.write(&request.report)?;
        }
        let mut waiting: Vec<u16> = requests.iter().map(|request| request.id).collect();
        let mut accepted = true;
        let mut asks = 0;
        while !waiting.is_empty() {
            let limit = if self.silent {
                ASKS_WHILE_SILENT
            } else {
                ASKS_PER_ANSWER
            };
            if asks == limit {
                self.silent = true;
                return Err(Error::Timeout);
            }
            asks += 1;
            let Some(messages) = self.ask()? else {
                self.pause()?;
                continue;
            };
            for message in messages {
                if message.is_answer()
                    && let Some(position) = waiting.iter().position(|id| *id == message.id)
                {
                    waiting.swap_remove(position);
                    accepted &= message.is_success();
                    asks = 0;
                    self.silent = false;
                }
            }
        }
        Ok(accepted)
    }

    /// Writes `value` to `key`, which holds the setting `kind`.
    fn write(&mut self, kind: SettingKind, key: u16, value: i16) -> Result<()> {
        // Before the new value: a notification that still waits holds an
        // older one.
        self.take_waiting_reports()?;
        let id = self.take_id();
        let request = Request {
            id,
            report: encode_write(id, TOKEN_BASE | u64::from(key), key, value),
        };
        // Taken over before the answer: a notification right behind it holds
        // the value the headset really took.
        let old = self.values.insert(key, value);
        let result = match self.exchange(&[request]) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Error::Protocol {
                message: format!("the headset refused to change the {kind}"),
            }),
            Err(error) => Err(error),
        };
        if result.is_err() {
            match old {
                Some(old) => self.values.insert(key, old),
                None => self.values.remove(&key),
            };
        }
        result
    }

    /// Takes the reports that waited in the transmitter, so an answer is not
    /// joined to the rest of a frame whose end was lost.
    fn take_waiting_reports(&mut self) -> Result<()> {
        self.empty_transmitter()?;
        // The change in it is lost.
        self.outdated |= !self.received.is_empty();
        self.received.clear();
        Ok(())
    }

    /// Takes over the values in all the reports that wait.
    fn empty_transmitter(&mut self) -> Result<()> {
        for _ in 0..MAX_WAITING_REPORTS {
            if self.ask()?.is_none() {
                break;
            }
        }
        Ok(())
    }

    /// Asks for one report and takes over the values in the messages it
    /// completes. Returns `None` if the headset had nothing.
    fn ask(&mut self) -> Result<Option<Vec<Message>>> {
        let mut report = [0; INPUT_REPORT_LEN];
        report[0] = INPUT_REPORT_ID;
        let len = self.transport.ask_input_report(&mut report)?;
        let payload = decode_input_report(&report[..len])?;
        // Changes made before it was switched off may be missing.
        self.outdated |= is_just_switched_on(&report[..len]);
        if payload.is_empty() {
            return Ok(None);
        }
        self.received.extend_from_slice(payload);
        let mut messages = Vec::new();
        loop {
            match decode_frame(&self.received) {
                Ok(Some(frame)) => {
                    self.received.drain(..frame.len);
                    messages.extend(frame.message);
                }
                Ok(None) => break,
                // Reports were lost: go on with the next frame.
                Err(_) => {
                    let next = frame_start_after(&self.received);
                    self.received.drain(..next);
                    self.outdated = true;
                }
            }
        }
        self.outdated |= messages
            .iter()
            .map(|message| (message.first, &message.token[..]))
            .chain(message_start(&self.received))
            .any(|(first, token)| is_foreign_answer(first, token));
        for message in &messages {
            for (key, place) in decode_places(&message.payload) {
                self.places.insert(key, place);
                if key == KEY_ANSWERING_PLACE && place == Place::Other {
                    for light in KEYS_HUB_LIGHT {
                        self.values.remove(&light);
                    }
                }
            }
            self.values.extend(decode_values(&message.payload));
            if let Some((part, version)) = decode_firmware(&message.payload) {
                self.versions.retain(|known| known.part != part);
                let told = version.map(|version| FirmwareVersion { part, version });
                self.versions.extend(told);
            }
        }
        Ok(Some(messages))
    }

    /// Waits a moment, unless the transmitter is unplugged.
    fn pause(&mut self) -> Result<()> {
        self.check_link(ASK_INTERVAL)
    }

    /// Waits up to `timeout` for a report, which this headset never sends on
    /// its own; the wait only fails when the transmitter is gone.
    fn check_link(&mut self, timeout: Duration) -> Result<()> {
        match self.transport.read(&mut [0; INPUT_REPORT_LEN], timeout) {
            Ok(_) | Err(Error::Timeout) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Returns the ID for the next request.
    fn take_id(&mut self) -> u16 {
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        id
    }
}

impl<T: Transport> Device for TurtleBeachHeadset<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &self.supported
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        let kind = setting.kind();
        let Setting::Headset(setting) = setting else {
            return Err(Error::UnsupportedSetting(kind));
        };
        let Some((record, key)) = address(setting.kind()) else {
            return Err(Error::UnsupportedSetting(kind));
        };
        if record == Record::Hub && self.places.get(&KEY_ANSWERING_PLACE) == Some(&Place::Other) {
            return Err(Error::UnsupportedSetting(kind));
        }
        let Some(value) = encode_value(setting) else {
            return Err(Error::InvalidValue {
                setting: kind,
                reason: "the headset chooses this value itself".to_owned(),
            });
        };
        self.write(kind, key, value)?;
        if matches!(record, Record::GameEqualizer | Record::MicEqualizer) {
            // A preset changes every band and a band the preset, and a gain
            // is rounded. The change itself was taken, so without an answer
            // now the values come with a later request.
            let _ = self.fetch(&[record]);
        }
        Ok(())
    }

    fn short_name(&self) -> Option<&'static str> {
        Some(self.short_name)
    }

    fn connection(&self) -> Connection {
        Connection::Wireless
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            dpi: None,
            polling_rates: Vec::new(),
            battery: true,
            oled: None,
            lighting: None,
            key_pairs: None,
            stored_keys: None,
            debounce_levels: None,
            level_steps: Vec::new(),
            equalizers: vec![
                EqualizerSpec {
                    equalizer: Equalizer::Game,
                    frequencies: [32, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000],
                    max_gain: crate::records::MAX_GAIN,
                    presets: EqualizerPresets::Game(vec![
                        GamePreset::Signature,
                        GamePreset::Bass,
                        GamePreset::BassAndTreble,
                        GamePreset::Vocal,
                    ]),
                },
                EqualizerSpec {
                    equalizer: Equalizer::Mic,
                    frequencies: [100, 160, 250, 400, 630, 1000, 1600, 2500, 4000, 6300],
                    max_gain: crate::records::MAX_GAIN,
                    presets: EqualizerPresets::Mic(vec![
                        MicPreset::Signature,
                        MicPreset::Full,
                        MicPreset::Clarity,
                        MicPreset::Smooth,
                    ]),
                },
            ],
        })
    }

    /// Returns the last known value; before the first
    /// [`refresh`](Device::refresh) it reads the record of the setting.
    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        let SettingKind::Headset(kind) = kind else {
            return Err(Error::UnsupportedSetting(kind));
        };
        let Some((record, key)) = address(kind) else {
            return Err(Error::UnsupportedSetting(SettingKind::Headset(kind)));
        };
        if !self.refreshed && !self.values.contains_key(&key) {
            self.fetch(&[record])?;
        }
        Ok(self
            .values
            .get(&key)
            .and_then(|value| decode_value(kind, *value))
            .map(Setting::Headset))
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        self.fetch(&[Record::Status])?;
        let percent = self
            .values
            .get(&KEY_BATTERY)
            .and_then(|percent| u8::try_from(*percent).ok())
            .ok_or_else(|| Error::Protocol {
                message: "the headset did not send its battery level".to_owned(),
            })?;
        let charging = self.values.get(&KEY_CHARGING) == Some(&1);
        Battery::new(percent, charging).map(Some)
    }

    fn tells_firmware(&self) -> bool {
        true
    }

    fn firmware(&mut self) -> Result<Vec<FirmwareVersion>> {
        // What still waits may tell a version too, but it is no answer.
        self.take_waiting_reports()?;
        self.versions.clear();
        let was_silent = self.silent;
        let result = self.fetch(&[Record::Info, Record::Hub]);
        let versions = std::mem::take(&mut self.versions);
        match result {
            Ok(_) => Ok(versions),
            Err(error) => {
                // The next question needs the whole time again: only it tells that the
                // headset is off.
                self.silent = was_silent && versions.is_empty();
                // One of the two records was answered.
                if matches!(error, Error::Timeout) && !versions.is_empty() {
                    return Ok(versions);
                }
                Err(error)
            }
        }
    }

    fn keeps_settings(&self) -> bool {
        true
    }

    fn answers_one_computer(&self) -> bool {
        true
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn backup(&mut self) -> Result<Option<String>> {
        self.fetch_all()?;
        // The backup is made only once. So a setting is left out only if the headset gives
        // its record without it.
        for (kind, record) in missing_in(&self.values) {
            if is_of_equalizer(kind) || !self.fetch(&[record])? {
                let kind = SettingKind::Headset(kind);
                return Err(Error::Protocol {
                    message: format!("the headset did not send the {kind} for the backup"),
                });
            }
        }
        let blocks = blocks_of(&self.values);
        let blocks: Vec<(&str, Vec<u8>)> = blocks
            .iter()
            .map(|(name, value)| (name.as_str(), value.clone()))
            .collect();
        Ok(Some(backup_text(&self.info, &blocks)))
    }

    fn has_backup(&self) -> bool {
        true
    }

    fn can_restore(&self) -> bool {
        true
    }

    fn decode_backup(&self, backup: &Backup) -> Result<BackupContents> {
        decode_backup(backup)
    }

    fn custom_curve(&mut self, equalizer: Equalizer) -> Result<Option<String>> {
        let (is_custom, gains) = self.fetch_equalizer(equalizer)?;
        // The headset would round a band of a preset as soon as it is written.
        Ok(is_custom.then(|| curve_text(&gains.map(rounded_gain))))
    }

    /// Writes the bands one by one: the headset knows no other way, and chooses
    /// "custom" itself then.
    ///
    /// A preset of the user's own is left first: the vendor application changes the stored
    /// one by writing the bands while it is chosen.
    fn set_custom_curve(&mut self, equalizer: Equalizer, curve: &str) -> Result<()> {
        let kind = equalizer.preset_kind();
        let gains = parse_curve(curve).ok_or_else(|| Error::InvalidValue {
            setting: kind,
            reason: "the saved curve is damaged".to_owned(),
        })?;
        let (is_custom, mut current) = self.fetch_equalizer(equalizer)?;
        let preset = preset_key(equalizer);
        if self.values.get(&preset).copied().is_some_and(is_own_preset) {
            self.write(kind, preset, FIRST_PRESET)?;
            (_, current) = self.fetch_equalizer(equalizer)?;
        }
        // Every write takes a tenth of a second or two. Without a difference one
        // band is written all the same, so that the preset is left.
        let is_same = !is_custom && gains == current;
        for (index, (key, gain)) in band_keys(equalizer).zip(gains).enumerate() {
            if current[index] != gain || (is_same && index == 0) {
                self.write(kind, key, gain)?;
            }
        }
        // The gains are rounded. They were taken, so without an answer now the
        // values come with a later request.
        let _ = self.fetch(&[equalizer_record(equalizer)]);
        Ok(())
    }

    fn must_be_asked(&self) -> bool {
        true
    }

    fn refresh(&mut self) -> Result<()> {
        self.fetch_all()
    }

    /// Empties the transmitter, which keeps the notifications until somebody
    /// asks for them. The rest of a frame may come with a later call.
    fn take_changes(&mut self) -> Result<bool> {
        self.empty_transmitter()?;
        Ok(std::mem::take(&mut self.outdated))
    }

    fn spare_battery(&mut self) -> Result<Option<SpareBattery>> {
        let is_hub = |place: Option<&Place>| matches!(place, Some(Place::Hub(_)));
        if !self.knows_other_places && !is_hub(self.places.get(&KEY_ANSWERING_PLACE)) {
            let was_silent = self.silent;
            let result = self.fetch_other_places();
            // The next question needs the whole time again: only it tells that the headset
            // is off.
            self.silent = was_silent;
            result?;
        }
        Ok(self.places.values().find_map(|place| match place {
            Place::Hub(battery) => *battery,
            Place::Other => None,
        }))
    }

    /// Never returns an event: the headset has to be asked. It only finds
    /// out that the transmitter was unplugged.
    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        self.check_link(timeout).map(|()| None)
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }
}

/// Tells whether a message answers a request of another program: every token
/// of this one starts with [`TOKEN_BASE`]. A reset has no token.
fn is_foreign_answer(first: u8, token: &[u8]) -> bool {
    let own = TOKEN_BASE.to_le_bytes();
    is_answer(first) && !token.is_empty() && !token.ends_with(&own[5..])
}

/// Returns the ID of the first request.
///
/// Taken from the clock: the headset may ignore a request whose ID it saw a
/// moment ago, before this program was started again (RFC 7252, 4.5).
fn first_id() -> u16 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let [low, high, ..] = millis.to_le_bytes();
    u16::from_le_bytes([low, high])
}
