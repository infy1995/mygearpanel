//! What the batteries of the devices did in the last months, kept in
//! `%APPDATA%\MyGearPanel\battery.dat`, and what follows from it: how fast a
//! battery drains and when it was charged.
//!
//! The device worker adds a line whenever something changes, never by the
//! clock:
//!
//! ```text
//! 1798293600 046d:40a9 71 battery - 2000
//! 1798297200 046d:40a9 70 battery 2410 2000
//! ```
//!
//! That is the time (in seconds since 1970, UTC), the device, its level in
//! percent, where its power comes from (`battery`, `cable` or `charging`), for
//! how many seconds it was in use since its line before, and its polling rate
//! in hertz. A `-` for the use says that nobody measured since the line before;
//! a `-` for the rate, that the device has none. For a device with a light its
//! brightness in percent follows, 0 while it is off.
//!
//! What a line says of the power, the rate and the light holds until the next
//! line of the device. Lines that are not understood stay in the file.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::mem;
use std::path::Path;

use mygearpanel_core::PollingRate;

use crate::data_file::{DataFile, Loaded};
use crate::settings_store::DeviceKey;

/// How long readings are kept.
const KEEP_SECONDS: u64 = 90 * SECONDS_PER_DAY;

/// How much older the oldest reading gets before the file is written anew, so
/// that does not happen at every start.
const KEEP_SLACK: u64 = 10 * SECONDS_PER_DAY;

const SECONDS_PER_DAY: u64 = 86_400;

/// The size in bytes above which only the newer half of the file is kept.
const SIZE_LIMIT: usize = 1_000_000;

/// How far the clock may go back before the readings from after that moment
/// count as wrong.
const CLOCK_SLACK: u64 = 60;

/// A rise by this many points without charging is a charge that nobody saw. A
/// smaller one is a level that swings.
const UNSEEN_CHARGE: u8 = 3;

/// How long the first level after a gap may be wrong: some devices tell an old one
/// when they wake up or connect, and are asked again only minutes later.
const FIRST_LEVEL_SECONDS: u64 = 600;

/// How many of the newest points count, so a rate follows what the device does
/// now.
const RECENT_POINTS: u32 = 60;

/// How many points must have changed, in how many steps, before a rate is told.
pub const ENOUGH_POINTS: u32 = 5;
const ENOUGH_STEPS: usize = 2;

/// How long a device must have been in use for that.
const ENOUGH_USE: u64 = 3600;

/// How long a battery must have drained, day and night, before it is told until
/// when it lasts, and how far back that counts.
const ENOUGH_DAYS: u64 = 3 * SECONDS_PER_DAY;
const RECENT_DAYS: u64 = 14 * SECONDS_PER_DAY;

/// By how many points the level must rise to begin a new cycle, and must have fallen
/// in one that is over. Smaller charges are a part of the one that goes on.
const CYCLE_CHARGE: u8 = 10;

/// How many cycles must be over, and by how many points each must have fallen,
/// before it is told how long a battery usually lasts.
const ENOUGH_CYCLES: usize = 2;
const ENOUGH_FALL: u32 = 30;

/// Where the power of a device comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerState {
    /// Its battery, which drains.
    Battery,
    /// The cable, without charging: the battery is full.
    Cable,
    /// The cable, which charges the battery.
    Charging,
}

impl PowerState {
    const ALL: [Self; 3] = [Self::Battery, Self::Cable, Self::Charging];

    /// Returns the name in the file.
    const fn name(self) -> &'static str {
        match self {
            Self::Battery => "battery",
            Self::Cable => "cable",
            Self::Charging => "charging",
        }
    }
}

/// The settings of a device that change how fast its battery drains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Load {
    /// The polling rate, if the device has one.
    pub rate: Option<PollingRate>,
    /// The brightness of its light from 0 (off) to 100; `None` if it has none or
    /// nobody knows.
    pub light: Option<u8>,
}

/// The level of a battery when it, the power or the load changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// When that was, in seconds since 1970.
    pub time: u64,
    /// The level from 0 to 100.
    pub percent: u8,
    /// Where the power comes from, from now on.
    pub power: PowerState,
    /// For how many seconds the device was in use since the reading before;
    /// `None` if nobody measured in between.
    pub used: Option<u64>,
    /// What drains the battery from now on.
    pub load: Load,
}

impl fmt::Display for Reading {
    /// Writes the reading like in the file, without its time.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} ", self.percent, self.power.name())?;
        match self.used {
            Some(used) => write!(f, "{used} ")?,
            None => f.write_str("- ")?,
        }
        match self.load.rate {
            Some(rate) => write!(f, "{}", rate.as_hz())?,
            None => f.write_str("-")?,
        }
        self.load
            .light
            .map_or(Ok(()), |light| write!(f, " {light}"))
    }
}

/// Reads a line of the file; `None` if it is not understood.
fn parse_line(line: &str) -> Option<(DeviceKey, Reading)> {
    let mut words = line.split_whitespace();
    let time = words.next()?.parse().ok()?;
    let device = words.next()?.parse().ok()?;
    let percent = words.next()?.parse().ok().filter(|&percent| percent <= 100);
    let power = words.next()?;
    let power = PowerState::ALL
        .into_iter()
        .find(|state| state.name() == power)?;
    let used = match words.next()? {
        "-" => None,
        used => Some(used.parse().ok()?),
    };
    let rate = match words.next()? {
        "-" => None,
        rate => Some(PollingRate::from_hz(rate.parse().ok()?).ok()?),
    };
    // Older versions did not write the light.
    let light = words.next().and_then(|light| light.parse().ok());
    let light = light.filter(|&light| light <= 100);
    let reading = Reading {
        time,
        percent: percent?,
        power,
        used,
        load: Load { rate, light },
    };
    Some((device, reading))
}

/// The readings of all devices, and the file they are kept in.
#[derive(Debug, Default)]
pub struct BatteryHistory {
    readings: BTreeMap<DeviceKey, Vec<Reading>>,
    /// `None` if there is nowhere to keep them.
    file: Option<DataFile>,
    /// Whether the last line of the file has no end, e.g. after a power cut.
    is_line_open: bool,
}

impl BatteryHistory {
    /// Reads the file at `path`; `now` is the time in seconds since 1970. If
    /// the file has much that is too old, it is written anew without that.
    #[must_use]
    pub fn load(path: &Path, now: u64) -> Self {
        let Loaded {
            content, mut file, ..
        } = DataFile::read(path);
        let oldest = now.saturating_sub(KEEP_SECONDS);
        let is_old = |line: &str| parse_line(line).is_some_and(|(_, at)| at.time < oldest);
        let is_long_kept = |line: &str| {
            parse_line(line).is_some_and(|(_, at)| at.time.saturating_add(KEEP_SLACK) < oldest)
        };
        // Every line that was read ends here, also an open one. After a line
        // that had an end comes an empty one.
        let mut is_line_open = !content.is_empty() && !content.ends_with("\n\n");
        let mut kept: Vec<&str> = content.lines().filter(|line| !line.is_empty()).collect();
        if content.len() > SIZE_LIMIT || kept.iter().any(|line| is_long_kept(line)) {
            // When all are too old, the clock is wrong rather than the lines.
            if kept
                .iter()
                .any(|line| parse_line(line).is_some() && !is_old(line))
            {
                kept.retain(|line| !is_old(line));
            }
            let mut size = 0;
            let newest = kept.iter().rev().take_while(|line| {
                size += line.len() + 1;
                size <= SIZE_LIMIT / 2
            });
            kept.drain(..kept.len() - newest.count());
            let mut text = kept.join("\n");
            text.push('\n');
            match file.write(&text) {
                Ok(()) => is_line_open = false,
                Err(error) => tell_failure(&file, &error),
            }
        }
        let mut readings: BTreeMap<DeviceKey, Vec<Reading>> = BTreeMap::new();
        for (device, reading) in kept.iter().filter_map(|line| parse_line(line)) {
            readings.entry(device).or_default().push(reading);
        }
        Self {
            readings,
            file: Some(file),
            is_line_open,
        }
    }

    /// Adds `reading` of `device`, also to the file.
    pub fn add(&mut self, device: DeviceKey, reading: Reading) {
        self.readings.entry(device).or_default().push(reading);
        let Some(file) = &self.file else {
            return;
        };
        let mut line = String::new();
        if self.is_line_open {
            line.push('\n');
        }
        // Writing to a `String` cannot fail.
        let _ = writeln!(line, "{} {device} {reading}", reading.time);
        let result = file.append(&line);
        if let Err(error) = &result {
            tell_failure(file, error);
        }
        // A part of the line may be there.
        self.is_line_open = result.is_err();
    }

    /// Returns the light that `device` had last.
    #[must_use]
    pub fn last_light(&self, device: DeviceKey) -> Option<u8> {
        self.readings.get(&device)?.last()?.load.light
    }

    /// Returns the readings of `device` until `now`, the oldest first.
    ///
    /// The clock of the computer can be set, so a reading from the future is
    /// left out. When the time goes back, either the clock was wrong for a while,
    /// then the later readings are from after those before it and it is left out;
    /// or it was wrong until then, and the reading takes their place.
    #[must_use]
    pub fn of(&self, device: DeviceKey, now: u64) -> Vec<Reading> {
        let mut kept: Vec<Reading> = Vec::new();
        let all = self.readings.get(&device).map_or(&[][..], Vec::as_slice);
        let is_past = |reading: &Reading| reading.time <= now.saturating_add(CLOCK_SLACK);
        let mut is_after_gap = false;
        for (index, reading) in all.iter().enumerate() {
            let mut reading = *reading;
            if !is_past(&reading) {
                is_after_gap = true;
                continue;
            }
            let last = kept.last().map_or(0, |last| last.time);
            if reading.time.saturating_add(CLOCK_SLACK) < last {
                let mut later = all[index + 1..].iter();
                if now >= last && later.any(|later| later.time >= last && is_past(later)) {
                    is_after_gap = true;
                    continue;
                }
                kept.retain(|other| other.time <= reading.time);
                reading.used = None;
            }
            if mem::take(&mut is_after_gap) {
                reading.used = None;
            }
            reading.time = reading.time.max(kept.last().map_or(0, |last| last.time));
            kept.push(reading);
        }
        correct_first_levels(&mut kept);
        kept
    }
}

/// Gives the first readings after every gap the level that followed, if that is so
/// different that the first one was wrong.
fn correct_first_levels(readings: &mut [Reading]) {
    for start in 0..readings.len() {
        let first = readings[start];
        if first.used.is_some() {
            continue;
        }
        let mut seconds: u64 = 0;
        let measured = readings[start + 1..].iter().map_while(|reading| {
            seconds = seconds.saturating_add(reading.used?);
            (seconds <= FIRST_LEVEL_SECONDS).then_some(reading.percent)
        });
        let changed = measured
            .enumerate()
            .find(|&(_, percent)| percent != first.percent);
        if let Some((count, percent)) = changed
            && percent.abs_diff(first.percent) >= UNSEEN_CHARGE
        {
            for reading in &mut readings[start..=start + count] {
                reading.percent = percent;
            }
        }
    }
}

fn tell_failure(file: &DataFile, error: &std::io::Error) {
    eprintln!(
        "mygearpanel: cannot write {}: {error}",
        file.path().display()
    );
}

/// How fast the level of a battery changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    points: u32,
    seconds: u64,
}

impl Pace {
    /// Returns how many hours `points` percent take.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "months in seconds are far below 2^53"
    )]
    pub fn hours_for(self, points: u8) -> f64 {
        self.seconds as f64 / 3600.0 * f64::from(points) / f64::from(self.points)
    }

    /// Returns the level after `seconds` more, when it is `percent` now and falls.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "months in seconds are far below 2^53, and a level needs no more than f32"
    )]
    pub fn level_after(self, percent: u8, seconds: u64) -> f32 {
        let fallen = seconds as f64 * f64::from(self.points) / self.seconds as f64;
        (f64::from(percent) - fallen).max(0.0) as f32
    }

    /// Returns how many seconds `points` percent take.
    #[must_use]
    pub fn seconds_for(self, points: u8) -> u64 {
        self.seconds.saturating_mul(points.into()) / u64::from(self.points)
    }

    /// Returns by how many points the level changes in an hour.
    #[must_use]
    pub fn points_per_hour(self) -> f64 {
        1.0 / self.hours_for(1)
    }
}

/// Returns the load of the battery when it was in use last: on the cable a device
/// may have other settings.
#[must_use]
pub fn load_on_battery(readings: &[Reading]) -> Option<Load> {
    let mut newest = readings.iter().rev();
    let last = newest.find(|reading| reading.power == PowerState::Battery)?;
    Some(last.load)
}

/// Returns how fast the battery drained with `load`, or `None` while too little
/// was measured.
#[must_use]
pub fn drain(readings: &[Reading], load: Load) -> Option<Pace> {
    newest_pace(&drain_steps(readings, load)).filter(|pace| pace.seconds >= ENOUGH_USE)
}

/// Returns how many of the [`ENOUGH_POINTS`] were measured with `load`, fewer than
/// all of them as long as [`drain`] is not known.
#[must_use]
pub fn drain_progress(readings: &[Reading], load: Load) -> u32 {
    let steps = drain_steps(readings, load);
    let points: u32 = steps.iter().map(|step| step.points).sum();
    points.min(ENOUGH_POINTS - 1)
}

fn drain_steps(readings: &[Reading], load: Load) -> Vec<Pace> {
    // The time of a charge that the device did not tell is no use.
    let readings = with_unseen_charges(readings);
    falls(&readings, PowerState::Battery, Some(load), |percent| {
        percent
    })
}

/// Returns how fast the battery drained in the last days, with nights and breaks
/// but without the time on the cable, or `None` while too little is known since the
/// load changed. `now` is by the clock of the readings.
#[must_use]
pub fn calendar_drain(readings: &[Reading], now: u64) -> Option<Pace> {
    let load = load_on_battery(readings)?;
    let oldest = now.saturating_sub(RECENT_DAYS);
    let is_other = |reading: &Reading| {
        reading.time < oldest || reading.power == PowerState::Battery && reading.load != load
    };
    let start = readings
        .iter()
        .rposition(is_other)
        .map_or(0, |last| last + 1);
    let readings = with_unseen_charges(&readings[start..]);
    let mut pace = Pace {
        points: 0,
        seconds: 0,
    };
    let mut low = readings.first()?.percent;
    for pair in readings.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        let level = after.percent;
        if before.power != PowerState::Battery || level >= low.saturating_add(UNSEEN_CHARGE) {
            low = level;
            continue;
        }
        pace.points += u32::from(low.saturating_sub(level));
        pace.seconds += after.time.saturating_sub(before.time);
        low = low.min(level);
    }
    (pace.points >= ENOUGH_POINTS && pace.seconds >= ENOUGH_DAYS).then_some(pace)
}

/// Returns how fast the battery charged, or `None` while too little was
/// measured.
#[must_use]
pub fn charging(readings: &[Reading]) -> Option<Pace> {
    // The load does not matter: the cable gives the power.
    newest_pace(&falls(readings, PowerState::Charging, None, |percent| {
        100 - percent
    }))
}

/// Returns the pace of the newest `steps` together, if they are enough.
fn newest_pace(steps: &[Pace]) -> Option<Pace> {
    let mut pace = Pace {
        points: 0,
        seconds: 0,
    };
    let mut count = 0;
    for step in steps.iter().rev() {
        if pace.points >= RECENT_POINTS {
            break;
        }
        pace.points += step.points;
        pace.seconds = pace.seconds.saturating_add(step.seconds);
        count += usize::from(step.points > 0);
    }
    (pace.points >= ENOUGH_POINTS && count >= ENOUGH_STEPS && pace.seconds > 0).then_some(pace)
}

/// Returns the falls of the level (as `level` makes it from the percent) that
/// were measured with `power` and `load` (`None`: with any), each with the time in
/// use before it. The last one has the time since then, and no points.
///
/// The time adds up over breaks, in which the app did not run or the device was
/// away. What fell in a break counts as little as the use in it, which nobody
/// measured. The end of one break may cost a part of a point, the start of
/// another gains as much.
fn falls(
    readings: &[Reading],
    power: PowerState,
    load: Option<Load>,
    level: impl Fn(u8) -> u8,
) -> Vec<Pace> {
    let mut steps = Vec::new();
    let mut seconds: u64 = 0;
    // The lowest level since the last charge: one that swings falls only once.
    let mut low = readings.first().map_or(0, |first| level(first.percent));
    for pair in readings.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        let now = level(after.percent);
        if before.power != power || now >= low.saturating_add(UNSEEN_CHARGE) {
            low = now;
            continue;
        }
        let points = low.saturating_sub(now);
        low = low.min(now);
        // The level of a full battery stays where it is while it charges.
        let is_full = power == PowerState::Charging && before.percent == 100;
        let is_other = load.is_some_and(|load| load != before.load);
        let Some(used) = after.used.filter(|_| !is_full && !is_other) else {
            continue;
        };
        seconds = seconds.saturating_add(used);
        if points > 0 {
            steps.push(Pace {
                points: points.into(),
                seconds: mem::take(&mut seconds),
            });
        }
    }
    steps.push(Pace { points: 0, seconds });
    steps
}

/// Returns `readings` with every charge that nobody saw marked as one: a keyboard on
/// Bluetooth tells only its level, not that it charges.
///
/// Such a charge is a rise by 3 points or more without a fall in
/// between, so it is known only a while after it began. A guess is never written to the
/// file, and says nothing of how fast a battery charges.
#[must_use]
pub fn with_unseen_charges(readings: &[Reading]) -> Vec<Reading> {
    let mut marked = readings.to_vec();
    // The last reading before the rise, and the first with the highest level.
    let (mut low, mut high) = (0, 0);
    for (index, reading) in readings.iter().enumerate().skip(1) {
        let before = &readings[index - 1];
        let is_seen = reading.used.is_some() && before.power == PowerState::Battery;
        if !is_seen || reading.percent < before.percent {
            (low, high) = (index, index);
        } else if reading.percent > before.percent {
            high = index;
        } else if low == high {
            (low, high) = (index, index);
        }
        if readings[high].percent - readings[low].percent >= UNSEEN_CHARGE {
            for charging in &mut marked[low..high] {
                charging.power = PowerState::Charging;
            }
        }
    }
    marked
}

/// The end of a charge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Charge {
    /// When the battery drained again, or was full, in seconds since 1970.
    pub time: u64,
    /// The level it had then.
    pub percent: u8,
}

/// Returns the last charge that is over, also one that nobody saw: the level is
/// much higher than before.
#[must_use]
pub fn last_charge(readings: &[Reading]) -> Option<Charge> {
    let mut last = None;
    let mut charged_from: Option<u8> = None;
    let mut before: Option<u8> = None;
    for reading in with_unseen_charges(readings) {
        let percent = reading.percent;
        if reading.power == PowerState::Charging {
            charged_from.get_or_insert(before.unwrap_or(percent));
        } else {
            let is_charged = charged_from.take().is_some_and(|from| percent > from);
            let is_much_higher =
                before.is_some_and(|before| percent >= before.saturating_add(UNSEEN_CHARGE));
            if is_charged || is_much_higher {
                last = Some(Charge {
                    time: reading.time,
                    percent,
                });
            }
        }
        before = Some(percent);
    }
    last
}

/// The time from the end of one charge to the start of the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cycle {
    /// When it began and ended, in seconds since 1970; the last reading for one
    /// that goes on.
    pub start: u64,
    /// See `start`.
    pub end: u64,
    /// The level at its start.
    pub from: u8,
    /// The level at its end.
    pub to: u8,
    /// By how many points the level fell: more than from the start to the end
    /// after a small charge.
    pub points: u32,
    /// For how many seconds the device was in use, as far as it was measured.
    pub used: u64,
    /// Whether at most a tenth of the points fell while nobody measured.
    pub is_use_complete: bool,
    /// Whether the next charge ended it.
    pub is_over: bool,
}

impl Cycle {
    /// Returns the cycle of `readings`; `None` if the level did not fall.
    fn of(readings: &[Reading], is_over: bool) -> Option<Self> {
        let (first, last) = (readings.first()?, readings.last()?);
        let (mut points, mut unmeasured, mut used) = (0, 0, 0_u64);
        let mut low = first.percent;
        for pair in readings.windows(2) {
            let (before, after) = (pair[0], pair[1]);
            let level = after.percent;
            if before.power != PowerState::Battery || level >= low.saturating_add(UNSEEN_CHARGE) {
                low = level;
                continue;
            }
            let fallen = u32::from(low.saturating_sub(level));
            low = low.min(level);
            points += fallen;
            match after.used {
                Some(seconds) => used = used.saturating_add(seconds),
                None => unmeasured += fallen,
            }
        }
        (points > 0).then_some(Self {
            start: first.time,
            end: last.time,
            from: first.percent,
            to: last.percent,
            points,
            used,
            is_use_complete: unmeasured * 10 <= points,
            is_over,
        })
    }

    /// Returns how long it took.
    #[must_use]
    pub const fn seconds(&self) -> u64 {
        self.end.saturating_sub(self.start)
    }
}

/// Returns the cycles of a battery, the oldest first. Those in which the level did
/// not fall are left out, and short ones between two charges.
#[must_use]
pub fn cycles(readings: &[Reading]) -> Vec<Cycle> {
    let mut cycles = Vec::new();
    let Some(first) = readings.first() else {
        return cycles;
    };
    let mut start = 0;
    // The last reading before the level rises, and the highest level since then.
    let (mut low, mut high) = (0, first.percent);
    let mut is_rising = false;
    for (index, reading) in readings.iter().enumerate().skip(1) {
        let level = reading.percent;
        if is_rising && (level >= high || readings[index - 1].power != PowerState::Battery) {
            high = high.max(level);
            (start, low) = (index, index);
            continue;
        }
        is_rising = false;
        if level <= readings[low].percent || level.saturating_add(UNSEEN_CHARGE) <= high {
            (low, high) = (index, level);
        }
        high = high.max(level);
        if high - readings[low].percent >= CYCLE_CHARGE {
            let over = Cycle::of(&readings[start..=low], true);
            cycles.extend(over.filter(|cycle| cycle.points >= CYCLE_CHARGE.into()));
            (start, low) = (index, index);
            is_rising = true;
        }
    }
    cycles.extend(Cycle::of(&readings[start..], false));
    cycles
}

/// Returns how many days a full battery usually lasts, or `None` while too few
/// cycles are over or when that is less than one.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "months in seconds are far below 2^53"
)]
pub fn usual_days(cycles: &[Cycle]) -> Option<f64> {
    let known = cycles
        .iter()
        .filter(|cycle| cycle.is_over && cycle.points >= ENOUGH_FALL);
    let mut days: Vec<f64> = known
        .map(|cycle| {
            cycle.seconds() as f64 / SECONDS_PER_DAY as f64 * 100.0 / f64::from(cycle.points)
        })
        .collect();
    if days.len() < ENOUGH_CYCLES {
        return None;
    }
    days.sort_by(f64::total_cmp);
    let middle = days.len() / 2;
    let median = if days.len().is_multiple_of(2) {
        f64::midpoint(days[middle - 1], days[middle])
    } else {
        days[middle]
    };
    (median >= 1.0).then_some(median)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    const MOUSE: DeviceKey = DeviceKey::new(0x046d, 0x40a9);
    const HEADSET: DeviceKey = DeviceKey::new(0x10f5, 0x2287);
    const NOW: u64 = 1_800_000_000;
    const HOUR: u64 = 3600;

    /// Of a device without a polling rate and a light.
    const ANY: Load = Load {
        rate: None,
        light: None,
    };

    /// A file in a folder of its own; removed on drop.
    struct TempFile(PathBuf);

    impl TempFile {
        fn new(name: &str) -> Self {
            let name = format!("mygearpanel-battery-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&folder);
            Self(folder.join("battery.dat"))
        }

        fn with(name: &str, text: &str) -> Self {
            let file = Self::new(name);
            fs::create_dir_all(file.0.parent().unwrap()).unwrap();
            fs::write(&file.0, text).unwrap();
            file
        }

        fn text(&self) -> String {
            fs::read_to_string(&self.0).unwrap()
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    /// Returns a reading on battery at `percent`, after `used` hours of use.
    fn on_battery(percent: u8, used: Option<u64>) -> Reading {
        Reading {
            time: NOW,
            percent,
            power: PowerState::Battery,
            used: used.map(|hours| hours * HOUR),
            load: ANY,
        }
    }

    fn at_rate(rate: PollingRate, reading: Reading) -> Reading {
        let load = Load {
            rate: Some(rate),
            ..reading.load
        };
        Reading { load, ..reading }
    }

    fn at_light(light: u8, reading: Reading) -> Reading {
        let load = Load {
            light: Some(light),
            ..reading.load
        };
        Reading { load, ..reading }
    }

    fn with_power(power: PowerState, reading: Reading) -> Reading {
        Reading { power, ..reading }
    }

    /// Returns readings that start at `from` and lose a point in every one of
    /// `count` steps, each after `hours`.
    fn falling(from: u8, count: u8, hours: u64) -> Vec<Reading> {
        let first = on_battery(from, None);
        let rest = (1..=count).map(|step| on_battery(from - step, Some(hours)));
        std::iter::once(first).chain(rest).collect()
    }

    #[test]
    fn add_writes_a_line_that_is_read_back() {
        let file = TempFile::new("add");
        let mut history = BatteryHistory::load(&file.0, NOW);
        let first = at_rate(PollingRate::Hz2000, on_battery(71, None));
        let second = with_power(PowerState::Charging, on_battery(70, Some(2)));

        history.add(MOUSE, first);
        history.add(HEADSET, second);

        assert_eq!(
            file.text(),
            "1800000000 046d:40a9 71 battery - 2000\n\
             1800000000 10f5:2287 70 charging 7200 -\n"
        );
        let read = BatteryHistory::load(&file.0, NOW);
        assert_eq!(read.of(MOUSE, NOW), [first]);
        assert_eq!(read.of(HEADSET, NOW), [second]);
    }

    #[test]
    fn load_leaves_the_file_alone_and_skips_what_it_does_not_understand() {
        let text = "# from a newer version\n\
                    1799999000 046d:40a9 170 battery - -\n\
                    1799999000 046d:40a9 70 solar - -\n\
                    1799999000 046d:40a9 70 battery - - more\n";
        let file = TempFile::with("unknown", text);

        let history = BatteryHistory::load(&file.0, NOW);

        assert_eq!(history.of(MOUSE, NOW).len(), 1);
        assert_eq!(file.text(), text);
    }

    #[test]
    fn add_after_a_torn_line_starts_a_new_one() {
        let file = TempFile::with("torn", "1799999000 046d:40a9 7");
        let mut history = BatteryHistory::load(&file.0, NOW);

        history.add(MOUSE, on_battery(70, None));
        history.add(MOUSE, on_battery(69, Some(1)));

        assert_eq!(
            file.text(),
            "1799999000 046d:40a9 7\n\
             1800000000 046d:40a9 70 battery - -\n\
             1800000000 046d:40a9 69 battery 3600 -\n"
        );
    }

    #[test]
    fn load_drops_old_readings_but_no_other_lines_and_not_at_every_start() {
        let line = |days: u64| {
            let time = NOW - days * SECONDS_PER_DAY;
            format!("{time} 046d:40a9 70 battery - -\n")
        };
        let recent = format!("# note\n{}{}", line(95), line(1));
        let file = TempFile::with("recent", &recent);
        let old = TempFile::with("old", &format!("{}{recent}", line(101)));

        let _ = BatteryHistory::load(&file.0, NOW);
        let _ = BatteryHistory::load(&old.0, NOW);

        assert_eq!(file.text(), recent);
        assert_eq!(old.text(), format!("# note\n{}", line(1)));
    }

    #[test]
    fn load_keeps_the_newer_half_of_a_huge_file() {
        let line = "1799999000 046d:40a9 70 battery - -\n";
        let file = TempFile::with("huge", &line.repeat(SIZE_LIMIT / line.len() + 2));

        let history = BatteryHistory::load(&file.0, NOW);

        let kept = SIZE_LIMIT / 2 / line.len();
        assert_eq!(history.of(MOUSE, NOW).len(), kept);
        assert_eq!(file.text().len(), kept * line.len());
    }

    #[test]
    fn one_reading_from_a_clock_in_the_past_does_not_hide_the_others() {
        let mut history = BatteryHistory::default();
        for (time, percent) in [(NOW, 80), (NOW + 600, 79), (5, 78), (NOW + 1200, 77)] {
            let reading = on_battery(percent, Some(1));
            history.add(MOUSE, Reading { time, ..reading });
        }

        let readings = history.of(MOUSE, NOW + 1200);

        let known: Vec<_> = readings.iter().map(|at| (at.percent, at.used)).collect();
        assert_eq!(known, [(80, Some(HOUR)), (79, Some(HOUR)), (77, None)]);
    }

    #[test]
    fn load_keeps_everything_when_the_clock_is_far_ahead() {
        let text = format!("{NOW} {MOUSE} 80 battery - 1000\n");
        let file = TempFile::with("clock-ahead", &text);

        let _ = BatteryHistory::load(&file.0, NOW + 1000 * SECONDS_PER_DAY);

        assert_eq!(file.text(), text);
    }

    #[test]
    fn readings_from_a_clock_that_was_wrong_are_left_out() {
        let mut history = BatteryHistory::default();
        let at = |time, percent| Reading {
            time,
            ..on_battery(percent, Some(1))
        };
        // Set forward, back again, and into a far future.
        for reading in [
            at(NOW - 500, 80),
            at(NOW - 100, 79),
            at(NOW - 400, 78),
            at(NOW - 401, 77),
            at(NOW + 9999, 76),
        ] {
            history.add(MOUSE, reading);
        }

        let readings = history.of(MOUSE, NOW);

        let times: Vec<_> = readings.iter().map(|at| (at.time, at.percent)).collect();
        assert_eq!(times, [(NOW - 500, 80), (NOW - 400, 78), (NOW - 400, 77)]);
        assert_eq!(readings[1].used, None);
        assert_eq!(readings[2].used, Some(HOUR));
    }

    #[test]
    fn line_with_and_without_the_light_is_read() {
        for (end, light) in [
            ("", None),
            (" 60", Some(60)),
            (" 0", Some(0)),
            (" 101", None),
            (" more", None),
        ] {
            let line = format!("{NOW} {MOUSE} 71 battery - 2000{end}");
            let (_, reading) = parse_line(&line).unwrap();

            let load = Load {
                rate: Some(PollingRate::Hz2000),
                light,
            };
            assert_eq!(reading.load, load, "{line}");
        }
        let lit = at_light(60, on_battery(71, None));
        assert_eq!(lit.to_string(), "71 battery - - 60");
    }

    #[track_caller]
    fn assert_pace(pace: Option<Pace>, points: u32, seconds: u64) {
        assert_eq!(pace, Some(Pace { points, seconds }));
    }

    #[test]
    fn drain_needs_five_points() {
        assert_eq!(drain(&falling(80, 4, 2), ANY), None);

        let pace = drain(&falling(80, 5, 2), ANY).unwrap();

        assert!((pace.hours_for(1) - 2.0).abs() < 1e-9);
        assert!((pace.hours_for(74) - 148.0).abs() < 1e-9);
        assert!((pace.points_per_hour() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn drain_one_big_step_is_not_enough() {
        let readings = [
            on_battery(80, None),
            on_battery(60, Some(1)),
            on_battery(60, Some(1)),
        ];

        assert_eq!(drain(&readings, ANY), None);
    }

    #[test]
    fn drain_counts_across_gaps() {
        let mut readings = falling(80, 3, 2);
        readings.push(on_battery(77, None));
        readings.push(on_battery(76, Some(2)));
        readings.push(on_battery(75, Some(2)));

        assert_pace(drain(&readings, ANY), 5, 10 * HOUR);
    }

    #[test]
    fn drain_leaves_out_what_fell_in_a_gap() {
        let mut readings = falling(80, 5, 2);
        readings.push(on_battery(60, None));
        readings.push(on_battery(59, Some(2)));

        assert_pace(drain(&readings, ANY), 6, 12 * HOUR);
    }

    #[test]
    fn drain_a_swing_over_a_gap_is_no_fall() {
        let mut readings = falling(36, 5, 2);
        // The same point again, after the app was closed.
        readings.push(on_battery(32, None));
        readings.push(on_battery(31, Some(2)));

        assert_pace(drain(&readings, ANY), 5, 12 * HOUR);
    }

    #[test]
    fn drain_a_level_that_swings_is_no_step() {
        let mut readings = falling(80, 3, 2);
        for (percent, hours) in [(78, 1), (77, 0), (76, 1), (75, 2), (74, 2)] {
            readings.push(on_battery(percent, Some(hours)));
        }

        assert_pace(drain(&readings, ANY), 6, 12 * HOUR);
    }

    #[test]
    fn drain_an_unseen_charge_starts_anew() {
        let mut readings = falling(80, 4, 2);
        // Charged elsewhere while the mouse was not connected.
        readings.push(on_battery(95, None));
        for hours in [1, 2, 2] {
            let percent = readings.last().unwrap().percent - 1;
            readings.push(on_battery(percent, Some(hours)));
        }

        assert_pace(drain(&readings, ANY), 7, 13 * HOUR);
    }

    #[test]
    fn drain_leaves_out_a_slow_charge_that_nobody_saw() {
        let mut readings = falling(80, 6, 2);
        readings.extend((75..=80).map(|percent| on_battery(percent, Some(1))));

        assert_pace(drain(&readings, ANY), 6, 12 * HOUR);
    }

    #[test]
    fn drain_progress_counts_up_to_the_threshold() {
        let quick = |percent| Reading {
            used: Some(360),
            ..on_battery(percent, None)
        };
        let too_quick: Vec<Reading> = (74..=80).rev().map(quick).collect();

        assert_eq!(drain_progress(&[], ANY), 0);
        assert_eq!(drain_progress(&falling(80, 3, 2), ANY), 3);
        assert_eq!(drain_progress(&too_quick, ANY), ENOUGH_POINTS - 1);
        assert_eq!(drain(&too_quick, ANY), None);
    }

    #[test]
    fn drain_is_told_apart_by_the_light() {
        let mut readings = falling(90, 12, 10);
        for (index, reading) in readings.iter_mut().enumerate() {
            *reading = at_light(if index < 6 { 100 } else { 0 }, *reading);
            if (1..=6).contains(&index) {
                reading.used = Some(HOUR);
            }
        }

        let bright = Load {
            light: Some(100),
            ..ANY
        };
        let dark = Load {
            light: Some(0),
            ..ANY
        };
        assert_pace(drain(&readings, bright), 6, 6 * HOUR);
        assert_pace(drain(&readings, dark), 6, 60 * HOUR);
        assert_eq!(drain(&readings, ANY), None);
        assert_eq!(load_on_battery(&readings), Some(dark));
    }

    #[test]
    fn drain_is_told_apart_by_the_polling_rate() {
        let slow = falling(90, 7, 2);
        let fast = falling(83, 7, 1);
        let mut readings: Vec<Reading> = slow
            .into_iter()
            .map(|reading| at_rate(PollingRate::Hz1000, reading))
            .collect();
        // The rate changed between two points.
        readings.last_mut().unwrap().load.rate = Some(PollingRate::Hz2000);
        readings.extend(
            fast.into_iter()
                .skip(1)
                .map(|reading| at_rate(PollingRate::Hz2000, reading)),
        );

        for (rate, hours) in [(PollingRate::Hz1000, 200.0), (PollingRate::Hz2000, 100.0)] {
            let load = Load {
                rate: Some(rate),
                ..ANY
            };
            let pace = drain(&readings, load).unwrap();
            assert!((pace.hours_for(100) - hours).abs() < 0.5, "{pace:?}");
        }
        assert_eq!(drain(&readings, ANY), None);
    }

    #[test]
    fn drain_follows_the_newest_points() {
        let mut readings = falling(100, 80, 1);
        readings.push(on_battery(100, None));
        readings.extend(falling(100, 62, 3).into_iter().skip(1));

        let pace = drain(&readings, ANY).unwrap();

        assert!((pace.hours_for(1) - 3.0).abs() < 1e-9);
    }

    /// Returns readings on battery, each so many hours after the first and with its
    /// level; nobody measured the use.
    fn over_hours(levels: &[(u64, u8)]) -> Vec<Reading> {
        let levels = levels.iter();
        levels
            .map(|&(hours, percent)| Reading {
                time: NOW + hours * HOUR,
                ..on_battery(percent, None)
            })
            .collect()
    }

    #[test]
    fn calendar_drain_counts_nights_and_breaks() {
        let readings = over_hours(&[(0, 90), (24, 85), (30, 70), (96, 60)]);

        let pace = calendar_drain(&readings, NOW + 96 * HOUR);

        assert_pace(pace, 30, 96 * HOUR);
    }

    #[test]
    fn calendar_drain_counts_a_swinging_level_only_once() {
        let readings = over_hours(&[
            (0, 60),
            (24, 55),
            (25, 56),
            (26, 55),
            (27, 57),
            (28, 55),
            (80, 50),
        ]);

        assert_pace(calendar_drain(&readings, NOW + 80 * HOUR), 10, 80 * HOUR);
        assert_eq!(cycles(&readings)[0].points, 10);
    }

    #[test]
    fn calendar_drain_needs_three_days_and_five_points() {
        let now = NOW + 72 * HOUR;

        assert_eq!(calendar_drain(&over_hours(&[(0, 90), (71, 60)]), now), None);
        assert_eq!(calendar_drain(&over_hours(&[(0, 90), (72, 86)]), now), None);
        assert_pace(
            calendar_drain(&over_hours(&[(0, 90), (72, 85)]), now),
            5,
            72 * HOUR,
        );
        assert_eq!(calendar_drain(&[], now), None);
    }

    #[test]
    fn calendar_drain_leaves_out_the_cable_and_charges_that_nobody_saw() {
        let mut readings = over_hours(&[
            (0, 60),
            (48, 40),
            (58, 100),
            (106, 80),
            (130, 95),
            (154, 85),
        ]);
        readings[1].power = PowerState::Charging;
        // On the cable it may have another polling rate.
        readings[1].load.rate = Some(PollingRate::Hz1000);

        let pace = calendar_drain(&readings, NOW + 154 * HOUR);

        assert_pace(pace, 50, (48 + 48 + 24) * HOUR);
    }

    #[test]
    fn calendar_drain_starts_anew_with_another_setting() {
        let mut readings = over_hours(&[(0, 90), (120, 60), (144, 30), (200, 20)]);
        for reading in &mut readings[1..] {
            *reading = at_light(100, *reading);
        }

        let too_soon = calendar_drain(&readings[..3], NOW + 144 * HOUR);
        let enough = calendar_drain(&readings, NOW + 200 * HOUR);

        assert_eq!(too_soon, None);
        assert_pace(enough, 40, 80 * HOUR);
    }

    #[test]
    fn calendar_drain_looks_back_two_weeks() {
        let day = 24;
        let readings = over_hours(&[
            (0, 90),
            (day, 20),
            (7 * day, 18),
            (13 * day, 12),
            (20 * day, 6),
        ]);

        let pace = calendar_drain(&readings, NOW + 20 * day * HOUR);

        assert_pace(pace, 12, 13 * day * HOUR);
    }

    /// Returns the levels between which every cycle of `readings` fell.
    fn levels(readings: &[Reading]) -> Vec<(u8, u8)> {
        let cycles = cycles(readings).into_iter();
        cycles.map(|cycle| (cycle.from, cycle.to)).collect()
    }

    #[test]
    fn cycles_are_split_by_a_charge() {
        let mut readings = over_hours(&[
            (0, 90),
            (50, 20),
            (51, 20),
            (52, 60),
            (53, 100),
            (60, 100),
            (90, 70),
        ]);
        for charging in &mut readings[2..4] {
            charging.power = PowerState::Charging;
        }
        readings[4].power = PowerState::Cable;

        let cycle = Cycle {
            start: NOW,
            end: NOW + 51 * HOUR,
            from: 90,
            to: 20,
            points: 70,
            used: 0,
            is_use_complete: false,
            is_over: true,
        };
        // The time on the cable is not a part of the second one.
        let last = Cycle {
            start: NOW + 60 * HOUR,
            end: NOW + 90 * HOUR,
            from: 100,
            to: 70,
            points: 30,
            is_over: false,
            ..cycle
        };
        assert_eq!(cycles(&readings), [cycle, last]);
    }

    #[test]
    fn cycles_are_split_by_a_large_rise_that_nobody_saw() {
        for (rise, split) in [
            (
                &[(0, 60), (10, 40), (20, 80), (30, 70)][..],
                &[(60, 40), (80, 70)][..],
            ),
            (
                &[(0, 60), (10, 40), (20, 50), (30, 45)],
                &[(60, 40), (50, 45)],
            ),
            (&[(0, 60), (10, 40), (20, 49), (30, 45)], &[(60, 45)]),
            // Slowly, with a level that swings.
            (
                &[(0, 60), (10, 40), (11, 46), (12, 45), (13, 50), (20, 45)],
                &[(60, 40), (50, 45)],
            ),
            // Small charges with use in between.
            (
                &[(0, 60), (10, 50), (11, 56), (20, 50), (21, 56), (30, 46)],
                &[(60, 46)],
            ),
            // Unplugged for a moment only.
            (
                &[(0, 60), (10, 30), (11, 59), (12, 57), (13, 90), (14, 88)],
                &[(60, 30), (90, 88)],
            ),
            // Nothing fell, or nothing is known.
            (&[(0, 60), (10, 90), (20, 90)], &[(60, 60)][1..]),
            (&[], &[(60, 60)][1..]),
        ] {
            assert_eq!(levels(&over_hours(rise)), split, "{rise:?}");
        }
    }

    #[test]
    fn swapped_battery_begins_a_new_cycle_and_is_no_use() {
        // A headset whose battery is taken out while it is nearly empty.
        let mut readings = falling(30, 10, 2);
        let before = drain(&readings, ANY);
        readings.push(on_battery(98, None));
        readings.push(on_battery(97, Some(2)));

        assert_eq!(levels(&readings), [(30, 20), (98, 97)]);
        let charge = last_charge(&readings).map(|charge| charge.percent);
        assert_eq!(charge, Some(98));
        let after = drain(&readings, ANY);
        assert_eq!(
            after.map(|pace| pace.hours_for(1)),
            before.map(|pace| pace.hours_for(1))
        );
    }

    #[test]
    fn cycle_adds_up_its_use_and_tells_whether_some_is_missing() {
        let mut readings = falling(80, 20, 2);
        let use_of = |readings: &[Reading]| {
            let cycle = cycles(readings)[0];
            (cycle.used / HOUR, cycle.points, cycle.is_use_complete)
        };
        assert_eq!(use_of(&readings), (40, 20, true));

        // A tenth may be missing.
        readings[5].used = None;
        readings[6].used = None;
        assert_eq!(use_of(&readings), (36, 20, true));
        readings[7].used = None;
        assert_eq!(use_of(&readings), (34, 20, false));
    }

    #[test]
    fn cycle_with_times_that_go_back_takes_no_time() {
        let mut readings = over_hours(&[(10, 60), (0, 40)]);
        readings[1].time = NOW;

        let cycle = cycles(&readings)[0];

        assert_eq!(cycle.seconds(), 0);
    }

    #[test]
    fn usual_days_is_the_median_for_a_full_battery() {
        let cycle = |days: u64, points: u32, is_over: bool| Cycle {
            start: NOW,
            end: NOW + days * SECONDS_PER_DAY,
            from: 100,
            to: 0,
            points,
            used: 0,
            is_use_complete: true,
            is_over,
        };

        for (cycles, days) in [
            (vec![], None),
            (vec![cycle(4, 50, true)], None),
            (vec![cycle(4, 50, true), cycle(4, 50, false)], None),
            (vec![cycle(4, 50, true), cycle(4, 29, true)], None),
            (vec![cycle(4, 50, true), cycle(5, 50, true)], Some(9.0)),
            (
                vec![cycle(4, 50, true), cycle(50, 50, true), cycle(3, 30, true)],
                Some(10.0),
            ),
            (vec![cycle(0, 50, true), cycle(1, 80, true)], None),
        ] {
            assert_eq!(usual_days(&cycles), days, "{cycles:?}");
        }
    }

    #[test]
    fn slow_rise_that_nobody_saw_is_a_charge() {
        let levels = [57, 56, 56, 57, 58, 59, 59, 58];
        let mut readings = levels.map(|percent| on_battery(percent, Some(240)));
        for (time, reading) in (0..).zip(&mut readings) {
            reading.time = time * 240;
        }

        let marked = with_unseen_charges(&readings);

        let charging: Vec<usize> = (0..marked.len())
            .filter(|&index| marked[index].power == PowerState::Charging)
            .collect();
        assert_eq!(charging, [2, 3, 4], "from the last 56 to the first 59");
        let charge = last_charge(&readings).unwrap();
        assert_eq!((charge.time, charge.percent), (5 * 240, 59));
    }

    #[test]
    fn level_that_swings_or_was_not_measured_is_no_charge() {
        for levels in [[56, 57, 58, 57, 58], [58, 57, 56, 57, 58]] {
            let readings = levels.map(|percent| on_battery(percent, Some(240)));
            assert_eq!(with_unseen_charges(&readings), readings, "{levels:?}");
        }
        // The rise is over a gap, of which the chart shows nothing.
        let readings = [on_battery(50, Some(240)), on_battery(90, None)];
        assert_eq!(with_unseen_charges(&readings), readings);
    }

    #[test]
    fn charging_counts_the_rise_on_the_cable_only() {
        let mut readings = falling(80, 6, 5);
        let charging = |percent, used| with_power(PowerState::Charging, on_battery(percent, used));
        readings.push(charging(74, Some(1)));
        for step in 1..=6 {
            readings.push(charging(74 + step * 4, Some(1)));
        }
        readings.push(with_power(PowerState::Cable, on_battery(100, Some(1))));

        let pace = super::charging(&readings).unwrap();

        assert!((pace.hours_for(4) - 1.0).abs() < 0.2, "{pace:?}");
        assert_pace(drain(&readings, ANY), 6, 31 * HOUR);
    }

    #[test]
    fn wrong_first_level_after_a_gap_is_put_right() {
        let percents = |readings: &[(u8, Option<u64>)]| {
            let mut history = BatteryHistory::default();
            for (&(percent, used), time) in readings.iter().zip(NOW..) {
                let reading = Reading {
                    time,
                    used,
                    ..on_battery(percent, None)
                };
                history.add(MOUSE, reading);
            }
            let kept = history.of(MOUSE, NOW + 1000);
            kept.iter()
                .map(|reading| reading.percent)
                .collect::<Vec<_>>()
        };

        for (readings, right) in [
            (
                &[(29, Some(60)), (43, None), (58, Some(9)), (59, Some(90))][..],
                &[29, 58, 58, 59][..],
            ),
            // It is asked only now and then, and the cable is pulled in between.
            (
                &[(43, None), (43, Some(300)), (58, Some(300))],
                &[58, 58, 58],
            ),
            (
                &[(90, None), (70, None), (55, None), (70, Some(9))],
                &[90, 70, 70, 70],
            ),
            (&[(61, None), (58, Some(9))], &[58, 58]),
            // Small changes, slow ones, and those that were measured all the time.
            (&[(43, None), (45, Some(9))], &[43, 45]),
            (&[(80, None), (75, Some(601))], &[80, 75]),
            (&[(43, None), (44, Some(9)), (58, Some(9))], &[43, 44, 58]),
        ] {
            assert_eq!(percents(readings), right);
        }
    }

    #[test]
    fn charging_leaves_out_the_time_when_full() {
        let charging = |percent, seconds| Reading {
            used: Some(seconds),
            ..with_power(PowerState::Charging, on_battery(percent, None))
        };
        let mut readings: Vec<Reading> =
            (4..=10).map(|step| charging(step * 10, HOUR / 2)).collect();
        readings.push(charging(100, 8 * HOUR));

        assert_pace(super::charging(&readings), 60, 3 * HOUR);
    }

    #[test]
    fn last_charge_is_the_last_one_that_ended() {
        let at = |time, power, percent| Reading {
            time,
            ..with_power(power, on_battery(percent, Some(0)))
        };
        let mut readings = vec![
            at(1, PowerState::Battery, 20),
            at(2, PowerState::Charging, 20),
            at(3, PowerState::Charging, 99),
            at(4, PowerState::Cable, 100),
            at(5, PowerState::Battery, 100),
            at(6, PowerState::Battery, 40),
        ];
        let first = Charge {
            time: 4,
            percent: 100,
        };
        assert_eq!(last_charge(&readings), Some(first));

        // Still charging, and plugged in for a moment only.
        readings.push(at(7, PowerState::Charging, 40));
        assert_eq!(last_charge(&readings), Some(first));
        readings.push(at(8, PowerState::Battery, 40));
        assert_eq!(last_charge(&readings), Some(first));

        // Another pack, or charged while the app was closed.
        readings.push(at(9, PowerState::Battery, 90));
        let swapped = Charge {
            time: 9,
            percent: 90,
        };
        assert_eq!(last_charge(&readings), Some(swapped));
        assert_eq!(last_charge(&[]), None);
    }
}
