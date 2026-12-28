//! The records in the keyboard's two tables of keys: what the key at one position does.
//!
//! Pure functions, no I/O. The byte layout and its sources are in
//! `docs/protocols/sonix.md`, "Keys" and "Key positions".

use mygearpanel_core::{Error, PartId, Result};

use crate::layout::part_at;

/// First byte of the record of a mouse button or the wheel.
pub(crate) const MOUSE: u8 = 0x01;
/// First byte of the record of a key that types.
pub(crate) const PLAIN: u8 = 0x02;
/// First byte of the record of a media key.
pub(crate) const MEDIA: u8 = 0x03;
/// First byte of the record of a macro.
pub(crate) const MACRO: u8 = 0x06;
/// First byte of the record of a pair.
pub(crate) const PAIR: u8 = 0x0B;
/// First byte of the record of a function of the keyboard itself.
pub(crate) const FUNCTION: u8 = 0x0D;

/// The record that stands for what the key does from the factory. It is read, but
/// never written: on Del with Fn that is [`RESET`].
pub(crate) const EMPTY: Record = [0x00; RECORD_LEN];
/// The record of the factory reset. It is never written.
pub(crate) const RESET: Record = [FUNCTION, 0x00, 0x00, 0x01];

/// Length of the record of one position.
const RECORD_LEN: usize = 4;

/// What stands at one position of a table of keys.
pub(crate) type Record = [u8; RECORD_LEN];

/// Returns the record of a key that types its own usage, which is the number of `key`.
// [0] 0x02  [1] 0x00  [2] usage  [3] 0x00
pub(crate) const fn plain_record(key: PartId) -> Record {
    [PLAIN, 0x00, key.0, 0x00]
}

/// Returns every part with its record in `contents`, in the order of the positions.
pub(crate) fn records(contents: &[u8]) -> impl Iterator<Item = (PartId, Record)> {
    let (records, _) = contents.as_chunks::<RECORD_LEN>();
    let placed = records.iter().zip(0_u8..);
    placed.filter_map(|(&record, position)| Some((part_at(position)?, record)))
}

/// Returns every record of a macro in `contents` with its part, or `None` for a position
/// where this keyboard has no key. All positions count: the keyboard has records at more
/// of them than it has keys.
// a macro: [0] 0x06  [1] number  [2] mode  [3] count
pub(crate) fn macro_records(contents: &[u8]) -> impl Iterator<Item = (Option<PartId>, Record)> {
    let (records, _) = contents.as_chunks::<RECORD_LEN>();
    let placed = records.iter().zip(0_u8..);
    placed
        .filter(|(record, _)| record[0] == MACRO)
        .map(|(&record, position)| (part_at(position), record))
}

/// Returns `contents` with what `replacement` gives in place of every record of a macro,
/// see [`macro_records`].
pub(crate) fn without_macro_records(
    contents: &[u8],
    replacement: impl Fn(Option<PartId>) -> Record,
) -> Vec<u8> {
    let mut changed = contents.to_vec();
    let (records, _) = changed.as_chunks_mut::<RECORD_LEN>();
    for (record, position) in records.iter_mut().zip(0_u8..) {
        if record[0] == MACRO {
            *record = replacement(part_at(position));
        }
    }
    changed
}

/// Writes `record` at the position of `key` in `contents`.
pub(crate) fn set_record(contents: &mut [u8], key: PartId, record: Record) {
    let (records, _) = contents.as_chunks_mut::<RECORD_LEN>();
    for (stored, position) in records.iter_mut().zip(0_u8..) {
        if part_at(position) == Some(key) {
            *stored = record;
        }
    }
}

/// Returns the position of the first record that differs in two tables, or the number of
/// the records that both have if none does.
pub(crate) fn first_difference(one: &[u8], other: &[u8]) -> usize {
    let mut pairs = one.iter().zip(other);
    let len = one.len().min(other.len());
    pairs.position(|(a, b)| a != b).unwrap_or(len) / RECORD_LEN
}

/// Checks that a table that has `current` gets no factory reset with `wanted`, at any
/// position: neither its record nor an empty one. Those that it holds already may stay.
///
/// It is the last guard before a write. What builds the tables never asks for one.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if it would get one.
pub(crate) fn check_no_new_reset(current: &[u8], wanted: &[u8]) -> Result<()> {
    let (current, _) = current.as_chunks::<RECORD_LEN>();
    let (wanted, _) = wanted.as_chunks::<RECORD_LEN>();
    let mut changes = wanted.iter().enumerate();
    let is_new_reset = |&(position, record): &(usize, &Record)| {
        [EMPTY, RESET].contains(record) && current.get(position) != Some(record)
    };
    match changes.find(is_new_reset) {
        Some((position, _)) => Err(Error::Protocol {
            message: format!("a change of position {position} would reset the keyboard"),
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captured;

    #[test]
    fn a_table_with_a_new_reset_is_refused_at_every_position() {
        let current = captured::fn_keys();
        for record in [EMPTY, RESET] {
            for position in 0..120 {
                let mut wanted = current.clone();
                wanted[position * 4..][..4].copy_from_slice(&record);

                let result = check_no_new_reset(&current, &wanted);

                // Del has the reset from the factory.
                let is_kept = position == 106 && record == RESET;
                assert_eq!(result.is_ok(), is_kept, "{position}");
            }
        }
    }

    #[test]
    fn a_table_that_keeps_its_resets_is_not_refused() {
        // Del with the reset, and empty records behind the last key.
        let current = captured::fn_keys();
        let mut wanted = current.clone();
        set_record(&mut wanted, PartId(0x04), [MEDIA, 0xE2, 0x00, 0x00]);

        assert!(check_no_new_reset(&current, &current).is_ok());
        assert!(check_no_new_reset(&current, &wanted).is_ok());
    }

    #[test]
    fn a_reset_that_becomes_an_empty_record_or_back_is_refused() {
        let del = PartId(0x4C);
        for (before, after) in [(RESET, EMPTY), (EMPTY, RESET)] {
            let (mut current, mut wanted) = (captured::fn_keys(), captured::fn_keys());
            set_record(&mut current, del, before);
            set_record(&mut wanted, del, after);

            assert!(check_no_new_reset(&current, &wanted).is_err());
        }
    }
}
