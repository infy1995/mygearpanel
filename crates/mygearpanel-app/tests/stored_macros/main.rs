//! The macros in a keyboard, from the command to the bytes: the device worker, its files and
//! the real driver of the ALU104 Onionite over a keyboard in memory.
//!
//! After every packet the keyboard looks whether a key names a macro that is missing: such a
//! key would play all of them.
//!
//! - `restore`: the backup of the keys while the macros are changed or are not known,
//! - `setup`: the keyboard, the other devices, the folder and a run of the app,
//! - `breaks`: changes that are broken off at every call and every packet of the writes, by an
//!   error and by the end of the app, and that go on from the file on disk,
//! - `changes`: whole changes, what the page is told, and what is refused.

#[cfg(test)]
mod breaks;
#[cfg(test)]
mod changes;
#[cfg(test)]
mod restore;
#[cfg(test)]
mod setup;
