//! A card: the rounded panel that groups related content.

use crate::element::Element;
use crate::theme::{Space, TextRole};
use crate::widget::{Label, Surface, SurfaceTone};

/// The room between the edge of a card and its content.
const PADDING: Space = Space::L;

/// A rounded, borderless panel with an optional title at its top, stacking
/// its children vertically.
#[derive(Debug)]
pub struct Card<Msg> {
    title: Option<String>,
    children: Vec<Element<Msg>>,
}

impl<Msg> Card<Msg> {
    /// Creates an empty card without a title.
    #[must_use]
    pub fn new() -> Self {
        Self {
            title: None,
            children: Vec::new(),
        }
    }

    /// Returns the card with `title` above its children.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Returns the card with `child` added below the existing children.
    #[must_use]
    pub fn child(mut self, child: impl Into<Element<Msg>>) -> Self {
        self.children.push(child.into());
        self
    }
}

impl<Msg> Default for Card<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg: 'static> From<Card<Msg>> for Element<Msg> {
    fn from(card: Card<Msg>) -> Self {
        let children = Self::column(card.children).spacing(Space::M);
        let body = match card.title {
            Some(title) => {
                let key = title.clone();
                let title = Label::new(title).role(TextRole::SectionTitle);
                Self::column(vec![title.into(), children])
                    .spacing(Space::S)
                    .key(key)
            }
            None => children,
        };
        body.padding(PADDING, PADDING)
            .background(Surface::new(SurfaceTone::Card))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::{Point, Rect, Size};
    use crate::theme::Theme;
    use crate::widget::Label;
    use crate::widget::test_support::{message_at, render};

    #[test]
    fn card_paints_title_inside_borderless_surface() {
        let theme = Theme::dark();
        let card = Card::<u8>::new().title("About").child(Label::new("Text"));

        let (element, canvas) = render(card, Size::new(200.0, 100.0), None);

        assert_eq!(canvas.texts(), vec!["About", "Text"]);
        assert_eq!(canvas.fill_colors(), vec![theme.colors.surface]);
        assert!(
            !canvas
                .calls()
                .iter()
                .any(|call| matches!(call, DrawCall::StrokeRect { .. }))
        );
        let title = element.children()[0].rect();
        assert!(title.y >= theme.spacing.l, "{title:?}");
        assert!(title.bottom() <= element.children()[1].rect().y);
    }

    #[test]
    fn card_pads_its_children() {
        let theme = Theme::dark();
        let card = Card::<u8>::new().child(Label::new("Text"));

        let (element, _) = render(card, Size::new(200.0, 100.0), None);

        let pad = theme.spacing.l;
        let child = element.children()[0].rect();
        assert_eq!(child.origin(), Point::new(pad, pad));
        assert_eq!(child.width, 200.0 - 2.0 * pad);
    }

    #[test]
    fn card_passes_clicks_to_its_children() {
        let card = Card::new().child(Element::from(Label::new("Go")).on_click(7));

        let (element, _) = render(card, Size::new(200.0, 100.0), None);

        let child = element.children()[0].rect();
        assert_eq!(message_at(&element, child.center()), Some(7));
        assert_eq!(message_at(&element, Point::new(1.0, 1.0)), None);
        assert_ne!(child, Rect::default());
    }
}
