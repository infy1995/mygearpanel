//! The charged rule: which devices can be unplugged now.
//!
//! The app asks [`ChargedWatch::check`] after every change of the device list and
//! notifies the user about the devices it returns. The user chooses the level for
//! each device ([`ChargeNotice`]); the app only tells, it cannot stop the charging.

use std::collections::BTreeMap;

use mygearpanel_core::{Battery, Connection};

use crate::devices::DeviceView;
use crate::settings_store::DeviceKey;

/// From which level on a battery on the cable that does not charge is full. A
/// lower one failed to charge.
pub(crate) const FULL: u8 = 95;

/// How far the level must fall in use before the next charge is told.
const REARM_POINTS: u8 = 5;

/// How far below the level a device on the cable must be to count as used since
/// then, although nobody saw it.
const NEW_CHARGE_POINTS: u8 = 20;

/// When the user is told that a device is charged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChargeNotice {
    /// Never.
    Off,
    /// At 80 %, which is kinder to the battery than a full charge.
    At80,
    /// When it is full.
    #[default]
    Full,
}

impl ChargeNotice {
    /// Every choice, as the user sees them.
    pub const ALL: [Self; 3] = [Self::Off, Self::At80, Self::Full];

    /// Returns the level in percent, or `None` if nothing is told.
    #[must_use]
    pub const fn percent(self) -> Option<u8> {
        match self {
            Self::Off => None,
            Self::At80 => Some(80),
            Self::Full => Some(100),
        }
    }
}

/// How far the charge of a device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Charge {
    /// It was seen charging below the level, last at so many percent; 0 if the device
    /// was away since then.
    Rising(u8),
    /// The user knows that it reached it.
    Told,
}

/// Remembers which devices charge and which were already reported.
///
/// A device is reported once for a charge that was seen below the level, and
/// again only after its battery fell in use, or is much lower on the cable. A level
/// that swings there reports nothing.
///
/// # Examples
///
/// ```
/// use mygearpanel_app::charged::{ChargeNotice, ChargedWatch};
/// use mygearpanel_app::sample::sample_devices;
/// use mygearpanel_core::Battery;
///
/// let mut devices = sample_devices();
/// let mut watch = ChargedWatch::default();
/// devices[0].battery = Battery::new(90, true).ok();
/// assert!(watch.check(&devices, |_| ChargeNotice::Full).is_empty());
/// devices[0].battery = Battery::new(100, true).ok();
/// assert_eq!(watch.check(&devices, |_| ChargeNotice::Full), [devices[0].key]);
/// assert!(watch.check(&devices, |_| ChargeNotice::Full).is_empty());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChargedWatch {
    charges: BTreeMap<DeviceKey, Charge>,
}

impl ChargedWatch {
    /// Returns the devices that just reached the level that `notice` tells for each,
    /// in the order of `views`.
    pub fn check(
        &mut self,
        views: &[DeviceView],
        notice: impl Fn(DeviceKey) -> ChargeNotice,
    ) -> Vec<DeviceKey> {
        // It can be charged and unplugged while it is away.
        let is_here = |key| {
            let mut views = views.iter();
            views.any(|view| view.key == key && view.connection.is_some())
        };
        for (&key, charge) in &mut self.charges {
            if matches!(charge, Charge::Rising(_)) && !is_here(key) {
                *charge = Charge::Rising(0);
            }
        }
        let mut just_charged = Vec::new();
        for view in views {
            // The level of one that is not connected is an old one.
            let (Some(battery), Some(connection)) = (view.battery, view.connection) else {
                continue;
            };
            let before = self.charges.get(&view.key).copied();
            let level = notice(view.key).percent();
            let after = level.and_then(|level| follow(before, battery, connection, level));
            if matches!(before, Some(Charge::Rising(_))) && after == Some(Charge::Told) {
                just_charged.push(view.key);
            }
            match after {
                Some(charge) => self.charges.insert(view.key, charge),
                None => self.charges.remove(&view.key),
            };
        }
        just_charged
    }

    /// Forgets the charge of `device`, because the user chose another level.
    pub fn forget(&mut self, device: DeviceKey) {
        self.charges.remove(&device);
    }
}

/// Returns how far a charge is after a report, when it was `before` until then.
fn follow(
    before: Option<Charge>,
    battery: Battery,
    connection: Connection,
    level: u8,
) -> Option<Charge> {
    let Battery { percent, charging } = battery;
    let is_plugged = charging || connection == Connection::Wired;
    if before == Some(Charge::Told) {
        let points = if is_plugged {
            NEW_CHARGE_POINTS
        } else {
            REARM_POINTS
        };
        if percent.saturating_add(points) > level {
            return before;
        }
        return charging.then_some(Charge::Rising(percent));
    }
    // Some stop to charge before they say 100.
    let is_full = percent == 100 || !charging && is_plugged && percent >= FULL;
    // Some tell at 100 only that they do not charge any more. After a jump to 100
    // the cable may be long gone.
    let was_almost_full = matches!(before, Some(Charge::Rising(last)) if last >= FULL);
    let is_reached = if is_plugged {
        is_full || percent >= level
    } else {
        is_full && was_almost_full
    };
    if is_reached {
        return Some(Charge::Told);
    }
    if charging {
        return Some(Charge::Rising(percent));
    }
    before.filter(|_| is_plugged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::sample_devices;

    /// Where the power comes from: the battery, the charging cable, or the cable of
    /// a device that says that it does not charge.
    #[derive(Clone, Copy)]
    enum Power {
        Battery,
        Charging,
        Cable,
    }
    use Power::{Battery as InUse, Cable, Charging};

    fn device(percent: u8, power: Power) -> Vec<DeviceView> {
        let mut views = sample_devices();
        views.truncate(1);
        views[0].battery = Battery::new(percent, matches!(power, Charging)).ok();
        views[0].connection = Some(match power {
            Cable => Connection::Wired,
            InUse | Charging => Connection::Wireless,
        });
        views
    }

    /// Returns at which of `steps` the user is told.
    fn told_at(notice: ChargeNotice, steps: &[(u8, Power)]) -> Vec<usize> {
        let mut watch = ChargedWatch::default();
        let steps = steps.iter().enumerate();
        steps
            .filter(|&(_, &(percent, power))| {
                !watch.check(&device(percent, power), |_| notice).is_empty()
            })
            .map(|(index, _)| index)
            .collect()
    }

    #[test]
    fn tells_once_when_a_charge_that_was_seen_is_full() {
        use ChargeNotice::Full;

        for (steps, told) in [
            (
                &[(90, Charging), (100, Charging), (100, Charging)][..],
                &[1][..],
            ),
            // Full when the app started, or used without a charge.
            (&[(100, Charging), (100, Cable), (100, InUse)], &[]),
            (&[(60, Charging), (60, InUse), (50, InUse)], &[]),
            // A level that swings on the cable.
            (
                &[(99, Charging), (100, Charging), (99, Cable), (100, Cable)],
                &[1],
            ),
            (
                &[
                    (99, Charging),
                    (100, Charging),
                    (95, Charging),
                    (100, Charging),
                ],
                &[1],
            ),
            // It stops to charge a bit earlier, or fails to charge.
            (&[(90, Charging), (96, Cable)], &[1]),
            (&[(80, Charging), (90, Cable), (91, Cable)], &[]),
            // It says only that it does not charge any more.
            (&[(99, Charging), (100, InUse)], &[1]),
            // Charged again after it was used where nobody saw it.
            (
                &[
                    (99, Charging),
                    (100, Charging),
                    (81, Charging),
                    (100, Charging),
                ],
                &[1],
            ),
            (
                &[
                    (99, Charging),
                    (100, Charging),
                    (80, Charging),
                    (100, Charging),
                ],
                &[1, 3],
            ),
            // Unplugged for a moment, and used in between.
            (
                &[
                    (99, Charging),
                    (100, Charging),
                    (98, InUse),
                    (98, Charging),
                    (100, Charging),
                ],
                &[1],
            ),
            (
                &[
                    (99, Charging),
                    (100, Charging),
                    (95, InUse),
                    (95, Charging),
                    (100, Charging),
                ],
                &[1, 4],
            ),
        ] {
            assert_eq!(told_at(Full, steps), told);
        }
    }

    #[test]
    fn tells_at_80_percent_when_it_is_passed() {
        use ChargeNotice::At80;

        for (steps, told) in [
            (
                &[(79, Charging), (82, Charging), (100, Charging)][..],
                &[1][..],
            ),
            (&[(85, Charging), (100, Charging)], &[]),
            (&[(79, Charging), (81, InUse)], &[]),
            (
                &[
                    (79, Charging),
                    (80, Charging),
                    (76, InUse),
                    (79, Charging),
                    (80, Charging),
                ],
                &[1],
            ),
            (
                &[
                    (79, Charging),
                    (80, Charging),
                    (75, InUse),
                    (79, Charging),
                    (80, Charging),
                ],
                &[1, 4],
            ),
        ] {
            assert_eq!(told_at(At80, steps), told);
        }
        assert_eq!(
            told_at(ChargeNotice::Off, &[(90, Charging), (100, Charging)]),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn device_that_is_not_connected_keeps_its_state() {
        let mut watch = ChargedWatch::default();
        let mut away = device(100, Charging);
        away[0].connection = None;

        assert_eq!(
            watch.check(&device(90, Charging), |_| ChargeNotice::Full),
            []
        );
        assert_eq!(watch.check(&away, |_| ChargeNotice::Full), vec![]);
        assert_eq!(watch.check(&[], |_| ChargeNotice::Full), vec![]);
        let full = device(100, Charging);
        assert_eq!(watch.check(&full, |_| ChargeNotice::Full), [full[0].key]);
    }

    #[test]
    fn device_that_was_unplugged_unseen_is_not_reported() {
        let away = || {
            let mut views = device(97, Charging);
            views[0].connection = None;
            views
        };
        for (level, between) in [
            // The locked computer does not ask some devices.
            (60, None),
            (60, Some(away())),
            (97, Some(away())),
            (97, Some(vec![])),
        ] {
            for notice in [ChargeNotice::At80, ChargeNotice::Full] {
                let mut watch = ChargedWatch::default();
                watch.check(&device(level.min(79), Charging), |_| notice);
                if notice == ChargeNotice::Full {
                    watch.check(&device(level, Charging), |_| notice);
                }
                if let Some(views) = &between {
                    watch.check(views, |_| notice);
                }

                assert_eq!(watch.check(&device(100, InUse), |_| notice), vec![]);
            }
        }
    }

    #[test]
    fn devices_are_told_apart() {
        let both = |first, second| {
            let mut views = device(first, Charging);
            views.extend(device(second, Charging));
            views[1].key = DeviceKey::new(1, 2);
            views
        };
        let other = DeviceKey::new(1, 2);
        let notice = |key| {
            if key == other {
                ChargeNotice::At80
            } else {
                ChargeNotice::Full
            }
        };
        let mut watch = ChargedWatch::default();

        assert_eq!(watch.check(&both(79, 79), notice), vec![]);
        assert_eq!(watch.check(&both(81, 81), notice), [other]);
        let views = both(100, 100);
        assert_eq!(watch.check(&views, notice), [views[0].key]);
    }
}
