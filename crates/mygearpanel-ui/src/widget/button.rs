//! Buttons: primary, secondary and link.

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Color, Glyph, TextRole, Theme};

/// How prominent a [`Button`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Filled with the accent color: the main action of a card.
    Primary,
    /// A neutral filled button.
    Secondary,
    /// Text only, in the link color.
    Link,
}

/// A clickable button with a label and an optional icon.
///
/// A button without a message ([`Button::on_click`]) is shown disabled.
#[derive(Debug, Clone)]
pub struct Button<Msg> {
    face: ButtonFace,
    on_click: Option<Msg>,
}

impl<Msg> Button<Msg> {
    /// Creates a primary button.
    pub fn primary(label: impl Into<String>) -> Self {
        Self::new(label.into(), ButtonVariant::Primary)
    }

    /// Creates a secondary button.
    pub fn secondary(label: impl Into<String>) -> Self {
        Self::new(label.into(), ButtonVariant::Secondary)
    }

    /// Creates a link.
    pub fn link(label: impl Into<String>) -> Self {
        Self::new(label.into(), ButtonVariant::Link)
    }

    /// Returns the button with `glyph` before its label.
    #[must_use]
    pub fn icon(mut self, glyph: Glyph) -> Self {
        self.face.icon = Some(glyph);
        self
    }

    /// Returns the button sending `msg` when clicked, which enables it.
    #[must_use]
    pub fn on_click(mut self, msg: Msg) -> Self {
        self.on_click = Some(msg);
        self.face.enabled = true;
        self
    }

    fn new(label: String, variant: ButtonVariant) -> Self {
        Self {
            face: ButtonFace {
                label,
                icon: None,
                variant,
                enabled: false,
            },
            on_click: None,
        }
    }
}

impl<Msg: 'static> From<Button<Msg>> for Element<Msg> {
    fn from(button: Button<Msg>) -> Self {
        let key = button.face.label.clone();
        let element = Self::leaf(button.face).key(key);
        match button.on_click {
            Some(msg) => element.on_click(msg),
            None => element,
        }
    }
}

/// What a button paints; the message stays with the element.
#[derive(Debug, Clone)]
struct ButtonFace {
    label: String,
    icon: Option<Glyph>,
    variant: ButtonVariant,
    enabled: bool,
}

impl ButtonFace {
    /// Returns the background color, if the variant has one.
    fn background(&self, theme: &Theme, state: State) -> Option<Color> {
        let colors = &theme.colors;
        match (self.variant, self.enabled) {
            (ButtonVariant::Link, _) => None,
            (ButtonVariant::Primary, true) if state.pressed => Some(colors.accent_pressed),
            (ButtonVariant::Primary, true) if state.hovered => Some(colors.accent_hover),
            (ButtonVariant::Primary, true) => Some(colors.accent),
            (ButtonVariant::Secondary, true) if state.pressed => Some(colors.control_pressed),
            (ButtonVariant::Secondary, true) if state.hovered => Some(colors.control_hover),
            // Disabled buttons and resting secondary buttons.
            (ButtonVariant::Primary, false) | (ButtonVariant::Secondary, _) => Some(colors.control),
        }
    }

    fn text_style(&self, theme: &Theme, state: State) -> TextStyle {
        let colors = &theme.colors;
        let (role, color) = match (self.variant, self.enabled) {
            (_, false) => (TextRole::Control, colors.text_muted),
            (ButtonVariant::Primary, true) => (TextRole::ControlSelected, colors.text_on_accent),
            (ButtonVariant::Secondary, true) => (TextRole::Control, colors.text),
            (ButtonVariant::Link, true) if state.hovered => (TextRole::Link, colors.link_hover),
            (ButtonVariant::Link, true) => (TextRole::Link, colors.link),
        };
        TextStyle {
            color,
            ..theme.text_style(role)
        }
    }

    fn padding(&self, theme: &Theme) -> f32 {
        match self.variant {
            ButtonVariant::Link => 0.0,
            ButtonVariant::Primary | ButtonVariant::Secondary => theme.metrics.control_padding,
        }
    }

    /// Returns the width of the icon and the gap after it.
    fn icon_width(&self, theme: &Theme) -> f32 {
        self.icon
            .map_or(0.0, |_| theme.metrics.icon_size + theme.spacing.s)
    }
}

impl Draw for ButtonFace {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let style = self.text_style(theme, State::default());
        let label = text.measure_text(&self.label, &style, f32::INFINITY);
        let width = label.width + self.icon_width(theme) + 2.0 * self.padding(theme);
        let height = match self.variant {
            ButtonVariant::Link => label.height,
            ButtonVariant::Primary | ButtonVariant::Secondary => theme.metrics.control_height,
        };
        Size::new(width, height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        if let Some(color) = self.background(theme, state) {
            let radius = theme.radii.medium;
            canvas.fill_rect(rect, radius, Fill::Solid(color));
            if self.variant == ButtonVariant::Secondary {
                let border = theme.metrics.border_width;
                let outline = if self.enabled {
                    theme.colors.control_outline
                } else {
                    theme.colors.line
                };
                canvas.stroke_rect(
                    rect.inset(border / 2.0, border / 2.0),
                    radius,
                    Stroke::solid(outline, border),
                );
            }
        }

        // Icon and label are centred together as one block.
        let style = self.text_style(theme, state);
        let label_width = canvas
            .measure_text(&self.label, &style, f32::INFINITY)
            .width;
        let content_width = self.icon_width(theme) + label_width;
        let (_, content) = rect.split_left((rect.width - content_width) / 2.0);
        let (icon_area, label_area) = content.split_left(self.icon_width(theme));
        if let Some(glyph) = self.icon {
            let (icon_rect, _) = icon_area.split_left(theme.metrics.icon_size);
            canvas.icon(glyph, icon_rect, theme.metrics.icon_size, style.color);
        }
        let (label_rect, _) = label_area.split_left(label_width);
        canvas.text(&self.label, label_rect, &style.aligned(TextAlign::Center));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::widget::test_support::{measure, message_at, render};

    #[test]
    fn button_primary_paints_accent_background_and_label() {
        let theme = Theme::dark();
        let button = Button::primary("Check").on_click(1);

        let (_, canvas) = render(button, Size::new(120.0, 32.0), None);

        assert_eq!(canvas.fill_colors(), vec![theme.colors.accent]);
        assert_eq!(canvas.texts(), vec!["Check"]);
    }

    #[test]
    fn button_hovered_uses_hover_color() {
        let theme = Theme::dark();
        let button = Button::primary("Check").on_click(1);

        let (_, canvas) = render(button, Size::new(120.0, 32.0), Some(Point::new(5.0, 5.0)));

        assert_eq!(canvas.fill_colors(), vec![theme.colors.accent_hover]);
    }

    #[test]
    fn button_click_sends_message() {
        let (element, _) = render(
            Button::secondary("Go").on_click(3),
            Size::new(80.0, 32.0),
            None,
        );

        assert_eq!(message_at(&element, Point::new(40.0, 16.0)), Some(3));
    }

    #[test]
    fn button_without_message_is_disabled() {
        let theme = Theme::dark();

        let (element, canvas) = render::<u8>(Button::primary("Wait"), Size::new(80.0, 32.0), None);

        assert_eq!(message_at(&element, Point::new(40.0, 16.0)), None);
        assert_eq!(canvas.fill_colors(), vec![theme.colors.control]);
    }

    #[test]
    fn button_secondary_has_a_quieter_outline_while_it_is_disabled() {
        let colors = Theme::dark().colors;
        let outline = |button: Button<u8>| {
            let (_, canvas) = render(button, Size::new(80.0, 32.0), None);
            canvas.calls().iter().find_map(|call| match call {
                DrawCall::StrokeRect { stroke, .. } => Some(stroke.color),
                _ => None,
            })
        };

        let enabled = outline(Button::secondary("Go").on_click(3));
        let disabled = outline(Button::secondary("Go"));

        assert_eq!(enabled, Some(colors.control_outline));
        assert_eq!(disabled, Some(colors.line));
        assert_ne!(enabled, disabled);
    }

    #[test]
    fn button_link_has_no_background() {
        let theme = Theme::dark();

        let (_, canvas) = render(
            Button::link("More").on_click(1),
            Size::new(80.0, 20.0),
            None,
        );

        assert_eq!(canvas.fill_colors(), Vec::new());
        let [DrawCall::Text { style, .. }] = canvas.calls() else {
            panic!("unexpected calls: {:?}", canvas.calls());
        };
        assert_eq!(style.color, theme.colors.link);
    }

    #[test]
    fn button_measure_includes_padding_and_icon() {
        let theme = Theme::dark();
        let plain: Element<u8> = Button::secondary("Go").into();
        let with_icon: Element<u8> = Button::secondary("Go").icon(Glyph::REFRESH).into();

        let plain_size = measure(&plain);
        let icon_size = measure(&with_icon);

        assert_eq!(plain_size.height, theme.metrics.control_height);
        assert_eq!(
            icon_size.width - plain_size.width,
            theme.metrics.icon_size + theme.spacing.s
        );
    }
}
