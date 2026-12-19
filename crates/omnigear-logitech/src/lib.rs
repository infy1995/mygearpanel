//! Driver for Logitech devices that speak HID++ 2.0.
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/logitech.md`.

#![forbid(unsafe_code)]

mod protocol;

pub use protocol::{
    ADJUSTABLE_DPI_EXT, FEATURE_ROOT, FEATURE_SET, ONBOARD_PROFILES, REPORT_RATE_EXT, Request,
    Response, UNIFIED_BATTERY, decode_get_feature, decode_response, encode_get_feature,
    encode_request, is_reply_to,
};
