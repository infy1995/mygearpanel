//! Tabs glued to the panel below them.

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{TextRole, Theme};

/// A row of page names on top of a panel. The selected one has the tone of the panel and no gap
/// to it; it is not in the accent color, which marks the chosen values on the page.
#[derive(Debug, Clone)]
pub struct Tabs<Msg> {
    names: Vec<(String, Msg)>,
    selected: usize,
}

impl<Msg> Tabs<Msg> {
    /// Creates tabs from `tabs` (label and message each), with tab
    /// `selected` (an index into `tabs`) selected.
    pub fn new(tabs: impl IntoIterator<Item = (String, Msg)>, selected: usize) -> Self {
        Self {
            names: tabs.into_iter().collect(),
            selected,
        }
    }
}

impl<Msg: 'static> From<Tabs<Msg>> for Element<Msg> {
    fn from(tabs: Tabs<Msg>) -> Self {
        let children = tabs
            .names
            .into_iter()
            .enumerate()
            .map(|(index, (label, msg))| {
                let key = label.clone();
                Self::leaf(Tab {
                    label,
                    selected: index == tabs.selected,
                    follows_another: index > 0,
                })
                .key(key)
                .on_click(msg)
            })
            .collect();
        // The tabs keep their small gap inside themselves: no step of the scale is so small.
        Self::row(children).background(TabRow)
    }
}

/// What the row says: it paints nothing.
#[derive(Debug, Clone, Copy)]
struct TabRow;

impl Draw for TabRow {
    fn paint(&self, _rect: Rect, _canvas: &mut dyn Canvas, _theme: &Theme, _state: State) {}

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::new(Kind::Tabs)
    }
}

/// One tab of [`Tabs`].
#[derive(Debug, Clone)]
struct Tab {
    label: String,
    selected: bool,
    follows_another: bool,
}

impl Tab {
    fn text_style(&self, theme: &Theme, state: State) -> TextStyle {
        let is_lit = state.hovered || state.pressed;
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

    /// Returns the room before the shape of the tab, which parts it from the one before.
    fn gap(&self, theme: &Theme) -> f32 {
        if self.follows_another {
            theme.metrics.tab_gap
        } else {
            0.0
        }
    }

    /// Returns the part of `rect` that shows the tab.
    fn face(&self, rect: Rect, theme: &Theme) -> Rect {
        rect.split_left(self.gap(theme)).1
    }

    /// Paints the fill of the tab: round at the top, and straight down
    /// into the panel, which is painted over that part. Their joint would show as a line
    /// where it falls between two pixels.
    fn paint_fill(&self, face: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        if self.selected || state.pressed {
            let fill = Fill::Solid(theme.colors.surface);
            canvas.fill_rect(face, theme.radii.large, fill);
            let lower = face.split_top(face.height / 2.0).1;
            let height = lower.height + theme.metrics.border_width;
            canvas.fill_rect(Rect { height, ..lower }, 0.0, fill);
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
        // On a whole DIP, so the edges of the tabs are sharp.
        let width = (label.width + 2.0 * metrics.tab_padding).ceil();
        Size::new(width + self.gap(theme), metrics.tab_height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let face = self.face(rect, theme);
        self.paint_fill(face, canvas, theme, state);
        canvas.text(&self.label, face, &self.text_style(theme, state));
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            name: self.label.clone(),
            is_on: Some(self.selected),
            ..Telling::new(Kind::Tab)
        }
    }

    fn paint_focus(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        let color = theme.colors.focus;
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
    fn tabs_click_sends_message_of_tab() {
        let (element, _) = render(tabs(), Size::new(400.0, 40.0), None);
        let third = element.children()[2].rect().center();

        assert_eq!(message_at(&element, third), Some(2));
    }

    /// Returns the tabs "Lighting" and "Keys" with `selected` selected.
    fn two(selected: usize) -> Tabs<u8> {
        Tabs::new(
            [("Lighting", 0), ("Keys", 1)].map(|(l, m)| (l.to_owned(), m)),
            selected,
        )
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
    fn tabs_look_by_their_state() {
        let theme = Theme::dark();
        let colors = &theme.colors;
        let size = Size::new(200.0, 38.0);
        let tab = |selected| Tabs::new([("Keys".to_owned(), 0)], selected);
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
    fn tab_is_round_at_the_top_and_reaches_under_the_panel() {
        let theme = Theme::dark();
        let height = theme.metrics.tab_height;

        let (element, canvas) = render(two(0), Size::new(400.0, height), None);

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
    fn tabs_stand_a_small_gap_apart_from_the_left_edge_on() {
        let theme = Theme::dark();
        let size = Size::new(400.0, theme.metrics.tab_height);
        let face = |selected| fills(&render(two(selected), size, None).1)[0].0;

        let (first, second) = (face(0), face(1));

        assert!(first.x.abs() < f32::EPSILON, "{first:?}");
        assert_eq!(second.x, first.right() + theme.metrics.tab_gap);
    }

    #[test]
    fn selection_moves_no_tab() {
        let size = Size::new(400.0, 38.0);
        let rects = |selected| {
            let (element, _) = render(two(selected), size, None);
            [0, 1].map(|tab: usize| element.children()[tab].rect())
        };

        assert_eq!(rects(0), rects(1));
    }

    #[test]
    fn tab_has_its_focus_ring_inside_on_both_grounds() {
        let theme = Theme::dark();
        let colors = &theme.colors;
        let size = Size::new(400.0, theme.metrics.tab_height);
        let face = fills(&render(two(0), size, None).1)[0].0;
        // On the panel color under the selected tab, and on the window under another.
        for (selected, ground) in [(0, colors.surface), (1, colors.background)] {
            let (element, _) = render(two(selected), size, None);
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
