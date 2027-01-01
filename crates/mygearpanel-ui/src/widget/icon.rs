//! A glyph of the system icon font.

use crate::canvas::{Canvas, TextMeasure};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::Telling;
use crate::theme::{Color, Glyph, TextRole, Theme};

/// Which color an [`Icon`] has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconTone {
    /// Like normal text.
    #[default]
    Normal,
    /// Like secondary text.
    Muted,
    /// The color of a good state, e.g. something that is on.
    Success,
    /// The warning color.
    Warning,
    /// The danger color, for failures.
    Danger,
}

impl IconTone {
    /// Returns the color of this tone in `theme`.
    #[must_use]
    pub fn color(self, theme: &Theme) -> Color {
        match self {
            Self::Normal => theme.colors.text,
            Self::Muted => theme.colors.text_muted,
            Self::Success => theme.colors.success,
            Self::Warning => theme.colors.warning,
            Self::Danger => theme.colors.danger,
        }
    }
}

/// An icon, e.g. [`Glyph::MOUSE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Icon {
    glyph: Glyph,
    tone: IconTone,
    large: bool,
    is_on_first_line: bool,
}

impl Icon {
    /// Creates an icon of the size used next to text.
    #[must_use]
    pub const fn new(glyph: Glyph) -> Self {
        Self {
            glyph,
            tone: IconTone::Normal,
            large: false,
            is_on_first_line: false,
        }
    }

    /// Returns the icon as high as a line of body text, to stand on the first line of a text
    /// beside it.
    #[must_use]
    pub const fn on_first_line(mut self) -> Self {
        self.is_on_first_line = true;
        self
    }

    /// Returns the icon in the larger size used for stand-alone icons.
    #[must_use]
    pub const fn large(mut self) -> Self {
        self.large = true;
        self
    }

    /// Returns the icon in color `tone`.
    #[must_use]
    pub const fn tone(mut self, tone: IconTone) -> Self {
        self.tone = tone;
        self
    }

    fn size(self, theme: &Theme) -> f32 {
        if self.large {
            theme.metrics.icon_size_large
        } else {
            theme.metrics.icon_size
        }
    }
}

impl Draw for Icon {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let size = self.size(theme);
        if !self.is_on_first_line {
            return Size::new(size, size);
        }
        let body = theme.text_style(TextRole::Body);
        let line = text.measure_text("A", &body, f32::INFINITY).height;
        Size::new(size, line.max(size))
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        canvas.icon(self.glyph, rect, self.size(theme), self.tone.color(theme));
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        // What it means is in the text beside it.
        Telling::nothing()
    }
}

impl<Msg> From<Icon> for Element<Msg> {
    fn from(icon: Icon) -> Self {
        Self::leaf(icon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::widget::test_support::{measure, message_at, render};

    #[test]
    fn icon_paints_glyph_in_tone_color() {
        let theme = Theme::dark();

        let (_, canvas) = render::<u8>(
            Icon::new(Glyph::MOUSE).tone(IconTone::Success),
            Size::new(16.0, 16.0),
            None,
        );

        assert_eq!(
            canvas.calls(),
            [DrawCall::Icon {
                glyph: Glyph::MOUSE,
                rect: Rect::new(0.0, 0.0, 16.0, 16.0),
                size: theme.metrics.icon_size,
                color: theme.colors.success,
            }]
        );
    }

    #[test]
    fn icon_large_measures_large_size() {
        let theme = Theme::dark();
        let icon: Element<u8> = Icon::new(Glyph::BATTERY).large().into();

        let size = measure(&icon);

        let expected = theme.metrics.icon_size_large;
        assert_eq!(size, Size::new(expected, expected));
    }

    #[test]
    fn icon_is_not_clickable() {
        let (element, _) = render::<u8>(Icon::new(Glyph::INFO), Size::new(16.0, 16.0), None);

        assert_eq!(message_at(&element, Point::new(8.0, 8.0)), None);
    }
}
