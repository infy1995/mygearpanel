//! The sidebar: the navigation rail at the left edge of the window.

use crate::element::Element;
use crate::theme::Space;
use crate::widget::{Surface, SurfaceTone};

/// A column with a line on its right edge and the width of the sidebar rail
/// (`Metrics::sidebar_width`), stacking its children vertically.
///
/// Put it in a stretching row next to the content; an
/// [`Element::spacer`] child pushes the children after it to the bottom.
#[derive(Debug)]
pub struct Sidebar<Msg> {
    children: Vec<Element<Msg>>,
}

impl<Msg> Sidebar<Msg> {
    /// Creates an empty sidebar.
    #[must_use]
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    /// Returns the sidebar with `child` added below the existing children.
    #[must_use]
    pub fn child(mut self, child: impl Into<Element<Msg>>) -> Self {
        self.children.push(child.into());
        self
    }
}

impl<Msg> Default for Sidebar<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg> From<Sidebar<Msg>> for Element<Msg> {
    fn from(sidebar: Sidebar<Msg>) -> Self {
        Self::column(sidebar.children)
            .padding(Space::M, Space::L)
            .spacing(Space::L)
            .background(Surface::new(SurfaceTone::Sidebar))
            .width_from_theme(|theme| theme.metrics.sidebar_width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, Fill, RecordingCanvas};
    use crate::element::Length;
    use crate::geometry::{Rect, Size};
    use crate::theme::Theme;
    use crate::widget::Label;
    use crate::widget::test_support::{measure, render};

    #[test]
    fn sidebar_is_as_wide_as_the_rail_however_long_its_content() {
        let theme = Theme::dark();
        let sidebar =
            Sidebar::<u8>::new().child(Label::new("A very long device name that exceeds the rail"));

        let element: Element<u8> = sidebar.into();

        assert_eq!(measure(&element).width, theme.metrics.sidebar_width);
    }

    #[test]
    fn sidebar_paints_the_sidebar_background_square() {
        let theme = Theme::dark();
        let sidebar = Sidebar::<u8>::new().child(Label::new("A"));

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
    fn sidebar_has_a_thin_line_on_its_right_edge() {
        let theme = Theme::dark();
        let (width, line) = (theme.metrics.sidebar_width, theme.metrics.border_width);
        let sidebar = Sidebar::<u8>::new().child(Label::new("A"));

        let (_, canvas) = render(sidebar, Size::new(width, 200.0), None);

        assert!(matches!(
            canvas.calls().get(1),
            Some(DrawCall::FillRect { rect, fill: Fill::Solid(color), .. })
                if *color == theme.colors.line
                    && *rect == Rect::new(width - line, 0.0, line, 200.0)
        ));
    }

    #[test]
    fn sidebar_keeps_its_width_next_to_fill_content_and_pins_the_last_child() {
        let theme = Theme::dark();
        let sidebar = Sidebar::<u8>::new()
            .child(Label::new("Top"))
            .child(Element::spacer())
            .child(Label::new("Bottom"));
        let mut row = Element::row(vec![
            sidebar.into(),
            Element::column(vec![Label::new("Content").into()]).width(Length::Fill),
        ])
        .align(crate::element::Align::Stretch);

        row.layout(
            Rect::new(0.0, 0.0, 600.0, 300.0),
            &mut RecordingCanvas::new(),
            &theme,
        );

        let sidebar = &row.children()[0];
        assert_eq!(sidebar.rect().width, theme.metrics.sidebar_width);
        assert_eq!(sidebar.rect().height, 300.0);
        // A width from the theme replaces an earlier Fill.
        let mut fill_then_theme: Element<()> = Element::row(vec![
            Element::column(vec![Label::new("Rail").into()])
                .width(Length::Fill)
                .width_from_theme(|theme| theme.metrics.sidebar_width),
            Element::column(vec![Label::new("Content").into()]).width(Length::Fill),
        ]);
        fill_then_theme.layout(
            Rect::new(0.0, 0.0, 600.0, 300.0),
            &mut RecordingCanvas::new(),
            &theme,
        );
        assert_eq!(
            fill_then_theme.children()[0].rect().width,
            theme.metrics.sidebar_width
        );
        assert_eq!(row.children()[1].rect().x, theme.metrics.sidebar_width);
        let bottom = sidebar.children()[2].rect();
        assert!(
            bottom.bottom() > 300.0 - 2.0 * theme.spacing.xl,
            "{bottom:?}"
        );
    }

    #[test]
    fn sidebar_with_an_explicit_fill_width_takes_its_share_not_the_rail_width() {
        let theme = Theme::dark();
        let sidebar: Element<u8> = Sidebar::new().child(Label::new("A")).into();
        let mut row = Element::row(vec![sidebar.width(Length::Fill), Element::spacer()]);

        row.layout(
            Rect::new(0.0, 0.0, 600.0, 100.0),
            &mut RecordingCanvas::new(),
            &theme,
        );

        assert_eq!(row.children()[0].rect().width, 300.0);
    }
}
