//! The protocol of the Corsair K100 RGB keyboard, read requests only.
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/corsair.md`. Requests that change the keyboard follow
//! once our own recording confirms them.

#![forbid(unsafe_code)]

mod protocol;

pub use protocol::{
    FirmwareVersion, Property, REPORT_LEN, decode_firmware_version, decode_polling_rate,
    decode_property, encode_read_property,
};
