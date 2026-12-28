//! The two tables of keys and the macros of the recording, for the tests.

use std::time::Duration;

use mygearpanel_core::{KeyMacro, KeyUsage, MacroEvent, MacroId, MacroSlot};

/// The table with Fn, as it was found and as it is from the factory.
// capture: docs/protocols/captures/sonix-alu104-onionite.md, Keys with Fn, whole table,
// receiver
const FN_KEYS: &str = "
02 00 29 00 02 00 3a 00 02 00 3b 00 02 00 3c 00 02 00 3d 00 02 00 3e 00 02 00 3f 00 02 00 40 00
02 00 41 00 02 00 42 00 02 00 43 00 02 00 44 00 02 00 45 00 03 e9 00 00 03 ea 00 00 03 e2 00 00
02 00 35 00 0d 00 00 02 0d 00 00 03 0d 00 00 04 0d 00 00 05 02 00 22 00 02 00 23 00 02 00 24 00
02 00 25 00 02 00 26 00 02 00 27 00 02 00 2d 00 02 00 2e 00 02 00 53 00 02 00 54 00 02 00 55 00
02 00 2b 00 02 00 14 00 02 00 1a 00 02 00 08 00 02 00 15 00 02 00 17 00 02 00 1c 00 02 00 18 00
02 00 0c 00 02 00 12 00 0d 00 00 4b 02 00 2f 00 02 00 30 00 02 00 5f 00 02 00 60 00 02 00 61 00
02 00 39 00 02 00 04 00 0d 00 00 66 02 00 07 00 02 00 09 00 02 00 0a 00 02 00 0b 00 02 00 0d 00
02 00 0e 00 02 00 0f 00 02 00 33 00 02 00 34 00 02 00 31 00 02 00 5c 00 02 00 5d 00 02 00 5e 00
02 00 e1 00 02 00 1d 00 02 00 1b 00 02 00 06 00 02 00 19 00 0d 00 00 07 02 00 11 00 02 00 10 00
02 00 36 00 02 00 37 00 02 00 38 00 0d 00 00 0b 0d 00 00 0c 02 00 59 00 02 00 5a 00 02 00 5b 00
02 00 e0 00 0d 00 00 16 0d 00 00 9e 0d 00 00 07 02 00 e6 00 02 00 af 00 02 00 65 00 02 00 e4 00
0d 00 00 10 0d 00 00 0e 0d 00 00 0d 0d 00 00 0f 02 00 2a 00 02 00 62 00 02 00 63 00 02 00 58 00
03 92 01 00 02 00 32 00 02 00 64 00 0d 00 00 11 02 00 47 00 02 00 e7 00 02 00 48 00 02 00 49 00
02 00 4a 00 02 00 4b 00 0d 00 00 01 02 00 4d 00 02 00 4e 00 02 00 56 00 02 00 57 00 02 00 ae 00
02 00 85 00 02 00 87 00 02 00 89 00 02 00 88 00 02 00 8a 00 02 00 8b 00 02 00 90 00 02 00 91 00
00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
";

// capture: docs/protocols/captures/sonix-alu104-onionite.md, Positions of the
// keys, receiver. The media keys are 00 here, see `keys`.
const USAGES: [u8; 120] = [
    0x29, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, //
    0x43, 0x44, 0x45, 0x00, 0x00, 0x00, 0x35, 0x1E, 0x1F, 0x20, //
    0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x53, //
    0x54, 0x55, 0x2B, 0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, //
    0x0C, 0x12, 0x13, 0x2F, 0x30, 0x5F, 0x60, 0x61, 0x39, 0x04, //
    0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, //
    0x31, 0x5C, 0x5D, 0x5E, 0xE1, 0x1D, 0x1B, 0x06, 0x19, 0x05, //
    0x11, 0x10, 0x36, 0x37, 0x38, 0xE5, 0x28, 0x59, 0x5A, 0x5B, //
    0xE0, 0xE3, 0xE2, 0x2C, 0xE6, 0xAF, 0x65, 0xE4, 0x50, 0x51, //
    0x52, 0x4F, 0x2A, 0x62, 0x63, 0x58, 0x00, 0x32, 0x64, 0x46, //
    0x47, 0xE7, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x56, //
    0x57, 0xAE, 0x85, 0x87, 0x89, 0x88, 0x8A, 0x8B, 0x90, 0x91,
];

/// Returns the table of keys as it was before any change, with the pair of A and D.
pub(crate) fn keys() -> Vec<u8> {
    let latest = [0x0B, 0x03, 0x04, 0x07];
    let mut table: Vec<u8> = USAGES
        .iter()
        .flat_map(|&usage| [0x02, 0x00, usage, 0x00])
        .collect();
    table.resize(512, 0);
    for (position, record) in [
        (13, [0x03, 0xE9, 0x00, 0x00]),
        (14, [0x03, 0xEA, 0x00, 0x00]),
        (15, [0x03, 0xE2, 0x00, 0x00]),
        (96, [0x03, 0x92, 0x01, 0x00]),
        (49, latest),
        (51, latest),
    ] {
        table[position * 4..][..4].copy_from_slice(&record);
    }
    table
}

/// Returns the table of keys with Fn.
pub(crate) fn fn_keys() -> Vec<u8> {
    bytes_of(FN_KEYS)
}

/// The packets of the second try that hold more than zeros, and the last one.
// capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing macros, receiver,
// second try
const MACRO_PACKETS: [&str; 6] = [
    "00 aa 25 18 00 00 00 00 00 90 01 00 00 98 01 00 00 a4 01 00 00 b0 01 00 00 bc 01 00 00 c8 01 00 00",
    "00 aa 25 18 90 01 00 00 00 02 00 00 00 e8 03 68 b0 04 00 00 00 30 75 69 b0 0a 00 69 30 04 00 00 00",
    "00 aa 25 18 a8 01 00 00 00 64 00 6a b0 64 00 6a 30 04 00 00 00 a0 0f e1 b0 0a 00 e1 30 04 00 00 00",
    "00 aa 25 18 c0 01 00 00 00 32 00 6b b0 32 00 6b 30 08 00 00 00 64 00 6c b0 2c 01 6c 30 bc 02 6d b0",
    "00 aa 25 18 d8 01 00 00 00 dc 05 6d 30 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
    "00 aa 25 08 88 03 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00",
];

/// Returns the captured packets that wrote macros and hold more than zeros, and the last
/// one of them.
pub(crate) fn macro_packets() -> Vec<Vec<u8>> {
    MACRO_PACKETS.map(bytes_of).into()
}

/// Returns the block of macros that the captured packets wrote.
pub(crate) fn macros() -> Vec<u8> {
    let mut block = vec![0; 912];
    for packet in macro_packets() {
        let offset = usize::from(u16::from_le_bytes([packet[4], packet[5]]));
        let len = usize::from(packet[3]);
        block[offset..offset + len].copy_from_slice(&packet[9..9 + len]);
    }
    block
}

/// Returns what the captured packets wrote: six macros with F13 to F18 and left Shift.
pub(crate) fn macro_slots() -> Vec<MacroSlot> {
    // Of each event the key, whether it goes down, and the stored pause.
    let slot = |id, offset, events: &[(u8, bool, u64)]| MacroSlot {
        id: MacroId(id),
        offset,
        contents: KeyMacro {
            events: events
                .iter()
                .map(|&(key, is_down, pause)| MacroEvent {
                    key: KeyUsage(key),
                    is_down,
                    pause_after: Duration::from_micros(pause * 1230),
                })
                .collect(),
        },
    };
    vec![
        slot(0, 0, &[(0x68, true, 1000)]),
        slot(1, 8, &[(0x69, true, 30_000), (0x69, false, 10)]),
        slot(2, 20, &[(0x6A, true, 100), (0x6A, false, 100)]),
        slot(3, 32, &[(0xE1, true, 4000), (0xE1, false, 10)]),
        slot(4, 44, &[(0x6B, true, 50), (0x6B, false, 50)]),
        slot(
            5,
            56,
            &[
                (0x6C, true, 100),
                (0x6C, false, 300),
                (0x6D, true, 700),
                (0x6D, false, 1500),
            ],
        ),
    ]
}

/// Returns the bytes in `text`, two digits for each.
fn bytes_of(text: &str) -> Vec<u8> {
    let bytes = text.split_ascii_whitespace();
    bytes
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect()
}
