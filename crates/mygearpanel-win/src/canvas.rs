//! [`Canvas`] implemented with Direct2D, for windows and bitmaps alike.

use std::collections::HashMap;

use mygearpanel_ui::canvas::{
    BlendWay, Fill, FontFamily, FontWeight, LinearGradient, Stroke, TextAlign, TextStyle,
};
use mygearpanel_ui::theme::{Color, Glyph};
use mygearpanel_ui::{Canvas, Point, Rect, Size, TextMeasure};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_GAMMA_2_2, D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE, ID2D1Brush, ID2D1Factory,
    ID2D1GeometrySink, ID2D1LinearGradientBrush, ID2D1PathGeometry, ID2D1RenderTarget,
    ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows_numerics::Vector2;

use crate::Error;
use crate::text::{Family, TextSystem};

/// Stroke styles (round caps, dashes) created so far, per factory.
#[derive(Default)]
pub(crate) struct StrokeStyles {
    styles: HashMap<StrokeKey, ID2D1StrokeStyle>,
}

impl StrokeStyles {
    /// Returns the style for `stroke`, or `None` for a solid line with flat
    /// ends (Direct2D's default).
    fn get(&mut self, factory: &ID2D1Factory, stroke: &Stroke) -> Option<ID2D1StrokeStyle> {
        if !stroke.round_caps && stroke.dash.is_none() {
            return None;
        }
        // Direct2D measures dashes in multiples of the stroke width.
        let dashes = stroke.dash.map(|dash| {
            let width = stroke.width.max(f32::EPSILON);
            [dash.on / width, dash.off / width]
        });
        let key = StrokeKey {
            round_caps: stroke.round_caps,
            dashes: dashes.map(|pair| pair.map(f32::to_bits)),
        };
        if let Some(style) = self.styles.get(&key) {
            return Some(style.clone());
        }
        let cap = if stroke.round_caps {
            D2D1_CAP_STYLE_ROUND
        } else {
            D2D1_CAP_STYLE_FLAT
        };
        let properties = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: cap,
            endCap: cap,
            dashCap: cap,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            dashStyle: if dashes.is_some() {
                D2D1_DASH_STYLE_CUSTOM
            } else {
                D2D1_DASH_STYLE_SOLID
            },
            dashOffset: 0.0,
        };
        // SAFETY: `properties` and the dash array outlive the call.
        let style = unsafe {
            factory.CreateStrokeStyle(&raw const properties, dashes.as_ref().map(|d| &d[..]))
        }
        .ok()?;
        self.styles.insert(key, style.clone());
        Some(style)
    }
}

/// Key of the stroke style cache; floats are stored as bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct StrokeKey {
    round_caps: bool,
    dashes: Option<[u32; 2]>,
}

/// What a path is for.
#[derive(Debug, Clone, Copy)]
enum PathKind {
    /// Its line is drawn, from its first point to its last.
    Line,
    /// Its inside is filled.
    Area,
}

/// Draws on a Direct2D render target, between `BeginDraw` and `EndDraw`.
///
/// Drawing calls cannot fail in the [`Canvas`] API: a shape whose resources
/// cannot be created is skipped, and a lost device is reported by `EndDraw`.
pub(crate) struct D2dCanvas<'a> {
    target: &'a ID2D1RenderTarget,
    factory: &'a ID2D1Factory,
    brush: ID2D1SolidColorBrush,
    strokes: &'a mut StrokeStyles,
    text: &'a mut TextSystem,
}

impl<'a> D2dCanvas<'a> {
    /// Creates a canvas drawing on `target`, which `factory` created.
    pub(crate) fn new(
        target: &'a ID2D1RenderTarget,
        factory: &'a ID2D1Factory,
        strokes: &'a mut StrokeStyles,
        text: &'a mut TextSystem,
    ) -> Result<Self, Error> {
        let color = color_f(Color::TRANSPARENT);
        // SAFETY: `color` outlives the call; no brush properties.
        let brush = unsafe { target.CreateSolidColorBrush(&raw const color, None)? };
        Ok(Self {
            target,
            factory,
            brush,
            strokes,
            text,
        })
    }

    /// Returns the shared solid brush, set to `color`.
    fn solid(&self, color: Color) -> &ID2D1SolidColorBrush {
        let color = color_f(color);
        // SAFETY: `color` outlives the call.
        unsafe { self.brush.SetColor(&raw const color) };
        &self.brush
    }

    /// Returns a brush for `fill`, or `None` if it cannot be created.
    fn brush(&self, fill: Fill) -> Option<ID2D1Brush> {
        match fill {
            Fill::Solid(color) => Some(self.solid(color).clone().into()),
            Fill::Gradient(gradient) => self.gradient(&gradient).map(Into::into),
        }
    }

    fn gradient(&self, gradient: &LinearGradient) -> Option<ID2D1LinearGradientBrush> {
        let colors = [gradient.from, gradient.to];
        self.gradient_through(&colors, gradient.start, gradient.end)
    }

    /// Returns a brush that goes through `colors` at equal distances from `start` to `end`.
    fn gradient_through(
        &self,
        colors: &[Color],
        start: Point,
        end: Point,
    ) -> Option<ID2D1LinearGradientBrush> {
        let stops = gradient_stops(colors);
        // SAFETY: `stops` outlives the call.
        let collection = unsafe {
            self.target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        }
        .ok()?;
        let properties = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: vector(start),
            endPoint: vector(end),
        };
        // SAFETY: `properties` and `collection` outlive the call.
        unsafe {
            self.target
                .CreateLinearGradientBrush(&raw const properties, None, &collection)
        }
        .ok()
    }

    /// Strokes `geometry` with `stroke`.
    fn draw_geometry(&mut self, geometry: &ID2D1PathGeometry, stroke: Stroke) {
        let style = self.strokes.get(self.factory, &stroke);
        let brush = self.solid(stroke.color);
        // SAFETY: geometry, brush and style are live COM objects.
        unsafe {
            self.target
                .DrawGeometry(geometry, brush, stroke.width, style.as_ref());
        }
    }

    /// Builds an open path: starts at `start`, then `build` adds segments.
    fn open_path(
        &self,
        start: Point,
        build: impl FnOnce(&ID2D1GeometrySink),
    ) -> Option<ID2D1PathGeometry> {
        self.path(start, PathKind::Line, build)
    }

    /// Builds a path: starts at `start`, then `build` adds segments.
    fn path(
        &self,
        start: Point,
        kind: PathKind,
        build: impl FnOnce(&ID2D1GeometrySink),
    ) -> Option<ID2D1PathGeometry> {
        let (begin, end) = match kind {
            PathKind::Line => (D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN),
            PathKind::Area => (D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED),
        };
        // SAFETY: plain object creation.
        let geometry = unsafe { self.factory.CreatePathGeometry() }.ok()?;
        // SAFETY: the geometry is new and not yet opened.
        let sink = unsafe { geometry.Open() }.ok()?;
        // SAFETY: the sink is open and receives its first figure.
        unsafe { sink.BeginFigure(vector(start), begin) };
        build(&sink);
        // SAFETY: closes the figure begun above.
        unsafe { sink.EndFigure(end) };
        // SAFETY: the sink is open; closing it finishes the geometry.
        unsafe { sink.Close() }.ok()?;
        Some(geometry)
    }

    /// Draws `text` in `rect` with `family`.
    fn draw_text(&mut self, text: &str, rect: Rect, family: Family, style: &TextStyle) {
        self.draw_text_with(text, rect, family, style, false);
    }

    /// Draws `text` like [`Self::draw_text`]; with `trimmed` it stays on one
    /// line and ends with an ellipsis when it does not fit.
    fn draw_text_with(
        &mut self,
        text: &str,
        rect: Rect,
        family: Family,
        style: &TextStyle,
        trimmed: bool,
    ) {
        // Half a DIP of slack on each side, so text measured to exactly
        // this width never wraps because of rounding. Trimmed text never
        // wraps, so it has none and is trimmed (and clipped) at the rect.
        let slack = if trimmed { 0.0 } else { 0.5 };
        let size = (rect.width + 2.0 * slack, rect.height);
        let Ok(layout) = self.text.layout(text, family, style, size, trimmed) else {
            return;
        };
        let brush = self.solid(style.color);
        let options = if trimmed {
            D2D1_DRAW_TEXT_OPTIONS_CLIP
        } else {
            D2D1_DRAW_TEXT_OPTIONS_NONE
        };
        // SAFETY: layout and brush are live COM objects.
        unsafe {
            self.target.DrawTextLayout(
                Vector2::new(rect.x - slack, rect.y),
                &layout,
                brush,
                options,
            );
        }
    }
}

impl TextMeasure for D2dCanvas<'_> {
    fn measure_text(&mut self, text: &str, style: &TextStyle, max_width: f32) -> Size {
        self.text.measure_text(text, style, max_width)
    }
}

impl Canvas for D2dCanvas<'_> {
    fn fill_rect(&mut self, rect: Rect, radius: f32, fill: Fill) {
        let Some(brush) = self.brush(fill) else {
            return;
        };
        let rounded = rounded_rect(rect, radius);
        // SAFETY: `rounded` outlives the call; the brush is live.
        unsafe { self.target.FillRoundedRectangle(&raw const rounded, &brush) };
    }

    fn fill_blend(&mut self, rect: Rect, radius: f32, colors: &[Color], way: BlendWay) {
        let start = Point::new(rect.x, rect.y);
        let end = match way {
            BlendWay::Across => Point::new(rect.right(), rect.y),
            BlendWay::Down => Point::new(rect.x, rect.bottom()),
        };
        let Some(brush) = self.gradient_through(colors, start, end) else {
            return;
        };
        let rounded = rounded_rect(rect, radius);
        // SAFETY: `rounded` outlives the call; the brush is live.
        unsafe { self.target.FillRoundedRectangle(&raw const rounded, &brush) };
    }

    fn stroke_rect(&mut self, rect: Rect, radius: f32, stroke: Stroke) {
        let style = self.strokes.get(self.factory, &stroke);
        let brush = self.solid(stroke.color);
        let rounded = rounded_rect(rect, radius);
        // SAFETY: `rounded` outlives the call; brush and style are live.
        unsafe {
            self.target.DrawRoundedRectangle(
                &raw const rounded,
                brush,
                stroke.width,
                style.as_ref(),
            );
        }
    }

    fn line(&mut self, from: Point, to: Point, stroke: Stroke) {
        let style = self.strokes.get(self.factory, &stroke);
        let brush = self.solid(stroke.color);
        // SAFETY: brush and style are live COM objects.
        unsafe {
            self.target.DrawLine(
                vector(from),
                vector(to),
                brush,
                stroke.width,
                style.as_ref(),
            );
        }
    }

    fn polyline(&mut self, points: &[Point], stroke: Stroke) {
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        let rest: Vec<Vector2> = rest.iter().copied().map(vector).collect();
        let geometry = self.open_path(*first, |sink| {
            // SAFETY: the sink has an open figure; `rest` outlives the call.
            unsafe { sink.AddLines(&rest) };
        });
        if let Some(geometry) = geometry {
            self.draw_geometry(&geometry, stroke);
        }
    }

    fn fill_area(&mut self, points: &[Point], baseline: f32, fill: Fill) {
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return;
        };
        let start = Point::new(first.x, baseline);
        let mut rest: Vec<Vector2> = points.iter().copied().map(vector).collect();
        rest.push(vector(Point::new(last.x, baseline)));
        let geometry = self.path(start, PathKind::Area, |sink| {
            // SAFETY: the sink has an open figure; `rest` outlives the call.
            unsafe { sink.AddLines(&rest) };
        });
        if let Some((geometry, brush)) = geometry.zip(self.brush(fill)) {
            // SAFETY: geometry and brush are live COM objects.
            unsafe { self.target.FillGeometry(&geometry, &brush, None) };
        }
    }

    fn arc(
        &mut self,
        center: Point,
        radius: f32,
        start_degrees: f32,
        sweep_degrees: f32,
        stroke: Stroke,
    ) {
        if sweep_degrees >= 360.0 {
            let style = self.strokes.get(self.factory, &stroke);
            let brush = self.solid(stroke.color);
            let ellipse = D2D1_ELLIPSE {
                point: vector(center),
                radiusX: radius,
                radiusY: radius,
            };
            // SAFETY: `ellipse` outlives the call; brush and style are live.
            unsafe {
                self.target
                    .DrawEllipse(&raw const ellipse, brush, stroke.width, style.as_ref());
            }
            return;
        }
        if sweep_degrees <= 0.0 {
            return;
        }
        let start = point_on_circle(center, radius, start_degrees);
        let end = point_on_circle(center, radius, start_degrees + sweep_degrees);
        let segment = D2D1_ARC_SEGMENT {
            point: vector(end),
            size: D2D_SIZE_F {
                width: radius,
                height: radius,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: if sweep_degrees > 180.0 {
                D2D1_ARC_SIZE_LARGE
            } else {
                D2D1_ARC_SIZE_SMALL
            },
        };
        let geometry = self.open_path(start, |sink| {
            // SAFETY: the sink has an open figure; `segment` outlives the call.
            unsafe { sink.AddArc(&raw const segment) };
        });
        if let Some(geometry) = geometry {
            self.draw_geometry(&geometry, stroke);
        }
    }

    fn text(&mut self, text: &str, rect: Rect, style: &TextStyle) {
        self.draw_text(text, rect, Family::Text, style);
    }

    fn text_trimmed(&mut self, text: &str, rect: Rect, style: &TextStyle) {
        self.draw_text_with(text, rect, Family::Text, style, true);
    }

    fn icon(&mut self, glyph: Glyph, rect: Rect, size: f32, color: Color) {
        let style = TextStyle {
            family: FontFamily::Text,
            size,
            color,
            align: TextAlign::Center,
            weight: FontWeight::Regular,
            is_underlined: false,
        };
        let text = glyph.as_char().to_string();
        self.draw_text(&text, rect, Family::Icon, &style);
    }

    fn push_clip(&mut self, rect: Rect) {
        let rect = rect_f(rect);
        // SAFETY: `rect` outlives the call; `pop_clip` pairs with it.
        unsafe {
            self.target
                .PushAxisAlignedClip(&raw const rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    fn pop_clip(&mut self) {
        // SAFETY: pairs with the PushAxisAlignedClip in `push_clip`.
        unsafe { self.target.PopAxisAlignedClip() };
    }
}

/// Converts a color to Direct2D's floating point form.
pub(crate) fn color_f(color: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(color.r) / 255.0,
        g: f32::from(color.g) / 255.0,
        b: f32::from(color.b) / 255.0,
        a: f32::from(color.a) / 255.0,
    }
}

fn vector(point: Point) -> Vector2 {
    Vector2::new(point.x, point.y)
}

/// Returns a rounded rectangle whose radius fits the rectangle.
fn rounded_rect(rect: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(rect.width / 2.0).min(rect.height / 2.0).max(0.0);
    D2D1_ROUNDED_RECT {
        rect: rect_f(rect),
        radiusX: radius,
        radiusY: radius,
    }
}

/// Converts a rectangle to Direct2D's edges.
fn rect_f(rect: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: rect.x,
        top: rect.y,
        right: rect.right(),
        bottom: rect.bottom(),
    }
}

/// Returns the point at `degrees` (clockwise from the top) on a circle.
fn point_on_circle(center: Point, radius: f32, degrees: f32) -> Point {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Point::new(center.x + radius * sin, center.y - radius * cos)
}

/// Returns `colors` at equal distances from 0 to 1.
fn gradient_stops(colors: &[Color]) -> Vec<D2D1_GRADIENT_STOP> {
    #[expect(clippy::cast_precision_loss, reason = "a few colors")]
    let share = |at: usize| at as f32 / colors.len().saturating_sub(1).max(1) as f32;
    let stops = colors.iter().enumerate();
    stops
        .map(|(at, &color)| D2D1_GRADIENT_STOP {
            position: share(at),
            color: color_f(color),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_on_circle_starts_at_top_and_goes_clockwise() {
        let center = Point::new(10.0, 10.0);

        let top = point_on_circle(center, 5.0, 0.0);
        let right = point_on_circle(center, 5.0, 90.0);

        assert!((top.x - 10.0).abs() < 1e-4 && (top.y - 5.0).abs() < 1e-4);
        assert!((right.x - 15.0).abs() < 1e-4 && (right.y - 10.0).abs() < 1e-4);
    }

    #[test]
    fn rounded_rect_radius_is_limited_to_half_the_height() {
        let rounded = rounded_rect(Rect::new(0.0, 0.0, 100.0, 6.0), 1000.0);

        assert_eq!(rounded.radiusX, 3.0);
    }

    #[test]
    fn gradient_stops_go_from_end_to_end() {
        let places = |count: usize| -> Vec<f32> {
            let colors = vec![Color::from_hex(0xFF_00_00); count];
            let stops = gradient_stops(&colors);
            stops.iter().map(|stop| stop.position).collect()
        };

        assert_eq!(places(0), [0.0; 0]);
        assert_eq!(places(1), [0.0]);
        assert_eq!(places(2), [0.0, 1.0]);
        assert_eq!(places(5), [0.0, 0.25, 0.5, 0.75, 1.0]);
    }

    #[test]
    fn color_f_scales_channels_to_one() {
        let color = color_f(Color::rgba(255, 0, 51, 255));

        assert_eq!((color.r, color.g, color.b, color.a), (1.0, 0.0, 0.2, 1.0));
    }
}
