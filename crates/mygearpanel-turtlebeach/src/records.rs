//! Where the headset keeps each setting, and what its values mean.
//!
//! See `docs/protocols/turtle-beach.md`, "Settings".

use std::collections::BTreeMap;

use mygearpanel_core::{
    AutoShutOff, Band, ButtonFunction, Equalizer, Gain, GamePreset, HeadsetSetting,
    HeadsetSettingKind, HearingBoostMode, HubLight, Level, MicPreset, SpareBattery, WheelFunction,
};
use serde_json::{Map, Value};

use crate::models::HUB_PRODUCT_ID;

/// Key of the battery level in percent.
pub(crate) const KEY_BATTERY: u16 = 0x240;
/// Key that tells whether the charging cable is connected.
pub(crate) const KEY_CHARGING: u16 = 0x250;

/// Key of the transmitter that answers.
pub(crate) const KEY_ANSWERING_PLACE: u16 = 0x400;

/// Keys of the places for transmitters.
const KEYS_PLACE: [u16; 4] = [KEY_ANSWERING_PLACE, 0x420, 0x440, 0x460];

/// What the headset tells as the charge of the spare battery without one.
const NO_SPARE_BATTERY: i16 = 255;

/// Key of the transmitter that answers, whose value is a list.
const KEY_HUB: &str = "400";
/// Keys that write the brightness of the lights of the charging hub.
pub(crate) const KEYS_HUB_LIGHT: [u16; 2] = [0x401, 0x402];
/// Keys of the equalizer presets.
pub(crate) const KEY_GAME_PRESET: u16 = 0x1210;
pub(crate) const KEY_MIC_PRESET: u16 = 0x1310;

/// Settings without a parameter, in the order they are read.
const PLAIN_KINDS: [HeadsetSettingKind; 16] = [
    HeadsetSettingKind::AutoShutOff,
    HeadsetSettingKind::WakeOnMotion,
    HeadsetSettingKind::MicMuted,
    HeadsetSettingKind::MicSensitivity,
    HeadsetSettingKind::MicMonitoring,
    HeadsetSettingKind::NoiseGate,
    HeadsetSettingKind::NoiseGateLevel,
    HeadsetSettingKind::HearingBoost,
    HeadsetSettingKind::HearingBoostMode,
    HeadsetSettingKind::HearingBoostLevel,
    HeadsetSettingKind::NoiseCancellation,
    HeadsetSettingKind::NoiseCancellationBalance,
    HeadsetSettingKind::Wheel,
    HeadsetSettingKind::Button,
    HeadsetSettingKind::GamePreset,
    HeadsetSettingKind::MicPreset,
];

/// Values of [`HeadsetSetting::AutoShutOff`], by their number.
const AUTO_SHUT_OFF: &[AutoShutOff] = &[
    AutoShutOff::Never,
    AutoShutOff::After5Minutes,
    AutoShutOff::After10Minutes,
    AutoShutOff::After20Minutes,
    AutoShutOff::After30Minutes,
];
/// Values of [`HeadsetSetting::HearingBoostMode`], by their number.
const HEARING_BOOST_MODES: &[HearingBoostMode] = &[
    HearingBoostMode::Legacy,
    HearingBoostMode::Footsteps,
    HearingBoostMode::Gunshots,
];
/// Values of [`HeadsetSetting::Wheel`], by their number, counted from 1.
const WHEEL_FUNCTIONS: &[WheelFunction] = &[
    WheelFunction::MicMonitoring,
    WheelFunction::GameChatMix,
    WheelFunction::Bass,
    WheelFunction::Treble,
    WheelFunction::NoiseGate,
];
/// Values of [`HeadsetSetting::Button`], by their number.
const BUTTON_FUNCTIONS: &[ButtonFunction] = &[
    ButtonFunction::NoiseCancellation,
    ButtonFunction::NextPreset,
    ButtonFunction::NoiseGate,
];
/// Values of [`HeadsetSetting::GamePreset`], by their number.
const GAME_PRESETS: &[GamePreset] = &[
    GamePreset::Custom,
    GamePreset::Signature,
    GamePreset::Bass,
    GamePreset::BassAndTreble,
    GamePreset::Vocal,
];
/// Values of [`HeadsetSetting::MicPreset`], by their number.
const MIC_PRESETS: &[MicPreset] = &[
    MicPreset::Custom,
    MicPreset::Signature,
    MicPreset::Full,
    MicPreset::Clarity,
    MicPreset::Smooth,
];

/// A group of values that the headset sends together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Record {
    Status,
    Mic,
    Sound,
    Wheel,
    Button,
    GameEqualizer,
    MicEqualizer,
    /// The transmitter that answers.
    Hub,
    /// The other transmitters that the headset knows.
    Place2,
    Place3,
    Place4,
}

impl Record {
    /// Every record with a setting.
    pub(crate) const ALL: [Self; 8] = [
        Self::Status,
        Self::Mic,
        Self::Sound,
        Self::Wheel,
        Self::Button,
        Self::GameEqualizer,
        Self::MicEqualizer,
        Self::Hub,
    ];

    /// The records of the transmitters that do not answer.
    pub(crate) const OTHER_PLACES: [Self; 3] = [Self::Place2, Self::Place3, Self::Place4];

    /// Returns the name that a read request carries.
    pub(crate) const fn name(self) -> [u8; 3] {
        match self {
            Self::Status => *b"GSI",
            Self::Mic => *b"Mic",
            Self::Sound => *b"SAF",
            Self::Wheel => *b"Enc",
            Self::Button => *b"Btn",
            Self::GameEqualizer => *b"AQG",
            Self::MicEqualizer => *b"AQM",
            Self::Hub => *b"TX1",
            Self::Place2 => *b"TX2",
            Self::Place3 => *b"TX3",
            Self::Place4 => *b"TX4",
        }
    }
}

/// Returns every setting of the headset, in the order it is read.
pub(crate) fn setting_kinds() -> impl Iterator<Item = HeadsetSettingKind> {
    let bands = [Equalizer::Game, Equalizer::Mic]
        .into_iter()
        .flat_map(|equalizer| {
            Band::all().map(move |band| HeadsetSettingKind::EqualizerBand(equalizer, band))
        });
    let lights = [HubLight::First, HubLight::Second].map(HeadsetSettingKind::HubLight);
    PLAIN_KINDS.into_iter().chain(bands).chain(lights)
}

/// Returns the record and the key of a setting, or `None` if Turtle Beach
/// headsets do not have it.
pub(crate) fn address(kind: HeadsetSettingKind) -> Option<(Record, u16)> {
    Some(match kind {
        HeadsetSettingKind::AutoShutOff => (Record::Status, 0x280),
        HeadsetSettingKind::WakeOnMotion => (Record::Status, 0x2E0),
        HeadsetSettingKind::MicMuted => (Record::Mic, 0x600),
        HeadsetSettingKind::MicSensitivity => (Record::Mic, 0x610),
        HeadsetSettingKind::MicMonitoring => (Record::Mic, 0x620),
        HeadsetSettingKind::NoiseGate => (Record::Sound, 0x700),
        HeadsetSettingKind::NoiseGateLevel => (Record::Sound, 0x710),
        HeadsetSettingKind::HearingBoost => (Record::Sound, 0x720),
        HeadsetSettingKind::HearingBoostMode => (Record::Sound, 0x730),
        HeadsetSettingKind::HearingBoostLevel => (Record::Sound, 0x740),
        HeadsetSettingKind::NoiseCancellation => (Record::Sound, 0x750),
        HeadsetSettingKind::NoiseCancellationBalance => (Record::Sound, 0x760),
        HeadsetSettingKind::Wheel => (Record::Wheel, 0xA20),
        HeadsetSettingKind::Button => (Record::Button, 0xB20),
        HeadsetSettingKind::GamePreset => (Record::GameEqualizer, KEY_GAME_PRESET),
        HeadsetSettingKind::MicPreset => (Record::MicEqualizer, KEY_MIC_PRESET),
        HeadsetSettingKind::EqualizerBand(Equalizer::Game, band) => {
            (Record::GameEqualizer, band_key(KEY_GAME_PRESET, band))
        }
        HeadsetSettingKind::EqualizerBand(Equalizer::Mic, band) => {
            (Record::MicEqualizer, band_key(KEY_MIC_PRESET, band))
        }
        HeadsetSettingKind::HubLight(HubLight::First) => (Record::Hub, KEYS_HUB_LIGHT[0]),
        HeadsetSettingKind::HubLight(HubLight::Second) => (Record::Hub, KEYS_HUB_LIGHT[1]),
        HeadsetSettingKind::VolumeLimiter
        | HeadsetSettingKind::MuteLedBrightness
        | HeadsetSettingKind::BluetoothOnPowerUp
        | HeadsetSettingKind::BluetoothCallAttenuation => return None,
    })
}

/// Returns the key of a band: they follow the preset in steps of 0x10.
fn band_key(preset: u16, band: Band) -> u16 {
    preset + 0x10 * (u16::from(band.index()) + 1)
}

/// The bands of an equalizer.
pub(crate) const BAND_COUNT: usize = 10;

/// Returns the record that holds `equalizer`.
pub(crate) const fn equalizer_record(equalizer: Equalizer) -> Record {
    match equalizer {
        Equalizer::Game => Record::GameEqualizer,
        Equalizer::Mic => Record::MicEqualizer,
    }
}

/// Returns the key of the preset of `equalizer`.
pub(crate) const fn preset_key(equalizer: Equalizer) -> u16 {
    match equalizer {
        Equalizer::Game => KEY_GAME_PRESET,
        Equalizer::Mic => KEY_MIC_PRESET,
    }
}

/// Returns the keys of the bands of `equalizer`, from the lowest frequency.
pub(crate) fn band_keys(equalizer: Equalizer) -> impl Iterator<Item = u16> {
    Band::all().map(move |band| band_key(preset_key(equalizer), band))
}

/// Tells whether `number` stands for one of the five presets of the user's own that the
/// headset stores for each equalizer.
pub(crate) const fn is_own_preset(number: i16) -> bool {
    matches!(number, 16..=20)
}

/// Returns `gain` as the headset keeps it: in steps of 0.5 dB.
pub(crate) const fn rounded_gain(gain: i16) -> i16 {
    gain.saturating_add(2 * gain.signum()) / 5 * 5
}

/// Tells whether `key` is the preset or a band of `equalizer`.
pub(crate) fn is_key_of(equalizer: Equalizer, key: u16) -> bool {
    key == preset_key(equalizer) || band_keys(equalizer).any(|it| it == key)
}

/// Returns whether `equalizer` uses a curve that is no preset, and the gains of its
/// bands; `None` if one of the values is missing.
pub(crate) fn equalizer_in(
    equalizer: Equalizer,
    values: &BTreeMap<u16, i16>,
) -> Option<(bool, [i16; BAND_COUNT])> {
    let preset = values.get(&preset_key(equalizer))?;
    let gains: Option<Vec<i16>> = band_keys(equalizer)
        .map(|key| values.get(&key).copied())
        .collect();
    Some((*preset == 0, gains?.try_into().ok()?))
}

/// Returns `gains` as text to keep, in tenths of a decibel. [`parse_curve`] reads
/// it.
pub(crate) fn curve_text(gains: &[i16; BAND_COUNT]) -> String {
    gains.map(|gain| gain.to_string()).join(",")
}

/// Reads the gains from a text of [`curve_text`], or returns `None` if it is
/// damaged: another number of bands or a gain out of range.
pub(crate) fn parse_curve(text: &str) -> Option<[i16; BAND_COUNT]> {
    let range = i16::from(-MAX_GAIN)..=i16::from(MAX_GAIN);
    let gains: Option<Vec<i16>> = text
        .split(',')
        .map(|gain| gain.parse().ok().filter(|gain| range.contains(gain)))
        .collect();
    gains?.try_into().ok()
}

/// Returns the number that stands for the value of `setting`, or `None` if
/// the headset cannot be told that value.
pub(crate) fn encode_value(setting: HeadsetSetting) -> Option<i16> {
    match setting {
        HeadsetSetting::WakeOnMotion(on)
        | HeadsetSetting::NoiseGate(on)
        | HeadsetSetting::HearingBoost(on)
        | HeadsetSetting::NoiseCancellation(on) => Some(i16::from(on)),
        HeadsetSetting::MicSensitivity(level)
        | HeadsetSetting::MicMonitoring(level)
        | HeadsetSetting::NoiseGateLevel(level)
        | HeadsetSetting::HearingBoostLevel(level)
        | HeadsetSetting::NoiseCancellationBalance(level)
        | HeadsetSetting::HubLight { level, .. } => Some(i16::from(level.get())),
        HeadsetSetting::EqualizerBand { gain, .. } => (-MAX_GAIN..=MAX_GAIN)
            .contains(&gain.get())
            .then(|| i16::from(gain.get())),
        HeadsetSetting::AutoShutOff(value) => number_of(AUTO_SHUT_OFF, &value),
        HeadsetSetting::HearingBoostMode(value) => number_of(HEARING_BOOST_MODES, &value),
        HeadsetSetting::Wheel(value) => number_of(WHEEL_FUNCTIONS, &value).map(|number| number + 1),
        HeadsetSetting::Button(value) => number_of(BUTTON_FUNCTIONS, &value),
        // The headset chooses "custom" itself when a band is changed, and the
        // microphone is muted by moving it.
        HeadsetSetting::MicMuted(_)
        | HeadsetSetting::GamePreset(
            GamePreset::Custom | GamePreset::Flat | GamePreset::Smiley | GamePreset::Focus,
        )
        | HeadsetSetting::MicPreset(MicPreset::Custom | MicPreset::Flat | MicPreset::Balanced)
        | HeadsetSetting::VolumeLimiter(_)
        | HeadsetSetting::MuteLedBrightness(_)
        | HeadsetSetting::BluetoothOnPowerUp(_)
        | HeadsetSetting::BluetoothCallAttenuation(_) => None,
        HeadsetSetting::GamePreset(value) => number_of(GAME_PRESETS, &value),
        HeadsetSetting::MicPreset(value) => number_of(MIC_PRESETS, &value),
    }
}

/// Highest equalizer gain supported by the Stealth Pro II, in tenths of a
/// decibel (+9.0 dB).
pub(crate) const MAX_GAIN: i8 = 90;

/// Returns the setting of `kind` with the value that `number` stands for, or
/// `None` if the number is unknown.
pub(crate) fn decode_value(kind: HeadsetSettingKind, number: i16) -> Option<HeadsetSetting> {
    let on = || match number {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let level = || u8::try_from(number).ok().and_then(Level::new);
    Some(match kind {
        HeadsetSettingKind::AutoShutOff => {
            HeadsetSetting::AutoShutOff(value_of(AUTO_SHUT_OFF, number)?)
        }
        HeadsetSettingKind::WakeOnMotion => HeadsetSetting::WakeOnMotion(on()?),
        HeadsetSettingKind::MicMuted => HeadsetSetting::MicMuted(on()?),
        HeadsetSettingKind::MicSensitivity => HeadsetSetting::MicSensitivity(level()?),
        HeadsetSettingKind::MicMonitoring => HeadsetSetting::MicMonitoring(level()?),
        HeadsetSettingKind::NoiseGate => HeadsetSetting::NoiseGate(on()?),
        HeadsetSettingKind::NoiseGateLevel => HeadsetSetting::NoiseGateLevel(level()?),
        HeadsetSettingKind::HearingBoost => HeadsetSetting::HearingBoost(on()?),
        HeadsetSettingKind::HearingBoostMode => {
            HeadsetSetting::HearingBoostMode(value_of(HEARING_BOOST_MODES, number)?)
        }
        HeadsetSettingKind::HearingBoostLevel => HeadsetSetting::HearingBoostLevel(level()?),
        HeadsetSettingKind::NoiseCancellation => HeadsetSetting::NoiseCancellation(on()?),
        HeadsetSettingKind::NoiseCancellationBalance => {
            HeadsetSetting::NoiseCancellationBalance(level()?)
        }
        HeadsetSettingKind::Wheel => {
            HeadsetSetting::Wheel(value_of(WHEEL_FUNCTIONS, number.checked_sub(1)?)?)
        }
        HeadsetSettingKind::Button => HeadsetSetting::Button(value_of(BUTTON_FUNCTIONS, number)?),
        HeadsetSettingKind::GamePreset => {
            HeadsetSetting::GamePreset(value_of(GAME_PRESETS, number)?)
        }
        HeadsetSettingKind::MicPreset => HeadsetSetting::MicPreset(value_of(MIC_PRESETS, number)?),
        HeadsetSettingKind::EqualizerBand(equalizer, band) => HeadsetSetting::EqualizerBand {
            equalizer,
            band,
            gain: i8::try_from(number)
                .ok()
                .filter(|tenths| (-MAX_GAIN..=MAX_GAIN).contains(tenths))
                .and_then(Gain::new)?,
            frequency_hz: None,
        },
        HeadsetSettingKind::HubLight(light) => HeadsetSetting::HubLight {
            light,
            level: level()?,
        },
        HeadsetSettingKind::VolumeLimiter
        | HeadsetSettingKind::MuteLedBrightness
        | HeadsetSettingKind::BluetoothOnPowerUp
        | HeadsetSettingKind::BluetoothCallAttenuation => return None,
    })
}

/// Returns the position of `value` in a list of values.
fn number_of<V: PartialEq>(values: &[V], value: &V) -> Option<i16> {
    let position = values.iter().position(|known| known == value)?;
    i16::try_from(position).ok()
}

/// Returns the value at position `number` of a list of values.
fn value_of<V: Copy>(values: &[V], number: i16) -> Option<V> {
    values.get(usize::try_from(number).ok()?).copied()
}

/// Returns the numbers in the content of an answer or a notification, by
/// their key; empty if the content is broken.
///
/// Texts are left out: the headset uses them for names, also its own.
// {"OR":"Mic","KVP":{"600":"0","610":"100"}}, or "UP" with changed keys only
pub(crate) fn decode_values(content: &[u8]) -> Vec<(u16, i16)> {
    let pairs = pairs_in(content);
    let mut values: Vec<(u16, i16)> = pairs
        .iter()
        .filter_map(|(key, value)| Some((u16::from_str_radix(key, 16).ok()?, number_in(value)?)))
        .collect();
    // "400":{"info":[...],"control":["0","51","100"]}: the lights are the
    // second and the third value. The small transmitter sends them too, but has none.
    if let Some(place) = pairs.get(KEY_HUB)
        && matches!(place_in(place), Some(Place::Hub(_)))
        && let Some(control) = place.get("control")
    {
        for (position, key) in (1..).zip(KEYS_HUB_LIGHT) {
            values.extend(control.get(position).and_then(number_in).map(|n| (key, n)));
        }
    }
    values
}

/// What is at one of the places for transmitters that the headset knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The charging hub, and its spare battery if that is known.
    Hub(Option<SpareBattery>),
    /// Another transmitter, or none.
    Other,
}

/// Returns what the content of an answer or a notification tells of the transmitters, by the
/// key of their place. Nothing else of them is taken: they have addresses.
pub(crate) fn decode_places(content: &[u8]) -> Vec<(u16, Place)> {
    let pairs = pairs_in(content);
    let places = KEYS_PLACE.into_iter().filter_map(|key| {
        let place = pairs.get(&format!("{key:x}"))?;
        Some((key, place_in(place)?))
    });
    places.collect()
}

/// Returns the keys and their values in the content of a message.
fn pairs_in(content: &[u8]) -> Map<String, Value> {
    match serde_json::from_slice(content) {
        Ok(Value::Object(mut content)) => match content.remove("KVP") {
            Some(Value::Object(pairs)) => pairs,
            _ => Map::new(),
        },
        _ => Map::new(),
    }
}

/// Returns what is at a `place`, or `None` if it does not tell.
// the first value of "info" is "0" for an empty place, the fourth the spare battery, the
// seventh the product ID as hexadecimal digits
fn place_in(place: &Value) -> Option<Place> {
    let info = place.get("info")?.as_array()?;
    let id = info.get(6).and_then(Value::as_str);
    let is_empty = info.first().and_then(number_in) == Some(0);
    if is_empty || id.and_then(|id| u16::from_str_radix(id, 16).ok()) != Some(HUB_PRODUCT_ID) {
        return Some(Place::Other);
    }
    let battery = match info.get(3).and_then(number_in) {
        Some(NO_SPARE_BATTERY) => Some(SpareBattery::Empty),
        percent => {
            let percent = percent.and_then(|percent| u8::try_from(percent).ok());
            percent.and_then(Level::new).map(SpareBattery::Charge)
        }
    };
    Some(Place::Hub(battery))
}

/// Returns the number in a text value.
fn number_in(value: &Value) -> Option<i16> {
    value.as_str()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_kinds_have_different_keys() {
        let mut keys: Vec<u16> = setting_kinds()
            .map(|kind| address(kind).unwrap().1)
            .collect();
        keys.sort_unstable();
        let count = keys.len();
        keys.dedup();

        assert_eq!(count, 38);
        assert_eq!(keys.len(), count);
    }

    #[test]
    fn band_keys_match_the_notes() {
        let keys: Vec<u16> = Band::all()
            .map(|band| {
                address(HeadsetSettingKind::EqualizerBand(Equalizer::Mic, band))
                    .unwrap()
                    .1
            })
            .collect();

        assert_eq!(
            keys,
            [
                0x1320, 0x1330, 0x1340, 0x1350, 0x1360, 0x1370, 0x1380, 0x1390, 0x13A0, 0x13B0
            ]
        );
    }

    #[test]
    fn values_encoded_and_decoded_are_unchanged() {
        for kind in setting_kinds() {
            for number in -100..=110 {
                let Some(setting) = decode_value(kind, number) else {
                    continue;
                };
                let is_read_only = matches!(
                    setting,
                    HeadsetSetting::MicMuted(_)
                        | HeadsetSetting::GamePreset(GamePreset::Custom)
                        | HeadsetSetting::MicPreset(MicPreset::Custom)
                );

                assert_eq!(setting.kind(), kind);
                assert_eq!(
                    encode_value(setting),
                    (!is_read_only).then_some(number),
                    "{setting:?}"
                );
            }
        }
    }

    #[test]
    fn decode_value_of_unknown_number_is_none() {
        assert_eq!(decode_value(HeadsetSettingKind::Wheel, 0), None);
        assert_eq!(decode_value(HeadsetSettingKind::Wheel, 6), None);
        assert_eq!(decode_value(HeadsetSettingKind::AutoShutOff, 5), None);
        assert_eq!(decode_value(HeadsetSettingKind::NoiseGate, 2), None);
        assert_eq!(decode_value(HeadsetSettingKind::MicMonitoring, -1), None);
        assert_eq!(decode_value(HeadsetSettingKind::Wheel, i16::MIN), None);
    }

    #[test]
    fn decode_values_leaves_out_texts() {
        // capture: docs/protocols/captures/turtle-beach-stealth-pro-ii.md, Writes and notifications
        let content = br#"{"UP":"AQG","KVP":{"1210":"0","1220":"50","12c0":""}}"#;

        assert_eq!(decode_values(content), [(0x1210, 0), (0x1220, 50)]);
    }

    #[test]
    fn decode_values_reads_the_hub_lights_from_the_list() {
        // docs/protocols/turtle-beach.md, "Settings", with made-up `info`.
        let content = br#"{"OR":"TX1","KVP":{"400":{"info":["2","17","0","255","1","","2287"],"control":["0","51","100"]}}}"#;

        assert_eq!(decode_values(content), [(0x401, 51), (0x402, 100)]);
    }

    #[test]
    fn decode_places_tells_the_hub_and_its_spare_battery() {
        // docs/protocols/turtle-beach.md, "Several transmitters", with a made-up address.
        let place = |key: &str, battery: &str, id: &str| {
            let info = format!(r#"["1","17","02:00:00:00:00:01","{battery}","1","","{id}"]"#);
            format!(r#"{{"UP":"TX","KVP":{{"{key}":{{"info":{info},"control":["0","1","2"]}}}}}}"#)
        };
        let charge = |percent| Place::Hub(Level::new(percent).map(SpareBattery::Charge));

        for (key, battery, id, expected) in [
            ("400", "85", "2287", (0x400, charge(85))),
            ("420", "0", "2287", (0x420, charge(0))),
            (
                "460",
                "255",
                "2287",
                (0x460, Place::Hub(Some(SpareBattery::Empty))),
            ),
            ("440", "101", "2287", (0x440, Place::Hub(None))),
            ("440", "", "2287", (0x440, Place::Hub(None))),
            ("400", "0", "2288", (0x400, Place::Other)),
            ("420", "0", "", (0x420, Place::Other)),
        ] {
            let content = place(key, battery, id);
            assert_eq!(decode_places(content.as_bytes()), [expected], "{content}");
        }
        assert_eq!(
            decode_places(br#"{"UP":"TX1","KVP":{"400":{"control":[]}}}"#),
            []
        );
        let empty = br#"{"OR":"TX2","KVP":{"420":{"info":["0","17","","100","1","","2287"]}}}"#;
        assert_eq!(decode_places(empty), [(0x420, Place::Other)]);
        assert_eq!(decode_places(b"{"), []);
    }

    #[test]
    fn lights_are_taken_only_from_the_hub_that_answers() {
        let content = |key: &str, id: &str| {
            format!(
                r#"{{"OR":"TX1","KVP":{{"{key}":{{"info":["2","17","0","0","1","","{id}"],"control":["0","100","100"]}}}}}}"#
            )
        };

        assert_eq!(decode_values(content("400", "2288").as_bytes()), []);
        assert_eq!(decode_values(content("420", "2287").as_bytes()), []);
        assert_eq!(decode_values(content("400", "2287").as_bytes()).len(), 2);
        let short = br#"{"OR":"TX1","KVP":{"400":{"info":["2"],"control":["0","51","100"]}}}"#;
        assert_eq!(decode_values(short), []);
    }

    #[test]
    fn decode_values_of_broken_content_is_empty() {
        for content in [
            &b""[..],
            b"{",
            b"[]",
            b"{\"OR\":\"Mic\"}",
            b"{\"KVP\":\"1\"}",
        ] {
            assert_eq!(decode_values(content), [], "{content:?}");
        }
    }
}
