//! A card: the rounded panel that groups related content.

use crate::element::{Align, Element, Length};
use crate::theme::{Space, TextRole};
use crate::widget::{Badge, Label, Surface, SurfaceTone};

/// A rounded, borderless panel with an optional title at its top, stacking
/// its children vertically.
#[derive(Debug)]
pub struct Card<Msg> {
    title: Option<String>,
    badge: Option<Badge>,
    children: Vec<Element<Msg>>,
}

impl<Msg> Card<Msg> {
    /// Creates an empty card without a title.
    #[must_use]
    pub fn new() -> Self {
        Self {
            title: None,
            badge: None,
            children: Vec::new(),
        }
    }

    /// Returns the card with `title` above its children.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Returns the card with `badge` at the end of the line of its title; a
    /// card without a title does not show it.
    #[must_use]
    pub fn badge(mut self, badge: Badge) -> Self {
        self.badge = Some(badge);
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

impl<Msg> From<Card<Msg>> for Element<Msg> {
    fn from(card: Card<Msg>) -> Self {
        let children = Self::column(card.children).spacing(Space::M);
        let body = match card.title {
            Some(title) => {
                let key = title.clone();
                let title = Self::from(Label::new(title).role(TextRole::SectionTitle));
                let title = match card.badge {
                    Some(badge) => Self::row(vec![title.width(Length::Fill), badge.into()])
                        .spacing(Space::M)
                        .align(Align::Center)
                        .width(Length::Fill),
                    None => title,
                };
                Self::column(vec![title, children])
                    .spacing(Space::S)
                    .key(key)
            }
            None => children,
        };
        body.padding(Space::L, Space::L)
            .background(Surface::new(SurfaceTone::Card))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::{Point, Rect, Size};
    use crate::theme::{Glyph, Theme};
    use crate::widget::test_support::{measure, message_at, render};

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
    fn card_badge_is_at_the_end_of_the_title_line() {
        let theme = Theme::dark();
        let card = Card::<u8>::new()
            .title("Microphone")
            .badge(Badge::new(Glyph::MIC_OFF, "Muted"));

        let (element, canvas) = render(card, Size::new(300.0, 100.0), None);

        assert_eq!(canvas.texts(), vec!["Microphone", "Muted"]);
        let line = &element.children()[0];
        let badge = line.children()[1].rect();
        assert_eq!(badge.right(), 300.0 - theme.spacing.l);
        assert!(line.children()[0].rect().right() <= badge.x);
    }

    #[test]
    fn card_is_equally_tall_with_and_without_a_badge() {
        let card = || {
            Card::<u8>::new()
                .title("Microphone")
                .child(Label::new("Text"))
        };

        let plain = measure(&card().into());
        let with_badge = measure(&card().badge(Badge::new(Glyph::MIC_OFF, "Muted")).into());

        assert_eq!(plain.height, with_badge.height);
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
