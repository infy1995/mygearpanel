//! Driver for Turtle Beach headsets.
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/turtle-beach.md`.

#![forbid(unsafe_code)]

mod protocol;

pub use protocol::{
    Frame, Message, OUTPUT_REPORT_LEN, decode_frame, decode_input_report, encode_read, encode_write,
};
