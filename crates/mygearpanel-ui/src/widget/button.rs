//! Buttons: primary, secondary and link.

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Glyph, TextRole, Theme};
use crate::widget::face::{OutlinedFace, touched_fill};
use crate::widget::ring::paint_outer_ring;

/// How prominent a [`Button`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Filled with the accent color: the main action of a card.
    Primary,
    /// Only outlined.
    Secondary,
    /// Text only, underlined.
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

/// Returns the face of a link under the mouse: wider than its place, since the text begins
/// at the edge of it.
fn link_face(rect: Rect, theme: &Theme) -> Rect {
    rect.inset(-theme.spacing.xs, 0.0)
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
    /// Paints what lies below the label.
    fn paint_face(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let (colors, radius) = (&theme.colors, theme.radii.medium);
        match self.variant {
            ButtonVariant::Primary => {
                let color = match (self.enabled, state.pressed, state.hovered) {
                    (false, _, _) => colors.control,
                    (true, true, _) => colors.accent_pressed,
                    (true, false, true) => colors.accent_hover,
                    (true, false, false) => colors.accent,
                };
                canvas.fill_rect(rect, radius, Fill::Solid(color));
            }
            ButtonVariant::Secondary => {
                OutlinedFace::new(self.enabled, state, theme).paint(rect, radius, canvas, theme);
            }
            ButtonVariant::Link => {
                if let Some(color) = touched_fill(state, theme) {
                    let around = link_face(rect, theme);
                    canvas.fill_rect(around, theme.radii.small, Fill::Solid(color));
                }
            }
        }
    }

    fn text_style(&self, theme: &Theme) -> TextStyle {
        let colors = &theme.colors;
        let (role, color) = match (self.variant, self.enabled) {
            (_, false) => (TextRole::Control, colors.text_muted),
            (ButtonVariant::Primary, true) => (TextRole::ControlSelected, colors.text_on_accent),
            (ButtonVariant::Secondary, true) => (TextRole::Control, colors.text),
            (ButtonVariant::Link, true) => (TextRole::Link, colors.text),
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
        let style = self.text_style(theme);
        let label = text.measure_text(&self.label, &style, f32::INFINITY);
        let width = label.width + self.icon_width(theme) + 2.0 * self.padding(theme);
        let height = match self.variant {
            ButtonVariant::Link => label.height,
            ButtonVariant::Primary | ButtonVariant::Secondary => theme.metrics.control_height,
        };
        Size::new(width, height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        self.paint_face(rect, canvas, theme, state);

        // Icon and label are centred together as one block.
        let style = self.text_style(theme);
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

    fn paint_focus(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        let (rect, radius) = match self.variant {
            ButtonVariant::Link => (link_face(rect, theme), theme.radii.small),
            ButtonVariant::Primary | ButtonVariant::Secondary => (rect, theme.radii.medium),
        };
        paint_outer_ring(rect, radius, theme.colors.focus, canvas, theme);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, FontWeight};
    use crate::geometry::Point;
    use crate::theme::Color;
    use crate::widget::test_support::{
        Look, Touch, assert_looks, look, measure, message_at, render,
    };

    #[test]
    fn button_link_has_its_focus_ring_around_the_face_under_the_mouse() {
        let theme = Theme::dark();
        let size = Size::new(80.0, 20.0);
        let (element, _) = render(Button::link("More").on_click(1), size, None);
        let mut canvas = crate::canvas::RecordingCanvas::new();

        element.paint_focus(&mut canvas, &theme);

        let face = element.rect().inset(-theme.spacing.xs, 0.0);
        let rings: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::StrokeRect { rect, stroke, .. } => Some((*rect, stroke.color)),
                _ => None,
            })
            .collect();
        assert_eq!(rings, [(face.inset(-3.0, -3.0), theme.colors.focus)]);
    }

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
    fn button_looks_different_in_every_state() {
        let colors = Theme::dark().colors;
        let shown = |button: Button<u8>, touch| look(button, Size::new(120.0, 32.0), touch);
        let expected = |fill: Option<Color>, outline: Option<Color>, text| Look {
            fills: fill.into_iter().collect(),
            outlines: outline.into_iter().map(|color| (color, 1.0)).collect(),
            texts: vec![text],
        };
        let primary = |touch| shown(Button::primary("Go").on_click(1), touch);
        let secondary = |touch| shown(Button::secondary("Go").on_click(1), touch);
        let link = |touch| shown(Button::link("Go").on_click(1), touch);
        let on_accent = (colors.text_on_accent, FontWeight::Semibold);
        let text = (colors.text, FontWeight::Regular);
        let muted = (colors.text_muted, FontWeight::Regular);
        let (hovered, pressed) = (Some(colors.control_hover), Some(colors.control_pressed));
        let outline = Some(colors.control_outline);

        assert_looks(&[
            (
                "primary",
                primary(Touch::No),
                expected(Some(colors.accent), None, on_accent),
            ),
            (
                "primary, hovered",
                primary(Touch::Hovered),
                expected(Some(colors.accent_hover), None, on_accent),
            ),
            (
                "primary, pressed",
                primary(Touch::Pressed),
                expected(Some(colors.accent_pressed), None, on_accent),
            ),
            (
                "primary, disabled",
                shown(Button::primary("Go"), Touch::No),
                expected(Some(colors.control), None, muted),
            ),
            (
                "secondary",
                secondary(Touch::No),
                expected(None, outline, text),
            ),
            (
                "secondary, hovered",
                secondary(Touch::Hovered),
                expected(hovered, outline, text),
            ),
            (
                "secondary, pressed",
                secondary(Touch::Pressed),
                expected(pressed, outline, text),
            ),
            (
                "secondary, disabled",
                shown(Button::secondary("Go"), Touch::No),
                expected(None, Some(colors.line), muted),
            ),
            ("link", link(Touch::No), expected(None, None, text)),
            (
                "link, hovered",
                link(Touch::Hovered),
                expected(hovered, None, text),
            ),
            (
                "link, pressed",
                link(Touch::Pressed),
                expected(pressed, None, text),
            ),
            (
                "link, disabled",
                shown(Button::link("Go"), Touch::No),
                expected(None, None, muted),
            ),
        ]);
    }

    #[test]
    fn button_link_is_always_underlined_and_no_other_button_is() {
        let is_underlined = |button: Button<u8>, pointer| {
            let (_, canvas) = render(button, Size::new(80.0, 32.0), pointer);
            canvas.calls().iter().find_map(|call| match call {
                DrawCall::Text { style, .. } => Some(style.is_underlined),
                _ => None,
            })
        };
        let link = || Button::link("More").on_click(1);
        let on_it = Some(Point::new(5.0, 5.0));

        assert_eq!(is_underlined(link(), None), Some(true));
        assert_eq!(is_underlined(link(), on_it), Some(true));
        for other in [Button::primary("Go"), Button::secondary("Go")] {
            assert_eq!(is_underlined(other.on_click(1), None), Some(false));
        }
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
