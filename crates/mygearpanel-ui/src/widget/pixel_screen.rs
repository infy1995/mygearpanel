//! A drawing of a small screen on a device, dot by dot.

use std::rc::Rc;

use crate::canvas::{Canvas, Fill, Stroke, TextMeasure};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{Space, Theme};

/// Width and height of one dot, in DIPs.
const DOT: f32 = 3.0;

/// Largest width of the screen with its frame, in DIPs: the dots of a larger one are smaller.
const MAX_WIDTH: f32 = 380.0;

/// Dots in one byte of a picture.
const DOTS_PER_BYTE: usize = 8;

/// A small screen of one color that shows a picture of dots, or is dark. It
/// has a fixed size, at most 380 wide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelScreen {
    columns: u16,
    rows: u16,
    picture: Option<Rc<[u8]>>,
}

impl PixelScreen {
    /// Creates a dark screen with `columns` × `rows` dots.
    #[must_use]
    pub const fn new(columns: u16, rows: u16) -> Self {
        Self {
            columns,
            rows,
            picture: None,
        }
    }

    /// Returns the screen showing `picture`: row by row from the top, eight
    /// dots in a byte, the left one in its highest bit; 1 is lit. Dots beyond
    /// its end stay dark. `None` is a dark screen.
    #[must_use]
    pub fn picture(mut self, picture: Option<impl Into<Rc<[u8]>>>) -> Self {
        self.picture = picture.map(Into::into);
        self
    }

    fn is_lit(&self, column: u16, row: u16) -> bool {
        let stride = usize::from(self.columns).div_ceil(DOTS_PER_BYTE);
        let column = usize::from(column);
        let byte = self
            .picture
            .as_ref()
            .and_then(|picture| picture.get(usize::from(row) * stride + column / DOTS_PER_BYTE));
        byte.is_some_and(|byte| byte & (0x80 >> (column % DOTS_PER_BYTE)) != 0)
    }

    /// Returns what is lit, in dots: the dots side by side in each row and
    /// those below each other in each column. Both are needed, because at a
    /// scale like 125 % dark seams would show between lines that only touch.
    fn lines(&self) -> Vec<Rect> {
        let dots = |x, y, width, height| {
            Rect::new(
                f32::from(x),
                f32::from(y),
                f32::from(width),
                f32::from(height),
            )
        };
        let mut lines = Vec::new();
        for y in 0..self.rows {
            for (x, width) in runs(self.columns, |x| self.is_lit(x, y)) {
                lines.push(dots(x, y, width, 1));
            }
        }
        for x in 0..self.columns {
            for (y, height) in runs(self.rows, |y| self.is_lit(x, y)) {
                if height > 1 {
                    lines.push(dots(x, y, 1, height));
                }
            }
        }
        lines
    }
}

/// Returns the start and length of each run of positions below `count` that
/// are lit.
fn runs(count: u16, is_lit: impl Fn(u16) -> bool) -> Vec<(u16, u16)> {
    let mut runs = Vec::new();
    let mut start = None;
    for at in 0..=count {
        if at < count && is_lit(at) {
            start.get_or_insert(at);
        } else if let Some(first) = start.take() {
            runs.push((first, at - first));
        }
    }
    runs
}

impl Draw for PixelScreen {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let frame = 2.0 * theme.spacing.get(Space::S);
        let width = (f32::from(self.columns) * DOT + frame).min(MAX_WIDTH);
        let dot = (width - frame) / f32::from(self.columns);
        Size::new(width, f32::from(self.rows) * dot + frame)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let (colors, frame) = (&theme.colors, theme.spacing.get(Space::S));
        let radius = theme.radii.small;
        canvas.fill_rect(rect, radius, Fill::Solid(colors.background));
        let stroke = Stroke::solid(colors.line, theme.metrics.border_width);
        canvas.stroke_rect(rect, radius, stroke);
        let dot = ((rect.width - 2.0 * frame) / f32::from(self.columns)).min(DOT);
        for dots in self.lines() {
            let line = Rect::new(
                rect.x + frame + dots.x * dot,
                rect.y + frame + dots.y * dot,
                dots.width * dot,
                dots.height * dot,
            );
            canvas.fill_rect(line, 0.0, Fill::Solid(colors.text));
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::new(Kind::Picture)
    }
}

impl<Msg> From<PixelScreen> for Element<Msg> {
    fn from(screen: PixelScreen) -> Self {
        Self::leaf(screen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::widget::test_support::{measure, message_at, render};

    #[test]
    fn pixel_screen_paints_lit_dots_beside_and_below_each_other_as_lines() {
        let picture = vec![0b0110_0000, 0b0000_0001, 0b0100_0000, 0];
        let screen = PixelScreen::new(16, 2).picture(Some(picture));

        let lines = [
            Rect::new(1.0, 0.0, 2.0, 1.0),
            Rect::new(15.0, 0.0, 1.0, 1.0),
            Rect::new(1.0, 1.0, 1.0, 1.0),
            Rect::new(1.0, 0.0, 1.0, 2.0),
        ];
        assert_eq!(screen.lines(), lines);
        let (_, canvas) = render::<u8>(screen, Size::new(100.0, 100.0), None);
        let text = Fill::Solid(Theme::dark().colors.text);
        let lit = canvas
            .calls()
            .iter()
            .filter(|call| matches!(call, DrawCall::FillRect { fill, .. } if *fill == text));
        assert_eq!(lit.count(), lines.len());
    }

    #[test]
    fn pixel_screen_without_a_picture_is_dark_and_as_large() {
        let dark = PixelScreen::new(16, 2);
        let lit = dark.clone().picture(Some(vec![0xFF]));

        assert_eq!(dark.lines(), []);
        // A picture that is too short leaves the rest dark.
        assert_eq!(lit.lines(), [Rect::new(0.0, 0.0, 8.0, 1.0)]);
        let size = |screen: PixelScreen| measure(&Element::<u8>::from(screen));
        assert_eq!(size(dark), size(lit));
    }

    #[test]
    fn pixel_screen_is_not_clickable() {
        let (element, _) = render::<u8>(PixelScreen::new(16, 2), Size::new(100.0, 50.0), None);

        assert_eq!(message_at(&element, Point::new(10.0, 10.0)), None);
    }
}
