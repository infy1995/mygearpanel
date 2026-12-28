//! Keys for a page that takes all of them for a while, as they go down and come up.
//!
//! Meanwhile no key does anything else in the window: see [`Element::on_raw_key`].

use std::fmt;
use std::time::{Duration, Instant};

#[cfg(doc)]
use crate::element::Element;
use crate::held_key::ScanCode;

/// What happened to the key of a [`RawKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawKeyChange {
    /// It went down. A key that is held is told once.
    Down,
    /// It came up. That is told too of a key that was down before the page asked.
    Up,
    /// It was told as down, but nobody pressed it: Windows adds a left Ctrl to `AltGr`.
    NeverDown,
    /// It was told as up, but nobody let it go: Windows does that to Shift for a key of the
    /// number pad while Num Lock is on.
    NeverUp,
}

/// A key that went down or came up while the page takes all keys.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RawKey {
    /// Its place on the keyboard.
    pub key: ScanCode,
    /// What happened to it.
    pub change: RawKeyChange,
    /// When that was. Only the time between two of them says something.
    pub at: Instant,
}

/// Without the key and the time: it is what the user types.
impl fmt::Debug for RawKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RawKey")
    }
}

/// Where the keys go that a page takes.
pub(crate) struct RawKeys<Msg> {
    /// How long the page takes them at most.
    pub longest: Duration,
    /// The message for each of them.
    pub on_key: fn(RawKey) -> Msg,
    /// The message when that time is over.
    pub on_over: Msg,
}
