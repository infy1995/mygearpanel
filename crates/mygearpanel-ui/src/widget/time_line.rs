//! What is held when, one row per key: the time line of a macro.

use std::fmt;
use std::ops::Range;

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Point, Rect, Size};
use crate::theme::{Color, Space, TextRole, Theme};

/// Space above and below the text of a row, in DIPs.
const ROW_PADDING: f32 = 1.0;

/// Gap between rows, in DIPs.
const ROW_GAP: f32 = 4.0;

/// Gap between two bars that follow each other at once, in DIPs.
const BAR_GAP: f32 = 1.0;

/// The narrowest bar, in DIPs: a short press in a long time is still seen.
const BAR_MIN: f32 = 2.0;

/// The gap between the names and the time, as between the name of a setting and its
/// control.
const NAME_GAP: Space = Space::M;

/// The gap between the last row and the ends of the time below it.
const ENDS_GAP: Space = Space::Xs;

/// How much of the accent color is in the bars of the row for all other keys.
const OTHERS_SHARE: f32 = 0.55;

/// One stretch of time in which something is held.
#[derive(Clone, PartialEq)]
pub struct TimeBar {
    /// The index of its row.
    pub row: usize,
    /// From when to when, as parts of the whole time from 0.0 to 1.0.
    pub time: Range<f32>,
}

/// Without what is held and when: a macro is what the user typed.
impl fmt::Debug for TimeBar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimeBar").finish_non_exhaustive()
    }
}

/// A time line with a row for each key and a bar from where it goes down to where it
/// goes up.
///
/// It is always [`TimeLine::ROWS`] rows high, also while it is empty, so nothing
/// below it moves when it is filled. With more rows the last one stands for all
/// others ([`TimeLine::others`]). While a replay runs around it (see
/// [`Element::replay`]), a line moves through the time.
#[derive(Clone, PartialEq)]
pub struct TimeLine {
    names: Vec<String>,
    bars: Vec<TimeBar>,
    others: String,
    ends: Option<(String, String)>,
    at: Option<f32>,
    enabled: bool,
}

/// Without the keys.
impl fmt::Debug for TimeLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimeLine")
            .field("at", &self.at)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl TimeLine {
    /// How many rows are shown.
    pub const ROWS: usize = 5;

    /// Creates a time line with one row for each of `names`, from top to bottom, and
    /// `bars` in them. A bar without a row is not shown.
    #[must_use]
    pub const fn new(names: Vec<String>, bars: Vec<TimeBar>) -> Self {
        Self {
            names,
            bars,
            others: String::new(),
            ends: None,
            at: None,
            enabled: true,
        }
    }

    /// Returns the time line with the name of the last row when there are more keys
    /// than rows: what `name` makes of the number of those without a row of their
    /// own, e.g. "and 3 more".
    #[must_use]
    pub fn others(mut self, name: impl FnOnce(usize) -> String) -> Self {
        if self.names.len() > Self::ROWS {
            self.others = name(self.names.len() - Self::own_rows(self.names.len()));
        }
        self
    }

    /// Returns the time line with texts below its `start` and its `end`.
    #[must_use]
    pub fn ends(mut self, start: impl Into<String>, end: impl Into<String>) -> Self {
        self.ends = Some((start.into(), end.into()));
        self
    }

    /// Returns the time line with a line at `share` of the time, from 0.0 to 1.0.
    #[must_use]
    pub const fn at(mut self, share: f32) -> Self {
        self.at = Some(share);
        self
    }

    /// Returns the time line enabled (the default) or muted.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Returns how many of `count` keys have a row of their own.
    const fn own_rows(count: usize) -> usize {
        if count > Self::ROWS {
            Self::ROWS - 1
        } else {
            count
        }
    }

    /// Returns the name at row `index`.
    fn name(&self, index: usize) -> &str {
        if index < Self::own_rows(self.names.len()) {
            &self.names[index]
        } else {
            &self.others
        }
    }

    /// Returns the place of `bar` in a time line at `rect`; `None` if it has no row or
    /// no time.
    fn bar_rect(&self, bar: &TimeBar, places: &Places) -> Option<Rect> {
        if bar.row >= self.names.len() || bar.time.start.is_nan() || bar.time.end.is_nan() {
            return None;
        }
        let track = places.track(bar.row.min(Self::own_rows(self.names.len())));
        let start = bar.time.start.clamp(0.0, 1.0) * track.width;
        let end = bar.time.end.clamp(0.0, 1.0) * track.width;
        // One at the very end is moved to the left, so it is not cut off.
        let start = start.min(track.width - BAR_MIN).max(0.0);
        let width = (end - start - BAR_GAP).max(BAR_MIN).min(track.width);
        Some(Rect::new(track.x + start, track.y, width, track.height))
    }

    /// Returns the colors of the bars: in rows of their own and in the last one for
    /// all others.
    fn bar_colors(&self, theme: &Theme) -> (Color, Color) {
        let colors = &theme.colors;
        let own = if self.enabled {
            colors.accent
        } else {
            colors.text_muted
        };
        (own, colors.track.mix(own, OTHERS_SHARE))
    }
}

/// Where the parts of a [`TimeLine`] are.
struct Places {
    /// The names, down to the last row.
    names: Rect,
    /// The rows of the time.
    time: Rect,
    row_height: f32,
}

impl Places {
    fn new(rect: Rect, text: &mut dyn TextMeasure, theme: &Theme) -> Self {
        let row_height = row_height(text, theme);
        let height = rows_height(row_height);
        // In a narrow place the time keeps at least half of the width.
        let names = theme.metrics.row_label_width + theme.spacing.get(NAME_GAP);
        let names = names.min(rect.width / 2.0).max(0.0);
        let name_width = (names - theme.spacing.get(NAME_GAP)).max(0.0);
        Self {
            names: Rect::new(rect.x, rect.y, name_width, height),
            time: Rect::new(
                rect.x + names,
                rect.y,
                (rect.width - names).max(0.0),
                height,
            ),
            row_height,
        }
    }

    fn row(&self, index: usize, across: Rect) -> Rect {
        let index = f32::from(u8::try_from(index).unwrap_or(u8::MAX));
        let y = across.y + index * (self.row_height + ROW_GAP);
        Rect::new(across.x, y, across.width, self.row_height)
    }

    /// Returns the whole time of row `index`.
    fn track(&self, index: usize) -> Rect {
        self.row(index, self.time)
    }

    /// Returns the place of the name of row `index`.
    fn name(&self, index: usize) -> Rect {
        self.row(index, self.names)
    }
}

impl<Msg> From<TimeLine> for Element<Msg> {
    fn from(line: TimeLine) -> Self {
        Self::leaf(line)
    }
}

impl Draw for TimeLine {
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        // The ends have their place while there are none.
        let ends = theme.spacing.get(ENDS_GAP) + line_height(text, theme);
        let width = available.width.min(theme.metrics.content_max_width);
        Size::new(width, rows_height(row_height(text, theme)) + ends)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let colors = &theme.colors;
        let radius = theme.radii.small;
        let places = Places::new(rect, canvas, theme);
        let own_rows = Self::own_rows(self.names.len());
        for index in 0..Self::ROWS {
            canvas.fill_rect(places.track(index), radius, Fill::Solid(colors.control));
        }
        let name_color = if self.enabled {
            colors.text
        } else {
            colors.text_muted
        };
        for index in 0..self.names.len().min(Self::ROWS) {
            let color = if index < own_rows {
                name_color
            } else {
                colors.text_muted
            };
            let style = style(color, theme).aligned(TextAlign::End);
            canvas.text_trimmed(self.name(index), places.name(index), &style);
        }
        let (own, others) = self.bar_colors(theme);
        for bar in &self.bars {
            if let Some(place) = self.bar_rect(bar, &places) {
                let color = if bar.row < own_rows { own } else { others };
                // A narrow one would be all corners.
                let radius = radius.min(place.width / 2.0);
                canvas.fill_rect(place, radius, Fill::Solid(color));
            }
        }
        let time = places.time;
        if let Some((start, end)) = &self.ends {
            let y = time.bottom() + theme.spacing.get(ENDS_GAP);
            let below = Rect::new(time.x, y, time.width, line_height(canvas, theme));
            let style = style(colors.text_muted, theme);
            let half = below.width / 2.0;
            let left = Rect::new(below.x, below.y, half, below.height);
            let right = Rect::new(below.x + half, below.y, half, below.height);
            canvas.text_trimmed(start, left, &style);
            canvas.text_trimmed(end, right, &style.aligned(TextAlign::End));
        }
        if let Some(at) = self.at.filter(|at| !at.is_nan()) {
            let width = theme.metrics.focus_width;
            let x = time.x + at.clamp(0.0, 1.0) * (time.width - width) + width / 2.0;
            canvas.line(
                Point::new(x, time.y),
                Point::new(x, time.bottom()),
                Stroke::solid(colors.text, width),
            );
        }
    }

    fn show_replay(&mut self, at: Option<f32>) {
        self.at = at;
    }
}

/// Returns how every text looks, in `color`.
fn style(color: Color, theme: &Theme) -> TextStyle {
    TextStyle {
        color,
        ..theme.text_style(TextRole::Caption)
    }
}

fn line_height(text: &mut dyn TextMeasure, theme: &Theme) -> f32 {
    let style = theme.text_style(TextRole::Caption);
    text.measure_text("A", &style, f32::INFINITY).height
}

fn row_height(text: &mut dyn TextMeasure, theme: &Theme) -> f32 {
    line_height(text, theme) + 2.0 * ROW_PADDING
}

/// Returns the height of all rows, each `row` high.
fn rows_height(row: f32) -> f32 {
    let rows = f32::from(u8::try_from(TimeLine::ROWS).unwrap_or(u8::MAX));
    rows * (row + ROW_GAP) - ROW_GAP
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{measure, render};
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};

    /// The names take 160 DIPs and their gap 12, the time the other 200.
    const WIDTH: f32 = 372.0;

    /// Returns a time line with a row for each of `names` and a bar for each of
    /// `bars`, its row and its time.
    fn line(names: &[&str], bars: &[(usize, f32, f32)]) -> TimeLine {
        let names = names.iter().map(|&name| name.to_owned()).collect();
        let bars = bars.iter().map(|&(row, start, end)| TimeBar {
            row,
            time: start..end,
        });
        TimeLine::new(names, bars.collect()).others(|count| format!("and {count} more"))
    }

    fn painted(line: TimeLine) -> RecordingCanvas {
        render::<()>(line, Size::new(WIDTH, 200.0), None).1
    }

    fn rects(line: TimeLine) -> Vec<Rect> {
        let canvas = painted(line);
        let rects = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect { rect, .. } => Some(*rect),
            _ => None,
        });
        rects.collect()
    }

    /// Returns the painted bars, without the tracks below them.
    fn bars(line: TimeLine) -> Vec<Rect> {
        rects(line).split_off(TimeLine::ROWS)
    }

    /// Returns the bars of one row as where they start and how wide they are.
    fn across(bars: &[(usize, f32, f32)]) -> Vec<(f32, f32)> {
        let bars = self::bars(line(&["A"], bars));
        bars.iter().map(|bar| (bar.x - 172.0, bar.width)).collect()
    }

    #[test]
    fn time_line_draws_overlapping_keys_in_rows_of_their_own() {
        let line = line(&["Ctrl", "C"], &[(0, 0.0, 0.5), (1, 0.25, 0.4)]);
        let tracks = rects(line.clone());

        let bars = bars(line.clone());

        assert_eq!((bars[0].x, bars[0].width), (172.0, 99.0));
        assert_eq!((bars[1].x, bars[1].width), (222.0, 29.0));
        assert_eq!((bars[0].y, bars[1].y), (tracks[0].y, tracks[1].y));
        assert_eq!(painted(line).texts(), ["Ctrl", "C"]);
    }

    #[test]
    fn time_line_draws_a_key_pressed_twice_as_two_bars_of_one_row() {
        assert_eq!(
            across(&[(0, 0.0, 0.5), (0, 0.5, 1.0)]),
            [(0.0, 99.0), (100.0, 99.0)]
        );
    }

    #[test]
    fn time_line_shows_a_press_without_a_length_and_none_without_a_number() {
        let bars = across(&[(0, 0.0, 0.0), (0, 1.0, 1.0), (0, f32::NAN, 1.0)]);

        assert_eq!(bars, [(0.0, 2.0), (198.0, 2.0)]);
        assert_eq!(across(&[(1, 0.0, 1.0)]), [], "it has no row");
    }

    #[test]
    fn time_line_keeps_200_presses_inside_the_time() {
        let presses = (0_u8..200).map(|index| {
            let start = f32::from(index) / 200.0;
            (0, start, start + 0.0025)
        });

        let bars = across(&presses.collect::<Vec<_>>());

        assert_eq!(bars.len(), 200);
        assert!(
            bars.iter()
                .all(|&(x, width)| x >= 0.0 && x + width <= 200.0)
        );
    }

    #[test]
    fn time_line_puts_what_has_no_row_into_the_last_one() {
        let five = ["1", "2", "3", "4", "5"];
        let seven = ["1", "2", "3", "4", "5", "6", "7"];
        let presses = [(4, 0.0, 0.5), (6, 0.5, 1.0)];

        assert_eq!(painted(line(&five, &[])).texts(), five);
        let full = line(&seven, &presses);
        assert_eq!(
            painted(full.clone()).texts(),
            ["1", "2", "3", "4", "and 3 more"]
        );
        let last = rects(full.clone())[TimeLine::ROWS - 1].y;
        assert!(bars(full).iter().all(|bar| (bar.y - last).abs() < 0.01));
    }

    #[test]
    fn time_line_is_as_high_empty_as_full() {
        let height = |line: TimeLine| measure(&Element::<()>::from(line)).height;
        let empty = height(TimeLine::new(Vec::new(), Vec::new()));

        assert!(empty > 0.0);
        assert_eq!(height(line(&["A"], &[]).ends("0", "1 s")), empty);
        assert_eq!(height(line(&["A"; 9], &[(8, 0.0, 1.0)]).at(0.5)), empty);
        assert_eq!(rects(line(&[], &[])).len(), TimeLine::ROWS);
    }

    #[test]
    fn time_line_says_how_long_it_is_below_the_time() {
        let canvas = painted(line(&["A"], &[]).ends("0", "0.57 s"));

        assert_eq!(canvas.texts(), ["A", "0", "0.57 s"]);
    }

    #[test]
    fn time_line_moves_its_line_with_the_replay() {
        let x = |line: TimeLine| {
            let canvas = painted(line);
            canvas.calls().iter().find_map(|call| match call {
                DrawCall::Line { from, .. } => Some(from.x),
                _ => None,
            })
        };
        let mut line = line(&["A"], &[(0, 0.0, 1.0)]);
        assert_eq!(x(line.clone()), None);

        line.show_replay(Some(0.0));
        assert_eq!(x(line.clone()), Some(173.0));
        line.show_replay(Some(1.0));
        assert_eq!(x(line.clone()), Some(371.0));
        line.show_replay(None);

        assert_eq!(x(line), None);
    }

    #[test]
    fn time_line_debug_output_shows_no_keys() {
        let line = line(&["Secret"], &[(0, 0.125, 1.0)]);

        let text = format!("{line:?} {:?}", line.bars);

        assert!(
            !text.contains("Secret") && !text.contains("0.125"),
            "{text}"
        );
    }
}
