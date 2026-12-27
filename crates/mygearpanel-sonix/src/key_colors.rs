//! The colors of single keys that the keyboard stores: its block of them.
//!
//! Pure functions, no I/O. The byte layout and its sources are in
//! `docs/protocols/sonix.md`, "Key colors" and "Key positions".

use mygearpanel_core::{Error, KeyColors, Result, RgbColor};

use crate::layout::{ALU104_LAYOUT, part_at};
use crate::protocol::{Block, check_len};

/// Length of the record of one position.
const RECORD_LEN: usize = 4;

/// Returns the color of every part in the contents of [`Block::KeyColors`].
///
/// A record that does not start with its position holds no color, so its part is
/// dark.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `contents` is not the whole block.
// each record: [0] position  [1..4] red, green, blue
pub(crate) fn decode_key_colors(contents: &[u8]) -> Result<KeyColors> {
    check_len(Block::KeyColors, contents)?;
    let (records, _) = contents.as_chunks::<RECORD_LEN>();
    let colors = records
        .iter()
        .zip(0_u8..)
        .filter_map(|(&[start, r, g, b], position)| {
            let color = if start == position {
                RgbColor::new(r, g, b)
            } else {
                RgbColor::new(0, 0, 0)
            };
            Some((part_at(position)?, color))
        });
    Ok(colors.collect())
}

/// Returns the contents to write to [`Block::KeyColors`] for `colors`, when the
/// keyboard has given `current`.
///
/// Every other color stays, also at a position without a key. A record that holds
/// no color becomes a dark one.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `current` is not the whole block.
// each record: [0] position  [1..4] red, green, blue
pub(crate) fn with_key_colors(current: &[u8], colors: &KeyColors) -> Result<Vec<u8>> {
    check_len(Block::KeyColors, current)?;
    let mut changed = current.to_vec();
    let (records, _) = changed.as_chunks_mut::<RECORD_LEN>();
    for (record, position) in records.iter_mut().zip(0_u8..) {
        let color = part_at(position).and_then(|part| colors.color(part));
        if let Some(RgbColor { r, g, b }) = color {
            *record = [position, r, g, b];
        } else if record[0] != position {
            *record = [position, 0, 0, 0];
        }
    }
    Ok(changed)
}

/// Tells whether the records in `contents` hold the colors of `colors` already. One
/// that does not start with its position holds none, not even black.
// each record: [0] position  [1..4] red, green, blue
pub(crate) fn has_key_colors(contents: &[u8], colors: &KeyColors) -> bool {
    let (records, _) = contents.as_chunks::<RECORD_LEN>();
    records.iter().zip(0_u8..).all(|(record, position)| {
        let color = part_at(position).and_then(|part| colors.color(part));
        color.is_none_or(|RgbColor { r, g, b }| *record == [position, r, g, b])
    })
}

/// Checks that the keyboard has every part in `colors`.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if it does not have one of them.
pub(crate) fn check_parts(colors: &KeyColors) -> Result<()> {
    let is_missing = |id| ALU104_LAYOUT.parts().all(|part| part.id != id);
    match colors.iter().find(|&(part, _)| is_missing(part)) {
        Some((part, _)) => Err(Error::Protocol {
            message: format!("the keyboard has no part 0x{:02x}", part.0),
        }),
        None => Ok(()),
    }
}
