//! The battery state of a wireless device.

use crate::{Error, Result};

/// Battery charge and whether the device is charging.
///
/// # Examples
///
/// ```
/// use mygearpanel_core::Battery;
///
/// let battery = Battery::new(80, true)?;
/// assert_eq!(battery.percent, 80);
/// assert!(Battery::new(101, false).is_err());
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// Charge level, 0..=100.
    pub percent: u8,
    /// Whether the device is plugged in and charging.
    pub charging: bool,
}

impl Battery {
    /// Creates a battery state.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`] if `percent` is above 100: only a device
    /// that answers wrongly can report that.
    pub fn new(percent: u8, charging: bool) -> Result<Self> {
        if percent > 100 {
            return Err(Error::Protocol {
                message: format!("battery level {percent}% is above 100%"),
            });
        }
        Ok(Self { percent, charging })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_new_above_100_is_protocol_error() {
        let result = Battery::new(101, false);

        assert!(matches!(result, Err(Error::Protocol { .. })));
    }

    #[test]
    fn battery_new_at_bounds_is_accepted() {
        let empty = Battery::new(0, false).unwrap();
        let full = Battery::new(100, true).unwrap();

        assert_eq!(empty.percent, 0);
        assert!(full.charging);
    }
}
