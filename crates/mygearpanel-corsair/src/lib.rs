//! Driver for the Corsair K100 RGB keyboard (polling rate and brightness).
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/corsair.md`.

#![forbid(unsafe_code)]

mod discovery;
mod driver;
mod events;
mod lighting;
mod models;
mod protocol;

pub use discovery::find_keyboards_noting;
pub use driver::CorsairKeyboard;
pub use events::{Button, EVENT_LEN, KeyboardEvent, decode_event};
pub use lighting::{LIGHT_COUNT, encode_open_lighting, encode_single_color};
pub use models::{
    MODELS, Model, VENDOR_APP_PROCESSES, VENDOR_ID, is_control_collection, is_events_collection,
    model_for,
};
pub use protocol::{
    Controller, FirmwareVersion, Property, REPORT_LEN, decode_brightness, decode_controller,
    decode_firmware_version, decode_polling_rate, decode_property, decode_written,
    encode_read_property, encode_set_brightness, encode_set_controller, encode_set_polling_rate,
    is_reply_to,
};
