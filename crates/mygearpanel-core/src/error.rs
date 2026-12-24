//! The error type shared by all MyGearPanel crates.

use crate::SettingKind;

/// Everything that can go wrong while talking to a device.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Sending or receiving bytes failed (device unplugged, timeout, OS error...).
    #[error("transport error: {message}")]
    Transport {
        /// Human readable details.
        message: String,
    },

    /// The device did not answer in time.
    #[error("timed out")]
    Timeout,

    /// The device is gone (unplugged, asleep or out of range).
    #[error("device not connected")]
    Disconnected,

    /// The device answered, but not in the way the protocol says it should.
    #[error("protocol error: {message}")]
    Protocol {
        /// Human readable details.
        message: String,
    },

    /// The device does not support this kind of setting.
    #[error("setting not supported by this device: {0}")]
    UnsupportedSetting(SettingKind),

    /// A value was rejected before it was ever sent to a device.
    #[error("invalid value for {setting}: {reason}")]
    InvalidValue {
        /// Which setting the value was meant for.
        setting: SettingKind,
        /// Why the value was rejected.
        reason: String,
    },
}

/// Shorthand for `std::result::Result<T, mygearpanel_core::Error>`.
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_value_message_names_setting_and_reason() {
        let err = Error::InvalidValue {
            setting: SettingKind::Dpi,
            reason: "too low".to_owned(),
        };

        assert_eq!(err.to_string(), "invalid value for DPI: too low");
    }

    #[test]
    fn timeout_message_says_timed_out() {
        assert_eq!(Error::Timeout.to_string(), "timed out");
    }

    #[test]
    fn disconnected_message_says_not_connected() {
        assert_eq!(Error::Disconnected.to_string(), "device not connected");
    }

    #[test]
    fn unsupported_setting_message_names_setting() {
        let err = Error::UnsupportedSetting(SettingKind::PollingRate);

        assert_eq!(
            err.to_string(),
            "setting not supported by this device: polling rate"
        );
    }
}
