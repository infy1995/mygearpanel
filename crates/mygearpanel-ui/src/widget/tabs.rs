//! Tabs drawn as capsules, with the selected one filled.

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Space, TextRole, Theme};

/// A row of page names; the selected one is a filled capsule. It is not in
/// the accent color, which marks the chosen values on the page.
#[derive(Debug, Clone)]
pub struct Tabs<Msg> {
    tabs: Vec<(String, Msg)>,
    selected: usize,
}

impl<Msg> Tabs<Msg> {
    /// Creates tabs from `tabs` (label and message each), with tab
    /// `selected` (an index into `tabs`) selected.
    pub fn new(tabs: impl IntoIterator<Item = (String, Msg)>, selected: usize) -> Self {
        Self {
            tabs: tabs.into_iter().collect(),
            selected,
        }
    }
}

impl<Msg: 'static> From<Tabs<Msg>> for Element<Msg> {
    fn from(tabs: Tabs<Msg>) -> Self {
        let selected = tabs.selected;
        let children = tabs
            .tabs
            .into_iter()
            .enumerate()
            .map(|(index, (label, msg))| {
                let key = label.clone();
                Self::leaf(Tab {
                    label,
                    selected: index == selected,
                })
                .key(key)
                .on_click(msg)
            })
            .collect();
        Self::row(children).spacing(Space::S)
    }
}

/// One tab of [`Tabs`].
#[derive(Debug, Clone)]
struct Tab {
    label: String,
    selected: bool,
}

impl Tab {
    fn text_style(&self, theme: &Theme, state: State) -> TextStyle {
        let (role, color) = match (self.selected, state.hovered) {
            (true, _) => (TextRole::ControlSelected, theme.colors.text),
            (false, true) => (TextRole::Control, theme.colors.text),
            (false, false) => (TextRole::Control, theme.colors.text_muted),
        };
        TextStyle {
            color,
            ..theme.text_style(role).aligned(TextAlign::Center)
        }
    }
}

impl Draw for Tab {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        // Measured bold, so the width does not change when selected.
        let style = Self {
            selected: true,
            ..self.clone()
        }
        .text_style(theme, State::default());
        let label = text.measure_text(&self.label, &style, f32::INFINITY);
        Size::new(
            label.width + 2.0 * theme.metrics.control_padding,
            theme.metrics.control_height,
        )
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let background = match (self.selected, state.pressed, state.hovered) {
            (true, _, _) => Some(colors.control),
            (false, true, _) => Some(colors.surface),
            (false, false, true) => Some(colors.surface_hover),
            (false, false, false) => None,
        };
        if let Some(color) = background {
            let radius = theme.radii.full.min(rect.height / 2.0);
            canvas.fill_rect(rect, radius, Fill::Solid(color));
        }
        canvas.text(&self.label, rect, &self.text_style(theme, state));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::widget::test_support::{message_at, render};

    fn tabs() -> Tabs<u8> {
        Tabs::new(
            [("Overview", 0), ("Lighting", 1), ("Buttons", 2)].map(|(l, m)| (l.to_owned(), m)),
            1,
        )
    }

    #[test]
    fn tabs_fill_only_selected_tab_as_capsule() {
        let theme = Theme::dark();

        let (element, canvas) = render(tabs(), Size::new(400.0, 40.0), None);

        assert!(
            !canvas
                .calls()
                .iter()
                .any(|call| matches!(call, DrawCall::Line { .. }))
        );
        let fills: Vec<&DrawCall> = canvas
            .calls()
            .iter()
            .filter(|call| matches!(call, DrawCall::FillRect { .. }))
            .collect();
        assert_eq!(fills.len(), 1);
        let DrawCall::FillRect { rect, radius, fill } = fills[0] else {
            unreachable!()
        };
        assert_eq!(*fill, Fill::Solid(theme.colors.control));
        assert_eq!(*rect, element.children()[1].rect());
        assert!((radius - rect.height / 2.0).abs() < 0.01);
        assert_eq!(canvas.texts(), vec!["Overview", "Lighting", "Buttons"]);
        let lighting_color = canvas.calls().iter().find_map(|call| match call {
            DrawCall::Text { text, style, .. } if text == "Lighting" => Some(style.color),
            _ => None,
        });
        assert_eq!(lighting_color, Some(theme.colors.text));
    }

    #[test]
    fn tabs_hover_tints_unselected_tab() {
        let theme = Theme::dark();
        let (initial, _) = render(tabs(), Size::new(400.0, 40.0), None);
        let first_tab_center = initial.children()[0].rect().center();

        let (_, canvas) = render(tabs(), Size::new(400.0, 40.0), Some(first_tab_center));

        assert_eq!(
            canvas.fill_colors(),
            vec![theme.colors.surface_hover, theme.colors.control]
        );
    }

    #[test]
    fn tabs_click_sends_message_of_tab() {
        let (element, _) = render(tabs(), Size::new(400.0, 40.0), None);
        let third = element.children()[2].rect().center();

        assert_eq!(message_at(&element, third), Some(2));
    }
}
