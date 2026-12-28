//! The macros in the keyboard: one block with an index and the macros behind it.
//!
//! Pure functions, no I/O. The byte layout and its sources are in
//! `docs/protocols/sonix.md`, "Macros".
//!
//! Nothing here reads what is in a macro. The block is only compared with those that we
//! would write, so what somebody else recorded goes no further.

use std::collections::BTreeSet;
use std::ops::Range;
use std::time::Duration;

use mygearpanel_core::{
    Error, MacroEvent, MacroId, MacroMode, MacroSlot, MacroSpec, MacroState, Result,
};

use crate::protocol::{MACRO_INDEX_LEN, MACROS_LEN, MacroPart};

/// The room for macros in the ALU104 Onionite.
pub const ONIONITE_MACROS: MacroSpec = MacroSpec {
    bytes: MACROS_LEN - MACRO_INDEX_LEN,
    count: 100,
    bytes_per_macro: COUNT_LEN,
    bytes_per_event: EVENT_LEN,
    modes: &[
        MacroMode::Once,
        MacroMode::Times,
        MacroMode::UntilPressed,
        MacroMode::Held,
    ],
    longest_pause: Duration::from_secs(60),
    pause_between_plays: Duration::from_millis(12),
    stops_when_read: true,
};

/// Length of the entry of one macro in the index.
const ENTRY_LEN: usize = 4;
/// Length of the number in front of the events of a macro.
const COUNT_LEN: usize = 4;
/// Length of an event.
const EVENT_LEN: usize = 4;
/// What the keyboard makes of a stored pause of 1, in microseconds of real time.
const PAUSE_UNIT_US: u128 = 1230;
/// The shortest stored pause with which every key was seen to arrive.
const MIN_PAUSE: u16 = 10;
/// The last byte of an event in which a key goes down.
const DOWN: u8 = 0xB0;
/// The last byte of an event in which a key goes up.
const UP: u8 = 0x30;

/// Returns the whole block that holds `slots` and zeros where nothing is.
///
/// # Errors
///
/// Returns [`Error::Protocol`], which names no key and no pause, if a slot has a number
/// that the keyboard does not have, a place that is not free, no events or a pause that is
/// too long.
// [0..400] for each number the offset of its macro (little endian), 0 = none
// [400..] the macros
// a macro: [0..4] 2 x events (little endian)  [4..] the events
pub(crate) fn encode_macros(slots: &[MacroSlot]) -> Result<Vec<u8>> {
    let mut block = vec![0; MACROS_LEN];
    let mut taken: Vec<Range<usize>> = Vec::with_capacity(slots.len());
    for slot in slots {
        let wrong = |what: &str| Error::Protocol {
            message: format!("macro {} at {} {what}", slot.id.0, slot.offset),
        };
        let events = &slot.contents.events;
        if events.is_empty() {
            return Err(wrong("has no events"));
        }
        let end = slot
            .offset
            .checked_add(ONIONITE_MACROS.len_of(&slot.contents))
            .filter(|&end| end <= ONIONITE_MACROS.bytes)
            .ok_or_else(|| wrong("does not fit"))?;
        let place = slot.offset..end;
        let is_free = |other: &Range<usize>| place.end <= other.start || other.end <= place.start;
        if !slot.offset.is_multiple_of(EVENT_LEN) || !taken.iter().all(is_free) {
            return Err(wrong("is at a place that is not free"));
        }
        let (index, macros) = block.split_at_mut(MACRO_INDEX_LEN);
        let (entries, _) = index.as_chunks_mut::<ENTRY_LEN>();
        let entry = entries
            .get_mut(usize::from(slot.id.0))
            .filter(|entry| **entry == [0; ENTRY_LEN])
            .ok_or_else(|| wrong("has a number that is not free"))?;
        *entry = to_number(MACRO_INDEX_LEN + slot.offset);
        let mut bytes = to_number(events.len() * 2).to_vec();
        for event in events {
            let event = encode_event(event).ok_or_else(|| wrong("has a pause that is too long"))?;
            bytes.extend(event);
        }
        macros[place.clone()].copy_from_slice(&bytes);
        taken.push(place);
    }
    Ok(block)
}

/// Returns the numbers that have a macro, from the index at the start of `block`.
// [4 x number..] offset of the macro, 0 = none
pub(crate) fn macro_ids(block: &[u8]) -> BTreeSet<MacroId> {
    let index = block.get(..MACRO_INDEX_LEN).unwrap_or(block);
    let (entries, _) = index.as_chunks::<ENTRY_LEN>();
    let entries = entries.iter().zip(0_u8..);
    entries
        .filter(|(entry, _)| **entry != [0; ENTRY_LEN])
        .map(|(_, number)| MacroId(number))
        .collect()
}

/// Returns whose the macros behind `index` are when the index tells it already, compared
/// with the whole blocks `before` and `after` a change. `None` means that they can be ours,
/// so that the rest may be read.
pub(crate) fn state_of_index(index: &[u8], before: &[u8], after: &[u8]) -> Option<MacroState> {
    let is_none = |block: &[u8]| block.iter().all(|&byte| byte == 0);
    let has_none = is_none(index);
    if has_none && is_none(before) && is_none(after) {
        return Some(MacroState::Empty);
    }
    if is_mix(index, before, after) {
        return None;
    }
    Some(if has_none {
        MacroState::Empty
    } else {
        MacroState::Foreign
    })
}

/// Returns whose the macros in the whole `block` are, compared with the blocks `before` and
/// `after` a change.
pub(crate) fn state_of_block(block: &[u8], before: &[u8], after: &[u8]) -> MacroState {
    if block.iter().all(|&byte| byte == 0) {
        MacroState::Empty
    } else if block == after {
        MacroState::After
    } else if block == before {
        MacroState::Before
    } else if is_mix(block, before, after) {
        MacroState::Mixed
    } else if macro_ids(block).is_empty() {
        MacroState::Empty
    } else {
        MacroState::Foreign
    }
}

/// Returns the error message for a block that is `stored` instead of `written`. It names
/// only where they differ: the bytes tell what the user typed.
pub(crate) fn difference_after_write(stored: &[u8], written: &[u8]) -> String {
    let mut pairs = stored.iter().zip(written);
    let offset = pairs.position(|(is, wanted)| is != wanted);
    let offset = offset.unwrap_or_else(|| stored.len().min(written.len()));
    format!("the macros differ at offset {offset} after a write")
}

/// Returns `number` as the keyboard stores it.
const fn to_number(number: usize) -> [u8; 4] {
    // Offsets and numbers of events are far below what fits.
    let [a, b, c, d, ..] = number.to_le_bytes();
    [a, b, c, d]
}

/// Returns the bytes of `event`, or `None` if its pause is too long.
// [0..2] pause (little endian)  [2] usage of the key  [3] 0xb0 down, 0x30 up
fn encode_event(event: &MacroEvent) -> Option<[u8; EVENT_LEN]> {
    let [low, high] = stored_pause(event.pause_after)?.to_le_bytes();
    let direction = if event.is_down { DOWN } else { UP };
    Some([low, high, event.key.0, direction])
}

/// Returns the number that makes the keyboard wait for `pause`, or `None` if it is too long.
fn stored_pause(pause: Duration) -> Option<u16> {
    let units = (pause.as_micros() + PAUSE_UNIT_US / 2) / PAUSE_UNIT_US;
    u16::try_from(units).ok().map(|units| units.max(MIN_PAUSE))
}

/// Tells whether each packet of `block`, or of its start, is that of `before` or `after`: a
/// write that breaks off leaves such a block. The write may have been on the other link, or
/// one on each, so what counts are the pieces between the ends of the packets of both.
fn is_mix(block: &[u8], before: &[u8], after: &[u8]) -> bool {
    let starts: BTreeSet<usize> = MacroPart::all_offsets()
        .filter(|&start| start < block.len())
        .collect();
    let ends = starts.iter().copied().skip(1).chain([block.len()]);
    starts.iter().zip(ends).all(|(&start, end)| {
        let piece = block.get(start..end);
        piece == before.get(start..end) || piece == after.get(start..end)
    })
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{KeyMacro, KeyUsage};

    use super::*;
    use crate::captured;
    use crate::models::Link;
    use crate::protocol::encode_write_macros;

    /// Returns an event with F13 that is followed by `pause_ms` of real time.
    const fn event(is_down: bool, pause_ms: u64) -> MacroEvent {
        MacroEvent {
            key: KeyUsage(0x68),
            is_down,
            pause_after: Duration::from_millis(pause_ms),
        }
    }

    /// Returns a macro with `taps` of F13, each `pause_ms` long.
    fn slot(id: u8, offset: usize, taps: usize, pause_ms: u64) -> MacroSlot {
        let events = [event(true, pause_ms), event(false, pause_ms)].repeat(taps);
        MacroSlot {
            id: MacroId(id),
            offset,
            contents: KeyMacro { events },
        }
    }

    /// Returns what `block` is, as the driver finds it out: the index alone first.
    fn state(block: &[u8], before: &[u8], after: &[u8]) -> MacroState {
        state_of_index(&block[..MACRO_INDEX_LEN], before, after)
            .unwrap_or_else(|| state_of_block(block, before, after))
    }

    #[test]
    fn encode_macros_matches_capture() {
        let block = encode_macros(&captured::macro_slots()).unwrap();

        assert_eq!(block, captured::macros());
    }

    #[test]
    fn packets_of_the_macros_match_capture() {
        let block = encode_macros(&captured::macro_slots()).unwrap();
        let offsets: Vec<_> = MacroPart::ALL
            .into_iter()
            .flat_map(|part| part.offsets(Link::Receiver))
            .collect();

        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing macros,
        // receiver, second try: 39 packets
        assert_eq!(offsets.len(), 39);
        for offset in offsets {
            let packet = encode_write_macros(Link::Receiver, &block, offset).unwrap();
            let captured = captured::macro_packets();
            let captured = captured
                .iter()
                .find(|packet| usize::from(u16::from_le_bytes([packet[4], packet[5]])) == offset);
            match captured {
                Some(captured) => assert_eq!(&packet, captured, "{offset}"),
                None => assert!(packet[9..].iter().all(|&byte| byte == 0), "{offset}"),
            }
        }
    }

    #[test]
    fn no_macros_are_a_block_of_zeros() {
        assert_eq!(encode_macros(&[]).unwrap(), [0; 912]);
    }

    #[test]
    fn pause_is_stored_as_the_nearest_that_the_keyboard_can_keep() {
        for (real_us, stored) in [
            (0, 10),
            (12_300, 10),
            (12_914, 10),
            (12_915, 11),
            // capture: docs/protocols/sonix.md, Macros: 1.23 times as long
            (123_000, 100),
            (369_000, 300),
            (861_000, 700),
            (60_000_000, 48_780),
            (80_608_050, 65_535),
        ] {
            assert_eq!(stored_pause(Duration::from_micros(real_us)), Some(stored));
        }
        for pause in [Duration::from_millis(80_609), Duration::MAX] {
            assert_eq!(stored_pause(pause), None);
        }
    }

    #[test]
    fn slots_that_the_keyboard_cannot_hold_are_refused_without_naming_keys() {
        let mut empty = slot(0, 0, 1, 50);
        empty.contents.events.clear();
        let whole = slot(0, 0, 63, 50);
        for (slots, what) in [
            (vec![slot(100, 0, 1, 50)], "macro 100 at 0 has a number"),
            (
                vec![slot(1, 0, 1, 50), slot(1, 12, 1, 50)],
                "macro 1 at 12 has a number",
            ),
            (
                vec![slot(1, 0, 1, 50), slot(2, 8, 1, 50)],
                "macro 2 at 8 is at a place",
            ),
            (
                vec![slot(1, 8, 1, 50), slot(2, 0, 2, 50)],
                "macro 2 at 0 is at a place",
            ),
            (vec![slot(1, 2, 1, 50)], "macro 1 at 2 is at a place"),
            (vec![slot(1, 504, 1, 50)], "macro 1 at 504 does not fit"),
            (vec![slot(1, usize::MAX, 1, 50)], "does not fit"),
            (vec![slot(1, 0, 64, 50)], "macro 1 at 0 does not fit"),
            (vec![empty], "macro 0 at 0 has no events"),
            (vec![slot(1, 0, 1, 90_000)], "has a pause that is too long"),
        ] {
            let Err(Error::Protocol { message }) = encode_macros(&slots) else {
                panic!("{what}");
            };

            assert!(message.contains(what), "{message}");
            assert!(!message.contains("104") && !message.contains("68"));
        }
        assert!(encode_macros(&[whole]).is_ok());
        assert!(encode_macros(&[slot(99, 500, 1, 50)]).is_ok());
    }

    #[test]
    fn each_state_is_told_apart() {
        let none = encode_macros(&[]).unwrap();
        let before = encode_macros(&[slot(0, 0, 2, 50), slot(1, 20, 9, 50)]).unwrap();
        let after = encode_macros(&[slot(0, 0, 2, 50), slot(2, 20, 5, 70)]).unwrap();

        assert_eq!(state(&none, &before, &after), MacroState::Empty);
        assert_eq!(state(&before, &before, &after), MacroState::Before);
        assert_eq!(state(&after, &before, &after), MacroState::After);
        assert_eq!(state(&before, &before, &before), MacroState::After);
        assert_eq!(state(&before, &after, &after), MacroState::Foreign);
        assert_eq!(state(&before, &none, &none), MacroState::Foreign);
        assert_eq!(state(&none, &none, &none), MacroState::Empty);
        assert_eq!(state(&none, &none, &after), MacroState::Empty);
    }

    #[test]
    fn write_that_broke_off_after_any_packet_is_a_mix_on_both_links() {
        let none = encode_macros(&[]).unwrap();
        let some = encode_macros(&[slot(0, 0, 20, 50), slot(30, 164, 20, 50)]).unwrap();
        let other = encode_macros(&[slot(0, 0, 15, 70), slot(60, 200, 30, 90)]).unwrap();
        for (before, after) in [(&none, &some), (&some, &none), (&some, &other)] {
            for link in [Link::Receiver, Link::Cable] {
                let offsets = MacroPart::ALL
                    .into_iter()
                    .flat_map(|part| part.offsets(link));
                for offset in offsets {
                    let mut block = after[..offset].to_vec();
                    block.extend(&before[offset..]);

                    let state = state(&block, before, after);

                    let expected = if block.iter().all(|&byte| byte == 0) {
                        MacroState::Empty
                    } else if block == *after {
                        MacroState::After
                    } else if block == *before {
                        MacroState::Before
                    } else {
                        MacroState::Mixed
                    };
                    assert_eq!(state, expected, "{link:?} {offset}");
                }
            }
        }
    }

    #[test]
    fn index_of_another_program_or_a_damaged_one_is_foreign_without_the_rest() {
        let ours = encode_macros(&[slot(0, 0, 2, 50)]).unwrap();
        for entry in [
            // Another place, one outside of the block, one in the index.
            [0xA4, 0x01, 0, 0],
            [0xFF, 0xFF, 0xFF, 0xFF],
            [0x04, 0, 0, 0],
        ] {
            let mut index = ours[..MACRO_INDEX_LEN].to_vec();
            index[..4].copy_from_slice(&entry);

            let state = state_of_index(&index, &ours, &ours);

            assert_eq!(state, Some(MacroState::Foreign), "{entry:02x?}");
        }
        // A second macro at the same place.
        let mut index = ours[..MACRO_INDEX_LEN].to_vec();
        index.copy_within(0..4, 4);
        assert_eq!(
            state_of_index(&index, &ours, &ours),
            Some(MacroState::Foreign)
        );
    }

    #[test]
    fn other_contents_behind_our_index_are_foreign() {
        let ours = encode_macros(&[slot(0, 0, 2, 50)]).unwrap();
        // An odd count, another key, and something behind the last macro.
        for (offset, byte) in [(400, 3), (406, 0x69), (911, 1)] {
            let mut block = ours.clone();
            block[offset] = byte;

            assert_eq!(state(&block, &ours, &ours), MacroState::Foreign, "{offset}");
        }
    }

    #[test]
    fn ids_are_the_numbers_with_an_entry() {
        let block = encode_macros(&[slot(0, 0, 1, 50), slot(99, 12, 1, 50)]).unwrap();

        assert_eq!(macro_ids(&block), [MacroId(0), MacroId(99)].into());
        assert_eq!(
            macro_ids(&block[..MACRO_INDEX_LEN]),
            [MacroId(0), MacroId(99)].into()
        );
        assert_eq!(macro_ids(&[0; 912]), BTreeSet::new());
    }

    #[test]
    fn difference_names_only_the_offset() {
        let written = encode_macros(&[slot(0, 0, 1, 50)]).unwrap();
        let mut stored = written.clone();
        stored[406] = 0x69;

        let message = difference_after_write(&stored, &written);

        assert_eq!(message, "the macros differ at offset 406 after a write");
    }
}
