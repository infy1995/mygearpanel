//! A strip with a message across the page, e.g. a warning.

use crate::element::{Align, Element, Length};
use crate::tell::Tone;
use crate::theme::{Glyph, Space};
use crate::widget::{Button, Icon, IconTone, Label, Surface, SurfaceTone};

/// The room of a banner [in the panel](Banner::in_panel) above and below what it says.
const PANEL_PADDING: f32 = 10.0;

/// The room under such a banner, before what follows it.
const ROOM_BELOW: f32 = 20.0;

/// The least width of the text of such a banner beside its action.
const LEAST_TEXT: f32 = 180.0;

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
    is_in_panel: bool,
    /// What a screen reader is told for the link.
    told_action: Option<String>,
    /// See [`Self::announced_times`].
    times: u32,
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

    /// Returns the banner whose news is about the `times`-th failure of the same place
    /// ([`Element::announced_times`]).
    #[must_use]
    pub const fn announced_times(mut self, times: u32) -> Self {
        self.times = times;
        self
    }

    /// Returns the banner with a link `label` at its end that sends `msg`. A screen reader is
    /// told the link with the first line of the text, which says what it is about.
    #[must_use]
    pub fn action(mut self, label: impl Into<String>, msg: Msg) -> Self {
        let label = label.into();
        let first = self.text.lines().next().unwrap_or_default();
        self.told_action = Some(format!("{label}: {first}"));
        self.action = Some(Button::link(label).on_click(msg));
        self
    }

    /// Returns the banner with a filled button `label` at its end that sends `msg`,
    /// for what the user most likely wants to do about it.
    #[must_use]
    pub fn button(mut self, label: impl Into<String>, msg: Msg) -> Self {
        self.told_action = None;
        self.action = Some(Button::primary(label).on_click(msg));
        self
    }

    /// Returns the banner as it lies on the panel with the options of a device: with less
    /// padding, at most
    /// [`Metrics::content_max_width`](crate::theme::Metrics::content_max_width) wide, with
    /// its action below the text where that would get narrower than 180,
    /// and with 20 free under it.
    #[must_use]
    pub const fn in_panel(mut self) -> Self {
        self.is_in_panel = true;
        self
    }

    const fn new(tone: BannerTone, text: String) -> Self {
        Self {
            tone,
            text,
            action: None,
            is_in_panel: false,
            told_action: None,
            times: 0,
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
        let tone = match banner.tone {
            BannerTone::Note | BannerTone::Warning => Tone::Polite,
            BannerTone::Danger => Tone::Urgent,
        };
        let sign: Self = Icon::new(glyph).tone(icon_tone).on_first_line().into();
        let words = Self::from(Label::new(banner.text)).width(Length::Fill);
        let action = banner.action.map(Self::from);
        let action = match banner.told_action {
            Some(name) => action.map(|action| action.told(name)),
            None => action,
        };
        if banner.is_in_panel {
            let mut children = vec![sign, words];
            children.extend(action);
            let strip = Self::strip(children, PANEL_PADDING, LEAST_TEXT)
                .background(Surface::new(surface_tone));
            let below = Self::spacer().height(Length::Fixed(ROOM_BELOW));
            return Self::column(vec![strip, below])
                .max_width_from_theme(|theme| theme.metrics.content_max_width)
                .announced(tone, None)
                .announced_times(banner.times);
        }
        // The sign stays with the first line of the text, the action in the middle of both.
        let said = Self::row(vec![sign, words])
            .spacing(Space::M)
            .align(Align::Start)
            .width(Length::Fill);
        let mut children = vec![said];
        children.extend(action);
        Self::row(children)
            .padding(Space::L, Space::M)
            .spacing(Space::M)
            .align(Align::Center)
            .width(Length::Fill)
            .background(Surface::new(surface_tone))
            .announced(tone, None)
            .announced_times(banner.times)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::{Point, Rect, Size};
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
        let button = element.children()[1].rect().center();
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
        let action = element.children()[1].rect().center();

        assert_eq!(message_at(&element, action), Some(7));
        assert_eq!(message_at(&element, Point::new(5.0, 5.0)), None);
    }

    /// Returns a banner in the panel with a button, and its icon, text and button as laid
    /// out in `width`.
    fn in_panel(width: f32) -> (Element<u8>, [Rect; 3]) {
        let banner = Banner::note("The colors wait until MyGearPanel controls the keyboard")
            .button("Turn on", 7)
            .in_panel();
        let (element, _) = render(banner, Size::new(width, 400.0), None);
        let parts = element.children()[0].children();
        let rects = [parts[0].rect(), parts[1].rect(), parts[2].rect()];
        (element, rects)
    }

    #[test]
    fn banner_in_panel_has_its_padding_and_room_below() {
        let (element, canvas) = render(
            Banner::<u8>::note("Asleep").in_panel(),
            Size::new(400.0, 400.0),
            None,
        );

        let strip = &element.children()[0];
        let [icon, text] = [0, 1].map(|at| strip.children()[at].rect());
        assert_eq!((icon.x, text.y), (12.0, 10.0));
        assert_eq!(strip.rect().height, text.height + 20.0);
        let below = element.children()[1].rect();
        assert_eq!((below.y, below.height), (strip.rect().bottom(), 20.0));
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::FillRect { rect, radius, .. }
                if *rect == strip.rect() && (*radius - 6.0).abs() < 0.01
        )));
    }

    #[test]
    fn banner_in_panel_about_a_failure_has_the_tone_of_failures() {
        let theme = Theme::dark();

        let (_, canvas) = render(
            Banner::<u8>::danger("Failed").in_panel(),
            Size::new(400.0, 100.0),
            None,
        );

        assert_eq!(canvas.fill_colors(), vec![theme.colors.failure_surface]);
    }

    #[test]
    fn banner_in_panel_moves_its_button_below_where_the_text_gets_under_180() {
        let (_, [icon, _, button]) = in_panel(700.0);
        // Padding, icon, gap, the least text, gap, button, padding.
        let least = 12.0 + icon.width + 12.0 + 180.0 + 12.0 + button.width + 12.0;

        let (_, [_, text, button]) = in_panel(least);
        assert_eq!(text.width, 180.0);
        assert_eq!(button.x, text.right() + 12.0);
        assert!(button.y < text.bottom(), "{button:?} {text:?}");

        let (element, [icon, text, button]) = in_panel(least - 1.0);
        assert_eq!(button.x, text.x);
        assert_eq!(text.right(), least - 1.0 - 12.0);
        assert_eq!(button.y, text.bottom().max(icon.bottom()) + 8.0);
        assert_eq!(element.children()[0].rect().height, button.bottom() + 10.0);
        assert_eq!(message_at(&element, button.center()), Some(7));
    }

    #[test]
    fn banner_in_panel_is_never_wider_than_the_content() {
        let (element, [_, _, button]) = in_panel(1144.0);

        let widest = Theme::dark().metrics.content_max_width;
        assert_eq!(element.children()[0].rect().width, widest);
        assert_eq!(button.right(), widest - 12.0);
    }

    #[test]
    fn banner_sign_stands_on_the_first_line_of_its_text() {
        let text = "Colors wait until this app controls the keyboard, which it does not do now";
        for banner in [
            Banner::<u8>::warning(text),
            Banner::warning(text).in_panel(),
        ] {
            let (_, canvas) = render(banner, Size::new(240.0, 400.0), None);

            let calls = canvas.calls().iter();
            let sign = calls.clone().find_map(|call| match call {
                DrawCall::Icon { rect, .. } => Some(*rect),
                _ => None,
            });
            let words = calls.clone().find_map(|call| match call {
                DrawCall::Text { rect, .. } => Some(*rect),
                _ => None,
            });
            let (sign, words) = (sign.unwrap(), words.unwrap());
            assert!(words.height > 2.0 * sign.height, "{words:?} {sign:?}");
            // The test canvas makes a line 17.5 high.
            assert!(
                (sign.center().y - words.y - 8.75).abs() < 0.01,
                "{sign:?} {words:?}"
            );
        }
    }
}
