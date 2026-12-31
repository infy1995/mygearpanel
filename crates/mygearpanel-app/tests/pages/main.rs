//! The pages of the app as the user sees them, without a window: laid out,
//! painted and driven through the public API.
//!
//! - `sizes`: the windows every page is checked in,
//! - `states`: the named states every page is checked in,
//! - `flows`: whole user flows by mouse and keyboard and the work they ask for,
//! - `layout`: nothing overlaps, is cut or leaves the window.

#[cfg(test)]
mod flows;
#[cfg(test)]
mod layout;
#[cfg(test)]
mod sizes;
#[cfg(test)]
mod states;
