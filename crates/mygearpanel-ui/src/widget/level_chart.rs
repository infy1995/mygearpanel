//! A chart of a level from 0 to 100 % over time, such as that of a battery.

use std::fmt;
use std::rc::Rc;

use crate::canvas::{Canvas, Dash, Fill, LinearGradient, Stroke, TextAlign, TextMeasure};
use crate::element::{Draw, Element, Length, State};
use crate::geometry::{Point, Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{Color, Glyph, TextRole, Theme};

/// The width beside the plot for the levels.
const LEVELS_WIDTH: f32 = 32.0;

/// The height below the plot for the times.
const TIMES_HEIGHT: f32 = 24.0;

/// Room above the plot, so a line at 100 % and its dot are not cut off.
const TOP: f32 = 8.0;

const LINE_WIDTH: f32 = 2.0;
const DOT_RADIUS: f32 = 4.0;
const BOLT_SIZE: f32 = 12.0;

/// How strong the color of an area is at 100 %; it fades out towards 0 %.
const AREA_ALPHA: u8 = 0x66;

/// The space between the names of two times.
const TIMES_GAP: f32 = 8.0;

/// The space around the text of the readout, and between it and its line.
const READOUT_PADDING: f32 = 8.0;

/// What the device did along a line of a [`LevelChart`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelLine {
    /// It was in use.
    Used,
    /// It was charged.
    Charged,
    /// It was not in use most of the time.
    Rested,
}

/// A place on a [`LevelChart`]: how far along the time (0.0 to 1.0) and the
/// level in percent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelPoint {
    /// From 0.0, the left end, to 1.0.
    pub along: f32,
    /// From 0.0 to 100.0.
    pub level: f32,
}

/// What a [`LevelChart`] tells about the time under the mouse.
#[derive(Debug, Clone, PartialEq)]
pub struct Readout {
    /// The level then; `None` if it is not known.
    pub level: Option<f32>,
    /// The time and the level in words.
    pub text: String,
}

/// Returns the [`Readout`] for a time from 0.0 to 1.0.
type ReadAt = Rc<dyn Fn(f32) -> Readout>;

/// A chart of a level over time that takes the full width of its parent.
///
/// The line in use has the accent color and an area below it, and is red below the
/// low level. A charge is green with a bolt. A time without use is thin, grey and
/// without an area. What is expected is a dashed grey line.
/// Between two lines nothing is drawn: nobody knows the level there.
#[derive(Clone)]
pub struct LevelChart {
    lines: Vec<(LevelLine, Vec<LevelPoint>)>,
    times: Vec<(f32, String)>,
    now: Option<(f32, String)>,
    expected: Vec<LevelPoint>,
    low: Option<(f32, String)>,
    read_at: Option<ReadAt>,
    /// See [`LevelChart::spoken`].
    spoken: Option<Rc<dyn Fn() -> String>>,
}

impl LevelChart {
    /// Creates a chart without lines.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            lines: Vec::new(),
            times: Vec::new(),
            now: None,
            expected: Vec::new(),
            low: None,
            read_at: None,
            spoken: None,
        }
    }

    /// Adds a line through `points`, from left to right.
    #[must_use]
    pub fn line(mut self, line: LevelLine, points: Vec<LevelPoint>) -> Self {
        self.lines.push((line, points));
        self
    }

    /// Adds a dashed line through `points`, from now to the right: how the level is
    /// expected to go on.
    #[must_use]
    pub fn expected(mut self, points: Vec<LevelPoint>) -> Self {
        self.expected = points;
        self
    }

    /// Puts now, called `name`, at `along` (0.0 to 1.0). Its name is always there, and
    /// a level that reaches it gets a dot. Without it the chart shows another time.
    #[must_use]
    pub fn now(mut self, along: f32, name: impl Into<String>) -> Self {
        self.now = Some((along, name.into()));
        self
    }

    /// Names the time `along` (0.0 to 1.0) below the chart. A name with no room
    /// beside now or the one after it is left out.
    #[must_use]
    pub fn time(mut self, along: f32, name: impl Into<String>) -> Self {
        self.times.push((along, name.into()));
        self
    }

    /// Marks the level from which down it is low, called `name`.
    #[must_use]
    pub fn low(mut self, percent: u8, name: impl Into<String>) -> Self {
        self.low = Some((f32::from(percent), name.into()));
        self
    }

    /// Tells what the chart shows as the words that `spoken` returns, asked only when
    /// somebody wants to hear them.
    #[must_use]
    pub fn spoken(mut self, spoken: impl Fn() -> String + 'static) -> Self {
        self.spoken = Some(Rc::new(spoken));
        self
    }

    /// Shows what `read_at` returns for the time under the mouse (0.0 to 1.0).
    #[must_use]
    pub fn on_hover(mut self, read_at: impl Fn(f32) -> Readout + 'static) -> Self {
        self.read_at = Some(Rc::new(read_at));
        self
    }

    fn paint_levels(&self, plot: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        let colors = &theme.colors;
        for level in [0.0, 50.0, 100.0] {
            let y = y_of(level, plot);
            let stroke = Stroke::solid(colors.line, theme.metrics.border_width);
            canvas.line(Point::new(plot.x, y), Point::new(plot.right(), y), stroke);
        }
        // No name for 0: the low level is close to it and says more.
        for (level, color) in [(50.0, colors.text_muted), (100.0, colors.text_muted)]
            .into_iter()
            .chain(self.low.iter().map(|(level, _)| (*level, colors.danger)))
        {
            let mut style = theme.text_style(TextRole::Caption).aligned(TextAlign::End);
            style.color = color;
            let text = format!("{level:.0}");
            let height = canvas.measure_text(&text, &style, f32::INFINITY).height;
            let rect = Rect::new(
                plot.x - LEVELS_WIDTH,
                y_of(level, plot) - height / 2.0,
                LEVELS_WIDTH - TIMES_GAP,
                height,
            );
            canvas.text(&text, rect, &style);
        }
    }

    fn paint_low(&self, plot: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        let Some((level, name)) = &self.low else {
            return;
        };
        let y = y_of(*level, plot);
        let stroke = Stroke::solid(theme.colors.danger, theme.metrics.border_width);
        let stroke = stroke.dashed(Dash { on: 4.0, off: 4.0 });
        canvas.line(Point::new(plot.x, y), Point::new(plot.right(), y), stroke);
        let mut style = theme.text_style(TextRole::Caption);
        style.color = theme.colors.text_muted;
        let size = canvas.measure_text(name, &style, f32::INFINITY);
        let rect = Rect::new(plot.x + 4.0, y - size.height - 1.0, size.width, size.height);
        canvas.text(name, rect, &style);
    }

    fn paint_times(&self, plot: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        let style = theme.text_style(TextRole::Caption);
        // Where a name was written, with the space around it.
        let mut taken: Vec<(f32, f32)> = Vec::new();
        for (along, name) in self.now.iter().chain(self.times.iter().rev()) {
            let x = x_of(*along, plot);
            let size = canvas.measure_text(name, &style, f32::INFINITY);
            let left = (x - size.width / 2.0).min(plot.right() - size.width);
            let right = left + size.width;
            let is_free = |&(from, to): &(f32, f32)| right <= from || left >= to;
            if left < plot.x - LEVELS_WIDTH || !taken.iter().all(is_free) {
                continue;
            }
            taken.push((left - TIMES_GAP, right + TIMES_GAP));
            let y = plot.bottom() + TIMES_HEIGHT - size.height;
            canvas.text(name, Rect::new(left, y, size.width, size.height), &style);
            let stroke = Stroke::solid(theme.colors.line, theme.metrics.border_width);
            let end = Point::new(x, plot.bottom() + 4.0);
            canvas.line(Point::new(x, plot.bottom()), end, stroke);
        }
    }

    fn paint_expected(&self, plot: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        if self.expected.is_empty() {
            return;
        }
        let points: Vec<Point> = self
            .expected
            .iter()
            .map(|&point| place(point, plot))
            .collect();
        let stroke = Stroke::solid(theme.colors.text_muted, LINE_WIDTH);
        canvas.polyline(&points, stroke.dashed(Dash { on: 4.0, off: 4.0 }));
    }

    fn paint_line(
        &self,
        line: LevelLine,
        points: &[LevelPoint],
        plot: Rect,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let colors = &theme.colors;
        let (color, width) = match line {
            LevelLine::Used => (colors.accent, LINE_WIDTH),
            LevelLine::Charged => (colors.success, LINE_WIDTH),
            LevelLine::Rested => (colors.mark_quiet, theme.metrics.border_width),
        };
        let low = self.low.as_ref().map(|(level, _)| *level);
        let low = low.filter(|_| line == LevelLine::Used);
        for (is_low, part) in split_at(points, low) {
            let color = if is_low { colors.danger } else { color };
            let part: Vec<Point> = part.iter().map(|&point| place(point, plot)).collect();
            // Without an area a rested line is told from a used one at a glance.
            if line != LevelLine::Rested {
                let fading = LinearGradient {
                    start: Point::new(plot.x, plot.y),
                    end: Point::new(plot.x, plot.bottom()),
                    from: color.with_alpha(AREA_ALPHA),
                    to: color.with_alpha(0),
                };
                canvas.fill_area(&part, plot.bottom(), Fill::Gradient(fading));
            }
            canvas.polyline(&part, Stroke::solid(color, width).rounded());
        }
        if line == LevelLine::Charged
            && let (Some(first), Some(last)) = (points.first(), points.last())
        {
            let middle = x_of(first.along.midpoint(last.along), plot);
            let half = BOLT_SIZE / 2.0;
            let left = (middle - half).min(plot.right() - BOLT_SIZE).max(plot.x);
            let bolt = Rect::new(left, plot.bottom() - BOLT_SIZE - 4.0, BOLT_SIZE, BOLT_SIZE);
            canvas.icon(Glyph::CHARGING, bolt, BOLT_SIZE, colors.success);
        }
    }

    /// Marks the newest level, if it is still so now.
    fn paint_end(&self, plot: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        let Some((line, points)) = self.lines.last() else {
            return;
        };
        let Some(&(now, _)) = self.now.as_ref() else {
            return;
        };
        let Some(&last) = points.last().filter(|point| point.along >= now) else {
            return;
        };
        let is_low = self.low.as_ref().is_some_and(|(low, _)| last.level <= *low);
        let color = match line {
            LevelLine::Charged => theme.colors.success,
            _ if is_low => theme.colors.danger,
            LevelLine::Used => theme.colors.accent,
            LevelLine::Rested => theme.colors.mark_quiet,
        };
        paint_dot(place(last, plot), color, canvas, theme);
    }

    fn paint_readout(&self, plot: Rect, x: f32, canvas: &mut dyn Canvas, theme: &Theme) {
        let Some(read_at) = &self.read_at else {
            return;
        };
        let x = x.clamp(plot.x, plot.right());
        let along = (x - plot.x) / plot.width.max(1.0);
        let readout = read_at(along);
        let colors = &theme.colors;
        let stroke = Stroke::solid(colors.text_muted, theme.metrics.border_width);
        canvas.line(Point::new(x, plot.y), Point::new(x, plot.bottom()), stroke);
        if let Some(level) = readout.level {
            let point = place(LevelPoint { along, level }, plot);
            paint_dot(point, colors.text, canvas, theme);
        }
        let mut style = theme.text_style(TextRole::Caption);
        style.color = colors.text;
        let text = canvas.measure_text(&readout.text, &style, f32::INFINITY);
        let width = text.width + 2.0 * READOUT_PADDING;
        let right = x + READOUT_PADDING;
        let left = if right + width > plot.right() {
            x - READOUT_PADDING - width
        } else {
            right
        };
        // Away from the line of the level, which it would cover.
        let height = text.height + READOUT_PADDING;
        let is_high = readout.level.is_some_and(|level| level > 60.0);
        let top = if is_high {
            plot.bottom() - height - READOUT_PADDING
        } else {
            plot.y
        };
        let bubble = Rect::new(left.max(plot.x), top, width, height);
        canvas.fill_rect(bubble, theme.radii.small, Fill::Solid(colors.control));
        canvas.text(
            &readout.text,
            bubble.inset(READOUT_PADDING, READOUT_PADDING / 2.0),
            &style,
        );
    }
}

impl Default for LevelChart {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for LevelChart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LevelChart")
            .field("lines", &self.lines)
            .field("times", &self.times)
            .field("now", &self.now)
            .field("expected", &self.expected)
            .field("low", &self.low)
            .finish_non_exhaustive()
    }
}

impl Draw for LevelChart {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        Size::new(0.0, theme.metrics.chart_height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let plot = plot_in(rect);
        self.paint_levels(plot, canvas, theme);
        self.paint_times(plot, canvas, theme);
        for (line, points) in &self.lines {
            self.paint_line(*line, points, plot, canvas, theme);
        }
        self.paint_expected(plot, canvas, theme);
        self.paint_low(plot, canvas, theme);
        self.paint_end(plot, canvas, theme);
        if let Some(pointer) = state.pointer {
            self.paint_readout(plot, pointer.x, canvas, theme);
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            value: self.spoken.as_ref().map_or_default(|spoken| spoken()),
            ..Telling::new(Kind::Picture)
        }
    }

    fn track(&self, rect: Rect, _theme: &Theme) -> Rect {
        plot_in(rect)
    }
}

impl<Msg> From<LevelChart> for Element<Msg> {
    fn from(chart: LevelChart) -> Self {
        Self::leaf(chart).width(Length::Fill).follow_pointer()
    }
}

/// Returns the part of the chart `rect` where the lines are.
fn plot_in(rect: Rect) -> Rect {
    Rect::new(
        rect.x + LEVELS_WIDTH,
        rect.y + TOP,
        (rect.width - LEVELS_WIDTH - DOT_RADIUS).max(0.0),
        (rect.height - TOP - TIMES_HEIGHT).max(0.0),
    )
}

fn x_of(along: f32, plot: Rect) -> f32 {
    plot.x + plot.width * along.clamp(0.0, 1.0)
}

fn y_of(level: f32, plot: Rect) -> f32 {
    plot.bottom() - plot.height * (level / 100.0).clamp(0.0, 1.0)
}

fn place(point: LevelPoint, plot: Rect) -> Point {
    Point::new(x_of(point.along, plot), y_of(point.level, plot))
}

fn paint_dot(center: Point, color: Color, canvas: &mut dyn Canvas, theme: &Theme) {
    for (radius, color) in [
        (DOT_RADIUS + 1.5, theme.colors.surface),
        (DOT_RADIUS, color),
    ] {
        let rect = Rect::new(
            center.x - radius,
            center.y - radius,
            2.0 * radius,
            2.0 * radius,
        );
        canvas.fill_rect(rect, radius, Fill::Solid(color));
    }
}

/// Splits a line where it crosses the level `low`. Returns the parts with
/// whether each is low.
fn split_at(points: &[LevelPoint], low: Option<f32>) -> Vec<(bool, Vec<LevelPoint>)> {
    let is_low = |point: LevelPoint| low.is_some_and(|low| point.level <= low);
    let mut parts: Vec<(bool, Vec<LevelPoint>)> = Vec::new();
    for &point in points {
        let Some((was_low, part)) = parts.last_mut() else {
            parts.push((is_low(point), vec![point]));
            continue;
        };
        if let Some(low) = low.filter(|_| *was_low != is_low(point))
            && let Some(&before) = part.last()
        {
            let share = (low - before.level) / (point.level - before.level);
            let crossing = LevelPoint {
                along: before.along + (point.along - before.along) * share,
                level: low,
            };
            part.push(crossing);
            parts.push((is_low(point), vec![crossing, point]));
        } else {
            part.push(point);
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::widget::test_support::{render, render_pointed};

    const SIZE: Size = Size::new(236.0, 232.0);

    fn at(along: f32, level: f32) -> LevelPoint {
        LevelPoint { along, level }
    }

    /// Returns the color and the points of every line of a level.
    fn lines(calls: &[DrawCall]) -> Vec<(Color, Vec<Point>)> {
        let lines = calls.iter().filter_map(|call| match call {
            DrawCall::Polyline { points, stroke } => Some((stroke.color, points.clone())),
            _ => None,
        });
        lines.collect()
    }

    #[test]
    fn level_chart_draws_the_level_from_the_bottom_up_with_an_area_below() {
        let theme = Theme::dark();
        let chart = LevelChart::new().line(LevelLine::Used, vec![at(0.0, 100.0), at(1.0, 0.0)]);

        let (_, canvas) = render::<u8>(chart, SIZE, None);

        // 32 beside it, 8 above, 24 below, 4 for the dot at the end.
        let points = vec![Point::new(32.0, 8.0), Point::new(232.0, 208.0)];
        assert_eq!(
            lines(canvas.calls()),
            [(theme.colors.accent, points.clone())]
        );
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::FillArea { points: area, baseline, .. }
                if *area == points && (*baseline - 208.0).abs() < 0.01
        )));
    }

    #[test]
    fn level_chart_is_red_below_the_low_level() {
        let theme = Theme::dark();
        let points = vec![at(0.0, 40.0), at(1.0, 0.0)];
        let chart = LevelChart::new()
            .line(LevelLine::Used, points)
            .low(20, "Low");

        let (_, canvas) = render::<u8>(chart, SIZE, None);

        let crossing = Point::new(132.0, 168.0);
        let lines = lines(canvas.calls());
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].0, theme.colors.accent);
        assert_eq!(lines[0].1.last(), Some(&crossing));
        assert_eq!(lines[1].0, theme.colors.danger);
        assert_eq!(lines[1].1.first(), Some(&crossing));
        assert!(canvas.texts().contains(&"Low"));
        assert!(canvas.texts().contains(&"20"));
    }

    #[test]
    fn level_chart_marks_a_charge_with_a_bolt_also_when_it_is_low() {
        let theme = Theme::dark();
        let chart = LevelChart::new()
            .line(LevelLine::Charged, vec![at(0.0, 5.0), at(0.1, 90.0)])
            .low(20, "Low");

        let (_, canvas) = render::<u8>(chart, SIZE, None);

        let colors: Vec<_> = lines(canvas.calls()).iter().map(|line| line.0).collect();
        assert_eq!(colors, [theme.colors.success]);
        assert!(
            canvas.calls().iter().any(
                |call| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::CHARGING)
            )
        );
    }

    #[test]
    fn level_chart_writes_every_name_on_one_line() {
        let theme = Theme::dark();
        let chart = LevelChart::new()
            .time(0.5, "Wed")
            .time(1.0, "Now")
            .low(20, "Low");

        let (_, mut canvas) = render::<u8>(chart, SIZE, None);

        let style = theme.text_style(TextRole::Caption);
        for name in ["Wed", "Now", "Low"] {
            let whole = canvas.measure_text(name, &style, f32::INFINITY);
            let width = canvas.calls().iter().find_map(|call| match call {
                DrawCall::Text { text, rect, .. } if text == name => Some(rect.width),
                _ => None,
            });
            assert!(width.is_some_and(|width| width >= whole.width), "{name}");
        }
    }

    #[test]
    fn level_chart_leaves_out_a_time_without_room() {
        let chart = LevelChart::new()
            .time(0.2, "Monday")
            .time(0.9, "Wednesday")
            .time(1.0, "Now");

        let (_, canvas) = render::<u8>(chart, SIZE, None);

        let texts = canvas.texts();
        assert!(texts.contains(&"Now") && texts.contains(&"Monday"));
        assert!(!texts.contains(&"Wednesday"), "{texts:?}");
    }

    #[test]
    fn level_chart_tells_about_the_time_under_the_mouse_inside_its_plot() {
        let chart = LevelChart::new().on_hover(|along| Readout {
            level: Some(50.0),
            text: format!("{along:.2}"),
        });

        for (x, text) in [(10.0, "0.00"), (132.0, "0.50"), (235.0, "1.00")] {
            let (_, canvas) = render_pointed::<u8>(chart.clone(), SIZE, Point::new(x, 50.0));

            let rect = canvas.calls().iter().find_map(|call| match call {
                DrawCall::Text {
                    text: shown, rect, ..
                } if shown == text => Some(*rect),
                _ => None,
            });
            let rect = rect.expect("the readout is shown");
            assert!(rect.x >= 32.0 && rect.right() <= 232.0, "{rect:?}");
        }
        let (_, canvas) = render::<u8>(chart, SIZE, None);
        assert!(!canvas.texts().contains(&"0.50"));
    }

    #[test]
    fn level_chart_draws_what_is_expected_dashed_and_without_an_area() {
        let theme = Theme::dark();
        let chart = LevelChart::new()
            .line(LevelLine::Used, vec![at(0.0, 80.0), at(0.5, 50.0)])
            .now(0.5, "Now")
            .expected(vec![at(0.5, 50.0), at(1.0, 0.0)])
            .low(20, "Low");

        let (_, canvas) = render::<u8>(chart, SIZE, None);

        let expected = vec![Point::new(132.0, 108.0), Point::new(232.0, 208.0)];
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::Polyline { points, stroke }
                if *points == expected
                    && stroke.dash.is_some()
                    && stroke.color == theme.colors.text_muted
        )));
        let areas = canvas.calls().iter();
        let areas = areas.filter(|call| matches!(call, DrawCall::FillArea { .. }));
        assert_eq!(areas.count(), 1);
    }

    #[test]
    fn level_chart_marks_the_newest_level_only_when_it_is_from_now() {
        let theme = Theme::dark();
        for (end, now, is_marked) in [
            (1.0, None, false),
            (1.0, Some(1.0), true),
            (0.8, Some(0.8), true),
            (0.7, Some(0.8), false),
        ] {
            let mut chart = LevelChart::new();
            chart = chart.line(LevelLine::Used, vec![at(0.0, 80.0), at(end, 50.0)]);
            if let Some(now) = now {
                chart = chart.now(now, "Now");
            }

            let (_, canvas) = render::<u8>(chart, SIZE, None);

            let dot = canvas.calls().iter().find_map(|call| match call {
                DrawCall::FillRect { rect, fill, .. }
                    if *fill == Fill::Solid(theme.colors.accent) =>
                {
                    Some(rect.x + rect.width / 2.0)
                }
                _ => None,
            });
            assert_eq!(dot.is_some(), is_marked, "{end} {now:?}");
            assert!(dot.is_none_or(|x| (x - 32.0 - 200.0 * end).abs() < 0.01));
        }
    }

    #[test]
    fn level_chart_tells_rested_from_used_by_more_than_the_color() {
        let theme = Theme::dark();
        let shown = |line| {
            let points = vec![at(0.0, 80.0), at(1.0, 50.0)];
            let chart = LevelChart::new().line(line, points).now(1.0, "Now");
            let (_, canvas) = render::<u8>(chart, SIZE, None);
            let calls = canvas.calls().iter();
            let lines = calls.filter_map(|call| match call {
                DrawCall::Polyline { stroke, .. } => Some((stroke.color, stroke.width)),
                _ => None,
            });
            let calls = canvas.calls().iter();
            let areas = calls.filter(|call| matches!(call, DrawCall::FillArea { .. }));
            // The dot now lies on its own edge.
            let dot = canvas.fill_colors().last().copied();
            (lines.collect::<Vec<_>>(), areas.count(), dot)
        };
        let (accent, rested) = (theme.colors.accent, theme.colors.mark_quiet);

        let line = [(accent, LINE_WIDTH)].to_vec();
        assert_eq!(shown(LevelLine::Used), (line, 1, Some(accent)));
        let line = [(rested, theme.metrics.border_width)].to_vec();
        assert_eq!(shown(LevelLine::Rested), (line, 0, Some(rested)));
    }

    #[test]
    fn level_chart_is_dragged_along_its_lines() {
        let rect = Rect::new(10.0, 0.0, 236.0, 232.0);

        let track = LevelChart::new().track(rect, &Theme::dark());

        assert_eq!(track, Rect::new(42.0, 8.0, 200.0, 200.0));
    }

    #[test]
    fn level_chart_leaves_out_a_time_beside_now() {
        let chart = LevelChart::new()
            .time(0.2, "Mon")
            .time(0.68, "Tue")
            .time(0.75, "Wed")
            .time(0.98, "Thu")
            .now(0.7, "Now");

        let (_, canvas) = render::<u8>(chart, SIZE, None);

        let texts = canvas.texts();
        assert!(
            ["Mon", "Now", "Thu"]
                .iter()
                .all(|name| texts.contains(name))
        );
        assert!(
            !texts.contains(&"Tue") && !texts.contains(&"Wed"),
            "{texts:?}"
        );
    }

    #[test]
    fn level_chart_without_lines_still_shows_its_levels() {
        let (_, canvas) = render::<u8>(LevelChart::new(), SIZE, None);

        assert_eq!(canvas.texts(), ["50", "100"]);
        assert_eq!(lines(canvas.calls()), Vec::new());
    }
}
