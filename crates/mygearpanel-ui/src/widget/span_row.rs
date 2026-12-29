//! Spans along one time, row by row: the picture of a
//! [`Tile`](crate::widget::Tile) that shows what is held and what comes of it.

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure, TextStyle};
use crate::geometry::{Rect, Size};
use crate::theme::{Color, Space, TextRole, Theme};

/// Height of the bar of what is held, in DIPs; a result is as tall as a line of
/// its text.
const HELD: f32 = 10.0;

/// The least width of the time that still says anything, in DIPs.
const MIN_TIME_WIDTH: f32 = 60.0;

/// Gap between rows and between two spans of a row, and the rounding of a span,
/// in DIPs.
const GAP: f32 = 2.0;

/// The gap before the result, so it stands apart from what is held.
const APART: Space = Space::S;

/// The gap between the names and the time.
const NAME_GAP: Space = Space::Xs;

/// The share of the muted text color in the bar of what is held, over a control.
const HELD_SHARE: f32 = 0.5;

/// The same while the tile is disabled.
const HELD_SHARE_DISABLED: f32 = 0.25;

/// A stretch of a [`SpanRow`].
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    start: f32,
    end: f32,
    text: Option<String>,
}

impl Span {
    /// Creates a span from `start` to `end`, both as parts of the whole time from
    /// 0.0 to 1.0. What is outside is cut off.
    #[must_use]
    pub const fn new(start: f32, end: f32) -> Self {
        Self {
            start,
            end,
            text: None,
        }
    }

    /// Returns the span with a short `text` inside. Only a span of a
    /// [result](SpanRow::result) shows it, and leaves it out where it does not
    /// fit.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }
}

/// One row of spans; all rows of a picture share one time, from left to right.
#[derive(Debug, Clone, PartialEq)]
pub struct SpanRow {
    spans: Vec<Span>,
    name: Option<String>,
    is_result: bool,
}

impl SpanRow {
    /// Creates a row of what is held, drawn in a neutral color.
    #[must_use]
    pub const fn new(spans: Vec<Span>) -> Self {
        Self {
            spans,
            name: None,
            is_result: false,
        }
    }

    /// Returns the row with a short `name` at its left.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Returns the row as what comes of the others: in the accent color, and a
    /// little apart from them.
    #[must_use]
    pub const fn result(mut self) -> Self {
        self.is_result = true;
        self
    }
}

/// Returns the natural size of `rows`, without room around them.
pub(super) fn measure(rows: &[SpanRow], text: &mut dyn TextMeasure, theme: &Theme) -> Size {
    let line = line_height(text, theme);
    let height = tops(rows, line, theme).last().map_or(0.0, |top| top + line);
    // The time takes what there is.
    Size::new(names_width(rows, text, theme) + MIN_TIME_WIDTH, height)
}

/// Paints `rows` into `rect`, from its top.
pub(super) fn paint(
    rows: &[SpanRow],
    enabled: bool,
    rect: Rect,
    canvas: &mut dyn Canvas,
    theme: &Theme,
) {
    let colors = &theme.colors;
    let line = line_height(canvas, theme);
    // A long name is trimmed, so the time keeps at least half of the width.
    let names = names_width(rows, canvas, theme)
        .min(rect.width / 2.0)
        .max(0.0);
    let name_width = (names - theme.spacing.get(NAME_GAP)).max(0.0);
    let time = Rect::new(
        rect.x + names,
        rect.y,
        (rect.width - names).max(0.0),
        rect.height,
    );
    let (name_color, held, result) = if enabled {
        (colors.text, HELD_SHARE, colors.accent)
    } else {
        (colors.text_muted, HELD_SHARE_DISABLED, colors.text_muted)
    };
    let name_style = style(name_color, theme);
    let text_style = style(colors.text_on_accent, theme).aligned(TextAlign::Center);
    for (row, top) in rows.iter().zip(tops(rows, line, theme)) {
        let y = rect.y + top;
        if let Some(name) = &row.name {
            canvas.text_trimmed(name, Rect::new(rect.x, y, name_width, line), &name_style);
        }
        let (fill, height) = if row.is_result {
            (result, line)
        } else {
            (held_color(theme, held), HELD)
        };
        for span in &row.spans {
            let start = span.start.clamp(0.0, 1.0);
            let end = span.end.clamp(0.0, 1.0);
            // The gap is taken from the end, so spans that touch stay two.
            let width = (end - start) * time.width - GAP;
            if width.is_nan() || width <= 0.0 {
                continue;
            }
            let x = time.x + start * time.width;
            let bar = Rect::new(x, y + (line - height) / 2.0, width, height);
            canvas.fill_rect(bar, GAP, Fill::Solid(fill));
            if row.is_result
                && let Some(text) = &span.text
                && canvas.measure_text(text, &text_style, f32::INFINITY).width <= width
            {
                canvas.text(text, Rect::new(x, y, width, line), &text_style);
            }
        }
    }
}

/// Returns the color of the bar of what is held: between a control and its muted
/// text, so it is seen on a tile in every state.
fn held_color(theme: &Theme, share: f32) -> Color {
    theme.colors.control.mix(theme.colors.text_muted, share)
}

/// Returns how every text of the rows looks, in `color`.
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

/// Returns how much room the names take, with the gap after them; none without
/// any name.
fn names_width(rows: &[SpanRow], text: &mut dyn TextMeasure, theme: &Theme) -> f32 {
    let style = theme.text_style(TextRole::Caption);
    let names = rows.iter().filter_map(|row| row.name.as_deref());
    let widest = names.fold(0.0, |widest: f32, name| {
        widest.max(text.measure_text(name, &style, f32::INFINITY).width)
    });
    if widest > 0.0 {
        widest + theme.spacing.get(NAME_GAP)
    } else {
        0.0
    }
}

/// Returns where each row of `rows` starts, for rows as tall as `line`.
fn tops(rows: &[SpanRow], line: f32, theme: &Theme) -> impl Iterator<Item = f32> {
    let apart = theme.spacing.get(APART);
    let mut next = 0.0;
    let mut after_held = false;
    rows.iter().map(move |row| {
        if row.is_result && after_held {
            next += apart;
        }
        after_held = !row.is_result;
        let top = next;
        next += line + GAP;
        top
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::geometry::Point;

    /// 200 DIPs of time after names of 6 DIPs and their gap.
    const WIDTH: f32 = 210.0;

    /// Returns two named rows of what is held and the result.
    fn rows() -> Vec<SpanRow> {
        vec![
            SpanRow::new(vec![Span::new(0.0, 0.5)]).name("A"),
            SpanRow::new(vec![Span::new(0.25, 0.75)]).name("D"),
            SpanRow::new(vec![
                Span::new(0.0, 0.25).text("A"),
                Span::new(0.25, 0.5).text("D"),
            ])
            .result(),
        ]
    }

    fn painted(rows: &[SpanRow], enabled: bool) -> RecordingCanvas {
        let mut canvas = RecordingCanvas::new();
        let rect = Rect::from_origin_size(Point::default(), Size::new(WIDTH, 100.0));
        paint(rows, enabled, rect, &mut canvas, &Theme::dark());
        canvas
    }

    /// Returns the painted bars with their colors.
    fn bars(rows: &[SpanRow], enabled: bool) -> Vec<(Rect, Color)> {
        let canvas = painted(rows, enabled);
        let rects = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect { rect, .. } => Some(*rect),
            _ => None,
        });
        rects.zip(canvas.fill_colors()).collect()
    }

    /// Returns where the bars begin and how wide they are.
    fn across(rows: &[SpanRow]) -> Vec<(f32, f32)> {
        let bars = bars(rows, true).into_iter();
        bars.map(|(bar, _)| (bar.x, bar.width)).collect()
    }

    #[test]
    fn span_rows_share_one_time_after_the_names() {
        // The names take 10 DIPs, the time the other 200.
        assert_eq!(
            across(&rows()),
            [(10.0, 98.0), (60.0, 98.0), (10.0, 48.0), (60.0, 48.0)]
        );
        assert_eq!(painted(&rows(), true).texts(), ["A", "D", "A", "D"]);
    }

    #[test]
    fn span_rows_put_the_result_apart_in_the_accent_color() {
        let colors = Theme::dark().colors;

        let bars = bars(&rows(), true);

        let held = colors.control.mix(colors.text_muted, HELD_SHARE);
        let shown: Vec<_> = bars.iter().map(|&(_, color)| color).collect();
        assert_eq!(shown, [held, held, colors.accent, colors.accent]);
        let [first, second, result] = [bars[0].0, bars[1].0, bars[2].0];
        assert!(result.height > first.height);
        assert!(result.y - second.bottom() > second.y - first.bottom());
    }

    #[test]
    fn span_rows_disabled_are_muted_and_still_tell_held_from_result() {
        let colors = Theme::dark().colors;

        let shown: Vec<_> = bars(&rows(), false).iter().map(|&(_, c)| c).collect();

        assert_eq!(shown[2], colors.text_muted);
        assert_ne!(shown[0], shown[2]);
        assert_ne!(shown[0], colors.control);
    }

    #[test]
    fn span_outside_the_time_is_cut_and_an_empty_one_is_left_out() {
        let rows = [SpanRow::new(vec![
            Span::new(-1.0, 0.5),
            Span::new(0.75, 2.0),
            Span::new(1.5, 2.0),
            Span::new(0.5, 0.5),
            Span::new(0.9, 0.1),
            Span::new(f32::NAN, 0.5),
        ])];

        // No names, so the time is all 210 DIPs.
        assert_eq!(across(&rows), [(0.0, 103.0), (157.5, 50.5)]);
    }

    #[test]
    fn span_text_that_does_not_fit_is_left_out() {
        let spans = vec![
            Span::new(0.0, 0.5).text("Both"),
            Span::new(0.5, 0.6).text("Neither of them"),
        ];

        let canvas = painted(&[SpanRow::new(spans).result()], true);

        assert_eq!(canvas.texts(), ["Both"]);
    }

    #[test]
    fn span_rows_are_as_tall_as_what_they_paint() {
        let theme = Theme::dark();
        let height = |rows: &[SpanRow]| measure(rows, &mut RecordingCanvas::new(), &theme).height;

        let bottom = bars(&rows(), true)
            .iter()
            .map(|&(bar, _)| bar.bottom())
            .fold(0.0, f32::max);

        assert_eq!(height(&rows()), bottom);
        assert_eq!(height(&[]), 0.0);
    }

    #[test]
    fn span_name_too_long_leaves_half_of_the_width_to_the_time() {
        for width in [60.0, 1.0, 0.0] {
            let rows = [SpanRow::new(vec![Span::new(0.0, 1.0)]).name("Right Shift")];
            let mut canvas = RecordingCanvas::new();
            let rect = Rect::new(5.0, 0.0, width, 40.0);

            paint(&rows, true, rect, &mut canvas, &Theme::dark());

            let mut bars = 0;
            for call in canvas.calls() {
                let shown = match call {
                    DrawCall::FillRect { rect, .. } => {
                        bars += 1;
                        assert!(rect.x >= 5.0 + width / 2.0, "{rect:?}");
                        rect
                    }
                    DrawCall::Text { rect, .. } => rect,
                    other => panic!("{other:?}"),
                };
                assert!(shown.width >= 0.0, "{shown:?}");
                assert!(shown.x >= 5.0 && shown.right() <= 5.0 + width, "{shown:?}");
            }
            assert_eq!(bars, usize::from(width > 4.0), "at {width}");
        }
    }

    #[test]
    fn span_text_of_what_is_held_is_not_shown() {
        let rows = [SpanRow::new(vec![Span::new(0.0, 1.0).text("A")])];

        assert_eq!(painted(&rows, true).texts(), [] as [&str; 0]);
        assert_eq!(bars(&rows, true)[0].0.height, HELD);
    }

    #[test]
    fn span_text_of_a_muted_result_has_enough_contrast() {
        let colors = Theme::dark().colors;

        assert!(colors.text_on_accent.contrast(colors.text_muted) >= 4.5);
    }
}
