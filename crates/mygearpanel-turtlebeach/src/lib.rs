//! Driver for Turtle Beach headsets.
//!
//! The protocol facts it relies on are written down, with sources, in
//! `docs/protocols/turtle-beach.md`.

#![forbid(unsafe_code)]

mod backup;
mod discovery;
mod driver;
mod models;
mod protocol;
mod records;

pub use discovery::find_headsets_noting;
pub use driver::TurtleBeachHeadset;
pub use models::{
    CONTROL_USAGE, CONTROL_USAGE_PAGE, MODELS, Model, VENDOR_APP_PROCESSES, VENDOR_ID,
    is_control_collection, model_for,
};
