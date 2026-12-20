//! The filled background of cards, controls, banners and the sidebar.

use crate::canvas::{Canvas, Fill, TextMeasure};
use crate::element::{Draw, State};
use crate::geometry::{Rect, Size};
use crate::theme::Theme;

/// Which surface color a [`Surface`] uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceTone {
    /// A card on the window background.
    Card,
    /// A control (e.g. the track of a segmented control) on a card.
    Control,
    /// The sidebar navigation rail along the left edge of the window.
    Sidebar,
    /// A message that needs attention, tinted with the warning color.
    Warning,
    /// A message about a failure, tinted with the danger color.
    Danger,
}

/// A borderless filled rectangle, used as the background of a stack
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
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        match self.tone {
            SurfaceTone::Sidebar => Size::new(theme.metrics.sidebar_width, 0.0),
            SurfaceTone::Card
            | SurfaceTone::Control
            | SurfaceTone::Warning
            | SurfaceTone::Danger => Size::ZERO,
        }
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let (color, radius) = match (self.tone, state.hovered) {
            (SurfaceTone::Card, false) => (colors.surface, theme.radii.large),
            (SurfaceTone::Card, true) => (colors.surface_hover, theme.radii.large),
            (SurfaceTone::Control, _) => (
                colors.control_pressed,
                theme.radii.full.min(rect.height / 2.0),
            ),
            (SurfaceTone::Sidebar, _) => (colors.sidebar, 0.0),
            (SurfaceTone::Warning, _) => (colors.warning_subtle, theme.radii.medium),
            (SurfaceTone::Danger, _) => (colors.danger_subtle, theme.radii.medium),
        };
        canvas.fill_rect(rect, radius, Fill::Solid(color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::element::Element;
    use crate::geometry::{Point, Size};
    use crate::widget::Label;
    use crate::widget::test_support::{measure, message_at, render};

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
    fn surface_sidebar_measures_to_sidebar_width_and_fills_square() {
        let theme = Theme::dark();
        let sidebar: Element<u8> = Element::column(vec![
            Label::new("A very long device name that exceeds the sidebar width").into(),
        ])
        .background(Surface::new(SurfaceTone::Sidebar));

        assert_eq!(measure(&sidebar).width, theme.metrics.sidebar_width);

        let (_, canvas) = render(sidebar, Size::new(theme.metrics.sidebar_width, 200.0), None);

        assert!(matches!(
            canvas.calls().first(),
            Some(DrawCall::FillRect {
                radius: 0.0,
                fill: Fill::Solid(color),
                ..
            }) if *color == theme.colors.sidebar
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
}
