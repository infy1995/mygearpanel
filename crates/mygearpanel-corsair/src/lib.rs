//! Driver for the Corsair K100 RGB keyboard: polling rate, brightness and
//! control by the computer (lights, keys, wheel, shortcut lock).
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/corsair.md`.

#![forbid(unsafe_code)]

mod discovery;
mod driver;
mod events;
mod keys;
mod layout;
mod lighting;
mod models;
mod protocol;

pub use discovery::find_keyboards_noting;
pub use driver::CorsairKeyboard;
pub use events::{BUTTONS, EVENT_LEN, KeyboardEvent, decode_event};
pub use keys::{encode_close_keys, encode_open_keys, encode_taken_keys};
pub use layout::K100_LAYOUT;
pub use lighting::{encode_close_lighting, encode_frame, encode_open_lighting};
pub use models::{
    MODELS, Model, VENDOR_APP_PROCESSES, VENDOR_ID, is_control_collection, is_events_collection,
    model_for,
};
pub use protocol::{
    Controller, FirmwareVersion, Property, REPORT_LEN, decode_accepted, decode_brightness,
    decode_controller, decode_firmware_version, decode_polling_rate, decode_property,
    encode_keep_alive, encode_read_property, encode_set_brightness, encode_set_controller,
    encode_set_locked_shortcuts, encode_set_polling_rate, encode_set_shortcut_lock, is_reply_to,
    shortcut_bits,
};
