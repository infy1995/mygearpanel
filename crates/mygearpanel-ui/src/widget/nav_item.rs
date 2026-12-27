//! A full-width sidebar navigation row with an icon, a label and an
//! optional muted detail underneath.

use crate::canvas::{Canvas, Fill, TextMeasure, TextStyle};
use crate::element::{Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Glyph, TextRole, Theme};

/// A sidebar navigation item with an icon, a label and an optional muted
/// detail (e.g. battery level or status) stacked below the label.
#[derive(Debug, Clone)]
pub struct NavItem<Msg> {
    face: NavItemFace,
    on_click: Option<Msg>,
}

impl<Msg> NavItem<Msg> {
    /// Creates a navigation item with `glyph` and `label`.
    pub fn new(glyph: Glyph, label: impl Into<String>) -> Self {
        Self {
            face: NavItemFace {
                glyph,
                label: label.into(),
                detail: None,
                notes: Vec::new(),
                selected: false,
            },
            on_click: None,
        }
    }

    /// Returns the navigation item with a muted `detail` below the label.
    #[must_use]
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.face.detail = Some(detail.into());
        self
    }

    /// Returns the navigation item with `glyph` at its end, for a state that
    /// needs attention. More of them stand side by side, in the order they came.
    #[must_use]
    pub fn note(mut self, glyph: Glyph) -> Self {
        self.face.notes.push(glyph);
        self
    }

    /// Returns the navigation item shown as selected or not.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.face.selected = selected;
        self
    }

    /// Returns the navigation item sending `msg` when clicked.
    #[must_use]
    pub fn on_click(mut self, msg: Msg) -> Self {
        self.on_click = Some(msg);
        self
    }
}

impl<Msg: 'static> From<NavItem<Msg>> for Element<Msg> {
    fn from(item: NavItem<Msg>) -> Self {
        let key = item.face.label.clone();
        let element = Self::leaf(item.face).key(key).width(Length::Fill);
        match item.on_click {
            Some(msg) => element.on_click(msg),
            None => element,
        }
    }
}

/// What a navigation item paints.
#[derive(Debug, Clone)]
struct NavItemFace {
    glyph: Glyph,
    label: String,
    detail: Option<String>,
    notes: Vec<Glyph>,
    selected: bool,
}

impl NavItemFace {
    fn label_style(&self, theme: &Theme) -> TextStyle {
        let role = if self.selected {
            TextRole::ControlSelected
        } else {
            TextRole::Control
        };
        theme.text_style(role)
    }

    fn detail_style(theme: &Theme) -> TextStyle {
        theme.text_style(TextRole::Caption)
    }

    fn one_line(
        text: &mut dyn TextMeasure,
        content: &str,
        style: &TextStyle,
        max_width: f32,
    ) -> Size {
        let natural = text.measure_text(content, style, f32::INFINITY);
        Size::new(natural.width.min(max_width), natural.height)
    }

    /// Returns the width of the signs at the end.
    fn notes_width(&self, theme: &Theme) -> f32 {
        let gap = theme.spacing.xs;
        let step = theme.metrics.icon_size + gap;
        self.notes.iter().map(|_| step).sum::<f32>() - if self.notes.is_empty() { 0.0 } else { gap }
    }

    /// Returns the width that is left of and right of the text.
    fn horizontal_overhead(&self, theme: &Theme) -> f32 {
        let pad_x = theme.spacing.m;
        let icon = theme.metrics.icon_size + theme.spacing.m;
        let notes = if self.notes.is_empty() {
            0.0
        } else {
            self.notes_width(theme) + theme.spacing.m
        };
        2.0 * pad_x + icon + notes
    }

    /// Measures the label and optional detail on one line, each no wider than
    /// `max_width` (longer text is trimmed with an ellipsis when painted).
    fn text_sizes(
        &self,
        max_width: f32,
        text: &mut dyn TextMeasure,
        theme: &Theme,
    ) -> (Size, Option<Size>) {
        let label = Self::one_line(text, &self.label, &self.label_style(theme), max_width);
        let detail = self
            .detail
            .as_deref()
            .map(|detail| Self::one_line(text, detail, &Self::detail_style(theme), max_width));
        (label, detail)
    }
}

impl Draw for NavItemFace {
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let pad_y = theme.spacing.s;
        let overhead = self.horizontal_overhead(theme);
        let max_text = if available.width.is_finite() {
            (available.width - overhead).max(0.0)
        } else {
            f32::INFINITY
        };
        let (label, detail) = self.text_sizes(max_text, text, theme);
        let text_width = label.width.max(detail.map_or(0.0, |size| size.width));
        let text_height = label.height + detail.map_or(0.0, |size| size.height);
        let width = overhead + text_width;
        let height = (2.0 * pad_y + text_height).max(theme.metrics.nav_item_height);
        Size::new(width, height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let background = match (self.selected, state.pressed, state.hovered) {
            (true, _, _) => Some(colors.accent_subtle),
            (false, true, _) => Some(colors.background),
            (false, false, true) => Some(colors.surface),
            (false, false, false) => None,
        };
        if let Some(color) = background {
            canvas.fill_rect(rect, theme.radii.medium, Fill::Solid(color));
        }
        if self.selected {
            let bar_height = rect.height * 0.5;
            let bar = Rect::new(
                rect.x,
                rect.y + (rect.height - bar_height) / 2.0,
                theme.metrics.nav_bar_width,
                bar_height,
            );
            canvas.fill_rect(bar, theme.radii.full, Fill::Solid(colors.accent));
        }

        let pad_x = theme.spacing.m;
        let gap = theme.spacing.m;
        let icon_size = theme.metrics.icon_size;
        let icon_color = if self.selected {
            colors.accent
        } else {
            colors.text
        };
        let icon_rect = Rect::new(rect.x + pad_x, rect.y, icon_size, rect.height);
        canvas.icon(self.glyph, icon_rect, icon_size, icon_color);

        let mut x = rect.right() - pad_x - self.notes_width(theme);
        for glyph in &self.notes {
            let note_rect = Rect::new(x, rect.y, icon_size, rect.height);
            canvas.icon(*glyph, note_rect, icon_size, colors.warning);
            x = note_rect.right() + theme.spacing.xs;
        }

        let text_x = rect.x + pad_x + icon_size + gap;
        let text_w = (rect.width - self.horizontal_overhead(theme)).max(0.0);
        let (label_size, detail_size) = self.text_sizes(text_w, canvas, theme);
        let total_height = label_size.height + detail_size.map_or(0.0, |size| size.height);
        let top = rect.y + (rect.height - total_height) / 2.0;

        let label_rect = Rect::new(text_x, top, text_w, label_size.height);
        canvas.text_trimmed(&self.label, label_rect, &self.label_style(theme));
        if let (Some(detail), Some(size)) = (&self.detail, detail_size) {
            let detail_rect = Rect::new(text_x, label_rect.bottom(), text_w, size.height);
            canvas.text_trimmed(detail, detail_rect, &Self::detail_style(theme));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::element::Interaction;
    use crate::geometry::Point;
    use crate::widget::test_support::{measure, message_at, render};

    #[test]
    fn nav_item_unselected_is_transparent_and_paints_icon_label_and_detail() {
        let theme = Theme::dark();
        let item = NavItem::<u8>::new(Glyph::MOUSE, "PRO X").detail("85%");

        let (_, canvas) = render(item, Size::new(200.0, 56.0), None);

        assert_eq!(canvas.fill_colors(), Vec::new());
        assert!(
            !canvas
                .calls()
                .iter()
                .any(|call| matches!(call, DrawCall::StrokeRect { .. }))
        );
        let icons: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::Icon { glyph, color, .. } => Some((*glyph, *color)),
                _ => None,
            })
            .collect();
        assert_eq!(icons, vec![(Glyph::MOUSE, theme.colors.text)]);
        assert_eq!(canvas.texts(), vec!["PRO X", "85%"]);

        let text_rects: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::Text { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        assert_eq!(text_rects.len(), 2);
        assert!(text_rects[1].y >= text_rects[0].bottom());
    }

    #[test]
    fn nav_item_selected_paints_accent_subtle_and_accent_icon() {
        let theme = Theme::dark();
        let item = NavItem::<u8>::new(Glyph::MOUSE, "PRO X").selected(true);

        let (_, canvas) = render(item, Size::new(200.0, 40.0), None);

        let fills: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::FillRect { radius, fill, .. } => Some((*radius, *fill)),
                _ => None,
            })
            .collect();
        assert_eq!(
            fills[0],
            (theme.radii.medium, Fill::Solid(theme.colors.accent_subtle))
        );
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::Icon { color, .. } if *color == theme.colors.accent
        )));
    }

    #[test]
    fn nav_item_selected_paints_accent_bar_on_left_edge() {
        let theme = Theme::dark();
        let item = NavItem::<u8>::new(Glyph::MOUSE, "PRO X").selected(true);

        let (_, canvas) = render(item, Size::new(200.0, 40.0), None);

        let bars: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::FillRect { rect, radius, fill }
                    if *fill == Fill::Solid(theme.colors.accent) =>
                {
                    Some((*rect, *radius))
                }
                _ => None,
            })
            .collect();
        let [(bar, radius)] = bars.as_slice() else {
            panic!("expected one accent bar, got {bars:?}");
        };
        assert_eq!(bar.x, 0.0);
        assert_eq!(bar.width, theme.metrics.nav_bar_width);
        assert_eq!(bar.height, 20.0);
        assert_eq!(bar.y, 10.0);
        assert_eq!(*radius, theme.radii.full);
    }

    #[test]
    fn nav_item_unselected_paints_no_accent_bar() {
        let theme = Theme::dark();
        let item = NavItem::new(Glyph::MOUSE, "PRO X").on_click(1_u8);

        let (_, canvas) = render(item, Size::new(200.0, 40.0), Some(Point::new(100.0, 20.0)));

        assert!(!canvas.fill_colors().contains(&theme.colors.accent));
    }

    #[test]
    fn nav_item_hover_paints_surface_tint() {
        let theme = Theme::dark();
        let item = NavItem::new(Glyph::MOUSE, "PRO X").on_click(1_u8);

        let (_, canvas) = render(item, Size::new(200.0, 40.0), Some(Point::new(100.0, 20.0)));

        assert_eq!(canvas.fill_colors(), vec![theme.colors.surface]);
    }

    #[test]
    fn nav_item_pressed_paints_a_darker_tint_than_hover() {
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        let mut element: Element<u8> = NavItem::new(Glyph::MOUSE, "PRO X").on_click(1).into();
        element.layout(Rect::new(0.0, 0.0, 200.0, 40.0), &mut canvas, &theme);
        let interaction = Interaction {
            pressed: element.hit_test(Point::new(100.0, 20.0)),
            ..Interaction::default()
        };

        element.paint(&mut canvas, &theme, &interaction);

        assert_eq!(canvas.fill_colors(), vec![theme.colors.background]);
    }

    #[test]
    fn nav_item_note_is_at_the_end_and_the_text_stops_before_it() {
        let theme = Theme::dark();
        let item = NavItem::<u8>::new(Glyph::HEADSET, "A headset with a very long name")
            .note(Glyph::MIC_OFF);

        let (_, canvas) = render(item, Size::new(160.0, 40.0), None);

        let note = canvas.calls().iter().find_map(|call| match call {
            DrawCall::Icon {
                glyph, rect, color, ..
            } if *glyph == Glyph::MIC_OFF => Some((*rect, *color)),
            _ => None,
        });
        let (note, color) = note.expect("the note is painted");
        assert_eq!(color, theme.colors.warning);
        assert_eq!(note.right(), 160.0 - theme.spacing.m);
        assert!(canvas.calls().iter().all(|call| match call {
            DrawCall::Text { rect, .. } => rect.right() <= note.x,
            _ => true,
        }));
    }

    #[test]
    fn nav_item_notes_stand_side_by_side_after_the_text() {
        let theme = Theme::dark();
        let item = NavItem::<u8>::new(Glyph::HEADSET, "A headset with a very long name")
            .note(Glyph::MIC_OFF)
            .note(Glyph::BATTERY_LOW);

        let (_, canvas) = render(item, Size::new(200.0, 40.0), None);

        let place = |wanted: Glyph| {
            let mut calls = canvas.calls().iter();
            let rect = calls.find_map(|call| match call {
                DrawCall::Icon { glyph, rect, .. } if *glyph == wanted => Some(*rect),
                _ => None,
            });
            rect.expect("the note is painted")
        };
        let (first, second) = (place(Glyph::MIC_OFF), place(Glyph::BATTERY_LOW));
        assert_eq!(second.right(), 200.0 - theme.spacing.m);
        assert_eq!(second.x - first.right(), theme.spacing.xs);
        assert!(canvas.calls().iter().all(|call| match call {
            DrawCall::Text { rect, .. } => rect.right() <= first.x,
            _ => true,
        }));
    }

    #[test]
    fn nav_item_click_sends_message() {
        let item = NavItem::new(Glyph::HEADSET, "Headset").on_click(5_u8);

        let (element, _) = render(item, Size::new(200.0, 40.0), None);

        assert_eq!(message_at(&element, Point::new(20.0, 20.0)), Some(5));
    }

    #[test]
    fn nav_item_detail_makes_it_taller_and_long_label_is_trimmed_on_one_line() {
        let plain: Element<u8> = NavItem::new(Glyph::MOUSE, "Mouse").into();
        let detailed: Element<u8> = NavItem::new(Glyph::MOUSE, "Mouse").detail("85%").into();

        assert!(measure(&detailed).height > measure(&plain).height);

        let long_item: Element<u8> = NavItem::new(
            Glyph::MOUSE,
            "Logitech G PRO X Superlight 2 Wireless Gaming Mouse",
        )
        .detail("85%")
        .into();
        let measured = long_item.measure(
            Size::new(160.0, 1000.0),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        );
        assert_eq!(measured.height, measure(&detailed).height);
        let (_, canvas) = render(long_item, Size::new(160.0, measured.height), None);
        assert!(
            canvas
                .calls()
                .iter()
                .all(|call| !matches!(call, DrawCall::Text { trimmed: false, .. }))
        );
        let text_rects: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::Text { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        assert_eq!(text_rects.len(), 2);
        assert!(text_rects[1].y >= text_rects[0].bottom());
    }
}
