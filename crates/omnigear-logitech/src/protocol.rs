//! HID++ 2.0 framing: building requests, parsing replies, the root feature.
//!
//! Pure functions, no I/O. The byte layouts and their sources are in
//! `docs/protocols/logitech.md`.

use omnigear_core::{Error, Result};

/// Feature ID of the root feature, always at feature index 0.
pub const FEATURE_ROOT: u16 = 0x0000;
/// Feature ID of the feature set, which lists the device's features.
pub const FEATURE_SET: u16 = 0x0001;
/// Feature ID of extended adjustable DPI.
pub const ADJUSTABLE_DPI_EXT: u16 = 0x2202;
/// Feature ID of extended adjustable report rate.
pub const REPORT_RATE_EXT: u16 = 0x8061;
/// Feature ID of unified battery.
pub const UNIFIED_BATTERY: u16 = 0x1004;
/// Feature ID of onboard profiles (OmniGear only reads and sets the mode).
pub const ONBOARD_PROFILES: u16 = 0x8100;

/// A HID++ 2.0 request, before it is framed into a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Device index: `0xFF` for the receiver or a cable, 1 and up for a slot.
    pub device_index: u8,
    /// The device's runtime number of the feature, from the root lookup.
    pub feature_index: u8,
    /// Function number, 0..=15.
    pub function: u8,
    /// Parameters, at most 16 bytes.
    pub params: Vec<u8>,
}

/// A parsed HID++ 2.0 reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// Device index the reply came from.
    pub device_index: u8,
    /// Feature index the reply belongs to.
    pub feature_index: u8,
    /// Function number, 0..=15.
    pub function: u8,
    /// Parameters, zero-padded to 16 bytes.
    pub params: [u8; 16],
}

/// Report ID of a short report (7 bytes).
const REPORT_SHORT: u8 = 0x10;
/// Report ID of a long report (20 bytes).
const REPORT_LONG: u8 = 0x11;
/// Total length of a short report.
const SHORT_LEN: usize = 7;
/// Total length of a long report.
const LONG_LEN: usize = 20;
/// Parameter bytes in a long report.
const PARAMS_LEN: usize = 16;
/// Feature index that marks a HID++ 2.0 error reply.
const ERROR_2_0: u8 = 0xFF;
/// Sub-ID that marks a HID++ 1.0 error reply.
const ERROR_1_0: u8 = 0x8F;
/// HID++ 1.0 error code "unknown device": the slot is empty or the mouse sleeps.
const ERROR_1_0_UNKNOWN_DEVICE: u8 = 0x08;

/// Builds the report for a request.
///
/// The mouse only answers long reports on the receiver's long collection,
/// so the report is always long, whatever the length of the parameters.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the function number is above 15, the
/// software ID is not in 1..=15 or there are more than 16 parameter bytes.
// [0] report id 0x11  [1] device index  [2] feature index
// [3] function (high nibble)  software id (low nibble)  [4..20] params, zero padded
pub fn encode_request(request: &Request, software_id: u8) -> Result<Vec<u8>> {
    if request.function > 0x0F {
        return Err(protocol_error(format!(
            "function {} does not fit in 4 bits",
            request.function
        )));
    }
    if !(1..=0x0F).contains(&software_id) {
        return Err(protocol_error(format!(
            "software id {software_id} is outside 1..=15"
        )));
    }
    if request.params.len() > PARAMS_LEN {
        return Err(protocol_error(format!(
            "{} parameter bytes do not fit in {PARAMS_LEN}",
            request.params.len()
        )));
    }

    let mut report = vec![0; LONG_LEN];
    report[0] = REPORT_LONG;
    report[1] = request.device_index;
    report[2] = request.feature_index;
    report[3] = (request.function << 4) | software_id;
    report[4..4 + request.params.len()].copy_from_slice(&request.params);
    Ok(report)
}

/// Parses a reply report, turning error replies into errors.
///
/// Accepts short (7 bytes) and long (20 bytes) reports. Short parameters are
/// zero-padded to 16 bytes.
///
/// # Errors
///
/// Returns [`Error::Disconnected`] for the HID++ 1.0 error "unknown device"
/// (what the receiver says when the mouse sleeps or is off), and
/// [`Error::Protocol`] for every other error reply and for a report that is
/// not a HID++ report.
// [0] report id 0x10 (7 bytes) or 0x11 (20 bytes)  [1] device index
// [2] feature index  [3] function (high nibble)  software id (low nibble)
// [4..] params
// Error reply: [2] 0xFF (2.0) or 0x8F (1.0)  [3] failed feature index
// [4] failed function / software id  [5] error code
pub fn decode_response(report: &[u8]) -> Result<Response> {
    let expected_len = match report.first() {
        Some(&REPORT_SHORT) => SHORT_LEN,
        Some(&REPORT_LONG) => LONG_LEN,
        Some(id) => return Err(protocol_error(format!("unexpected report id 0x{id:02x}"))),
        None => return Err(protocol_error("empty report".to_owned())),
    };
    if report.len() != expected_len {
        return Err(protocol_error(format!(
            "report 0x{:02x} has {} bytes, expected {expected_len}",
            report[0],
            report.len()
        )));
    }

    if report[2] == ERROR_1_0 && report[5] == ERROR_1_0_UNKNOWN_DEVICE {
        return Err(Error::Disconnected);
    }
    if report[2] == ERROR_2_0 || report[2] == ERROR_1_0 {
        let name = if report[2] == ERROR_2_0 {
            error_name_2_0(report[5])
        } else {
            error_name_1_0(report[5])
        };
        return Err(protocol_error(format!(
            "feature 0x{:02x} function {} failed: {name} (0x{:02x})",
            report[3],
            report[4] >> 4,
            report[5]
        )));
    }

    let mut params = [0; PARAMS_LEN];
    let body = &report[4..];
    params[..body.len()].copy_from_slice(body);
    Ok(Response {
        device_index: report[1],
        feature_index: report[2],
        function: report[3] >> 4,
        params,
    })
}

/// Tells whether a report answers a request.
///
/// Every program that holds the receiver open sees every reply, so a report
/// is ours only when it is a normal reply to this request, or a HID++ 2.0 or
/// 1.0 error for it. Everything else (another program's reply, an event) is
/// not ours and must be skipped.
///
/// `request` is the report built by [`encode_request`].
#[must_use]
// reply: report [1..4] equals request [1..4]
// 2.0 error: report [1] = request [1], [2] = 0xFF, [3..5] = request [2..4]
// 1.0 error: report [1] = request [1], [2] = 0x8F, [3..5] = request [2..4]
pub fn is_reply_to(request: &[u8], report: &[u8]) -> bool {
    if request.len() < 4 || report.len() < 5 {
        return false;
    }
    let is_reply = report[1..4] == request[1..4];
    let is_error = report[1] == request[1]
        && (report[2] == ERROR_2_0 || report[2] == ERROR_1_0)
        && report[3..5] == request[2..4];
    is_reply || is_error
}

/// Builds the root getFeature parameters for a feature ID.
#[must_use]
// [0..2] feature id (big endian)
pub fn encode_get_feature(feature_id: u16) -> [u8; 2] {
    feature_id.to_be_bytes()
}

/// Reads the feature index out of a root getFeature reply.
///
/// Returns `None` when the index is 0, which means the device does not have
/// the feature.
#[must_use]
// [0] feature index (0 = not present)  [1] type flags  [2] version
pub fn decode_get_feature(params: &[u8]) -> Option<u8> {
    params.first().copied().filter(|&index| index != 0)
}

fn protocol_error(message: String) -> Error {
    Error::Protocol { message }
}

fn error_name_2_0(code: u8) -> &'static str {
    match code {
        0x01 => "UNKNOWN",
        0x02 => "INVALID_ARGUMENT",
        0x03 => "OUT_OF_RANGE",
        0x04 => "HARDWARE_ERROR",
        0x05 => "LOGITECH_INTERNAL",
        0x06 => "INVALID_FEATURE_INDEX",
        0x07 => "INVALID_FUNCTION",
        0x08 => "BUSY",
        0x09 => "UNSUPPORTED",
        _ => "UNKNOWN_CODE",
    }
}

fn error_name_1_0(code: u8) -> &'static str {
    match code {
        0x01 => "INVALID_SUB_ID",
        ERROR_1_0_UNKNOWN_DEVICE => "UNKNOWN_DEVICE",
        _ => "UNKNOWN_CODE",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Long request builder for cases the capture does not hold.
    fn long(bytes: &[u8]) -> Vec<u8> {
        let mut report = bytes.to_vec();
        report.resize(20, 0);
        report
    }

    #[test]
    fn encode_request_sends_the_recorded_root_lookup_as_a_long_report() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) getFeature `0x1004`
        // The mouse only answers long reports, so the request is the long
        // form of the recorded `10 01 00 0a 10 04 00`.
        let expected = [
            0x11, 0x01, 0x00, 0x0a, 0x10, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let request = Request {
            device_index: 0x01,
            feature_index: 0x00,
            function: 0,
            params: encode_get_feature(UNIFIED_BATTERY).to_vec(),
        };

        let report = encode_request(&request, 0xA).unwrap();

        assert_eq!(report, expected);
    }

    #[test]
    fn encode_request_long_matches_recorded_ping() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) Ping, long request
        let expected = [
            0x11, 0x01, 0x00, 0x1b, 0x00, 0x00, 0x5b, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let request = Request {
            device_index: 0x01,
            feature_index: 0x00,
            function: 1,
            params: vec![0x00, 0x00, 0x5b],
        };

        let report = encode_request(&request, 0xB).unwrap();

        assert_eq!(report, expected);
    }

    #[test]
    fn encode_request_with_more_than_sixteen_params_is_protocol_error() {
        // Built here: the capture has no oversized request.
        let request = Request {
            device_index: 0x01,
            feature_index: 0x00,
            function: 0,
            params: vec![0; 17],
        };

        let result = encode_request(&request, 0xA);

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn encode_request_with_function_above_fifteen_is_protocol_error() {
        // Built here: the function number must fit one nibble.
        let request = Request {
            device_index: 0x01,
            feature_index: 0x00,
            function: 16,
            params: Vec::new(),
        };

        let result = encode_request(&request, 0xA);

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn encode_request_with_software_id_zero_or_above_fifteen_is_protocol_error() {
        // Built here: 0 marks device events, and the id must fit one nibble.
        let request = Request {
            device_index: 0x01,
            feature_index: 0x00,
            function: 0,
            params: Vec::new(),
        };

        assert!(matches!(
            encode_request(&request, 0),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            encode_request(&request, 16),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn decode_response_of_root_lookup_gives_feature_index() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) getFeature `0x1004`
        let report = [
            0x11, 0x01, 0x00, 0x0a, 0x06, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];

        let response = decode_response(&report).unwrap();

        assert_eq!(response.device_index, 0x01);
        assert_eq!(response.feature_index, 0x00);
        assert_eq!(response.function, 0);
        assert_eq!(decode_get_feature(&response.params), Some(0x06));
    }

    #[test]
    fn decode_response_of_dpi_reply_keeps_all_params() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable DPI (0x2202, index 0x09) Function 5 (get DPI), sensor 0
        let report = [
            0x11, 0x01, 0x09, 0x5a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x02,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];

        let response = decode_response(&report).unwrap();

        assert_eq!(response.feature_index, 0x09);
        assert_eq!(response.function, 5);
        assert_eq!(
            response.params[..10],
            [0x00, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x02]
        );
    }

    #[test]
    fn decode_response_short_report_zero_pads_params() {
        // Built here: the mouse never sends short replies, but the receiver
        // does, and the layout is the one in logitech.md.
        let report = [0x10, 0x01, 0x00, 0x1a, 0x04, 0x02, 0x5a];

        let response = decode_response(&report).unwrap();

        assert_eq!(response.params[..3], [0x04, 0x02, 0x5a]);
        assert_eq!(response.params[3..], [0; 13]);
    }

    #[test]
    fn decode_response_error_reply_is_protocol_error_with_name() {
        // logitech.md [S8], a Superlight 2 refusing LOD value 0 (not in our capture).
        let report = long(&[0x11, 0x01, 0xff, 0x09, 0x6b, 0x02]);

        let error = decode_response(&report).unwrap_err();

        let Error::Protocol { message } = error else {
            panic!("expected a protocol error, got {error:?}");
        };
        assert_eq!(
            message,
            "feature 0x09 function 6 failed: INVALID_ARGUMENT (0x02)"
        );
    }

    #[test]
    fn decode_response_busy_error_reply_is_protocol_error_not_disconnected() {
        // Built here: code 0x08 means "busy" in a 2.0 error.
        let report = long(&[0x11, 0x01, 0xff, 0x09, 0x6b, 0x08]);

        let error = decode_response(&report).unwrap_err();

        assert!(
            matches!(error, Error::Protocol { ref message } if message.contains("BUSY (0x08)"))
        );
    }

    #[test]
    fn decode_response_unknown_device_error_is_disconnected() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Receiver, ping to slot 1 while the mouse was asleep
        let report = [0x10, 0x01, 0x8f, 0x00, 0x1a, 0x08, 0x00];

        let result = decode_response(&report);

        assert!(matches!(result, Err(Error::Disconnected)));
    }

    #[test]
    fn decode_response_invalid_sub_id_error_is_protocol_error() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Receiver, receiver ping
        let report = [0x10, 0xff, 0x8f, 0x00, 0x10, 0x01, 0x00];

        let error = decode_response(&report).unwrap_err();

        assert!(matches!(error, Error::Protocol { ref message } if message.contains("(0x01)")));
    }

    #[test]
    fn decode_response_wrong_report_id_is_error() {
        // Built here: a valid long reply with report ID 0x12.
        let report = long(&[0x12, 0x01, 0x00, 0x0a, 0x06]);

        let result = decode_response(&report);

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn decode_response_too_short_is_error() {
        // Built here: a long report ID with only 5 bytes.
        let report = [0x11, 0x01, 0x00, 0x0a, 0x06];

        let result = decode_response(&report);

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn decode_response_length_not_matching_report_id_is_error() {
        // Built here: short report ID with a long body.
        let report = long(&[0x10, 0x01, 0x00, 0x0a, 0x06]);

        let result = decode_response(&report);

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn encode_get_feature_is_big_endian() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) getFeature `0x8061`
        assert_eq!(encode_get_feature(REPORT_RATE_EXT), [0x80, 0x61]);
    }

    #[test]
    fn decode_get_feature_index_zero_is_none() {
        // Built here: index 0 means the device does not have the feature.
        let params = [0x00, 0x00, 0x00];

        assert_eq!(decode_get_feature(&params), None);
    }

    #[test]
    fn decode_get_feature_empty_params_is_none() {
        assert_eq!(decode_get_feature(&[]), None);
    }

    // The request every is_reply_to test answers: ping to slot 1, software ID A.
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) Ping, short request
    const PING: [u8; 7] = [0x10, 0x01, 0x00, 0x1a, 0x00, 0x00, 0x5a];

    #[test]
    fn is_reply_to_normal_reply_is_true() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) Ping, short request
        let report = [
            0x11, 0x01, 0x00, 0x1a, 0x04, 0x02, 0x5a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];

        assert!(is_reply_to(&PING, &report));
    }

    #[test]
    fn is_reply_to_two_oh_error_for_the_request_is_true() {
        // Built here: a 2.0 error echoing the ping's feature index and function byte.
        let report = long(&[0x11, 0x01, 0xff, 0x00, 0x1a, 0x02]);

        assert!(is_reply_to(&PING, &report));
    }

    #[test]
    fn is_reply_to_one_oh_error_for_the_request_is_true() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Receiver, ping to slot 1 while the mouse was asleep
        let report = [0x10, 0x01, 0x8f, 0x00, 0x1a, 0x08, 0x00];

        assert!(is_reply_to(&PING, &report));
    }

    #[test]
    fn is_reply_to_reply_with_another_software_id_is_false() {
        // Built here: a G HUB-style reply, same feature and function, software ID D.
        let report = long(&[0x11, 0x01, 0x00, 0x1d, 0x04, 0x02, 0x5a]);

        assert!(!is_reply_to(&PING, &report));
    }

    #[test]
    fn is_reply_to_one_oh_error_for_another_request_is_false() {
        // logitech.md: `10 01 8f 00 1d 08 00` arrived for someone else's request.
        let report = [0x10, 0x01, 0x8f, 0x00, 0x1d, 0x08, 0x00];

        assert!(!is_reply_to(&PING, &report));
    }

    #[test]
    fn is_reply_to_two_oh_error_for_another_request_is_false() {
        // Built here: a 2.0 error for feature index 9.
        let report = long(&[0x11, 0x01, 0xff, 0x09, 0x1a, 0x02]);

        assert!(!is_reply_to(&PING, &report));
    }

    #[test]
    fn is_reply_to_reply_from_another_device_index_is_false() {
        // Built here: same bytes as the ping reply, device index 2.
        let report = long(&[0x11, 0x02, 0x00, 0x1a, 0x04, 0x02, 0x5a]);

        assert!(!is_reply_to(&PING, &report));
    }

    #[test]
    fn is_reply_to_device_event_is_false() {
        // Built here: an event, software ID 0, same feature and function.
        let report = long(&[0x11, 0x01, 0x00, 0x10, 0x00]);

        assert!(!is_reply_to(&PING, &report));
    }

    #[test]
    fn is_reply_to_too_short_input_is_false() {
        assert!(!is_reply_to(&PING, &[0x10, 0x01]));
        assert!(!is_reply_to(&[0x10, 0x01], &PING));
    }
}
