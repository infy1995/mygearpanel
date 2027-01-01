//! A small filled note for a state that needs attention, e.g. a low battery.

use crate::canvas::{Canvas, Fill, FontWeight, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::Telling;
use crate::theme::{Glyph, TextRole, Theme};

/// The space above and below the line of text.
const ROOM: f32 = 1.0;

/// A state that needs attention but is no failure, as a short text on a fill; put it beside
/// the name of a device with [`PageHead::badge`](crate::widget::PageHead::badge), or beside
/// the title of a group with [`Group::badge`](crate::widget::Group::badge). It is one DIP higher
/// than its line of text above and below.
#[derive(Debug, Clone)]
pub struct Badge {
    sign: Option<Glyph>,
    text: String,
    told: Option<String>,
}

impl Badge {
    /// Creates a badge for what needs attention soon: `text` on a fill in the warning
    /// color, without a sign.
    pub fn warning(text: impl Into<String>) -> Self {
        Self {
            sign: None,
            told: None,
            text: text.into(),
        }
    }

    /// Creates a calmer badge: `glyph` in the warning color before `text`, on the fill of
    /// a control.
    pub fn quiet(glyph: Glyph, text: impl Into<String>) -> Self {
        Self {
            sign: Some(glyph),
            told: None,
            text: text.into(),
        }
    }

    /// Returns the badge told to a screen reader as `text`, where its own says too little.
    #[must_use]
    pub fn told(mut self, text: impl Into<String>) -> Self {
        self.told = Some(text.into());
        self
    }

    /// Returns what a screen reader is told for the badge.
    pub(super) fn told_text(&self) -> &str {
        self.told.as_deref().unwrap_or(&self.text)
    }

    fn style(&self, theme: &Theme) -> TextStyle {
        let colors = &theme.colors;
        let color = if self.sign.is_some() {
            colors.text
        } else {
            colors.text_on_accent
        };
        TextStyle {
            color,
            weight: FontWeight::Semibold,
            ..theme.text_style(TextRole::Caption)
        }
    }

    /// Returns the room of the sign and of the gap after it.
    fn sign_room(&self, theme: &Theme) -> f32 {
        let room = theme.metrics.icon_size_small + theme.spacing.xs;
        self.sign.map_or(0.0, |_| room)
    }
}

impl Draw for Badge {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let line = text.measure_text(&self.text, &self.style(theme), f32::INFINITY);
        let width = 2.0 * theme.spacing.s + self.sign_room(theme) + line.width;
        Size::new(width, line.height + 2.0 * ROOM)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let colors = &theme.colors;
        let fill = if self.sign.is_some() {
            colors.control
        } else {
            colors.warning
        };
        canvas.fill_rect(rect, theme.radii.small, Fill::Solid(fill));
        let mut x = rect.x + theme.spacing.s;
        if let Some(glyph) = self.sign {
            let size = theme.metrics.icon_size_small;
            let sign = Rect::new(x, rect.y + (rect.height - size) / 2.0, size, size);
            canvas.icon(glyph, sign, size, colors.warning);
            x += self.sign_room(theme);
        }
        let width = rect.right() - theme.spacing.s - x;
        let line = Rect::new(x, rect.y + ROOM, width, rect.height - 2.0 * ROOM);
        canvas.text(&self.text, line, &self.style(theme));
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::text(self.told_text())
    }
}

impl<Msg> From<Badge> for Element<Msg> {
    fn from(badge: Badge) -> Self {
        Self::leaf(badge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, Fill, FontWeight, RecordingCanvas, TextMeasure};
    use crate::geometry::{Rect, Size};
    use crate::theme::{Glyph, TextRole, Theme};
    use crate::widget::test_support::render;

    /// Returns the calls of `badge` at its own size, and that size.
    fn paint(badge: Badge) -> (Vec<DrawCall>, Size) {
        let theme = Theme::dark();
        let badge: Element<u8> = badge.into();
        let size = badge.measure(Size::new(300.0, 40.0), &mut RecordingCanvas::new(), &theme);
        let (_, canvas) = render(badge, size, None);
        (canvas.calls().to_vec(), size)
    }

    /// Returns how high a line of the text of a badge is, and how wide `text` is in it.
    fn line(text: &str) -> Size {
        let theme = Theme::dark();
        let style = theme.text_style(TextRole::Caption);
        RecordingCanvas::new().measure_text(text, &style, f32::INFINITY)
    }

    #[test]
    fn badge_of_a_warning_is_filled_with_its_color_and_has_no_sign() {
        let theme = Theme::dark();

        let (calls, size) = paint(Badge::warning("Low battery, 15%"));

        let text = line("Low battery, 15%");
        assert_eq!(size, Size::new(text.width + 16.0, text.height + 2.0));
        let [
            DrawCall::FillRect { rect, radius, fill },
            DrawCall::Text { text, style, .. },
        ] = &calls[..]
        else {
            panic!("{calls:?}");
        };
        assert_eq!(*rect, Rect::new(0.0, 0.0, size.width, size.height));
        assert_eq!(*radius, theme.radii.small);
        assert_eq!(*fill, Fill::Solid(theme.colors.warning));
        assert_eq!(text, "Low battery, 15%");
        assert_eq!(style.color, theme.colors.text_on_accent);
        assert_eq!(style.size, theme.font_sizes.caption);
        assert_eq!(style.weight, FontWeight::Semibold);
    }

    #[test]
    fn badge_is_told_by_the_text_for_it() {
        let badge = Badge::warning("15%").told("Low battery, 15%");

        let telling = badge.tell(Rect::default(), &Theme::dark());

        assert_eq!(telling, Telling::text("Low battery, 15%"));
    }

    #[test]
    fn badge_that_is_quiet_has_a_sign_in_the_warning_color_on_the_fill_of_a_control() {
        let theme = Theme::dark();

        let (calls, size) = paint(Badge::quiet(Glyph::MIC_OFF, "Muted"));

        // The sign, then the gap, then the text.
        assert_eq!(size.width, 8.0 + 14.0 + 4.0 + line("Muted").width + 8.0);
        assert_eq!(size.height, paint(Badge::warning("Muted")).1.height);
        let [
            DrawCall::FillRect { radius, fill, .. },
            DrawCall::Icon {
                glyph,
                rect: sign,
                size: sign_size,
                color: sign_color,
            },
            DrawCall::Text {
                text,
                rect: words,
                style,
                ..
            },
        ] = &calls[..]
        else {
            panic!("{calls:?}");
        };
        assert_eq!(*radius, theme.radii.small);
        assert_eq!(*fill, Fill::Solid(theme.colors.control));
        assert_eq!(*glyph, Glyph::MIC_OFF);
        assert_eq!((*sign_size, *sign_color), (14.0, theme.colors.warning));
        assert_eq!((sign.x, words.x), (8.0, sign.right() + 4.0));
        assert_eq!(text, "Muted");
        assert_eq!(style.color, theme.colors.text);
        assert_eq!(style.weight, FontWeight::Semibold);
    }
}
