//! Which time the chart of a battery shows: one of the usual ranges, which end
//! now, or the one the user moved and zoomed to.
//!
//! All times are by the local clock, in seconds since 1970, as [`BatteryPast`]
//! has them.

use mygearpanel_ui::Zoom;
use mygearpanel_ui::element::Adjust;

use crate::battery_chart::{BatteryRange, expected_end};
use crate::devices::BatteryPast;

/// The shortest time the chart can show.
const SHORTEST: u64 = 6 * 3600;

/// What one notch of the wheel leaves of the time shown.
const ZOOM_STEP: f64 = 0.8;

/// How far the mouse must go, as a part of the chart, before it moves the chart: a
/// hand that clicks shakes a little.
const SHAKE: f32 = 0.01;

/// A time the chart shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    pub start: u64,
    pub seconds: u64,
}

impl Span {
    pub(crate) const fn end(self) -> u64 {
        self.start.saturating_add(self.seconds)
    }
}

/// How far the chart can go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bounds {
    now: u64,
    start: u64,
    end: u64,
}

impl Bounds {
    /// Returns the bounds for `past`: from its first reading to the end of what is
    /// expected. The usual `range` is always inside, so the chart does not jump when
    /// it is touched.
    pub(crate) fn of(past: &BatteryPast, range: BatteryRange) -> Self {
        let usual = range.span(past.now);
        let first = past.readings.first().map(|reading| reading.time);
        Self {
            now: past.now,
            start: first.map_or(usual.start, |first| first.min(usual.start)),
            end: expected_end(past).map_or(usual.end(), |end| end.max(usual.end())),
        }
    }
}

/// What the user does to the chart to see another time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    /// The chart is moved with a key, or the mouse lets go of it.
    Move(Adjust),
    /// The mouse holds the chart at this place along it (0.0 to 1.0).
    Drag(f32),
    /// The chart goes back to where the mouse took it.
    Drop,
    /// The user comes closer to a place on the chart, or goes away from it.
    Zoom(Zoom),
}

/// What the chart of a battery shows, and where the mouse holds it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BatteryView {
    range: BatteryRange,
    /// The time the user went to; `None` for the usual one, which goes on with now.
    moved: Option<Span>,
    held: Option<Held>,
}

/// The chart in the hand of the user.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    /// What was shown when it was taken.
    before: Option<Span>,
    span: Span,
    /// Where along the chart the mouse holds it.
    at: f32,
    is_moving: bool,
}

impl BatteryView {
    /// Shows `range` up to now.
    #[must_use]
    pub const fn new(range: BatteryRange) -> Self {
        Self {
            range,
            moved: None,
            held: None,
        }
    }

    /// Returns the range chosen last.
    #[must_use]
    pub const fn range(self) -> BatteryRange {
        self.range
    }

    /// Returns whether it shows another time than the usual one.
    #[must_use]
    pub const fn is_moved(self) -> bool {
        self.moved.is_some()
    }

    /// Returns the time shown.
    pub(crate) fn span(self, now: u64) -> Span {
        self.moved.unwrap_or_else(|| self.range.span(now))
    }

    /// Does what `look` asks for.
    pub(crate) fn look(&mut self, bounds: Bounds, look: Look) {
        match look {
            Look::Move(adjust) => self.adjust(bounds, adjust),
            Look::Drag(at) => self.drag(bounds, at),
            Look::Drop => self.drop_drag(),
            Look::Zoom(zoom) => self.zoom(bounds, zoom),
        }
    }

    /// Moves the chart with the mouse, which is at `at` (0.0 to 1.0) along it. The
    /// first call takes hold of it.
    fn drag(&mut self, bounds: Bounds, at: f32) {
        let mut held = self.held.unwrap_or(Held {
            before: self.moved,
            span: self.span(bounds.now),
            at,
            is_moving: false,
        });
        let distance = at - held.at;
        if !held.is_moving && distance.abs() > SHAKE {
            held.is_moving = true;
            held.at += SHAKE.copysign(distance);
        }
        self.held = Some(held);
        if held.is_moving {
            let span = moved_by(held.span, f64::from(held.at - at));
            let span = kept(span, held.span, bounds);
            self.moved = if span == held.span {
                held.before
            } else {
                Some(span)
            };
        }
    }

    /// Lets go of the chart, which goes back to where it was taken.
    fn drop_drag(&mut self) {
        if let Some(held) = self.held.take() {
            self.moved = held.before;
        }
    }

    /// Moves the chart as a key or the end of a drag asks.
    fn adjust(&mut self, bounds: Bounds, adjust: Adjust) {
        let span = self.span(bounds.now);
        match adjust {
            Adjust::To(at) => {
                self.drag(bounds, at);
                self.held = None;
            }
            Adjust::Step(steps) => self.go(bounds, moved_by(span, f64::from(steps) / 10.0)),
            Adjust::Page(pages) => self.go(bounds, moved_by(span, f64::from(pages))),
            Adjust::First => self.go(
                bounds,
                Span {
                    start: bounds.start,
                    ..span
                },
            ),
            Adjust::Last => self.moved = None,
        }
    }

    /// Comes closer to a place on the chart or goes away from it.
    fn zoom(&mut self, bounds: Bounds, zoom: Zoom) {
        let span = self.span(bounds.now);
        let longest = (bounds.end - bounds.start).max(span.seconds);
        let wanted = part_of(span.seconds, ZOOM_STEP.powf(zoom.notches.into()));
        let seconds = wanted.clamp(SHORTEST.min(span.seconds), longest);
        let at = f64::from(zoom.at);
        let place = span.start.saturating_add(part_of(span.seconds, at));
        let start = place.saturating_sub(part_of(seconds, at));
        self.go(bounds, Span { start, seconds });
    }

    fn go(&mut self, bounds: Bounds, wanted: Span) {
        let shown = self.span(bounds.now);
        let span = kept(wanted, shown, bounds);
        if span != shown {
            let usual = self.range.span(bounds.now);
            self.moved = (span != usual).then_some(span);
        }
    }
}

/// Returns `span` pushed into `bounds`. What is `shown` now counts as inside: the
/// bounds get narrower when the cable is plugged in or old readings go, and the chart
/// must not jump then.
fn kept(span: Span, shown: Span, bounds: Bounds) -> Span {
    let first = bounds.start.min(shown.start);
    let end = bounds.end.max(shown.end());
    let seconds = span.seconds.min(end - first);
    Span {
        start: span.start.clamp(first, end - seconds),
        seconds,
    }
}

/// Returns `span` later by `parts` of its length, or earlier if that is negative.
fn moved_by(span: Span, parts: f64) -> Span {
    let seconds = part_of(span.seconds, parts.abs());
    let start = if parts < 0.0 {
        span.start.saturating_sub(seconds)
    } else {
        span.start.saturating_add(seconds)
    };
    Span { start, ..span }
}

/// Returns `part` of `seconds`; the part is not negative.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "months in seconds are exact as f64, and converting a float saturates"
)]
fn part_of(seconds: u64, part: f64) -> u64 {
    (seconds as f64 * part).round() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery_history::{Load, PowerState, Reading};
    use crate::calendar::SECONDS_PER_DAY as DAY;
    use crate::settings_store::DeviceKey;

    const NOW: u64 = 20_000 * DAY;
    const HOUR: u64 = 3600;

    /// Returns the past of a battery that lost `points` a day for `days` days and has
    /// 60 % left.
    fn past(days: u64, points: u8, power: PowerState) -> BatteryPast {
        let readings = (0..=days).rev().map(|ago| Reading {
            time: NOW - ago * DAY,
            percent: 60 + points * u8::try_from(ago.min(4)).unwrap(),
            power: if ago == 0 { power } else { PowerState::Battery },
            used: Some(5 * HOUR),
            load: Load::default(),
        });
        BatteryPast {
            device: DeviceKey::new(1, 2),
            now: NOW,
            readings: readings.collect(),
        }
    }

    /// Returns the bounds of a history of 40 days in which nothing drains.
    fn wide() -> Bounds {
        Bounds::of(&past(40, 0, PowerState::Battery), BatteryRange::Week)
    }

    fn week() -> BatteryView {
        BatteryView::new(BatteryRange::Week)
    }

    fn zoom(notches: f32, at: f32) -> Zoom {
        Zoom { notches, at }
    }

    #[test]
    fn drag_moves_the_time_under_the_mouse() {
        let mut view = week();
        let before = view.span(NOW);

        for at in [0.2, 0.3, 0.71] {
            view.drag(wide(), at);
        }

        // Half of the nine days shown, without the first bit.
        let span = view.span(NOW);
        assert_eq!(span.seconds, before.seconds);
        let back = before.start - span.start;
        assert!(back.abs_diff(9 * DAY / 2) < 60, "{back}");
        view.adjust(wide(), Adjust::To(0.71));
        assert_eq!(view.span(NOW), span);
        assert!(view.is_moved() && view.held.is_none());
    }

    #[test]
    fn click_with_a_shaking_hand_changes_nothing() {
        for ats in [&[0.5][..], &[0.5, 0.505, 0.495]] {
            let mut view = week();
            for &at in ats {
                view.drag(wide(), at);
            }
            view.adjust(wide(), Adjust::To(0.509));

            assert_eq!(view, week());
        }
    }

    #[test]
    fn drag_back_to_its_start_shows_the_usual_time_again() {
        let mut view = week();
        for at in [0.5, 0.8, 0.51] {
            view.drag(wide(), at);
        }

        assert!(!view.is_moved());
    }

    #[test]
    fn way_back_to_the_usual_time_ends_there() {
        let mut view = week();
        view.adjust(wide(), Adjust::Step(-1));
        view.adjust(wide(), Adjust::Step(1));
        assert_eq!(view, week());

        // All there is of a short history is the usual time.
        let bounds = Bounds::of(&past(2, 0, PowerState::Battery), view.range);
        view.zoom(bounds, zoom(3.0, 0.5));
        assert!(view.is_moved());
        view.zoom(bounds, zoom(-9.0, 0.5));
        assert_eq!(view, week());
    }

    #[test]
    fn dropped_drag_goes_back() {
        let mut view = week();
        view.adjust(wide(), Adjust::Page(-1));
        let before = view;

        view.drag(wide(), 0.1);
        view.drag(wide(), 0.9);
        assert_ne!(view.span(NOW), before.span(NOW));
        view.drop_drag();

        assert_eq!(view, before);
    }

    #[test]
    fn zoom_keeps_the_time_under_the_mouse() {
        let mut view = week();
        view.adjust(wide(), Adjust::Page(-2));
        let span = view.span(NOW);

        view.zoom(wide(), zoom(2.0, 0.25));

        let closer = view.span(NOW);
        assert_eq!(closer.seconds, 497_664);
        let place = |span: Span| span.start + span.seconds / 4;
        assert!(place(closer).abs_diff(place(span)) < 2);
        view.zoom(wide(), zoom(-2.0, 0.25));
        assert!(view.span(NOW).start.abs_diff(span.start) < 2);
    }

    #[test]
    fn zoom_stops_at_six_hours_and_at_all_there_is() {
        let mut view = week();
        view.zoom(wide(), zoom(50.0, 0.5));
        assert_eq!(view.span(NOW).seconds, 6 * HOUR);

        view.zoom(wide(), zoom(-50.0, 0.5));
        let all = Span {
            start: NOW - 40 * DAY,
            seconds: 42 * DAY,
        };
        assert_eq!(view.span(NOW), all);
        let at_limit = view;
        view.zoom(wide(), zoom(-1.0, 0.5));
        assert_eq!(view, at_limit);
    }

    #[test]
    fn view_stays_between_the_first_reading_and_the_forecast() {
        let mut view = week();
        view.adjust(wide(), Adjust::Page(-20));
        assert_eq!(view.span(NOW).start, NOW - 40 * DAY);
        let first = view;
        view.adjust(wide(), Adjust::First);
        assert_eq!(view, first);

        // It has 60 % and loses 10 points a day.
        let draining = past(4, 10, PowerState::Battery);
        let bounds = Bounds::of(&draining, BatteryRange::Week);
        view.adjust(bounds, Adjust::Page(20));
        assert_eq!(view.span(NOW).end(), NOW + 6 * DAY);
    }

    #[test]
    fn forecast_is_followed_for_at_most_30_days() {
        let slow = past(10, 2, PowerState::Battery);
        assert_eq!(expected_end(&slow), Some(NOW + 30 * DAY));

        let bounds = Bounds::of(&slow, BatteryRange::Day);

        assert_eq!((bounds.start, bounds.end), (NOW - 10 * DAY, NOW + 30 * DAY));
    }

    #[test]
    fn usual_view_does_not_jump_with_a_short_history() {
        for range in BatteryRange::ALL {
            let mut empty = past(0, 0, PowerState::Battery);
            let single = Bounds::of(&empty, range);
            empty.readings.clear();
            for bounds in [single, Bounds::of(&empty, range)] {
                let mut view = BatteryView::new(range);
                let usual = view;

                view.zoom(bounds, zoom(-1.0, 0.3));
                view.adjust(bounds, Adjust::Step(-1));
                view.adjust(bounds, Adjust::Page(1));

                assert_eq!(view, usual);
            }
        }
    }

    #[test]
    fn cable_during_a_wide_view_changes_nothing() {
        let draining = past(4, 10, PowerState::Battery);
        let mut view = week();
        view.zoom(Bounds::of(&draining, view.range), zoom(-50.0, 0.5));
        let wide = view;
        assert_eq!(view.span(NOW).seconds, 13 * DAY);

        // Nothing is expected any more.
        let bounds = Bounds::of(&past(4, 10, PowerState::Charging), view.range);
        view.zoom(bounds, zoom(-1.0, 0.5));
        view.adjust(bounds, Adjust::Step(1));
        view.drag(bounds, 0.5);
        view.adjust(bounds, Adjust::To(0.9));

        assert_eq!(view, wide);
    }

    #[test]
    fn old_moved_view_does_not_jump_when_touched() {
        let mut view = week();
        view.adjust(wide(), Adjust::First);
        let shown = view.span(NOW);
        // Its first days are gone from the history.
        let shorter = Bounds::of(&past(35, 0, PowerState::Battery), view.range);

        view.adjust(shorter, Adjust::Step(-1));
        assert_eq!(view.span(NOW), shown);
        view.adjust(shorter, Adjust::Step(1));
        assert_eq!(view.span(NOW).start, shown.start + 9 * DAY / 10);
    }

    #[test]
    fn keys_move_by_a_tenth_and_by_all_that_is_shown() {
        for (adjust, days) in [
            (Adjust::Step(-1), 0.9),
            (Adjust::Step(-3), 2.7),
            (Adjust::Page(-1), 9.0),
        ] {
            let mut view = week();
            view.adjust(wide(), adjust);

            let back = week().span(NOW).start - view.span(NOW).start;
            assert_eq!(back, part_of(DAY, days));
        }
    }

    #[test]
    fn usual_view_goes_on_with_the_time_and_a_moved_one_does_not() {
        let mut view = week();
        assert_eq!(view.span(NOW + DAY).start, view.span(NOW).start + DAY);

        view.adjust(wide(), Adjust::Step(-1));
        assert_eq!(view.span(NOW + DAY), view.span(NOW));

        view.adjust(wide(), Adjust::Last);
        assert_eq!(view, week());
    }
}
