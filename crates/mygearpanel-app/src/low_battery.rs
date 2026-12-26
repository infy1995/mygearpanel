//! The low-battery rule: which devices just ran low.
//!
//! The app asks [`LowBatteryWatch::check`] after every change of the device
//! list and notifies the user about the devices it returns. "Low" is
//! [`is_low`]: at most the level the user chose for the device
//! ([`Preferences::low_battery`]) and not charging.

use std::collections::BTreeSet;

use mygearpanel_ui::widget::is_low;

use crate::devices::DeviceView;
#[cfg(doc)]
use crate::preferences::Preferences;
use crate::settings_store::DeviceKey;

/// Remembers which devices were already reported as low.
///
/// A device is reported once when it becomes low and again only after it was
/// seen with a battery that is not low (it charged or rose above the
/// threshold). A device that disappears, or whose battery cannot be read,
/// keeps its state, so reconnecting at the same low level does not report
/// it again.
///
/// # Examples
///
/// ```
/// use mygearpanel_app::sample::sample_devices;
/// use mygearpanel_app::low_battery::LowBatteryWatch;
/// use mygearpanel_core::Battery;
///
/// let mut devices = sample_devices();
/// let mut watch = LowBatteryWatch::default();
/// assert!(watch.check(&devices, |_| 20).is_empty());
/// devices[0].battery = Battery::new(15, false).ok();
/// assert_eq!(watch.check(&devices, |_| 20), vec![devices[0].key]);
/// assert!(watch.check(&devices, |_| 20).is_empty());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LowBatteryWatch {
    /// Devices reported as low that have not been seen not low since.
    warned: BTreeSet<DeviceKey>,
}

impl LowBatteryWatch {
    /// Returns the devices that just became low, in the order of `views`.
    ///
    /// Each device is reported once and re-armed when it charges or rises
    /// above the threshold, which `low_at` tells for each device.
    pub fn check(
        &mut self,
        views: &[DeviceView],
        low_at: impl Fn(DeviceKey) -> u8,
    ) -> Vec<DeviceKey> {
        let mut just_low = Vec::new();
        for view in views {
            let Some(battery) = view.battery else {
                continue;
            };
            if is_low(battery.percent, battery.charging, low_at(view.key)) {
                if self.warned.insert(view.key) {
                    just_low.push(view.key);
                }
            } else {
                self.warned.remove(&view.key);
            }
        }
        just_low
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::Battery;

    use super::*;
    use crate::sample::sample_devices;

    /// One sample device with this battery.
    fn device(percent: u8, charging: bool) -> Vec<DeviceView> {
        let mut views = sample_devices();
        views[0].battery = Battery::new(percent, charging).ok();
        views
    }

    fn key() -> DeviceKey {
        sample_devices()[0].key
    }

    #[test]
    fn warns_once_when_level_drops_to_threshold() {
        let mut watch = LowBatteryWatch::default();
        assert_eq!(watch.check(&device(25, false), |_| 20), vec![]);
        assert_eq!(watch.check(&device(20, false), |_| 20), vec![key()]);
        assert_eq!(watch.check(&device(19, false), |_| 20), vec![]);
    }

    #[test]
    fn rearms_after_charging() {
        let mut watch = LowBatteryWatch::default();
        assert_eq!(watch.check(&device(20, false), |_| 20), vec![key()]);
        assert_eq!(watch.check(&device(20, true), |_| 20), vec![]);
        assert_eq!(watch.check(&device(18, false), |_| 20), vec![key()]);
    }

    #[test]
    fn rearms_above_threshold() {
        let mut watch = LowBatteryWatch::default();
        assert_eq!(watch.check(&device(20, false), |_| 20), vec![key()]);
        assert_eq!(watch.check(&device(21, false), |_| 20), vec![]);
        assert_eq!(watch.check(&device(20, false), |_| 20), vec![key()]);
    }

    #[test]
    fn reconnect_while_low_does_not_warn_again() {
        let mut watch = LowBatteryWatch::default();
        assert_eq!(watch.check(&device(20, false), |_| 20), vec![key()]);
        assert_eq!(watch.check(&[], |_| 20), vec![]);
        assert_eq!(watch.check(&device(20, false), |_| 20), vec![]);
    }

    #[test]
    fn battery_lost_while_low_does_not_warn_again() {
        let mut watch = LowBatteryWatch::default();
        assert_eq!(watch.check(&device(20, false), |_| 20), vec![key()]);
        let mut views = device(20, false);
        views[0].battery = None;
        assert_eq!(watch.check(&views, |_| 20), vec![]);
        assert_eq!(watch.check(&device(20, false), |_| 20), vec![]);
    }

    #[test]
    fn device_without_battery_never_warns() {
        let mut watch = LowBatteryWatch::default();
        let mut views = sample_devices();
        views[0].battery = None;
        assert_eq!(watch.check(&views, |_| 20), vec![]);
        assert_eq!(watch.check(&views, |_| 20), vec![]);
    }
}
