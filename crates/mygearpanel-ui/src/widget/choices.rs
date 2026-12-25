//! Buttons of which one is chosen, e.g. DPI steps.

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Color, Space, TextRole, Theme};

/// Buttons side by side, each as wide as its label; at most one is chosen.
///
/// Clicking a button sends its message; the app then shows the new choice.
/// Disabled choices ([`Choices::enabled`]) keep the chosen one visible and
/// send nothing.
#[derive(Debug, Clone)]
pub struct Choices<Msg> {
    options: Vec<(String, Msg)>,
    selected: usize,
    enabled: bool,
}

impl<Msg> Choices<Msg> {
    /// Creates buttons for `options` (label and message each), with option
    /// `selected` (an index into `options`) chosen. An index past the end
    /// chooses none, e.g. for a value between the options.
    pub fn new(options: impl IntoIterator<Item = (String, Msg)>, selected: usize) -> Self {
        Self {
            options: options.into_iter().collect(),
            selected,
            enabled: true,
        }
    }

    /// Returns the choices enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl<Msg: 'static> From<Choices<Msg>> for Element<Msg> {
    fn from(choices: Choices<Msg>) -> Self {
        let selected = choices.selected;
        let enabled = choices.enabled;
        let buttons = choices
            .options
            .into_iter()
            .enumerate()
            .map(|(index, (label, msg))| {
                let key = label.clone();
                let button = Self::leaf(Choice {
                    label,
                    selected: index == selected,
                    enabled,
                })
                .key(key);
                if enabled {
                    button.on_click(msg)
                } else {
                    button
                }
            })
            .collect();
        Self::row(buttons).spacing(Space::S)
    }
}

/// One button of [`Choices`].
#[derive(Debug, Clone)]
struct Choice {
    label: String,
    selected: bool,
    enabled: bool,
}

impl Choice {
    fn text_style(&self, theme: &Theme) -> TextStyle {
        let role = if self.selected {
            TextRole::ControlSelected
        } else {
            TextRole::Control
        };
        let color = match (self.selected, self.enabled) {
            (true, true) => theme.colors.text_on_accent,
            (false, false) => theme.colors.text_muted,
            (true, false) | (false, true) => theme.colors.text,
        };
        TextStyle {
            color,
            ..theme.text_style(role).aligned(TextAlign::Center)
        }
    }

    /// Returns the fill; disabled choices have no message, so they are never
    /// hovered or pressed.
    const fn background(&self, theme: &Theme, state: State) -> Color {
        let colors = &theme.colors;
        match (self.selected, self.enabled) {
            (true, false) => colors.accent_subtle,
            (true, true) if state.pressed => colors.accent_pressed,
            (true, true) if state.hovered => colors.accent_hover,
            (true, true) => colors.accent,
            (false, _) if state.pressed => colors.control_pressed,
            (false, _) if state.hovered => colors.control_hover,
            (false, _) => colors.control,
        }
    }
}

impl Draw for Choice {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        // Measured bold, so the buttons do not move when another is chosen.
        let style = theme.text_style(TextRole::ControlSelected);
        let label = text.measure_text(&self.label, &style, f32::INFINITY);
        let metrics = &theme.metrics;
        Size::new(
            label.width + 2.0 * metrics.control_padding,
            metrics.control_height,
        )
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let background = self.background(theme, state);
        canvas.fill_rect(rect, theme.radii.medium, Fill::Solid(background));
        canvas.text(&self.label, rect, &self.text_style(theme));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::test_support::{message_at, render};

    const SIZE: Size = Size::new(400.0, 32.0);

    fn dpi_choices(selected: usize) -> Choices<u32> {
        Choices::new(
            [400, 800, 1600, 3200].map(|dpi| (dpi.to_string(), dpi)),
            selected,
        )
    }

    fn rects(selected: usize) -> Vec<Rect> {
        let (element, _) = render(dpi_choices(selected), SIZE, None);
        element.children().iter().map(Element::rect).collect()
    }

    #[test]
    fn choices_fill_only_the_chosen_button_with_accent() {
        let colors = Theme::dark().colors;

        let (_, canvas) = render(dpi_choices(2), SIZE, None);

        assert_eq!(
            canvas.fill_colors(),
            [
                colors.control,
                colors.control,
                colors.accent,
                colors.control
            ]
        );
        assert_eq!(canvas.texts(), ["400", "800", "1600", "3200"]);
    }

    #[test]
    fn choices_are_as_wide_as_their_labels_and_do_not_move() {
        let widths: Vec<f32> = rects(0).iter().map(|rect| rect.width).collect();

        assert!(widths[0] < widths[2], "{widths:?}");
        assert_eq!(rects(0), rects(3));
    }

    #[test]
    fn choices_click_sends_message_of_button() {
        let (element, _) = render(dpi_choices(2), SIZE, None);
        let last = element.children()[3].rect().center();

        assert_eq!(message_at(&element, last), Some(3200));
    }

    #[test]
    fn choices_disabled_keep_the_choice_visible_and_send_nothing() {
        let colors = Theme::dark().colors;

        let (element, canvas) = render(dpi_choices(3).enabled(false), SIZE, None);
        let last = element.children()[3].rect().center();

        assert_eq!(message_at(&element, last), None);
        assert_eq!(canvas.fill_colors()[3], colors.accent_subtle);
    }

    #[test]
    fn choices_past_the_end_choose_none() {
        let theme = Theme::dark();

        let (_, canvas) = render(dpi_choices(4), SIZE, None);

        assert_eq!(canvas.fill_colors(), [theme.colors.control; 4]);
    }
}
