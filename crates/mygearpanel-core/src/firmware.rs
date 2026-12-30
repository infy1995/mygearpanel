//! [`FirmwareVersion`]: the version of the firmware that a device tells.

/// Which part of a device a firmware runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FirmwarePart {
    /// The device itself.
    Device,
    /// The radio receiver that the device is connected through.
    Receiver,
}

/// The version of one firmware, for showing only: every vendor counts in its own way,
/// so two versions are never compared.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FirmwareVersion {
    /// The part that it runs in.
    pub part: FirmwarePart,
    /// The version as the vendor writes it, e.g. "32.5.29".
    pub version: String,
}
