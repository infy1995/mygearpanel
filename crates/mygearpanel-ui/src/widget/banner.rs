//! A tinted strip with a message across the page, e.g. a warning.

use crate::element::{Align, Element, Length};
use crate::theme::{Glyph, Space};
use crate::widget::{Button, Icon, IconTone, Label, Surface, SurfaceTone};

/// What a [`Banner`] tells the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerTone {
    /// Something usual that explains the page, e.g. a keyboard that sleeps.
    Note,
    /// Something that needs attention, e.g. another app that may change the
    /// same settings.
    Warning,
    /// Something that failed.
    Danger,
}

/// A full-width message with an icon, tinted by its [`BannerTone`], and an
/// optional action at its end (e.g. "Dismiss").
#[derive(Debug, Clone)]
pub struct Banner<Msg> {
    tone: BannerTone,
    text: String,
    action: Option<(String, Msg)>,
}

impl<Msg> Banner<Msg> {
    /// Creates a calm banner with `text`, for what needs no attention.
    pub fn note(text: impl Into<String>) -> Self {
        Self::new(BannerTone::Note, text.into())
    }

    /// Creates a warning banner with `text`.
    pub fn warning(text: impl Into<String>) -> Self {
        Self::new(BannerTone::Warning, text.into())
    }

    /// Creates a banner about a failure with `text`.
    pub fn danger(text: impl Into<String>) -> Self {
        Self::new(BannerTone::Danger, text.into())
    }

    /// Returns the banner with a link `label` at its end that sends `msg`.
    #[must_use]
    pub fn action(mut self, label: impl Into<String>, msg: Msg) -> Self {
        self.action = Some((label.into(), msg));
        self
    }

    const fn new(tone: BannerTone, text: String) -> Self {
        Self {
            tone,
            text,
            action: None,
        }
    }
}

impl<Msg: 'static> From<Banner<Msg>> for Element<Msg> {
    fn from(banner: Banner<Msg>) -> Self {
        let (glyph, icon_tone, surface_tone) = match banner.tone {
            BannerTone::Note => (Glyph::INFO, IconTone::Muted, SurfaceTone::Card),
            BannerTone::Warning => (Glyph::WARNING, IconTone::Warning, SurfaceTone::Warning),
            BannerTone::Danger => (Glyph::ERROR, IconTone::Danger, SurfaceTone::Danger),
        };
        let mut children = vec![
            Icon::new(glyph).tone(icon_tone).into(),
            Element::from(Label::new(banner.text)).width(Length::Fill),
        ];
        if let Some((label, msg)) = banner.action {
            children.push(Button::link(label).on_click(msg).into());
        }
        Self::row(children)
            .padding(Space::L, Space::M)
            .spacing(Space::M)
            .align(Align::Center)
            .width(Length::Fill)
            .background(Surface::new(surface_tone))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::{Point, Size};
    use crate::theme::Theme;
    use crate::widget::test_support::{message_at, render};

    #[test]
    fn banner_warning_paints_tint_icon_and_text() {
        let theme = Theme::dark();

        let (_, canvas) = render(
            Banner::<u8>::warning("G HUB is running"),
            Size::new(400.0, 40.0),
            None,
        );

        assert_eq!(canvas.fill_colors(), vec![theme.colors.warning_subtle]);
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::Icon { color, .. } if *color == theme.colors.warning
        )));
        assert_eq!(canvas.texts(), vec!["G HUB is running"]);
    }

    #[test]
    fn banner_note_looks_like_a_card_and_not_like_a_warning() {
        let theme = Theme::dark();

        let (_, canvas) = render(Banner::<u8>::note("Asleep"), Size::new(400.0, 40.0), None);

        assert_eq!(canvas.fill_colors(), vec![theme.colors.surface]);
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::Icon { glyph: Glyph::INFO, color, .. } if *color == theme.colors.text_muted
        )));
    }

    #[test]
    fn banner_danger_uses_danger_tint() {
        let theme = Theme::dark();

        let (_, canvas) = render(Banner::<u8>::danger("Failed"), Size::new(400.0, 40.0), None);

        assert_eq!(canvas.fill_colors(), vec![theme.colors.danger_subtle]);
    }

    #[test]
    fn banner_action_click_sends_message() {
        let (element, _) = render(
            Banner::danger("Failed").action("Dismiss", 7),
            Size::new(400.0, 40.0),
            None,
        );
        let action = element.children()[2].rect().center();

        assert_eq!(message_at(&element, action), Some(7));
        assert_eq!(message_at(&element, Point::new(5.0, 5.0)), None);
    }
}
