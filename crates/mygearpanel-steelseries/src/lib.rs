//! Driver for SteelSeries Apex keyboards (OLED display and RGB lighting) and
//! Arctis Nova 7 wireless headsets (connection state and battery status).
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/steelseries.md`.

#![forbid(unsafe_code)]

mod discovery;
mod driver;
mod models;
mod protocol;

pub use discovery::{
    find_headsets, find_headsets_except, find_headsets_noting, find_keyboards,
    find_keyboards_except, find_keyboards_noting,
};
pub use driver::{SteelSeriesHeadset, SteelSeriesKeyboard};
pub use models::{
    HEADSET_COMMAND_USAGE, HEADSET_COMMAND_USAGE_PAGE, HEADSET_NOTIFY_USAGE,
    HEADSET_NOTIFY_USAGE_PAGE, KeyIdRange, MODELS, Model, OLED_USAGE, OLED_USAGE_PAGE,
    VENDOR_APP_PROCESSES, VENDOR_ID, is_headset_command_collection, is_headset_notify_collection,
    is_oled_collection, model_for,
};
pub use protocol::{
    DIRECT_LIGHTING_COMMAND, DIRECT_LIGHTING_REPORT_LEN, HEADSET_EVENT_BATTERY,
    HEADSET_EVENT_CHARGING, HEADSET_EVENT_LINK, HEADSET_REPORT_ID, HEADSET_REPORT_LEN,
    HEADSET_STATUS_COMMAND, HeadsetNotification, HeadsetStatus, MAX_DIRECT_LIGHTING_KEYS,
    OLED_COMMAND, OLED_PIXELS_LEN, OLED_REPORT_ID, OLED_REPORT_LEN, ONBOARD_LIGHTING_COMMAND,
    ONBOARD_LIGHTING_REPORT_LEN, decode_headset_notification, decode_headset_status,
    encode_direct_lighting, encode_headset_status_request, encode_oled_frame,
    encode_onboard_lighting, is_headset_status_reply,
};
