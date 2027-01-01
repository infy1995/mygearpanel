//! The name of a device with its state on one line.

use crate::arrange::NAME_LINE;
use crate::canvas::{Canvas, TextMeasure, TextStyle};
use crate::element::{Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::tell::Telling;
use crate::theme::{TextRole, Theme};
use crate::widget::BarState;
use crate::widget::numbered_name::NumberedName;

/// The name of a device and its state beside it, such as "K100 85%", for a page that shows
/// several devices. Where both do not fit the name is cut, never its number or the state.
#[derive(Debug, Clone)]
pub struct DeviceLine {
    name: NumberedName,
    state: BarState,
}

impl DeviceLine {
    /// Creates the line of the device `name`, which is in `state`.
    #[must_use]
    pub fn new(name: impl Into<String>, state: BarState) -> Self {
        let name = NumberedName {
            name: name.into(),
            number: None,
        };
        Self { name, state }
    }

    /// Returns the line with `number` after the name, for devices with the same name.
    #[must_use]
    pub const fn number(mut self, number: usize) -> Self {
        self.name.number = Some(number);
        self
    }
}

impl Draw for DeviceLine {
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let name = theme.text_style(TextRole::SectionTitle);
        let width = self.name.width(&name, text)
            + theme.spacing.s
            + self.state.width(&state_style(theme), text, theme);
        Size::new(width.min(available.width), NAME_LINE)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let (name_style, state_style) =
            (theme.text_style(TextRole::SectionTitle), state_style(theme));
        let gap = theme.spacing.s;
        let state_width = self
            .state
            .width(&state_style, canvas, theme)
            .min(rect.width);
        let room = (rect.width - state_width - gap).max(0.0);
        let name = Rect {
            width: self.name.width(&name_style, canvas).min(room),
            ..rect
        };
        self.name.paint(name, &name_style, canvas, theme);
        let x = name.right() + gap;
        let state = Rect {
            x,
            width: (rect.right() - x).max(0.0),
            ..rect
        };
        self.state.paint(state, &state_style, canvas, theme);
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            value: self.state.text().to_owned(),
            ..Telling::text(self.name.whole())
        }
    }
}

impl<Msg> From<DeviceLine> for Element<Msg> {
    fn from(line: DeviceLine) -> Self {
        Self::leaf(line).width(Length::Fill)
    }
}

/// Returns how the text of the state looks.
fn state_style(theme: &Theme) -> TextStyle {
    theme.text_style(TextRole::Muted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::geometry::Point;
    use crate::theme::{Color, Glyph};
    use crate::widget::BarTone;
    use crate::widget::test_support::{message_at, render};

    /// Returns the texts that `line` paints in `width` with their places and colors.
    fn texts(line: DeviceLine, width: f32) -> Vec<(String, Rect, Color)> {
        let (_, canvas) = painted(line, width);
        let calls = canvas.calls().iter();
        let texts = calls.filter_map(|call| match call {
            DrawCall::Text {
                text, rect, style, ..
            } => Some((text.clone(), *rect, style.color)),
            _ => None,
        });
        texts.collect()
    }

    fn painted(line: DeviceLine, width: f32) -> (Element<u8>, RecordingCanvas) {
        render(line, Size::new(width, 20.0), None)
    }

    #[test]
    fn device_line_has_the_state_right_after_the_name() {
        let theme = Theme::dark();

        let texts = texts(DeviceLine::new("K100", BarState::new("85%")), 216.0);

        let [
            (name, name_place, name_color),
            (state, state_place, state_color),
        ] = &texts[..]
        else {
            panic!("{texts:?}");
        };
        assert_eq!((name.as_str(), state.as_str()), ("K100", "85%"));
        assert_eq!(name_place.x, 0.0);
        assert_eq!(state_place.x, name_place.right() + theme.spacing.s);
        assert_eq!(*name_color, theme.colors.text);
        assert_eq!(*state_color, theme.colors.text_muted);
    }

    #[test]
    fn device_line_without_room_cuts_the_name_alone() {
        let long = "A name with far more letters than there is room for";
        let line = DeviceLine::new(long, BarState::new("Asleep")).number(2);

        let texts = texts(line, 216.0);

        let places: Vec<_> = texts.iter().map(|(text, ..)| text.as_str()).collect();
        assert_eq!(places, [long, "(2)", "Asleep"]);
        for pair in texts.windows(2) {
            assert!(pair[0].1.right() <= pair[1].1.x, "{texts:?}");
        }
        assert!(texts[2].1.right() <= 216.0, "{texts:?}");
    }

    #[test]
    fn device_line_shows_the_signs_and_the_tone_of_the_bar() {
        let theme = Theme::dark();
        let state = BarState::new("15%")
            .tone(BarTone::Warning)
            .sign(Glyph::BATTERY_LOW)
            .warning_sign(Glyph::MIC_OFF);

        let (_, canvas) = painted(DeviceLine::new("Pro", state), 216.0);

        let calls = canvas.calls().iter();
        let signs = calls.filter_map(|call| match *call {
            DrawCall::Icon { glyph, color, .. } => Some((glyph, color)),
            _ => None,
        });
        let warning = theme.colors.warning;
        assert_eq!(
            signs.collect::<Vec<_>>(),
            [(Glyph::BATTERY_LOW, warning), (Glyph::MIC_OFF, warning)]
        );
    }

    #[test]
    fn device_line_ignores_clicks() {
        let (line, _) = painted(DeviceLine::new("K100", BarState::new("85%")), 216.0);

        assert_eq!(message_at(&line, Point::new(5.0, 5.0)), None);
    }
}
