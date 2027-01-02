//! What single keys do, alone and with Fn: the keyboard's two blocks of keys.
//!
//! Pure functions, no I/O. The byte layout and its sources are in
//! `docs/protocols/sonix.md`, "Keys" and "Key positions".

use std::collections::BTreeSet;

use mygearpanel_core::{
    Error, KeyChange, KeyLayer, KeyUsage, KeyWork, KeyWorkKind, KeyboardFunction, MacroId,
    MacroPlay, MediaKey, Modifiers, MouseAction, PartId, PlayCount, Result, StoredKeys,
    StoredKeysSpec, StoredMacro, StoredWork,
};

use crate::key_pairs::decode_key_pairs;
use crate::layout::{has_part, has_usage};
use crate::macros::ONIONITE_MACROS;
use crate::protocol::{Block, check_len};
use crate::records::{
    EMPTY, FUNCTION, MACRO, MEDIA, MOUSE, PLAIN, RESET, Record, macro_records, plain_record,
    records, set_record, without_macro_records,
};

/// What can be chosen for the keys of the ALU104 Onionite.
pub const ONIONITE_KEYS: StoredKeysSpec = StoredKeysSpec {
    kinds: &[
        KeyWorkKind::Press,
        KeyWorkKind::Macro,
        KeyWorkKind::Media,
        KeyWorkKind::Mouse,
        KeyWorkKind::Keyboard,
        KeyWorkKind::Nothing,
    ],
    functions: &[
        KeyboardFunction::Dimmer,
        KeyboardFunction::Brighter,
        KeyboardFunction::NextEffect,
        KeyboardFunction::NextColor,
        KeyboardFunction::Slower,
        KeyboardFunction::Faster,
        KeyboardFunction::LightOff,
        KeyboardFunction::ShowBattery,
        KeyboardFunction::Bluetooth1,
        KeyboardFunction::Bluetooth2,
        KeyboardFunction::Bluetooth3,
        KeyboardFunction::LockWindowsKey,
        KeyboardFunction::SwitchPairs,
    ],
    mouse: &[
        MouseAction::Left,
        MouseAction::Right,
        MouseAction::Middle,
        MouseAction::Back,
        MouseAction::Forward,
        MouseAction::WheelUp,
        MouseAction::WheelDown,
    ],
    has_fn_layer: true,
    fixed: &[
        (KeyLayer::Plain, FN),
        (KeyLayer::WithFn, FN),
        // F1 to F12.
        (KeyLayer::WithFn, PartId(0x3A)),
        (KeyLayer::WithFn, PartId(0x3B)),
        (KeyLayer::WithFn, PartId(0x3C)),
        (KeyLayer::WithFn, PartId(0x3D)),
        (KeyLayer::WithFn, PartId(0x3E)),
        (KeyLayer::WithFn, PartId(0x3F)),
        (KeyLayer::WithFn, PartId(0x40)),
        (KeyLayer::WithFn, PartId(0x41)),
        (KeyLayer::WithFn, PartId(0x42)),
        (KeyLayer::WithFn, PartId(0x43)),
        (KeyLayer::WithFn, PartId(0x44)),
        (KeyLayer::WithFn, PartId(0x45)),
    ],
    macros: Some(ONIONITE_MACROS),
};

/// The Fn key.
const FN: PartId = PartId(0xF0);
/// What the record of Fn holds in place of a usage.
const FN_USAGE: PartId = PartId(0xAF);
/// The Delete key, which resets the keyboard with Fn from the factory.
const DELETE: PartId = PartId(0x4C);

/// The record of a key that does nothing.
const NOTHING: Record = plain_record(PartId(0x00));

/// The keys above the number pad, which are media keys in both tables.
const MEDIA_KEYS: [(PartId, KeyWork); 4] = [
    (PartId(0xF1), KeyWork::Media(MediaKey::Calculator)),
    (PartId(0xF2), KeyWork::Media(MediaKey::Mute)),
    (PartId(0xF3), KeyWork::Media(MediaKey::VolumeDown)),
    (PartId(0xF4), KeyWork::Media(MediaKey::VolumeUp)),
];

/// The shortcuts with Fn in the factory table, but for the reset on Delete.
const FN_SHORTCUTS: [(PartId, KeyWork); 17] = [
    // 1, 2, 3 and 4.
    shortcut(0x1E, KeyboardFunction::Bluetooth1),
    shortcut(0x1F, KeyboardFunction::Bluetooth2),
    shortcut(0x20, KeyboardFunction::Bluetooth3),
    shortcut(0x21, KeyboardFunction::ConnectAgain),
    // P, S and B.
    shortcut(0x13, KeyboardFunction::OpenMakerPage),
    shortcut(0x16, KeyboardFunction::SwitchPairs),
    shortcut(0x05, KeyboardFunction::ShowBattery),
    // Right Shift and Enter.
    shortcut(0xE5, KeyboardFunction::NextEffect),
    shortcut(0x28, KeyboardFunction::NextColor),
    // Left Windows, left Alt and space.
    shortcut(0xE3, KeyboardFunction::LockWindowsKey),
    shortcut(0xE2, KeyboardFunction::LockCommandKey),
    shortcut(0x2C, KeyboardFunction::ShowBattery),
    // Left, down, up and right.
    shortcut(0x50, KeyboardFunction::Slower),
    shortcut(0x51, KeyboardFunction::Dimmer),
    shortcut(0x52, KeyboardFunction::Brighter),
    shortcut(0x4F, KeyboardFunction::Faster),
    // Print Screen.
    shortcut(0x46, KeyboardFunction::LightOff),
];

/// Returns the block that holds the keys of `layer`.
pub(crate) const fn block_of(layer: KeyLayer) -> Block {
    match layer {
        KeyLayer::Plain => Block::Keys,
        KeyLayer::WithFn => Block::FnKeys,
    }
}

/// Returns what every key does on `layer`, from the contents of its [block](block_of).
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `contents` is not the whole block.
pub(crate) fn decode_stored_keys(layer: KeyLayer, contents: &[u8]) -> Result<StoredKeys> {
    check_len(block_of(layer), contents)?;
    let mut keys = StoredKeys {
        works: records(contents)
            .map(|(key, record)| (key, decode_work(layer, key, record)))
            .collect(),
        defaults: default_works(layer).iter().copied().collect(),
        other_macros: other_macros(contents),
    };
    // Pairs are only in the table without Fn. The other one keeps such a record as one
    // that is not known.
    if layer == KeyLayer::Plain {
        let pairs = decode_key_pairs(contents)?;
        for pair in &pairs.pairs {
            keys.works
                .insert(pair.first, StoredWork::Paired(pair.second));
            keys.works
                .insert(pair.second, StoredWork::Paired(pair.first));
        }
        for half in &pairs.halves {
            keys.works
                .insert(half.key, StoredWork::Paired(half.partner));
        }
    }
    Ok(keys)
}

/// Returns the contents to write to the [block](block_of) of the layer of `change`,
/// when the keyboard has given `current`; they are the same if the key does what is
/// wanted already. Every other key stays. Returns `None` if the key does not do what
/// was seen any more.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `current` is not the whole block, or if the keyboard
/// does not have the key.
pub(crate) fn with_key_change(current: &[u8], change: &KeyChange) -> Result<Option<Vec<u8>>> {
    let KeyChange {
        layer,
        part,
        seen,
        wanted,
    } = *change;
    let keys = decode_stored_keys(layer, current)?;
    let now = keys.works.get(&part).ok_or_else(|| no_part(part))?;
    let record = match wanted {
        Some(work) => encode_work(work).ok_or_else(|| not_offered(work))?,
        None => default_record(layer, part),
    };
    let mut changed = current.to_vec();
    if *now == decode_work(layer, part, record) {
        return Ok(Some(changed));
    }
    // The default of a key can be named as a work too, but is read as the default.
    let seen = match seen {
        StoredWork::Set(work) => {
            encode_work(work).map_or(seen, |record| decode_work(layer, part, record))
        }
        _ => seen,
    };
    if *now != seen {
        return Ok(None);
    }
    set_record(&mut changed, part, record);
    Ok(Some(changed))
}

/// Checks that the keyboard can take `change`, whatever its keys do now.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if it does not have the key, if the key is fixed or was
/// seen as one of a pair, or if the work is not offered.
pub(crate) fn check_change(change: &KeyChange) -> Result<()> {
    let KeyChange {
        layer,
        part,
        seen,
        wanted,
    } = *change;
    if !has_part(part) {
        return Err(no_part(part));
    }
    if is_fixed(layer, part) {
        return Err(Error::Protocol {
            message: format!("part 0x{:02x} cannot be changed on {layer:?}", part.0),
        });
    }
    if matches!(seen, StoredWork::Paired(_)) {
        return Err(Error::Protocol {
            message: format!("part 0x{:02x} is in a pair", part.0),
        });
    }
    match wanted {
        Some(work) if !is_offered(work) => Err(not_offered(work)),
        _ => Ok(()),
    }
}

/// Returns the contents to write to the [block](block_of) of `layer` so that no record
/// names a macro any more, when the keyboard has given `current`: each gets the default of
/// its position, or "nothing" where this keyboard has no key.
pub(crate) fn without_macros(layer: KeyLayer, current: &[u8]) -> Vec<u8> {
    without_macro_records(current, |part| {
        part.map_or(NOTHING, |part| default_record(layer, part))
    })
}

/// Returns the macros that `contents` names in records which are not decoded as a macro of
/// a part: at a position without a key, or with a mode or count that is not known.
fn other_macros(contents: &[u8]) -> BTreeSet<MacroId> {
    let others = macro_records(contents)
        .filter(|(part, record)| part.is_none() || decode_key_work(*record).is_none());
    others.map(|(_, [_, number, ..])| MacroId(number)).collect()
}

/// Returns an entry of [`FN_SHORTCUTS`].
const fn shortcut(part: u8, function: KeyboardFunction) -> (PartId, KeyWork) {
    (PartId(part), KeyWork::Keyboard(function))
}

/// Returns the error for a part that the keyboard does not have.
fn no_part(part: PartId) -> Error {
    Error::Protocol {
        message: format!("the keyboard has no part 0x{:02x}", part.0),
    }
}

/// Returns the error for a work that the keyboard does not have or that cannot be chosen.
fn not_offered(work: KeyWork) -> Error {
    Error::Protocol {
        message: format!("this work cannot be chosen for a key: {work:?}"),
    }
}

/// Tells whether `work` is one that a change can ask for.
fn is_offered(work: KeyWork) -> bool {
    let is_kind_offered = ONIONITE_KEYS.kinds.contains(&work.kind());
    match work {
        // Without a key the record would be that of "nothing".
        KeyWork::Press { key, .. } => is_kind_offered && has_usage(PartId(key.0)),
        KeyWork::Keyboard(function) => {
            is_kind_offered && ONIONITE_KEYS.functions.contains(&function)
        }
        KeyWork::Macro(StoredMacro { id, .. }) => is_kind_offered && id.0 < ONIONITE_MACROS.count,
        KeyWork::Mouse(action) => is_kind_offered && ONIONITE_KEYS.mouse.contains(&action),
        KeyWork::Media(_) | KeyWork::Nothing => is_kind_offered,
    }
}

/// Returns what the keys do from the factory on `layer`, if that is more than typing
/// themselves; with Fn only the shortcuts.
const fn default_works(layer: KeyLayer) -> &'static [(PartId, KeyWork)] {
    match layer {
        KeyLayer::Plain => &MEDIA_KEYS,
        KeyLayer::WithFn => &FN_SHORTCUTS,
    }
}

/// Returns the record that makes `key` do what it does from the factory on `layer`. The
/// key with the reset gets the record that types itself.
pub(crate) fn default_record(layer: KeyLayer, key: PartId) -> Record {
    let mut works = default_works(layer).iter().chain(&MEDIA_KEYS);
    let work = works.find(|(part, _)| *part == key);
    // Each of them has a record, which a test checks.
    match work.and_then(|&(_, work)| encode_work(work)) {
        Some(record) => record,
        None if key == FN => plain_record(FN_USAGE),
        None => plain_record(key),
    }
}

/// Tells whether `record` makes `key` reset the keyboard on `layer`, as it does from the
/// factory. An empty record does it too.
pub(crate) fn is_factory_reset(layer: KeyLayer, key: PartId, record: Record) -> bool {
    let has_factory_reset = layer == KeyLayer::WithFn && key == DELETE;
    has_factory_reset && [EMPTY, RESET].contains(&record)
}

/// Tells whether what `key` does on `layer` is never changed.
pub(crate) fn is_fixed(layer: KeyLayer, key: PartId) -> bool {
    ONIONITE_KEYS.fixed.contains(&(layer, key))
}

/// Returns what `record`, at the position of `key` in the table of `layer`, says. A
/// record of a pair is not known here.
// an empty one: only zeros, what the key does from the factory
fn decode_work(layer: KeyLayer, key: PartId, record: Record) -> StoredWork {
    if record == RESET || is_factory_reset(layer, key, record) {
        StoredWork::Reset
    } else if record == EMPTY || record == default_record(layer, key) {
        StoredWork::Default
    } else {
        decode_key_work(record).map_or(StoredWork::Other(record), StoredWork::Set)
    }
}

/// Returns the work that `record` stands for, or `None` if it is not known.
// a key: [0] 0x02  [1] modifiers  [2] usage  [3] 0x00
// a media key: [0] 0x03  [1..3] consumer usage (little endian)  [3] 0x00
// the mouse: [0] 0x01  [1..3] see `mouse_bytes`  [3] 0x00
// a function: [0] 0x0d  [1] 0x00  [2] 0x00  [3] code
// a macro: [0] 0x06  [1] number  [2..4] see `play_bytes`
fn decode_key_work(record: Record) -> Option<KeyWork> {
    match record {
        [PLAIN, 0x00, 0x00, 0x00] => Some(KeyWork::Nothing),
        // Another usage than one of this keyboard could be shown, but not chosen again.
        [PLAIN, bits, usage, 0x00] if has_usage(PartId(usage)) => Some(KeyWork::Press {
            modifiers: Modifiers::from_bits(bits)?,
            key: KeyUsage(usage),
        }),
        [MEDIA, low, high, 0x00] => {
            let usage = u16::from_le_bytes([low, high]);
            let mut keys = MediaKey::ALL.into_iter();
            keys.find(|&key| consumer_usage(key) == usage)
                .map(KeyWork::Media)
        }
        [MOUSE, kind, value, 0x00] => {
            let mut actions = MouseAction::ALL.into_iter();
            actions
                .find(|&action| mouse_bytes(action) == Some([kind, value]))
                .map(KeyWork::Mouse)
        }
        [FUNCTION, 0x00, 0x00, code] => function_of(code).map(KeyWork::Keyboard),
        [MACRO, number, mode, count] => Some(KeyWork::Macro(StoredMacro {
            id: MacroId(number),
            play: play_of([mode, count])?,
        })),
        _ => None,
    }
}

/// Returns the record of a key that does `work`, or `None` if the keyboard cannot do it.
// a key: [0] 0x02  [1] modifiers  [2] usage  [3] 0x00
// a media key: [0] 0x03  [1..3] consumer usage (little endian)  [3] 0x00
// the mouse: [0] 0x01  [1..3] see `mouse_bytes`  [3] 0x00
// a function: [0] 0x0d  [1] 0x00  [2] 0x00  [3] code
// a macro: [0] 0x06  [1] number  [2..4] see `play_bytes`
// nothing: [0] 0x02  [1..4] 0x00
const fn encode_work(work: KeyWork) -> Option<Record> {
    Some(match work {
        KeyWork::Press { modifiers, key } => [PLAIN, modifiers.as_bits(), key.0, 0x00],
        KeyWork::Media(key) => {
            let [low, high] = consumer_usage(key).to_le_bytes();
            [MEDIA, low, high, 0x00]
        }
        KeyWork::Mouse(action) => match mouse_bytes(action) {
            Some([kind, value]) => [MOUSE, kind, value, 0x00],
            None => return None,
        },
        KeyWork::Keyboard(function) => match code_of(function) {
            Some(code) => [FUNCTION, 0x00, 0x00, code],
            None => return None,
        },
        KeyWork::Macro(StoredMacro { id, play }) => {
            let [mode, count] = play_bytes(play);
            [MACRO, id.0, mode, count]
        }
        KeyWork::Nothing => NOTHING,
    })
}

/// Returns how a macro is played, or `None` if the bytes are not those of [`play_bytes`].
// [0] 0x00 once, 0x01 several times, 0x02 until pressed again  [1] how many times
fn play_of(bytes: [u8; 2]) -> Option<MacroPlay> {
    match bytes {
        [0x00, 0x00] => Some(MacroPlay::Once),
        [0x01, count] => PlayCount::new(count).map(MacroPlay::Times),
        [0x02, 0x00] => Some(MacroPlay::UntilPressed),
        _ => None,
    }
}

/// Returns the two bytes that tell in the record of a macro how it is played.
// [0] 0x00 once, 0x01 several times, 0x02 until pressed again  [1] how many times
const fn play_bytes(play: MacroPlay) -> [u8; 2] {
    match play {
        MacroPlay::Once => [0x00, 0x00],
        MacroPlay::Times(count) => [0x01, count.get()],
        MacroPlay::UntilPressed => [0x02, 0x00],
    }
}

/// Returns the usage of `key` on the consumer page.
const fn consumer_usage(key: MediaKey) -> u16 {
    match key {
        MediaKey::NextTrack => 0x00B5,
        MediaKey::PreviousTrack => 0x00B6,
        MediaKey::PlayPause => 0x00CD,
        MediaKey::Mute => 0x00E2,
        MediaKey::VolumeUp => 0x00E9,
        MediaKey::VolumeDown => 0x00EA,
        MediaKey::Calculator => 0x0192,
    }
}

/// Returns the two bytes that name `action` in the record of the mouse, or `None` if the
/// keyboard does not have it.
// [0] 0x01 a button, 0x03 the wheel  [1] bit of the button, or direction
const fn mouse_bytes(action: MouseAction) -> Option<[u8; 2]> {
    Some(match action {
        MouseAction::Left => [0x01, 0x01],
        MouseAction::Right => [0x01, 0x02],
        MouseAction::Middle => [0x01, 0x04],
        MouseAction::Back => [0x01, 0x08],
        MouseAction::Forward => [0x01, 0x10],
        MouseAction::WheelUp => [0x03, 0x01],
        MouseAction::WheelDown => [0x03, 0xFF],
        MouseAction::WheelLeft | MouseAction::WheelRight | MouseAction::DoubleClick => {
            return None;
        }
    })
}

/// Returns the function with `code`, or `None` if it is not known.
const fn function_of(code: u8) -> Option<KeyboardFunction> {
    Some(match code {
        0x02 => KeyboardFunction::Bluetooth1,
        0x03 => KeyboardFunction::Bluetooth2,
        0x04 => KeyboardFunction::Bluetooth3,
        0x05 => KeyboardFunction::ConnectAgain,
        0x07 => KeyboardFunction::ShowBattery,
        0x0B => KeyboardFunction::NextEffect,
        0x0C => KeyboardFunction::NextColor,
        0x0D => KeyboardFunction::Brighter,
        0x0E => KeyboardFunction::Dimmer,
        0x0F => KeyboardFunction::Faster,
        0x10 => KeyboardFunction::Slower,
        0x11 => KeyboardFunction::LightOff,
        0x16 => KeyboardFunction::LockWindowsKey,
        0x4B => KeyboardFunction::OpenMakerPage,
        0x66 => KeyboardFunction::SwitchPairs,
        0x9E => KeyboardFunction::LockCommandKey,
        _ => return None,
    })
}

/// Returns the code of `function`, or `None` if the keyboard does not have it.
const fn code_of(function: KeyboardFunction) -> Option<u8> {
    Some(match function {
        KeyboardFunction::Bluetooth1 => 0x02,
        KeyboardFunction::Bluetooth2 => 0x03,
        KeyboardFunction::Bluetooth3 => 0x04,
        KeyboardFunction::ConnectAgain => 0x05,
        KeyboardFunction::ShowBattery => 0x07,
        KeyboardFunction::NextEffect => 0x0B,
        KeyboardFunction::NextColor => 0x0C,
        KeyboardFunction::Brighter => 0x0D,
        KeyboardFunction::Dimmer => 0x0E,
        KeyboardFunction::Faster => 0x0F,
        KeyboardFunction::Slower => 0x10,
        KeyboardFunction::LightOff => 0x11,
        KeyboardFunction::LockWindowsKey => 0x16,
        KeyboardFunction::OpenMakerPage => 0x4B,
        KeyboardFunction::SwitchPairs => 0x66,
        KeyboardFunction::LockCommandKey => 0x9E,
        KeyboardFunction::ShortcutLock | KeyboardFunction::NextProfile => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captured;
    use crate::layout::{ALU104_LAYOUT, part_at};
    use crate::records::check_no_new_reset;

    const LAYERS: [KeyLayer; 2] = [KeyLayer::Plain, KeyLayer::WithFn];
    const A: PartId = PartId(0x04);
    const D: PartId = PartId(0x07);
    const G: PartId = PartId(0x0A);
    const S: PartId = PartId(0x16);
    const FOUR: PartId = PartId(0x21);
    const F1: PartId = PartId(0x3A);
    const MUTE: PartId = PartId(0xF2);

    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Other work on keys,
    // receiver, and Keys with Fn, whole table, receiver
    const OFFERED: [([u8; 4], KeyWork); 28] = [
        (
            [0x03, 0xCD, 0x00, 0x00],
            KeyWork::Media(MediaKey::PlayPause),
        ),
        (
            [0x03, 0xB6, 0x00, 0x00],
            KeyWork::Media(MediaKey::PreviousTrack),
        ),
        (
            [0x03, 0xB5, 0x00, 0x00],
            KeyWork::Media(MediaKey::NextTrack),
        ),
        ([0x03, 0xE2, 0x00, 0x00], KeyWork::Media(MediaKey::Mute)),
        ([0x03, 0xE9, 0x00, 0x00], KeyWork::Media(MediaKey::VolumeUp)),
        (
            [0x03, 0xEA, 0x00, 0x00],
            KeyWork::Media(MediaKey::VolumeDown),
        ),
        (
            [0x03, 0x92, 0x01, 0x00],
            KeyWork::Media(MediaKey::Calculator),
        ),
        ([0x01, 0x01, 0x01, 0x00], KeyWork::Mouse(MouseAction::Left)),
        ([0x01, 0x01, 0x02, 0x00], KeyWork::Mouse(MouseAction::Right)),
        (
            [0x01, 0x01, 0x04, 0x00],
            KeyWork::Mouse(MouseAction::Middle),
        ),
        ([0x01, 0x01, 0x08, 0x00], KeyWork::Mouse(MouseAction::Back)),
        (
            [0x01, 0x01, 0x10, 0x00],
            KeyWork::Mouse(MouseAction::Forward),
        ),
        (
            [0x01, 0x03, 0x01, 0x00],
            KeyWork::Mouse(MouseAction::WheelUp),
        ),
        (
            [0x01, 0x03, 0xFF, 0x00],
            KeyWork::Mouse(MouseAction::WheelDown),
        ),
        ([0x02, 0x00, 0x00, 0x00], KeyWork::Nothing),
        (
            [0x0D, 0x00, 0x00, 0x02],
            KeyWork::Keyboard(KeyboardFunction::Bluetooth1),
        ),
        (
            [0x0D, 0x00, 0x00, 0x03],
            KeyWork::Keyboard(KeyboardFunction::Bluetooth2),
        ),
        (
            [0x0D, 0x00, 0x00, 0x04],
            KeyWork::Keyboard(KeyboardFunction::Bluetooth3),
        ),
        (
            [0x0D, 0x00, 0x00, 0x07],
            KeyWork::Keyboard(KeyboardFunction::ShowBattery),
        ),
        (
            [0x0D, 0x00, 0x00, 0x0B],
            KeyWork::Keyboard(KeyboardFunction::NextEffect),
        ),
        (
            [0x0D, 0x00, 0x00, 0x0C],
            KeyWork::Keyboard(KeyboardFunction::NextColor),
        ),
        (
            [0x0D, 0x00, 0x00, 0x0D],
            KeyWork::Keyboard(KeyboardFunction::Brighter),
        ),
        (
            [0x0D, 0x00, 0x00, 0x0E],
            KeyWork::Keyboard(KeyboardFunction::Dimmer),
        ),
        (
            [0x0D, 0x00, 0x00, 0x0F],
            KeyWork::Keyboard(KeyboardFunction::Faster),
        ),
        (
            [0x0D, 0x00, 0x00, 0x10],
            KeyWork::Keyboard(KeyboardFunction::Slower),
        ),
        (
            [0x0D, 0x00, 0x00, 0x11],
            KeyWork::Keyboard(KeyboardFunction::LightOff),
        ),
        (
            [0x0D, 0x00, 0x00, 0x16],
            KeyWork::Keyboard(KeyboardFunction::LockWindowsKey),
        ),
        (
            [0x0D, 0x00, 0x00, 0x66],
            KeyWork::Keyboard(KeyboardFunction::SwitchPairs),
        ),
    ];

    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Keys with Fn, whole
    // table, receiver
    const NOT_OFFERED: [([u8; 4], KeyWork); 3] = [
        (
            [0x0D, 0x00, 0x00, 0x05],
            KeyWork::Keyboard(KeyboardFunction::ConnectAgain),
        ),
        (
            [0x0D, 0x00, 0x00, 0x4B],
            KeyWork::Keyboard(KeyboardFunction::OpenMakerPage),
        ),
        (
            [0x0D, 0x00, 0x00, 0x9E],
            KeyWork::Keyboard(KeyboardFunction::LockCommandKey),
        ),
    ];

    /// Returns the captured table of `layer`.
    fn captured_table(layer: KeyLayer) -> Vec<u8> {
        match layer {
            KeyLayer::Plain => captured::keys(),
            KeyLayer::WithFn => captured::fn_keys(),
        }
    }

    /// Returns the captured table of `layer` with other records for some keys.
    fn table(layer: KeyLayer, records: &[(PartId, [u8; 4])]) -> Vec<u8> {
        let mut table = captured_table(layer);
        for &(key, record) in records {
            set_record(&mut table, key, record);
        }
        table
    }

    /// Returns what `key` does when its record in the captured table is `record`.
    fn work_of(layer: KeyLayer, key: PartId, record: [u8; 4]) -> StoredWork {
        let keys = decode_stored_keys(layer, &table(layer, &[(key, record)])).unwrap();
        keys.works[&key]
    }

    /// Returns every part of the keyboard.
    fn parts() -> impl Iterator<Item = PartId> {
        ALU104_LAYOUT.parts().map(|part| part.id)
    }

    const fn press(modifiers: Modifiers, key: PartId) -> KeyWork {
        KeyWork::Press {
            modifiers,
            key: KeyUsage(key.0),
        }
    }

    const fn change(
        layer: KeyLayer,
        part: PartId,
        seen: StoredWork,
        wanted: Option<KeyWork>,
    ) -> KeyChange {
        KeyChange {
            layer,
            part,
            seen,
            wanted,
        }
    }

    #[test]
    fn keys_of_the_capture_are_default_but_for_the_pair() {
        let keys = decode_stored_keys(KeyLayer::Plain, &captured::keys()).unwrap();

        assert_eq!(keys.works.len(), 108);
        for part in parts() {
            let expected = match part {
                A => StoredWork::Paired(D),
                D => StoredWork::Paired(A),
                _ => StoredWork::Default,
            };
            assert_eq!(keys.works[&part], expected, "{part:?}");
        }
        assert!(
            keys.defaults
                .keys()
                .eq(&(0xF1..=0xF4).map(PartId).collect::<Vec<_>>())
        );
        assert_eq!(keys.defaults[&MUTE], KeyWork::Media(MediaKey::Mute));
    }

    #[test]
    fn fn_layer_of_the_capture_is_default_but_for_the_reset() {
        let keys = decode_stored_keys(KeyLayer::WithFn, &captured::fn_keys()).unwrap();

        assert_eq!(keys.works.len(), 108);
        for part in parts() {
            let expected = if part == DELETE {
                StoredWork::Reset
            } else {
                StoredWork::Default
            };
            assert_eq!(keys.works[&part], expected, "{part:?}");
        }
    }

    #[test]
    fn fn_shortcuts_are_all_functions_of_the_capture() {
        let functions: Vec<_> = records(&captured::fn_keys())
            .filter(|(key, record)| record[0] == FUNCTION && *key != DELETE)
            .collect();

        let keys = decode_stored_keys(KeyLayer::WithFn, &captured::fn_keys()).unwrap();

        assert_eq!(functions.len(), keys.defaults.len());
        for (key, record) in functions {
            assert_eq!(encode_work(keys.defaults[&key]), Some(record), "{key:?}");
        }
    }

    #[test]
    fn default_records_are_those_of_the_capture() {
        // The factory table with Fn is the captured one. Without Fn, A and D were a pair.
        for layer in LAYERS {
            for (key, record) in records(&captured_table(layer)) {
                let is_changed = match layer {
                    KeyLayer::Plain => [A, D].contains(&key),
                    KeyLayer::WithFn => key == DELETE,
                };
                let expected = if is_changed {
                    plain_record(key)
                } else {
                    record
                };
                assert_eq!(default_record(layer, key), expected, "{layer:?} {key:?}");
            }
        }
    }

    #[test]
    fn every_offered_work_matches_the_capture_both_ways() {
        for (record, work) in OFFERED {
            for layer in LAYERS {
                let change = change(layer, G, StoredWork::Default, Some(work));

                let changed = with_key_change(&captured_table(layer), &change).unwrap();

                assert!(check_change(&change).is_ok(), "{record:02x?}");
                assert_eq!(changed, Some(table(layer, &[(G, record)])));
                assert_eq!(work_of(layer, G, record), StoredWork::Set(work));
            }
        }
        let functions = OFFERED.iter().filter_map(|(_, work)| match work {
            KeyWork::Keyboard(function) => Some(*function),
            _ => None,
        });
        assert!(
            functions
                .clone()
                .all(|it| ONIONITE_KEYS.functions.contains(&it))
        );
        assert_eq!(functions.count(), ONIONITE_KEYS.functions.len());
    }

    #[test]
    fn shortcut_has_a_bit_for_each_modifier() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Other work on keys,
        // receiver: with F13, which this keyboard does not have, so here with S
        let three = Modifiers::CTRL
            .toggled(Modifiers::SHIFT)
            .toggled(Modifiers::ALT);
        for (captured, modifiers) in [
            ([0x02, 0x01, 0x68, 0x00], Modifiers::CTRL),
            ([0x02, 0x02, 0x68, 0x00], Modifiers::SHIFT),
            ([0x02, 0x04, 0x68, 0x00], Modifiers::ALT),
            ([0x02, 0x08, 0x68, 0x00], Modifiers::WIN),
            ([0x02, 0x07, 0x68, 0x00], three),
        ] {
            let [kind, bits, _, end] = captured;
            let record = [kind, bits, S.0, end];

            assert_eq!(encode_work(press(modifiers, S)), Some(record));
            for layer in LAYERS {
                let work = StoredWork::Set(press(modifiers, S));
                assert_eq!(work_of(layer, G, record), work, "{record:02x?}");
                assert_eq!(work_of(layer, G, captured), StoredWork::Other(captured));
            }
        }
    }

    #[test]
    fn functions_that_are_not_offered_are_named_and_only_come_back_as_a_default() {
        for (record, work) in NOT_OFFERED {
            let keys = decode_stored_keys(KeyLayer::WithFn, &captured::fn_keys()).unwrap();
            let mut defaults = keys.defaults.iter();
            let (&own, _) = defaults.find(|(_, it)| **it == work).unwrap();
            let replaced = table(KeyLayer::WithFn, &[(own, [0x02, 0x00, 0x00, 0x00])]);
            let seen = StoredWork::Set(KeyWork::Nothing);

            let chosen = check_change(&change(KeyLayer::WithFn, own, seen, Some(work)));
            let back = change(KeyLayer::WithFn, own, seen, None);
            let changed = with_key_change(&replaced, &back).unwrap();

            assert_eq!(work_of(KeyLayer::Plain, G, record), StoredWork::Set(work));
            assert!(matches!(chosen, Err(Error::Protocol { .. })));
            assert!(check_change(&back).is_ok());
            assert_eq!(changed, Some(captured::fn_keys()));
        }
    }

    /// What the keyboard cannot do as a mouse.
    const WITHOUT_A_CODE: [MouseAction; 3] = [
        MouseAction::WheelLeft,
        MouseAction::WheelRight,
        MouseAction::DoubleClick,
    ];

    #[test]
    fn work_without_a_code_is_refused_and_writes_nothing() {
        let without: Vec<KeyWork> = [
            KeyboardFunction::ShortcutLock,
            KeyboardFunction::NextProfile,
        ]
        .map(KeyWork::Keyboard)
        .into_iter()
        .chain(WITHOUT_A_CODE.map(KeyWork::Mouse))
        .collect();
        for layer in LAYERS {
            let current = captured_table(layer);
            for work in &without {
                let wanted = change(layer, G, StoredWork::Default, Some(*work));
                let seen = change(layer, G, StoredWork::Set(*work), Some(KeyWork::Nothing));

                let refused = check_change(&wanted).unwrap_err();
                let changed = with_key_change(&current, &wanted).unwrap_err();

                assert_eq!(changed.to_string(), refused.to_string());
                assert_eq!(with_key_change(&current, &seen).unwrap(), None);
            }
        }
        let others = KeyboardFunction::ALL.map(KeyWork::Keyboard);
        let others = others.iter().filter(|work| !without.contains(work));
        assert!(others.clone().all(|&work| encode_work(work).is_some()));
    }

    #[test]
    fn onionite_offers_no_action_without_a_code() {
        for action in MouseAction::ALL {
            let has_code = encode_work(KeyWork::Mouse(action)).is_some();

            assert_eq!(has_code, !WITHOUT_A_CODE.contains(&action), "{action:?}");
            assert_eq!(ONIONITE_KEYS.mouse.contains(&action), has_code);
        }
    }

    #[test]
    fn every_default_has_a_record() {
        for layer in LAYERS {
            for &(part, work) in default_works(layer) {
                let record = encode_work(work);

                assert_eq!(record, Some(default_record(layer, part)), "{part:?}");
            }
        }
    }

    #[test]
    fn records_that_are_not_known_keep_their_bytes() {
        for record in [
            // An unknown kind, code, media key and button, and "nothing" of another
            // keyboard.
            [0x07, 0x01, 0x02, 0x03],
            [0x0D, 0x00, 0x00, 0x06],
            [0x0D, 0x00, 0x01, 0x07],
            [0x03, 0x23, 0x02, 0x00],
            [0x03, 0xE2, 0x00, 0x01],
            [0x01, 0x01, 0x03, 0x00],
            [0x01, 0x03, 0x01, 0x01],
            [0x05, 0x03, 0x00, 0x00],
            // Right Ctrl, a modifier without a key, a usage of no key, and more behind it.
            [0x02, 0x10, 0x16, 0x00],
            [0x02, 0x01, 0x00, 0x00],
            [0x02, 0x00, 0xE7, 0x00],
            [0x02, 0x00, 0x16, 0x01],
            // A macro to be played once by a count or in an unknown way, and a pair that does
            // not name the key.
            [0x06, 0x01, 0x01, 0x01],
            [0x06, 0x01, 0x00, 0x01],
            [0x06, 0x01, 0x03, 0x00],
            [0x0B, 0x03, 0x04, 0x07],
        ] {
            for layer in LAYERS {
                let other = StoredWork::Other(record);
                assert_eq!(work_of(layer, G, record), other, "{record:02x?}");

                // It is replaced only when just these bytes were seen.
                let stored = table(layer, &[(G, record)]);
                let mut differing = record;
                differing[2] ^= 0x80;
                let unseen = [StoredWork::Default, StoredWork::Other(differing)];
                for seen in unseen {
                    let nothing = change(layer, G, seen, Some(KeyWork::Nothing));
                    assert_eq!(with_key_change(&stored, &nothing).unwrap(), None);
                }
                let default = change(layer, G, other, None);
                let changed = with_key_change(&stored, &default).unwrap();
                assert_eq!(changed, Some(captured_table(layer)));
            }
        }
    }

    #[test]
    fn macro_records_match_the_capture_both_ways() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing macros,
        // receiver
        let three = PlayCount::new(3).unwrap();
        for (record, id, play) in [
            ([0x06, 0x00, 0x00, 0x00], 0, MacroPlay::Once),
            ([0x06, 0x01, 0x01, 0x03], 1, MacroPlay::Times(three)),
            ([0x06, 0x02, 0x02, 0x00], 2, MacroPlay::UntilPressed),
        ] {
            let id = MacroId(id);
            let work = KeyWork::Macro(StoredMacro { id, play });
            for layer in LAYERS {
                let change = change(layer, G, StoredWork::Default, Some(work));
                let changed = with_key_change(&captured_table(layer), &change).unwrap();
                let keys = decode_stored_keys(layer, &table(layer, &[(G, record)])).unwrap();

                assert!(check_change(&change).is_ok());
                assert_eq!(changed, Some(table(layer, &[(G, record)])));
                assert_eq!(keys.works[&G], StoredWork::Set(work));
                assert_eq!(keys.other_macros, BTreeSet::new());
            }
        }
        let no_number = KeyWork::Macro(StoredMacro {
            id: MacroId(100),
            play: MacroPlay::Once,
        });
        let change = change(KeyLayer::Plain, G, StoredWork::Default, Some(no_number));
        assert!(matches!(check_change(&change), Err(Error::Protocol { .. })));
    }

    #[test]
    fn macros_that_no_shown_work_names_are_told_apart() {
        for layer in LAYERS {
            // An unknown mode on G; positions without a key, in the middle and at the end.
            let mut contents = table(layer, &[(G, [0x06, 0x07, 0x09, 0x00])]);
            for (position, number) in [(97, 8), (127, 200)] {
                contents[position * 4..][..4].copy_from_slice(&[0x06, number, 0x00, 0x00]);
            }

            let keys = decode_stored_keys(layer, &contents).unwrap();

            let numbers = [MacroId(7), MacroId(8), MacroId(200)];
            assert_eq!(keys.other_macros, numbers.into());
        }
    }

    #[test]
    fn without_macros_every_position_has_its_default_and_no_reset() {
        for layer in LAYERS {
            let captured = captured_table(layer);
            for position in 0..128 {
                let mut current = captured.clone();
                current[position * 4..][..4].copy_from_slice(&[0x06, 0x05, 0x09, 0x01]);

                let cleaned = without_macros(layer, &current);

                assert!(check_no_new_reset(&current, &cleaned).is_ok());
                assert_eq!(macro_records(&cleaned).count(), 0);
                let part = part_at(u8::try_from(position).unwrap());
                let expected = part.map_or([0x02, 0, 0, 0], |part| default_record(layer, part));
                assert_eq!(cleaned[position * 4..][..4], expected, "{position}");
                // Every other record stays.
                let mut rest = cleaned.clone();
                rest[position * 4..][..4].copy_from_slice(&captured[position * 4..][..4]);
                assert_eq!(rest, captured);
            }
        }
    }

    #[test]
    fn a_pair_is_only_known_without_fn() {
        let record = [0x0B, 0x03, 0x04, 0x07];
        let stored = table(KeyLayer::WithFn, &[(A, record), (D, record)]);

        let keys = decode_stored_keys(KeyLayer::WithFn, &stored).unwrap();

        assert_eq!(keys.works[&A], StoredWork::Other(record));
        assert_eq!(keys.works[&D], StoredWork::Other(record));
    }

    #[test]
    fn half_of_a_pair_is_paired_and_its_other_key_is_not() {
        let stored = table(KeyLayer::Plain, &[(D, [0x02, 0x00, 0x07, 0x00])]);

        let keys = decode_stored_keys(KeyLayer::Plain, &stored).unwrap();

        assert_eq!(keys.works[&A], StoredWork::Paired(D));
        assert_eq!(keys.works[&D], StoredWork::Default);
    }

    #[test]
    fn an_empty_record_is_the_default_but_the_reset_on_del_with_fn() {
        for layer in LAYERS {
            for part in parts() {
                let is_reset = layer == KeyLayer::WithFn && part == DELETE;
                let expected = if is_reset {
                    StoredWork::Reset
                } else {
                    StoredWork::Default
                };
                let work = work_of(layer, part, [0x00; 4]);
                assert_eq!(work, expected, "{layer:?} {part:?}");
            }
        }
    }

    #[test]
    fn the_record_of_the_reset_is_the_reset_on_every_key() {
        for layer in LAYERS {
            for part in parts() {
                let work = work_of(layer, part, [0x0D, 0x00, 0x00, 0x01]);

                assert_eq!(work, StoredWork::Reset, "{layer:?} {part:?}");
            }
        }
    }

    #[test]
    fn the_reset_is_never_written() {
        // No work of any kind gives such a record, not even one that is refused.
        for bits in 0..=0x0F {
            for usage in 0..=u8::MAX {
                let work = press(Modifiers::from_bits(bits).unwrap(), PartId(usage));
                assert!(![EMPTY, RESET].contains(&encode_work(work).unwrap()));
            }
        }
        let works = OFFERED.iter().chain(&NOT_OFFERED);
        for &(_, work) in works {
            assert!(![EMPTY, RESET].contains(&encode_work(work).unwrap()));
        }
        // And no change does, for any key, whatever it holds.
        let all = [
            None,
            Some(press(Modifiers::NONE, PartId(0x00))),
            Some(KeyWork::Media(MediaKey::Mute)),
            Some(KeyWork::Mouse(MouseAction::Left)),
            Some(KeyWork::Keyboard(KeyboardFunction::Bluetooth1)),
            Some(KeyWork::Nothing),
        ];
        for layer in LAYERS {
            for part in parts() {
                for before in [EMPTY, RESET, [0x06, 0x01, 0x01, 0x01], plain_record(part)] {
                    let current = table(layer, &[(part, before)]);
                    let seen = work_of(layer, part, before);
                    for wanted in all {
                        let change = change(layer, part, seen, wanted);

                        let changed = with_key_change(&current, &change).unwrap().unwrap();

                        assert!(check_no_new_reset(&current, &changed).is_ok());
                        let (old, new) = (records(&current), records(&changed));
                        let different: Vec<_> =
                            old.zip(new).filter(|(old, new)| old != new).collect();
                        assert!(different.len() <= 1, "{change:?}");
                        for (_, (key, record)) in different {
                            assert_eq!(key, part);
                            assert!(![EMPTY, RESET].contains(&record), "{change:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn del_with_fn_becomes_a_plain_key_which_is_its_default_then() {
        for reset in [[0x0D, 0x00, 0x00, 0x01], [0x00; 4]] {
            let current = table(KeyLayer::WithFn, &[(DELETE, reset)]);
            let off = change(KeyLayer::WithFn, DELETE, StoredWork::Reset, None);

            let changed = with_key_change(&current, &off).unwrap().unwrap();

            let plain = [0x02, 0x00, 0x4C, 0x00];
            assert_eq!(changed, table(KeyLayer::WithFn, &[(DELETE, plain)]));
            let keys = decode_stored_keys(KeyLayer::WithFn, &changed).unwrap();
            assert_eq!(keys.works[&DELETE], StoredWork::Default);
        }
    }

    #[test]
    fn default_brings_back_every_key_of_the_capture() {
        let nothing = [0x02, 0x00, 0x00, 0x00];
        for layer in LAYERS {
            let captured = captured_table(layer);
            for part in parts().filter(|part| ![A, D, DELETE].contains(part)) {
                let current = table(layer, &[(part, nothing)]);
                let back = change(layer, part, StoredWork::Set(KeyWork::Nothing), None);

                let changed = with_key_change(&current, &back).unwrap();

                assert_eq!(changed.as_ref(), Some(&captured), "{layer:?} {part:?}");
            }
        }
    }

    #[test]
    fn work_that_the_key_does_already_changes_nothing() {
        // Also when something else was seen: the wanted record is there after a write
        // that broke off. An empty record is the default already.
        let mute = [0x03, 0xE2, 0x00, 0x00];
        let seen = [StoredWork::Default, StoredWork::Other([0x06, 1, 1, 1])];
        for (record, wanted) in [
            (mute, Some(KeyWork::Media(MediaKey::Mute))),
            ([0x02, 0x00, G.0, 0x00], None),
            ([0x02, 0x00, G.0, 0x00], Some(press(Modifiers::NONE, G))),
            ([0x00; 4], None),
        ] {
            for layer in LAYERS {
                let current = table(layer, &[(G, record)]);
                for seen in seen {
                    let change = change(layer, G, seen, wanted);

                    let changed = with_key_change(&current, &change).unwrap();

                    assert_eq!(changed.as_ref(), Some(&current), "{record:02x?}");
                }
            }
        }
    }

    #[test]
    fn seen_work_that_is_the_default_of_the_key_counts_as_the_default() {
        // A second quick choice names the work of the first one, which reads as `Default`.
        let nothing = Some(KeyWork::Nothing);
        for (layer, part, work) in [
            (
                KeyLayer::WithFn,
                S,
                KeyWork::Keyboard(KeyboardFunction::SwitchPairs),
            ),
            (KeyLayer::Plain, G, press(Modifiers::NONE, G)),
            (KeyLayer::Plain, MUTE, KeyWork::Media(MediaKey::Mute)),
        ] {
            let change = change(layer, part, StoredWork::Set(work), nothing);

            let changed = with_key_change(&captured_table(layer), &change).unwrap();

            let expected = table(layer, &[(part, [0x02, 0x00, 0x00, 0x00])]);
            assert_eq!(changed, Some(expected), "{layer:?} {part:?}");
        }
    }

    #[test]
    fn seen_work_that_is_not_what_the_key_does_is_still_told_apart() {
        let switch = StoredWork::Set(KeyWork::Keyboard(KeyboardFunction::SwitchPairs));
        let own = StoredWork::Set(press(Modifiers::NONE, A));
        let macro_record = [0x06, 0x01, 0x01, 0x01];
        let nothing = Some(KeyWork::Nothing);
        for (layer, part, stored, seen) in [
            // The default of another key, or of the same key on the other layer.
            (KeyLayer::WithFn, G, plain_record(G), switch),
            (KeyLayer::Plain, S, plain_record(S), switch),
            // The default was seen, but by now the key holds something else: a macro, a
            // pair, another work, the reset.
            (KeyLayer::WithFn, S, macro_record, switch),
            (KeyLayer::Plain, A, [0x0B, 0x03, 0x04, 0x07], own),
            (KeyLayer::WithFn, S, [0x03, 0xE2, 0x00, 0x00], switch),
            (KeyLayer::WithFn, S, RESET, switch),
        ] {
            let current = table(layer, &[(part, stored)]);

            let changed = with_key_change(&current, &change(layer, part, seen, nothing));

            assert_eq!(changed.unwrap(), None, "{layer:?} {part:?} {stored:02x?}");
        }
    }

    #[test]
    fn a_key_that_does_not_do_what_was_seen_is_left_alone() {
        let play = Some(KeyWork::Media(MediaKey::PlayPause));
        let mute = StoredWork::Set(KeyWork::Media(MediaKey::Mute));
        for (layer, part, seen) in [
            // Now it is default, one of a pair, the reset.
            (KeyLayer::Plain, G, mute),
            (KeyLayer::Plain, A, StoredWork::Default),
            (KeyLayer::WithFn, DELETE, StoredWork::Default),
        ] {
            for wanted in [play, Some(KeyWork::Nothing)] {
                let change = change(layer, part, seen, wanted);

                let changed = with_key_change(&captured_table(layer), &change).unwrap();

                assert_eq!(changed, None, "{change:?}");
            }
        }
    }

    #[test]
    fn fixed_keys_and_those_of_a_pair_are_refused() {
        let f12 = PartId(0x45);
        for (layer, part, seen) in [
            (KeyLayer::Plain, FN, StoredWork::Default),
            (KeyLayer::WithFn, FN, StoredWork::Default),
            (KeyLayer::WithFn, F1, StoredWork::Default),
            (KeyLayer::WithFn, f12, StoredWork::Default),
            (KeyLayer::Plain, A, StoredWork::Paired(D)),
            // No usage, and the right Windows key, which only the table names.
            (KeyLayer::Plain, PartId(0x00), StoredWork::Default),
            (KeyLayer::WithFn, PartId(0xE7), StoredWork::Default),
        ] {
            for wanted in [None, Some(KeyWork::Nothing)] {
                let result = check_change(&change(layer, part, seen, wanted));

                assert!(matches!(result, Err(Error::Protocol { .. })), "{part:?}");
            }
        }
        for part in [F1, f12] {
            let change = change(KeyLayer::Plain, part, StoredWork::Default, None);
            assert!(check_change(&change).is_ok());
        }
    }

    #[test]
    fn a_shortcut_with_a_key_that_is_not_on_the_keyboard_is_refused_without_naming_it() {
        // No key, F13, Fn, mute and the right Windows key.
        for key in [0x00, 0x68, 0xF0, 0xF2, 0xE7] {
            let wanted = Some(press(Modifiers::CTRL, PartId(key)));

            let result = check_change(&change(KeyLayer::Plain, G, StoredWork::Default, wanted));

            let Err(Error::Protocol { message }) = result else {
                panic!("unexpected result: {result:?}");
            };
            assert_eq!(message, "this work cannot be chosen for a key: Press");
        }
    }

    #[test]
    fn table_with_wrong_length_is_rejected() {
        for layer in LAYERS {
            let change = change(layer, FOUR, StoredWork::Default, None);
            for contents in [&[][..], &captured_table(layer)[..508]] {
                let results = [
                    decode_stored_keys(layer, contents).map(|_| ()),
                    with_key_change(contents, &change).map(|_| ()),
                ];

                for result in results {
                    assert!(matches!(result, Err(Error::Protocol { .. })));
                }
            }
        }
    }
}
