//! The chart of a battery on the Battery tab: its lines from the readings, and
//! the names of the times below it.
//!
//! All times are by the local clock, in seconds since 1970, as
//! [`BatteryPast`] has them.

use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{LevelChart, LevelLine, LevelPoint, Readout};

use crate::battery_history::{PowerState, Reading, calendar_drain, with_unseen_charges};
use crate::calendar::{Date, SECONDS_PER_DAY, weekday};
use crate::devices::BatteryPast;

const HOUR: u64 = 3600;

/// How long a level may stay without counting as a rest.
const SHORT_REST: u64 = HOUR;

/// How far back the chart of a battery goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BatteryRange {
    /// The last 24 hours.
    Day,
    /// The last 7 days.
    #[default]
    Week,
    /// The last 30 days.
    Month,
}

impl BatteryRange {
    /// Every range, the shortest first.
    pub const ALL: [Self; 3] = [Self::Day, Self::Week, Self::Month];

    /// Returns its name for the user.
    pub(crate) const fn name(self, strings: &Strings) -> &'static str {
        match self {
            Self::Day => strings.last_day,
            Self::Week => strings.last_week,
            Self::Month => strings.last_month,
        }
    }

    const fn seconds(self) -> u64 {
        match self {
            Self::Day => SECONDS_PER_DAY,
            Self::Week => 7 * SECONDS_PER_DAY,
            Self::Month => 30 * SECONDS_PER_DAY,
        }
    }

    /// Returns how much room the chart has for the time ahead.
    const fn ahead(self) -> u64 {
        match self {
            Self::Day => 0,
            Self::Week => 2 * SECONDS_PER_DAY,
            Self::Month => 7 * SECONDS_PER_DAY,
        }
    }

    /// Returns the seconds between two named times.
    const fn step(self) -> u64 {
        match self {
            Self::Day => 6 * HOUR,
            Self::Week => SECONDS_PER_DAY,
            Self::Month => 7 * SECONDS_PER_DAY,
        }
    }

    /// Returns the name of `time` below the chart.
    fn time_name(self, time: u64, strings: &Strings) -> String {
        match self {
            Self::Day => clock_text(time),
            Self::Week => strings.weekdays[weekday(time)].to_owned(),
            Self::Month => Date::of(time).day_and_month(&strings.months),
        }
    }
}

/// Returns the chart of `past` over `range`; the battery is low from `low_at`
/// percent down.
pub(crate) fn battery_chart(
    past: Option<&BatteryPast>,
    range: BatteryRange,
    low_at: u8,
    strings: &Strings,
) -> LevelChart {
    let chart = LevelChart::new().low(low_at, strings.battery_low);
    let Some(past) = past else {
        return chart;
    };
    let now = past.now;
    let start = now.saturating_sub(range.seconds());
    let whole = range.seconds() + range.ahead();
    let along = move |time: u64| part(time.saturating_sub(start), whole);
    let lines = level_lines(&with_unseen_charges(&past.readings), start);
    let expected = expected(past, range);
    let ahead = expected.iter().map(|&(time, level)| LevelPoint {
        along: along(time),
        level,
    });
    let chart = chart.now(along(now), strings.now).expected(ahead.collect());
    let chart = lines.iter().fold(chart, |chart, line| {
        let points = line.points.iter().map(|&(time, level)| LevelPoint {
            along: along(time),
            level,
        });
        chart.line(line.kind, points.collect())
    });
    let step = range.step();
    let mut named = (start / step + 1) * step;
    let mut chart = chart;
    while named < start + whole {
        chart = chart.time(along(named), range.time_name(named, strings));
        named += step;
    }
    let (weekdays, months) = (strings.weekdays, strings.months);
    let words = (strings.not_measured, strings.about_level);
    chart.on_hover(move |along| {
        let time = start + seconds_until(along, whole);
        let day = match range {
            BatteryRange::Month => Date::of(time).day_and_month(&months),
            BatteryRange::Day | BatteryRange::Week => weekdays[weekday(time)].to_owned(),
        };
        let (level, shown) = level_text(&lines, &expected, now, time, words);
        let text = format!("{day} {}  {shown}", clock_text(time));
        Readout {
            level,
            text: text.trim_end().to_owned(),
        }
    })
}

/// Returns how the level goes on from now, down to 0 or to the end of the chart, if
/// the battery drains and it is known how fast.
fn expected(past: &BatteryPast, range: BatteryRange) -> Vec<(u64, f32)> {
    let now = past.now;
    let last = past.readings.last();
    let last = last.filter(|last| last.time >= now && last.power == PowerState::Battery);
    let (Some(last), Some(pace)) = (last, calendar_drain(&past.readings, now)) else {
        return Vec::new();
    };
    let passed = pace.seconds_for(last.percent).min(range.ahead());
    if passed == 0 {
        return Vec::new();
    }
    let end = pace.level_after(last.percent, passed);
    vec![(now, last.percent.into()), (now + passed, end)]
}

/// Returns the level at `time` and how it is told: as `lines` have it, or after
/// `now` as `expected`. Nothing is told of a time ahead that nobody can know.
fn level_text(
    lines: &[Line],
    expected: &[(u64, f32)],
    now: u64,
    time: u64,
    (not_measured, about_level): (&str, fn(f32) -> String),
) -> (Option<f32>, String) {
    if time > now {
        let pair = expected.first().zip(expected.last());
        let pair = pair.filter(|(_, last)| time <= last.0);
        let level = pair.map(|(&first, &last)| level_between(first, last, time));
        let text = level.map_or_default(about_level);
        return (level, text);
    }
    let level = level_at(lines, time);
    let text = level.map_or_else(|| not_measured.to_owned(), |level| format!("{level:.0}%"));
    (level, text)
}

/// A line of the chart, with the time and the level of its points.
#[derive(Debug, Clone, PartialEq)]
struct Line {
    kind: LevelLine,
    points: Vec<(u64, f32)>,
}

/// Returns the lines through `readings` from `start` on. Where nobody measured
/// there is none.
fn level_lines(readings: &[Reading], start: u64) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for pair in readings.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        let Some(used) = after.used.filter(|_| after.time > start) else {
            continue;
        };
        let kind = kind_between(before, after, used);
        let end = (after.time, f32::from(after.percent));
        let mut first = (before.time, f32::from(before.percent));
        if first.0 < start {
            first = (start, level_between(first, end, start));
        }
        match lines.last_mut() {
            Some(line) if line.kind == kind && line.points.last() == Some(&first) => {
                line.points.push(end);
            }
            _ => lines.push(Line {
                kind,
                points: vec![first, end],
            }),
        }
    }
    lines
}

/// Returns what the device did between two readings, `used` seconds of which it
/// was in use.
fn kind_between(before: Reading, after: Reading, used: u64) -> LevelLine {
    let passed = after.time.saturating_sub(before.time);
    match before.power {
        PowerState::Charging => LevelLine::Charged,
        PowerState::Cable => LevelLine::Rested,
        PowerState::Battery if passed > SHORT_REST && used < passed / 2 => LevelLine::Rested,
        PowerState::Battery => LevelLine::Used,
    }
}

/// Returns the level that `lines` show at `time`; `None` between them.
fn level_at(lines: &[Line], time: u64) -> Option<f32> {
    let mut pairs = lines.iter().flat_map(|line| line.points.windows(2));
    let pair = pairs.find(|pair| (pair[0].0..=pair[1].0).contains(&time))?;
    Some(level_between(pair[0], pair[1], time))
}

/// Returns the level at `time` on the straight line between two points.
fn level_between(first: (u64, f32), last: (u64, f32), time: u64) -> f32 {
    let share = part(time.saturating_sub(first.0), last.0.saturating_sub(first.0));
    first.1 + (last.1 - first.1) * share
}

/// Returns `seconds` as a part of `whole`, from 0.0 to 1.0.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "a month in seconds is exact as f64, and a pixel needs no more than f32"
)]
fn part(seconds: u64, whole: u64) -> f32 {
    (seconds as f64 / whole.max(1) as f64).min(1.0) as f32
}

/// Returns the seconds up to `along` (0.0 to 1.0) of `whole`.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the part is from 0 to 1 and a month in seconds is exact as f64"
)]
fn seconds_until(along: f32, whole: u64) -> u64 {
    (f64::from(along.clamp(0.0, 1.0)) * whole as f64) as u64
}

/// Returns the time of the day as "14:20".
fn clock_text(time: u64) -> String {
    let minutes = time % SECONDS_PER_DAY / 60;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;

    use super::*;
    use crate::battery_history::Load;

    /// Midnight before a Thursday.
    const START: u64 = 700 * SECONDS_PER_DAY;

    /// Returns a reading `hours` after the start.
    fn reading(hours: u64, percent: u8, power: PowerState, used: Option<u64>) -> Reading {
        Reading {
            time: START + hours * HOUR,
            percent,
            power,
            used: used.map(|used| used * HOUR),
            load: Load::default(),
        }
    }

    #[test]
    fn level_lines_tell_use_rest_and_charge_apart() {
        use PowerState::{Battery, Cable, Charging};

        let lines = level_lines(
            &[
                reading(0, 80, Battery, None),
                reading(2, 78, Battery, Some(2)),
                reading(4, 76, Battery, Some(2)),
                reading(14, 75, Charging, Some(1)),
                reading(15, 100, Cable, Some(1)),
                reading(16, 100, Battery, Some(1)),
                reading(17, 99, Battery, Some(1)),
            ],
            0,
        );

        let kinds: Vec<_> = lines
            .iter()
            .map(|line| (line.kind, line.points.len()))
            .collect();
        assert_eq!(
            kinds,
            [
                (LevelLine::Used, 3),
                (LevelLine::Rested, 2),
                (LevelLine::Charged, 2),
                (LevelLine::Rested, 2),
                (LevelLine::Used, 2),
            ]
        );
    }

    #[test]
    fn level_lines_leave_a_gap_where_nobody_measured() {
        let lines = level_lines(
            &[
                reading(0, 80, PowerState::Battery, None),
                reading(1, 79, PowerState::Battery, Some(1)),
                reading(9, 60, PowerState::Battery, None),
                reading(10, 59, PowerState::Battery, Some(1)),
            ],
            0,
        );

        assert_eq!(lines.len(), 2);
        assert_eq!(level_at(&lines, START + HOUR / 2), Some(79.5));
        assert_eq!(level_at(&lines, START + 5 * HOUR), None);
        assert_eq!(level_at(&lines, START + 10 * HOUR), Some(59.0));
    }

    #[test]
    fn level_lines_begin_at_the_start_of_the_chart() {
        let lines = level_lines(
            &[
                reading(0, 90, PowerState::Battery, None),
                reading(2, 88, PowerState::Battery, Some(2)),
                reading(6, 80, PowerState::Battery, Some(4)),
            ],
            START + 4 * HOUR,
        );

        assert_eq!(
            lines,
            [Line {
                kind: LevelLine::Used,
                points: vec![(START + 4 * HOUR, 84.0), (START + 6 * HOUR, 80.0)],
            }]
        );
    }

    #[test]
    fn time_names_fit_the_range_in_both_languages() {
        let english = Language::English.strings();
        let polish = Language::Polish.strings();
        let time = START + 6 * HOUR;

        for (range, in_english, in_polish) in [
            (BatteryRange::Day, "6:00", "6:00"),
            (BatteryRange::Week, "Thu", "czw."),
            (BatteryRange::Month, "2 Dec", "2 gru"),
        ] {
            assert_eq!(range.time_name(time, english), in_english);
            assert_eq!(range.time_name(time, polish), in_polish);
        }
    }

    /// Returns the past of a battery that has 60 % left and loses 10 points a day.
    fn draining(power: PowerState) -> BatteryPast {
        let readings = (0..=4).map(|day| Reading {
            power: if day == 4 { power } else { PowerState::Battery },
            ..reading(
                day * 24,
                100 - 10 * u8::try_from(day).unwrap(),
                power,
                Some(5),
            )
        });
        BatteryPast {
            device: crate::settings_store::DeviceKey::new(1, 2),
            now: START + 96 * HOUR,
            readings: readings.collect(),
        }
    }

    #[test]
    fn expected_line_goes_on_from_now_until_empty_or_the_end() {
        let past = draining(PowerState::Battery);

        assert_eq!(expected(&past, BatteryRange::Day), []);
        assert_eq!(
            expected(&past, BatteryRange::Week),
            [(past.now, 60.0), (past.now + 48 * HOUR, 40.0)]
        );
        assert_eq!(
            expected(&past, BatteryRange::Month),
            [(past.now, 60.0), (past.now + 144 * HOUR, 0.0)]
        );
    }

    #[test]
    fn nothing_is_expected_on_the_cable_or_of_an_old_level() {
        let charging = draining(PowerState::Charging);
        let mut old = draining(PowerState::Battery);
        old.now += HOUR;

        assert_eq!(expected(&charging, BatteryRange::Week), []);
        assert_eq!(expected(&old, BatteryRange::Week), []);
    }

    #[test]
    fn chart_keeps_room_ahead_also_without_a_forecast() {
        let strings = Language::English.strings();
        for (range, now) in [
            (BatteryRange::Day, "now: Some((1.0, "),
            (BatteryRange::Week, "now: Some((0.7777778, "),
            (BatteryRange::Month, "now: Some((0.8108108, "),
        ] {
            for past in [draining(PowerState::Battery), draining(PowerState::Cable)] {
                let chart = battery_chart(Some(&past), range, 20, strings);

                let text = format!("{chart:?}");
                assert!(text.contains(now), "{text}");
            }
        }
    }

    #[test]
    fn readout_tells_the_expected_level_ahead_of_now() {
        let strings = Language::English.strings();
        let past = draining(PowerState::Battery);
        let lines = level_lines(&past.readings, START);
        let line = expected(&past, BatteryRange::Month);
        let words = (strings.not_measured, strings.about_level);
        let read = |hours| {
            let time = past.now + hours * HOUR;
            level_text(&lines, &line, past.now, time, words)
        };

        assert_eq!(read(0), (Some(60.0), "60%".to_owned()));
        assert_eq!(read(24), (Some(50.0), "about 50%".to_owned()));
        assert_eq!(read(150), (None, String::new()));
        let before = level_text(&[], &[], past.now, START, words);
        assert_eq!(before, (None, "not measured".to_owned()));
    }

    #[test]
    fn battery_chart_without_readings_is_empty() {
        let strings = Language::English.strings();
        for past in [
            None,
            Some(BatteryPast {
                device: crate::settings_store::DeviceKey::new(1, 2),
                now: START,
                readings: Vec::new(),
            }),
        ] {
            let chart = battery_chart(past.as_ref(), BatteryRange::Week, 20, strings);

            assert!(format!("{chart:?}").contains("lines: []"));
        }
    }
}
