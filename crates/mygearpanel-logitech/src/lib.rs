//! Driver for Logitech devices that speak HID++ 2.0.
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/logitech.md`.

#![forbid(unsafe_code)]

mod discovery;
mod driver;
mod models;
mod protocol;

pub use discovery::{find_mice, find_mice_except, find_mice_noting};
pub use driver::LogitechMouse;
pub use models::{
    HIDPP_LONG_USAGE, HIDPP_USAGE_PAGE, LIGHTSPEED_RECEIVER, MODELS, Model, UNTESTED_MOUSE,
    VENDOR_APP_PROCESSES, VENDOR_ID, is_hidpp_long_collection, model_for,
};
pub use protocol::{
    ADJUSTABLE_DPI_EXT, BUNNY_HOPPING, DEVICE_INFORMATION, DEVICE_NAME, FEATURE_ROOT, FEATURE_SET,
    MODE_STATUS, ModeStatus, Notification, ONBOARD_PROFILES, OnboardMode, PROFILE_FORMAT,
    PingReply, ProfileMemory, REPORT_RATE_EXT, ReceiverFirmware, Request, Response, SECTOR_LEN,
    SensorCapabilities, StoredProfile, UNIFIED_BATTERY, WIRELESS_DEVICE_STATUS,
    decode_active_profile, decode_battery, decode_dpi, decode_dpi_event, decode_dpi_ranges,
    decode_dpi_slot, decode_firmware, decode_get_feature, decode_lift_off, decode_mode_config,
    decode_mode_status, decode_name, decode_name_length, decode_notification, decode_onboard_mode,
    decode_pairing_information, decode_ping, decode_profile, decode_profile_memory, decode_rate,
    decode_rate_list, decode_receiver_firmware, decode_response, decode_sensor_capabilities,
    decode_sensor_count, dpi_list_page_data, encode_get_dpi, encode_get_dpi_list,
    encode_get_feature, encode_get_firmware, encode_get_rate, encode_get_sensor_capabilities,
    encode_pairing_information, encode_ping, encode_read_sector, encode_receiver_firmware,
    encode_request, encode_scroll_guard, encode_set_dpi, encode_set_lift_off,
    encode_set_mode_status, encode_set_onboard_mode, encode_set_rate, firmware_text,
    is_register_reply_to, is_reply_to, is_sector_whole, name_part, raw_lift_off,
};
