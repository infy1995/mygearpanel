//! A clickable color swatch for picking a preset color.

use crate::canvas::{Canvas, Fill, Stroke, TextMeasure};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Color, Glyph, Theme};

/// Alpha applied to the swatch fill when the swatch is disabled.
const DISABLED_ALPHA: u8 = 0x55;

/// Perceived luma threshold (`0..=255_000`) above which a dark check mark is
/// drawn over the swatch color instead of a light one.
const LIGHT_LUMA_THRESHOLD: u32 = 128_000;

/// A clickable square tile showing a [`Color`], e.g. a lighting preset.
///
/// A selected swatch draws a check mark and an accent border. A swatch without
/// a message ([`ColorSwatch::on_click`]) is shown disabled.
#[derive(Debug, Clone)]
pub struct ColorSwatch<Msg> {
    face: SwatchFace,
    on_click: Option<Msg>,
}

impl<Msg> ColorSwatch<Msg> {
    /// Creates a disabled swatch showing `color`.
    #[must_use]
    pub const fn new(color: Color) -> Self {
        Self {
            face: SwatchFace {
                color,
                selected: false,
                enabled: false,
            },
            on_click: None,
        }
    }

    /// Marks the swatch as the active selection (`true`) or not.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.face.selected = selected;
        self
    }

    /// Returns the swatch sending `msg` when clicked, which enables it.
    #[must_use]
    pub fn on_click(mut self, msg: Msg) -> Self {
        self.on_click = Some(msg);
        self.face.enabled = true;
        self
    }
}

impl<Msg: 'static> From<ColorSwatch<Msg>> for Element<Msg> {
    fn from(swatch: ColorSwatch<Msg>) -> Self {
        let key = swatch.face.color;
        let element = Self::leaf(swatch.face).key(key);
        match swatch.on_click {
            Some(msg) => element.on_click(msg),
            None => element,
        }
    }
}

/// What a [`ColorSwatch`] paints; the message stays with the element.
#[derive(Debug, Clone, Copy)]
struct SwatchFace {
    color: Color,
    selected: bool,
    enabled: bool,
}

impl SwatchFace {
    /// Returns the check mark color with higher contrast against `self.color`.
    const fn check_color(self, theme: &Theme) -> Color {
        if !self.enabled {
            return theme.colors.text_muted;
        }
        let luma =
            self.color.r as u32 * 299 + self.color.g as u32 * 587 + self.color.b as u32 * 114;
        if luma >= LIGHT_LUMA_THRESHOLD {
            theme.colors.text_on_accent
        } else {
            theme.colors.text
        }
    }

    /// Returns the border color and stroke width for `state`.
    const fn border(self, theme: &Theme, state: State) -> (Color, f32) {
        if self.selected {
            let color = if self.enabled {
                theme.colors.accent
            } else {
                theme.colors.text_muted
            };
            return (color, theme.metrics.focus_width);
        }
        if self.enabled && (state.hovered || state.pressed) {
            return (theme.colors.text, theme.metrics.focus_width);
        }
        (theme.colors.border, theme.metrics.border_width)
    }
}

impl Draw for SwatchFace {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let side = theme.metrics.control_height;
        Size::new(side, side)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let radius = theme.radii.medium;
        let fill = if self.enabled {
            self.color
        } else {
            self.color.with_alpha(DISABLED_ALPHA)
        };
        canvas.fill_rect(rect, radius, Fill::Solid(fill));
        let (border_color, border_width) = self.border(theme, state);
        canvas.stroke_rect(
            rect.inset(border_width / 2.0, border_width / 2.0),
            radius,
            Stroke::solid(border_color, border_width),
        );
        if self.selected {
            canvas.icon(
                Glyph::CHECK,
                rect,
                theme.metrics.icon_size,
                self.check_color(theme),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::widget::test_support::{measure, message_at, render};

    #[test]
    fn color_swatch_paints_color_and_sends_message_on_click() {
        let cyan = Color::from_hex(0x00_cc_ff);

        let (element, canvas) = render(
            ColorSwatch::new(cyan).on_click(7),
            Size::new(32.0, 32.0),
            None,
        );

        assert_eq!(canvas.fill_colors(), vec![cyan]);
        assert_eq!(message_at(&element, Point::new(16.0, 16.0)), Some(7));
    }

    #[test]
    fn color_swatch_selected_draws_check_with_contrasting_color() {
        let theme = Theme::dark();

        let (_, light) = render(
            ColorSwatch::new(Color::from_hex(0xff_ff_ff))
                .selected(true)
                .on_click(1),
            Size::new(32.0, 32.0),
            None,
        );
        let (_, dark) = render(
            ColorSwatch::new(Color::from_hex(0x00_11_44))
                .selected(true)
                .on_click(2),
            Size::new(32.0, 32.0),
            None,
        );

        let check_color = |canvas: &crate::RecordingCanvas| {
            canvas.calls().iter().find_map(|call| match call {
                DrawCall::Icon {
                    glyph: Glyph::CHECK,
                    color,
                    ..
                } => Some(*color),
                _ => None,
            })
        };
        assert_eq!(check_color(&light), Some(theme.colors.text_on_accent));
        assert_eq!(check_color(&dark), Some(theme.colors.text));
    }

    #[test]
    fn color_swatch_without_message_is_disabled_and_muted() {
        let red = Color::from_hex(0xff_00_00);

        let (element, canvas) = render::<u8>(ColorSwatch::new(red), Size::new(32.0, 32.0), None);

        assert_eq!(message_at(&element, Point::new(16.0, 16.0)), None);
        assert_eq!(canvas.fill_colors(), vec![red.with_alpha(DISABLED_ALPHA)]);
    }

    #[test]
    fn color_swatch_measures_as_control_height_square() {
        let theme = Theme::dark();
        let swatch: Element<u8> = ColorSwatch::new(Color::from_hex(0x00_ff_00)).into();

        assert_eq!(
            measure(&swatch),
            Size::new(theme.metrics.control_height, theme.metrics.control_height)
        );
    }
}
