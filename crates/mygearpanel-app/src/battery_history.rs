//! What the batteries of the devices did in the last months, kept in
//! `%APPDATA%\MyGearPanel\battery.txt`, and what follows from it: how fast a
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
//! a `-` for the rate, that the device has none.
//!
//! What a line says of the power and the rate holds until the next line of the
//! device. Lines that are not understood stay in the file.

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

/// How many of the newest points count, so a rate follows what the device does
/// now.
const RECENT_POINTS: u32 = 60;

/// How many points must have changed, in how many steps, before a rate is told.
const ENOUGH_POINTS: u32 = 5;
const ENOUGH_STEPS: usize = 2;

/// How long a device must have been in use for that.
const ENOUGH_USE: u64 = 3600;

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

/// The level of a battery when it, the power or the polling rate changed.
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
    /// The polling rate from now on, if the device has one.
    pub rate: Option<PollingRate>,
}

impl fmt::Display for Reading {
    /// Writes the reading like in the file, without its time.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} ", self.percent, self.power.name())?;
        match self.used {
            Some(used) => write!(f, "{used} ")?,
            None => f.write_str("- ")?,
        }
        match self.rate {
            Some(rate) => write!(f, "{}", rate.as_hz()),
            None => f.write_str("-"),
        }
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
    let reading = Reading {
        time,
        percent: percent?,
        power,
        used,
        rate,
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
        kept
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
    /// Returns the pace of a battery that lasts `hours` from full to empty.
    #[must_use]
    pub fn of_full_battery(hours: u32) -> Self {
        Self {
            points: 100,
            seconds: u64::from(hours) * 3600,
        }
    }

    /// Returns how many hours `points` percent take.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "months in seconds are far below 2^53"
    )]
    pub fn hours_for(self, points: u8) -> f64 {
        self.seconds as f64 / 3600.0 * f64::from(points) / f64::from(self.points)
    }

    /// Returns by how many points the level changes in an hour.
    #[must_use]
    pub fn points_per_hour(self) -> f64 {
        1.0 / self.hours_for(1)
    }
}

/// Returns how fast the battery drained at the polling rate `rate`, or `None`
/// while too little was measured.
#[must_use]
pub fn drain(readings: &[Reading], rate: Option<PollingRate>) -> Option<Pace> {
    let steps = whole_steps(readings, PowerState::Battery, rate, |percent| percent);
    newest_pace(&steps).filter(|pace| pace.seconds >= ENOUGH_USE)
}

/// Returns how fast the battery charged, or `None` while too little was
/// measured.
#[must_use]
pub fn charging(readings: &[Reading]) -> Option<Pace> {
    // The polling rate does not matter: the cable gives the power.
    let mut readings = readings.to_vec();
    for reading in &mut readings {
        reading.rate = None;
    }
    let level = |percent| 100 - percent;
    newest_pace(&whole_steps(&readings, PowerState::Charging, None, level))
}

/// Returns the polling rates at which the drain is known, the lowest first.
#[must_use]
pub fn measured_rates(readings: &[Reading]) -> Vec<(PollingRate, Pace)> {
    let rates = PollingRate::ALL.into_iter();
    rates
        .filter_map(|rate| Some((rate, drain(readings, Some(rate))?)))
        .collect()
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
        count += 1;
    }
    (pace.points >= ENOUGH_POINTS && count >= ENOUGH_STEPS && pace.seconds > 0).then_some(pace)
}

/// Returns the falls of the level (as `level` makes it from the percent) that
/// were measured from one fall to the next, all of that time with `power` and
/// `rate`.
///
/// Where a measurement begins, the level may be about to fall, and where it
/// ends, it may have just fallen. Such parts say nothing about the pace and are
/// left out.
fn whole_steps(
    readings: &[Reading],
    power: PowerState,
    rate: Option<PollingRate>,
    level: impl Fn(u8) -> u8,
) -> Vec<Pace> {
    /// What was measured since the last fall.
    struct Part {
        low: u8,
        seconds: u64,
        is_whole: bool,
    }

    let mut steps = Vec::new();
    let mut part: Option<Part> = None;
    for pair in readings.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        let Some(used) = after.used.filter(|_| before.power == power) else {
            part = None;
            continue;
        };
        let part = part.get_or_insert_with(|| Part {
            low: level(before.percent),
            seconds: 0,
            is_whole: false,
        });
        part.seconds = part.seconds.saturating_add(used);
        part.is_whole &= before.rate == rate;
        let now = level(after.percent);
        if now < part.low {
            if part.is_whole {
                steps.push(Pace {
                    points: u32::from(part.low - now),
                    seconds: part.seconds,
                });
            }
            *part = Part {
                low: now,
                seconds: 0,
                is_whole: true,
            };
        } else if now - part.low >= UNSEEN_CHARGE {
            *part = Part {
                low: now,
                seconds: 0,
                is_whole: false,
            };
        }
    }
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    const MOUSE: DeviceKey = DeviceKey::new(0x046d, 0x40a9);
    const HEADSET: DeviceKey = DeviceKey::new(0x10f5, 0x2287);
    const NOW: u64 = 1_800_000_000;
    const HOUR: u64 = 3600;

    /// A file in a folder of its own; removed on drop.
    struct TempFile(PathBuf);

    impl TempFile {
        fn new(name: &str) -> Self {
            let name = format!("mygearpanel-battery-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&folder);
            Self(folder.join("battery.txt"))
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
            rate: None,
        }
    }

    fn at_rate(rate: PollingRate, reading: Reading) -> Reading {
        Reading {
            rate: Some(rate),
            ..reading
        }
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
    fn drain_needs_five_whole_points() {
        // The first point fell after an unknown time, so it does not count.
        assert_eq!(drain(&falling(80, 5, 2), None), None);

        let pace = drain(&falling(80, 6, 2), None).unwrap();

        assert!((pace.hours_for(1) - 2.0).abs() < 1e-9);
        assert!((pace.hours_for(74) - 148.0).abs() < 1e-9);
        assert!((pace.points_per_hour() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn drain_one_big_step_is_not_enough() {
        let readings = [
            on_battery(80, None),
            on_battery(79, Some(1)),
            on_battery(60, Some(1)),
        ];

        assert_eq!(drain(&readings, None), None);
    }

    #[test]
    fn drain_leaves_out_what_was_not_measured_to_the_end() {
        let mut readings = falling(80, 6, 2);
        // The app was closed for a while: the parts around that do not count.
        readings.push(on_battery(74, Some(1)));
        readings.push(on_battery(60, None));
        readings.push(on_battery(59, Some(100)));

        let pace = drain(&readings, None).unwrap();

        assert!((pace.hours_for(1) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn drain_a_level_that_swings_is_no_step() {
        let mut readings = falling(80, 3, 2);
        for (percent, hours) in [(78, 1), (77, 0), (76, 1), (75, 2), (74, 2)] {
            readings.push(on_battery(percent, Some(hours)));
        }

        let pace = drain(&readings, None).unwrap();

        assert_eq!(pace.points, 5);
        assert!((pace.hours_for(1) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn drain_an_unseen_charge_starts_anew() {
        let mut readings = falling(80, 4, 2);
        // Charged elsewhere while the mouse was not connected.
        readings.push(on_battery(95, Some(1)));
        readings.push(on_battery(94, Some(1)));
        readings.push(on_battery(93, Some(2)));
        readings.push(on_battery(92, Some(2)));

        let pace = drain(&readings, None).unwrap();

        assert_eq!(pace.points, 5);
        assert!((pace.hours_for(1) - 2.0).abs() < 1e-9);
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
        readings.last_mut().unwrap().rate = Some(PollingRate::Hz2000);
        readings.extend(
            fast.into_iter()
                .skip(1)
                .map(|reading| at_rate(PollingRate::Hz2000, reading)),
        );

        let rates = measured_rates(&readings);

        let hours: Vec<_> = rates
            .iter()
            .map(|(rate, pace)| (*rate, pace.hours_for(100).round()))
            .collect();
        assert_eq!(
            hours,
            [(PollingRate::Hz1000, 200.0), (PollingRate::Hz2000, 100.0)]
        );
        assert_eq!(drain(&readings, None), None);
    }

    #[test]
    fn drain_follows_the_newest_points() {
        let mut readings = falling(100, 80, 1);
        readings.push(on_battery(100, None));
        readings.extend(falling(100, 62, 3).into_iter().skip(1));

        let pace = drain(&readings, None).unwrap();

        assert!((pace.hours_for(1) - 3.0).abs() < 1e-9);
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
        assert!((drain(&readings, None).unwrap().hours_for(1) - 5.0).abs() < 1e-9);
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
