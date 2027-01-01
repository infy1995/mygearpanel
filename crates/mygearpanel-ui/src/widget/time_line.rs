//! What is held when, one row per key: the time line of a macro.

use std::cmp::Reverse;
use std::fmt;
use std::ops::Range;

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, Pick, State};
use crate::geometry::{Point, Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{Color, Space, TextRole, Theme};
use crate::widget::ring::{paint_outer_ring, paint_ring_above_and_below, ring_reach};

/// Space above and below the text of a row, in DIPs.
const ROW_PADDING: f32 = 1.0;

/// Gap between rows, in DIPs.
const ROW_GAP: f32 = 4.0;

/// Gap between two bars that follow each other at once, in DIPs.
const BAR_GAP: f32 = 1.0;

/// The narrowest bar, in DIPs: a short press in a long time is still seen.
const BAR_MIN: f32 = 2.0;

/// [`TimeLine::ROWS`] as a number to reckon with.
const ROWS: u8 = 5;

/// The gap between the names and the time, as between the name of a setting and its
/// control.
const NAME_GAP: Space = Space::M;

/// The gap between the last row and the ends of the time below it.
const ENDS_GAP: Space = Space::Xs;

/// How much of their color is in the bars of the row for all other keys; the rest is the
/// track.
const OTHERS_SHARE: f32 = 0.55;

/// The same for the bars of a disabled time line.
const DISABLED_SHARE: f32 = 0.5;

/// How far beside a bar a click still picks it, as a part of the whole time: short
/// presses are narrow.
const NEAR: f32 = 0.01;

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
/// [`Element::replay`]), a line moves through the time. With [`TimeLine::on_pick`] a
/// bar can be picked.
///
/// The names stand in the column of the names of a group, the time begins where its
/// controls do. The bars of the last row for all others are quieter. The picked bar
/// has the focus color and a ring, only above and below while another bar of its row
/// is so near that the ring would hide it.
#[derive(Clone, PartialEq)]
pub struct TimeLine {
    names: Vec<String>,
    bars: Vec<TimeBar>,
    others: String,
    ends: Option<(String, String)>,
    at: Option<f32>,
    /// The index of the picked bar.
    picked: Option<usize>,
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
    pub const ROWS: usize = ROWS as usize;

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
            picked: None,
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

    /// Returns the time line with the bar with index `picked` marked.
    #[must_use]
    pub const fn picked(mut self, picked: Option<usize>) -> Self {
        self.picked = picked;
        self
    }

    /// Returns the time line as an element on which a bar can be picked. `on_pick` gets
    /// the index of the bar to pick, or `None` to let go of the picked one.
    ///
    /// A click picks the bar under the mouse; a click on the picked one, or where there
    /// is none, lets go. It is one stop for the Tab key: the arrow keys go to the bar
    /// before or after the picked one, Space and Escape let go.
    pub fn on_pick<Msg: 'static>(
        self,
        on_pick: impl Fn(Option<usize>) -> Option<Msg> + 'static,
    ) -> Element<Msg> {
        let line = self.clone();
        Element::from(self)
            .on_pick(move |pick| {
                let picked = line.picked_after(pick);
                (picked != line.picked).then(|| on_pick(picked))?
            })
            .key("time line")
            .follow_pointer()
    }

    /// Returns the index of the bar that is picked after `pick`.
    fn picked_after(&self, pick: Pick) -> Option<usize> {
        match pick {
            Pick::Area(area) => {
                let at = self.bar_at(area.from);
                // A hand that shakes during a click stays on the bar.
                if at != self.bar_at(area.to) {
                    return self.picked;
                }
                at.filter(|_| at != self.picked)
            }
            Pick::Move(right, down) => {
                let last = self.bars.len().checked_sub(1)?;
                let is_forward = right > 0 || down > 0;
                Some(match self.picked {
                    Some(picked) if is_forward => (picked + 1).min(last),
                    Some(picked) => picked.saturating_sub(1),
                    None if is_forward => 0,
                    None => last,
                })
            }
            Pick::Toggle if self.picked.is_none() => (!self.bars.is_empty()).then_some(0),
            Pick::Part(_) | Pick::Cursor(_) => self.picked,
            Pick::Toggle | Pick::Clear => None,
        }
    }

    /// Returns the bar at `point`, given as parts of the rows of the time: the one
    /// painted on top, or the nearest one beside it.
    fn bar_at(&self, point: Point) -> Option<usize> {
        // A point beside the time counts as its nearest edge.
        if point.x <= 0.0 || point.y >= 1.0 {
            return None;
        }
        let distance = |time: &Range<f32>| (time.start - point.x).max(point.x - time.end).max(0.0);
        let bars = self.bars.iter().enumerate();
        bars.filter(|(_, bar)| {
            // The gaps between the rows are shared by both.
            let row = f32::from(u8::try_from(self.shown_row(bar)).unwrap_or(u8::MAX));
            let from = point.y * f32::from(ROWS) - row;
            (0.0..1.0).contains(&from) && distance(&bar.time) <= NEAR
        })
        .min_by(|(one, a), (other, b)| {
            let order = |index: usize| (self.picked != Some(index), Reverse(index));
            let nearer = distance(&a.time).total_cmp(&distance(&b.time));
            nearer.then_with(|| order(*one).cmp(&order(*other)))
        })
        .map(|(index, _)| index)
    }

    /// Returns the row in which `bar` is shown.
    fn shown_row(&self, bar: &TimeBar) -> usize {
        bar.row.min(Self::own_rows(self.names.len()))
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
        let track = places.track(self.shown_row(bar));
        let start = bar.time.start.clamp(0.0, 1.0) * track.width;
        let end = bar.time.end.clamp(0.0, 1.0) * track.width;
        // One at the very end is moved to the left, so it is not cut off.
        let start = start.min(track.width - BAR_MIN).max(0.0);
        let width = (end - start - BAR_GAP).max(BAR_MIN).min(track.width);
        Some(Rect::new(track.x + start, track.y, width, track.height))
    }

    /// Returns whether another bar in the row of bar `index` is nearer than `reach` to
    /// its `place`.
    fn has_near(&self, index: usize, place: Rect, places: &Places, reach: f32) -> bool {
        let row = self.shown_row(&self.bars[index]);
        let mut others = self.bars.iter().enumerate();
        others.any(|(other, bar)| {
            let is_near =
                |bar: Rect| bar.x < place.right() + reach && place.x - reach < bar.right();
            other != index
                && self.shown_row(bar) == row
                && self.bar_rect(bar, places).is_some_and(is_near)
        })
    }

    /// Returns the colors of the bars: in rows of their own and in the last one for
    /// all others.
    fn bar_colors(&self, theme: &Theme) -> (Color, Color) {
        let colors = &theme.colors;
        let own = if self.enabled {
            colors.text_muted
        } else {
            colors.track.mix(colors.text_muted, DISABLED_SHARE)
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
    /// Returns the places in `rect` with rows of this height.
    fn new(rect: Rect, row_height: f32, theme: &Theme) -> Self {
        let height = rows_height(row_height);
        // In a narrow place the time keeps at least half of the width.
        let names = theme.metrics.row_label_width_narrow + theme.spacing.get(NAME_GAP);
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

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let radius = theme.radii.small;
        let places = Places::new(rect, row_height(canvas, theme), theme);
        let own_rows = Self::own_rows(self.names.len());
        for index in 0..Self::ROWS {
            canvas.fill_rect(
                places.track(index),
                radius,
                Fill::Solid(colors.control_pressed),
            );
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
        let time = places.time;
        let pointer = state.pointer.filter(|&at| time.contains(at));
        let hovered = pointer.and_then(|at| {
            self.bar_at(Point::new(
                (at.x - time.x) / time.width,
                (at.y - time.y) / time.height,
            ))
        });
        let ring = if self.enabled {
            colors.focus
        } else {
            colors.text_muted
        };
        let mut paint = |index: usize| {
            let Some(bar) = self.bars.get(index) else {
                return;
            };
            let Some(place) = self.bar_rect(bar, &places) else {
                return;
            };
            let is_picked = self.picked == Some(index);
            let color = if is_picked {
                ring
            } else if hovered == Some(index) {
                colors.text
            } else if bar.row < own_rows {
                own
            } else {
                others
            };
            // A narrow one would be all corners.
            let radius = radius.min(place.width / 2.0);
            canvas.fill_rect(place, radius, Fill::Solid(color));
            if is_picked && self.has_near(index, place, &places, ring_reach(theme)) {
                paint_ring_above_and_below(place, ring, canvas, theme);
            } else if is_picked {
                paint_outer_ring(place, radius, ring, canvas, theme);
            }
        };
        let is_other = |index: &usize| self.picked != Some(*index);
        (0..self.bars.len()).filter(is_other).for_each(&mut paint);
        // Last, because it can lie over others in the last row.
        self.picked.into_iter().for_each(&mut paint);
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

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            enabled: self.enabled,
            ..Telling::new(Kind::Picture)
        }
    }

    fn show_replay(&mut self, at: Option<f32>) {
        self.at = at;
    }

    /// The rows of the time.
    fn track(&self, rect: Rect, theme: &Theme) -> Rect {
        // As high as measured, which is one line of text for each row and one below.
        let others = theme.spacing.get(ENDS_GAP) + rows_height(2.0 * ROW_PADDING);
        let line = (rect.height - others) / (f32::from(ROWS) + 1.0);
        Places::new(rect, line + 2.0 * ROW_PADDING, theme).time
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
    f32::from(ROWS) * (row + ROW_GAP) - ROW_GAP
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{measure, render};
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::program::{InputEvent, Key, Program};

    /// The names take 96 DIPs and their gap 12, the time the other 200.
    const WIDTH: f32 = 308.0;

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
        bars.iter().map(|bar| (bar.x - 108.0, bar.width)).collect()
    }

    #[test]
    fn time_line_draws_overlapping_keys_in_rows_of_their_own() {
        let line = line(&["Ctrl", "C"], &[(0, 0.0, 0.5), (1, 0.25, 0.4)]);
        let tracks = rects(line.clone());

        let bars = bars(line.clone());

        assert_eq!((bars[0].x, bars[0].width), (108.0, 99.0));
        assert_eq!((bars[1].x, bars[1].width), (158.0, 29.0));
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
        assert_eq!(x(line.clone()), Some(109.0));
        line.show_replay(Some(1.0));
        assert_eq!(x(line.clone()), Some(307.0));
        line.show_replay(None);

        assert_eq!(x(line), None);
    }

    /// The model is what is picked; the element sends what to pick.
    fn picking(line: &TimeLine) -> Program<Option<usize>, Option<usize>> {
        let line = line.clone();
        let show = move |picked: &Option<usize>| {
            // In a column it is as high as it measures, as on a page.
            Element::column(vec![line.clone().picked(*picked).on_pick(Some)])
        };
        let mut program = Program::new(None, |model, msg| *model = msg, show, Theme::dark());
        program.resize(Size::new(WIDTH, 200.0), &mut RecordingCanvas::new());
        program
    }

    fn click(program: &mut Program<Option<usize>, Option<usize>>, at: Point) -> Option<usize> {
        for event in [
            InputEvent::PointerMoved(at),
            InputEvent::PointerPressed(at),
            InputEvent::PointerReleased(at),
        ] {
            program.handle(event, &mut RecordingCanvas::new());
        }
        *program.model()
    }

    #[test]
    fn time_line_picks_the_clicked_bar_and_lets_go_with_the_next_click() {
        let line = line(
            &["Ctrl", "C"],
            &[(0, 0.1, 0.6), (1, 0.2, 0.4), (1, 0.8, 0.8)],
        );
        let bars = bars(line.clone());
        let mut program = picking(&line);

        assert_eq!(click(&mut program, bars[0].center()), Some(0));
        assert_eq!(click(&mut program, bars[1].center()), Some(1));
        assert_eq!(
            click(&mut program, bars[1].center()),
            None,
            "a second click"
        );
        let short = Point::new(bars[2].x - 1.5, bars[2].center().y);
        assert_eq!(click(&mut program, short), Some(2), "it is hard to hit");

        // The empty part of a row, a name, and the ends below.
        let empty = Point::new(bars[1].right() + 20.0, bars[1].center().y);
        let name = Point::new(20.0, bars[0].center().y);
        let below = Point::new(bars[0].center().x, 115.0);
        for beside in [empty, name, below] {
            click(&mut program, bars[0].center());
            assert_eq!(click(&mut program, beside), None, "{beside:?}");
            assert_eq!(click(&mut program, beside), None, "nothing is picked");
        }
    }

    #[test]
    fn time_line_picks_every_row_where_it_is_painted() {
        let bars = [0, 1, 2, 3, 4].map(|row| (row, 0.2, 0.4));
        let line = line(&["1", "2", "3", "4", "5"], &bars);
        for (index, bar) in self::bars(line.clone()).into_iter().enumerate() {
            for y in [bar.y + 0.5, bar.bottom() - 0.5] {
                let at = Point::new(bar.center().x, y);
                assert_eq!(click(&mut picking(&line), at), Some(index), "{at:?}");
            }
        }
    }

    #[test]
    fn time_line_picks_the_bar_that_is_seen_where_two_overlap() {
        let names = ["1", "2", "3", "4", "5", "6"];
        let line = line(&names, &[(4, 0.0, 0.5), (5, 0.2, 0.7)]);
        let row = rects(line.clone())[TimeLine::ROWS - 1];
        let both = Point::new(row.x + 0.4 * row.width, row.center().y);
        let first = Point::new(row.x + 0.1 * row.width, row.center().y);
        let mut program = picking(&line);

        assert_eq!(click(&mut program, both), Some(1));
        assert_eq!(click(&mut program, first), Some(0));
        assert_eq!(click(&mut program, both), None, "the picked one is on top");
    }

    #[test]
    fn time_line_goes_through_the_bars_with_the_arrow_keys() {
        let mut program = picking(&line(&["A", "B"], &[(0, 0.0, 0.2), (1, 0.4, 1.0)]));
        let mut press = |key| {
            program.handle(InputEvent::Key(key), &mut RecordingCanvas::new());
            *program.model()
        };
        press(Key::Tab);

        assert_eq!(press(Key::Right), Some(0));
        assert_eq!(press(Key::Down), Some(1));
        assert_eq!(press(Key::Right), Some(1), "it is the last one");
        assert_eq!(press(Key::Left), Some(0));
        assert_eq!(press(Key::Up), Some(0));
        assert_eq!(press(Key::Space), None);
        assert_eq!(press(Key::Space), Some(0));
        assert_eq!(press(Key::Escape), None);
        assert_eq!(press(Key::Left), Some(1));

        let mut empty = picking(&line(&[], &[]));
        for key in [Key::Tab, Key::Right, Key::Space] {
            empty.handle(InputEvent::Key(key), &mut RecordingCanvas::new());
            assert_eq!(*empty.model(), None);
        }
    }

    #[test]
    fn time_line_marks_the_picked_bar_with_a_ring_apart_from_it() {
        let colors = Theme::dark().colors;
        let outlines = |line: TimeLine| {
            let canvas = painted(line);
            let calls = canvas.calls().iter();
            let rings = calls.filter_map(|call| match call {
                DrawCall::StrokeRect { rect, stroke, .. } => Some((*rect, stroke.color)),
                _ => None,
            });
            rings.collect::<Vec<_>>()
        };
        let line = line(&["A"], &[(0, 0.0, 0.2), (0, 0.5, 0.7)]);
        assert_eq!(outlines(line.clone()), []);

        let bar = bars(line.clone())[1];
        let picked = line.clone().picked(Some(1));
        let fills = painted(picked.clone()).fill_colors();

        assert_eq!(fills[TimeLine::ROWS..], [colors.text_muted, colors.focus]);
        // Nothing is painted into the gap, so the row shows there.
        assert_eq!(outlines(picked), [(bar.inset(-3.0, -3.0), colors.focus)]);
        assert_eq!(outlines(line.picked(Some(7))), [], "there is no such bar");
    }

    #[test]
    fn time_line_ring_covers_no_bar_beside_the_picked_one() {
        let focus = Theme::dark().colors.focus;
        // Each with the space between the two bars: before, after and on top.
        for (bars, picked, has_ring) in [
            ([(0, 0.48, 0.48), (0, 0.5, 0.7)], 1, false),
            ([(0, 0.5, 0.7), (0, 0.71, 0.71)], 0, false),
            ([(0, 0.5, 0.7), (0, 0.55, 0.6)], 0, false),
            ([(0, 0.2, 0.48), (0, 0.5, 0.7)], 1, true),
            ([(0, 0.5, 0.7), (0, 0.72, 0.8)], 0, true),
            ([(0, 0.48, 0.48), (1, 0.5, 0.7)], 1, true),
        ] {
            let line = line(&["A", "B"], &bars);
            let places = self::bars(line.clone());
            let (own, other) = (places[picked], places[1 - picked]);
            let canvas = painted(line.picked(Some(picked)));
            let rings = canvas.calls().iter().filter(
                |call| matches!(call, DrawCall::StrokeRect { stroke, .. } if stroke.color == focus),
            );
            assert_eq!(rings.count() == 1, has_ring, "{bars:?}");
            let marks = canvas.calls().iter().filter_map(|call| match call {
                DrawCall::FillRect { rect, fill, .. } if *fill == Fill::Solid(focus) => Some(*rect),
                _ => None,
            });
            let marks: Vec<Rect> = marks.filter(|mark| *mark != own).collect();
            if has_ring {
                assert_eq!(marks, [], "{bars:?}");
                continue;
            }

            // Where the ring would be above and below, clear of the row.
            let across = |y| Rect::new(own.x - 4.0, y, own.width + 8.0, 2.0);
            assert_eq!(marks, [across(own.y - 4.0), across(own.bottom() + 2.0)]);
            assert!(marks[0].bottom() < other.y && marks[1].y > other.bottom());
        }
    }

    #[test]
    fn time_line_rows_are_as_dark_as_the_trough_of_a_progress_bar() {
        let fills = painted(line(&["A"], &[])).fill_colors();

        assert_eq!(
            fills,
            [Theme::dark().colors.control_pressed; TimeLine::ROWS]
        );
    }

    #[test]
    fn time_line_disabled_has_quieter_bars() {
        let color = |line: TimeLine| painted(line).fill_colors()[TimeLine::ROWS];
        let line = line(&["A"], &[(0, 0.0, 0.2)]);
        let row = Theme::dark().colors.control_pressed;

        let (enabled, disabled) = (color(line.clone()), color(line.enabled(false)));

        assert!(disabled.contrast(row) < enabled.contrast(row));
        assert_ne!(disabled, row);
    }

    #[test]
    fn time_line_makes_the_bar_under_the_mouse_lighter() {
        let line = line(&["A", "B"], &[(0, 0.0, 0.2), (1, 0.5, 0.7)]);
        let bars = bars(line.clone());
        let mut program = picking(&line);
        let mut colors = |at: Point| {
            program.handle(InputEvent::PointerMoved(at), &mut RecordingCanvas::new());
            let mut canvas = RecordingCanvas::new();
            program.paint(&mut canvas);
            let color = |bar: &Rect| {
                canvas.calls().iter().find_map(|call| match call {
                    DrawCall::FillRect { rect, fill, .. } if rect == bar => Some(*fill),
                    _ => None,
                })
            };
            bars.iter().filter_map(color).collect::<Vec<Fill>>()
        };
        let theme = Theme::dark().colors;
        let (usual, lighter) = (Fill::Solid(theme.text_muted), Fill::Solid(theme.text));
        assert_ne!(usual, lighter);

        assert_eq!(colors(bars[0].center()), [lighter, usual]);
        assert_eq!(colors(bars[1].center()), [usual, lighter]);
        // Beside both, in the row of the first one.
        let empty = Point::new(bars[1].center().x, bars[0].center().y);
        assert_eq!(colors(empty), [usual, usual]);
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
