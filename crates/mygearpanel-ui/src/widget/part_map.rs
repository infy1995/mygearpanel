//! A drawing of a device whose parts are picked: the keys of a keyboard.

use std::rc::Rc;

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure};
use crate::element::{Area, Draw, Element, Pick, State};
use crate::geometry::{Point, Rect, Size};
use crate::theme::{Color, TextRole, Theme};

/// Gap around each part, in DIPs, so neighbours do not touch.
const GAP: f32 = 1.0;

/// Height of the band that shows the light of a part, in DIPs.
const BAND: f32 = 4.0;

/// Overlaps up to this are rounding, in the unit of the map.
const TOUCHING: f32 = 0.01;

/// Width no label reaches, so it is measured on one line, in DIPs.
const ONE_LINE: f32 = 1000.0;

/// Smallest text of a label that does not fit its part, in DIPs.
const SMALLEST_LABEL: f32 = 7.0;

/// One part of a [`PartMap`].
#[derive(Debug, Clone, PartialEq)]
pub struct MapPart {
    rect: Rect,
    label: String,
    light: Option<Color>,
    selected: bool,
    marked: bool,
    strip: bool,
}

impl MapPart {
    /// Creates a part at `rect`, in the unit of the map, with a short `label`.
    pub fn new(rect: Rect, label: impl Into<String>) -> Self {
        Self {
            rect,
            label: label.into(),
            light: None,
            selected: false,
            marked: false,
            strip: false,
        }
    }

    /// Creates a part that is only a light, without a face or a label.
    #[must_use]
    pub fn strip(rect: Rect) -> Self {
        Self {
            strip: true,
            ..Self::new(rect, "")
        }
    }

    /// Returns the part showing the color of its light. A part without one
    /// shows no band: its color is not known.
    #[must_use]
    pub const fn light(mut self, light: Option<Color>) -> Self {
        self.light = light;
        self
    }

    /// Marks the part as picked (`true`) or not.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Marks the part with a dot (`true`): the user changed what it does.
    #[must_use]
    pub const fn marked(mut self, marked: bool) -> Self {
        self.marked = marked;
        self
    }
}

/// What the user picked on a [`PartMap`], with indexes of its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapPick {
    /// One part, with a click.
    Part(usize),
    /// Every part a frame drawn with the mouse touches, in the order of the
    /// map. The part it started on, if any, is `start`.
    Frame {
        /// The part the frame started on.
        start: Option<usize>,
        /// The parts it touches.
        parts: Vec<usize>,
    },
    /// The arrow keys went to this part.
    Cursor(usize),
    /// Everything picked is dropped.
    Clear,
}

/// A drawing made of parts, e.g. the keys of a keyboard, as wide as its
/// place.
///
/// With [`PartMap::on_pick`] a click picks a part and a frame drawn with the
/// mouse picks all it touches. The map is one stop for the Tab key; the arrow
/// keys move from part to part ([`PartMap::cursor`]).
#[derive(Debug, Clone)]
pub struct PartMap {
    size: Size,
    parts: Vec<MapPart>,
    cursor: Option<usize>,
    enabled: bool,
}

impl PartMap {
    /// Creates a map of `size` with `parts`, both in the same unit.
    #[must_use]
    pub const fn new(size: Size, parts: Vec<MapPart>) -> Self {
        Self {
            size,
            parts,
            cursor: None,
            enabled: true,
        }
    }

    /// Returns the map with the arrow keys at the part with index `cursor`.
    #[must_use]
    pub const fn cursor(mut self, cursor: Option<usize>) -> Self {
        self.cursor = cursor;
        self
    }

    /// Returns the map enabled (the default) or muted. A muted one belongs
    /// without [`PartMap::on_pick`].
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Returns the map as an element that sends what `on_pick` makes of each
    /// pick; `None` sends nothing.
    pub fn on_pick<Msg: 'static>(
        self,
        on_pick: impl Fn(MapPick) -> Option<Msg> + 'static,
    ) -> Element<Msg> {
        let rects: Rc<[Rect]> = self.parts.iter().map(|part| part.rect).collect();
        let (size, cursor) = (self.size, self.cursor);
        Element::from(self).on_pick(move |pick| {
            let picked = match pick {
                Pick::Area(area) => picked_by(area, size, &rects)?,
                Pick::Move(right, down) => {
                    MapPick::Cursor(next_part(&rects, cursor, (right, down))?)
                }
                Pick::Toggle => MapPick::Part(cursor?),
                Pick::Clear => MapPick::Clear,
            };
            on_pick(picked)
        })
    }
}

impl<Msg: 'static> From<PartMap> for Element<Msg> {
    fn from(map: PartMap) -> Self {
        Self::leaf(map)
    }
}

/// Returns `area` as a rectangle in the unit of a map of `size`.
fn frame(area: Area, size: Size) -> Rect {
    let (left, right) = (area.from.x.min(area.to.x), area.from.x.max(area.to.x));
    let (top, bottom) = (area.from.y.min(area.to.y), area.from.y.max(area.to.y));
    Rect::new(
        left * size.width,
        top * size.height,
        (right - left) * size.width,
        (bottom - top) * size.height,
    )
}

fn touches(frame: Rect, part: Rect) -> bool {
    frame.x <= part.right()
        && part.x <= frame.right()
        && frame.y <= part.bottom()
        && part.y <= frame.bottom()
}

/// Returns what the user picked with `area`; `None` between the parts.
fn picked_by(area: Area, size: Size, rects: &[Rect]) -> Option<MapPick> {
    let at = |point: Point| {
        let point = Point::new(point.x * size.width, point.y * size.height);
        rects.iter().position(|rect| rect.contains(point))
    };
    let start = at(area.from);
    // A hand that shakes during a click stays on the part.
    if start.is_some() && start == at(area.to) {
        return start.map(MapPick::Part);
    }
    let frame = frame(area, size);
    let parts: Vec<usize> = (0..rects.len())
        .filter(|&index| touches(frame, rects[index]))
        .collect();
    (!parts.is_empty() && area.from != area.to).then_some(MapPick::Frame { start, parts })
}

/// Returns the part next to the part `from` in the direction `(right,
/// down)`; the first part if there is no `from`.
///
/// Left and right stay in the row, up and down in the column: only parts
/// beside `from` count, the nearest first, then the one with most of its side
/// next to it.
fn next_part(rects: &[Rect], from: Option<usize>, (right, down): (i8, i8)) -> Option<usize> {
    let Some(from) = from else {
        return (!rects.is_empty()).then_some(0);
    };
    let origin = *rects.get(from)?;
    let rank = |rect: &Rect| {
        let gap = if right > 0 {
            rect.x - origin.right()
        } else if right < 0 {
            origin.x - rect.right()
        } else if down > 0 {
            rect.y - origin.bottom()
        } else {
            origin.y - rect.bottom()
        };
        let beside = if right == 0 {
            rect.right().min(origin.right()) - rect.x.max(origin.x)
        } else {
            rect.bottom().min(origin.bottom()) - rect.y.max(origin.y)
        };
        (gap > -TOUCHING && beside > TOUCHING).then_some((gap, -beside))
    };
    rects
        .iter()
        .enumerate()
        .filter(|&(index, _)| index != from)
        .filter_map(|(index, rect)| Some((index, rank(rect)?)))
        .min_by(|(_, one), (_, other)| {
            let by_gap = one.0.total_cmp(&other.0);
            by_gap.then(one.1.total_cmp(&other.1))
        })
        .map(|(index, _)| index)
}

impl PartMap {
    fn paint_part(
        &self,
        part: &MapPart,
        rect: Rect,
        is_framed: bool,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let colors = &theme.colors;
        let radius = theme.radii.small;
        let face = match (part.selected, self.enabled, is_framed) {
            (true, true, _) => colors.accent,
            (_, true, true) => colors.control_hover,
            _ => colors.control,
        };
        if part.strip {
            let fill = part.light.unwrap_or(face);
            canvas.fill_rect(rect, radius, Fill::Solid(fill));
            if part.selected || is_framed {
                let width = theme.metrics.focus_width;
                canvas.stroke_rect(
                    rect.inset(-width / 2.0, -width / 2.0),
                    radius,
                    // Lights often have a color close to the accent.
                    Stroke::solid(
                        if part.selected {
                            colors.text
                        } else {
                            colors.accent
                        },
                        width,
                    ),
                );
            }
            return;
        }
        canvas.fill_rect(rect, radius, Fill::Solid(face));
        let (_, below) = rect.split_top(rect.height - BAND - GAP);
        if let Some(light) = part.light {
            // On the accent color a band of the same color would be lost.
            let band = Rect::new(rect.x + BAND, below.y, rect.width - 2.0 * BAND, BAND);
            canvas.fill_rect(
                band.inset(-GAP, -GAP),
                radius,
                Fill::Solid(colors.background),
            );
            canvas.fill_rect(band, radius, Fill::Solid(light));
        }
        let color = match (part.selected, self.enabled) {
            (true, true) => colors.text_on_accent,
            (_, true) => colors.text,
            (_, false) => colors.text_muted,
        };
        let mut style = crate::canvas::TextStyle {
            color,
            ..theme
                .text_style(TextRole::Caption)
                .aligned(TextAlign::Center)
        };
        let label = if part.light.is_some() {
            Rect::new(rect.x, rect.y, rect.width, rect.height - BAND - 2.0 * GAP)
        } else {
            rect
        };
        // Labels shrink with the window instead of losing letters.
        let needed = canvas.measure_text(&part.label, &style, ONE_LINE);
        let fit = (label.width / needed.width.max(1.0)).min(label.height / needed.height.max(1.0));
        if fit < 1.0 {
            style.size = (style.size * fit).max(SMALLEST_LABEL);
        }
        canvas.text_trimmed(&part.label, label, &style);
        if part.marked {
            let dot = Rect::new(rect.right() - 2.0 * BAND, rect.y + BAND, BAND, BAND);
            canvas.fill_rect(dot, theme.radii.full, Fill::Solid(color));
        }
    }
}

impl Draw for PartMap {
    fn measure(&self, available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let width = available.width.min(theme.metrics.content_max_width);
        let height = if self.size.width > 0.0 {
            width * self.size.height / self.size.width
        } else {
            0.0
        };
        Size::new(width, height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        if self.size.width <= 0.0 {
            return;
        }
        let scale = rect.width / self.size.width;
        let place = |part: Rect| {
            Rect::new(
                rect.x + part.x * scale,
                rect.y + part.y * scale,
                part.width * scale,
                part.height * scale,
            )
        };
        let drawn = state
            .area
            .filter(|area| area.from != area.to)
            .map(|area| frame(area, self.size));
        for part in &self.parts {
            let is_framed = drawn.is_some_and(|drawn| touches(drawn, part.rect));
            let face = place(part.rect).inset(GAP, GAP);
            self.paint_part(part, face, is_framed, canvas, theme);
        }
        let width = theme.metrics.focus_width;
        let cursor = self.cursor.filter(|_| state.focused);
        if let Some(part) = cursor.and_then(|cursor| self.parts.get(cursor)) {
            canvas.stroke_rect(
                place(part.rect),
                theme.radii.small,
                Stroke::solid(theme.colors.focus, width),
            );
        }
        if let Some(drawn) = drawn {
            canvas.stroke_rect(
                place(drawn),
                theme.radii.small,
                Stroke::solid(theme.colors.accent, theme.metrics.border_width),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{measure, render};
    use super::*;

    /// Three keys in a row and one below the first.
    fn rects() -> Vec<Rect> {
        vec![
            Rect::new(0.0, 0.0, 1.0, 1.0),
            Rect::new(1.0, 0.0, 1.0, 1.0),
            Rect::new(2.5, 0.0, 1.5, 1.0),
            Rect::new(0.0, 1.0, 2.0, 1.0),
        ]
    }

    const SIZE: Size = Size::new(4.0, 2.0);

    fn area(from: (f32, f32), to: (f32, f32)) -> Area {
        Area {
            from: Point::new(from.0 / SIZE.width, from.1 / SIZE.height),
            to: Point::new(to.0 / SIZE.width, to.1 / SIZE.height),
        }
    }

    fn map() -> PartMap {
        let parts = rects()
            .into_iter()
            .zip(["Q", "W", "E", "A"])
            .map(|(rect, label)| MapPart::new(rect, label))
            .collect();
        PartMap::new(SIZE, parts)
    }

    #[test]
    fn picked_by_click_is_the_part_even_with_a_shaking_hand() {
        let picked = picked_by(area((1.2, 0.5), (1.4, 0.6)), SIZE, &rects());

        assert_eq!(picked, Some(MapPick::Part(1)));
    }

    #[test]
    fn picked_by_frame_is_all_it_touches_in_any_direction() {
        let expected = Some(MapPick::Frame {
            start: Some(1),
            parts: vec![0, 1, 3],
        });

        let up_left = picked_by(area((1.5, 0.9), (0.5, 0.2)), SIZE, &rects());
        assert_eq!(
            up_left,
            Some(MapPick::Frame {
                start: Some(1),
                parts: vec![0, 1],
            })
        );
        let down_left = picked_by(area((1.5, 0.5), (0.5, 1.5)), SIZE, &rects());
        assert_eq!(down_left, expected);
    }

    #[test]
    fn picked_by_click_between_the_parts_is_nothing() {
        assert_eq!(
            picked_by(area((2.2, 0.5), (2.2, 0.5)), SIZE, &rects()),
            None
        );
    }

    #[test]
    fn next_part_goes_along_the_rows_and_stops_at_the_edge() {
        let rects = rects();
        assert_eq!(next_part(&rects, None, (1, 0)), Some(0));
        assert_eq!(next_part(&rects, Some(0), (1, 0)), Some(1));
        assert_eq!(next_part(&rects, Some(1), (1, 0)), Some(2));
        assert_eq!(next_part(&rects, Some(2), (1, 0)), None);
        assert_eq!(next_part(&rects, Some(0), (0, 1)), Some(3));
        assert_eq!(next_part(&rects, Some(3), (0, -1)), Some(0));
        assert_eq!(next_part(&rects, Some(0), (0, -1)), None);
    }

    #[test]
    fn next_part_prefers_the_row_to_a_nearer_part_in_another_row() {
        // A wide key below two narrow ones, with a neighbour on its right.
        let rects = [
            Rect::new(0.0, 0.0, 1.0, 1.0),
            Rect::new(3.0, 0.0, 1.0, 1.0),
            Rect::new(0.0, 1.0, 6.0, 1.0),
            Rect::new(6.0, 1.0, 1.0, 1.0),
        ];

        assert_eq!(next_part(&rects, Some(2), (1, 0)), Some(3));
        assert_eq!(next_part(&rects, Some(3), (-1, 0)), Some(2));
        assert_eq!(next_part(&rects, Some(3), (0, -1)), None);
    }

    #[test]
    fn part_map_shows_the_cursor_only_with_the_focus() {
        let paint = |focused| {
            let mut canvas = crate::canvas::RecordingCanvas::new();
            let state = State {
                focused,
                ..State::default()
            };
            map().cursor(Some(1)).paint(
                Rect::new(0.0, 0.0, 400.0, 200.0),
                &mut canvas,
                &Theme::dark(),
                state,
            );
            let strokes = canvas.calls().iter();
            strokes
                .filter(|call| matches!(call, crate::canvas::DrawCall::StrokeRect { .. }))
                .count()
        };

        assert_eq!(paint(false), 0);
        assert_eq!(paint(true), 1);
    }

    #[test]
    fn part_map_keeps_its_proportions() {
        let element: Element<()> = map().into();
        let size = measure(&element);

        assert!((size.height - size.width / 2.0).abs() < 0.01, "{size:?}");
    }

    #[test]
    fn part_map_shows_labels_lights_and_the_picked_part() {
        let light = Color::rgba(1, 2, 3, 255);
        let mut map = map();
        map.parts[0] = map.parts[0].clone().light(Some(light)).selected(true);

        let (_, canvas) = render::<()>(map, Size::new(400.0, 200.0), None);

        assert_eq!(canvas.texts(), ["Q", "W", "E", "A"]);
        let fills = canvas.fill_colors();
        assert_eq!(fills.iter().filter(|&&color| color == light).count(), 1);
        assert!(fills.contains(&Theme::dark().colors.accent));
    }

    #[test]
    fn part_map_sends_picks_and_nothing_while_it_is_only_shown() {
        let element = map().cursor(Some(3)).on_pick(Some);
        let ids = element.clickable_ids();
        let id = ids[0];

        assert_eq!(element.pick(id, Pick::Toggle), Some(MapPick::Part(3)));
        assert_eq!(element.pick(id, Pick::Clear), Some(MapPick::Clear));
        assert_eq!(
            element.pick(id, Pick::Move(0, -1)),
            Some(MapPick::Cursor(0))
        );
        let shown: Element<()> = map().into();
        assert_eq!(shown.clickable_ids(), []);
    }
}
