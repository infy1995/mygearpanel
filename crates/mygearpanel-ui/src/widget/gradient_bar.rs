//! A bar with the colors of a gradient to choose and move.

use std::rc::Rc;

use crate::canvas::{Canvas, Fill, LinearGradient, TextMeasure};
use crate::element::{Area, Drag, Draw, Element, Length, Pick, State};
use crate::geometry::{Point, Rect, Size};
use crate::tell::{Kind, PartTelling, Telling};
use crate::theme::{Color, Theme};
use crate::widget::color_field::{Picking, STEP, dim, paint_mark};
use crate::widget::ring::{paint_gap, paint_outer_ring, ring_reach};

/// How far apart two colors stay, in percent of the bar.
const GAP: u8 = 2;

/// How far from a color a press still grabs it, in percent of the bar.
const REACH: f32 = 3.0;

/// How far a part of the bar reaches under the next one, in DIPs, so no seam shows
/// between them at any scale.
const OVERLAP: f32 = 1.0;

/// How far the mouse goes at least to move a color, in percent of the bar.
const STILL: f32 = 1.0;

/// How far a handle reaches over the bar at the top and at the bottom, in DIPs.
const HANDLE_REACH: f32 = 6.0;

/// How wide a handle is without its ring, in DIPs.
const HANDLE_WIDTH: f32 = 22.0;

/// A color of a gradient and its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GradientStop {
    /// Where it is, in percent of the way from the start to the end.
    pub at: u8,
    /// The color.
    pub color: Color,
}

/// What the user does with the colors of a [`GradientBar`]. They are counted from 0
/// at the start, and never pass each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarChange {
    /// Choose this color.
    Choose(usize),
    /// Move this color there, in percent.
    Move(usize, u8),
    /// Add a color there, in percent.
    Add(u8),
}

/// What makes the message for a change.
type OnChange<Msg> = Rc<dyn Fn(BarChange, Picking) -> Msg>;

/// A bar that shows a gradient, with a handle on each of its colors. The chosen one
/// has a ring around it.
///
/// It takes the full width of its place. A click on a color chooses it and dragging
/// moves it, up to two percent before its neighbors. A click on a free place adds a
/// color, if the bar can take one. While the button is down the bar sends
/// [`Picking::Preview`] and ends the drag with one [`Picking::Released`] or
/// [`Picking::Cancelled`]. The left and right arrow keys move the chosen color by two
/// percent, up and down choose the one before or after it, each as
/// [`Picking::Stepped`].
///
/// While the user drags, keep giving [`GradientBar::new`] the colors from before it and
/// show the moved ones with [`GradientBar::looks`]: a drag is told from its start.
pub struct GradientBar<Msg> {
    stops: Vec<GradientStop>,
    chosen: usize,
    looks: Option<(Vec<GradientStop>, usize)>,
    can_add: bool,
    enabled: bool,
    once_per_press: bool,
    on_change: Option<OnChange<Msg>>,
    names: Vec<String>,
}

impl<Msg> GradientBar<Msg> {
    /// Creates a bar with `stops` from the start to the end, of which the one with the
    /// number `chosen` is chosen.
    #[must_use]
    pub const fn new(stops: Vec<GradientStop>, chosen: usize) -> Self {
        Self {
            stops,
            chosen,
            looks: None,
            can_add: false,
            enabled: true,
            once_per_press: false,
            on_change: None,
            names: Vec::new(),
        }
    }

    /// Returns the bar telling its colors one by one, with these names from the start to the
    /// end, while it can be changed.
    #[must_use]
    pub fn told_colors(mut self, names: Vec<String>) -> Self {
        self.names = names;
        self
    }

    /// Returns the bar painted with these `stops` and the `chosen` one of them, while
    /// the user drags.
    #[must_use]
    pub fn looks(mut self, stops: Vec<GradientStop>, chosen: usize) -> Self {
        self.looks = Some((stops, chosen));
        self
    }

    /// Returns the bar taking one more color or not (the default).
    #[must_use]
    pub const fn can_add(mut self, can_add: bool) -> Self {
        self.can_add = can_add;
        self
    }

    /// Returns the bar enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Returns the bar moving once per press of an arrow key, however long it is held,
    /// for colors whose every change costs the device something.
    #[must_use]
    pub const fn once_per_press(mut self) -> Self {
        self.once_per_press = true;
        self
    }

    /// Returns the bar making its messages with `on_change`.
    #[must_use]
    pub fn on_change(mut self, on_change: impl Fn(BarChange, Picking) -> Msg + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

impl<Msg: Clone + 'static> From<GradientBar<Msg>> for Element<Msg> {
    fn from(bar: GradientBar<Msg>) -> Self {
        let (shown, chosen) = (bar.looks).unwrap_or_else(|| (bar.stops.clone(), bar.chosen));
        let face = Face {
            stops: shown,
            chosen,
            enabled: bar.enabled,
            names: if bar.on_change.is_some() && bar.enabled {
                bar.names
            } else {
                Vec::new()
            },
        };
        let element = Self::leaf(face).key("gradient bar").width(Length::Fill);
        let Some(on_change) = bar.on_change.filter(|_| bar.enabled) else {
            return element;
        };
        let places: Places = bar.stops.iter().map(|stop| stop.at).collect();
        let (chosen, can_add) = (bar.chosen, bar.can_add);
        let cancelled = on_change(BarChange::Choose(chosen), Picking::Cancelled);
        let (preview, before) = (Rc::clone(&on_change), Rc::clone(&places));
        let element = element
            .follow_pointer()
            .on_pick(move |pick| match pick {
                Pick::Area(area) => dragged(&places, chosen, can_add, area)
                    .map(|change| on_change(change, Picking::Released)),
                Pick::Move(right, down) => stepped(&places, chosen, right, down)
                    .map(|change| on_change(change, Picking::Stepped)),
                Pick::Part(index) | Pick::Cursor(index) => {
                    Some(on_change(BarChange::Choose(index), Picking::Stepped))
                }
                Pick::Toggle | Pick::Clear => None,
            })
            .on_drag(
                move |drag| match drag {
                    // Also back at the start: the bar still looks as it was dragged.
                    Drag::At(area) => dragged(&before, chosen, can_add, area)
                        .map(|change| preview(change, Picking::Preview)),
                    Drag::Along(_) => None,
                },
                cancelled,
            );
        if bar.once_per_press {
            element.once_per_press()
        } else {
            element
        }
    }
}

/// The places of the colors of a bar, in percent.
type Places = Rc<[u8]>;

/// Returns where the color `index` can go: not past its neighbors.
fn room_of(places: &[u8], index: usize) -> (u8, u8) {
    let before = index.checked_sub(1).and_then(|index| places.get(index));
    let after = places.get(index + 1);
    (
        before.map_or(0, |at| at.saturating_add(GAP)),
        after.map_or(100, |at| at.saturating_sub(GAP)),
    )
}

/// Returns `at` moved by `percent`, but not out of `room`.
fn moved_in((first, last): (u8, u8), at: u8, percent: i32) -> u8 {
    let moved = i32::from(at).saturating_add(percent);
    let moved = moved.min(i32::from(last)).max(i32::from(first));
    u8::try_from(moved).unwrap_or(at)
}

/// Returns what a drag over `area` makes of the colors at `places`.
fn dragged(places: &[u8], chosen: usize, can_add: bool, area: Area) -> Option<BarChange> {
    let from = area.from.x * 100.0;
    let away = |index: usize| (f32::from(places[index]) - from).abs();
    let near = (0..places.len()).filter(|&index| away(index) <= REACH);
    // Of two that are equally near, the chosen one.
    let nearest = near.min_by(|&one, &other| {
        let order = away(one).total_cmp(&away(other));
        order.then_with(|| (one != chosen).cmp(&(other != chosen)))
    });
    if let Some(index) = nearest {
        // By how far the mouse went, so a color grabbed beside its middle does not jump.
        let by = (area.to.x - area.from.x) * 100.0;
        // A click with a hand that is not quite still.
        let by = if by.abs() < STILL { 0 } else { rounded(by) };
        let at = moved_in(room_of(places, index), places[index], by);
        return Some(if at == places[index] {
            BarChange::Choose(index)
        } else {
            BarChange::Move(index, at)
        });
    }
    if !can_add {
        return None;
    }
    let after = places.iter().filter(|&&at| f32::from(at) < from).count();
    let before = after.checked_sub(1).map(|index| places[index]);
    let first = before.map_or(0, |at| at.saturating_add(GAP));
    let last = (places.get(after)).map_or(100, |at| at.saturating_sub(GAP));
    let at = moved_in((first, last), 0, rounded(area.to.x * 100.0));
    Some(BarChange::Add(at))
}

/// Returns what the arrow keys make of the colors at `places`.
fn stepped(places: &[u8], chosen: usize, right: i8, down: i8) -> Option<BarChange> {
    let at = *places.get(chosen)?;
    if right != 0 {
        let to = moved_in(room_of(places, chosen), at, STEP * i32::from(right));
        return (to != at).then_some(BarChange::Move(chosen, to));
    }
    let next = chosen.checked_add_signed(isize::from(down))?;
    (next != chosen && next < places.len()).then_some(BarChange::Choose(next))
}

/// Returns `percent` as a whole number.
#[expect(
    clippy::cast_possible_truncation,
    reason = "it is a part of the bar, so between -100 and 100"
)]
fn rounded(percent: f32) -> i32 {
    percent.round() as i32
}

/// What a [`GradientBar`] looks like.
struct Face {
    stops: Vec<GradientStop>,
    chosen: usize,
    enabled: bool,
    /// See [`GradientBar::told_colors`].
    names: Vec<String>,
}

impl Face {
    /// Returns where the handle of the color at `at` percent stands on a bar in `rect`.
    fn handle(&self, at: u8, rect: Rect, theme: &Theme) -> Rect {
        let track = self.track(rect, theme);
        let middle = track.x + track.width * f32::from(at) / 100.0;
        let reach = ring_reach(theme);
        let height = rect.height - 2.0 * reach;
        Rect::new(
            middle - HANDLE_WIDTH / 2.0,
            rect.y + reach,
            HANDLE_WIDTH,
            height,
        )
    }
}

impl Draw for Face {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let height = theme.metrics.control_height;
        Size::new(height, height + 8.0)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let (Some(first), Some(last)) = (self.stops.first(), self.stops.last()) else {
            return;
        };
        let radius = theme.radii.medium;
        let track = self.track(rect, theme);
        let whole = rect;
        // The handles are taller than the bar.
        let rect = rect.inset(0.0, HANDLE_REACH);
        let place = |at: u8| track.x + track.width * f32::from(at) / 100.0;
        // The ends have round corners. They meet in the middle, and the straight parts
        // cover the inner corners.
        let middle = rect.center().x;
        let upright = |from: f32, to: f32| Rect::new(from, rect.y, to - from, rect.height);
        for (part, color) in [
            (upright(rect.x, middle + radius), first.color),
            (upright(middle - radius, rect.right()), last.color),
        ] {
            canvas.fill_rect(part, radius, Fill::Solid(color));
        }
        for (index, pair) in self.stops.windows(2).enumerate() {
            let (from, to) = (pair[0], pair[1]);
            let start = Point::new(place(from.at), rect.y);
            let end = Point::new(place(to.at), rect.y);
            let is_last = index + 2 == self.stops.len();
            let part = upright(
                if index == 0 { track.x } else { start.x },
                if is_last {
                    track.right()
                } else {
                    end.x + OVERLAP
                },
            );
            let gradient = LinearGradient {
                start,
                end,
                from: from.color,
                to: to.color,
            };
            canvas.fill_rect(part, 0.0, Fill::Gradient(gradient));
        }
        if !self.enabled {
            dim(rect, radius, canvas, theme);
        }
        let corner = theme.radii.small;
        let handle = |stop: &GradientStop| self.handle(stop.at, whole, theme);
        let handles = self.stops.iter().enumerate();
        let paint_handle = |stop: &GradientStop, ring: Option<Color>, canvas: &mut dyn Canvas| {
            let place = handle(stop);
            if let Some(ring) = ring {
                paint_gap(place, corner, theme.colors.background, canvas, theme);
                paint_outer_ring(place, corner, ring, canvas, theme);
            }
            paint_mark(place, corner, stop.color, self.enabled, canvas, theme);
        };
        // The chosen one last, so its neighbors do not cover it.
        for (_, stop) in handles.filter(|&(index, _)| index != self.chosen) {
            let is_hovered = state.pointer.is_some_and(|at| handle(stop).contains(at));
            let ring = is_hovered.then_some(theme.colors.text_muted);
            paint_handle(stop, ring, canvas);
        }
        if let Some(stop) = self.stops.get(self.chosen) {
            let ring = if self.enabled {
                theme.colors.focus
            } else {
                theme.colors.text_muted
            };
            paint_handle(stop, Some(ring), canvas);
        }
    }

    fn tell(&self, rect: Rect, theme: &Theme) -> Telling {
        let parts = self.stops.iter().zip(&self.names).enumerate();
        let parts = parts.map(|(index, (stop, name))| PartTelling {
            kind: Kind::Part,
            name: name.clone(),
            rect: self.handle(stop.at, rect, theme),
            is_on: Some(index == self.chosen),
            has_cursor: index == self.chosen,
        });
        let parts: Vec<_> = parts.collect();
        let kind = if parts.is_empty() {
            Kind::Picture
        } else {
            Kind::List
        };
        Telling {
            enabled: self.enabled,
            parts,
            ..Telling::new(kind)
        }
    }

    fn track(&self, rect: Rect, theme: &Theme) -> Rect {
        // The handle of a color at an end stays inside.
        rect.inset(handle_width(theme) / 2.0, 0.0)
    }
}

/// Returns how wide a color is with the ring that marks it as chosen.
fn handle_width(theme: &Theme) -> f32 {
    HANDLE_WIDTH + 2.0 * ring_reach(theme)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::program::{InputEvent, Key, Program};

    const RED: Color = Color::from_hex(0xff_00_00);
    const GREEN: Color = Color::from_hex(0x00_ff_00);
    const BLUE: Color = Color::from_hex(0x00_00_ff);

    /// The width at which a percent of the bar is five DIPs.
    const WIDTH: f32 = 530.0;

    struct Model {
        stops: Vec<GradientStop>,
        chosen: usize,
        dragged: Option<BarChange>,
        can_add: bool,
        enabled: bool,
        sent: Vec<(BarChange, Picking)>,
    }

    type Sample = (Program<Model, (BarChange, Picking)>, RecordingCanvas);

    fn stop(at: u8, color: Color) -> GradientStop {
        GradientStop { at, color }
    }

    fn view(model: &Model) -> Element<(BarChange, Picking)> {
        let bar = GradientBar::new(model.stops.clone(), model.chosen)
            .can_add(model.can_add)
            .enabled(model.enabled)
            .on_change(|change, picking| (change, picking));
        let bar = match model.dragged {
            Some(BarChange::Move(index, at)) => {
                let mut stops = model.stops.clone();
                stops[index].at = at;
                bar.looks(stops, index)
            }
            _ => bar,
        };
        Element::column(vec![bar.into()])
    }

    fn sample(places: &[u8], change: impl FnOnce(&mut Model)) -> Sample {
        let colors = [RED, GREEN, BLUE, RED, GREEN];
        let stops = places.iter().zip(colors);
        let mut model = Model {
            stops: stops.map(|(&at, color)| stop(at, color)).collect(),
            chosen: 0,
            dragged: None,
            can_add: true,
            enabled: true,
            sent: Vec::new(),
        };
        change(&mut model);
        let mut text = RecordingCanvas::new();
        let update = |model: &mut Model, (change, picking): (BarChange, Picking)| {
            model.dragged = (picking == Picking::Preview).then_some(change);
            model.sent.push((change, picking));
        };
        let mut program = Program::new(model, update, view, Theme::dark());
        program.resize(Size::new(WIDTH, 100.0), &mut text);
        (program, text)
    }

    fn send(sample: &mut Sample, events: &[InputEvent]) {
        for &event in events {
            sample.0.handle(event, &mut sample.1);
        }
    }

    fn sent(sample: &Sample) -> &[(BarChange, Picking)] {
        &sample.0.model().sent
    }

    /// The point of the bar at `percent`.
    fn point(percent: f32) -> Point {
        Point::new(14.0 + 5.0 * percent, 16.0)
    }

    fn press(percent: f32) -> InputEvent {
        InputEvent::PointerPressed(point(percent))
    }

    fn moved(percent: f32) -> InputEvent {
        InputEvent::PointerMoved(point(percent))
    }

    fn release(percent: f32) -> InputEvent {
        InputEvent::PointerReleased(point(percent))
    }

    /// Drags on a bar with the colors at `places` and returns the change at the end.
    fn drag(places: &[u8], from: f32, to: f32) -> BarChange {
        let mut sample = sample(places, |_| ());
        send(&mut sample, &[press(from), moved(to), release(to)]);
        let (change, picking) = *sent(&sample).last().expect("a release");
        assert_eq!(picking, Picking::Released);
        change
    }

    #[test]
    fn gradient_bar_drag_previews_the_grabbed_color_and_moves_it_once() {
        // On its way it passes the place where another color would be nearer.
        let mut sample = sample(&[0, 50, 100], |_| ());
        let events = [press(50.0), moved(70.0), moved(96.0), moved(60.0)];
        send(&mut sample, &events);
        send(&mut sample, &[release(60.0)]);

        assert_eq!(
            sent(&sample),
            [
                (BarChange::Choose(1), Picking::Preview),
                (BarChange::Move(1, 70), Picking::Preview),
                (BarChange::Move(1, 96), Picking::Preview),
                (BarChange::Move(1, 60), Picking::Preview),
                (BarChange::Move(1, 60), Picking::Released),
            ]
        );
    }

    #[test]
    fn gradient_bar_drag_there_and_back_shows_the_start_again() {
        let mut sample = sample(&[0, 50, 100], |_| ());
        let events = [press(50.0), moved(70.0), moved(50.0), release(50.0)];
        send(&mut sample, &events);

        assert_eq!(
            sent(&sample)[2..],
            [
                (BarChange::Choose(1), Picking::Preview),
                (BarChange::Choose(1), Picking::Released),
            ]
        );
    }

    #[test]
    fn gradient_bar_color_grabbed_beside_its_middle_does_not_jump() {
        assert_eq!(drag(&[0, 50, 100], 52.0, 52.0), BarChange::Choose(1));
        assert_eq!(drag(&[0, 50, 100], 52.0, 62.0), BarChange::Move(1, 60));
    }

    #[test]
    fn gradient_bar_click_with_a_shaking_hand_only_chooses() {
        for to in [49.2, 50.8] {
            assert_eq!(drag(&[0, 50, 100], 50.0, to), BarChange::Choose(1), "{to}");
        }
        assert_eq!(drag(&[0, 50, 100], 50.0, 51.1), BarChange::Move(1, 51));
    }

    #[test]
    fn gradient_bar_colors_do_not_pass_each_other() {
        assert_eq!(drag(&[0, 50, 100], 50.0, 200.0), BarChange::Move(1, 98));
        assert_eq!(drag(&[0, 50, 100], 50.0, -50.0), BarChange::Move(1, 2));
        assert_eq!(drag(&[0, 50, 100], 0.0, 90.0), BarChange::Move(0, 48));
        assert_eq!(drag(&[10, 50, 90], 90.0, 200.0), BarChange::Move(2, 100));
    }

    #[test]
    fn gradient_bar_free_place_adds_a_color_between_its_neighbors() {
        assert_eq!(drag(&[0, 50, 100], 25.0, 25.0), BarChange::Add(25));
        assert_eq!(drag(&[0, 50, 100], 25.0, 80.0), BarChange::Add(48));
        assert_eq!(drag(&[20, 50, 100], 5.0, -9.0), BarChange::Add(0));
        assert_eq!(drag(&[0, 50, 80], 95.0, 100.0), BarChange::Add(100));
    }

    #[test]
    fn gradient_bar_that_is_full_adds_nothing() {
        let mut sample = sample(&[0, 20, 50, 70, 100], |model| model.can_add = false);
        send(&mut sample, &[press(35.0), moved(37.0), release(37.0)]);

        // The end of a drag is always told.
        assert_eq!(sent(&sample), [(BarChange::Choose(0), Picking::Cancelled)]);
    }

    #[test]
    fn gradient_bar_escape_and_a_resize_end_the_drag_without_a_change() {
        for end in [None, Some(InputEvent::Key(Key::Escape))] {
            let mut sample = sample(&[0, 50, 100], |_| ());
            send(&mut sample, &[press(50.0), moved(70.0)]);
            match end {
                Some(event) => send(&mut sample, &[event]),
                None => {
                    sample.0.resize(Size::new(300.0, 100.0), &mut sample.1);
                }
            }
            send(&mut sample, &[release(80.0)]);

            let last = (BarChange::Choose(0), Picking::Cancelled);
            assert_eq!(sent(&sample).last(), Some(&last));
            assert_eq!(sent(&sample).len(), 3);
        }
    }

    #[test]
    fn gradient_bar_keys_move_the_chosen_color_and_choose_another() {
        let step = |chosen: usize, key: Key| {
            let mut sample = sample(&[0, 50, 100], |model| model.chosen = chosen);
            send(
                &mut sample,
                &[InputEvent::Key(Key::Tab), InputEvent::Key(key)],
            );
            sent(&sample).to_vec()
        };
        let stepped = |change| vec![(change, Picking::Stepped)];

        assert_eq!(step(1, Key::Right), stepped(BarChange::Move(1, 52)));
        assert_eq!(step(1, Key::Left), stepped(BarChange::Move(1, 48)));
        assert_eq!(step(1, Key::Up), stepped(BarChange::Choose(0)));
        assert_eq!(step(1, Key::Down), stepped(BarChange::Choose(2)));
        assert_eq!(step(0, Key::Left), []);
        assert_eq!(step(0, Key::Up), []);
        assert_eq!(step(2, Key::Down), []);
    }

    #[test]
    fn gradient_bar_disabled_sends_nothing() {
        let mut sample = sample(&[0, 100], |model| model.enabled = false);
        let tab = InputEvent::Key(Key::Tab);
        let right = InputEvent::Key(Key::Right);
        send(
            &mut sample,
            &[press(0.0), moved(9.0), release(9.0), tab, right],
        );

        assert_eq!(sent(&sample), []);
    }

    #[test]
    fn gradient_bar_handles_are_taller_than_the_bar_and_stay_inside() {
        let bar: Element<()> = GradientBar::new(vec![stop(0, RED), stop(100, BLUE)], 0).into();
        let size = Size::new(WIDTH, 40.0);
        let canvas = crate::widget::test_support::render(bar, size, None).1;
        let (mut bars, mut outlines) = (Vec::new(), Vec::new());
        for call in canvas.calls() {
            match call {
                DrawCall::FillRect {
                    rect,
                    fill: Fill::Gradient(_),
                    ..
                } => bars.push(*rect),
                DrawCall::StrokeRect { rect, stroke, .. } => {
                    let reach = -stroke.width / 2.0;
                    outlines.push(rect.inset(reach, reach));
                }
                _ => {}
            }
        }

        assert_eq!(bars.len(), 1);
        for outline in outlines {
            assert!(outline.height > outline.width, "{outline:?}");
            assert!(outline.y < bars[0].y && outline.bottom() > bars[0].bottom());
            assert!(outline.x >= 0.0 && outline.right() <= WIDTH, "{outline:?}");
            assert!(outline.y >= 0.0 && outline.bottom() <= 40.0, "{outline:?}");
        }
    }

    /// Returns the middles and the colors of what lies around the handles.
    fn rings(canvas: &RecordingCanvas) -> Vec<(f32, Color)> {
        let calls = canvas.calls().iter();
        let rings = calls.filter_map(|call| match call {
            DrawCall::StrokeRect { rect, stroke, .. } if rect.width > HANDLE_WIDTH => {
                Some((rect.center().x, stroke.color))
            }
            _ => None,
        });
        rings.collect()
    }

    #[test]
    fn gradient_bar_puts_a_ring_with_a_dark_gap_round_the_chosen_handle() {
        let white = Color::from_hex(0xff_ff_ff);
        let colors = Theme::dark().colors;
        let painted = |enabled| {
            let stops = vec![stop(0, RED), stop(100, white)];
            let bar = GradientBar::<()>::new(stops, 1).enabled(enabled);
            crate::widget::test_support::render(bar, Size::new(WIDTH, 40.0), None).1
        };

        let (gap, ring) = (colors.background, colors.focus);
        assert_eq!(rings(&painted(true)), [(515.0, gap), (515.0, ring)]);
        assert_eq!(
            rings(&painted(false)),
            [(515.0, gap), (515.0, colors.text_muted)]
        );
    }

    #[test]
    fn gradient_bar_shows_which_handle_is_under_the_mouse() {
        let colors = Theme::dark().colors;
        let shown = |x: f32| {
            let stops = vec![stop(0, RED), stop(50, GREEN), stop(100, BLUE)];
            let bar = GradientBar::new(stops, 0).on_change(|change, picking| (change, picking));
            let size = Size::new(WIDTH, 40.0);
            let point = Point::new(x, 20.0);
            let (_, canvas) = crate::widget::test_support::render_pointed(bar, size, point);
            // The chosen one comes last.
            let mut rings = rings(&canvas);
            rings.truncate(rings.len() - 2);
            rings
        };
        let (middle, gap) = (WIDTH / 2.0, colors.background);

        assert_eq!(
            shown(middle + 5.0),
            [(middle, gap), (middle, colors.text_muted)]
        );
        assert_eq!(shown(middle + 40.0), [], "beside it");
        assert_eq!(shown(15.0), [], "the chosen one has its ring");
    }

    #[test]
    fn gradient_bar_paints_a_part_between_each_two_colors() {
        let stops = vec![stop(0, RED), stop(50, GREEN), stop(100, BLUE)];
        let bar: Element<()> = GradientBar::new(stops, 1).into();
        let size = Size::new(WIDTH, 32.0);
        let canvas = crate::widget::test_support::render(bar, size, None).1;
        let parts: Vec<_> = (canvas.calls().iter())
            .filter_map(|call| match call {
                DrawCall::FillRect {
                    fill: Fill::Gradient(part),
                    ..
                } => Some((part.from, part.start.x, part.to, part.end.x)),
                _ => None,
            })
            .collect();

        let middle = WIDTH / 2.0;
        assert_eq!(
            parts,
            [(RED, 15.0, GREEN, middle), (GREEN, middle, BLUE, 515.0)]
        );
    }
}
