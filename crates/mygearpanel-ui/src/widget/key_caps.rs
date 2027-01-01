//! Keys of a keyboard in a line of text.

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::Telling;
use crate::theme::{TextRole, Theme};

/// The height of a cap with its edge below; one with a short name is as wide.
const HEIGHT: f32 = 32.0;

/// How much of the edge of a cap shows below its face.
const EDGE: f32 = 3.0;

/// The space beside the name of a cap.
const PADDING: f32 = 10.0;

/// The space for the plus between two caps.
const PLUS: f32 = 20.0;

/// One key drawn as a cap, or several that are pressed together, with a plus
/// between them. It is a picture: nothing happens on a click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyCaps {
    names: Vec<String>,
}

impl KeyCaps {
    /// Creates a cap for each of `names`.
    #[must_use]
    pub const fn new(names: Vec<String>) -> Self {
        Self { names }
    }
}

fn name_style(theme: &Theme) -> TextStyle {
    theme
        .text_style(TextRole::SectionTitle)
        .aligned(TextAlign::Center)
}

/// Returns how wide the cap with `name` is.
fn cap_width(name: &str, text: &mut dyn TextMeasure, theme: &Theme) -> f32 {
    let name = text.measure_text(name, &name_style(theme), f32::INFINITY);
    (name.width.ceil() + 2.0 * PADDING).max(HEIGHT)
}

impl Draw for KeyCaps {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let caps = self.names.iter().map(|name| cap_width(name, text, theme));
        let width = caps.reduce(|line, cap| line + PLUS + cap);
        Size::new(width.unwrap_or(0.0), HEIGHT)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let colors = &theme.colors;
        let style = name_style(theme);
        let mut x = rect.x;
        for (index, name) in self.names.iter().enumerate() {
            if index > 0 {
                let plus = TextStyle {
                    color: colors.text_muted,
                    ..style
                };
                canvas.text("+", Rect::new(x, rect.y, PLUS, HEIGHT - EDGE), &plus);
                x += PLUS;
            }
            let width = cap_width(name, canvas, theme);
            let cap = Rect::new(x, rect.y, width, HEIGHT);
            let face = Rect::new(x, rect.y, width, HEIGHT - EDGE);
            let radius = theme.radii.small;
            canvas.fill_rect(cap, radius, Fill::Solid(colors.line));
            canvas.fill_rect(face, radius, Fill::Solid(colors.control));
            canvas.text(name, face, &style);
            x += width;
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::text(self.names.join(" + "))
    }
}

impl<Msg> From<KeyCaps> for Element<Msg> {
    fn from(caps: KeyCaps) -> Self {
        Self::leaf(caps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::test_support::{measure, render};

    fn caps(names: &[&str]) -> KeyCaps {
        KeyCaps::new(names.iter().map(|&name| name.to_owned()).collect())
    }

    #[test]
    fn key_caps_paint_a_plus_only_between_two() {
        let texts = |names: &[&str]| {
            let (_, canvas) = render::<()>(caps(names), Size::new(400.0, 40.0), None);
            canvas.texts().join(" ")
        };

        assert_eq!(texts(&["G"]), "G");
        assert_eq!(texts(&["Fn", "G"]), "Fn + G");
    }

    #[test]
    fn key_caps_have_the_face_of_a_control_and_a_lighter_edge_below() {
        let colors = Theme::dark().colors;
        let (_, canvas) = render::<()>(caps(&["G"]), Size::new(400.0, 40.0), None);

        assert_eq!(canvas.fill_colors(), [colors.line, colors.control]);
    }

    #[test]
    fn key_caps_are_at_least_as_wide_as_high_and_have_room_for_a_long_name() {
        let width = |names: &[&str]| measure::<()>(&caps(names).into()).width;

        assert!((width(&["G"]) - HEIGHT).abs() < 0.01);
        assert!(width(&["Print Screen"]) > 2.0 * HEIGHT);
        assert!((width(&["G", "G"]) - 2.0 * HEIGHT - PLUS).abs() < 0.01);
    }
}
