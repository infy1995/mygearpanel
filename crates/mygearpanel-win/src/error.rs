//! The error type of this crate.

use thiserror::Error;

/// Errors of the Windows backend.
///
/// The backend has its own error type because its failures (no window, no
/// Direct2D) have nothing to do with devices, which `mygearpanel_core::Error`
/// describes.
#[derive(Debug, Error)]
pub enum Error {
    /// A Windows API call failed.
    #[error("windows api call failed: {0}")]
    Windows(#[from] windows::core::Error),
    /// The folder for a screenshot could not be created.
    #[error("cannot create the screenshot folder: {0}")]
    Io(#[from] std::io::Error),
    /// A screenshot was asked for with a size that is not positive and
    /// finite.
    #[error("invalid screenshot size: {width}x{height} DIPs")]
    InvalidSize {
        /// Requested width in DIPs.
        width: f32,
        /// Requested height in DIPs.
        height: f32,
    },
}
