//! A row of mutually exclusive options, e.g. DPI steps.

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Space, TextRole, Theme};
use crate::widget::{Surface, SurfaceTone};

/// Options side by side in one track; exactly one is selected.
///
/// Segments share the width equally. Clicking a segment sends its message;
/// the app then shows the new selection. A disabled control
/// ([`SegmentedControl::enabled`]) shows its selection muted and sends
/// nothing.
#[derive(Debug, Clone)]
pub struct SegmentedControl<Msg> {
    options: Vec<(String, Msg)>,
    selected: usize,
    enabled: bool,
}

impl<Msg> SegmentedControl<Msg> {
    /// Creates a control with `options` (label and message each), with
    /// option `selected` (an index into `options`) selected. An index past
    /// the end selects none, e.g. for a value between the options.
    pub fn new(options: impl IntoIterator<Item = (String, Msg)>, selected: usize) -> Self {
        Self {
            options: options.into_iter().collect(),
            selected,
            enabled: true,
        }
    }

    /// Returns the control enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl<Msg: 'static> From<SegmentedControl<Msg>> for Element<Msg> {
    fn from(control: SegmentedControl<Msg>) -> Self {
        let selected = control.selected;
        let enabled = control.enabled;
        let segments = control
            .options
            .into_iter()
            .enumerate()
            .map(|(index, (label, msg))| {
                let key = label.clone();
                let segment = Self::leaf(Segment {
                    label,
                    selected: index == selected,
                    enabled,
                })
                .key(key)
                .width(Length::Fill);
                if enabled {
                    segment.on_click(msg)
                } else {
                    segment
                }
            })
            .collect();
        Self::row(segments)
            .padding(Space::Xs, Space::Xs)
            .spacing(Space::Xs)
            .background(Surface::new(SurfaceTone::Control))
    }
}

/// One option of a [`SegmentedControl`].
#[derive(Debug, Clone)]
struct Segment {
    label: String,
    selected: bool,
    enabled: bool,
}

impl Segment {
    fn text_style(&self, theme: &Theme) -> TextStyle {
        let (role, color) = match (self.selected, self.enabled) {
            (true, true) => (TextRole::ControlSelected, theme.colors.text_on_accent),
            (true, false) => (TextRole::ControlSelected, theme.colors.text_muted),
            (false, true) => (TextRole::Control, theme.colors.text),
            (false, false) => (TextRole::Control, theme.colors.text_muted),
        };
        TextStyle {
            color,
            ..theme.text_style(role).aligned(TextAlign::Center)
        }
    }
}

impl Draw for Segment {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let label = text.measure_text(&self.label, &self.text_style(theme), f32::INFINITY);
        let metrics = &theme.metrics;
        // The track padding fits around the segment within the height of
        // other controls.
        let height = metrics.control_height - 2.0 * theme.spacing.xs;
        Size::new(label.width + 2.0 * metrics.control_padding, height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        // A disabled control is never hovered: it has no message.
        let background = match (self.selected, self.enabled, state.hovered || state.pressed) {
            (true, true, _) => Some(colors.accent),
            (true, false, _) => Some(colors.control),
            (false, _, true) => Some(colors.control_hover),
            (false, _, false) => None,
        };
        if let Some(color) = background {
            let radius = theme.radii.full.min(rect.height / 2.0);
            canvas.fill_rect(rect, radius, Fill::Solid(color));
        }
        canvas.text(&self.label, rect, &self.text_style(theme));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::widget::test_support::{message_at, render};

    fn dpi_control() -> SegmentedControl<u32> {
        SegmentedControl::new([400, 800, 1600, 3200].map(|dpi| (dpi.to_string(), dpi)), 2)
    }

    #[test]
    fn segmented_control_paints_borderless_capsules() {
        let (_, canvas) = render(dpi_control(), Size::new(400.0, 32.0), None);

        assert!(
            !canvas
                .calls()
                .iter()
                .any(|call| matches!(call, DrawCall::StrokeRect { .. }))
        );
        for call in canvas.calls() {
            if let DrawCall::FillRect { rect, radius, .. } = call {
                assert!(
                    (radius - rect.height / 2.0).abs() < 0.01,
                    "radius {radius} for height {}",
                    rect.height
                );
            }
        }
    }

    #[test]
    fn segmented_control_fills_only_selected_segment_with_accent() {
        let theme = Theme::dark();

        let (_, canvas) = render(dpi_control(), Size::new(400.0, 32.0), None);

        assert_eq!(
            canvas.fill_colors(),
            vec![theme.colors.control_pressed, theme.colors.accent]
        );
        assert_eq!(canvas.texts(), vec!["400", "800", "1600", "3200"]);
    }

    #[test]
    fn segmented_control_segments_share_width_equally() {
        let (element, _) = render(dpi_control(), Size::new(400.0, 32.0), None);

        let widths: Vec<f32> = element.children().iter().map(|s| s.rect().width).collect();

        assert!(
            widths
                .windows(2)
                .all(|pair| (pair[0] - pair[1]).abs() < 0.01),
            "{widths:?}"
        );
    }

    #[test]
    fn segmented_control_click_sends_message_of_segment() {
        let (element, _) = render(dpi_control(), Size::new(400.0, 32.0), None);
        let last = element.children()[3].rect().center();

        assert_eq!(message_at(&element, last), Some(3200));
        assert_eq!(message_at(&element, Point::new(1.0, 1.0)), None);
    }

    #[test]
    fn segmented_control_disabled_mutes_selection_and_sends_nothing() {
        let theme = Theme::dark();

        let (element, canvas) = render(dpi_control().enabled(false), Size::new(400.0, 32.0), None);
        let last = element.children()[3].rect().center();

        assert_eq!(message_at(&element, last), None);
        assert_eq!(
            canvas.fill_colors(),
            vec![theme.colors.control_pressed, theme.colors.control]
        );
    }

    #[test]
    fn segmented_control_selection_past_the_end_selects_none() {
        let theme = Theme::dark();

        let (_, canvas) = render(
            SegmentedControl::new([("a".to_owned(), 1)], 1),
            Size::new(100.0, 32.0),
            None,
        );

        assert_eq!(canvas.fill_colors(), vec![theme.colors.control_pressed]);
    }
}
