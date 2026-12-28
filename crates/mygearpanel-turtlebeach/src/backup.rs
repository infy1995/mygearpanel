//! What a backup of the headset holds: one block for each setting that can be written,
//! named after its key, with the number as two bytes.
//!
//! See `docs/protocols/turtle-beach.md`, "Backup".

use std::collections::BTreeMap;

use mygearpanel_core::{
    Backup, BackupContents, Equalizer, Error, HeadsetSettingKind, Result, Setting, SettingKind,
};

use crate::records::{
    Record, address, curve_text, decode_value, equalizer_in, is_own_preset, preset_key,
    rounded_gain, setting_kinds,
};

/// Returns the settings that a backup holds, in the order of the driver.
fn kinds() -> impl Iterator<Item = HeadsetSettingKind> {
    setting_kinds().filter(|kind| {
        !matches!(
            kind,
            // The headset only reports the first, and the second follows Windows.
            HeadsetSettingKind::MicMuted | HeadsetSettingKind::MicSensitivity
        )
    })
}

/// Tells whether `kind` belongs to an equalizer, of which nothing may be missing.
pub(crate) const fn is_of_equalizer(kind: HeadsetSettingKind) -> bool {
    matches!(
        kind,
        HeadsetSettingKind::GamePreset
            | HeadsetSettingKind::MicPreset
            | HeadsetSettingKind::EqualizerBand(..)
    )
}

/// Returns the settings in a backup with their keys.
fn keys() -> impl Iterator<Item = (HeadsetSettingKind, u16)> {
    kinds().filter_map(|kind| Some((kind, address(kind)?.1)))
}

/// Returns the settings that are missing in `values`, with their records. The lights of the
/// charging hub may be: it can be somewhere else.
pub(crate) fn missing_in(values: &BTreeMap<u16, i16>) -> Vec<(HeadsetSettingKind, Record)> {
    let missing = kinds().filter(|kind| !matches!(kind, HeadsetSettingKind::HubLight(_)));
    let missing = missing.filter_map(|kind| Some((kind, address(kind)?)));
    missing
        .filter(|(_, (_, key))| !values.contains_key(key))
        .map(|(kind, (record, _))| (kind, record))
        .collect()
}

/// Returns the blocks for a backup with `values`.
pub(crate) fn blocks_of(values: &BTreeMap<u16, i16>) -> Vec<(String, Vec<u8>)> {
    let blocks = keys().filter_map(|(_, key)| Some((key, values.get(&key)?)));
    blocks
        .map(|(key, value)| (format!("{key:x}"), value.to_be_bytes().to_vec()))
        .collect()
}

/// Returns what `backup` holds.
///
/// A curve that is no preset comes with its gains as the headset would round them, so that
/// it is the same once it is written.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if a block of an equalizer is missing, or if one is unknown or
/// damaged.
pub(crate) fn decode_backup(backup: &Backup) -> Result<BackupContents> {
    let mut values = BTreeMap::new();
    for (kind, key) in keys() {
        match backup.block(&format!("{key:x}")) {
            Some(&[high, low]) => {
                values.insert(key, i16::from_be_bytes([high, low]));
            }
            Some(_) => return Err(damaged("a block has another length")),
            None if is_of_equalizer(kind) => return Err(damaged("a block is missing")),
            None => {}
        }
    }
    if backup.names().count() != values.len() {
        return Err(damaged("a block is not known"));
    }
    let mut contents = BackupContents::default();
    for (kind, key) in keys() {
        let Some(&value) = values.get(&key) else {
            continue;
        };
        // They belong to the preset or to the curve.
        if matches!(kind, HeadsetSettingKind::EqualizerBand(..)) {
            continue;
        }
        let equalizer = Equalizer::ALL.into_iter().find(|it| preset_key(*it) == key);
        if let Some(equalizer) = equalizer
            && (value == 0 || is_own_preset(value))
        {
            match curve_in(equalizer, &values) {
                Some(curve) => contents.curves.push((equalizer, curve)),
                None => contents.unknown.push(SettingKind::Headset(kind)),
            }
            continue;
        }
        match decode_value(kind, value) {
            Some(setting) => contents.settings.push(Setting::Headset(setting)),
            None => contents.unknown.push(SettingKind::Headset(kind)),
        }
    }
    Ok(contents)
}

/// Returns the curve of `equalizer` in `values`, or `None` if a gain is out of range.
fn curve_in(equalizer: Equalizer, values: &BTreeMap<u16, i16>) -> Option<String> {
    let (_, gains) = equalizer_in(equalizer, values)?;
    let curve = curve_text(&gains.map(rounded_gain));
    crate::records::parse_curve(&curve).map(|_| curve)
}

fn damaged(reason: &str) -> Error {
    Error::Protocol {
        message: format!("the backup cannot be used: {reason}"),
    }
}
