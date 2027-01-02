//! The history of the batteries ([`BatteryHistory`]): when the worker writes
//! something down, and what the page is told.
//!
//! Nothing here wakes the worker or asks a device for anything (CONTRIBUTING.md,
//! "Stay light"): at the end of a turn that something else began, the worker
//! compares each battery with what it wrote down last.
//!
//! The time in use tells how fast a battery drains. It stands still while a
//! device is not connected or the computer sleeps. Of a device that must be
//! asked nobody knows what happens in such a time, so its measurement ends
//! there and a new one starts later.
//!
//! A device that is asked for its battery only often falls asleep without telling.
//! Of its time only what an answer or a report confirms is in use; the rest is
//! left out, or the time is not known if that was long.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::time::{Duration, Instant};

use mygearpanel_core::{Connection, Setting, SettingKind};
use mygearpanel_ui::shell::SessionState;

use super::{Environment, Msg, Slot, Worker, scope};
use crate::battery_history::{BatteryHistory, Load, PowerState, Reading};
use crate::settings_store::DeviceKey;

/// How long a sleep may be without changing what is known of a charge.
const SHORT_SLEEP: Duration = Duration::from_mins(1);

/// How much time in use that nothing confirmed may be left out. It is more than
/// passes until a device that is asked counts as asleep; when it was not asked for
/// longer, too much would be missing.
const LONGEST_LEFT_OUT: Duration = Duration::from_mins(2);

/// How old the time on the page may get before a turn that runs anyway tells it
/// anew.
const REPORT_AGAIN_AFTER: Duration = Duration::from_mins(1);

/// What the page about a battery shows of its past.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryPast {
    /// The device.
    pub device: DeviceKey,
    /// The time by the local clock, in seconds since 1970, when this was
    /// reported.
    pub now: u64,
    /// The readings of the last months, the oldest first, with their times by
    /// the local clock. While the battery is measured, the last one is from
    /// `now`.
    pub readings: Vec<Reading>,
}

/// The histories of all batteries, and the measurements that go on.
#[derive(Default)]
pub(super) struct Batteries {
    history: BatteryHistory,
    meters: BTreeMap<DeviceKey, Meter>,
    /// The devices that told their level since the meters were read.
    fresh: BTreeSet<DeviceKey>,
    /// The device whose battery the page shows.
    in_view: Option<DeviceKey>,
    /// Whether the page does not know the newest yet.
    is_report_due: bool,
    /// When it was told last.
    reported_at: Option<Instant>,
}

impl Batteries {
    /// Notes that `device` told its level just now.
    pub(super) fn note_level(&mut self, device: DeviceKey) {
        self.fresh.insert(device);
    }
}

/// A measurement that goes on.
struct Meter {
    /// What was written down last.
    percent: u8,
    power: PowerState,
    load: Load,
    /// The time in use since then; `None` if a part of it is not known.
    used: Option<Duration>,
    /// Whether the device may fall asleep without telling, so that its time counts
    /// only once it is confirmed.
    needs_proof: bool,
    /// The time in use after `used` that is not confirmed yet.
    unproven: Duration,
    /// Whether the device is in use, since `read_at`.
    is_in_use: bool,
    /// When the time was added up last.
    read_at: Clocks,
}

/// A moment by both clocks.
#[derive(Debug, Clone, Copy)]
struct Clocks {
    /// This one goes on while the computer sleeps.
    always: Instant,
    /// This one stands still then; `None` if there is no such clock.
    awake: Option<Duration>,
}

impl Meter {
    /// Adds up the time in use until `now`.
    fn read(&mut self, now: Clocks) {
        let passed = now.always.saturating_duration_since(self.read_at.always);
        let awake = now.awake.zip(self.read_at.awake);
        let awake = awake.map_or(passed, |(now, before)| {
            now.saturating_sub(before).min(passed)
        });
        let used = if self.is_in_use {
            awake
        } else {
            Duration::ZERO
        };
        if self.needs_proof {
            self.unproven += used;
        } else {
            self.used = self.used.map(|used_before| used_before + used);
        }
        // A cable goes on charging when nobody uses the device, and nobody knows
        // for how long.
        if self.power == PowerState::Charging && passed.saturating_sub(used) > SHORT_SLEEP {
            self.used = None;
        }
        self.read_at = now;
    }

    /// Takes the time that is not confirmed yet as use if the device `was_awake`.
    /// Otherwise it fell asleep at some moment of it.
    fn settle(&mut self, was_awake: bool) {
        let unproven = mem::take(&mut self.unproven);
        if was_awake {
            self.used = self.used.map(|used| used + unproven);
        } else if unproven > LONGEST_LEFT_OUT {
            self.used = None;
        }
    }

    /// Returns what is written down at `time`.
    fn reading(&self, time: u64) -> Reading {
        Reading {
            time,
            percent: self.percent,
            power: self.power,
            used: self.used.map(|used| used.as_secs()),
            load: self.load,
        }
    }
}

impl Slot {
    /// Tells whether what drains the battery now can be told: a device that must
    /// be asked is asked only while it is connected and `session` is active. One
    /// that is asked for its battery only tells when it is connected again.
    fn can_be_measured(&self, session: SessionState) -> bool {
        let is_told = self.ask.is_none() || session.is_active();
        self.closed_for.is_none() && is_told && (!self.must_be_asked() || self.connected)
    }

    fn is_in_use(&self, session: SessionState) -> bool {
        self.connected && self.device.is_some() && session != SessionState::Asleep
    }
}

/// Returns how bright `setting` makes the light, from 0 (off) to 100.
fn light_of(setting: Setting) -> Option<u8> {
    match setting {
        Setting::StoredLight(light) if light.is_on => Some(light.brightness.get()),
        Setting::StoredLight(_) => Some(0),
        Setting::Brightness(brightness) => Some(brightness.get()),
        _ => None,
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Keeps the readings of the batteries in `history`, which has those of the
    /// last runs.
    pub fn set_battery_history(&mut self, history: BatteryHistory) {
        self.batteries.history = history;
    }

    /// Reports the past of the battery of `device` from now on.
    pub(super) fn set_battery_in_view(&mut self, device: Option<DeviceKey>) {
        self.batteries.in_view = device;
        self.batteries.is_report_due = true;
    }

    /// Writes down what changed about the batteries since the last turn.
    pub(super) fn follow_batteries(&mut self) {
        let now = self.clocks(self.now);
        for index in 0..self.slots.len() {
            self.follow_battery(index, now);
        }
        let mut forgotten: Vec<DeviceKey> = self.batteries.meters.keys().copied().collect();
        forgotten.retain(|key| self.slots.iter().all(|slot| slot.key != *key));
        for key in forgotten {
            self.end_battery(key, now);
        }
    }

    /// Returns `now` by both clocks.
    fn clocks(&self, now: Instant) -> Clocks {
        Clocks {
            always: now,
            awake: self.environment.awake_time(),
        }
    }

    /// Settles the time in use of the device in slot `index` until now, if it needs
    /// a proof: whether it `was_awake` all the time since it was heard last.
    pub(super) fn settle_use(&mut self, index: usize, was_awake: bool) {
        let now = self.clocks(self.now);
        let key = self.slots[index].key;
        if let Some(meter) = self.batteries.meters.get_mut(&key)
            && meter.needs_proof
        {
            meter.read(now);
            meter.settle(was_awake);
        }
    }

    fn follow_battery(&mut self, index: usize, now: Clocks) {
        let load = self.load(index);
        let slot = &mut self.slots[index];
        let key = slot.key;
        let is_new = self.batteries.fresh.remove(&key);
        if !slot.can_be_measured(self.session_state) {
            self.end_battery(key, now);
            return;
        }
        let is_in_use = slot.is_in_use(self.session_state);
        let known = slot.battery.map(|battery| {
            let power = match slot.connection {
                _ if battery.charging => PowerState::Charging,
                Connection::Wired => PowerState::Cable,
                Connection::Wireless | Connection::Bluetooth => PowerState::Battery,
            };
            (battery.percent, power)
        });
        let meter = match self.batteries.meters.get_mut(&key) {
            Some(meter) => meter,
            // An old level says nothing about now.
            None if !is_new => return,
            None => {
                let Some((percent, power)) = known else {
                    return;
                };
                let meter = Meter {
                    percent,
                    power,
                    load,
                    used: None,
                    needs_proof: slot.is_asked_for_level(),
                    unproven: Duration::ZERO,
                    is_in_use,
                    read_at: now,
                };
                self.batteries.meters.insert(key, meter);
                self.write_down(key);
                return;
            }
        };
        meter.read(now);
        meter.is_in_use = is_in_use;
        if is_new {
            // It told every waking since the last time, so it did not sleep.
            meter.settle(true);
        }
        // A level from before says nothing about the power now.
        let known = known.filter(|_| is_new);
        let (percent, power) = known.unwrap_or((meter.percent, meter.power));
        if (meter.percent, meter.power, meter.load) != (percent, power, load) {
            (meter.percent, meter.power, meter.load) = (percent, power, load);
            self.write_down(key);
        }
    }

    /// Returns what drains the battery of the device in slot `index` now, as far as
    /// the app knows it anyway.
    pub(super) fn load(&self, index: usize) -> Load {
        let slot = &self.slots[index];
        let kept = |kind: SettingKind| {
            if slot.keeps(kind) {
                slot.kept_value(kind)
            } else {
                self.saved(slot, kind)
            }
        };
        let in_memory = |memory: &Vec<Setting>| {
            let mut settings = memory.iter().copied();
            settings.find(|setting| setting.kind() == SettingKind::PollingRate)
        };
        let rate = match &slot.memory {
            Some(memory) => in_memory(memory),
            None => kept(SettingKind::PollingRate),
        };
        let rate = match rate {
            Some(Setting::PollingRate(rate)) => Some(rate),
            _ => None,
        };
        let light_kinds = [SettingKind::StoredLight, SettingKind::Brightness];
        // On Bluetooth no settings can be read, so what was known before holds.
        let light = light_kinds
            .into_iter()
            .find_map(|kind| light_of(kept(kind)?))
            .or_else(|| self.batteries.history.last_light(slot.key))
            .or_else(|| {
                let mut kinds = light_kinds.into_iter();
                kinds.find_map(|kind| light_of(self.saved(slot, kind)?))
            });
        Load { rate, light }
    }

    /// Returns the setting `kind` that the app saved for `slot`.
    fn saved(&self, slot: &Slot, kind: SettingKind) -> Option<Setting> {
        self.store.get(slot.key, kind, scope(kind, slot.connection))
    }

    /// Writes down what the meter of `key` shows and starts its time anew.
    fn write_down(&mut self, key: DeviceKey) {
        let time = self.environment.unix_time();
        let Some(meter) = self.batteries.meters.get_mut(&key) else {
            return;
        };
        let reading = meter.reading(time);
        meter.used = Some(Duration::ZERO);
        self.batteries.history.add(key, reading);
        self.batteries.is_report_due |= self.batteries.in_view == Some(key);
    }

    /// Ends the measurement of `key` at `now`, if there is one.
    fn end_battery(&mut self, key: DeviceKey, now: Clocks) {
        let Some(meter) = self.batteries.meters.get_mut(&key) else {
            return;
        };
        meter.read(now);
        meter.settle(false);
        // The last line already says it all.
        if meter.used.is_some_and(|used| used.as_secs() > 0) {
            self.write_down(key);
        }
        self.batteries.meters.remove(&key);
        self.batteries.is_report_due |= self.batteries.in_view == Some(key);
    }

    /// Ends every measurement, because the app does.
    pub(super) fn end_batteries(&mut self) {
        // The last turn may have waited for long.
        let now = self.clocks(self.now + self.environment.time_since(self.now));
        let keys: Vec<DeviceKey> = self.batteries.meters.keys().copied().collect();
        for key in keys {
            self.end_battery(key, now);
        }
    }

    /// Tells the page what it does not know yet about the battery it shows.
    pub(super) fn report_battery(&mut self) {
        let reported_at = self.batteries.reported_at;
        let is_old = reported_at.is_none_or(|at| self.now >= at + REPORT_AGAIN_AFTER);
        if !mem::take(&mut self.batteries.is_report_due) && !is_old {
            return;
        }
        let Some(device) = self.batteries.in_view else {
            return;
        };
        self.batteries.reported_at = Some(self.now);
        let now = self.environment.unix_time();
        let mut readings = self.batteries.history.of(device, now);
        let meter = self.batteries.meters.get(&device);
        readings.extend(meter.map(|meter| meter.reading(now)));
        // The local clock goes back when summer time ends; the chart must not.
        let mut latest = 0;
        for reading in &mut readings {
            latest = self.environment.local_time(reading.time).max(latest);
            reading.time = latest;
        }
        self.report(Msg::BatteryPast(BatteryPast {
            device,
            now: self.environment.local_time(now).max(latest),
            readings,
        }));
    }
}
