//! The filled background of cards, controls, banners and the sidebar.

use crate::canvas::{Canvas, Fill, Stroke};
use crate::element::{Draw, State};
use crate::geometry::Rect;
use crate::theme::Theme;

/// Which surface color a [`Surface`] uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceTone {
    /// A card on the window background.
    Card,
    /// The sidebar navigation rail along the left edge of the window, with a line
    /// between it and the page.
    Sidebar,
    /// A popup above the page, outlined because it can lie on a card.
    Popup,
    /// A message across the page; only its icon is colored.
    Message,
    /// A badge on something that needs attention, tinted with the warning color.
    Warning,
    /// A message about a failure, on a color of its own.
    Danger,
}

/// A filled rectangle, used as the background of a stack
/// ([`Element::background`](crate::Element::background)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Surface {
    tone: SurfaceTone,
}

impl Surface {
    /// Creates a surface of `tone`.
    #[must_use]
    pub const fn new(tone: SurfaceTone) -> Self {
        Self { tone }
    }
}

impl Draw for Surface {
    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let (color, radius) = match (self.tone, state.hovered) {
            (SurfaceTone::Card, false) => (colors.surface, theme.radii.large),
            (SurfaceTone::Card, true) => (colors.surface_hover, theme.radii.large),
            (SurfaceTone::Popup, _) => (colors.control, theme.radii.large),
            (SurfaceTone::Sidebar, _) => (colors.sidebar, 0.0),
            (SurfaceTone::Message, _) => (colors.control, theme.radii.medium),
            (SurfaceTone::Warning, _) => (colors.warning_subtle, theme.radii.medium),
            (SurfaceTone::Danger, _) => (colors.failure_surface, theme.radii.medium),
        };
        canvas.fill_rect(rect, radius, Fill::Solid(color));
        if self.tone == SurfaceTone::Sidebar {
            // The page beside it has the same color.
            let width = theme.metrics.border_width;
            let edge = Rect::new(rect.right() - width, rect.y, width, rect.height);
            canvas.fill_rect(edge, 0.0, Fill::Solid(colors.line));
        }
        if self.tone == SurfaceTone::Popup {
            let width = theme.metrics.border_width;
            canvas.stroke_rect(
                rect.inset(width / 2.0, width / 2.0),
                radius,
                Stroke::solid(colors.text_muted, width),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::element::Element;
    use crate::geometry::{Point, Size};
    use crate::widget::test_support::{message_at, render};

    #[test]
    fn surface_paints_fill_without_border() {
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();

        Surface::new(SurfaceTone::Card).paint(
            Rect::new(0.0, 0.0, 10.0, 10.0),
            &mut canvas,
            &theme,
            State::default(),
        );

        assert_eq!(canvas.fill_colors(), vec![theme.colors.surface]);
        assert_eq!(canvas.calls().len(), 1);
        assert!(matches!(
            canvas.calls()[0],
            DrawCall::FillRect { radius, .. } if (radius - theme.radii.large).abs() < 0.01
        ));
    }

    #[test]
    fn surface_of_clickable_stack_lightens_on_hover() {
        let theme = Theme::dark();
        let stack: Element<u8> = Element::column(vec![])
            .background(Surface::new(SurfaceTone::Card))
            .width(crate::Length::Fill)
            .height(crate::Length::Fill)
            .on_click(1);

        let (element, canvas) = render(stack, Size::new(20.0, 20.0), Some(Point::new(5.0, 5.0)));

        assert_eq!(canvas.fill_colors(), vec![theme.colors.surface_hover]);
        assert_eq!(message_at(&element, Point::new(5.0, 5.0)), Some(1));
    }

    #[test]
    fn surface_of_a_card_or_a_popup_is_rounder_than_that_of_a_message() {
        let radii = Theme::dark().radii;
        let radius = |tone| {
            let mut canvas = RecordingCanvas::new();
            let rect = Rect::new(0.0, 0.0, 100.0, 40.0);
            Surface::new(tone).paint(rect, &mut canvas, &Theme::dark(), State::default());
            canvas.calls().iter().find_map(|call| match call {
                DrawCall::FillRect { radius, .. } => Some(*radius),
                _ => None,
            })
        };

        assert_eq!((radii.medium, radii.large), (6.0, 8.0));
        for tone in [SurfaceTone::Card, SurfaceTone::Popup] {
            assert_eq!(radius(tone), Some(radii.large), "{tone:?}");
        }
        for tone in [
            SurfaceTone::Message,
            SurfaceTone::Warning,
            SurfaceTone::Danger,
        ] {
            assert_eq!(radius(tone), Some(radii.medium), "{tone:?}");
        }
    }
}
