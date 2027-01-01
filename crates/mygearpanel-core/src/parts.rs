//! What a device has on it that none of its settings tells.

/// The buttons of a mouse that its drawing shows, as its driver declares them.
///
/// The main buttons and the wheel are not among them: every mouse has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeviceParts {
    /// How many buttons are on its left side.
    pub left_buttons: u8,
    /// How many buttons are on its right side.
    pub right_buttons: u8,
    /// Whether a button for the sensitivity lies behind the wheel.
    pub dpi_button: bool,
}
