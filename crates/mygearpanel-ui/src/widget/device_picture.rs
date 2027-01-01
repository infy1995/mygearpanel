//! The outline of a kind of device.

use crate::canvas::{Canvas, Fill, Stroke, TextMeasure};
use crate::element::{Draw, Element, State};
use crate::geometry::{Point, Rect, Size};
use crate::path::{Placing, Step};
use crate::tell::Telling;
use crate::theme::{Color, Theme};

/// What a [`DevicePicture`] shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PictureKind {
    /// A mouse from above.
    Mouse,
    /// A keyboard from above.
    Keyboard,
    /// A headset from the front.
    Headset,
}

/// A small picture of a device, drawn with thin lines in the color of the text beside it.
///
/// It tells the kind, not the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DevicePicture {
    kind: PictureKind,
}

impl DevicePicture {
    /// Creates the picture of `kind`.
    #[must_use]
    pub const fn new(kind: PictureKind) -> Self {
        Self { kind }
    }

    /// Returns the size of the box that the picture lies in.
    pub(crate) const fn size(self, theme: &Theme) -> Size {
        let metrics = &theme.metrics;
        let width = match self.kind {
            PictureKind::Mouse | PictureKind::Headset => metrics.nav_picture_width,
            PictureKind::Keyboard => metrics.nav_keyboard_width,
        };
        Size::new(width, metrics.nav_picture_height)
    }

    /// Paints the picture in `color` in the middle of `place`.
    pub(crate) fn paint_in(
        self,
        place: Rect,
        color: Color,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let size = self.size(theme);
        let middle = place.center();
        let left = middle.x - size.width / 2.0;
        let top = middle.y - size.height / 2.0;
        let at = |x: f32, y: f32| Point::new(left + x, top + y);
        let frame = |x: f32, y: f32, width: f32, height: f32| {
            Rect::from_origin_size(at(x, y), Size::new(width, height))
        };
        let stroke = Stroke::solid(color, theme.metrics.picture_line);
        match self.kind {
            PictureKind::Mouse => {
                canvas.stroke_rect(frame(7.0, 3.0, 12.0, 20.0), 6.0, stroke);
                canvas.line(at(13.0, 7.0), at(13.0, 11.0), stroke);
            }
            PictureKind::Keyboard => {
                canvas.stroke_rect(frame(2.0, 6.5, 30.0, 13.0), 2.5, stroke);
                for key in [6.0, 11.0, 16.0, 21.0, 26.0] {
                    canvas.line(at(key, 10.5), at(key + 2.0, 10.5), stroke);
                }
                canvas.line(at(10.0, 15.5), at(24.0, 15.5), stroke);
            }
            PictureKind::Headset => {
                canvas.arc(at(13.0, 12.0), 7.5, 270.0, 180.0, stroke);
                for (band, cup) in [(5.5, 3.0), (20.5, 18.0)] {
                    canvas.line(at(band, 11.5), at(band, 14.0), stroke);
                    canvas.stroke_rect(frame(cup, 14.0, 5.0, 8.0), 2.0, stroke);
                }
            }
        }
    }
}

impl Draw for DevicePicture {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        self.size(theme)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        self.paint_in(rect, theme.colors.text, canvas, theme);
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::nothing()
    }
}

impl<Msg> From<DevicePicture> for Element<Msg> {
    fn from(picture: DevicePicture) -> Self {
        Self::leaf(picture)
    }
}

/// Size of a [`PlugPicture`], in DIPs.
const PLUG: Size = Size::new(192.0, 90.0);

/// The cable of a [`PlugPicture`]: there and back again beside itself, as an outline that turns
/// back on one point gets a long tip there.
const CABLE: [Step; 6] = [
    Step::Move(0.0, 69.75),
    Step::Curve([60.0, 69.75, 50.0, 29.75, 110.0, 29.75]),
    Step::Line(140.0, 29.75),
    Step::Line(140.0, 30.25),
    Step::Line(110.0, 30.25),
    Step::Curve([50.0, 30.25, 60.0, 70.25, 0.0, 70.25]),
];

/// A plug on its cable: a large drawing for the place where a device is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlugPicture;

impl Draw for PlugPicture {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, _theme: &Theme) -> Size {
        PLUG
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let middle = rect.center();
        let origin = Point::new(middle.x - PLUG.width / 2.0, middle.y - PLUG.height / 2.0);
        let at = |x: f32, y: f32| Point::new(origin.x + x, origin.y + y);
        let stroke = Stroke::solid(theme.colors.text_muted, 2.0 * theme.metrics.picture_line);
        let placing = Placing {
            origin,
            scale: 1.0,
            mirrored: false,
        };
        canvas.path(&CABLE, placing, None, Some(stroke));
        let plug = Rect::from_origin_size(at(140.0, 16.0), Size::new(34.0, 28.0));
        canvas.fill_rect(plug, 4.0, Fill::Solid(theme.colors.drawing_raised));
        canvas.stroke_rect(plug, 4.0, stroke);
        for y in [23.0, 37.0] {
            canvas.line(at(174.0, y), at(192.0, y), stroke);
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::nothing()
    }
}

impl<Msg> From<PlugPicture> for Element<Msg> {
    fn from(picture: PlugPicture) -> Self {
        Self::leaf(picture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::widget::test_support::{measure, message_at, render};

    #[test]
    fn plug_picture_lies_in_the_middle_of_its_place() {
        let element: Element<()> = PlugPicture.into();
        let place = Size::new(PLUG.width + 100.0, PLUG.height);

        let (_, canvas) = render(element, place, None);

        let prongs: Vec<f32> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::Line { to, .. } => Some(to.x),
                _ => None,
            })
            .collect();
        assert_eq!(prongs, [PLUG.width + 50.0; 2]);
    }

    const KINDS: [PictureKind; 3] = [
        PictureKind::Mouse,
        PictureKind::Keyboard,
        PictureKind::Headset,
    ];

    /// Returns what the lines of `canvas` cover and how each is drawn.
    fn lines(canvas: &RecordingCanvas) -> Vec<(Rect, Stroke)> {
        let around = |rect: Rect, stroke: Stroke| {
            let half = stroke.width / 2.0;
            (rect.inset(-half, -half), stroke)
        };
        let calls = canvas.calls().iter().map(|call| match *call {
            DrawCall::StrokeRect { rect, stroke, .. } => around(rect, stroke),
            DrawCall::Line { from, to, stroke } => {
                let size = Size::new(to.x - from.x, to.y - from.y);
                around(Rect::from_origin_size(from, size), stroke)
            }
            DrawCall::Arc {
                center,
                radius,
                stroke,
                ..
            } => {
                let origin = Point::new(center.x - radius, center.y - radius);
                let size = Size::new(2.0 * radius, radius);
                around(Rect::from_origin_size(origin, size), stroke)
            }
            ref other => panic!("only lines: {other:?}"),
        });
        calls.collect()
    }

    #[test]
    fn device_picture_is_drawn_with_flat_lines_in_the_middle_of_its_place() {
        let theme = Theme::dark();
        for kind in KINDS {
            let mut canvas = RecordingCanvas::new();
            let place = Rect::new(4.0, 100.0, 80.0, 26.0);

            DevicePicture::new(kind).paint_in(place, theme.colors.danger, &mut canvas, &theme);

            let lines = lines(&canvas);
            assert!(!lines.is_empty(), "{kind:?}");
            let stroke = Stroke::solid(theme.colors.danger, theme.metrics.picture_line);
            assert!(lines.iter().all(|line| line.1 == stroke), "{kind:?}");
            let left = lines.iter().map(|line| line.0.x).fold(f32::MAX, f32::min);
            let right = lines.iter().map(|line| line.0.right()).fold(0.0, f32::max);
            let middle = f32::midpoint(left, right);
            assert!((middle - 44.0).abs() < 0.01, "{kind:?}: {left} to {right}");
            for (rect, _) in lines {
                assert!(rect.y >= 100.0 && rect.bottom() <= 126.0, "{rect:?}");
            }
        }
    }

    #[test]
    fn device_picture_of_every_kind_has_the_same_height_and_a_shape_of_its_own() {
        let theme = Theme::dark();
        let mut shapes = Vec::new();
        for kind in KINDS {
            let element: Element<u8> = DevicePicture::new(kind).into();
            let size = measure(&element);
            assert_eq!(size.height, theme.metrics.nav_picture_height, "{kind:?}");

            let (_, canvas) = render::<u8>(DevicePicture::new(kind), size, None);
            assert!(lines(&canvas).iter().all(|line| line.0.x >= 0.0));
            assert!(!shapes.contains(canvas.calls().first().unwrap()));
            shapes.extend(canvas.calls().iter().cloned());
        }
    }

    #[test]
    fn device_picture_is_not_clickable() {
        let picture = DevicePicture::new(PictureKind::Mouse);

        let (element, _) = render::<u8>(picture, Size::new(26.0, 26.0), None);

        assert_eq!(message_at(&element, Point::new(13.0, 13.0)), None);
    }
}
