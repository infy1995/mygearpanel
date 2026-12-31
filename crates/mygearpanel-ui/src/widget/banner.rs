//! A strip with a message across the page, e.g. a warning.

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

/// A full-width message with an icon in the color of its [`BannerTone`] (only a failure
/// colors all of it), and an optional action at its end: a link (e.g. "Dismiss"), or a button for the one thing
/// to do about it (e.g. "Turn on").
#[derive(Debug, Clone)]
pub struct Banner<Msg> {
    tone: BannerTone,
    text: String,
    action: Option<Button<Msg>>,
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
        self.action = Some(Button::link(label).on_click(msg));
        self
    }

    /// Returns the banner with a filled button `label` at its end that sends `msg`,
    /// for what the user most likely wants to do about it.
    #[must_use]
    pub fn button(mut self, label: impl Into<String>, msg: Msg) -> Self {
        self.action = Some(Button::primary(label).on_click(msg));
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
            BannerTone::Note => (Glyph::INFO, IconTone::Muted, SurfaceTone::Message),
            BannerTone::Warning => (Glyph::WARNING, IconTone::Warning, SurfaceTone::Message),
            BannerTone::Danger => (Glyph::ERROR, IconTone::Danger, SurfaceTone::Danger),
        };
        let mut children = vec![
            Icon::new(glyph).tone(icon_tone).into(),
            Element::from(Label::new(banner.text)).width(Length::Fill),
        ];
        children.extend(banner.action.map(Element::from));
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
    fn banner_warning_is_calm_but_for_its_icon() {
        let theme = Theme::dark();

        let (_, canvas) = render(
            Banner::<u8>::warning("G HUB is running"),
            Size::new(400.0, 40.0),
            None,
        );

        assert_eq!(canvas.fill_colors(), vec![theme.colors.control]);
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::Icon { color, .. } if *color == theme.colors.warning
        )));
        assert_eq!(canvas.texts(), vec!["G HUB is running"]);
    }

    #[test]
    fn banner_note_differs_from_a_card_and_has_a_muted_icon() {
        let theme = Theme::dark();

        let (_, canvas) = render(Banner::<u8>::note("Asleep"), Size::new(400.0, 40.0), None);

        assert_eq!(canvas.fill_colors(), vec![theme.colors.control]);
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::Icon { glyph: Glyph::INFO, color, .. } if *color == theme.colors.text_muted
        )));
    }

    #[test]
    fn banner_about_a_failure_is_the_only_colored_one() {
        let theme = Theme::dark();

        let (_, canvas) = render(Banner::<u8>::danger("Failed"), Size::new(400.0, 40.0), None);

        assert_eq!(canvas.fill_colors(), vec![theme.colors.failure_surface]);
    }

    #[test]
    fn banner_button_is_filled_and_sends_its_message() {
        let theme = Theme::dark();
        let banner = Banner::note("Not shown now").button("Turn on", 7);

        let (element, canvas) = render(banner, Size::new(400.0, 40.0), None);

        assert_eq!(
            canvas.fill_colors(),
            [theme.colors.control, theme.colors.accent]
        );
        let button = element.children()[2].rect().center();
        assert_eq!(message_at(&element, button), Some(7));
        assert_eq!(message_at(&element, Point::new(5.0, 5.0)), None);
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
