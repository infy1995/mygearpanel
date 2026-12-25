//! Reports, frames and messages of the Turtle Beach headset protocol.
//!
//! A report carries a piece of a frame, and a frame carries one `CoAP`
//! message (RFC 7252). See `docs/protocols/turtle-beach.md`, "Report format".

use mygearpanel_core::{Error, Result};

/// Length of a report to the headset, including the report ID.
pub const OUTPUT_REPORT_LEN: usize = 62;

/// Length of a report from the headset, including the report ID.
pub const INPUT_REPORT_LEN: usize = 62;

/// Report ID of reports to the headset.
const OUTPUT_REPORT_ID: u8 = 0x06;
/// Report ID of reports from the headset.
pub const INPUT_REPORT_ID: u8 = 0x07;
/// First bytes of a frame to the headset.
const OUTPUT_FRAME_START: [u8; 2] = [0x05, 0x5A];
/// First bytes of a frame from the headset.
const INPUT_FRAME_START: [u8; 2] = [0x05, 0x5B];
/// Bytes between the length of a frame and its message.
const MESSAGE_START: [u8; 2] = [0x02, 0x99];
/// Bytes of a frame before the part its length counts.
const FRAME_HEADER_LEN: usize = 4;
/// First byte of a request: version 1, confirmable, 8-byte token.
const CONFIRMABLE: u8 = 0x48;
/// Request code that reads a record.
const CODE_GET: u8 = 0x01;
/// Request code that writes a value.
const CODE_PUT: u8 = 0x03;
/// Separates the options of a message from its payload.
const PAYLOAD_MARKER: u8 = 0xFF;

/// One message from the headset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Version, type and token length.
    pub first: u8,
    /// Kind of message, e.g. `0x45` for an answer with content.
    pub code: u8,
    /// Number that pairs an acknowledgement with its request.
    pub id: u16,
    /// Token of the request this message belongs to; empty in a reset.
    pub token: Vec<u8>,
    /// Content, empty if the message has none.
    pub payload: Vec<u8>,
}

impl Message {
    /// Tells whether this is an acknowledgement or a reset, whose ID is the
    /// ID of the request it answers. Other messages count their own IDs.
    #[must_use]
    pub const fn is_answer(&self) -> bool {
        is_answer(self.first)
    }

    /// Tells whether the request was carried out (code class 2).
    #[must_use]
    pub const fn is_success(&self) -> bool {
        self.code >> 5 == 2
    }
}

/// One complete frame at the start of the received bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// Message the frame carries, or `None` for a frame of another kind, which
    /// the driver skips.
    pub message: Option<Message>,
    /// Number of received bytes the frame took.
    pub len: usize,
}

/// Builds the report that reads the record `name` and observes its changes.
// message: [0] 0x48  [1] 0x01  [2..4] message ID (big endian)
//          [4..12] token (little endian)  [12..14] observe: 0x61 0x00
//          [14] 0x53  [15..18] record name
#[must_use]
pub fn encode_read(id: u16, token: u64, name: [u8; 3]) -> [u8; OUTPUT_REPORT_LEN] {
    let mut message = encode_header(CODE_GET, id, token);
    message.extend_from_slice(&[0x61, 0x00, 0x53]);
    message.extend_from_slice(&name);
    encode_report(&message)
}

/// Builds the report that sets `key` to `value`.
// message: [0] 0x48  [1] 0x03  [2..4] message ID (big endian)
//          [4..12] token (little endian)  [12] 0xB7  [13..20] "set_kvp"
//          [20] 0xFF  [21..] JSON, e.g. {"0x620":"30"}
#[must_use]
pub fn encode_write(id: u16, token: u64, key: u16, value: i16) -> [u8; OUTPUT_REPORT_LEN] {
    let mut message = encode_header(CODE_PUT, id, token);
    message.push(0xB7);
    message.extend_from_slice(b"set_kvp");
    message.push(PAYLOAD_MARKER);
    message.extend_from_slice(format!("{{\"0x{key:x}\":\"{value}\"}}").as_bytes());
    encode_report(&message)
}

/// Tells whether the headset was switched on and the computer has sent
/// nothing since; see [`decode_input_report`] for the bytes.
pub fn is_just_switched_on(report: &[u8]) -> bool {
    report.get(2) == Some(&0x80)
}

/// Returns the piece of a frame that one input report carries.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the report has another ID or is shorter
/// than it says.
// [0] report ID 0x07  [1] payload length
// [2] 0x00, or 0x80 from the moment the headset is switched on until the
// computer sends something  [3..] payload
pub fn decode_input_report(report: &[u8]) -> Result<&[u8]> {
    let [INPUT_REPORT_ID, len, 0x00 | 0x80, rest @ ..] = report else {
        return Err(protocol_error("unexpected input report"));
    };
    rest.get(..usize::from(*len))
        .ok_or_else(|| protocol_error("input report is shorter than its length"))
}

/// Parses the frame at the start of `bytes`, the joined payloads of the
/// input reports. Returns `None` if more bytes are needed.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `bytes` does not start with a frame or its
/// message is broken.
// [0..2] 0x05 0x5B  [2..4] length of the rest (little endian)
// [4..6] 0x02 0x99 if a message follows  [6..] message
pub fn decode_frame(bytes: &[u8]) -> Result<Option<Frame>> {
    let start = bytes.len().min(INPUT_FRAME_START.len());
    if bytes[..start] != INPUT_FRAME_START[..start] {
        return Err(protocol_error("received bytes do not start with a frame"));
    }
    let Some(&[_, _, low, high]) = bytes.first_chunk::<FRAME_HEADER_LEN>() else {
        return Ok(None);
    };
    let len = FRAME_HEADER_LEN + usize::from(u16::from_le_bytes([low, high]));
    let Some(body) = bytes.get(FRAME_HEADER_LEN..len) else {
        return Ok(None);
    };
    let message = body
        .strip_prefix(&MESSAGE_START)
        .map(decode_message)
        .transpose()?;
    Ok(Some(Frame { message, len }))
}

/// Returns the first byte and the token of the message in a frame whose end
/// has not arrived yet; `None` if even they have not, or if it carries none.
pub fn message_start(bytes: &[u8]) -> Option<(u8, &[u8])> {
    let message = bytes
        .get(FRAME_HEADER_LEN..)?
        .strip_prefix(&MESSAGE_START)?;
    let [first, _, _, _, rest @ ..] = message else {
        return None;
    };
    Some((*first, rest.get(..usize::from(first & 0x0F))?))
}

/// Returns the position of the next possible frame in `bytes`, whose first
/// byte is skipped; all of them if there is none.
pub fn frame_start_after(bytes: &[u8]) -> usize {
    (1..bytes.len())
        .find(|start| {
            let rest = &bytes[*start..];
            let len = rest.len().min(INPUT_FRAME_START.len());
            rest[..len] == INPUT_FRAME_START[..len]
        })
        .unwrap_or(bytes.len())
}

/// Tells whether a message with this first byte is an answer
/// ([`Message::is_answer`]).
pub const fn is_answer(first: u8) -> bool {
    first & 0x20 != 0
}

/// Builds the part every request starts with.
fn encode_header(code: u8, id: u16, token: u64) -> Vec<u8> {
    let mut message = vec![CONFIRMABLE, code];
    message.extend_from_slice(&id.to_be_bytes());
    message.extend_from_slice(&token.to_le_bytes());
    message
}

/// Wraps `message` in a frame and a report padded with zeros.
///
/// The longest request, a write with a 4-digit key and a 6-character value,
/// takes 49 of the 62 bytes, so every request fits in one report.
// [0] report ID 0x06  [1..3] length of the frame (little endian)
// [3..5] 0x05 0x5A  [5..7] length of the rest (little endian)
// [7..9] 0x02 0x99  [9..] message
fn encode_report(message: &[u8]) -> [u8; OUTPUT_REPORT_LEN] {
    let body_len = MESSAGE_START.len() + message.len();
    let mut report = [0; OUTPUT_REPORT_LEN];
    report[0] = OUTPUT_REPORT_ID;
    report[1..3].copy_from_slice(&length_bytes(FRAME_HEADER_LEN + body_len));
    report[3..5].copy_from_slice(&OUTPUT_FRAME_START);
    report[5..7].copy_from_slice(&length_bytes(body_len));
    report[7..9].copy_from_slice(&MESSAGE_START);
    report[9..9 + message.len()].copy_from_slice(message);
    report
}

/// Returns a length within one report as 16 bits, little endian.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a frame is never longer than its 62-byte report"
)]
fn length_bytes(len: usize) -> [u8; 2] {
    (len as u16).to_le_bytes()
}

/// Parses one `CoAP` message.
// [0] version, type and token length  [1] code  [2..4] message ID (big
// endian)  [4..] token, options, 0xFF and payload
fn decode_message(bytes: &[u8]) -> Result<Message> {
    let [first, code, id_high, id_low, rest @ ..] = bytes else {
        return Err(protocol_error("message is too short"));
    };
    if first >> 6 != 1 {
        return Err(protocol_error("message has an unknown version"));
    }
    let (token, options) = rest
        .split_at_checked(usize::from(first & 0x0F))
        .ok_or_else(|| protocol_error("message ends inside its token"))?;
    Ok(Message {
        first: *first,
        code: *code,
        id: u16::from_be_bytes([*id_high, *id_low]),
        token: token.to_vec(),
        payload: skip_options(options)?.to_vec(),
    })
}

/// Returns the payload behind the options of a message.
///
/// The driver needs no option, but a payload marker can only be told from
/// the same byte inside an option by walking through them.
fn skip_options(mut bytes: &[u8]) -> Result<&[u8]> {
    loop {
        match bytes {
            [] => return Ok(bytes),
            [PAYLOAD_MARKER, payload @ ..] => return Ok(payload),
            [head, rest @ ..] => {
                let (_, rest) = option_number(head >> 4, rest)?;
                let (len, rest) = option_number(head & 0x0F, rest)?;
                bytes = rest
                    .get(len..)
                    .ok_or_else(|| protocol_error("message ends inside an option"))?;
            }
        }
    }
}

/// Returns the value of a 4-bit option field, which continues in the next
/// bytes for 13 and 14, and the bytes after it.
fn option_number(field: u8, bytes: &[u8]) -> Result<(usize, &[u8])> {
    match (field, bytes) {
        (0..=12, _) => Ok((usize::from(field), bytes)),
        (13, [extra, rest @ ..]) => Ok((13 + usize::from(*extra), rest)),
        (14, [high, low, rest @ ..]) => {
            let extra = usize::from(u16::from_be_bytes([*high, *low]));
            Ok((269 + extra, rest))
        }
        _ => Err(protocol_error("message has a broken option")),
    }
}

/// Returns the error for an answer that breaks the protocol.
fn protocol_error(message: &str) -> Error {
    Error::Protocol {
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Header of an answer to a read, without a payload: the layout of
    /// `docs/protocols/turtle-beach.md`, "Messages", with a made-up ID.
    const ANSWER: [u8; 20] = [
        0x68, 0x45, 0x7E, 0x2D, 0x1E, 0, 0, 0, 0, 0, 0, 0, 0x61, 0x05, 0x62, 0x32, 0xD5, 0x21,
        0x01, 0xFF,
    ];

    /// Wraps `message` in a frame from the headset.
    fn frame(message: &[u8]) -> Vec<u8> {
        let mut bytes = INPUT_FRAME_START.to_vec();
        bytes.extend_from_slice(&length_bytes(MESSAGE_START.len() + message.len()));
        bytes.extend_from_slice(&MESSAGE_START);
        bytes.extend_from_slice(message);
        bytes
    }

    #[test]
    fn encode_write_matches_captured_monitoring_write() {
        // capture: docs/protocols/captures/turtle-beach-stealth-pro-ii.md, Microphone monitoring, `620` = 30
        let expected = [
            0x06, 0x29, 0x00, 0x05, 0x5A, 0x25, 0x00, 0x02, 0x99, 0x48, 0x03, 0xFB, 0xEA, 0x1E, 0,
            0, 0, 0, 0, 0, 0, 0xB7, 0x73, 0x65, 0x74, 0x5F, 0x6B, 0x76, 0x70, 0xFF, 0x7B, 0x22,
            0x30, 0x78, 0x36, 0x32, 0x30, 0x22, 0x3A, 0x22, 0x33, 0x30, 0x22, 0x7D,
        ];

        let report = encode_write(0xFBEA, 0x1E, 0x620, 30);

        assert_eq!(report[..expected.len()], expected);
        assert!(report[expected.len()..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn encode_write_matches_captured_band() {
        // capture: docs/protocols/captures/turtle-beach-stealth-pro-ii.md, Game equalizer band 125 Hz, `1240` = 51
        let expected = [
            0x06, 0x2A, 0x00, 0x05, 0x5A, 0x26, 0x00, 0x02, 0x99, 0x48, 0x03, 0xFC, 0x03, 0x37, 0,
            0, 0, 0, 0, 0, 0, 0xB7, 0x73, 0x65, 0x74, 0x5F, 0x6B, 0x76, 0x70, 0xFF, 0x7B, 0x22,
            0x30, 0x78, 0x31, 0x32, 0x34, 0x30, 0x22, 0x3A, 0x22, 0x35, 0x31, 0x22, 0x7D,
        ];

        let report = encode_write(0xFC03, 0x37, 0x1240, 51);

        assert_eq!(report[..expected.len()], expected);
    }

    #[test]
    fn encode_write_with_longest_key_and_value_fits() {
        let report = encode_write(u16::MAX, u64::MAX, u16::MAX, i16::MIN);

        assert_eq!(report[OUTPUT_REPORT_LEN - 1], 0);
    }

    #[test]
    fn encode_read_matches_captured_read() {
        // capture: docs/protocols/captures/turtle-beach-stealth-pro-ii.md, Read of `GSI`
        let report = encode_read(0xF604, 0x23, *b"GSI");

        let expected = [
            0x06, 0x18, 0x00, 0x05, 0x5A, 0x14, 0x00, 0x02, 0x99, 0x48, 0x01, 0xF6, 0x04, 0x23, 0,
            0, 0, 0, 0, 0, 0, 0x61, 0x00, 0x53, 0x47, 0x53, 0x49, 0,
        ];
        assert_eq!(report[..expected.len()], expected);
    }

    #[test]
    fn decode_input_report_returns_payload_without_padding() {
        let payload = decode_input_report(&[0x07, 2, 0, 0xAA, 0xBB, 0, 0]).unwrap();

        assert_eq!(payload, [0xAA, 0xBB]);
    }

    #[test]
    fn decode_input_report_after_switching_on_is_accepted() {
        // docs/protocols/turtle-beach.md, "Report format"
        assert_eq!(decode_input_report(&[0x07, 0, 0x80, 5]).unwrap(), b"");
        assert_eq!(decode_input_report(&[0x07, 1, 0x80, 5]).unwrap(), [5]);
    }

    #[test]
    fn decode_input_report_with_wrong_id_or_length_is_error() {
        assert!(decode_input_report(&[0x06, 1, 0, 0xAA]).is_err());
        assert!(decode_input_report(&[0x07, 5, 0, 0xAA]).is_err());
        assert!(decode_input_report(&[]).is_err());
    }

    #[test]
    fn decode_frame_returns_message_and_leaves_next_frame() {
        let mut bytes = frame(&[&ANSWER[..], b"{}"].concat());
        let len = bytes.len();
        bytes.extend_from_slice(&frame(&ANSWER));

        let first = decode_frame(&bytes).unwrap().unwrap();

        assert_eq!(first.len, len);
        let message = first.message.unwrap();
        assert!(message.is_answer());
        assert!(message.is_success());
        assert_eq!(message.code, 0x45);
        assert_eq!(message.id, 0x7E2D);
        assert_eq!(message.token, 0x1E_u64.to_le_bytes());
        assert_eq!(message.payload, b"{}");
    }

    #[test]
    fn decode_frame_cut_anywhere_needs_more_bytes() {
        let bytes = frame(&ANSWER);

        for len in 0..bytes.len() {
            assert_eq!(decode_frame(&bytes[..len]).unwrap(), None, "{len} bytes");
        }
    }

    #[test]
    fn decode_frame_without_payload_is_accepted() {
        let reset = decode_frame(&frame(&[0x70, 0x00, 0x7E, 0x2D]))
            .unwrap()
            .unwrap()
            .message
            .unwrap();

        assert!(reset.is_answer());
        assert!(!reset.is_success());
        assert_eq!(reset.token, b"");
        assert_eq!(reset.payload, b"");
    }

    #[test]
    fn decode_frame_marker_byte_inside_option_is_not_payload() {
        let message = [0x50, 0x45, 0, 1, 0x61, 0xFF, 0xFF, 0x41];

        let decoded = decode_frame(&frame(&message)).unwrap().unwrap();

        assert_eq!(decoded.message.unwrap().payload, b"A");
    }

    #[test]
    fn encode_write_with_negative_value_keeps_the_sign() {
        let report = encode_write(1, 2, 0x1270, -52);

        assert!(report[..].windows(5).any(|part| part == b"\"-52\""));
    }

    #[test]
    fn decode_frame_of_another_kind_is_skipped() {
        // capture: docs/protocols/captures/turtle-beach-stealth-pro-ii.md, Frame before the first read, and its answer
        let bytes = [0x05, 0x5B, 0x03, 0x00, 0x07, 0x1C, 0x00, 0x05];

        let skipped = decode_frame(&bytes).unwrap().unwrap();

        assert_eq!(skipped.message, None);
        assert_eq!(skipped.len, 7);
    }

    #[test]
    fn frame_start_after_finds_the_next_frame() {
        assert_eq!(frame_start_after(&[0x05, 0x5B, 0x31, 0x05, 0x5B, 0]), 3);
        assert_eq!(frame_start_after(&[0x31, 0x05]), 1);
        assert_eq!(frame_start_after(&[0x05, 0x31]), 2);
        assert_eq!(frame_start_after(&[]), 0);
    }

    #[test]
    fn decode_frame_with_broken_bytes_is_error() {
        assert!(decode_frame(&[0x31, 0x30]).is_err());
        assert!(decode_frame(&frame(&[0x68, 0x45])).is_err());
        assert!(decode_frame(&frame(&[0x68, 0x45, 0, 1, 2])).is_err());
        assert!(decode_frame(&frame(&[0x50, 0x45, 0, 1, 0x65, 1])).is_err());
        assert!(decode_frame(&frame(&[0x50, 0x45, 0, 1, 0xF0])).is_err());
    }
}
