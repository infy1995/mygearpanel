//! Blocks and status of the keyboard: building requests, parsing replies.
//!
//! Pure functions, no I/O. The byte layouts and their sources are in
//! `docs/protocols/sonix.md`.

use std::ops::Range;

use mygearpanel_core::{Battery, DebounceLevel, Error, Result, SleepTime};

use crate::models::Link;

/// First byte of every request, after the report ID.
const REQUEST: u8 = 0xAA;
/// First byte of every reply, after the report ID.
const REPLY: u8 = 0x55;
/// Command of the report that the keyboard is gone; it answers no request.
const COMMAND_GONE: u8 = 0xFC;
/// Command of the report that the pairs of keys were switched on or off; it answers
/// no request either.
const COMMAND_PAIRS_SWITCHED: u8 = 0xFA;
/// Bytes before the data in a request or a reply, with the report ID.
const HEADER_LEN: usize = 9;
/// Bytes at the start of [`Block::Info`] that hold everything the app needs.
const INFO_START_LEN: usize = 24;
/// Length of the longest report, one on the cable.
pub(crate) const MAX_REPORT_LEN: usize = HEADER_LEN + packet_len(Link::Cable);

/// Command that reads the macros.
const COMMAND_READ_MACROS: u8 = 0x15;
/// Command that writes the macros.
const COMMAND_WRITE_MACROS: u8 = 0x25;
/// Length of the index in front of the macros.
pub(crate) const MACRO_INDEX_LEN: usize = 400;
/// Length of the whole block of macros, as far as it is used.
pub(crate) const MACROS_LEN: usize = 912;

/// Mode "key colors" as the keyboard gives it; it is written as `0x80`.
pub(crate) const MODE_READ_KEY_COLORS: u8 = 0x14;
/// Mode "off" as the keyboard gives it; it is written as `0x00`.
pub(crate) const MODE_READ_OFF: u8 = 0x15;

/// A block of data in the keyboard.
///
/// The list is closed on purpose: no caller can build a request whose effect
/// is not written down in the protocol notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Block {
    /// Product ID and battery; it can only be read, and only its first packet
    /// is.
    Info,
    /// Sleep time and debounce level.
    Settings,
    /// Mode, color, brightness and speed of the light.
    Lighting,
    /// What each key does.
    Keys,
    /// What each key does together with Fn.
    FnKeys,
    /// The color of each key.
    KeyColors,
}

impl Block {
    /// Returns the number of bytes in the block.
    #[must_use]
    #[expect(
        clippy::len_without_is_empty,
        reason = "the length is fixed and never zero"
    )]
    pub const fn len(self) -> usize {
        match self {
            Self::Info => 48,
            Self::Settings => 56,
            Self::Lighting => 16,
            Self::Keys | Self::FnKeys | Self::KeyColors => 512,
        }
    }

    /// Returns where the packets of the block start on `link`, in the order in
    /// which they are sent.
    pub fn offsets(self, link: Link) -> impl Iterator<Item = usize> {
        (0..self.used_len(link)).step_by(packet_len(link))
    }

    /// Returns where the last packet that is sent on `link` ends: the end of the
    /// block, or of the first packet of [`Self::Info`]. The keyboard answers a
    /// read of that packet alone, and asking for the battery costs one request.
    fn used_len(self, link: Link) -> usize {
        match self {
            Self::Info => self.len().min(packet_len(link)),
            _ => self.len(),
        }
    }

    /// Returns the command that reads the block.
    const fn read_command(self) -> u8 {
        match self {
            Self::Info => 0x10,
            Self::Settings => 0x11,
            Self::Lighting => 0x13,
            Self::Keys => 0x12,
            Self::FnKeys => 0x16,
            Self::KeyColors => 0x14,
        }
    }

    /// Returns the command that writes the block, or `None` if it can only be
    /// read.
    const fn write_command(self) -> Option<u8> {
        match self {
            Self::Info => None,
            Self::Settings => Some(0x21),
            Self::Lighting => Some(0x23),
            Self::Keys => Some(0x22),
            Self::FnKeys => Some(0x26),
            Self::KeyColors => Some(0x24),
        }
    }
}

/// A part of the block of macros, which is no [`Block`]: its index can be read alone, and no
/// packet holds bytes of both parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MacroPart {
    /// Where each macro is.
    Index,
    /// The macros themselves.
    Contents,
}

impl MacroPart {
    /// Both parts, in the order in which they are sent.
    pub const ALL: [Self; 2] = [Self::Index, Self::Contents];

    /// Returns where the packets of this part start on `link`, in the order in which they
    /// are sent.
    pub fn offsets(self, link: Link) -> impl Iterator<Item = usize> {
        self.range().step_by(packet_len(link))
    }

    /// Returns where a packet of any part starts on any link, in no order.
    pub fn all_offsets() -> impl Iterator<Item = usize> {
        let links = [Link::Receiver, Link::Cable].into_iter();
        links.flat_map(|link| Self::ALL.into_iter().flat_map(move |it| it.offsets(link)))
    }

    /// Returns which bytes of the block the part has.
    const fn range(self) -> Range<usize> {
        match self {
            Self::Index => 0..MACRO_INDEX_LEN,
            Self::Contents => MACRO_INDEX_LEN..MACROS_LEN,
        }
    }
}

/// One packet of a block, sent by the keyboard as the answer to a request.
///
/// Every program that has the collection open gets every reply, so take the
/// data only through [`Reply::data_for`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reply<'a> {
    /// Command of the request it answers.
    pub command: u8,
    /// Where the data starts in the block.
    pub offset: usize,
    /// The data of this packet.
    pub data: &'a [u8],
}

impl<'a> Reply<'a> {
    /// Returns the data if this answers `request`, built by [`encode_read`] or
    /// [`encode_write`]: the same command, the same offset and exactly as many
    /// bytes as it asked for or wrote. Otherwise returns `None`.
    #[must_use]
    pub fn data_for(self, request: &[u8]) -> Option<&'a [u8]> {
        let &[_, REQUEST, command, data_len, offset_low, offset_high, ..] = request else {
            return None;
        };
        let offset = usize::from(u16::from_le_bytes([offset_low, offset_high]));
        let is_answer = self.command == command
            && self.offset == offset
            && self.data.len() == usize::from(data_len);
        is_answer.then_some(self.data)
    }
}

/// What the keyboard reports on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// The switch on the keyboard has left 2.4 GHz.
    Moved,
    /// The keyboard is gone from the receiver: asleep, or it follows
    /// [`Status::Moved`].
    Gone,
    /// The keyboard woke up or came back to the receiver.
    Awake,
    /// All pairs of keys were switched on (`true`) or off with Fn+S.
    PairsSwitched(bool),
}

/// What the device info says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Info {
    /// USB product ID of the keyboard itself, behind a receiver too.
    pub product_id: u16,
    /// Its battery.
    pub battery: Battery,
}

/// Builds the request that reads the packet at `offset` of `block`, one of
/// [`Block::offsets`].
///
/// # Errors
///
/// Returns [`Error::Protocol`] if no packet starts at `offset`.
pub fn encode_read(link: Link, block: Block, offset: usize) -> Result<Vec<u8>> {
    check_offset(link, block, offset)?;
    let rest = block.used_len(link) - offset;
    Ok(encode_header(link, block.read_command(), offset, rest))
}

/// Builds the request that writes the packet at `offset` of `block`, whose
/// whole new contents are `contents`.
///
/// The keyboard needs every packet of the block ([`Block::offsets`]), one
/// after the other, each after the reply to the one before.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `block` can only be read, `contents` is not
/// the whole block, no packet starts at `offset`, or `contents` is a lighting
/// block in the form in which the keyboard gives it.
pub fn encode_write(link: Link, block: Block, contents: &[u8], offset: usize) -> Result<Vec<u8>> {
    let command = block
        .write_command()
        .ok_or_else(|| protocol_error(format!("block {block:?} cannot be written")))?;
    check_len(block, contents)?;
    check_offset(link, block, offset)?;
    if block == Block::Lighting {
        check_lighting(contents)?;
    }
    let mut report = encode_header(link, command, offset, block.len() - offset);
    let data = &contents[offset..block.len().min(offset + packet_len(link))];
    report[HEADER_LEN..HEADER_LEN + data.len()].copy_from_slice(data);
    Ok(report)
}

/// Builds the request that reads the packet of the macros at `offset`, one of
/// [`MacroPart::offsets`].
///
/// # Errors
///
/// Returns [`Error::Protocol`] if no packet starts at `offset`.
pub(crate) fn encode_read_macros(link: Link, offset: usize) -> Result<Vec<u8>> {
    let packet = macro_packet(link, offset)?;
    Ok(encode_macro_header(link, COMMAND_READ_MACROS, &packet))
}

/// Builds the request that writes the packet of the macros at `offset`, when `contents` is
/// the whole block.
///
/// The keyboard needs every packet of both parts, the index first.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `contents` is not the whole block or no packet starts at
/// `offset`.
pub(crate) fn encode_write_macros(link: Link, contents: &[u8], offset: usize) -> Result<Vec<u8>> {
    if contents.len() != MACROS_LEN {
        return Err(protocol_error(format!(
            "the block of macros has {} bytes instead of {MACROS_LEN}",
            contents.len()
        )));
    }
    let packet = macro_packet(link, offset)?;
    let mut report = encode_macro_header(link, COMMAND_WRITE_MACROS, &packet);
    report[HEADER_LEN..HEADER_LEN + packet.len()].copy_from_slice(&contents[packet]);
    Ok(report)
}

/// Returns the reply in `report`, or `None` if it is another report or is
/// shorter than its length says.
// [0] report id 0x00  [1] 0x55  [2] command  [3] number of data bytes
// [4..6] offset (little endian)  [7] 1 in the last packet  [9..] data
#[must_use]
pub fn decode_reply(report: &[u8]) -> Option<Reply<'_>> {
    let (header, data) = report.split_at_checked(HEADER_LEN)?;
    let is_own_report = matches!(header[2], COMMAND_GONE | COMMAND_PAIRS_SWITCHED);
    if header[0] != 0x00 || header[1] != REPLY || is_own_report {
        return None;
    }
    Some(Reply {
        command: header[2],
        offset: usize::from(u16::from_le_bytes([header[4], header[5]])),
        data: data.get(..usize::from(header[3]))?,
    })
}

/// Returns the status in `report`, from the status collection or the request
/// collection, or `None` if it is another report.
// status collection: [0] report id 0x05  [1] 0xa6  [2..4] status
// request collection: [0] report id 0x00  [1] 0x55  [2] 0xfc  [3] 0x04
// or: [0] report id 0x00  [1] 0x55  [2] 0xfa  [3] 0x07  [4] 1 pairs on, 0 off
#[must_use]
pub const fn decode_status(report: &[u8]) -> Option<Status> {
    match report {
        [0x05, 0xA6, 0xFF, 0x01, ..] => Some(Status::Awake),
        [0x05, 0xA6, 0xFE, 0x02, ..] => Some(Status::Moved),
        [0x00, REPLY, COMMAND_GONE, 0x04, ..] => Some(Status::Gone),
        [
            0x00,
            REPLY,
            COMMAND_PAIRS_SWITCHED,
            0x07,
            state @ (0 | 1),
            ..,
        ] => Some(Status::PairsSwitched(*state == 1)),
        _ => None,
    }
}

/// Returns what the contents of [`Block::Info`] say, as far as they are read.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `contents` is shorter than a packet or the
/// battery level is above 100%.
// [6..8] product ID (little endian)  [17] battery in percent  [18] 1 charging
pub fn decode_info(contents: &[u8]) -> Result<Info> {
    let contents = info_start(contents)?;
    Ok(Info {
        product_id: u16::from_le_bytes([contents[6], contents[7]]),
        battery: Battery::new(contents[17], contents[18] == 1)?,
    })
}

/// Returns the firmware version in the contents of [`Block::Info`].
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `contents` is shorter than a packet.
// [8..10] version (little endian), its digits read as hexadecimal
pub fn decode_firmware_version(contents: &[u8]) -> Result<String> {
    let contents = info_start(contents)?;
    Ok(format!("{:x}.{:02x}", contents[9], contents[8]))
}

/// Returns the sleep time in the contents of [`Block::Settings`].
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `settings` is not the whole block or the
/// time is above [`SleepTime::MAX`].
// [3] minutes, 0 = never
pub fn sleep_minutes(settings: &[u8]) -> Result<SleepTime> {
    check_len(Block::Settings, settings)?;
    match settings[3] {
        0 => Ok(SleepTime::NEVER),
        minutes => SleepTime::after_minutes(minutes)
            .map_err(|_| protocol_error(format!("unknown sleep time {minutes}"))),
    }
}

/// Returns the contents of [`Block::Settings`] with `time` as the sleep time
/// and everything else as it is in `settings`.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `settings` is not the whole block.
// [3] minutes, 0 = never
pub fn with_sleep_minutes(settings: &[u8], time: SleepTime) -> Result<Vec<u8>> {
    check_len(Block::Settings, settings)?;
    let mut changed = settings.to_vec();
    changed[3] = time.minutes().unwrap_or(0);
    Ok(changed)
}

/// Returns the debounce level in the contents of [`Block::Settings`], or `None` if
/// the number there is not a known level.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `settings` is not the whole block.
// [4] level
pub fn debounce_level(settings: &[u8]) -> Result<Option<DebounceLevel>> {
    check_len(Block::Settings, settings)?;
    Ok(DebounceLevel::new(settings[4]).ok())
}

/// Returns the contents of [`Block::Settings`] with `level` as the debounce level
/// and everything else as it is in `settings`.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `settings` is not the whole block.
// [4] level
pub fn with_debounce_level(settings: &[u8], level: DebounceLevel) -> Result<Vec<u8>> {
    check_len(Block::Settings, settings)?;
    let mut changed = settings.to_vec();
    changed[4] = level.get();
    Ok(changed)
}

/// Returns the number of data bytes in a full packet.
const fn packet_len(link: Link) -> usize {
    match link {
        Link::Receiver => 24,
        Link::Cable => 56,
    }
}

/// Builds a request without data for the packet at `start` of a block that has `rest`
/// bytes from there on.
// [0] report id 0x00  [1] 0xaa  [2] command  [3] number of data bytes
// [4..6] offset (little endian)  [7] 1 in the last packet  [9..] data
fn encode_header(link: Link, command: u8, start: usize, rest: usize) -> Vec<u8> {
    let data_len = rest.min(packet_len(link));
    let mut report = vec![0; HEADER_LEN + packet_len(link)];
    report[1] = REQUEST;
    report[2] = command;
    // Both numbers fit: a packet has at most 56 bytes, a block 912.
    report[3] = data_len.to_le_bytes()[0];
    report[4..6].copy_from_slice(&start.to_le_bytes()[..2]);
    report[7] = u8::from(data_len == rest);
    report
}

/// Builds a request without data for `packet` of the macros.
// [7] 1 only in the last packet of the macros, not in that of the index
fn encode_macro_header(link: Link, command: u8, packet: &Range<usize>) -> Vec<u8> {
    let mut report = encode_header(link, command, packet.start, packet.len());
    report[7] = u8::from(packet.end == MACROS_LEN);
    report
}

/// Returns which bytes of the macros the packet at `offset` holds.
fn macro_packet(link: Link, offset: usize) -> Result<Range<usize>> {
    let mut parts = MacroPart::ALL.into_iter();
    parts
        .find(|part| part.offsets(link).any(|start| start == offset))
        .map(|part| offset..part.range().end.min(offset + packet_len(link)))
        .ok_or_else(|| protocol_error(format!("no packet of the macros starts at {offset}")))
}

/// Checks that a packet of `block` starts at `offset`.
fn check_offset(link: Link, block: Block, offset: usize) -> Result<()> {
    if block.offsets(link).any(|start| start == offset) {
        Ok(())
    } else {
        Err(protocol_error(format!(
            "no packet of block {block:?} starts at {offset}"
        )))
    }
}

/// Returns the start of the contents of [`Block::Info`].
fn info_start(contents: &[u8]) -> Result<&[u8; INFO_START_LEN]> {
    contents
        .first_chunk()
        .ok_or_else(|| protocol_error(format!("device info has only {} bytes", contents.len())))
}

/// Checks that `contents` is as long as the whole `block`.
pub(crate) fn check_len(block: Block, contents: &[u8]) -> Result<()> {
    if contents.len() == block.len() {
        Ok(())
    } else {
        Err(protocol_error(format!(
            "block {block:?} has {} bytes instead of {}",
            contents.len(),
            block.len()
        )))
    }
}

/// Checks that the lighting block `contents` has the form for a write. The
/// keyboard gives another one, mostly without a color and for two modes with a wrong
/// number, which must never be written back.
// [0] mode  [4] 0xff  [14..16] 0xaa 0x55
fn check_lighting(contents: &[u8]) -> Result<()> {
    let has_read_mode = matches!(contents[0], MODE_READ_KEY_COLORS | MODE_READ_OFF);
    if has_read_mode || contents[4] != 0xFF || contents[14..16] != [0xAA, 0x55] {
        return Err(protocol_error(format!(
            "lighting block {contents:02x?} is not in the form for a write"
        )));
    }
    Ok(())
}

/// Returns a protocol error with `message`.
const fn protocol_error(message: String) -> Error {
    Error::Protocol { message }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINKS: [Link; 2] = [Link::Receiver, Link::Cable];
    const BLOCKS: [Block; 6] = [
        Block::Info,
        Block::Settings,
        Block::Lighting,
        Block::Keys,
        Block::FnKeys,
        Block::KeyColors,
    ];

    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Device info,
    // receiver
    const RECEIVER_INFO: [u8; 48] = [
        0x40, 0x00, 0x00, 0x0C, 0x45, 0x0C, 0xCC, 0x80, 0x25, 0x01, 0xFF, 0xFF, 0x07, 0x00, 0x1B,
        0x00, 0x02, 0x23, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x23, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00,
    ];
    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Device info,
    // cable
    const CABLE_INFO: [u8; 48] = [
        0x40, 0x00, 0x00, 0x0C, 0x45, 0x0C, 0xCC, 0x80, 0x25, 0x01, 0xFF, 0xFF, 0x07, 0x00, 0x1B,
        0x00, 0x00, 0x1F, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00,
    ];
    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing the
    // light, receiver
    const LIGHTING_WRITTEN: [u8; 16] = [
        0x05, 0xFD, 0xFD, 0xFD, 0xFF, 0x00, 0x00, 0x00, 0x01, 0x03, 0x03, 0x00, 0x00, 0x00, 0xAA,
        0x55,
    ];

    /// Returns a whole report of the receiver that starts with `bytes`.
    fn receiver_report(bytes: &[u8]) -> Vec<u8> {
        let mut report = bytes.to_vec();
        report.resize(33, 0);
        report
    }

    /// Returns the settings block with `minutes` as the sleep time.
    fn settings(minutes: u8) -> [u8; 56] {
        let mut settings = [0; 56];
        settings[3] = minutes;
        settings[4] = 2;
        settings
    }

    /// Returns valid contents for a write of `block`.
    fn contents(block: Block) -> Vec<u8> {
        if block == Block::Lighting {
            return LIGHTING_WRITTEN.to_vec();
        }
        (0..=u8::MAX).cycle().take(block.len()).collect()
    }

    #[test]
    fn encode_read_matches_capture() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Settings,
        // receiver
        for (offset, request) in [
            (0, [0x00, 0xAA, 0x11, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00]),
            (24, [0x00, 0xAA, 0x11, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00]),
            (48, [0x00, 0xAA, 0x11, 0x08, 0x30, 0x00, 0x00, 0x01, 0x00]),
        ] {
            let report = encode_read(Link::Receiver, Block::Settings, offset).unwrap();

            assert_eq!(report, receiver_report(&request));
        }
    }

    #[test]
    fn encode_read_of_the_info_asks_for_its_first_packet_as_the_last() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Device
        // info, receiver; on the cable the block is one packet
        let receiver = encode_read(Link::Receiver, Block::Info, 0).unwrap();
        let cable = encode_read(Link::Cable, Block::Info, 0).unwrap();

        assert_eq!(
            receiver,
            receiver_report(&[0x00, 0xAA, 0x10, 0x18, 0x00, 0x00, 0x00, 0x01, 0x00])
        );
        assert_eq!(cable[..9], [0x00, 0xAA, 0x10, 0x30, 0, 0, 0, 1, 0]);
    }

    #[test]
    fn encode_read_on_the_cable_takes_bigger_packets() {
        let settings = encode_read(Link::Cable, Block::Settings, 0).unwrap();
        let keys = encode_read(Link::Cable, Block::Keys, 504).unwrap();

        assert_eq!(settings.len(), 65);
        assert_eq!(settings[..9], [0x00, 0xAA, 0x11, 56, 0, 0, 0, 1, 0]);
        assert_eq!(keys[..9], [0x00, 0xAA, 0x12, 8, 0xF8, 1, 0, 1, 0]);
    }

    #[test]
    fn encode_read_asks_for_the_command_of_each_block() {
        let commands = BLOCKS.map(|block| encode_read(Link::Receiver, block, 0).unwrap()[2]);

        assert_eq!(commands, [0x10, 0x11, 0x13, 0x12, 0x16, 0x14]);
    }

    #[test]
    fn encode_read_between_packets_or_past_the_end_is_rejected() {
        for offset in [1, 23, 55, 56, 72, usize::MAX] {
            let result = encode_read(Link::Receiver, Block::Settings, offset);

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn offsets_name_the_start_of_every_packet() {
        let offsets = |block: Block, link| block.offsets(link).collect::<Vec<_>>();

        assert_eq!(offsets(Block::Settings, Link::Receiver), [0, 24, 48]);
        assert_eq!(offsets(Block::Settings, Link::Cable), [0]);
        assert_eq!(offsets(Block::Info, Link::Receiver), [0]);
        assert_eq!(offsets(Block::Info, Link::Cable), [0]);
        assert_eq!(offsets(Block::Lighting, Link::Receiver), [0]);
        assert_eq!(offsets(Block::Keys, Link::Receiver).len(), 22);
        assert_eq!(offsets(Block::Keys, Link::Cable).last(), Some(&504));
    }

    #[test]
    fn encode_write_matches_capture() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Settings,
        // receiver
        for (offset, request) in [
            (
                0,
                &[
                    0x00, 0xAA, 0x21, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05,
                    0x02,
                ][..],
            ),
            (
                24,
                &[0x00, 0xAA, 0x21, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00][..],
            ),
            (
                48,
                &[0x00, 0xAA, 0x21, 0x08, 0x30, 0x00, 0x00, 0x01, 0x00][..],
            ),
        ] {
            let report =
                encode_write(Link::Receiver, Block::Settings, &settings(5), offset).unwrap();

            assert_eq!(report, receiver_report(request));
        }
    }

    #[test]
    fn encode_write_of_the_lighting_matches_capture() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing the
        // light, receiver
        let request = [
            0x00, 0xAA, 0x23, 0x10, 0x00, 0x00, 0x00, 0x01, 0x00, 0x05, 0xFD, 0xFD, 0xFD, 0xFF,
            0x00, 0x00, 0x00, 0x01, 0x03, 0x03, 0x00, 0x00, 0x00, 0xAA, 0x55,
        ];

        let report = encode_write(Link::Receiver, Block::Lighting, &LIGHTING_WRITTEN, 0).unwrap();

        assert_eq!(report, receiver_report(&request));
    }

    #[test]
    fn encode_write_marks_the_rest_of_a_table_as_the_last_packet() {
        let report = encode_write(Link::Receiver, Block::Keys, &[0; 512], 504).unwrap();

        assert_eq!(report[..9], [0x00, 0xAA, 0x22, 8, 0xF8, 1, 0, 1, 0]);
    }

    #[test]
    fn encode_write_uses_the_command_of_each_block() {
        for (block, command) in [
            (Block::Settings, 0x21),
            (Block::Lighting, 0x23),
            (Block::Keys, 0x22),
            (Block::FnKeys, 0x26),
            (Block::KeyColors, 0x24),
        ] {
            let report = encode_write(Link::Receiver, block, &contents(block), 0).unwrap();

            assert_eq!(report[2], command);
        }
    }

    #[test]
    fn encode_write_packets_together_hold_the_whole_block() {
        for link in LINKS {
            for block in BLOCKS.into_iter().filter(|&block| block != Block::Info) {
                let contents = contents(block);
                let mut sent = Vec::new();
                let mut last_flags = Vec::new();

                for offset in block.offsets(link) {
                    let report = encode_write(link, block, &contents, offset).unwrap();
                    sent.extend_from_slice(&report[9..9 + usize::from(report[3])]);
                    last_flags.push(report[7]);
                }

                assert_eq!(sent, contents, "{block:?} on {link:?}");
                assert_eq!(last_flags.pop(), Some(1));
                assert!(last_flags.iter().all(|&flag| flag == 0));
            }
        }
    }

    #[test]
    fn packets_of_the_macros_keep_the_index_apart_and_mark_only_the_end() {
        // The numbers of the receiver are those of the capture:
        // docs/protocols/captures/sonix-alu104-onionite.md, Writing macros, receiver.
        for (link, index_end, first, end) in [
            (Link::Receiver, (384, 16), (400, 24), (904, 8)),
            (Link::Cable, (392, 8), (400, 56), (904, 8)),
        ] {
            for (offset, len) in [(0, packet_len(link)), index_end, first, end] {
                let read = encode_read_macros(link, offset).unwrap();
                let write = encode_write_macros(link, &[7; 912], offset).unwrap();

                let is_last = u8::from(offset == 904);
                let [low, high, ..] = offset.to_le_bytes();
                let len_byte = len.to_le_bytes()[0];
                assert_eq!(
                    read[..9],
                    [0, 0xAA, 0x15, len_byte, low, high, 0, is_last, 0]
                );
                assert_eq!(
                    write[..9],
                    [0, 0xAA, 0x25, len_byte, low, high, 0, is_last, 0]
                );
                assert!(read[9..].iter().all(|&byte| byte == 0));
                assert_eq!(write[9..9 + len], vec![7; len]);
                assert!(write[9 + len..].iter().all(|&byte| byte == 0));
                assert_eq!(read.len(), 9 + packet_len(link));
            }
        }
    }

    #[test]
    fn packets_of_the_macros_together_hold_the_whole_block() {
        let contents: Vec<u8> = (0..=u8::MAX).cycle().take(912).collect();
        for link in LINKS {
            let mut sent = Vec::new();
            for offset in MacroPart::ALL.into_iter().flat_map(|it| it.offsets(link)) {
                let report = encode_write_macros(link, &contents, offset).unwrap();
                sent.extend_from_slice(&report[9..9 + usize::from(report[3])]);
            }

            assert_eq!(sent, contents, "{link:?}");
        }
    }

    #[test]
    fn macros_outside_of_the_block_or_a_part_of_it_are_rejected() {
        for link in LINKS {
            for offset in [1, 408, 912, 928, 3072, usize::MAX] {
                let read = encode_read_macros(link, offset);
                let write = encode_write_macros(link, &[0; 912], offset);

                assert!(matches!(read, Err(Error::Protocol { .. })), "{offset}");
                assert!(matches!(write, Err(Error::Protocol { .. })), "{offset}");
            }
            for contents in [&[0; 400][..], &[0; 911], &[0; 913], &[]] {
                let write = encode_write_macros(link, contents, 0);

                assert!(matches!(write, Err(Error::Protocol { .. })));
            }
        }
    }

    #[test]
    fn encode_write_of_a_partial_block_is_rejected() {
        for contents in [&[0; 511][..], &[0; 513], &[0; 24], &[]] {
            let result = encode_write(Link::Receiver, Block::Keys, contents, 0);

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn encode_write_between_packets_or_past_the_end_is_rejected() {
        for offset in [1, 56, 512, 528, usize::MAX] {
            let result = encode_write(Link::Receiver, Block::Keys, &[0; 512], offset);

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn encode_write_of_the_info_is_rejected() {
        let result = encode_write(Link::Receiver, Block::Info, &RECEIVER_INFO, 0);

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn encode_write_of_the_lighting_as_it_was_read_is_rejected() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Lighting
        let read = [
            0x05, 0xFD, 0xFD, 0xFD, 0, 0, 0, 0, 0x01, 0x05, 0x03, 0, 0, 0, 0, 0,
        ];
        let mut key_colors_mode = LIGHTING_WRITTEN;
        key_colors_mode[0] = 0x14;
        let mut off_mode = LIGHTING_WRITTEN;
        off_mode[0] = 0x15;

        for contents in [read, key_colors_mode, off_mode] {
            let result = encode_write(Link::Receiver, Block::Lighting, &contents, 0);

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn encode_write_takes_the_captured_lighting_modes() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing the
        // light, receiver: static red, key colors and off
        for mode in [0x01, 0x80, 0x00] {
            let contents = [
                mode, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x05, 0x03, 0x00, 0x00, 0x00,
                0xAA, 0x55,
            ];

            let report = encode_write(Link::Receiver, Block::Lighting, &contents, 0).unwrap();

            assert_eq!(report[9..25], contents);
        }
    }

    #[test]
    fn data_for_takes_the_captured_reply_to_a_read_and_a_write() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Settings,
        // receiver
        let read = encode_read(Link::Receiver, Block::Settings, 0).unwrap();
        let write = encode_write(Link::Receiver, Block::Settings, &settings(5), 0).unwrap();
        let read_reply = receiver_report(&[0, 0x55, 0x11, 0x18, 0, 0, 0, 0, 0, 0, 0, 0, 3, 2]);
        let write_reply = receiver_report(&[0, 0x55, 0x21, 0x18, 0, 0, 0, 0, 0, 0, 0, 0, 5, 2]);

        let read_data = decode_reply(&read_reply).unwrap().data_for(&read);
        let write_data = decode_reply(&write_reply).unwrap().data_for(&write);

        assert_eq!(read_data, Some(&settings(3)[..24]));
        assert_eq!(write_data, Some(&settings(5)[..24]));
        assert_eq!(decode_reply(&read_reply).unwrap().data_for(&write), None);
    }

    #[test]
    fn data_for_with_another_length_is_none() {
        // The last packet holds 8 bytes, so a longer reply still fits into the
        // report.
        let request = encode_read(Link::Receiver, Block::Settings, 48).unwrap();

        for (length, is_taken) in [(0, false), (7, false), (8, true), (9, false), (24, false)] {
            let report = receiver_report(&[0x00, 0x55, 0x11, length, 48, 0, 0, 1, 0]);
            let reply = decode_reply(&report).unwrap();

            assert_eq!(reply.data_for(&request).is_some(), is_taken, "{length}");
        }
    }

    #[test]
    fn data_for_with_another_command_or_offset_is_none() {
        let request = encode_read(Link::Receiver, Block::Keys, 24).unwrap();

        for (command, offset) in [(0x16, [24, 0]), (0x12, [0, 0]), (0x12, [24, 1])] {
            let report = receiver_report(&[0x00, 0x55, command, 24, offset[0], offset[1]]);
            let reply = decode_reply(&report).unwrap();

            assert_eq!(reply.data_for(&request), None);
        }
    }

    #[test]
    fn data_for_something_that_is_no_request_is_none() {
        // The reply fits the bytes that are there in each case.
        let report = receiver_report(&[0x00, 0x55, 0x11, 24]);
        let reply = decode_reply(&report).unwrap();
        let request = encode_read(Link::Receiver, Block::Settings, 0).unwrap();
        let mut foreign = request.clone();
        foreign[1] = 0x55;

        for no_request in [&[][..], &request[..5], &foreign] {
            assert_eq!(reply.data_for(no_request), None, "{no_request:02x?}");
        }
        assert!(reply.data_for(&request).is_some());
    }

    #[test]
    fn decode_reply_reads_captured_replies() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Table
        // packets, receiver
        let middle = [
            0x00, 0x55, 0x12, 0x18, 0x08, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00, 0x1B, 0x00, 0x02,
            0x00, 0x06, 0x00, 0x02, 0x00, 0x19, 0x00, 0x02, 0x00, 0x05, 0x00, 0x02, 0x00, 0x11,
            0x00, 0x02, 0x00, 0x10, 0x00,
        ];
        let last = receiver_report(&[0x00, 0x55, 0x12, 0x08, 0xF8, 0x01, 0x00, 0x01, 0x00]);

        assert_eq!(
            decode_reply(&middle),
            Some(Reply {
                command: 0x12,
                offset: 0x0108,
                data: &middle[9..],
            })
        );
        assert_eq!(
            decode_reply(&last),
            Some(Reply {
                command: 0x12,
                offset: 0x01F8,
                data: &[0; 8],
            })
        );
    }

    #[test]
    fn decode_reply_shorter_than_its_length_says_is_none() {
        let reply = receiver_report(&[0x00, 0x55, 0x11, 0x18]);

        assert!(decode_reply(&reply).is_some());
        for length in 0..reply.len() {
            assert_eq!(decode_reply(&reply[..length]), None);
        }
    }

    #[test]
    fn decode_reply_of_another_report_is_none() {
        // The second one is the status "gone", which comes on the same
        // collection as the replies.
        for report in [
            &[0x00, 0xAA, 0x11, 0x18][..],
            &[0x00, 0x55, 0xFC, 0x04],
            &[0x05, 0x55, 0x11, 0x18],
        ] {
            assert_eq!(decode_reply(&receiver_report(report)), None);
        }
    }

    #[test]
    fn decode_status_reads_captured_reports() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Reports
        // sent on their own, receiver
        let gone = receiver_report(&[0x00, 0x55, 0xFC, 0x04]);

        assert_eq!(
            decode_status(&[0x05, 0xA6, 0xFF, 0x01]),
            Some(Status::Awake)
        );
        assert_eq!(
            decode_status(&[0x05, 0xA6, 0xFE, 0x02]),
            Some(Status::Moved)
        );
        assert_eq!(decode_status(&gone), Some(Status::Gone));
    }

    #[test]
    fn decode_status_reads_the_captured_switch_of_the_pairs_which_is_no_reply() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Reports sent on
        // their own, receiver: Fn+S
        // The bytes after the state were others in a later run: sonix.md, Reports the
        // keyboard sends on its own.
        let runs = [[0x01, 0x00, 0x01], [0x00, 0x00, 0x01]];
        let states = [(0x01, true), (0x00, false)];
        for ([a, b, c], (state, are_on)) in runs
            .into_iter()
            .flat_map(|it| states.map(|state| (it, state)))
        {
            let report = receiver_report(&[0x00, 0x55, 0xFA, 0x07, state, a, b, c, 0x00]);

            assert_eq!(decode_status(&report), Some(Status::PairsSwitched(are_on)));
            assert_eq!(decode_reply(&report), None);
        }
    }

    #[test]
    fn decode_status_of_another_report_is_none() {
        for report in [
            &[][..],
            &[0x05, 0xA6, 0xFF],
            &[0x05, 0xA6, 0xFF, 0x02],
            &[0x05, 0xA6, 0xFE, 0x01],
            &[0x00, 0x55, 0xFC, 0x05],
            &[0x00, 0x55, 0xFA, 0x07, 0x02],
            &[0x00, 0x55, 0xFA, 0x01, 0x01],
            &[0x00, 0x55, 0xFA, 0x07],
            &[0x00, 0x55, 0x11, 0x18],
        ] {
            assert_eq!(decode_status(report), None);
        }
    }

    #[test]
    fn decode_info_reads_captured_blocks() {
        let receiver = decode_info(&RECEIVER_INFO).unwrap();
        let cable = decode_info(&CABLE_INFO).unwrap();
        let first_packet = decode_info(&RECEIVER_INFO[..24]).unwrap();

        assert_eq!(first_packet, receiver);
        assert_eq!(receiver.product_id, 0x80CC);
        assert_eq!(receiver.battery, Battery::new(35, false).unwrap());
        assert_eq!(cable.product_id, 0x80CC);
        assert_eq!(cable.battery, Battery::new(31, true).unwrap());
    }

    #[test]
    fn decode_firmware_version_reads_hexadecimal_digits() {
        for contents in [&RECEIVER_INFO, &CABLE_INFO] {
            assert_eq!(decode_firmware_version(contents).unwrap(), "1.25");
        }
        // Built here: the second part keeps both of its digits.
        let mut contents = RECEIVER_INFO;
        contents[8..10].copy_from_slice(&[0x05, 0x1A]);
        assert_eq!(decode_firmware_version(&contents).unwrap(), "1a.05");
        assert!(matches!(
            decode_firmware_version(&RECEIVER_INFO[..23]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn decode_info_above_100_percent_is_rejected() {
        let mut contents = RECEIVER_INFO;
        contents[17] = 101;

        let result = decode_info(&contents);

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn decode_info_with_wrong_length_is_rejected() {
        for contents in [&[][..], &RECEIVER_INFO[..23]] {
            let result = decode_info(contents);

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn sleep_minutes_reads_every_known_time() {
        assert_eq!(sleep_minutes(&settings(0)).unwrap(), SleepTime::NEVER);
        for minutes in 1..=30 {
            let time = sleep_minutes(&settings(minutes)).unwrap();

            assert_eq!(time.minutes(), Some(minutes));
        }
    }

    #[test]
    fn sleep_minutes_above_30_is_rejected() {
        for minutes in [31, u8::MAX] {
            let result = sleep_minutes(&settings(minutes));

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn sleep_minutes_with_wrong_length_is_rejected() {
        for contents in [&[][..], &settings(3)[..24], &[0; 57]] {
            let result = sleep_minutes(contents);

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn with_sleep_minutes_changes_only_the_sleep_time() {
        let mut settings = [0; 56];
        for (byte, value) in settings.iter_mut().zip(100..) {
            *byte = value;
        }

        for (time, minutes) in [
            (SleepTime::NEVER, 0),
            (SleepTime::after_minutes(1).unwrap(), 1),
            (SleepTime::after_minutes(30).unwrap(), 30),
        ] {
            let changed = with_sleep_minutes(&settings, time).unwrap();

            assert_eq!(changed[3], minutes);
            assert_eq!(changed[..3], settings[..3]);
            assert_eq!(changed[4..], settings[4..]);
            assert_eq!(sleep_minutes(&changed).unwrap(), time);
        }
    }

    #[test]
    fn debounce_level_outside_1_to_5_is_not_known() {
        let mut settings = settings(3);
        for (byte, level) in [
            (0, None),
            (1, Some(1)),
            (5, Some(5)),
            (6, None),
            (0xFF, None),
        ] {
            settings[4] = byte;

            let read = debounce_level(&settings).unwrap();

            assert_eq!(read.map(DebounceLevel::get), level, "{byte}");
        }
    }

    #[test]
    fn debounce_keeps_every_other_byte() {
        let mut settings = [0; 56];
        for (byte, value) in settings.iter_mut().zip(100..) {
            *byte = value;
        }

        for level in 1..=5 {
            let level = DebounceLevel::new(level).unwrap();

            let changed = with_debounce_level(&settings, level).unwrap();

            assert_eq!(changed[4], level.get());
            assert_eq!(changed[..4], settings[..4]);
            assert_eq!(changed[5..], settings[5..]);
        }
    }

    #[test]
    fn debounce_level_with_wrong_length_is_rejected() {
        let level = DebounceLevel::new(1).unwrap();
        for contents in [&[][..], &settings(3)[..24], &[0; 57]] {
            let read = debounce_level(contents);
            let changed = with_debounce_level(contents, level);

            assert!(matches!(read, Err(Error::Protocol { .. })));
            assert!(matches!(changed, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn with_sleep_minutes_with_wrong_length_is_rejected() {
        for contents in [&[][..], &settings(3)[..24], &[0; 57]] {
            let result = with_sleep_minutes(contents, SleepTime::DEFAULT);

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }
}
