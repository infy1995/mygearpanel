//! The rounded, bordered background of cards and controls.

use crate::canvas::{Canvas, Fill, Stroke};
use crate::element::{Draw, State};
use crate::geometry::Rect;
use crate::theme::Theme;

/// Which surface color a [`Surface`] uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceTone {
    /// A card on the window background.
    Card,
    /// A control (e.g. the track of a segmented control) on a card.
    Control,
    /// A message that needs attention, tinted with the warning color.
    Warning,
    /// A message about a failure, tinted with the danger color.
    Danger,
}

/// A rounded rectangle with a thin border, used as the background of a
/// stack ([`Element::background`](crate::Element::background)).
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
            (SurfaceTone::Card, false) => (colors.surface, theme.radii.medium),
            (SurfaceTone::Card, true) => (colors.surface_hover, theme.radii.medium),
            (SurfaceTone::Control, _) => (colors.control_pressed, theme.radii.medium),
            (SurfaceTone::Warning, _) => (colors.warning_subtle, theme.radii.medium),
            (SurfaceTone::Danger, _) => (colors.danger_subtle, theme.radii.medium),
        };
        canvas.fill_rect(rect, radius, Fill::Solid(color));
        let border = theme.metrics.border_width;
        // Half a border inwards, so the line lies inside the rectangle.
        canvas.stroke_rect(
            rect.inset(border / 2.0, border / 2.0),
            radius,
            Stroke::solid(colors.border, border),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::RecordingCanvas;
    use crate::element::Element;
    use crate::geometry::{Point, Size};
    use crate::widget::test_support::{message_at, render};

    #[test]
    fn surface_paints_fill_and_border() {
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();

        Surface::new(SurfaceTone::Card).paint(
            Rect::new(0.0, 0.0, 10.0, 10.0),
            &mut canvas,
            &theme,
            State::default(),
        );

        assert_eq!(canvas.fill_colors(), vec![theme.colors.surface]);
        assert_eq!(canvas.calls().len(), 2);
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
}
