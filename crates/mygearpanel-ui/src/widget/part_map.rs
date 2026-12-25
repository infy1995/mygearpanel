//! A drawing of a device whose parts are picked: the keys of a keyboard.

use std::rc::Rc;

use crate::canvas::{Canvas, Fill, Stroke, TextAlign, TextMeasure};
use crate::element::{Area, Draw, Element, Pick, State};
use crate::geometry::{Point, Rect, Size};
use crate::theme::{Color, Glyph, TextRole, Theme};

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

/// How much of the height of its place an icon takes at most.
const ICON_PART: f32 = 0.7;

/// One part of a [`PartMap`].
#[derive(Debug, Clone, PartialEq)]
pub struct MapPart {
    rect: Rect,
    label: String,
    icon: Option<Glyph>,
    light: Option<Color>,
    selected: bool,
    marked: bool,
    shape: Shape,
}

impl MapPart {
    /// Creates a part at `rect`, in the unit of the map, with a short `label`.
    pub fn new(rect: Rect, label: impl Into<String>) -> Self {
        Self {
            rect,
            label: label.into(),
            icon: None,
            light: None,
            selected: false,
            marked: false,
            shape: Shape::Key,
        }
    }

    /// Creates a part that is only a light, without a face or a label.
    #[must_use]
    pub fn strip(rect: Rect) -> Self {
        Self {
            shape: Shape::Strip,
            ..Self::new(rect, "")
        }
    }

    /// Creates a ring that is only a light, `thickness` wide in the unit of
    /// the map. Another part can lie in its hole, before it in the map.
    #[must_use]
    pub fn ring(rect: Rect, thickness: f32) -> Self {
        Self {
            shape: Shape::Ring(thickness),
            ..Self::new(rect, "")
        }
    }

    /// Returns the part as a circle, e.g. a wheel seen from above.
    #[must_use]
    pub const fn round(mut self) -> Self {
        self.shape = Shape::Round;
        self
    }

    /// Returns the part showing `icon` in place of its label.
    #[must_use]
    pub const fn icon(mut self, icon: Option<Glyph>) -> Self {
        self.icon = icon;
        self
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

    const fn spot(&self) -> Spot {
        Spot {
            rect: self.rect,
            is_round: matches!(self.shape, Shape::Round),
        }
    }

    /// Marks the part with a dot (`true`): the user changed what it does.
    #[must_use]
    pub const fn marked(mut self, marked: bool) -> Self {
        self.marked = marked;
        self
    }
}

/// The outline of a [`MapPart`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    Key,
    /// Only a light.
    Strip,
    Round,
    /// A light round a hole, this thick.
    Ring(f32),
}

/// Where a part can be picked.
#[derive(Debug, Clone, Copy)]
struct Spot {
    rect: Rect,
    is_round: bool,
}

impl Spot {
    fn contains(&self, point: Point) -> bool {
        let center = self.rect.center();
        let distance = (point.x - center.x).hypot(point.y - center.y);
        self.rect.contains(point) && (!self.is_round || distance <= self.rect.width / 2.0)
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
        let spots: Rc<[Spot]> = self.parts.iter().map(MapPart::spot).collect();
        let (size, cursor) = (self.size, self.cursor);
        Element::from(self).on_pick(move |pick| {
            let picked = match pick {
                Pick::Area(area) => picked_by(area, size, &spots)?,
                Pick::Move(right, down) => {
                    MapPick::Cursor(next_part(&spots, cursor, (right, down))?)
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

/// Returns whether `inner` lies in the hole of the ring at `outer`.
fn surrounds(outer: Rect, inner: Rect) -> bool {
    inner.x > outer.x
        && inner.y > outer.y
        && inner.right() < outer.right()
        && inner.bottom() < outer.bottom()
}

/// Returns what the user picked with `area`; `None` between the parts.
fn picked_by(area: Area, size: Size, spots: &[Spot]) -> Option<MapPick> {
    let at = |point: Point| {
        let point = Point::new(point.x * size.width, point.y * size.height);
        spots.iter().position(|spot| spot.contains(point))
    };
    let start = at(area.from);
    // A hand that shakes during a click stays on the part.
    if start.is_some() && start == at(area.to) {
        return start.map(MapPick::Part);
    }
    let frame = frame(area, size);
    let parts: Vec<usize> = (0..spots.len())
        .filter(|&index| touches(frame, spots[index].rect))
        .collect();
    (!parts.is_empty() && area.from != area.to).then_some(MapPick::Frame { start, parts })
}

/// Returns the part next to the part `from` in the direction `(right,
/// down)`; the first part if there is no `from`.
///
/// Left and right stay in the row, up and down in the column: only parts
/// beside `from` count, the nearest first, then the one with most of its side
/// next to it. What lies in the hole of a ring comes first from there.
fn next_part(spots: &[Spot], from: Option<usize>, (right, down): (i8, i8)) -> Option<usize> {
    let Some(from) = from else {
        return (!spots.is_empty()).then_some(0);
    };
    let origin = spots.get(from)?.rect;
    let rank = |rect: Rect| {
        if surrounds(origin, rect) {
            return Some((-1.0, 0.0));
        }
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
    spots
        .iter()
        .enumerate()
        .filter(|&(index, _)| index != from)
        .filter_map(|(index, spot)| Some((index, rank(spot.rect)?)))
        .min_by(|(_, one), (_, other)| {
            let by_gap = one.0.total_cmp(&other.0);
            by_gap.then(one.1.total_cmp(&other.1))
        })
        .map(|(index, _)| index)
}

impl PartMap {
    /// Paints `part` at `rect`, the place of its face; one unit of the map is
    /// `scale` DIPs.
    fn paint_part(
        &self,
        part: &MapPart,
        (rect, scale): (Rect, f32),
        is_framed: bool,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let colors = &theme.colors;
        let face = match (part.selected, self.enabled, is_framed) {
            (true, true, _) => colors.accent,
            (_, true, true) => colors.control_hover,
            _ => colors.control,
        };
        let radius = match part.shape {
            Shape::Key => theme.radii.small,
            Shape::Round => theme.radii.full,
            Shape::Strip => {
                let fill = part.light.unwrap_or(face);
                canvas.fill_rect(rect, theme.radii.small, Fill::Solid(fill));
                Self::paint_outline(part, rect, theme.radii.small, is_framed, canvas, theme);
                return;
            }
            Shape::Ring(thickness) => {
                let width = thickness * scale;
                let light = Stroke::solid(part.light.unwrap_or(face), width);
                let middle = (rect.width - width) / 2.0;
                canvas.arc(rect.center(), middle, 0.0, 360.0, light);
                Self::paint_outline(part, rect, theme.radii.full, is_framed, canvas, theme);
                return;
            }
        };
        canvas.fill_rect(rect, radius, Fill::Solid(face));
        let (_, below) = rect.split_top(rect.height - BAND - GAP);
        if let Some(light) = part.light {
            // On the accent color a band of the same color would be lost.
            let side = if part.shape == Shape::Round {
                rect.width / 3.0
            } else {
                BAND
            };
            let band = Rect::new(rect.x + side, below.y, rect.width - 2.0 * side, BAND);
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
        let sign = if part.light.is_some() {
            Rect::new(rect.x, rect.y, rect.width, rect.height - BAND - 2.0 * GAP)
        } else {
            rect
        };
        part.paint_sign(sign, color, canvas, theme);
        if part.marked {
            let (right, top) = if part.shape == Shape::Round {
                (rect.center().x + BAND / 2.0, rect.y + GAP)
            } else {
                (rect.right() - GAP, rect.y + GAP)
            };
            let dot = Rect::new(right - BAND, top, BAND, BAND);
            canvas.fill_rect(dot, theme.radii.full, Fill::Solid(color));
        }
    }

    /// Paints the outline of a light that is picked or lies in the frame.
    fn paint_outline(
        part: &MapPart,
        rect: Rect,
        radius: f32,
        is_framed: bool,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        if !part.selected && !is_framed {
            return;
        }
        // Lights often have a color close to the accent.
        let color = if part.selected {
            theme.colors.text
        } else {
            theme.colors.accent
        };
        let width = theme.metrics.focus_width;
        canvas.stroke_rect(
            rect.inset(-width / 2.0, -width / 2.0),
            radius,
            Stroke::solid(color, width),
        );
    }
}

impl MapPart {
    /// Paints the icon or the label into `rect`. Both shrink with the window
    /// instead of losing a part.
    fn paint_sign(&self, rect: Rect, color: Color, canvas: &mut dyn Canvas, theme: &Theme) {
        if let Some(icon) = self.icon {
            let size = theme.metrics.icon_size.min(rect.height * ICON_PART);
            canvas.icon(icon, rect, size, color);
            return;
        }
        let mut style = crate::canvas::TextStyle {
            color,
            ..theme
                .text_style(TextRole::Caption)
                .aligned(TextAlign::Center)
        };
        let needed = canvas.measure_text(&self.label, &style, ONE_LINE);
        let fit = (rect.width / needed.width.max(1.0)).min(rect.height / needed.height.max(1.0));
        if fit < 1.0 {
            style.size = (style.size * fit).max(SMALLEST_LABEL);
        }
        canvas.text_trimmed(&self.label, rect, &style);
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
            self.paint_part(part, (face, scale), is_framed, canvas, theme);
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

    fn spots(rects: Vec<Rect>) -> Vec<Spot> {
        let parts = rects.into_iter().map(|rect| MapPart::new(rect, ""));
        parts.map(|part| part.spot()).collect()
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
        let picked = picked_by(area((1.2, 0.5), (1.4, 0.6)), SIZE, &spots(rects()));

        assert_eq!(picked, Some(MapPick::Part(1)));
    }

    #[test]
    fn picked_by_frame_is_all_it_touches_in_any_direction() {
        let expected = Some(MapPick::Frame {
            start: Some(1),
            parts: vec![0, 1, 3],
        });

        let up_left = picked_by(area((1.5, 0.9), (0.5, 0.2)), SIZE, &spots(rects()));
        assert_eq!(
            up_left,
            Some(MapPick::Frame {
                start: Some(1),
                parts: vec![0, 1],
            })
        );
        let down_left = picked_by(area((1.5, 0.5), (0.5, 1.5)), SIZE, &spots(rects()));
        assert_eq!(down_left, expected);
    }

    #[test]
    fn picked_by_click_between_the_parts_is_nothing() {
        assert_eq!(
            picked_by(area((2.2, 0.5), (2.2, 0.5)), SIZE, &spots(rects())),
            None
        );
    }

    #[test]
    fn next_part_goes_along_the_rows_and_stops_at_the_edge() {
        let rects = spots(rects());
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
        let rects = spots(vec![
            Rect::new(0.0, 0.0, 1.0, 1.0),
            Rect::new(3.0, 0.0, 1.0, 1.0),
            Rect::new(0.0, 1.0, 6.0, 1.0),
            Rect::new(6.0, 1.0, 1.0, 1.0),
        ]);

        assert_eq!(next_part(&rects, Some(2), (1, 0)), Some(3));
        assert_eq!(next_part(&rects, Some(3), (-1, 0)), Some(2));
        assert_eq!(next_part(&rects, Some(3), (0, -1)), None);
    }

    /// A key, a wheel in its ring and another key.
    fn wheel_parts() -> Vec<MapPart> {
        vec![
            MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "Q"),
            MapPart::new(Rect::new(1.5, 0.5, 1.0, 1.0), "Wheel")
                .round()
                .icon(Some(Glyph::TURN)),
            MapPart::ring(Rect::new(1.2, 0.2, 1.6, 1.6), 0.2),
            MapPart::new(Rect::new(3.0, 0.0, 1.0, 1.0), "W"),
        ]
    }

    #[test]
    fn picked_by_click_tells_the_round_wheel_from_its_ring() {
        let spots: Vec<Spot> = wheel_parts().iter().map(MapPart::spot).collect();
        let click = |x, y| picked_by(area((x, y), (x, y)), SIZE, &spots);

        assert_eq!(click(2.0, 1.0), Some(MapPick::Part(1)));
        // In the corner beside the circle.
        assert_eq!(click(1.52, 0.52), Some(MapPick::Part(2)));
        assert_eq!(click(1.3, 1.0), Some(MapPick::Part(2)));
    }

    #[test]
    fn next_part_goes_through_the_ring_into_its_wheel_and_out() {
        let spots: Vec<Spot> = wheel_parts().iter().map(MapPart::spot).collect();
        let walk = |start, step| {
            std::iter::successors(Some(start), |&at| next_part(&spots, Some(at), step))
                .take(5)
                .collect::<Vec<_>>()
        };

        assert_eq!(walk(0, (1, 0)), [0, 2, 1, 3]);
        assert_eq!(walk(3, (-1, 0)), [3, 2, 1, 0]);
    }

    #[test]
    fn part_map_draws_the_ring_as_a_circle_and_an_icon_in_place_of_the_label() {
        let light = Color::rgba(1, 2, 3, 255);
        let mut parts = wheel_parts();
        parts[2] = parts[2].clone().light(Some(light));

        let (_, canvas) = render::<()>(PartMap::new(SIZE, parts), Size::new(400.0, 200.0), None);

        assert_eq!(canvas.texts(), ["Q", "W"]);
        let has =
            |wanted: &dyn Fn(&crate::canvas::DrawCall) -> bool| canvas.calls().iter().any(wanted);
        assert!(has(&|call| matches!(
            call,
            crate::canvas::DrawCall::Icon {
                glyph: Glyph::TURN,
                ..
            }
        )));
        assert!(has(&|call| matches!(
            call,
            crate::canvas::DrawCall::Arc { stroke, .. } if stroke.color == light
        )));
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
