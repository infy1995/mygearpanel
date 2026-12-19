//! Driver for Logitech devices that speak HID++ 2.0.
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/logitech.md`.

#![forbid(unsafe_code)]

mod protocol;

pub use protocol::{
    ADJUSTABLE_DPI_EXT, FEATURE_ROOT, FEATURE_SET, ONBOARD_PROFILES, OnboardMode, REPORT_RATE_EXT,
    Request, Response, UNIFIED_BATTERY, decode_battery, decode_dpi, decode_dpi_ranges,
    decode_get_feature, decode_lift_off, decode_onboard_mode, decode_rate, decode_rate_list,
    decode_response, decode_sensor_count, dpi_list_page_data, encode_get_dpi, encode_get_dpi_list,
    encode_get_feature, encode_request, encode_set_dpi, encode_set_lift_off,
    encode_set_onboard_mode, encode_set_rate, is_reply_to,
};
