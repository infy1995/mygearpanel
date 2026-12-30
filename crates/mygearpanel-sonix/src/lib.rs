//! Driver for the Dark Project ALU104 Onionite keyboard, which has a
//! Sonix controller.
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/sonix.md`.

#![forbid(unsafe_code)]

mod bluetooth;
#[cfg(test)]
mod captured;
mod discovery;
mod driver;
mod key_colors;
mod key_pairs;
mod layout;
mod lighting;
mod macros;
mod models;
mod protocol;
mod records;
mod restore;
mod stored_keys;

pub use bluetooth::BluetoothKeyboard;
pub use discovery::find_keyboards_noting;
pub use driver::SonixKeyboard;
pub use layout::ALU104_LAYOUT;
pub use lighting::{ONIONITE_EFFECTS, ONIONITE_LIGHT, decode_light, with_light};
pub use macros::ONIONITE_MACROS;
pub use models::{
    Link, MODELS, Model, RECEIVER_PRODUCT_ID, VENDOR_ID, is_status_collection, link_for, model_for,
    model_for_bluetooth, model_for_receiver,
};
pub use protocol::{
    Block, Info, Reply, Status, debounce_level, decode_firmware_version, decode_info, decode_reply,
    decode_status, encode_read, encode_write, sleep_minutes, with_debounce_level,
    with_sleep_minutes,
};
pub use stored_keys::ONIONITE_KEYS;
