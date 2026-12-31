//! The drawing API: the only way widgets put pixels on the screen.
//!
//! [`Canvas`] is a small set of vector operations (rounded rectangles,
//! lines, arcs, closed shapes, text, icons). The Windows backend implements it with
//! Direct2D and DirectWrite; [`RecordingCanvas`] implements it by recording
//! every call, so tests can check what a widget draws without a window.
//!
//! All coordinates are in DIPs (see [`crate::geometry`]).

use crate::geometry::{Point, Rect, Size};
use crate::path::{Placing, Step, is_shape};
use crate::theme::{Color, Glyph};

/// How heavy text is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontWeight {
    /// Normal text (400).
    #[default]
    Regular,
    /// Titles, big numbers and selected controls (600).
    Semibold,
}

/// Which of the font families of the theme draws a text, see
/// [`Fonts`](crate::theme::Fonts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontFamily {
    /// Text of the usual size.
    #[default]
    Text,
    /// Titles and large numbers.
    Display,
}

/// Horizontal alignment of text inside its rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextAlign {
    /// Left.
    #[default]
    Start,
    /// Centered.
    Center,
    /// Right.
    End,
}

/// How a run of text looks.
///
/// Get one from [`Theme::text_style`](crate::Theme::text_style) instead of
/// building it by hand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// Font family.
    pub family: FontFamily,
    /// Font size in DIPs.
    pub size: f32,
    /// Font weight.
    pub weight: FontWeight,
    /// Text color.
    pub color: Color,
    /// Horizontal alignment.
    pub align: TextAlign,
    /// Whether a line runs below the text.
    pub is_underlined: bool,
}

impl TextStyle {
    /// Returns the same style with alignment `align`.
    #[must_use]
    pub const fn aligned(self, align: TextAlign) -> Self {
        Self { align, ..self }
    }
}

/// A dash pattern: `on` DIPs drawn, then `off` DIPs left out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dash {
    /// Length of each dash.
    pub on: f32,
    /// Length of each gap.
    pub off: f32,
}

/// How a line or outline is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// Line color.
    pub color: Color,
    /// Line width in DIPs.
    pub width: f32,
    /// Dash pattern; `None` draws a solid line.
    pub dash: Option<Dash>,
    /// Whether line ends are rounded (otherwise they are cut flat).
    pub round_caps: bool,
}

impl Stroke {
    /// Creates a solid stroke with flat ends.
    #[must_use]
    pub const fn solid(color: Color, width: f32) -> Self {
        Self {
            color,
            width,
            dash: None,
            round_caps: false,
        }
    }

    /// Returns the same stroke with rounded ends.
    #[must_use]
    pub const fn rounded(self) -> Self {
        Self {
            round_caps: true,
            ..self
        }
    }

    /// Returns the same stroke with a dash pattern.
    #[must_use]
    pub const fn dashed(self, dash: Dash) -> Self {
        Self {
            dash: Some(dash),
            ..self
        }
    }
}

/// A color that changes linearly from `start` to `end`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearGradient {
    /// Where the gradient has color `from`.
    pub start: Point,
    /// Where the gradient has color `to`.
    pub end: Point,
    /// Color at `start` and before it.
    pub from: Color,
    /// Color at `end` and after it.
    pub to: Color,
}

/// What the inside of a shape is painted with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    /// One color.
    Solid(Color),
    /// A linear gradient.
    Gradient(LinearGradient),
}

/// Where the colors of [`Canvas::fill_blend`] go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendWay {
    /// From left to right.
    Across,
    /// From top to bottom.
    Down,
}

/// Measures text. Layout needs this before anything is drawn.
pub trait TextMeasure {
    /// Returns the size of `text` in `style` when wrapped at `max_width`.
    fn measure_text(&mut self, text: &str, style: &TextStyle, max_width: f32) -> Size;
}

/// A surface widgets draw on.
pub trait Canvas: TextMeasure {
    /// Fills a rectangle with corners of radius `radius` (0 for sharp).
    fn fill_rect(&mut self, rect: Rect, radius: f32, fill: Fill);

    /// Fills a rectangle with corners of radius `radius` (0 for sharp) with `colors` that
    /// pass into each other, at equal distances from one edge to the other. Such colors are
    /// always one shape, never single squares.
    fn fill_blend(&mut self, rect: Rect, radius: f32, colors: &[Color], way: BlendWay);

    /// Draws the outline of a rectangle with corners of radius `radius`.
    ///
    /// The line is centred on the rectangle's edge.
    fn stroke_rect(&mut self, rect: Rect, radius: f32, stroke: Stroke);

    /// Draws a straight line.
    fn line(&mut self, from: Point, to: Point, stroke: Stroke);

    /// Draws connected straight lines through `points`.
    fn polyline(&mut self, points: &[Point], stroke: Stroke);

    /// Fills the area between `points`, connected by straight lines, and the
    /// horizontal line at `baseline`.
    fn fill_area(&mut self, points: &[Point], baseline: f32, fill: Fill);

    /// Draws part of a circle.
    ///
    /// Angles are in degrees, clockwise, with 0 at the top ("12 o'clock").
    /// A `sweep_degrees` of 360 or more draws the full circle.
    fn arc(
        &mut self,
        center: Point,
        radius: f32,
        start_degrees: f32,
        sweep_degrees: f32,
        stroke: Stroke,
    );

    /// Fills the closed shape of `steps` with `fill` and draws its outline with `stroke`,
    /// where `placing` puts it. What two outlines share is a hole, as in
    /// [`contains`](crate::path::contains). `placing` moves only the steps: the width of the
    /// line and the ends of a gradient are in DIPs of the window.
    ///
    /// Steps that do not begin with a [`Step::Move`] paint nothing.
    fn path(
        &mut self,
        steps: &[Step],
        placing: Placing,
        fill: Option<Fill>,
        stroke: Option<Stroke>,
    );

    /// Draws `text` inside `rect`, wrapped at its width and centred
    /// vertically.
    fn text(&mut self, text: &str, rect: Rect, style: &TextStyle);

    /// Draws `text` on one line inside `rect`, centred vertically; text
    /// wider than `rect` is cut and ends with an ellipsis.
    fn text_trimmed(&mut self, text: &str, rect: Rect, style: &TextStyle);

    /// Draws an icon of `size` DIPs, centred in `rect`.
    fn icon(&mut self, glyph: Glyph, rect: Rect, size: f32, color: Color);

    /// Limits everything drawn until the matching [`Canvas::pop_clip`] to
    /// `rect`, within the clips already set.
    fn push_clip(&mut self, rect: Rect);

    /// Removes the clip set by the last [`Canvas::push_clip`].
    fn pop_clip(&mut self);
}

/// One call made on a [`RecordingCanvas`].
#[derive(Debug, Clone, PartialEq)]
pub enum DrawCall {
    /// [`Canvas::fill_rect`].
    FillRect {
        /// Rectangle.
        rect: Rect,
        /// Corner radius.
        radius: f32,
        /// Paint.
        fill: Fill,
    },
    /// [`Canvas::fill_blend`].
    FillBlend {
        /// Rectangle.
        rect: Rect,
        /// Corner radius.
        radius: f32,
        /// Colors in their order.
        colors: Vec<Color>,
        /// Where they go.
        way: BlendWay,
    },
    /// [`Canvas::stroke_rect`].
    StrokeRect {
        /// Rectangle.
        rect: Rect,
        /// Corner radius.
        radius: f32,
        /// Line.
        stroke: Stroke,
    },
    /// [`Canvas::line`].
    Line {
        /// Start.
        from: Point,
        /// End.
        to: Point,
        /// Line.
        stroke: Stroke,
    },
    /// [`Canvas::polyline`].
    Polyline {
        /// Corner points.
        points: Vec<Point>,
        /// Line.
        stroke: Stroke,
    },
    /// [`Canvas::fill_area`].
    FillArea {
        /// The points of the line above the area.
        points: Vec<Point>,
        /// Where the area ends.
        baseline: f32,
        /// Paint.
        fill: Fill,
    },
    /// [`Canvas::arc`].
    Arc {
        /// Circle center.
        center: Point,
        /// Circle radius.
        radius: f32,
        /// Start angle in degrees.
        start_degrees: f32,
        /// Sweep in degrees.
        sweep_degrees: f32,
        /// Line.
        stroke: Stroke,
    },
    /// [`Canvas::path`].
    Path {
        /// The steps where they were placed.
        steps: Vec<Step>,
        /// Paint.
        fill: Option<Fill>,
        /// Line.
        stroke: Option<Stroke>,
    },
    /// [`Canvas::text`].
    Text {
        /// The text.
        text: String,
        /// Where it is drawn.
        rect: Rect,
        /// How it looks.
        style: TextStyle,
        /// Whether it is a single line that ends with an ellipsis when too wide.
        trimmed: bool,
    },
    /// [`Canvas::icon`].
    Icon {
        /// The icon.
        glyph: Glyph,
        /// Where it is drawn.
        rect: Rect,
        /// Its size.
        size: f32,
        /// Its color.
        color: Color,
    },
    /// [`Canvas::push_clip`].
    PushClip {
        /// The part that can still be drawn on.
        rect: Rect,
    },
    /// [`Canvas::pop_clip`].
    PopClip,
}

/// A [`Canvas`] that records calls instead of drawing, for tests.
///
/// Text is measured with a simple estimate (every character is half as wide
/// as the font size), so layouts are deterministic on every machine.
#[derive(Debug, Default)]
pub struct RecordingCanvas {
    calls: Vec<DrawCall>,
}

impl RecordingCanvas {
    /// Creates an empty recording.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns every call made so far, in order.
    #[must_use]
    pub fn calls(&self) -> &[DrawCall] {
        &self.calls
    }

    /// Returns the strings drawn with [`Canvas::text`], in order.
    #[must_use]
    pub fn texts(&self) -> Vec<&str> {
        self.calls
            .iter()
            .filter_map(|call| match call {
                DrawCall::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Returns the colors of every [`Canvas::fill_rect`] with a solid fill.
    #[must_use]
    pub fn fill_colors(&self) -> Vec<Color> {
        self.calls
            .iter()
            .filter_map(|call| match call {
                DrawCall::FillRect {
                    fill: Fill::Solid(color),
                    ..
                } => Some(*color),
                _ => None,
            })
            .collect()
    }
}

impl TextMeasure for RecordingCanvas {
    fn measure_text(&mut self, text: &str, style: &TextStyle, max_width: f32) -> Size {
        let char_count = u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
        let line_height = style.size * 1.25;
        let width = f32::from(char_count) * style.size * 0.5;
        if max_width > 0.0 && width > max_width {
            let lines = (width / max_width).ceil();
            Size::new(max_width, lines * line_height)
        } else {
            Size::new(width, line_height)
        }
    }
}

impl Canvas for RecordingCanvas {
    fn fill_rect(&mut self, rect: Rect, radius: f32, fill: Fill) {
        self.calls.push(DrawCall::FillRect { rect, radius, fill });
    }

    fn fill_blend(&mut self, rect: Rect, radius: f32, colors: &[Color], way: BlendWay) {
        self.calls.push(DrawCall::FillBlend {
            rect,
            radius,
            colors: colors.to_vec(),
            way,
        });
    }

    fn stroke_rect(&mut self, rect: Rect, radius: f32, stroke: Stroke) {
        self.calls.push(DrawCall::StrokeRect {
            rect,
            radius,
            stroke,
        });
    }

    fn line(&mut self, from: Point, to: Point, stroke: Stroke) {
        self.calls.push(DrawCall::Line { from, to, stroke });
    }

    fn polyline(&mut self, points: &[Point], stroke: Stroke) {
        self.calls.push(DrawCall::Polyline {
            points: points.to_vec(),
            stroke,
        });
    }

    fn fill_area(&mut self, points: &[Point], baseline: f32, fill: Fill) {
        self.calls.push(DrawCall::FillArea {
            points: points.to_vec(),
            baseline,
            fill,
        });
    }

    fn arc(
        &mut self,
        center: Point,
        radius: f32,
        start_degrees: f32,
        sweep_degrees: f32,
        stroke: Stroke,
    ) {
        self.calls.push(DrawCall::Arc {
            center,
            radius,
            start_degrees,
            sweep_degrees,
            stroke,
        });
    }

    fn path(
        &mut self,
        steps: &[Step],
        placing: Placing,
        fill: Option<Fill>,
        stroke: Option<Stroke>,
    ) {
        if is_shape(steps) {
            self.calls.push(DrawCall::Path {
                steps: steps.iter().map(|step| step.placed(placing)).collect(),
                fill,
                stroke,
            });
        }
    }

    fn text(&mut self, text: &str, rect: Rect, style: &TextStyle) {
        self.calls.push(DrawCall::Text {
            text: text.to_owned(),
            rect,
            style: *style,
            trimmed: false,
        });
    }

    fn text_trimmed(&mut self, text: &str, rect: Rect, style: &TextStyle) {
        self.calls.push(DrawCall::Text {
            text: text.to_owned(),
            rect,
            style: *style,
            trimmed: true,
        });
    }

    fn icon(&mut self, glyph: Glyph, rect: Rect, size: f32, color: Color) {
        self.calls.push(DrawCall::Icon {
            glyph,
            rect,
            size,
            color,
        });
    }

    fn push_clip(&mut self, rect: Rect) {
        self.calls.push(DrawCall::PushClip { rect });
    }

    fn pop_clip(&mut self) {
        self.calls.push(DrawCall::PopClip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> TextStyle {
        TextStyle {
            family: FontFamily::Text,
            size: 10.0,
            weight: FontWeight::Regular,
            color: Color::TRANSPARENT,
            align: TextAlign::Start,
            is_underlined: false,
        }
    }

    #[test]
    fn recording_canvas_measure_short_text_is_one_line() {
        let mut canvas = RecordingCanvas::new();

        let size = canvas.measure_text("abcd", &style(), 100.0);

        assert_eq!(size, Size::new(20.0, 12.5));
    }

    #[test]
    fn recording_canvas_measure_long_text_wraps() {
        let mut canvas = RecordingCanvas::new();

        let size = canvas.measure_text("abcdefghij", &style(), 20.0);

        assert_eq!(size, Size::new(20.0, 37.5));
    }

    #[test]
    fn recording_canvas_records_calls_in_order() {
        let mut canvas = RecordingCanvas::new();
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);

        canvas.fill_rect(rect, 2.0, Fill::Solid(Color::TRANSPARENT));
        canvas.text("hi", rect, &style());

        assert_eq!(canvas.calls().len(), 2);
        assert_eq!(canvas.fill_colors(), vec![Color::TRANSPARENT]);
        assert_eq!(canvas.texts(), vec!["hi"]);
    }

    #[test]
    fn recording_canvas_keeps_a_path_where_it_was_placed() {
        let mut canvas = RecordingCanvas::new();
        let placing = Placing {
            origin: Point::new(100.0, 50.0),
            scale: 2.0,
            mirrored: true,
        };
        let curve = Step::Curve([1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        let steps = [Step::Move(10.0, 0.0), Step::Line(0.0, 10.0), curve];
        let fill = Some(Fill::Solid(Color::TRANSPARENT));

        canvas.path(&steps, placing, fill, None);
        canvas.path(&steps[1..], placing, fill, None);
        canvas.path(&[], placing, fill, None);

        let placed = vec![
            Step::Move(80.0, 50.0),
            Step::Line(100.0, 70.0),
            Step::Curve([98.0, 54.0, 94.0, 58.0, 90.0, 62.0]),
        ];
        let expected = DrawCall::Path {
            steps: placed,
            fill,
            stroke: None,
        };
        assert_eq!(canvas.calls(), [expected]);
    }

    #[test]
    fn stroke_builders_set_caps_and_dash() {
        let dash = Dash { on: 2.0, off: 3.0 };

        let stroke = Stroke::solid(Color::TRANSPARENT, 1.0)
            .rounded()
            .dashed(dash);

        assert!(stroke.round_caps);
        assert_eq!(stroke.dash, Some(dash));
    }
}
