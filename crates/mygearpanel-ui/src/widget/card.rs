//! A card: the rounded panel that groups related content.

use crate::element::{Align, Element, Length};
use crate::theme::{Space, TextRole, Theme};
use crate::widget::{Badge, HelpButton, Label, Surface, SurfaceTone, Switch};

/// The room between the edge of a card and its content.
const PADDING: Space = Space::L;

/// A rounded, borderless panel with an optional title at its top, stacking
/// its children vertically.
#[derive(Debug)]
pub struct Card<Msg> {
    title: Option<String>,
    switch: Option<Switch<Msg>>,
    badge: Option<Badge>,
    help: Option<HelpButton<Msg>>,
    children: Vec<Element<Msg>>,
}

impl<Msg> Card<Msg> {
    /// Creates an empty card without a title.
    #[must_use]
    pub fn new() -> Self {
        Self {
            title: None,
            switch: None,
            badge: None,
            help: None,
            children: Vec::new(),
        }
    }

    /// Returns the card with `title` above its children, or before them where the
    /// card is wide.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Returns the card with `switch` in place of a title, for one setting
    /// that can be off.
    #[must_use]
    pub fn switch(mut self, switch: Switch<Msg>) -> Self {
        self.switch = Some(switch.as_title());
        self
    }

    /// Returns the card with a [`HelpButton`] after its title, which shows
    /// `text` in a popup while `is_open`; a card without a title or a switch
    /// has no button. `on_toggle` is sent when the popup should open or close.
    #[must_use]
    pub fn help(mut self, text: impl Into<String>, is_open: bool, on_toggle: Msg) -> Self {
        self.help = Some(HelpButton::new(text, is_open, on_toggle));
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

/// Returns how wide a [`Card`] is whose content has `inside` of room.
#[must_use]
pub fn card_width_around(inside: f32, theme: &Theme) -> f32 {
    inside + 2.0 * theme.spacing.get(PADDING)
}

impl<Msg: 'static> From<Card<Msg>> for Element<Msg> {
    fn from(card: Card<Msg>) -> Self {
        let help = card.help;
        if let Some(switch) = card.switch {
            let switch = match help {
                Some(help) => switch.help(help),
                None => switch,
            };
            let mut rows = vec![switch.into()];
            if !card.children.is_empty() {
                // The switch has a line of its own. In a wide card what is below it
                // begins where the controls of the other cards do.
                let options = Self::column(card.children).spacing(Space::M);
                rows.push(Self::titled(Self::column(Vec::new()), options));
            }
            return Self::column(rows)
                .spacing(Space::M)
                .padding(PADDING, PADDING)
                .background(Surface::new(SurfaceTone::Card));
        }
        let children = Self::column(card.children).spacing(Space::M);
        let body = match card.title {
            Some(title) => {
                let key = title.clone();
                let title = Self::from(Label::new(title).role(TextRole::SectionTitle));
                let title = match help {
                    Some(help) => Self::row(vec![title, help.into()])
                        .spacing(Space::Xs)
                        .align(Align::Center),
                    None => title,
                };
                let title = match card.badge {
                    Some(badge) => Self::row(vec![title.width(Length::Fill), badge.into()])
                        .spacing(Space::M)
                        .align(Align::Center)
                        .width(Length::Fill),
                    None => title,
                };
                Self::titled(title.width(Length::Fill), children)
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
            .badge(Badge::quiet(Glyph::MIC_OFF, "Muted"));

        let (element, canvas) = render(card, Size::new(300.0, 100.0), None);

        assert_eq!(canvas.texts(), vec!["Microphone", "Muted"]);
        let line = &element.children()[0].children()[0];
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
        let with_badge = measure(&card().badge(Badge::quiet(Glyph::MIC_OFF, "Muted")).into());

        assert_eq!(plain.height, with_badge.height);
    }

    #[test]
    fn card_with_open_help_is_as_tall_as_without() {
        let height = |is_open| {
            let card = Card::new()
                .title("Rate")
                .child(Label::new("1000"))
                .help("Why", is_open, 4);
            measure(&card.into()).height
        };

        assert_eq!(height(true), height(false));
    }

    #[test]
    fn card_help_of_a_switch_does_not_toggle_it() {
        let theme = Theme::dark();
        let card = Card::new()
            .switch(Switch::new("Gate", true).on_toggle(1))
            .help("Why", false, 4);

        let (element, canvas) = render(card, Size::new(300.0, 80.0), None);

        assert_eq!(canvas.texts(), vec!["Gate"]);
        let switch = &element.children()[0];
        let help = switch.children()[1].rect();
        assert_eq!(message_at(&element, help.center()), Some(4));
        let track = Point::new(switch.rect().right() - 5.0, help.center().y);
        assert_eq!(message_at(&element, track), Some(1));
        assert_eq!(switch.rect().right(), 300.0 - theme.spacing.l);
    }

    #[test]
    fn wide_card_has_the_options_of_its_switch_where_other_cards_have_controls() {
        let left = |card: Card<u8>| {
            let (_, canvas) = render(card, Size::new(1240.0, 100.0), None);
            let calls = canvas.calls().iter();
            let mut places = calls.filter_map(|call| match call {
                DrawCall::Text { text, rect, .. } if text == "Level" => Some(rect.x),
                _ => None,
            });
            places.next().unwrap()
        };
        let titled = left(Card::new().title("Rate").child(Label::new("Level")));
        let switch = Switch::new("Gate", true);
        let switched = left(Card::new().switch(switch).child(Label::new("Level")));

        assert_eq!(switched, titled);
        assert!(titled > Theme::dark().metrics.title_width);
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
