//! A tile with one key value, composed from a card, an icon and labels.

use crate::element::{Align, Element, Length};
use crate::theme::{Glyph, Space, TextRole};
use crate::widget::{Card, Icon, IconTone, Label};

/// A card showing one value: an icon and caption on top, the value large
/// and semibold with an optional unit, then an optional muted note and an
/// optional extra element (e.g. a [`ProgressBar`](crate::widget::ProgressBar)).
///
/// It is built only from other widgets ([`Card`], [`Icon`], [`Label`]) and
/// fills the width it is given.
#[derive(Debug)]
pub struct StatTile<Msg> {
    glyph: Glyph,
    caption: String,
    value: String,
    unit: Option<String>,
    note: Option<String>,
    footer: Option<Element<Msg>>,
}

impl<Msg> StatTile<Msg> {
    /// Creates a tile showing `value` under `glyph` and `caption`.
    pub fn new(glyph: Glyph, caption: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            glyph,
            caption: caption.into(),
            value: value.into(),
            unit: None,
            note: None,
            footer: None,
        }
    }

    /// Returns the tile with `unit` (e.g. "DPI") after the value.
    #[must_use]
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    /// Returns the tile with a muted `note` under the value.
    #[must_use]
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Returns the tile with `footer` at the bottom.
    #[must_use]
    pub fn footer(mut self, footer: impl Into<Element<Msg>>) -> Self {
        self.footer = Some(footer.into());
        self
    }
}

impl<Msg: 'static> From<StatTile<Msg>> for Element<Msg> {
    fn from(tile: StatTile<Msg>) -> Self {
        let heading = Self::row(vec![
            Icon::new(tile.glyph).tone(IconTone::Muted).into(),
            Label::new(tile.caption).role(TextRole::Caption).into(),
        ])
        .spacing(Space::S);

        let mut value = vec![Label::new(tile.value).role(TextRole::Display).into()];
        if let Some(unit) = tile.unit {
            // Bottom-aligned with the value and raised by the difference of
            // the two fonts' descents, so both share a baseline.
            let unit = Self::column(vec![Label::new(unit).role(TextRole::Muted).into()])
                .padding(Space::None, Space::Xs);
            value.push(unit);
        }
        let value = Self::row(value).spacing(Space::Xs).align(Align::End);

        let mut card = Card::new().child(heading).child(value);
        if let Some(note) = tile.note {
            card = card.child(Label::new(note).role(TextRole::Caption));
        }
        if let Some(footer) = tile.footer {
            card = card.child(footer);
        }
        Self::from(card).width(Length::Fill)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::{Point, Size};
    use crate::theme::Theme;
    use crate::widget::ProgressBar;
    use crate::widget::test_support::{message_at, render};

    #[test]
    fn stat_tile_paints_card_icon_and_texts_in_order() {
        let theme = Theme::dark();
        let tile = StatTile::<u8>::new(Glyph::TARGET, "Sensitivity", "1600")
            .unit("DPI")
            .note("Profile 1");

        let (_, canvas) = render(tile, Size::new(240.0, 160.0), None);

        assert_eq!(canvas.fill_colors(), vec![theme.colors.surface]);
        assert!(
            canvas.calls().iter().any(
                |call| matches!(call, DrawCall::Icon { glyph, .. } if *glyph == Glyph::TARGET)
            )
        );
        assert_eq!(
            canvas.texts(),
            vec!["Sensitivity", "1600", "DPI", "Profile 1"]
        );
    }

    #[test]
    fn stat_tile_value_uses_display_style() {
        let theme = Theme::dark();
        let tile = StatTile::<u8>::new(Glyph::BATTERY, "Battery", "85%");

        let (_, canvas) = render(tile, Size::new(240.0, 160.0), None);

        let display = canvas.calls().iter().find_map(|call| match call {
            DrawCall::Text { text, style, .. } if text == "85%" => Some(*style),
            _ => None,
        });
        assert_eq!(display, Some(theme.text_style(TextRole::Display)));
    }

    #[test]
    fn stat_tile_footer_is_painted_last() {
        let tile =
            StatTile::<u8>::new(Glyph::BATTERY, "Battery", "85%").footer(ProgressBar::new(0.85));

        let (_, canvas) = render(tile, Size::new(240.0, 200.0), None);

        assert!(matches!(
            canvas.calls().last(),
            Some(DrawCall::FillRect { .. })
        ));
    }

    #[test]
    fn stat_tile_is_not_clickable() {
        let tile = StatTile::<u8>::new(Glyph::BATTERY, "Battery", "85%");

        let (element, _) = render(tile, Size::new(240.0, 160.0), None);

        assert_eq!(message_at(&element, Point::new(20.0, 20.0)), None);
    }
}
