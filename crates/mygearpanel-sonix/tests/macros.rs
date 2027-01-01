//! Tests of the macros in the keyboard, with a keyboard that is played by the test.
//!
//! It holds its blocks and answers like the real one. After every packet that it takes it
//! looks whether a key names a macro that is missing: such a key would play all of them.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use mygearpanel_core::{
    Device, Error, KeyChange, KeyLayer, KeyMacro, KeyTable, KeyUsage, KeyWork, MacroEvent, MacroId,
    MacroPlay, MacroSlot, MacroState, PartId, Result, StoredMacro, StoredWork, TableOutcome,
    Transport,
};
use mygearpanel_sonix::{Link, SonixKeyboard};

const LINKS: [Link; 2] = [Link::Receiver, Link::Cable];
const LAYERS: [KeyLayer; 2] = [KeyLayer::Plain, KeyLayer::WithFn];

const READ_INFO: u8 = 0x10;
const READ_KEYS: u8 = 0x12;
const READ_FN_KEYS: u8 = 0x16;
const READ_MACROS: u8 = 0x15;
const WRITE_KEYS: u8 = 0x22;
const WRITE_FN_KEYS: u8 = 0x26;
const WRITE_MACROS: u8 = 0x25;
/// What a command that writes a block has more than the one that reads it.
const TO_WRITE: u8 = 0x10;

const G: PartId = PartId(0x0A);
/// The position of G, one without a key, F1, and the last record of the table.
const G_POSITION: usize = 53;
const NO_KEY: usize = 97;
const F1_POSITION: usize = 1;
const LAST_POSITION: usize = 127;

/// The bytes that the pauses and keys of [`slot`] give, for the search in texts.
const TYPED: [&str; 4] = ["68", "104", "64", "100"];

/// The blocks of a keyboard, by the command that reads them.
type Blocks = BTreeMap<u8, Vec<u8>>;

/// What another program does to the blocks.
type Meddling = fn(&mut Blocks);

/// What happens to the keyboard on its way.
#[derive(Default)]
struct Script {
    /// The packet that it does not take, by command and offset, and how often.
    missed: Option<(u8, usize, usize)>,
    /// Whether it answers nothing any more after that.
    falls_silent: bool,
    /// What another program does to the blocks after a missed packet.
    meanwhile: Option<Meddling>,
    /// Whether a write fails in the transport at this packet.
    broken: Option<(u8, usize)>,
    /// A byte of the macros that is stored wrong.
    wrong: Option<usize>,
    /// The command whose next whole writes are confirmed and not kept, as the real one does it
    /// after a write that broke off, and how many.
    unkept: Option<(u8, usize)>,
}

/// The keyboard as the test sees it.
#[derive(Default)]
struct Board {
    blocks: Blocks,
    /// What it still holds after it was switched off, if that is not simply `blocks`: a
    /// block is kept only when the packet with the last-packet mark came.
    kept: Option<Blocks>,
    script: Script,
    /// The command and the offset of every request.
    requests: Vec<(u8, usize)>,
    answer: Option<Vec<u8>>,
    is_silent: bool,
    /// The macros that were missing at the start of the test.
    missing: BTreeSet<u8>,
}

impl Board {
    /// Returns the numbers that a key names without an entry in the index, now or after the
    /// keyboard was switched off.
    fn missing_macros(&self) -> BTreeSet<u8> {
        let kept = self.kept.iter().flat_map(missing_in);
        missing_in(&self.blocks).into_iter().chain(kept).collect()
    }

    /// Takes a request, as the keyboard would.
    fn take(&mut self, request: &[u8]) -> Result<()> {
        let (command, len) = (request[2], usize::from(request[3]));
        let offset = usize::from(u16::from_le_bytes([request[4], request[5]]));
        self.requests.push((command, offset));
        if self.script.broken == Some((command, offset)) {
            return Err(Error::Transport {
                message: "broken".to_owned(),
            });
        }
        if let Some((missed, at, times)) = &mut self.script.missed
            && (*missed, *at) == (command, offset)
            && *times > 0
        {
            *times -= 1;
            if *times == 0 {
                self.is_silent |= self.script.falls_silent;
                if let Some(change) = self.script.meanwhile.take() {
                    change(&mut self.blocks);
                    self.missing = self.missing_macros();
                }
            }
            return Ok(());
        }
        if self.is_silent {
            return Ok(());
        }
        let is_write = command >= 0x20;
        let block = if is_write {
            command - TO_WRITE
        } else {
            command
        };
        let block = self.blocks.entry(block).or_default();
        let mut answer = request.to_vec();
        answer[1] = 0x55;
        if let Some((unkept, times)) = &mut self.script.unkept
            && *unkept == command
            && *times > 0
        {
            // The last-packet mark ends the write.
            *times -= usize::from(request[7]);
        } else if is_write {
            block[offset..offset + len].copy_from_slice(&request[9..9 + len]);
            if let Some(wrong) = self.script.wrong
                && command == WRITE_MACROS
                && (offset..offset + len).contains(&wrong)
            {
                block[wrong] ^= 0x01;
            }
            if request[7] == 1
                && let Some(kept) = &mut self.kept
            {
                kept.insert(command - TO_WRITE, block.clone());
            }
            let missing = self.missing_macros();
            assert!(missing.is_subset(&self.missing), "new: {missing:?}");
        } else {
            answer[9..9 + len].copy_from_slice(&block[offset..offset + len]);
        }
        self.answer = Some(answer);
        Ok(())
    }
}

/// The transport to a [`Board`], of which the test keeps a clone.
#[derive(Clone, Default)]
struct BoardTransport(Rc<RefCell<Board>>);

impl BoardTransport {
    /// Returns the requests since the last call.
    fn take_requests(&self) -> Vec<(u8, usize)> {
        std::mem::take(&mut self.0.borrow_mut().requests)
    }

    /// Returns the block that `command` reads.
    fn block(&self, command: u8) -> Vec<u8> {
        self.0.borrow().blocks[&command].clone()
    }

    /// Puts `record` at `position` of the table that `command` reads.
    fn put(&self, command: u8, position: usize, record: [u8; 4]) {
        let mut board = self.0.borrow_mut();
        let block = board.blocks.entry(command).or_default();
        block[position * 4..][..4].copy_from_slice(&record);
        board.missing = board.missing_macros();
    }

    /// Puts `contents` into the block of macros.
    fn put_macros(&self, contents: &[u8]) {
        let mut board = self.0.borrow_mut();
        board.blocks.insert(READ_MACROS, contents.to_vec());
        board.missing = board.missing_macros();
    }

    fn script(&self, script: Script) {
        self.0.borrow_mut().script = script;
    }

    /// Ends the script, as if the keyboard were awake again.
    fn wake(&self) {
        let mut board = self.0.borrow_mut();
        board.script = Script::default();
        board.is_silent = false;
    }

    /// Makes the keyboard keep a block only when its last packet came. It holds what it
    /// has now.
    fn keep_only_whole_blocks(&self) {
        let mut board = self.0.borrow_mut();
        board.kept = Some(board.blocks.clone());
    }

    /// Switches the keyboard off and on.
    fn restart(&self) {
        let mut board = self.0.borrow_mut();
        if let Some(kept) = board.kept.clone() {
            board.blocks = kept;
        }
    }

    /// Returns how many records of macros both tables have.
    fn macro_records(&self) -> usize {
        let tables = [READ_KEYS, READ_FN_KEYS].map(|command| self.block(command));
        let records = tables.iter().flat_map(|table| table.chunks(4));
        records.filter(|record| record[0] == 0x06).count()
    }
}

impl Transport for BoardTransport {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        self.0.borrow_mut().take(report)
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let answer = self.0.borrow_mut().answer.take().ok_or(Error::Timeout)?;
        buf[..answer.len()].copy_from_slice(&answer);
        Ok(answer.len())
    }
}

/// Returns the numbers that a key names in `blocks` without an entry in the index.
fn missing_in(blocks: &Blocks) -> BTreeSet<u8> {
    let index = &blocks[&READ_MACROS][..400];
    let tables = [READ_KEYS, READ_FN_KEYS].map(|command| &blocks[&command]);
    let records = tables.into_iter().flat_map(|table| table.chunks(4));
    records
        .filter(|record| record[0] == 0x06)
        .map(|record| record[1])
        .filter(|&number| {
            let start = usize::from(number) * 4;
            index
                .get(start..start + 4)
                .is_none_or(|entry| entry == [0; 4])
        })
        .collect()
}

/// Returns a macro with `taps` of a key that no keyboard has.
fn slot(id: u8, offset: usize, taps: usize) -> MacroSlot {
    let event = |is_down| MacroEvent {
        key: KeyUsage(0x68),
        is_down,
        pause_after: Duration::from_millis(123),
    };
    MacroSlot {
        id: MacroId(id),
        offset,
        contents: KeyMacro {
            events: [event(true), event(false)].repeat(taps),
        },
    }
}

/// Returns the block that holds the macros of [`slot`] with these numbers, offsets and
/// taps, written down apart from the driver.
// [4 x number..] offset  then [offset..] 4 x taps, and for each tap down and up:
// [0..2] pause 100  [2] F13  [3] 0xb0 or 0x30
fn macros(slots: &[(u8, u8, u8)]) -> Vec<u8> {
    let mut block = vec![0; 912];
    for &(id, offset, taps) in slots {
        let start = 400 + usize::from(offset);
        let [low, high, ..] = start.to_le_bytes();
        block[usize::from(id) * 4..][..2].copy_from_slice(&[low, high]);
        block[start] = 4 * taps;
        for event in 0..usize::from(taps) * 2 {
            let direction = if event % 2 == 0 { 0xB0 } else { 0x30 };
            let bytes = [100, 0, 0x68, direction];
            block[start + 4 + event * 4..][..4].copy_from_slice(&bytes);
        }
    }
    block
}

/// Connects a keyboard without macros, whose tables have a record of its own at
/// each position, and its transport.
fn connect(link: Link) -> Result<(SonixKeyboard<BoardTransport>, BoardTransport)> {
    let transport = BoardTransport::default();
    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Device info: the product ID
    let mut info = vec![0; 48];
    info[6..8].copy_from_slice(&[0xCC, 0x80]);
    let table: Vec<u8> = (0..128).flat_map(|it| [0x03, 0, it, 0]).collect();
    transport.0.borrow_mut().blocks = [
        (READ_INFO, info),
        (READ_KEYS, table.clone()),
        (READ_FN_KEYS, table),
        (READ_MACROS, vec![0; 912]),
    ]
    .into();
    let keyboard = SonixKeyboard::connect(transport.clone(), link, None)?;
    transport.take_requests();
    Ok((keyboard, transport))
}

/// Returns where the packets of the block of macros start on `link`.
fn macro_offsets(link: Link) -> Vec<usize> {
    let len = match link {
        Link::Receiver => 24,
        Link::Cable => 56,
    };
    (0..400)
        .step_by(len)
        .chain((400..912).step_by(len))
        .collect()
}

/// Returns the change that gives G on `layer`, which holds `seen`, the macro `id`.
const fn give(layer: KeyLayer, seen: StoredWork, id: u8) -> KeyChange {
    KeyChange {
        layer,
        part: G,
        seen,
        wanted: Some(KeyWork::Macro(StoredMacro {
            id: MacroId(id),
            play: MacroPlay::Once,
        })),
    }
}

/// Returns the offsets of the requests with `command`.
fn offsets_of(requests: &[(u8, usize)], command: u8) -> Vec<usize> {
    let requests = requests.iter().filter(|(it, _)| *it == command);
    requests.map(|&(_, offset)| offset).collect()
}

/// Tells whether `requests` holds a write.
fn has_written(requests: &[(u8, usize)]) -> bool {
    requests.iter().any(|&(command, _)| command >= 0x20)
}

/// The state is told from the index and, only when it can be ours, from the rest.
#[test]
fn state_of_the_macros_is_told_without_reading_those_of_others() {
    let before = [slot(0, 0, 2)];
    let after = [slot(0, 0, 2), slot(1, 20, 3)];
    let foreign = macros(&[(5, 40, 3)]);
    // The index of ours, but another key behind it.
    let mut others = macros(&[(0, 0, 2)]);
    others[406] = 0x69;
    for link in LINKS {
        for (stored, state, reads_all) in [
            (vec![0; 912], MacroState::Empty, false),
            (macros(&[(0, 0, 2)]), MacroState::Before, true),
            (macros(&[(0, 0, 2), (1, 20, 3)]), MacroState::After, true),
            (foreign.clone(), MacroState::Foreign, false),
            (others.clone(), MacroState::Foreign, true),
        ] {
            let (mut keyboard, transport) = connect(link).unwrap();
            transport.put_macros(&stored);

            let found = keyboard.check_macros(&before, &after).unwrap();

            assert_eq!(found.state, state, "{link:?}");
            let requests = transport.take_requests();
            assert!(!has_written(&requests));
            let read = offsets_of(&requests, READ_MACROS);
            assert_eq!(read.iter().any(|&offset| offset >= 400), reads_all);
        }
    }
    let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
    transport.put_macros(&foreign);
    let found = keyboard.check_macros(&[], &[]).unwrap();
    assert_eq!(found.ids, [MacroId(5)].into());
    assert!(
        offsets_of(&transport.take_requests(), READ_MACROS)
            .iter()
            .all(|&it| it < 400)
    );
}

#[test]
fn numbers_that_keys_name_and_that_have_a_macro_are_told_apart() {
    let (mut keyboard, transport) = connect(Link::Cable).unwrap();
    transport.put_macros(&macros(&[(1, 0, 2)]));
    transport.put(READ_KEYS, G_POSITION, [0x06, 1, 0, 0]);
    transport.put(READ_FN_KEYS, NO_KEY, [0x06, 7, 0, 0]);
    transport.put(READ_KEYS, F1_POSITION, [0x06, 9, 3, 3]);

    let layers = LAYERS.map(|layer| keyboard.stored_keys(layer).unwrap());
    let found = keyboard
        .check_macros(&[slot(1, 0, 2)], &[slot(1, 0, 2)])
        .unwrap();

    assert_eq!(found.state, MacroState::After);
    assert_eq!(found.ids, [MacroId(1)].into());
    let others = layers.map(|keys| keys.other_macros);
    assert_eq!(others, [[MacroId(9)].into(), [MacroId(7)].into()]);
}

#[test]
fn macros_are_written_as_the_whole_block_with_zeros_and_read_back() {
    for link in LINKS {
        for (before, after) in [
            (vec![], vec![(0, 0, 2)]),
            (vec![(0, 0, 2), (1, 20, 9)], vec![(0, 0, 2)]),
            (vec![(0, 0, 2)], vec![]),
        ] {
            let slots = |macros: &[(u8, u8, u8)]| -> Vec<MacroSlot> {
                let slots = macros.iter();
                slots
                    .map(|&(id, offset, taps)| slot(id, offset.into(), taps.into()))
                    .collect()
            };
            let (mut keyboard, transport) = connect(link).unwrap();
            transport.put_macros(&macros(&before));

            let outcome = keyboard.set_macros(&slots(&before), &slots(&after));

            assert_eq!(outcome.unwrap(), TableOutcome::Stored);
            assert_eq!(transport.block(READ_MACROS), macros(&after));
            let requests = transport.take_requests();
            assert_eq!(offsets_of(&requests, WRITE_MACROS), macro_offsets(link));
            // The tables are read only when a macro goes.
            let goes = before.len() > after.len();
            assert_eq!(!offsets_of(&requests, READ_KEYS).is_empty(), goes);
            assert_eq!(!offsets_of(&requests, READ_FN_KEYS).is_empty(), goes);

            // What is there already is written again: only its end may be missing.
            let outcome = keyboard.set_macros(&slots(&before), &slots(&after));
            assert_eq!(outcome.unwrap(), TableOutcome::Stored);
            let requests = transport.take_requests();
            assert_eq!(offsets_of(&requests, WRITE_MACROS), macro_offsets(link));
        }
    }
}

#[test]
fn macros_of_another_program_are_never_written_over() {
    let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
    let foreign = macros(&[(5, 40, 3)]);
    transport.put_macros(&foreign);

    for before in [vec![], vec![slot(0, 0, 2)]] {
        let outcome = keyboard.set_macros(&before, &[slot(0, 0, 3)]).unwrap();

        assert_eq!(outcome, TableOutcome::ChangedMeanwhile);
    }
    assert_eq!(transport.block(READ_MACROS), foreign);
    assert!(!has_written(&transport.take_requests()));
}

#[test]
fn macro_that_any_record_names_is_not_taken_away() {
    for command in [READ_KEYS, READ_FN_KEYS] {
        for position in [G_POSITION, NO_KEY, F1_POSITION, LAST_POSITION] {
            // Also in a way of playing that is not known.
            for mode in [0, 9] {
                let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
                transport.put_macros(&macros(&[(0, 0, 2), (1, 20, 3)]));
                transport.put(command, position, [0x06, 1, mode, 0]);

                let both = [slot(0, 0, 2), slot(1, 20, 3)];
                let outcome = keyboard.set_macros(&both, &both[..1]).unwrap();

                assert_eq!(outcome, TableOutcome::ChangedMeanwhile);
                assert!(!has_written(&transport.take_requests()));
                // The other one may go.
                let outcome = keyboard.set_macros(&both, &both[1..]).unwrap();
                assert_eq!(outcome, TableOutcome::Stored);
            }
        }
    }
}

#[test]
fn key_whose_macro_is_missing_already_holds_up_no_write() {
    let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
    transport.put_macros(&macros(&[(0, 0, 2)]));
    transport.put(READ_KEYS, G_POSITION, [0x06, 50, 0, 0]);

    let outcome = keyboard.set_macros(&[slot(0, 0, 2)], &[]).unwrap();

    assert_eq!(outcome, TableOutcome::Stored);
    assert_eq!(transport.block(READ_MACROS), [0; 912]);
}

#[test]
fn slots_that_do_not_fit_send_nothing() {
    let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
    let too_long = [slot(0, 0, 64)];

    let checked = keyboard.check_macros(&too_long, &[]);
    let set = keyboard.set_macros(&[], &too_long).unwrap_err();

    assert!(matches!(checked, Err(Error::Protocol { .. })));
    assert!(matches!(set.error, Error::Protocol { .. }) && !set.was_sent);
    assert_eq!(transport.take_requests(), []);
}

#[test]
fn write_that_misses_one_packet_is_sent_whole_once_more() {
    for link in LINKS {
        for offset in macro_offsets(link) {
            let (mut keyboard, transport) = connect(link).unwrap();
            transport.put_macros(&macros(&[(0, 0, 2), (1, 20, 9)]));
            transport.script(Script {
                missed: Some((WRITE_MACROS, offset, 3)),
                ..Script::default()
            });

            let outcome = keyboard
                .set_macros(
                    &[slot(0, 0, 2), slot(1, 20, 9)],
                    &[slot(0, 0, 2), slot(2, 20, 12)],
                )
                .unwrap();

            assert_eq!(outcome, TableOutcome::Stored);
            let expected = macros(&[(0, 0, 2), (2, 20, 12)]);
            assert_eq!(transport.block(READ_MACROS), expected, "{offset}");
            let writes = offsets_of(&transport.take_requests(), WRITE_MACROS);
            assert!(writes.ends_with(&macro_offsets(link)));
        }
    }
}

#[test]
fn write_that_breaks_off_at_any_packet_can_be_told_and_finished_on_the_other_link() {
    let before = [slot(0, 0, 2), slot(1, 20, 9)];
    let after = [slot(0, 0, 2), slot(2, 20, 12)];
    let blocks = [
        macros(&[(0, 0, 2), (1, 20, 9)]),
        macros(&[(0, 0, 2), (2, 20, 12)]),
    ];
    for (link, other) in [(Link::Receiver, Link::Cable), (Link::Cable, Link::Receiver)] {
        for offset in macro_offsets(link) {
            let (mut keyboard, transport) = connect(link).unwrap();
            transport.put_macros(&blocks[0]);
            transport.script(Script {
                missed: Some((WRITE_MACROS, offset, 3)),
                falls_silent: true,
                ..Script::default()
            });

            let failed = keyboard.set_macros(&before, &after).unwrap_err();

            assert!(failed.was_sent, "{offset}");
            assert!(matches!(failed.error, Error::Timeout));

            transport.wake();
            let mut keyboard = SonixKeyboard::connect(transport.clone(), other, None).unwrap();
            let state = keyboard.check_macros(&before, &after).unwrap().state;
            let expected = match transport.block(READ_MACROS) {
                block if block == blocks[0] => MacroState::Before,
                block if block == blocks[1] => MacroState::After,
                _ => MacroState::Mixed,
            };
            assert_eq!(state, expected, "{offset}");
            let outcome = keyboard.set_macros(&before, &after).unwrap();
            assert_eq!(outcome, TableOutcome::Stored);
            assert_eq!(transport.block(READ_MACROS), blocks[1]);
        }
    }
}

/// The last packets hold zeros before and after, so the block reads as wanted although its
/// end never came.
#[test]
fn write_without_its_end_is_finished_by_the_next_one() {
    let after = [slot(0, 0, 2)];
    for keeps_only_whole in [false, true] {
        for (before, wanted) in [(&[][..], &after[..]), (&after, &[])] {
            for link in LINKS {
                for offset in macro_offsets(link) {
                    let (mut keyboard, transport) = connect(link).unwrap();
                    let stored = if before.is_empty() {
                        &[][..]
                    } else {
                        &[(0, 0, 2)]
                    };
                    transport.put_macros(&macros(stored));
                    if keeps_only_whole {
                        transport.keep_only_whole_blocks();
                    }
                    transport.script(Script {
                        missed: Some((WRITE_MACROS, offset, 3)),
                        falls_silent: true,
                        ..Script::default()
                    });
                    assert!(keyboard.set_macros(before, wanted).unwrap_err().was_sent);
                    transport.wake();
                    transport.take_requests();

                    let outcome = keyboard.set_macros(before, wanted).unwrap();

                    assert_eq!(outcome, TableOutcome::Stored);
                    let writes = offsets_of(&transport.take_requests(), WRITE_MACROS);
                    assert_eq!(writes, macro_offsets(link));
                    transport.restart();
                    let expected = if wanted.is_empty() {
                        &[][..]
                    } else {
                        &[(0, 0, 2)]
                    };
                    assert_eq!(transport.block(READ_MACROS), macros(expected), "{offset}");
                }
            }
        }
    }
}

#[test]
fn failure_before_the_first_packet_says_that_nothing_was_sent() {
    // A read of the index, of the rest and of a table that gets no answer.
    for missed in [
        (READ_MACROS, 0, 3),
        (READ_MACROS, 400, 3),
        (READ_FN_KEYS, 48, 3),
    ] {
        let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
        transport.put_macros(&macros(&[(0, 0, 2)]));
        transport.script(Script {
            missed: Some(missed),
            ..Script::default()
        });

        let failed = keyboard.set_macros(&[slot(0, 0, 2)], &[]).unwrap_err();

        assert!(!failed.was_sent, "{missed:?}");
        assert!(!has_written(&transport.take_requests()));
    }
}

#[test]
fn packet_that_the_transport_fails_to_send_counts_as_sent() {
    let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
    transport.script(Script {
        broken: Some((WRITE_MACROS, 0)),
        ..Script::default()
    });

    let failed = keyboard.set_macros(&[], &[slot(0, 0, 2)]).unwrap_err();

    assert!(failed.was_sent);
    assert!(matches!(failed.error, Error::Transport { .. }));
}

#[test]
fn macros_that_change_after_a_write_that_broke_off_are_an_error_that_says_so() {
    // Another program stores its own macro, or gives a key the one that goes.
    let changes: [Meddling; 2] = [
        |blocks| {
            blocks.insert(READ_MACROS, macros(&[(5, 40, 3)]));
        },
        |blocks| {
            let table = blocks.get_mut(&READ_KEYS).unwrap();
            table[NO_KEY * 4..][..4].copy_from_slice(&[0x06, 1, 0, 0]);
        },
    ];
    for change in changes {
        let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
        transport.put_macros(&macros(&[(1, 0, 9)]));
        transport.script(Script {
            // The first packet, so the entry of the macro is still there.
            missed: Some((WRITE_MACROS, 0, 3)),
            meanwhile: Some(change),
            ..Script::default()
        });

        let failed = keyboard.set_macros(&[slot(1, 0, 9)], &[]).unwrap_err();

        assert!(failed.was_sent);
        assert!(matches!(failed.error, Error::Protocol { .. }));
        assert_eq!(offsets_of(&transport.take_requests(), WRITE_MACROS), [0; 3]);
    }
}

#[test]
fn macros_that_are_read_back_differently_are_an_error_without_their_bytes() {
    let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
    transport.script(Script {
        wrong: Some(406),
        ..Script::default()
    });

    let failed = keyboard.set_macros(&[], &[slot(0, 0, 2)]).unwrap_err();

    assert!(failed.was_sent);
    assert_eq!(
        failed.to_string(),
        "protocol error: the macros differ at offset 406 after a write"
    );
    for text in [format!("{failed:?}"), format!("{:?}", slot(0, 0, 2))] {
        assert!(TYPED.iter().all(|typed| !text.contains(typed)), "{text}");
    }
}

/// It happened on the real keyboard with the table of keys: the first change after a write that
/// broke off read back as before, the next one was kept.
#[test]
fn write_that_the_keyboard_confirms_and_does_not_keep_is_sent_once_more() {
    let nothing = StoredWork::Set(KeyWork::Nothing);
    for link in LINKS {
        for (times, is_kept) in [(1, true), (2, false)] {
            let unkept = |command| Script {
                unkept: Some((command, times)),
                ..Script::default()
            };
            let (mut keyboard, transport) = connect(link).unwrap();
            transport.put(READ_KEYS, G_POSITION, [0x02, 0, 0, 0]);

            transport.script(unkept(WRITE_MACROS));
            let stored = keyboard.set_macros(&[], &[slot(0, 0, 2)]);
            assert_eq!(stored.is_ok(), is_kept, "{stored:?}");
            let starts = offsets_of(&transport.take_requests(), WRITE_MACROS);
            assert_eq!(starts, macro_offsets(link).repeat(2));

            transport.put_macros(&macros(&[(0, 0, 2)]));
            transport.script(unkept(WRITE_KEYS));
            let given = keyboard.change_key(&give(KeyLayer::Plain, nothing, 0));
            assert_eq!(given.is_ok(), is_kept, "{given:?}");
            assert_eq!(transport.macro_records(), usize::from(is_kept));

            transport.script(unkept(WRITE_MACROS));
            let removed = keyboard.remove_macros();
            assert_eq!(removed.is_ok(), is_kept, "{removed:?}");
            assert_eq!(transport.macro_records(), 0);
        }
    }
}

/// The whole write after one that broke off is the one that is not kept, so both can happen
/// in one change.
#[test]
fn change_whose_first_write_broke_off_and_whose_second_is_not_kept_is_stored() {
    let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
    transport.put(READ_KEYS, G_POSITION, [0x02, 0, 0, 0]);
    transport.put_macros(&macros(&[(0, 0, 2)]));
    transport.script(Script {
        missed: Some((WRITE_KEYS, 48, 3)),
        unkept: Some((WRITE_KEYS, 1)),
        ..Script::default()
    });

    let nothing = StoredWork::Set(KeyWork::Nothing);
    let given = keyboard.change_key(&give(KeyLayer::Plain, nothing, 0));

    assert_eq!(given.unwrap(), TableOutcome::Stored);
    assert_eq!(transport.macro_records(), 1);
}

#[test]
fn key_gets_a_macro_only_when_the_index_has_it_right_before() {
    for layer in LAYERS {
        let (command, write) = match layer {
            KeyLayer::Plain => (READ_KEYS, WRITE_KEYS),
            KeyLayer::WithFn => (READ_FN_KEYS, WRITE_FN_KEYS),
        };
        let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
        transport.put(command, G_POSITION, [0x02, 0, 0, 0]);
        let nothing = StoredWork::Set(KeyWork::Nothing);
        transport.put_macros(&macros(&[(1, 0, 2)]));

        let missing = keyboard.change_key(&give(layer, nothing, 0)).unwrap();
        assert_eq!(missing, TableOutcome::ChangedMeanwhile);
        assert!(!has_written(&transport.take_requests()));

        let there = keyboard.change_key(&give(layer, nothing, 1)).unwrap();
        assert_eq!(there, TableOutcome::Stored);
        assert_eq!(
            transport.block(command)[G_POSITION * 4..][..4],
            [6, 1, 0, 0]
        );
        let requests = transport.take_requests();
        let first_write = requests.iter().position(|(it, _)| *it == write).unwrap();
        assert_eq!(requests[first_write - 1], (READ_MACROS, 384));

        // Also when the key names it already.
        transport.put_macros(&[0; 912]);
        let again = keyboard.change_key(&give(layer, nothing, 1)).unwrap();
        assert_eq!(again, TableOutcome::ChangedMeanwhile);
        assert!(!has_written(&transport.take_requests()));
    }
}

#[test]
fn key_that_changes_after_a_write_that_broke_off_is_an_error() {
    // Another program removes the macros before the packet with G came, or gives G other
    // work after it came.
    let g_packet = G_POSITION * 4 / 24 * 24;
    let changes: [(usize, Meddling); 2] = [
        (g_packet, |blocks| {
            blocks.insert(READ_MACROS, vec![0; 912]);
        }),
        (g_packet + 24, |blocks| {
            let table = blocks.entry(READ_KEYS).or_default();
            table[G_POSITION * 4..][..4].copy_from_slice(&[0x03, 0xE2, 0, 0]);
        }),
    ];
    for (offset, change) in changes {
        let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
        transport.put(READ_KEYS, G_POSITION, [0x02, 0, 0, 0]);
        transport.put_macros(&macros(&[(1, 0, 2)]));
        transport.script(Script {
            missed: Some((WRITE_KEYS, offset, 3)),
            meanwhile: Some(change),
            ..Script::default()
        });

        let nothing = StoredWork::Set(KeyWork::Nothing);
        let result = keyboard.change_key(&give(KeyLayer::Plain, nothing, 1));

        assert!(matches!(result, Err(Error::Protocol { .. })), "{result:?}");
        assert_eq!(transport.macro_records(), 0);
        let writes = offsets_of(&transport.take_requests(), WRITE_KEYS);
        assert!(writes.ends_with(&[offset; 3]), "{writes:?}");
    }
}

#[test]
fn key_whose_write_breaks_off_after_its_packet_is_written_whole_once_more() {
    let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
    transport.put(READ_KEYS, G_POSITION, [0x02, 0, 0, 0]);
    transport.put_macros(&macros(&[(1, 0, 2)]));
    transport.keep_only_whole_blocks();
    transport.script(Script {
        missed: Some((WRITE_KEYS, 504, 3)),
        ..Script::default()
    });

    let nothing = StoredWork::Set(KeyWork::Nothing);
    let outcome = keyboard.change_key(&give(KeyLayer::Plain, nothing, 1));

    assert_eq!(outcome.unwrap(), TableOutcome::Stored);
    transport.restart();
    assert_eq!(transport.macro_records(), 1);
}

/// The table reads as wanted after the packet with the key, although its end never came.
#[test]
fn change_of_a_key_without_its_end_is_finished_by_the_same_call() {
    let after_g = G_POSITION * 4 / 24 * 24 + 24;
    // The last one plays its macro in a way that is not known.
    for (record, frees_the_key) in [
        ([0x02, 0, 0, 0], false),
        ([0x06, 0, 0, 0], true),
        ([0x06, 0, 9, 0], true),
    ] {
        for offset in (after_g..512).step_by(24) {
            let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
            transport.put(READ_KEYS, G_POSITION, record);
            transport.put_macros(&macros(&[(0, 0, 2)]));
            let seen = keyboard.stored_keys(KeyLayer::Plain).unwrap().works[&G];
            let mut change = give(KeyLayer::Plain, seen, 0);
            if frees_the_key {
                change.wanted = None;
            }
            transport.keep_only_whole_blocks();
            transport.script(Script {
                missed: Some((WRITE_KEYS, offset, 3)),
                falls_silent: true,
                ..Script::default()
            });
            keyboard.change_key(&change).unwrap_err();
            transport.wake();
            transport.take_requests();

            let outcome = keyboard.change_key(&change).unwrap();

            assert_eq!(outcome, TableOutcome::Stored);
            let writes = offsets_of(&transport.take_requests(), WRITE_KEYS);
            assert_eq!(writes.len(), 22, "{offset}");
            transport.restart();
            assert_eq!(transport.macro_records(), usize::from(!frees_the_key));
        }
    }
}

#[test]
fn key_whose_macro_is_missing_can_get_its_default() {
    let (mut keyboard, transport) = connect(Link::Receiver).unwrap();
    transport.put(READ_KEYS, G_POSITION, [0x06, 50, 0, 0]);
    let seen = keyboard.stored_keys(KeyLayer::Plain).unwrap().works[&G];
    let change = KeyChange {
        wanted: None,
        ..give(KeyLayer::Plain, seen, 0)
    };

    assert_eq!(keyboard.change_key(&change).unwrap(), TableOutcome::Stored);
    assert_eq!(transport.macro_records(), 0);
}

/// Connects a keyboard with macros of another program, on keys and beside them, some of
/// them missing.
fn crowded(link: Link) -> Result<(SonixKeyboard<BoardTransport>, BoardTransport)> {
    let (keyboard, transport) = connect(link)?;
    let mut stored = macros(&[(5, 40, 3), (99, 100, 9)]);
    // A damaged entry, and something behind the macros.
    stored[24..28].copy_from_slice(&[0xFF; 4]);
    stored[911] = 0x68;
    transport.put_macros(&stored);
    for command in [READ_KEYS, READ_FN_KEYS] {
        for (position, record) in [
            (G_POSITION, [0x06, 5, 0, 0]),
            (NO_KEY, [0x06, 99, 1, 3]),
            (F1_POSITION, [0x06, 50, 2, 0]),
            (87, [0x06, 200, 9, 9]),
            (106, [0x06, 6, 0, 0]),
            (LAST_POSITION, [0x06, 5, 0, 0]),
        ] {
            transport.put(command, position, record);
        }
    }
    transport.take_requests();
    Ok((keyboard, transport))
}

#[test]
fn removing_the_macros_leaves_zeros_and_no_key_that_names_one() {
    for link in LINKS {
        let (mut keyboard, transport) = crowded(link).unwrap();

        keyboard.remove_macros().unwrap();

        assert_eq!(transport.block(READ_MACROS), [0; 912]);
        assert_eq!(transport.macro_records(), 0);
        for command in [READ_KEYS, READ_FN_KEYS] {
            let table = transport.block(command);
            for (position, record) in [
                (G_POSITION, [0x02, 0, 0x0A, 0]),
                (NO_KEY, [0x02, 0, 0, 0]),
                (F1_POSITION, [0x02, 0, 0x3A, 0]),
                // Del with Fn does not get its reset back.
                (106, [0x02, 0, 0x4C, 0]),
                (LAST_POSITION, [0x02, 0, 0, 0]),
                // A record that is no macro stays.
                (60, [0x03, 0, 60, 0]),
            ] {
                assert_eq!(table[position * 4..][..4], record, "{position}");
            }
        }
        // First the tables, then the block, of which nothing was read before.
        let requests = transport.take_requests();
        let first = requests.iter().position(|(it, _)| *it == WRITE_MACROS);
        let (tables, block) = requests.split_at(first.unwrap());
        assert_eq!(offsets_of(tables, READ_MACROS), [0; 0]);
        assert_ne!(offsets_of(tables, WRITE_KEYS), [0; 0]);
        assert_ne!(offsets_of(tables, WRITE_FN_KEYS), [0; 0]);
        assert_eq!(offsets_of(block, WRITE_MACROS), macro_offsets(link));
    }
}

#[test]
fn removing_that_breaks_off_anywhere_can_be_done_again() {
    let packets = |command, end: usize| (0..end).step_by(24).map(move |it| (command, it));
    let points = packets(WRITE_KEYS, 512)
        .chain(packets(WRITE_FN_KEYS, 512))
        .chain(
            macro_offsets(Link::Receiver)
                .into_iter()
                .map(|it| (WRITE_MACROS, it)),
        );
    for (command, offset) in points {
        for (falls_silent, keeps_only_whole) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let (mut keyboard, transport) = crowded(Link::Receiver).unwrap();
            if keeps_only_whole {
                transport.keep_only_whole_blocks();
            }
            transport.script(Script {
                missed: Some((command, offset, 3)),
                falls_silent,
                ..Script::default()
            });

            let result = keyboard.remove_macros();

            assert_eq!(result.is_err(), falls_silent, "{command:02x} {offset}");
            transport.wake();
            if falls_silent {
                transport.take_requests();
                keyboard.remove_macros().unwrap();
                // Also the tables that name no macro any more: their end may be missing.
                let requests = transport.take_requests();
                for write in [WRITE_KEYS, WRITE_FN_KEYS] {
                    assert_eq!(offsets_of(&requests, write).len(), 22);
                }
            }
            transport.restart();
            assert_eq!(transport.block(READ_MACROS), [0; 912]);
            assert_eq!(transport.macro_records(), 0);
        }
    }
}

#[test]
fn keyboard_that_waits_is_sent_nothing_about_macros() {
    let transport = BoardTransport::default();
    transport.0.borrow_mut().is_silent = true;
    let model = mygearpanel_sonix::MODELS[0];
    let mut keyboard =
        SonixKeyboard::connect(transport.clone(), Link::Receiver, Some(model)).unwrap();
    transport.take_requests();

    let set = keyboard.set_macros(&[], &[slot(0, 0, 2)]).unwrap_err();

    assert!(matches!(set.error, Error::Timeout) && !set.was_sent);
    assert!(matches!(
        keyboard.check_macros(&[], &[]),
        Err(Error::Timeout)
    ));
    assert!(matches!(keyboard.remove_macros(), Err(Error::Timeout)));
    assert_eq!(transport.take_requests(), []);
}

/// Returns a keyboard on `link` where G plays a macro, and a table of a backup in which G
/// types itself, F1 is the mute key and another key played a macro.
fn before_restore(link: Link) -> Result<(SonixKeyboard<BoardTransport>, BoardTransport, KeyTable)> {
    let (keyboard, transport) = connect(link)?;
    transport.put_macros(&macros(&[(5, 0, 3)]));
    let mut table = transport.block(READ_KEYS);
    for (position, record) in [
        (G_POSITION, [0x02, 0, 0x0A, 0]),
        (F1_POSITION, [0x03, 0xE2, 0, 0]),
        (87, [0x06, 9, 0, 0]),
    ] {
        table[position * 4..][..4].copy_from_slice(&record);
    }
    for command in [READ_KEYS, READ_FN_KEYS] {
        transport.put(command, G_POSITION, [0x06, 5, 0, 0]);
    }
    transport.take_requests();
    Ok((keyboard, transport, KeyTable(table)))
}

#[test]
fn restored_keys_leave_the_macros_alone() {
    for (link, layer) in LINKS
        .into_iter()
        .flat_map(|it| LAYERS.map(|layer| (it, layer)))
    {
        let (mut keyboard, transport, table) = before_restore(link).unwrap();
        let macros_before = transport.block(READ_MACROS);

        let changes = keyboard.compare_keys(layer, &table).unwrap();

        assert!(!has_written(&transport.take_requests()));
        assert_eq!((changes.kept_macros, changes.lost_macros), (1, 1));
        // F1 with Fn is fixed.
        let is_plain = layer == KeyLayer::Plain;
        assert_eq!(changes.changed, if is_plain { 2 } else { 1 });

        keyboard.restore_keys(layer, &table).unwrap();

        let requests = transport.take_requests();
        assert!(requests.iter().all(|&(it, _)| it != WRITE_MACROS));
        assert_eq!(transport.block(READ_MACROS), macros_before);
        let command = if is_plain { READ_KEYS } else { READ_FN_KEYS };
        let stored = transport.block(command);
        assert_eq!(stored[G_POSITION * 4..][..4], [0x06, 5, 0, 0]);
        assert_ne!(stored[87 * 4], 0x06);
        assert_eq!(keyboard.compare_keys(layer, &table).unwrap().changed, 0);
    }
}

#[test]
fn restore_of_the_keys_that_breaks_off_anywhere_can_be_done_again() {
    for offset in (0..512).step_by(24) {
        for falls_silent in [false, true] {
            let (mut keyboard, transport, table) = before_restore(Link::Receiver).unwrap();
            transport.keep_only_whole_blocks();
            transport.script(Script {
                missed: Some((WRITE_KEYS, offset, 3)),
                falls_silent,
                ..Script::default()
            });

            let result = keyboard.restore_keys(KeyLayer::Plain, &table);

            assert_eq!(result.is_err(), falls_silent, "{offset}");
            transport.wake();
            if falls_silent {
                keyboard.restore_keys(KeyLayer::Plain, &table).unwrap();
            }
            transport.restart();
            let changes = keyboard.compare_keys(KeyLayer::Plain, &table).unwrap();
            assert_eq!(changes.changed, 0, "{offset}");
        }
    }
}
