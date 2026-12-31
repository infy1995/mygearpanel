//! Tabs drawn as capsules with the selected one filled, or glued to a panel below them.

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Space, TextRole, Theme};
use crate::widget::ring::paint_outer_ring;

/// A row of page names; the selected one is filled. It is not in the accent color, which
/// marks the chosen values on the page.
#[derive(Debug, Clone)]
pub struct Tabs<Msg> {
    names: Vec<(String, Msg)>,
    selected: usize,
    is_glued: bool,
}

impl<Msg> Tabs<Msg> {
    /// Creates tabs from `tabs` (label and message each), with tab
    /// `selected` (an index into `tabs`) selected.
    pub fn new(tabs: impl IntoIterator<Item = (String, Msg)>, selected: usize) -> Self {
        Self {
            names: tabs.into_iter().collect(),
            selected,
            is_glued: false,
        }
    }

    /// Returns the tabs glued to a panel below them: the selected one has the tone of the
    /// panel and no gap to it.
    #[must_use]
    pub fn glued(mut self) -> Self {
        self.is_glued = true;
        self
    }
}

impl<Msg: 'static> From<Tabs<Msg>> for Element<Msg> {
    fn from(tabs: Tabs<Msg>) -> Self {
        let (selected, is_glued) = (tabs.selected, tabs.is_glued);
        let children = tabs
            .names
            .into_iter()
            .enumerate()
            .map(|(index, (label, msg))| {
                let key = label.clone();
                Self::leaf(Tab {
                    label,
                    selected: index == selected,
                    is_glued,
                    follows_another: index > 0,
                })
                .key(key)
                .on_click(msg)
            })
            .collect();
        // Glued tabs keep their small gap inside themselves: no step of the scale is so small.
        let gap = if is_glued { Space::None } else { Space::S };
        Self::row(children).spacing(gap)
    }
}

/// One tab of [`Tabs`].
#[derive(Debug, Clone)]
struct Tab {
    label: String,
    selected: bool,
    is_glued: bool,
    follows_another: bool,
}

impl Tab {
    fn text_style(&self, theme: &Theme, state: State) -> TextStyle {
        let is_lit = state.hovered || (self.is_glued && state.pressed);
        let (role, color) = match (self.selected, is_lit) {
            (true, _) => (TextRole::ControlSelected, theme.colors.text),
            (false, true) => (TextRole::Control, theme.colors.text),
            (false, false) => (TextRole::Control, theme.colors.text_muted),
        };
        TextStyle {
            color,
            ..theme.text_style(role).aligned(TextAlign::Center)
        }
    }

    /// Returns the room before the shape of a glued tab, which parts it from the one before.
    fn gap(&self, theme: &Theme) -> f32 {
        if self.is_glued && self.follows_another {
            theme.metrics.tab_gap
        } else {
            0.0
        }
    }

    /// Returns the part of `rect` that shows the tab.
    fn face(&self, rect: Rect, theme: &Theme) -> Rect {
        rect.split_left(self.gap(theme)).1
    }

    /// Paints the fill of a tab that is glued to a panel: round at the top, and straight down
    /// into the panel, which is painted over that part. Their joint would show as a line
    /// where it falls between two pixels.
    fn paint_glued(&self, face: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        if self.selected || state.pressed {
            let fill = Fill::Solid(theme.colors.surface);
            canvas.fill_rect(face, theme.radii.large, fill);
            let lower = face.split_top(face.height / 2.0).1;
            let height = lower.height + theme.metrics.border_width;
            canvas.fill_rect(Rect { height, ..lower }, 0.0, fill);
        }
    }

    fn paint_capsule(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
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
        let metrics = &theme.metrics;
        if self.is_glued {
            // On a whole DIP, so the edges of the tabs are sharp.
            let width = (label.width + 2.0 * metrics.tab_padding).ceil();
            Size::new(width + self.gap(theme), metrics.tab_height)
        } else {
            let width = label.width + 2.0 * metrics.control_padding;
            Size::new(width, metrics.control_height)
        }
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let face = self.face(rect, theme);
        if self.is_glued {
            self.paint_glued(face, canvas, theme, state);
        } else {
            self.paint_capsule(face, canvas, theme, state);
        }
        canvas.text(&self.label, face, &self.text_style(theme, state));
    }

    fn paint_focus(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        let color = theme.colors.focus;
        if !self.is_glued {
            paint_outer_ring(rect, theme.radii.medium, color, canvas, theme);
            return;
        }
        // Inside the tab: a ring around it would reach over the tab beside it and across
        // the joint with the panel.
        let width = theme.metrics.focus_width;
        let face = self.face(rect, theme);
        let radius = theme.radii.large - width / 2.0;
        // Square at the bottom like the tab: the round corners there are clipped away.
        let mut ring = face.inset(width / 2.0, width / 2.0);
        ring.height += theme.radii.large + width;
        canvas.push_clip(face);
        canvas.stroke_rect(ring, radius, Stroke::solid(color, width));
        canvas.pop_clip();
        let bottom = face.split_top(face.height - width).1;
        canvas.fill_rect(bottom, 0.0, Fill::Solid(color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, FontWeight, RecordingCanvas};
    use crate::theme::Color;
    use crate::widget::test_support::{Look, Touch, assert_looks, look, message_at, render};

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

    /// Returns the glued tabs "Lighting" and "Keys" with `selected` selected.
    fn glued(selected: usize) -> Tabs<u8> {
        Tabs::new(
            [("Lighting", 0), ("Keys", 1)].map(|(l, m)| (l.to_owned(), m)),
            selected,
        )
        .glued()
    }

    /// Returns the filled rectangles and their radii.
    fn fills(canvas: &RecordingCanvas) -> Vec<(Rect, f32)> {
        let calls = canvas.calls().iter();
        calls
            .filter_map(|call| match call {
                DrawCall::FillRect { rect, radius, .. } => Some((*rect, *radius)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn glued_tabs_look_by_their_state() {
        let theme = Theme::dark();
        let colors = &theme.colors;
        let size = Size::new(200.0, 38.0);
        let tab = |selected| Tabs::new([("Keys".to_owned(), 0)], selected).glued();
        let look_of = |fills: &[Color], text, weight| Look {
            fills: fills.to_vec(),
            texts: vec![(text, weight)],
            ..Look::default()
        };
        let (rest, chosen) = (usize::MAX, 0);
        let filled = [colors.surface; 2];

        assert_looks(&[
            (
                "rest",
                look(tab(rest), size, Touch::No),
                look_of(&[], colors.text_muted, FontWeight::Regular),
            ),
            (
                "hover",
                look(tab(rest), size, Touch::Hovered),
                look_of(&[], colors.text, FontWeight::Regular),
            ),
            (
                "pressed",
                look(tab(rest), size, Touch::Pressed),
                look_of(&filled, colors.text, FontWeight::Regular),
            ),
            (
                "chosen",
                look(tab(chosen), size, Touch::No),
                look_of(&filled, colors.text, FontWeight::Semibold),
            ),
        ]);
        for touch in [Touch::Hovered, Touch::Pressed] {
            assert_eq!(
                look(tab(chosen), size, touch),
                look(tab(chosen), size, Touch::No)
            );
        }
    }

    #[test]
    fn glued_tab_is_round_at_the_top_and_reaches_under_the_panel() {
        let theme = Theme::dark();
        let height = theme.metrics.tab_height;

        let (element, canvas) = render(glued(0), Size::new(400.0, height), None);

        let tab = element.children()[0].rect();
        assert_eq!(tab.height, height);
        let (_, lower) = tab.split_top(height / 2.0);
        // The panel is painted over what reaches into it. Without that, a line of the window
        // shows through where their joint falls between two pixels, as at 125 %.
        let lower = Rect {
            height: lower.height + theme.metrics.border_width,
            ..lower
        };
        assert_eq!(fills(&canvas), [(tab, theme.radii.large), (lower, 0.0)]);
    }

    #[test]
    fn glued_tabs_stand_a_small_gap_apart_from_the_left_edge_on() {
        let theme = Theme::dark();
        let size = Size::new(400.0, theme.metrics.tab_height);
        let face = |selected| fills(&render(glued(selected), size, None).1)[0].0;

        let (first, second) = (face(0), face(1));

        assert!(first.x.abs() < f32::EPSILON, "{first:?}");
        assert_eq!(second.x, first.right() + theme.metrics.tab_gap);
    }

    #[test]
    fn selection_moves_no_glued_tab() {
        let size = Size::new(400.0, 38.0);
        let rects = |selected| {
            let (element, _) = render(glued(selected), size, None);
            [0, 1].map(|tab: usize| element.children()[tab].rect())
        };

        assert_eq!(rects(0), rects(1));
    }

    #[test]
    fn glued_tab_has_its_focus_ring_inside_on_both_grounds() {
        let theme = Theme::dark();
        let colors = &theme.colors;
        let size = Size::new(400.0, theme.metrics.tab_height);
        let face = fills(&render(glued(0), size, None).1)[0].0;
        // On the panel color under the selected tab, and on the window under another.
        for (selected, ground) in [(0, colors.surface), (1, colors.background)] {
            let (element, _) = render(glued(selected), size, None);
            let mut canvas = RecordingCanvas::new();

            element.children()[0].paint_focus(&mut canvas, &theme);

            // Round at the top like the tab: the corners below lie under the clip. Square at
            // the bottom: a straight line closes it.
            let [
                DrawCall::PushClip { rect: clip },
                DrawCall::StrokeRect {
                    rect,
                    radius,
                    stroke,
                },
                DrawCall::PopClip,
                DrawCall::FillRect {
                    rect: bottom,
                    radius: corner,
                    fill,
                },
            ] = canvas.calls()
            else {
                panic!("{:?}", canvas.calls());
            };
            let width = theme.metrics.focus_width;
            let half = stroke.width / 2.0;
            let outer = rect.inset(-half, -half);
            assert_eq!(*clip, face, "{selected}");
            assert_eq!(
                (outer.x, outer.y, outer.width),
                (face.x, face.y, face.width)
            );
            assert!(outer.bottom() - width - radius - half >= face.bottom());
            assert_eq!((stroke.width, stroke.color), (width, colors.focus));
            let line = Rect::new(face.x, face.bottom() - width, face.width, width);
            assert_eq!((*bottom, *corner), (line, 0.0), "{selected}");
            assert_eq!(*fill, Fill::Solid(colors.focus));
            assert!(colors.focus.contrast(ground) >= 3.0, "{selected}");
        }
    }
}
