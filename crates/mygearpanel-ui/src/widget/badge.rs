//! A small tinted note with an icon, e.g. the state of what a card shows.

use crate::element::{Align, Element};
use crate::theme::{Glyph, Space};
use crate::widget::{Icon, IconTone, Label, Surface, SurfaceTone};

/// A state that needs attention but is no failure, as a short text next to
/// an icon; put it beside a title with
/// [`Card::badge`](crate::widget::Card::badge).
#[derive(Debug, Clone)]
pub struct Badge {
    glyph: Glyph,
    text: String,
}

impl Badge {
    /// Creates a badge with `glyph` before `text`.
    pub fn new(glyph: Glyph, text: impl Into<String>) -> Self {
        Self {
            glyph,
            text: text.into(),
        }
    }
}

impl<Msg> From<Badge> for Element<Msg> {
    fn from(badge: Badge) -> Self {
        Self::row(vec![
            Icon::new(badge.glyph).tone(IconTone::Warning).into(),
            Label::new(badge.text).into(),
        ])
        // As tall as its text, so a card stays the same when it appears.
        .padding(Space::S, Space::None)
        .spacing(Space::S)
        .align(Align::Center)
        .background(Surface::new(SurfaceTone::Warning))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Size;
    use crate::theme::Theme;
    use crate::widget::test_support::render;

    #[test]
    fn badge_paints_tint_icon_and_text() {
        let theme = Theme::dark();
        let badge: Element<u8> = Badge::new(Glyph::MIC_OFF, "Muted").into();

        let (_, canvas) = render(badge, Size::new(200.0, 40.0), None);

        assert_eq!(canvas.fill_colors(), vec![theme.colors.warning_subtle]);
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::Icon { color, .. } if *color == theme.colors.warning
        )));
        assert_eq!(canvas.texts(), vec!["Muted"]);
    }
}
