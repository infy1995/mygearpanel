//! HID++ 2.0 framing: building requests, parsing replies, the root feature.
//!
//! Pure functions, no I/O. The byte layouts and their sources are in
//! `docs/protocols/logitech.md`.

use std::ops::Range;

use mygearpanel_core::{
    Battery, Connection, Dpi, DpiLevels, DpiRange, DpiSegment, Error, LiftOff, PollingRate, Result,
    ScrollGuard, SurfaceMode, SwitchMode,
};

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
/// Feature ID of the device information (MyGearPanel only reads the firmware version).
pub const DEVICE_INFORMATION: u16 = 0x0003;
/// Feature ID of the device name and type.
pub const DEVICE_NAME: u16 = 0x0005;
/// Feature ID of onboard profiles (MyGearPanel never writes a profile).
pub const ONBOARD_PROFILES: u16 = 0x8100;
/// Feature ID of the mode status: surface mode and LIGHTFORCE.
pub const MODE_STATUS: u16 = 0x8090;
/// Feature ID of the filter for a single scroll step (BHOP).
pub const BUNNY_HOPPING: u16 = 0x80E0;
/// Feature ID of the wireless device status (its event asks to be
/// configured again).
pub const WIRELESS_DEVICE_STATUS: u16 = 0x1D4B;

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
/// HID++ 2.0 error code "invalid argument".
const ERROR_2_0_INVALID_ARGUMENT: u8 = 0x02;
/// HID++ 2.0 error code "busy".
const ERROR_2_0_BUSY: u8 = 0x08;
/// Sub-ID that marks a HID++ 1.0 error reply.
const ERROR_1_0: u8 = 0x8F;
/// HID++ 1.0 error code "unknown device": the slot is empty or the mouse sleeps.
const ERROR_1_0_UNKNOWN_DEVICE: u8 = 0x08;
/// Name of the HID++ 1.0 error code 0x01 in error messages: the answer of a
/// device that does not speak HID++ 2.0.
pub(crate) const INVALID_SUB_ID: &str = "INVALID_SUB_ID";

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

/// Tells whether an answer is the HID++ 2.0 error "invalid argument".
// [2] 0xFF (2.0 error)  [5] error code
pub(crate) fn is_invalid_argument(answer: &[u8]) -> bool {
    answer.get(2) == Some(&ERROR_2_0) && answer.get(5) == Some(&ERROR_2_0_INVALID_ARGUMENT)
}

/// Tells whether an answer is the HID++ 2.0 error "busy".
// [2] 0xFF (2.0 error)  [5] error code
pub(crate) fn is_busy(answer: &[u8]) -> bool {
    answer.get(2) == Some(&ERROR_2_0) && answer.get(5) == Some(&ERROR_2_0_BUSY)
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

/// Tells whether a report answers a HID++ 1.0 register request of the
/// receiver.
///
/// Like [`is_reply_to`], but a reply must also carry the request's
/// sub-register: another program reading the same register for another
/// slot gets a reply that differs only there. A 1.0 error does not carry
/// it, so an error may still belong to another program's request.
///
/// `request` is a whole short register request, as
/// [`encode_pairing_information`] builds it.
#[must_use]
// reply: report [1..5] equals request [1..5] (device, sub-ID, register,
// sub-register)
// 1.0 error: report [1] = request [1], [2] = 0x8F, [3..5] = request [2..4]
pub fn is_register_reply_to(request: &[u8], report: &[u8]) -> bool {
    if request.len() < 5 || report.len() < 5 {
        return false;
    }
    let is_reply = report[1..5] == request[1..5];
    let is_error =
        report[1] == request[1] && report[2] == ERROR_1_0 && report[3..5] == request[2..4];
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

/// Which mode the mouse takes its settings from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardMode {
    /// The mouse uses the profiles stored in its own memory.
    Onboard,
    /// The mouse takes DPI and report rate from software.
    Host,
}

/// What a sensor lets software change besides its DPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensorCapabilities {
    /// Whether the Y DPI can be set apart from the X DPI.
    pub dpi_xy: bool,
    /// Whether the lift-off distance can be set.
    pub lift_off: bool,
}

/// A report a device or its receiver sends on its own, not as a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notification {
    /// The receiver says whether its link to the device is established.
    Link {
        /// Whether the link is up.
        up: bool,
    },
    /// An event of one feature of the device (software ID 0).
    Event {
        /// Feature index the event belongs to.
        feature_index: u8,
        /// Event number, 0..=15.
        function: u8,
        /// Parameters, zero-padded to 16 bytes.
        params: [u8; 16],
    },
}

/// What answered a ping (root getProtocolVersion) at one device index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PingReply {
    /// A device that speaks HID++ 2.0, with its protocol version.
    Hidpp20 {
        /// Protocol major version (4 on the Superlight 2).
        major: u8,
        /// Protocol minor version.
        minor: u8,
    },
    /// Something that speaks only HID++ 1.0: at index `0xFF`, a receiver.
    Hidpp10,
}

/// Wire value of [`OnboardMode::Onboard`].
const ONBOARD_MODE_ONBOARD: u8 = 1;
/// Wire value of [`OnboardMode::Host`].
const ONBOARD_MODE_HOST: u8 = 2;
/// Top three bits of a DPI list value that marks a step.
const DPI_STEP_MARKER: u16 = 0xE000;
/// Low 13 bits of a step value: the step size.
const DPI_STEP_MASK: u16 = 0x1FFF;
/// Wire value of [`LiftOff::Low`]. 0 is rejected by the mouse and never sent.
const LIFT_OFF_LOW: u8 = 1;
/// Wire value of [`LiftOff::Medium`].
const LIFT_OFF_MEDIUM: u8 = 2;
/// Wire value of [`LiftOff::High`].
const LIFT_OFF_HIGH: u8 = 3;
/// Highest charging status of the unified battery that is defined.
const BATTERY_STATUS_ERROR: u8 = 4;
/// The level bit of an almost empty battery.
const BATTERY_LEVEL_CRITICAL: u8 = 0x01;
/// getSensorCapabilities flag: Y DPI can be set apart from X.
const SENSOR_FLAG_DPI_XY: u8 = 0x01;
/// getSensorCapabilities flag: the lift-off distance can be set.
const SENSOR_FLAG_LIFT_OFF: u8 = 0x02;
/// Sub-ID of the receiver's device connection notification.
const LINK_NOTIFICATION: u8 = 0x41;
/// Flag of the connection notification: the link is not established.
const LINK_NOT_ESTABLISHED: u8 = 0x40;
/// Device index of the receiver itself.
const RECEIVER_INDEX: u8 = 0xFF;
/// HID++ 1.0 sub-ID: read a long register.
const READ_LONG_REGISTER: u8 = 0x83;
/// HID++ 1.0 sub-ID: read a short register.
const READ_SHORT_REGISTER: u8 = 0x81;
/// Receiver register with the version of its firmware.
const FIRMWARE_REGISTER: u8 = 0xF1;
/// Type of the main program among the entities of 0x0003.
const ENTITY_MAIN_PROGRAM: u8 = 0;
/// Low nibble of the first byte of an entity: its type.
const ENTITY_TYPE_MASK: u8 = 0x0F;
/// Receiver register with the pairing information of every slot.
const PAIRING_REGISTER: u8 = 0xB5;
/// First pairing information sub-register (slot 1); slot n is 0x20 + n - 1.
const PAIRING_INFORMATION: u8 = 0x20;
/// getRate parameter: the rate used on a cable.
const RATE_CONNECTION_WIRED: u8 = 0;
/// getRate parameter: the rate used through the receiver.
const RATE_CONNECTION_WIRELESS: u8 = 1;
/// Low nibble of byte 3: the software ID, 0 in events.
const SOFTWARE_ID_MASK: u8 = 0x0F;

/// Builds the parameters of the 0x2202 getDpiList request.
///
/// `axis` is 0 for X and 1 for Y; `page` counts from 0. Read pages until
/// the list ends (see [`decode_dpi_ranges`]).
#[must_use]
// [0] sensor  [1] axis (0 = X, 1 = Y)  [2] page
pub fn encode_get_dpi_list(sensor: u8, axis: u8, page: u8) -> [u8; 3] {
    [sensor, axis, page]
}

/// Returns the list bytes of one getDpiList reply page.
///
/// The pages are one byte stream, so the driver appends the result of every
/// page before it calls [`decode_dpi_ranges`].
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is shorter than its header.
// [0..3] sensor, axis, page (echo)  [3..16] list bytes (big endian values)
pub fn dpi_list_page_data(params: &[u8]) -> Result<&[u8]> {
    params
        .get(3..)
        .ok_or_else(|| protocol_error(format!("DPI list page has {} bytes", params.len())))
}

/// Reads the DPI values out of the joined bytes of a getDpiList reply.
///
/// The list holds plain values and steps (see logitech.md); each becomes a
/// [`DpiSegment`] from the value before it, so the range holds exactly the
/// values the mouse takes. A plain value is a segment whose step is the gap
/// to the value before it.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the list is empty, has an odd length, is
/// not terminated by `0x0000` (read another page), is not rising, has a
/// step that does not fit its range, or has a value outside the range of
/// [`Dpi`].
// 2 bytes per value, big endian: plain value = DPI; `0xE000 | step` = step,
// the next value is the last DPI of the range; `0x0000` ends the list
pub fn decode_dpi_ranges(list: &[u8]) -> Result<DpiRange> {
    let mut values = list.chunks(2).map(|pair| match pair {
        [high, low] => Ok(u16::from_be_bytes([*high, *low])),
        _ => Err(protocol_error(
            "DPI list has an odd number of bytes".to_owned(),
        )),
    });

    let first = match values.next().transpose()? {
        Some(0) | None => return Err(protocol_error("DPI list is empty".to_owned())),
        Some(value) if value & DPI_STEP_MARKER == DPI_STEP_MARKER => {
            return Err(protocol_error("DPI list starts with a step".to_owned()));
        }
        Some(value) => u32::from(value),
    };
    let mut highest = first;
    let mut segments = Vec::new();
    loop {
        let Some(value) = values.next().transpose()? else {
            return Err(protocol_error("DPI list is not terminated".to_owned()));
        };
        if value == 0 {
            break;
        }
        let (end, gap) = if value & DPI_STEP_MARKER == DPI_STEP_MARKER {
            let size = u32::from(value & DPI_STEP_MASK);
            let Some(end) = values.next().transpose()?.filter(|&end| end != 0) else {
                return Err(protocol_error("DPI step has no last value".to_owned()));
            };
            let end = u32::from(end);
            if size == 0 || end <= highest || (end - highest) % size != 0 {
                return Err(protocol_error(format!(
                    "DPI step {size} does not fit {highest}..{end}"
                )));
            }
            (end, size)
        } else {
            let end = u32::from(value);
            if end <= highest {
                return Err(protocol_error(format!(
                    "DPI list falls from {highest} to {end}"
                )));
            }
            (end, end - highest)
        };
        segments.push(DpiSegment {
            from: highest,
            to: end,
            step: gap,
        });
        highest = end;
    }
    if segments.is_empty() {
        // A list with one value: a segment of that value alone.
        segments.push(DpiSegment {
            from: first,
            to: first,
            step: 1,
        });
    }
    DpiRange::new(segments).map_err(|error| protocol_error(format!("DPI list: {error}")))
}

/// Reads the number of sensors out of a getSensorCount reply.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is empty.
// Single source for this function, see logitech.md "Extended adjustable DPI".
// [0] sensor count
pub fn decode_sensor_count(params: &[u8]) -> Result<u8> {
    Ok(require(params, 1, "getSensorCount reply")?[0])
}

/// Builds the parameters of the 0x2202 getDpi request.
#[must_use]
// [0] sensor
pub fn encode_get_dpi(sensor: u8) -> [u8; 1] {
    [sensor]
}

/// Reads the current X and Y DPI out of a getDpi reply.
///
/// A current value of 0 means "use the default", so the default is returned
/// then.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short or a value is
/// outside what [`Dpi`] accepts.
// [0] sensor  [1..3] current X (big endian)  [3..5] default X (big endian)
// [5..7] current Y (big endian)  [7..9] default Y (big endian)  [9] lift-off
// Field order from other projects, confirmed by our capture (logitech.md).
pub fn decode_dpi(params: &[u8]) -> Result<(Dpi, Dpi)> {
    let params = require(params, 9, "getDpi reply")?;
    let pick = |current: &[u8], default: &[u8]| {
        let current = u16::from_be_bytes([current[0], current[1]]);
        let value = if current == 0 {
            u16::from_be_bytes([default[0], default[1]])
        } else {
            current
        };
        Dpi::new(u32::from(value)).map_err(|error| protocol_error(error.to_string()))
    };
    Ok((
        pick(&params[1..3], &params[3..5])?,
        pick(&params[5..7], &params[7..9])?,
    ))
}

/// Reads the new X and Y DPI out of the 0x2202 event that follows a change.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the event is too short or a value is outside what [`Dpi`]
/// accepts.
// [0] sensor  [1..3] X DPI  [3..5] Y DPI (big endian)  [5] lift-off distance
// The same order as in setDpi, seen in our capture (logitech.md).
pub fn decode_dpi_event(params: &[u8]) -> Result<(Dpi, Dpi)> {
    let params = require(params, 6, "DPI event")?;
    let dpi = |high, low| {
        let value = u16::from_be_bytes([high, low]);
        Dpi::new(u32::from(value)).map_err(|error| protocol_error(error.to_string()))
    };
    Ok((dpi(params[1], params[2])?, dpi(params[3], params[4])?))
}

/// Builds the parameters of the 0x2202 setDpi request.
///
/// The request carries the lift-off distance too, and the mouse refuses 0
/// there, so the caller passes the current one ([`raw_lift_off`]).
///
/// # Errors
///
/// Returns [`Error::Protocol`] if a DPI does not fit 16 bits.
// [0] sensor  [1..3] X DPI (big endian)  [3..5] Y DPI (big endian)
// [5] lift-off distance (1 = low, 2 = medium, 3 = high)
// Confirmed by our capture for lift-off 1 and 2 (logitech.md).
pub fn encode_set_dpi(sensor: u8, x: Dpi, y: Dpi, lift_off: u8) -> Result<[u8; 6]> {
    let x = dpi_to_wire(x)?.to_be_bytes();
    let y = dpi_to_wire(y)?.to_be_bytes();
    Ok([sensor, x[0], x[1], y[0], y[1], lift_off])
}

/// Returns the lift-off field of a getDpi reply as it is, to send it back
/// unchanged: a mouse that cannot set the distance may use any value there.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short.
pub fn raw_lift_off(params: &[u8]) -> Result<u8> {
    Ok(require(params, 10, "getDpi reply")?[9])
}

/// Reads the lift-off distance out of a getDpi reply.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short or the value is 0
/// or above 3 (the mouse itself refuses 0, see logitech.md).
// [9] lift-off distance (1 = low, 2 = medium, 3 = high); layout of getDpi
pub fn decode_lift_off(params: &[u8]) -> Result<LiftOff> {
    lift_off_from_wire(raw_lift_off(params)?)
}

/// Builds the parameters of the setDpi request that changes the lift-off.
///
/// Lift-off has no request of its own: it is the last field of setDpi, so
/// the current X and Y DPI are sent along unchanged.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if a DPI does not fit 16 bits.
// Same layout as `encode_set_dpi`; [5] is the lift-off distance. Never 0.
pub fn encode_set_lift_off(sensor: u8, x: Dpi, y: Dpi, lift_off: LiftOff) -> Result<[u8; 6]> {
    encode_set_dpi(sensor, x, y, lift_off_to_wire(lift_off))
}

/// The two modes that share the byte of feature 0x8090.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeStatus {
    /// How the sensor adapts to the surface.
    pub surface: SurfaceMode,
    /// How the main buttons notice a click.
    pub switches: SwitchMode,
}

/// Bit of the mode status that is set while the switches are hybrid.
const SWITCHES_HYBRID: u8 = 0x01;
/// All bits of the mode status that MyGearPanel knows; sent as the mask of a change.
const MODE_BITS: u8 = 0x07;
/// The bits of the mode configuration of a mouse that has both modes.
const MODE_CONFIG_BOTH: u8 = 0x0C;

/// Reads both modes out of a getModeStatus reply.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short or the surface mode is an
/// unknown one.
// [1] bit 0 = switches (1 = hybrid, 0 = optical), bits 1-2 = surface (0 = auto,
// 1 = gaming, 2 = standard)
pub fn decode_mode_status(params: &[u8]) -> Result<ModeStatus> {
    let status = require(params, 2, "getModeStatus reply")?[1];
    let surface = match (status & MODE_BITS) >> 1 {
        0 => SurfaceMode::Auto,
        1 => SurfaceMode::Gaming,
        2 => SurfaceMode::Standard,
        other => return Err(protocol_error(format!("unknown surface mode {other}"))),
    };
    let switches = if status & SWITCHES_HYBRID == 0 {
        SwitchMode::Optical
    } else {
        SwitchMode::Hybrid
    };
    Ok(ModeStatus { surface, switches })
}

/// Builds the parameters of the setModeStatus request.
#[must_use]
// [1] the status as in `decode_mode_status`, [3] the bits that change
pub fn encode_set_mode_status(status: ModeStatus) -> [u8; 4] {
    let surface = match status.surface {
        SurfaceMode::Auto => 0,
        SurfaceMode::Gaming => 1,
        SurfaceMode::Standard => 2,
    };
    let switches = match status.switches {
        SwitchMode::Hybrid => SWITCHES_HYBRID,
        SwitchMode::Optical => 0,
    };
    [0, surface << 1 | switches, 0, MODE_BITS]
}

/// Tells from a reply to function 2 of feature 0x8090 whether the mouse has both
/// modes, in the one combination that was recorded.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short.
// [1] bit 2 = LIGHTFORCE, bit 3 = surface mode
pub fn decode_mode_config(params: &[u8]) -> Result<bool> {
    let config = require(params, 2, "mode configuration reply")?[1];
    Ok(config & MODE_CONFIG_BOTH == MODE_CONFIG_BOTH)
}

/// Builds the parameter that sets the filter for a single scroll step.
#[must_use]
// [0] time in units of 10 ms, 0 = off
pub fn encode_scroll_guard(guard: ScrollGuard) -> [u8; 1] {
    let units = guard.ms().unwrap_or(0) / ScrollGuard::STEP_MS;
    // At most 100: `ScrollGuard` ends at 1000 ms.
    [u8::try_from(units).unwrap_or(u8::MAX)]
}

/// Reads the rates the mouse takes out of a getRateList reply.
///
/// Single source for function 1 as the list, see logitech.md "Extended
/// adjustable report rate".
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short or a bit above the
/// 8000 Hz one is set.
// [0..2] bit field (big endian): bit 0 = 125 Hz, 1 = 250, 2 = 500,
// 3 = 1000, 4 = 2000, 5 = 4000, 6 = 8000
pub fn decode_rate_list(params: &[u8]) -> Result<Vec<PollingRate>> {
    let params = require(params, 2, "getRateList reply")?;
    let bits = u16::from_be_bytes([params[0], params[1]]);
    if bits >> PollingRate::ALL.len() != 0 {
        return Err(protocol_error(format!(
            "rate list 0x{bits:04x} has unknown bits"
        )));
    }
    Ok(PollingRate::ALL
        .into_iter()
        .filter(|&rate| bits & (1 << rate_index(rate)) != 0)
        .collect())
}

/// Reads the current rate out of a getRate reply.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is empty or the index is above 6.
// [0] rate index (0 = 125 Hz ... 6 = 8000 Hz)
pub fn decode_rate(params: &[u8]) -> Result<PollingRate> {
    let index = require(params, 1, "getRate reply")?[0];
    PollingRate::ALL
        .into_iter()
        .find(|&rate| rate_index(rate) == index)
        .ok_or_else(|| protocol_error(format!("unknown rate index {index}")))
}

/// Builds the parameters of the 0x8061 getRate request.
///
/// The mouse keeps one rate per connection type and answers for the one
/// asked; only the connection in use gives the rate it runs at.
#[must_use]
// [0] connection type: 0 = cable, 1 = wireless
pub fn encode_get_rate(connection: Connection) -> [u8; 1] {
    match connection {
        Connection::Wired => [RATE_CONNECTION_WIRED],
        Connection::Wireless | Connection::Bluetooth => [RATE_CONNECTION_WIRELESS],
    }
}

/// Builds the parameters of the 0x8061 setRate request.
#[must_use]
// [0] rate index (0 = 125 Hz ... 6 = 8000 Hz)
pub fn encode_set_rate(rate: PollingRate) -> [u8; 1] {
    [rate_index(rate)]
}

/// Reads the battery state out of a unified battery getStatus reply; `None` if the
/// charge is not known, because the device only reports levels. Those give a
/// charge of 0 too, but only an empty battery is also critical.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short, the charge is
/// above 100 % or the charging status is not one the doc lists.
// [0] charge in percent  [1] level bits  [2] charging status (0 discharging,
// 1 charging, 2 charging slowly, 3 full, 4 error)  [3] external power
pub fn decode_battery(params: &[u8]) -> Result<Option<Battery>> {
    let params = require(params, 3, "getStatus reply")?;
    let charging = match params[2] {
        1 | 2 => true,
        0..=BATTERY_STATUS_ERROR => false,
        other => return Err(protocol_error(format!("unknown charging status {other}"))),
    };
    if params[0] == 0 && params[1] & BATTERY_LEVEL_CRITICAL == 0 {
        return Ok(None);
    }
    Battery::new(params[0], charging).map(Some)
}

/// Reads the onboard mode out of a getOnboardMode reply.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is empty or the mode is neither
/// 1 nor 2.
// [0] mode (1 = onboard, 2 = host)
pub fn decode_onboard_mode(params: &[u8]) -> Result<OnboardMode> {
    match require(params, 1, "getOnboardMode reply")?[0] {
        ONBOARD_MODE_ONBOARD => Ok(OnboardMode::Onboard),
        ONBOARD_MODE_HOST => Ok(OnboardMode::Host),
        other => Err(protocol_error(format!("unknown onboard mode {other}"))),
    }
}

/// Builds the parameters of the 0x8100 setOnboardMode request.
#[must_use]
// [0] mode (1 = onboard, 2 = host); confirmed by our capture (logitech.md).
pub fn encode_set_onboard_mode(mode: OnboardMode) -> [u8; 1] {
    match mode {
        OnboardMode::Onboard => [ONBOARD_MODE_ONBOARD],
        OnboardMode::Host => [ONBOARD_MODE_HOST],
    }
}

/// What a mouse tells about the memory for its profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileMemory {
    /// Number of the format the profiles are stored in.
    pub format: u8,
    /// How many profiles fit; they are in the sectors from 1 on.
    pub profiles: u8,
    /// Size of one sector in bytes.
    pub sector_size: u16,
}

impl ProfileMemory {
    /// Returns whether [`decode_profile`] knows the layout of these profiles.
    #[must_use]
    pub fn is_known(&self) -> bool {
        self.format == PROFILE_FORMAT && usize::from(self.sector_size) == SECTOR_LEN
    }
}

/// The settings of a profile in the memory of the mouse. One that is `None` holds a value
/// with no known meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredProfile {
    /// The report rate over the air. The one over the cable is not known for sure.
    pub wireless_rate: Option<PollingRate>,
    /// X and Y DPI of the asked slot.
    pub dpi: Option<(Dpi, Dpi)>,
    /// X and Y DPI of every slot; `None` is one that is off.
    pub slots: [Option<(Dpi, Dpi)>; DpiLevels::MAX],
    /// The lift-off distance of the asked slot.
    pub lift_off: Option<LiftOff>,
    /// The filter for a single scroll step.
    pub scroll_guard: Option<ScrollGuard>,
    /// Whether every button does what it does from the factory.
    pub has_factory_buttons: bool,
}

/// The one format of profiles whose layout is known.
pub const PROFILE_FORMAT: u8 = 7;
/// Size of a sector with a profile of that format.
pub const SECTOR_LEN: usize = 255;
/// Where the DPI slots of a profile are.
const PROFILE_DPI_SLOTS: Range<usize> = 0x04..0x1D;
/// Where the scroll filter of a profile is.
const PROFILE_SCROLL_GUARD: usize = 0x25;
/// The scroll filter of a profile that has it off.
const PROFILE_SCROLL_GUARD_OFF: u8 = 0xFF;
/// Where the buttons of a profile are.
const PROFILE_BUTTONS: Range<usize> = 0x30..0x44;
/// The buttons from the factory: left, right, middle, back and forward.
const FACTORY_BUTTONS: [[u8; 4]; 5] = [
    [0x80, 0x01, 0x00, 0x01],
    [0x80, 0x01, 0x00, 0x02],
    [0x80, 0x01, 0x00, 0x04],
    [0x80, 0x01, 0x00, 0x08],
    [0x80, 0x01, 0x00, 0x10],
];

/// Reads what the memory for profiles is like out of the reply to function 0 of 0x8100.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short.
// [1] profile format  [3] number of profiles  [7..9] sector size (big endian)
pub fn decode_profile_memory(params: &[u8]) -> Result<ProfileMemory> {
    let params = require(params, 9, "profile memory reply")?;
    Ok(ProfileMemory {
        format: params[1],
        profiles: params[3],
        sector_size: u16::from_be_bytes([params[7], params[8]]),
    })
}

/// Reads the sector of the active profile out of the reply to function 4 of 0x8100; it is
/// 0 in host mode.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short.
// [0..2] sector (big endian)
pub fn decode_active_profile(params: &[u8]) -> Result<u16> {
    let params = require(params, 2, "active profile reply")?;
    Ok(u16::from_be_bytes([params[0], params[1]]))
}

/// Reads the DPI slot in use, counted from 0, out of the reply to function 11 of 0x8100.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is empty.
// [0] slot
pub fn decode_dpi_slot(params: &[u8]) -> Result<u8> {
    Ok(require(params, 1, "DPI slot reply")?[0])
}

/// Builds the parameters that read 16 bytes of the profile memory (function 5 of 0x8100).
#[must_use]
// [0..2] sector (big endian)  [2..4] offset (big endian)
pub fn encode_read_sector(sector: u16, offset: u16) -> [u8; 4] {
    let [sector_high, sector_low] = sector.to_be_bytes();
    let [offset_high, offset_low] = offset.to_be_bytes();
    [sector_high, sector_low, offset_high, offset_low]
}

/// Returns whether the checksum of a sector is right, so that its parts belong together.
#[must_use]
// [..len - 2] data  [len - 2..] CRC-CCITT of the data (start 0xFFFF, big endian)
pub fn is_sector_whole(sector: &[u8]) -> bool {
    sector
        .split_last_chunk()
        .is_some_and(|(data, stored)| crc_ccitt(data) == u16::from_be_bytes(*stored))
}

/// Reads the settings out of a profile of format 7, with the DPI of every slot and of `slot`,
/// counted from 0, alone.
///
/// A slot that is off or does not exist has no DPI and no lift-off distance.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the sector is too short.
// [0x00] wireless rate index  [0x04..0x1d] 5 DPI slots  [0x25] scroll filter in units of
// 10 ms, 0xff = off  [0x30..0x44] 5 buttons of 4 bytes
// DPI slot: [0..2] X (little endian)  [2..4] Y (little endian)  [4] lift-off distance
pub fn decode_profile(sector: &[u8], slot: u8) -> Result<StoredProfile> {
    let sector = require(sector, SECTOR_LEN, "stored profile")?;
    let (slots, _) = sector[PROFILE_DPI_SLOTS].as_chunks();
    let slots = std::array::from_fn(|index| {
        let [x_low, x_high, y_low, y_high, lift_off] = *slots.get(index)?;
        let x = Dpi::new(u32::from(u16::from_le_bytes([x_low, x_high]))).ok()?;
        let y = Dpi::new(u32::from(u16::from_le_bytes([y_low, y_high]))).ok()?;
        Some(((x, y), lift_off_from_wire(lift_off).ok()))
    });
    let slot = slots.get(usize::from(slot)).copied().flatten();
    let scroll_guard = match sector[PROFILE_SCROLL_GUARD] {
        PROFILE_SCROLL_GUARD_OFF => Some(ScrollGuard::OFF),
        units => ScrollGuard::after_ms(u16::from(units) * ScrollGuard::STEP_MS).ok(),
    };
    Ok(StoredProfile {
        wireless_rate: decode_rate(sector).ok(),
        dpi: slot.map(|(dpi, _)| dpi),
        slots: slots.map(|slot| slot.map(|(dpi, _)| dpi)),
        lift_off: slot.and_then(|(_, lift_off)| lift_off),
        scroll_guard,
        has_factory_buttons: sector[PROFILE_BUTTONS] == *FACTORY_BUTTONS.as_flattened(),
    })
}

/// Builds the parameters of the 0x2202 getSensorCapabilities request.
#[must_use]
// [0] sensor
pub fn encode_get_sensor_capabilities(sensor: u8) -> [u8; 1] {
    [sensor]
}

/// Reads what the sensor can change out of a getSensorCapabilities reply.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short.
// [0] sensor  [1] not understood  [2] flags: bit 0 = Y apart from X,
// bit 1 = lift-off distance; bits 2 and 3 not understood (logitech.md)
pub fn decode_sensor_capabilities(params: &[u8]) -> Result<SensorCapabilities> {
    let flags = require(params, 3, "getSensorCapabilities reply")?[2];
    Ok(SensorCapabilities {
        dpi_xy: flags & SENSOR_FLAG_DPI_XY != 0,
        lift_off: flags & SENSOR_FLAG_LIFT_OFF != 0,
    })
}

/// Reads a report the device or its receiver sent on its own.
///
/// Returns `None` for everything else: replies (ours or another
/// program's), error replies, reports for another device index and
/// reports that are not HID++.
#[must_use]
// Receiver link notification (HID++ 1.0, short): [0] 0x10  [1] slot  [2] 0x41
// [3] wireless protocol  [4] flags: bit 6 = link not established
// [5..7] wireless PID (little endian)
// Feature event: [0] 0x10 or 0x11  [1] device index  [2] feature index
// [3] event number (high nibble)  software id 0 (low nibble)  [4..] params
pub fn decode_notification(report: &[u8], device_index: u8) -> Option<Notification> {
    let response = decode_response(report).ok()?;
    if response.device_index != device_index {
        return None;
    }
    if report[0] == REPORT_SHORT && response.feature_index == LINK_NOTIFICATION {
        return Some(Notification::Link {
            up: response.params[0] & LINK_NOT_ESTABLISHED == 0,
        });
    }
    if report[3] & SOFTWARE_ID_MASK == 0 {
        return Some(Notification::Event {
            feature_index: response.feature_index,
            function: response.function,
            params: response.params,
        });
    }
    None
}

/// Builds the parameters of the root ping (getProtocolVersion, function 1).
///
/// The device echoes `echo` in its reply.
#[must_use]
// [0] 0x00  [1] 0x00  [2] echo byte
pub fn encode_ping(echo: u8) -> [u8; 3] {
    [0x00, 0x00, echo]
}

/// Reads the answer to a ping.
///
/// A HID++ 1.0 error other than "unknown device" means the index is
/// served by something that speaks only HID++ 1.0 (logitech.md, Root,
/// getProtocolVersion).
///
/// # Errors
///
/// Returns [`Error::Disconnected`] for "unknown device" (an empty slot or a
/// sleeping mouse) and [`Error::Protocol`] for a HID++ 2.0 error or a
/// report that is not HID++.
// Reply: [4] protocol major  [5] protocol minor  [6] echo
// 1.0 error: [2] 0x8F  [5] error code
pub fn decode_ping(report: &[u8]) -> Result<PingReply> {
    match decode_response(report) {
        Ok(response) => Ok(PingReply::Hidpp20 {
            major: response.params[0],
            minor: response.params[1],
        }),
        Err(Error::Protocol { .. }) if report.get(2) == Some(&ERROR_1_0) => Ok(PingReply::Hidpp10),
        Err(error) => Err(error),
    }
}

/// Builds the receiver's HID++ 1.0 request for the pairing information of
/// one slot (register 0xB5, long register read).
///
/// It is a whole short report, written to the receiver's short collection.
#[must_use]
// [0] 0x10  [1] 0xFF (the receiver)  [2] 0x83 long register read
// [3] register 0xB5  [4] 0x20 + slot - 1  [5..7] 0
pub fn encode_pairing_information(slot: u8) -> [u8; 7] {
    [
        REPORT_SHORT,
        RECEIVER_INDEX,
        READ_LONG_REGISTER,
        PAIRING_REGISTER,
        PAIRING_INFORMATION.wrapping_add(slot.wrapping_sub(1)),
        0,
        0,
    ]
}

/// Reads the wireless PID of the device paired in `slot` out of the
/// receiver's pairing information reply.
///
/// Only the sub-register echo and the PID are read; the other bytes (the
/// reply also identifies the unit) are never kept.
///
/// # Errors
///
/// Returns [`Error::Protocol`] for an error reply (an empty slot answers
/// with HID++ 1.0 error 0x09) or a reply for another slot or register.
// Reply: [0] 0x11  [1] 0xFF  [2] 0x83  [3] 0xB5  [4] 0x20 + slot - 1
// [7..9] wireless PID (big endian)  [11] low nibble: device kind
pub fn decode_pairing_information(report: &[u8], slot: u8) -> Result<u16> {
    let response = decode_response(report)?;
    let expected = encode_pairing_information(slot);
    if report.get(..5)
        != Some(
            &[
                REPORT_LONG,
                expected[1],
                expected[2],
                expected[3],
                expected[4],
            ][..],
        )
    {
        return Err(protocol_error(format!(
            "not the pairing information of slot {slot}"
        )));
    }
    Ok(u16::from_be_bytes([response.params[3], response.params[4]]))
}

/// Half of the receiver's firmware version; each is a sub-register of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiverFirmware {
    /// Major and minor version.
    Version,
    /// Build number.
    Build,
}

/// Builds the receiver's HID++ 1.0 request for one half of its firmware version.
///
/// It is a whole short report, written to the receiver's short collection.
#[must_use]
// [0] 0x10  [1] 0xFF (the receiver)  [2] 0x81 short register read
// [3] register 0xF1  [4] 1 = version, 2 = build  [5..7] 0
pub fn encode_receiver_firmware(half: ReceiverFirmware) -> [u8; 7] {
    let sub_register = match half {
        ReceiverFirmware::Version => 1,
        ReceiverFirmware::Build => 2,
    };
    [
        REPORT_SHORT,
        RECEIVER_INDEX,
        READ_SHORT_REGISTER,
        FIRMWARE_REGISTER,
        sub_register,
        0,
        0,
    ]
}

/// Reads the two bytes of one half of the receiver's firmware version, for
/// [`firmware_text`].
///
/// # Errors
///
/// Returns [`Error::Protocol`] for an error reply or a reply to another request, and
/// [`Error::Disconnected`] for the HID++ 1.0 error "unknown device".
// Reply: [0..5] as the request  [5] major, or build high byte  [6] minor, or build low byte
pub fn decode_receiver_firmware(report: &[u8], half: ReceiverFirmware) -> Result<[u8; 2]> {
    let response = decode_response(report)?;
    if report.get(..5) != Some(&encode_receiver_firmware(half)[..5]) {
        return Err(protocol_error(format!(
            "not the firmware {half:?} of the receiver"
        )));
    }
    Ok([response.params[1], response.params[2]])
}

/// Builds the parameter of the 0x0003 request for one entity: function 1, never function
/// 0, whose reply holds the unit ID.
#[must_use]
// [0] entity
pub fn encode_get_firmware(entity: u8) -> [u8; 1] {
    [entity]
}

/// Reads the version out of a 0x0003 function 1 reply, or `None` if the entity is not the
/// main program (but the bootloader, for example).
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is too short.
// [0] type (low nibble): 0 = main program, 1 = bootloader  [1..4] name (ASCII)
// [4] major  [5] minor  [6..8] build (big endian)
pub fn decode_firmware(params: &[u8]) -> Result<Option<String>> {
    let params = require(params, 8, "firmware reply")?;
    let is_main = params[0] & ENTITY_TYPE_MASK == ENTITY_MAIN_PROGRAM;
    Ok(is_main.then(|| firmware_text([params[4], params[5]], [params[6], params[7]])))
}

/// Returns a firmware version as the vendor app writes it: the hexadecimal digits, without
/// leading zeros.
#[must_use]
// version: [0] major  [1] minor; build: big endian
pub fn firmware_text(version: [u8; 2], build: [u8; 2]) -> String {
    let [major, minor] = version;
    let build = u16::from_be_bytes(build);
    format!("{major:x}.{minor:x}.{build:x}")
}

/// Reads the length of the device name out of a 0x0005 getCount reply.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if the reply is empty.
// [0] name length in bytes
pub fn decode_name_length(params: &[u8]) -> Result<usize> {
    Ok(usize::from(require(params, 1, "getCount reply")?[0]))
}

/// Returns the bytes of the name in one 0x0005 getDeviceName reply.
///
/// `remaining` is how many bytes of the name are still missing; a reply
/// carries up to 16 and is zero-padded after the end.
#[must_use]
// [0..] the next name bytes, from the requested offset
pub fn name_part(params: &[u8], remaining: usize) -> &[u8] {
    &params[..remaining.min(params.len())]
}

/// Turns the collected name bytes into text, replacing invalid UTF-8.
#[must_use]
pub fn decode_name(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_end_matches('\0')
        .trim()
        .to_owned()
}

/// Returns the first `len` bytes of `params`, or a protocol error.
fn require<'a>(params: &'a [u8], len: usize, what: &str) -> Result<&'a [u8]> {
    params.get(..len).ok_or_else(|| {
        protocol_error(format!(
            "{what} has {} bytes, expected at least {len}",
            params.len()
        ))
    })
}

fn dpi_to_wire(dpi: Dpi) -> Result<u16> {
    u16::try_from(dpi.get()).map_err(|_| protocol_error(format!("{dpi} does not fit 16 bits")))
}

fn lift_off_from_wire(raw: u8) -> Result<LiftOff> {
    match raw {
        LIFT_OFF_LOW => Ok(LiftOff::Low),
        LIFT_OFF_MEDIUM => Ok(LiftOff::Medium),
        LIFT_OFF_HIGH => Ok(LiftOff::High),
        other => Err(protocol_error(format!("unknown lift-off distance {other}"))),
    }
}

fn lift_off_to_wire(lift_off: LiftOff) -> u8 {
    match lift_off {
        LiftOff::Low => LIFT_OFF_LOW,
        LiftOff::Medium => LIFT_OFF_MEDIUM,
        LiftOff::High => LIFT_OFF_HIGH,
    }
}

/// Returns the bit and wire index of a rate: 0 = 125 Hz ... 6 = 8000 Hz.
fn rate_index(rate: PollingRate) -> u8 {
    match rate {
        PollingRate::Hz125 => 0,
        PollingRate::Hz250 => 1,
        PollingRate::Hz500 => 2,
        PollingRate::Hz1000 => 3,
        PollingRate::Hz2000 => 4,
        PollingRate::Hz4000 => 5,
        PollingRate::Hz8000 => 6,
    }
}

/// Returns the CRC-CCITT of `data`: start 0xFFFF, polynomial 0x1021.
fn crc_ccitt(data: &[u8]) -> u16 {
    data.iter().fold(0xFFFF, |crc, &byte| {
        (0..8).fold(crc ^ u16::from(byte) << 8, |crc, _| {
            let shifted = crc << 1;
            if crc & 0x8000 == 0 {
                shifted
            } else {
                shifted ^ 0x1021
            }
        })
    })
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
        ERROR_2_0_BUSY => "BUSY",
        0x09 => "UNSUPPORTED",
        _ => "UNKNOWN_CODE",
    }
}

fn error_name_1_0(code: u8) -> &'static str {
    match code {
        0x01 => INVALID_SUB_ID,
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
    fn decode_dpi_event_reads_both_axes() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, `set dpi-xy 1600 800`
        let params = [0x00, 0x06, 0x40, 0x03, 0x20, 0x02, 0x00, 0x00];
        let both = (Dpi::new(1600).unwrap(), Dpi::new(800).unwrap());
        assert_eq!(decode_dpi_event(&params).unwrap(), both);

        // Built here: no capture shows a cut event or a DPI of 0.
        for broken in [
            &params[..5],
            &[],
            &[0x00, 0x00, 0x00, 0x03, 0x20, 0x02],
            &[0x00, 0x06, 0x40, 0x00, 0x00, 0x02],
        ] {
            let result = decode_dpi_event(broken);
            assert!(
                matches!(result, Err(Error::Protocol { .. })),
                "{broken:02x?}: {result:?}"
            );
        }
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

    // Parameters of a recorded reply, as the driver gets them from decode_response.
    fn params_of(report: &[u8]) -> [u8; 16] {
        decode_response(report).unwrap().params
    }

    // The four recorded getDpiList replies for the X axis, in page order.
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable DPI (0x2202, index 0x09) Function 2 (DPI list), sensor 0, axis X, pages 0 to 3
    const DPI_LIST_PAGES: [[u8; 20]; 4] = [
        [
            0x11, 0x01, 0x09, 0x2a, 0x00, 0x00, 0x00, 0x00, 0x64, 0xe0, 0x01, 0x00, 0xc8, 0xe0,
            0x02, 0x01, 0xf4, 0xe0, 0x05, 0x03,
        ],
        [
            0x11, 0x01, 0x09, 0x2b, 0x00, 0x00, 0x01, 0xe8, 0xe0, 0x0a, 0x07, 0xd0, 0xe0, 0x14,
            0x13, 0x88, 0xe0, 0x32, 0x27, 0x10,
        ],
        [
            0x11, 0x01, 0x09, 0x2b, 0x00, 0x00, 0x02, 0xe0, 0x64, 0x4e, 0x20, 0xe0, 0x7d, 0x7d,
            0x00, 0xe0, 0xc8, 0xab, 0xe0, 0x00,
        ],
        [
            0x11, 0x01, 0x09, 0x2b, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ],
    ];

    fn dpi(value: u32) -> Dpi {
        Dpi::new(value).unwrap()
    }

    // The recorded getDpi reply: 800 DPI on both axes, lift-off 2.
    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable DPI (0x2202, index 0x09) Function 5 (get DPI), sensor 0
    const GET_DPI_REPLY: [u8; 20] = [
        0x11, 0x01, 0x09, 0x5a, 0x00, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x02, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    fn segment(from: u32, to: u32, step: u32) -> DpiSegment {
        DpiSegment { from, to, step }
    }

    #[test]
    fn dpi_ranges_of_recorded_list_keep_every_step() {
        let mut list = Vec::new();
        for page in &DPI_LIST_PAGES {
            list.extend_from_slice(dpi_list_page_data(&params_of(page)).unwrap());
        }

        let range = decode_dpi_ranges(&list).unwrap();

        // logitech.md, getDpiList, the decoded table.
        assert_eq!(
            range.segments(),
            [
                segment(100, 200, 1),
                segment(200, 500, 2),
                segment(500, 1000, 5),
                segment(1000, 2000, 10),
                segment(2000, 5000, 20),
                segment(5000, 10_000, 50),
                segment(10_000, 20_000, 100),
                segment(20_000, 32_000, 125),
                segment(32_000, 44_000, 200),
            ]
        );
    }

    #[test]
    fn dpi_ranges_of_recorded_list_take_only_values_on_a_step() {
        let mut list = Vec::new();
        for page in &DPI_LIST_PAGES {
            list.extend_from_slice(dpi_list_page_data(&params_of(page)).unwrap());
        }

        let range = decode_dpi_ranges(&list).unwrap();

        for value in [
            100, 200, 500, 1000, 2000, 5000, 10_000, 20_000, 32_000, 44_000,
        ] {
            assert!(range.contains(dpi(value)), "{value}");
        }
        for value in [201, 11_131, 11_150, 20_050, 44_100] {
            assert!(!range.contains(dpi(value)), "{value}");
        }
        assert_eq!(range.count(), 957);
    }

    #[test]
    fn dpi_ranges_of_plain_values_use_the_gap_as_step() {
        // Built here: 400, 800, 1600 and the end marker.
        let list = [0x01, 0x90, 0x03, 0x20, 0x06, 0x40, 0x00, 0x00];

        let range = decode_dpi_ranges(&list).unwrap();

        assert_eq!(
            range.segments(),
            [segment(400, 800, 400), segment(800, 1600, 800)]
        );
        assert!(!range.contains(dpi(1200)));
    }

    #[test]
    fn dpi_ranges_of_single_value_is_that_value() {
        // Built here: 800 and the end marker.
        let list = [0x03, 0x20, 0x00, 0x00];

        let range = decode_dpi_ranges(&list).unwrap();

        assert_eq!(range.segments(), [segment(800, 800, 1)]);
    }

    #[test]
    fn dpi_ranges_without_end_marker_is_protocol_error() {
        // Built here: the first two pages of the recorded list, no end yet.
        let mut list = Vec::new();
        for page in &DPI_LIST_PAGES[..2] {
            list.extend_from_slice(dpi_list_page_data(&params_of(page)).unwrap());
        }

        let result = decode_dpi_ranges(&list);

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn dpi_ranges_with_bad_lists_are_protocol_errors() {
        // Built here: empty, odd length, starts with a step, step without
        // last value, falling values, step that does not divide its range,
        // a value below the lowest DPI (16).
        let bad: [&[u8]; 7] = [
            &[],
            &[0x03, 0x20, 0x00],
            &[0xe0, 0x01, 0x00, 0xc8, 0x00, 0x00],
            &[0x00, 0x64, 0xe0, 0x01, 0x00, 0x00],
            &[0x03, 0x20, 0x01, 0x90, 0x00, 0x00],
            &[0x00, 0x64, 0xe0, 0x07, 0x00, 0xc8, 0x00, 0x00],
            &[0x00, 0x10, 0x00, 0x00],
        ];

        for list in bad {
            assert!(
                matches!(decode_dpi_ranges(list), Err(Error::Protocol { .. })),
                "{list:02x?}"
            );
        }
    }

    #[test]
    fn dpi_list_page_data_of_short_reply_is_protocol_error() {
        // Built here: a reply cut inside its header.
        assert!(matches!(
            dpi_list_page_data(&[0x00, 0x00]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn encode_get_dpi_list_puts_sensor_axis_page_in_order() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable DPI (0x2202, index 0x09) Function 2 (DPI list), sensor 0, axis Y, page 3: `00 01 03`
        assert_eq!(encode_get_dpi_list(0, 1, 3), [0x00, 0x01, 0x03]);
    }

    #[test]
    fn encode_get_dpi_is_the_sensor() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable DPI (0x2202, index 0x09) Function 5 (get DPI), sensor 0
        assert_eq!(encode_get_dpi(0), [0x00]);
    }

    #[test]
    fn decode_dpi_of_recorded_reply_is_800_both_axes() {
        let params = params_of(&GET_DPI_REPLY);

        let (x, y) = decode_dpi(&params).unwrap();

        assert_eq!((x, y), (dpi(800), dpi(800)));
    }

    #[test]
    fn decode_dpi_current_zero_falls_back_to_default() {
        // Built here: current X 0, default X 800, current Y 1600, default Y 400.
        let params = [0x00, 0x00, 0x00, 0x03, 0x20, 0x06, 0x40, 0x01, 0x90, 0x02];

        let (x, y) = decode_dpi(&params).unwrap();

        assert_eq!((x, y), (dpi(800), dpi(1600)));
    }

    #[test]
    fn decode_dpi_too_short_or_out_of_range_is_protocol_error() {
        // Built here: 8 bytes; 51200 DPI (above Dpi::MAX) as current X.
        let short = [0x00, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x03];
        let too_high = [0x00, 0xc8, 0x00, 0x03, 0x20, 0x03, 0x20, 0x03, 0x20, 0x02];

        assert!(matches!(decode_dpi(&short), Err(Error::Protocol { .. })));
        assert!(matches!(decode_dpi(&too_high), Err(Error::Protocol { .. })));
    }

    #[test]
    fn decode_lift_off_of_recorded_reply_is_medium() {
        let params = params_of(&GET_DPI_REPLY);

        assert_eq!(decode_lift_off(&params).unwrap(), LiftOff::Medium);
    }

    #[test]
    fn decode_lift_off_unknown_code_or_short_reply_is_protocol_error() {
        // Built here: 0 (the mouse refuses it), 4, and a reply of 9 bytes.
        let mut params = [0; 16];
        params[9] = 0;
        assert!(matches!(
            decode_lift_off(&params),
            Err(Error::Protocol { .. })
        ));
        params[9] = 4;
        assert!(matches!(
            decode_lift_off(&params),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_lift_off(&params[..9]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn encode_set_dpi_follows_documented_layout() {
        // logitech.md, setDpi example [S11]: `00 03 20 03 20 02` is 800 DPI
        // on both axes with lift-off 2 (medium).
        let params = encode_set_dpi(0, dpi(800), dpi(800), 2).unwrap();

        assert_eq!(params, [0x00, 0x03, 0x20, 0x03, 0x20, 0x02]);
    }

    #[test]
    fn encode_set_dpi_keeps_x_and_y_apart() {
        // Built here: 3200 on X, 1600 on Y, lift-off low.
        let params = encode_set_dpi(0, dpi(3200), dpi(1600), 1).unwrap();

        assert_eq!(params, [0x00, 0x0c, 0x80, 0x06, 0x40, 0x01]);
    }

    #[test]
    fn encode_set_lift_off_never_sends_zero() {
        // Built here: documented mapping 1 = low, 2 = medium, 3 = high.
        let codes = [LiftOff::Low, LiftOff::Medium, LiftOff::High]
            .map(|lift_off| encode_set_lift_off(0, dpi(800), dpi(800), lift_off).unwrap()[5]);

        assert_eq!(codes, [1, 2, 3]);
    }

    #[test]
    fn lift_off_survives_encode_then_decode() {
        // Built here: a setDpi request read back as a getDpi reply (same
        // fields up to the sensor byte, then defaults zero).
        for lift_off in [LiftOff::Low, LiftOff::Medium, LiftOff::High] {
            let request = encode_set_lift_off(0, dpi(800), dpi(800), lift_off).unwrap();

            assert_eq!(
                decode_lift_off(&[0, 0, 0, 0, 0, 0, 0, 0, 0, request[5]]).unwrap(),
                lift_off
            );
        }
    }

    #[test]
    fn decode_sensor_count_of_recorded_reply_is_one() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable DPI (0x2202, index 0x09) Function 0 (sensor count)
        let report = [
            0x11, 0x01, 0x09, 0x0a, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];

        assert_eq!(decode_sensor_count(&params_of(&report)).unwrap(), 1);
        assert!(decode_sensor_count(&[]).is_err());
    }

    #[test]
    fn decode_rate_list_of_recorded_reply_is_125_to_8000() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable report rate (0x8061, index 0x0C) Function 1 (rate list), parameter 0
        let report = [
            0x11, 0x01, 0x0c, 0x1a, 0x00, 0x7f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];

        let rates = decode_rate_list(&params_of(&report)).unwrap();

        assert_eq!(rates, PollingRate::ALL.to_vec());
    }

    #[test]
    fn decode_rate_list_of_older_firmware_stops_at_2000() {
        // logitech.md: `0x001F` before the 8 kHz firmware [S5][S10].
        let rates = decode_rate_list(&[0x00, 0x1f]).unwrap();

        assert_eq!(rates, PollingRate::ALL[..5].to_vec());
    }

    #[test]
    fn decode_rate_list_with_unknown_bit_or_short_reply_is_protocol_error() {
        // Built here: bit 7 (above 8000 Hz) set; one byte only.
        assert!(matches!(
            decode_rate_list(&[0x00, 0xff]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_rate_list(&[0x7f]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn decode_rate_of_recorded_reply_is_1000_hz() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable report rate (0x8061, index 0x0C) Function 2 (current rate), parameter 0
        let report = [
            0x11, 0x01, 0x0c, 0x2a, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];

        let rate = decode_rate(&params_of(&report)).unwrap();

        assert_eq!(rate, PollingRate::Hz1000);
    }

    #[test]
    fn decode_rate_index_above_six_or_empty_is_protocol_error() {
        // Built here: index 7 would be above 8000 Hz.
        assert!(matches!(decode_rate(&[7]), Err(Error::Protocol { .. })));
        assert!(matches!(decode_rate(&[]), Err(Error::Protocol { .. })));
    }

    #[test]
    fn encode_set_rate_is_the_documented_index_and_decode_rate_reads_it_back() {
        // Built here: documented table, index 0 = 125 Hz ... 6 = 8000 Hz.
        for (index, rate) in PollingRate::ALL.into_iter().enumerate() {
            let params = encode_set_rate(rate);

            assert_eq!(usize::from(params[0]), index);
            assert_eq!(decode_rate(&params).unwrap(), rate);
        }
    }

    #[test]
    fn decode_battery_of_recorded_reply_is_91_percent_not_charging() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Unified battery (0x1004, index 0x06) getStatus (function 1)
        let report = [
            0x11, 0x01, 0x06, 0x1a, 0x5b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];

        let battery = decode_battery(&params_of(&report)).unwrap();

        assert_eq!(battery, Some(Battery::new(91, false).unwrap()));
    }

    #[test]
    fn decode_battery_charging_statuses_are_charging_only_for_1_and_2() {
        // Built here: statuses from the doc (0 discharging, 1 charging,
        // 2 charging slowly, 3 full, 4 error), 50 % each.
        let charging = [0, 1, 2, 3, 4].map(|status| {
            let battery = decode_battery(&[50, 0x04, status, 0]).unwrap();
            battery.unwrap().charging
        });

        assert_eq!(charging, [false, true, true, false, false]);
    }

    #[test]
    fn decode_battery_without_a_charge_is_unknown_unless_critical() {
        // Built here: charge 0 with each level bit of the doc, and with none.
        for level in [0x00, 0x02, 0x04, 0x08] {
            assert_eq!(decode_battery(&[0, level, 0]).unwrap(), None, "{level}");
        }
        assert_eq!(
            decode_battery(&[0, 0x01, 0]).unwrap(),
            Some(Battery::new(0, false).unwrap())
        );
    }

    #[test]
    fn decode_battery_above_100_unknown_status_or_short_is_protocol_error() {
        // Built here: 101 %, status 5, two bytes.
        assert!(matches!(
            decode_battery(&[101, 0x08, 0x00]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_battery(&[50, 0x08, 0x05]),
            Err(Error::Protocol { .. })
        ));
        assert!(matches!(
            decode_battery(&[50, 0x08]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn decode_onboard_mode_of_recorded_reply_is_host() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Onboard profiles (0x8100, index 0x0D) Function 2 (onboard mode)
        let report = [
            0x11, 0x01, 0x0d, 0x2a, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];

        let mode = decode_onboard_mode(&params_of(&report)).unwrap();

        assert_eq!(mode, OnboardMode::Host);
    }

    #[test]
    fn decode_onboard_mode_onboard_and_unknown() {
        // Built here: 1 = onboard (documented); 0, 3 and empty are not modes.
        assert_eq!(decode_onboard_mode(&[1]).unwrap(), OnboardMode::Onboard);
        for params in [&[0][..], &[3], &[]] {
            assert!(matches!(
                decode_onboard_mode(params),
                Err(Error::Protocol { .. })
            ));
        }
    }

    #[test]
    fn encode_set_onboard_mode_host_is_two() {
        // Built here: logitech.md, setOnboardMode takes 1 (onboard) or 2 (host).
        assert_eq!(encode_set_onboard_mode(OnboardMode::Host), [2]);
        assert_eq!(encode_set_onboard_mode(OnboardMode::Onboard), [1]);
    }

    #[test]
    fn decode_sensor_capabilities_of_recorded_reply_sets_xy_and_lift_off() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Extended adjustable DPI (0x2202, index 0x09) Function 1 (capabilities), sensor 0
        let report = [
            0x11, 0x01, 0x09, 0x1a, 0x00, 0x05, 0x0f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];

        let capabilities = decode_sensor_capabilities(&params_of(&report)).unwrap();

        assert_eq!(
            capabilities,
            SensorCapabilities {
                dpi_xy: true,
                lift_off: true
            }
        );
    }

    #[test]
    fn decode_sensor_capabilities_without_flags_or_short_reply() {
        // Built here: flags 0x00; two bytes only.
        assert_eq!(
            decode_sensor_capabilities(&[0x00, 0x05, 0x00]).unwrap(),
            SensorCapabilities {
                dpi_xy: false,
                lift_off: false
            }
        );
        assert!(matches!(
            decode_sensor_capabilities(&[0x00, 0x05]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn decode_notification_of_recorded_link_flags_is_down_or_up() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched off / switched on / after G HUB's receiver traffic
        let off = [0x10, 0x01, 0x41, 0x11, 0x62, 0xa9, 0x40];
        let on = [0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40];
        let bit_7_clear = [0x10, 0x01, 0x41, 0x11, 0x22, 0xa9, 0x40];

        let states = [off, on, bit_7_clear].map(|report| decode_notification(&report, 0x01));

        assert_eq!(
            states,
            [
                Some(Notification::Link { up: false }),
                Some(Notification::Link { up: true }),
                Some(Notification::Link { up: true }),
            ]
        );
    }

    #[test]
    fn decode_notification_of_recorded_battery_event_is_feature_event() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Cable, Battery event over the cable (software ID 0), unsolicited
        let report = long(&[0x11, 0xff, 0x06, 0x00, 0x5c, 0x08, 0x01, 0x01]);

        let notification = decode_notification(&report, 0xFF).unwrap();

        let Notification::Event {
            feature_index,
            function,
            params,
        } = notification
        else {
            panic!("not an event: {notification:?}");
        };
        assert_eq!((feature_index, function), (0x06, 0));
        assert_eq!(params[..4], [0x5c, 0x08, 0x01, 0x01]);
    }

    #[test]
    fn decode_notification_of_reply_error_or_other_device_is_none() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Unified battery (0x1004, index 0x06) getStatus (function 1)
        let reply = long(&[0x11, 0x01, 0x06, 0x1a, 0x5b, 0x08]);
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Receiver, ping to slot 1 while the mouse was asleep
        let asleep = [0x10, 0x01, 0x8f, 0x00, 0x1a, 0x08, 0x00];
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Connection notifications, mouse switched on
        let link = [0x10, 0x01, 0x41, 0x11, 0xa2, 0xa9, 0x40];

        assert_eq!(decode_notification(&reply, 0x01), None);
        assert_eq!(decode_notification(&asleep, 0x01), None);
        assert_eq!(decode_notification(&link, 0x02), None);
        assert_eq!(decode_notification(&[0x10, 0x01], 0x01), None);
    }

    #[test]
    fn encode_ping_matches_recorded_ping() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) Ping, long request
        let params = encode_ping(0x5b);

        assert_eq!(params, [0x00, 0x00, 0x5b]);
    }

    #[test]
    fn decode_ping_of_recorded_reply_is_hidpp_2_0_with_version() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Root (0x0000) Ping, short request
        let report = long(&[0x11, 0x01, 0x00, 0x1a, 0x04, 0x02, 0x5a]);

        let reply = decode_ping(&report);

        assert_eq!(reply.ok(), Some(PingReply::Hidpp20 { major: 4, minor: 2 }));
    }

    #[test]
    fn decode_ping_of_recorded_receiver_error_is_hidpp_1_0() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Receiver, Receiver ping
        let report = [0x10, 0xff, 0x8f, 0x00, 0x10, 0x01, 0x00];

        let reply = decode_ping(&report);

        assert_eq!(reply.ok(), Some(PingReply::Hidpp10));
    }

    #[test]
    fn decode_ping_of_recorded_sleeping_slot_is_disconnected() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Receiver, Ping to slot 1 while the mouse was asleep
        let report = [0x10, 0x01, 0x8f, 0x00, 0x1a, 0x08, 0x00];

        let reply = decode_ping(&report);

        assert!(matches!(reply, Err(Error::Disconnected)));
    }

    #[test]
    fn decode_ping_of_hidpp_2_0_error_is_protocol_error() {
        // Built here: a 2.0 error for the root ping (invalid function).
        let report = long(&[0x11, 0xff, 0xff, 0x00, 0x1a, 0x07]);

        let reply = decode_ping(&report);

        assert!(matches!(reply, Err(Error::Protocol { .. })));
    }

    #[test]
    fn encode_get_rate_names_the_connection_type() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Report rate getter after a set
        assert_eq!(encode_get_rate(Connection::Wired), [0x00]);
        assert_eq!(encode_get_rate(Connection::Wireless), [0x01]);
    }

    #[test]
    fn encode_pairing_information_matches_recorded_slot_1_request() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, pairing information of slot 1
        let report = encode_pairing_information(1);

        assert_eq!(report, [0x10, 0xff, 0x83, 0xb5, 0x20, 0x00, 0x00]);
    }

    #[test]
    fn decode_pairing_information_of_recorded_reply_is_wireless_pid() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, pairing information of slot 1
        // The masked (`xx`) bytes are zero here.
        let report = long(&[
            0x11, 0xff, 0x83, 0xb5, 0x20, 0x00, 0x00, 0x40, 0xa9, 0x00, 0x00, 0x02,
        ]);

        let pid = decode_pairing_information(&report, 1);

        assert_eq!(pid.ok(), Some(0x40A9));
    }

    #[test]
    fn decode_pairing_information_of_recorded_empty_slot_is_protocol_error() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, pairing information of slot 2
        let report = [0x10, 0xff, 0x8f, 0x83, 0xb5, 0x09, 0x00];

        let pid = decode_pairing_information(&report, 2);

        assert!(matches!(pid, Err(Error::Protocol { .. })));
    }

    #[test]
    fn decode_pairing_information_of_other_slot_is_protocol_error() {
        // Built here: the slot 1 reply read as the answer for slot 2.
        let report = long(&[0x11, 0xff, 0x83, 0xb5, 0x20, 0x00, 0x00, 0x40, 0xa9]);

        let pid = decode_pairing_information(&report, 2);

        assert!(matches!(pid, Err(Error::Protocol { .. })));
    }

    #[test]
    fn decode_firmware_of_recorded_entities_is_the_main_program_alone() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Firmware versions
        let bootloader = [0x01, 0x42, 0x4c, 0x31, 0x71, 0x00, 0x00, 0x12];
        let main = [0x00, 0x4d, 0x50, 0x4d, 0x32, 0x05, 0x00, 0x29];
        // Built here: the high nibble is not a part of the type.
        let mut flagged = main;
        flagged[0] = 0x10;

        assert_eq!(decode_firmware(&bootloader).unwrap(), None);
        for params in [main, flagged] {
            assert_eq!(decode_firmware(&params).unwrap().unwrap(), "32.5.29");
        }
        assert!(matches!(
            decode_firmware(&main[..7]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn receiver_firmware_of_recorded_replies_is_7_2_11() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Firmware versions
        let version = [0x10, 0xff, 0x81, 0xf1, 0x01, 0x07, 0x02];
        let build = [0x10, 0xff, 0x81, 0xf1, 0x02, 0x00, 0x11];

        let text = firmware_text(
            decode_receiver_firmware(&version, ReceiverFirmware::Version).unwrap(),
            decode_receiver_firmware(&build, ReceiverFirmware::Build).unwrap(),
        );

        assert_eq!(text, "7.2.11");
        assert_eq!(
            encode_receiver_firmware(ReceiverFirmware::Version),
            [0x10, 0xff, 0x81, 0xf1, 0x01, 0x00, 0x00]
        );
        assert_eq!(
            encode_receiver_firmware(ReceiverFirmware::Build),
            [0x10, 0xff, 0x81, 0xf1, 0x02, 0x00, 0x00]
        );
        assert!(matches!(
            decode_receiver_firmware(&build, ReceiverFirmware::Version),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn firmware_text_joins_both_bytes_of_the_build() {
        // Built here.
        assert_eq!(firmware_text([0x0a, 0x10], [0x01, 0x05]), "a.10.105");
    }

    #[test]
    fn decode_name_length_of_recorded_reply_is_7() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, getCount
        let length = decode_name_length(&[0x07]);

        assert_eq!(length.ok(), Some(7));
    }

    #[test]
    fn name_part_of_recorded_reply_is_trimmed_to_the_length() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, getDeviceName offset 0
        let mut params = [0; 16];
        params[..7].copy_from_slice(b"PRO X 2");

        let part = name_part(&params, 7);

        assert_eq!(part, b"PRO X 2");
        assert_eq!(decode_name(part), "PRO X 2");
    }

    #[test]
    fn is_register_reply_to_other_sub_register_is_false() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, pairing information of slot 1
        let reply = long(&[0x11, 0xff, 0x83, 0xb5, 0x20, 0x00, 0x00, 0x40, 0xa9]);

        assert!(is_register_reply_to(&encode_pairing_information(1), &reply));
        assert!(!is_register_reply_to(
            &encode_pairing_information(2),
            &reply
        ));
    }

    #[test]
    fn is_register_reply_to_recorded_error_is_true_for_every_slot() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Device name and pairing information, pairing information of slot 2
        let error = [0x10, 0xff, 0x8f, 0x83, 0xb5, 0x09, 0x00];

        assert!(is_register_reply_to(&encode_pairing_information(2), &error));
        assert!(is_register_reply_to(&encode_pairing_information(5), &error));
    }

    #[test]
    fn mode_status_of_every_recorded_value() {
        // capture: 0x8090 function 0 after each change (logitech.md, "Mode status").
        for (byte, surface, switches) in [
            (0x03, SurfaceMode::Gaming, SwitchMode::Hybrid),
            (0x05, SurfaceMode::Standard, SwitchMode::Hybrid),
            (0x01, SurfaceMode::Auto, SwitchMode::Hybrid),
            (0x00, SurfaceMode::Auto, SwitchMode::Optical),
            (0x04, SurfaceMode::Standard, SwitchMode::Optical),
        ] {
            let expected = ModeStatus { surface, switches };

            assert_eq!(decode_mode_status(&[0x00, byte]).unwrap(), expected);
            assert_eq!(encode_set_mode_status(expected), [0x00, byte, 0x00, 0x07]);
        }
    }

    #[test]
    fn mode_status_that_is_unknown_or_too_short_is_an_error() {
        for params in [&[0x00, 0x07][..], &[0x00, 0x06], &[0x00], &[]] {
            assert!(
                matches!(decode_mode_status(params), Err(Error::Protocol { .. })),
                "{params:02x?}"
            );
        }
    }

    #[test]
    fn mode_config_needs_both_bits() {
        // capture: 0x8090 function 2 answered `00 0c`; the others are built here.
        for (byte, has_both) in [(0x0c, true), (0x04, false), (0x08, false), (0x00, false)] {
            assert_eq!(decode_mode_config(&[0x00, byte]).unwrap(), has_both);
        }
        assert!(matches!(
            decode_mode_config(&[0x00]),
            Err(Error::Protocol { .. })
        ));
    }

    #[test]
    fn scroll_guard_is_sent_in_units_of_10_ms() {
        // capture: 0x80E0 function 2 for 100, 600 and 1000 ms and off.
        for (ms, byte) in [(100, 0x0a), (600, 0x3c), (1000, 0x64)] {
            let guard = ScrollGuard::after_ms(ms).unwrap();

            assert_eq!(encode_scroll_guard(guard), [byte]);
        }
        assert_eq!(encode_scroll_guard(ScrollGuard::OFF), [0x00]);
    }

    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Onboard profiles, sector 1
    fn factory_sector() -> [u8; SECTOR_LEN] {
        let mut sector = [0xFF; SECTOR_LEN];
        sector[..0x44].copy_from_slice(&[
            0x03, 0x03, 0x00, 0x00, 0x20, 0x03, 0x20, 0x03, 0x02, 0xb0, 0x04, 0xb0, 0x04, 0x02,
            0x40, 0x06, 0x40, 0x06, 0x02, 0x60, 0x09, 0x60, 0x09, 0x02, 0x80, 0x0c, 0x80, 0x0c,
            0x02, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
            0xff, 0xff, 0x3c, 0x00, 0x2c, 0x01, 0x80, 0x01, 0x00, 0x01, 0x80, 0x01, 0x00, 0x02,
            0x80, 0x01, 0x00, 0x04, 0x80, 0x01, 0x00, 0x08, 0x80, 0x01, 0x00, 0x10,
        ]);
        sector[0xd0..].copy_from_slice(&[
            0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f, 0x40, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x1f, 0x40, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x1f, 0x40, 0x32, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f, 0x40, 0x32,
            0x00, 0x00, 0x03, 0x84, 0xdb,
        ]);
        sector
    }

    // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Onboard profiles, sector 2;
    // the parts that are equal to those of sector 1 come from there.
    fn test_sector() -> [u8; SECTOR_LEN] {
        let mut sector = factory_sector();
        sector[..0x04].copy_from_slice(&[0x04, 0x03, 0x01, 0x00]);
        sector[0x10..0x1d].copy_from_slice(&[
            0xa4, 0x06, 0x02, 0x60, 0x09, 0x60, 0x09, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02,
        ]);
        sector[0x25] = 0x3c;
        sector[0x38..0x44].copy_from_slice(&[
            0x90, 0x0b, 0x00, 0x00, 0x80, 0x02, 0x01, 0x06, 0x80, 0x03, 0x00, 0xe9,
        ]);
        sector[0x70..0x84].copy_from_slice(&[
            0x90, 0x05, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x90, 0x0b, 0x00, 0x00, 0x90, 0x03,
            0x00, 0x00, 0x90, 0x0a, 0x00, 0x00,
        ]);
        let name: Vec<u8> = "PROFILE_NAME_DEFAULT"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        sector[0xa0..0xd0].fill(0);
        sector[0xa0..0xa0 + name.len()].copy_from_slice(&name);
        sector[0xfd..].copy_from_slice(&[0x94, 0x4d]);
        sector
    }

    #[test]
    fn profile_memory_of_recorded_replies_is_known() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Onboard profiles, functions 0, 4 and 11
        let memory = decode_profile_memory(&[
            0x01, 0x07, 0x01, 0x05, 0x01, 0x05, 0x10, 0x00, 0xff, 0x0a, 0x04,
        ])
        .unwrap();

        assert_eq!(
            memory,
            ProfileMemory {
                format: 7,
                profiles: 5,
                sector_size: 255
            }
        );
        assert!(memory.is_known());
        // Built here: another format and another size.
        assert!(
            !ProfileMemory {
                format: 6,
                ..memory
            }
            .is_known()
        );
        let larger = ProfileMemory {
            sector_size: 256,
            ..memory
        };
        assert!(!larger.is_known());
        assert_eq!(decode_active_profile(&[0x00, 0x01]).unwrap(), 1);
        assert_eq!(decode_active_profile(&[0x01, 0x01]).unwrap(), 0x0101);
        assert_eq!(decode_dpi_slot(&[0x00]).unwrap(), 0);
    }

    #[test]
    fn read_sector_matches_the_recorded_requests() {
        // capture: docs/protocols/captures/logitech-pro-x-superlight-2.md, Onboard profiles, function 5
        assert_eq!(encode_read_sector(1, 0), [0x00, 0x01, 0x00, 0x00]);
        assert_eq!(encode_read_sector(1, 239), [0x00, 0x01, 0x00, 0xef]);
    }

    #[test]
    fn checksum_of_recorded_sectors_is_right_and_a_changed_byte_breaks_it() {
        for sector in [factory_sector(), test_sector()] {
            assert!(is_sector_whole(&sector));
            for at in [0, 0x25, 252, 253, 254] {
                let mut changed = sector;
                changed[at] ^= 0x01;
                assert!(!is_sector_whole(&changed), "byte {at}");
            }
        }
        assert!(!is_sector_whole(&[0xFF]));
    }

    #[test]
    fn factory_profile_decodes() {
        let profile = decode_profile(&factory_sector(), 0).unwrap();

        assert_eq!(
            profile,
            StoredProfile {
                wireless_rate: Some(PollingRate::Hz1000),
                dpi: Some((dpi(800), dpi(800))),
                slots: [
                    Some((dpi(800), dpi(800))),
                    Some((dpi(1200), dpi(1200))),
                    Some((dpi(1600), dpi(1600))),
                    Some((dpi(2400), dpi(2400))),
                    Some((dpi(3200), dpi(3200))),
                ],
                lift_off: Some(LiftOff::Medium),
                scroll_guard: Some(ScrollGuard::OFF),
                has_factory_buttons: true,
            }
        );
    }

    #[test]
    fn test_profile_decodes_to_the_values_that_were_set() {
        let profile = decode_profile(&test_sector(), 2).unwrap();

        assert_eq!(
            profile,
            StoredProfile {
                wireless_rate: Some(PollingRate::Hz2000),
                dpi: Some((dpi(1600), dpi(1700))),
                slots: [
                    Some((dpi(800), dpi(800))),
                    Some((dpi(1200), dpi(1200))),
                    Some((dpi(1600), dpi(1700))),
                    Some((dpi(2400), dpi(2400))),
                    None,
                ],
                lift_off: Some(LiftOff::Medium),
                scroll_guard: Some(ScrollGuard::after_ms(600).unwrap()),
                has_factory_buttons: false,
            }
        );
        let fast = decode_profile(&test_sector(), 3).unwrap();
        assert_eq!(fast.dpi, Some((dpi(2400), dpi(2400))));
        assert_eq!(fast.lift_off, Some(LiftOff::High));
    }

    #[test]
    fn slot_that_is_off_or_missing_has_no_dpi() {
        // Slot 4 of the test profile is off; there is no slot 5.
        for slot in [4, 5, u8::MAX] {
            let profile = decode_profile(&test_sector(), slot).unwrap();

            assert_eq!((profile.dpi, profile.lift_off), (None, None), "{slot}");
            assert_eq!(profile.wireless_rate, Some(PollingRate::Hz2000));
        }
    }

    #[test]
    fn unknown_bytes_of_a_profile_are_left_out_alone() {
        // Built here: each byte gets a value that has no known meaning.
        let known = decode_profile(&factory_sector(), 0).unwrap();
        let with = |at: usize, byte| {
            let mut sector = factory_sector();
            sector[at] = byte;
            decode_profile(&sector, 0).unwrap()
        };

        let wireless_rate = None;
        assert_eq!(
            with(0x00, 7),
            StoredProfile {
                wireless_rate,
                ..known
            }
        );
        let lift_off = None;
        assert_eq!(with(0x08, 0), StoredProfile { lift_off, ..known });
        let scroll_guard = None;
        for byte in [0x00, 0x09, 0x65, 0xfe] {
            assert_eq!(
                with(0x25, byte),
                StoredProfile {
                    scroll_guard,
                    ..known
                }
            );
        }
        assert!(matches!(
            decode_profile(&factory_sector()[..254], 0),
            Err(Error::Protocol { .. })
        ));
    }
}
