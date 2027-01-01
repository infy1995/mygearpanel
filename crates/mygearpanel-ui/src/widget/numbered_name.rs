//! A name on one line with the number that tells it from an equal one.

use crate::canvas::{Canvas, TextAlign, TextMeasure, TextStyle};
use crate::geometry::Rect;
use crate::theme::Theme;

/// A name, and its number if another thing has the same one: "Onionite (2)". Where it does
/// not fit the name is cut, never the number.
#[derive(Debug, Clone)]
pub(super) struct NumberedName {
    pub name: String,
    pub number: Option<usize>,
}

impl NumberedName {
    /// Returns the width of all of it in `style`.
    pub fn width(&self, style: &TextStyle, text: &mut (impl TextMeasure + ?Sized)) -> f32 {
        width_of(&self.whole(), style, text)
    }

    /// Paints it in `line`, at the side that `style` says.
    pub fn paint(&self, line: Rect, style: &TextStyle, canvas: &mut dyn Canvas, theme: &Theme) {
        let whole = self.whole();
        let Some(number) = self
            .number
            .filter(|_| width_of(&whole, style, canvas) > line.width)
        else {
            canvas.text_trimmed(&whole, line, style);
            return;
        };
        let number = format!("({number})");
        let width = width_of(&number, style, canvas);
        let place = Rect::new(line.right() - width, line.y, width, line.height);
        let name = Rect {
            width: (place.x - theme.spacing.xs - line.x).max(0.0),
            ..line
        };
        let align = match style.align {
            // The ellipsis stands beside the number.
            TextAlign::Center => TextAlign::End,
            align => align,
        };
        canvas.text_trimmed(&self.name, name, &style.aligned(align));
        canvas.text_trimmed(&number, place, style);
    }

    /// Returns all of it: "Onionite (2)".
    pub fn whole(&self) -> String {
        match self.number {
            Some(number) => format!("{} ({number})", self.name),
            None => self.name.clone(),
        }
    }
}

/// Returns how wide `content` is on one line.
pub(super) fn width_of(
    content: &str,
    style: &TextStyle,
    text: &mut (impl TextMeasure + ?Sized),
) -> f32 {
    text.measure_text(content, style, f32::INFINITY).width
}
