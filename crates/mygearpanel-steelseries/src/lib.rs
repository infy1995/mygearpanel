//! Driver for SteelSeries Apex keyboards (OLED display and RGB lighting).
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/steelseries.md`.

#![forbid(unsafe_code)]

mod discovery;
mod driver;
mod layout;
mod models;
mod protocol;

pub use discovery::{find_keyboards, find_keyboards_except, find_keyboards_noting};
pub use driver::SteelSeriesKeyboard;
pub use layout::APEX_PRO_LAYOUT;
pub use models::{
    KeyIdRange, MODELS, Model, OLED_USAGE, OLED_USAGE_PAGE, VENDOR_APP_PROCESSES, VENDOR_ID,
    is_oled_collection, model_for,
};
pub use protocol::{
    DIRECT_LIGHTING_COMMAND, DIRECT_LIGHTING_REPORT_LEN, MAX_DIRECT_LIGHTING_KEYS, OLED_COMMAND,
    OLED_PIXELS_LEN, OLED_REPORT_ID, OLED_REPORT_LEN, ONBOARD_LIGHTING_COMMAND,
    ONBOARD_LIGHTING_REPORT_LEN, encode_direct_lighting, encode_oled_frame,
    encode_onboard_lighting,
};
