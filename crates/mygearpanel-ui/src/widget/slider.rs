//! A track with a thumb for picking one of a list of values.

use std::rc::Rc;

use crate::canvas::{Canvas, Fill, Stroke, TextMeasure};
use crate::element::{Adjust, Drag, Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Range, Telling, with_unit};
use crate::theme::{Color, Colors, Space, Theme};
use crate::widget::NumberField;

/// How many positions Page Up and Page Down move unless [`Slider::page`]
/// says.
const PAGE_POSITIONS: usize = 10;

/// A horizontal slider over the positions `0..count` of a list of values.
///
/// Every position gets the same room on the track, so a list with fine
/// steps at its low end (DPI: 1 apart below 200, 200 apart near 44 000)
/// gives the low values room. The app maps positions to its values.
///
/// It takes the full width of its parent. Clicking or dragging picks the
/// position under the mouse; the arrow keys move by one position, Page Up
/// and Page Down by ten or by [`Slider::page`], Home and End jump to the
/// ends. The thumb follows the mouse while dragging, but the message is
/// sent once, when the button is released, so a drag over a long list (DPI)
/// does not send a request to the device for every pixel. Nothing is sent
/// when the position would not change. A [`NumberField`] beside the slider
/// ([`Slider::with_field`]) shows the value under the thumb while
/// dragging. A held key goes on moving it, unless [`Slider::once_per_press`]
/// says otherwise. A disabled slider ([`Slider::enabled`]) is muted and sends
/// nothing.
pub struct Slider<Msg> {
    position: usize,
    count: usize,
    page: usize,
    enabled: bool,
    once_per_press: bool,
    /// See [`Slider::at_most`].
    longest: Option<fn(&Theme) -> f32>,
    on_change: Rc<dyn Fn(usize) -> Msg>,
    on_drag: Option<Preview<Msg>>,
    /// What its field shows; without one the position is the value.
    shown: Option<Shown>,
    /// See [`Slider::named`].
    name: Option<String>,
}

/// What the field beside a slider shows.
struct Shown {
    /// The number in the field, which may lie between two positions.
    number: u32,
    unit: Option<String>,
    /// Returns the number at a position.
    at: Rc<dyn Fn(usize) -> u32>,
}

/// What a [`Slider`] tells while it is dragged, and when the drag changes nothing.
type Preview<Msg> = (Rc<dyn Fn(usize) -> Msg>, Msg);

impl<Msg> Slider<Msg> {
    /// Creates a slider at `position` of `count` positions (an empty list
    /// counts as one position). `on_change` makes the message for a new
    /// position. A `position` past the end is shown at the end.
    pub fn new(position: usize, count: usize, on_change: impl Fn(usize) -> Msg + 'static) -> Self {
        Self {
            position,
            count,
            page: PAGE_POSITIONS,
            enabled: true,
            once_per_press: false,
            longest: None,
            on_change: Rc::new(on_change),
            on_drag: None,
            shown: None,
            name: None,
        }
    }

    /// Returns the slider moving by `positions` (at least one) for Page Up
    /// and Page Down.
    #[must_use]
    pub const fn page(mut self, positions: usize) -> Self {
        self.page = positions;
        self
    }

    /// Returns the slider moving once per press of a key, however long it is
    /// held, for a value whose every change costs the device something.
    #[must_use]
    pub const fn once_per_press(mut self) -> Self {
        self.once_per_press = true;
        self
    }

    /// Returns the slider telling the position under the mouse while it is dragged, for a
    /// value that is also shown elsewhere. `cancelled` ends a drag that changed nothing, see
    /// [`Element::on_drag`].
    #[must_use]
    pub fn on_drag(mut self, preview: impl Fn(usize) -> Msg + 'static, cancelled: Msg) -> Self {
        self.on_drag = Some((Rc::new(preview), cancelled));
        self
    }

    /// Returns the slider never wider than a width taken from the theme. Its
    /// [field](Self::with_field) then follows right after it, also where there is more room.
    #[must_use]
    pub const fn at_most(mut self, width: fn(&Theme) -> f32) -> Self {
        self.longest = Some(width);
        self
    }

    /// Returns the slider and the field after it told to a screen reader as `name`, for a
    /// page that only has a sign for it.
    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Returns the slider enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl<Msg: 'static> Slider<Msg> {
    /// Returns the slider with `field` after it, the field showing the
    /// value under the thumb while dragging; `value_at` gives the value of
    /// a position.
    pub fn with_field(
        mut self,
        field: NumberField<Msg>,
        value_at: impl Fn(usize) -> u32 + 'static,
    ) -> Element<Msg> {
        let scale = Scale::new(self.count, self.page);
        let value_at = Rc::new(value_at);
        let (number, unit) = field.shown();
        self.shown = Some(Shown {
            number,
            unit,
            at: value_at.clone(),
        });
        let field = field.live(move |fraction| value_at(scale.at_fraction(fraction)));
        // Only a row that wraps lets the field follow a slider that does not take all the room.
        let row = if self.longest.is_some() {
            Element::wrapping_row
        } else {
            Element::row
        };
        let mut field = Element::from(field);
        if let Some(name) = &self.name {
            field = field.told(name.clone());
        }
        row(vec![self.into(), field])
            .spacing(Space::M)
            .share_drag()
            .width(Length::Fill)
    }
}

/// The positions a slider can take, and how to move between them.
#[derive(Debug, Clone, Copy)]
struct Scale {
    /// The last position.
    last: usize,
    /// How many positions Page Up and Page Down move.
    page: usize,
}

impl Scale {
    const fn new(count: usize, page: usize) -> Self {
        Self {
            last: count.saturating_sub(1),
            page: if page == 0 { 1 } else { page },
        }
    }

    /// Returns the position for `fraction` of the way along the track.
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "positions are far below 2^52, and the fraction is clamped to 0..=1"
    )]
    fn at_fraction(self, fraction: f32) -> usize {
        let fraction = if fraction.is_nan() {
            0.0
        } else {
            f64::from(fraction).clamp(0.0, 1.0)
        };
        (fraction * self.last as f64).round() as usize
    }

    /// Returns how far along the track `position` is, from 0.0 to 1.0.
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "a fraction of a pixel is enough"
    )]
    fn fraction_of(self, position: usize) -> f32 {
        if self.last == 0 {
            return 0.0;
        }
        (position.min(self.last) as f64 / self.last as f64) as f32
    }

    /// Returns the position after `adjust`, starting from `position`.
    fn adjust(self, position: usize, adjust: Adjust) -> usize {
        let current = position.min(self.last);
        let moved = |steps: i32, size: usize| {
            let distance = size.saturating_mul(steps.unsigned_abs() as usize);
            if steps < 0 {
                current.saturating_sub(distance)
            } else {
                current.saturating_add(distance).min(self.last)
            }
        };
        match adjust {
            Adjust::To(fraction) => self.at_fraction(fraction),
            Adjust::Step(steps) => moved(steps, 1),
            Adjust::Page(pages) => moved(pages, self.page),
            Adjust::First => 0,
            Adjust::Last => self.last,
        }
    }
}

impl<Msg: 'static> From<Slider<Msg>> for Element<Msg> {
    fn from(slider: Slider<Msg>) -> Self {
        let scale = Scale::new(slider.count, slider.page);
        let position = slider.position;
        let enabled = slider.enabled;
        let on_change = slider.on_change;
        let face = Face {
            position,
            scale,
            enabled,
            shown: slider.shown.map(Rc::new),
        };
        let values = face.clone();
        let element = Self::leaf(face).key("slider").width(Length::Fill);
        let element = match slider.name {
            Some(name) => element.told(name),
            None => element,
        };
        let element = match slider.longest {
            Some(width) => element.max_width_from_theme(width),
            None => element,
        };
        if !enabled {
            return element;
        }
        let set = Rc::clone(&on_change);
        let element = element.on_adjust(move |adjust| {
            let new = scale.adjust(position, adjust);
            (new != position.min(scale.last)).then(|| on_change(new))
        });
        let element = element.on_number(move |number| values.nearest(number).map(|new| set(new)));
        let element = match slider.on_drag {
            Some((preview, cancelled)) => {
                let preview = move |drag| match drag {
                    Drag::Along(fraction) => Some(preview(scale.at_fraction(fraction))),
                    Drag::At(_) => None,
                };
                element.on_drag(preview, cancelled)
            }
            None => element,
        };
        if slider.once_per_press {
            element.once_per_press()
        } else {
            element
        }
    }
}

/// Returns the color of the thumb of a slider.
pub(super) const fn thumb_color(enabled: bool, colors: &Colors, state: State) -> Color {
    if !enabled {
        colors.mark_quiet
    } else if state.pressed || state.drag.is_some() {
        colors.accent_pressed
    } else if state.hovered {
        colors.accent_hover
    } else {
        colors.accent
    }
}

/// What a [`Slider`] looks like.
#[derive(Clone)]
struct Face {
    position: usize,
    scale: Scale,
    enabled: bool,
    /// See [`Slider::shown`].
    shown: Option<Rc<Shown>>,
}

impl Face {
    /// Returns the value at `position`.
    fn value_at(&self, position: usize) -> f64 {
        let value = self.shown.as_ref().map(|shown| (shown.at)(position));
        f64::from(value.unwrap_or_else(|| u32::try_from(position).unwrap_or(u32::MAX)))
    }

    /// Returns the position whose value is nearest to `number`; `None` if that is the value now.
    fn nearest(&self, number: f64) -> Option<usize> {
        let Range {
            value: now,
            min,
            max,
            ..
        } = self.range();
        // Far away from all of them every distance would be the same.
        let number = number.max(min).min(max);
        let distance = |position: &usize| (self.value_at(*position) - number).abs();
        let positions = 0..=self.scale.last;
        let nearest = positions.min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        let is_now = is_same(number, now) || is_same(self.value_at(nearest), now);
        (!is_now).then_some(nearest)
    }

    /// Returns the values of the slider as its field shows them.
    fn range(&self) -> Range {
        let last = self.scale.last;
        let position = self.position.min(last);
        // The steps of a list can differ: the one from here counts.
        let from = position.min(last.saturating_sub(1));
        let number = self.shown.as_ref().map(|shown| f64::from(shown.number));
        Range {
            value: number.unwrap_or_else(|| self.value_at(position)),
            min: self.value_at(0),
            max: self.value_at(last),
            step: self.value_at((from + 1).min(last)) - self.value_at(from),
        }
    }
}

/// Returns whether two values of a slider, which are whole numbers, are the same.
fn is_same(one: f64, other: f64) -> bool {
    (one - other).abs() < 0.5
}

impl Draw for Face {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        Size::new(0.0, theme.metrics.control_height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let metrics = &theme.metrics;
        let track = self.track(rect, theme);
        let position = state
            .drag
            .map_or(self.position, |fraction| self.scale.at_fraction(fraction));
        let fraction = self.scale.fraction_of(position);
        let center_y = rect.y + rect.height / 2.0;
        let bar = Rect::new(
            rect.x,
            center_y - metrics.slider_track / 2.0,
            rect.width,
            metrics.slider_track,
        );
        let radius = theme.radii.full.min(bar.height / 2.0);
        let thumb_x = track.x + track.width * fraction;
        let fill = if self.enabled {
            colors.accent
        } else {
            colors.mark_quiet
        };
        // The track goes only up to the ring, so between it and the dot is whatever the
        // slider lies on.
        let inside = metrics.slider_dot / 2.0 + metrics.slider_gap;
        let (before, after) = (thumb_x - inside, thumb_x + inside);
        for (start, end, color) in [(bar.x, before, fill), (after, bar.right(), colors.track)] {
            // At an end of the slider the ring covers what is left of it.
            if end - start > metrics.slider_ring {
                let part = Rect::new(start, bar.y, end - start, bar.height);
                canvas.fill_rect(part, radius, Fill::Solid(color));
            }
        }
        let color = thumb_color(self.enabled, colors, state);
        let circle = |radius: f32| {
            let place = Rect::new(
                thumb_x - radius,
                center_y - radius,
                2.0 * radius,
                2.0 * radius,
            );
            (place, radius)
        };
        let (path, radius) = circle(inside + metrics.slider_ring / 2.0);
        canvas.stroke_rect(path, radius, Stroke::solid(color, metrics.slider_ring));
        let (dot, radius) = circle(metrics.slider_dot / 2.0);
        canvas.fill_rect(dot, radius, Fill::Solid(color));
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        let range = self.range();
        let unit = self.shown.as_ref().and_then(|shown| shown.unit.as_ref());
        let number = range.value.to_string();
        Telling {
            value: match unit {
                Some(unit) => with_unit(&number, unit),
                None => number,
            },
            range: Some(range),
            enabled: self.enabled,
            ..Telling::new(Kind::Slider)
        }
    }

    fn track(&self, rect: Rect, theme: &Theme) -> Rect {
        // The thumb's center never goes closer to the ends than its radius,
        // so the thumb stays inside the rectangle.
        let metrics = &theme.metrics;
        let inset = metrics.slider_dot / 2.0 + metrics.slider_gap + metrics.slider_ring;
        Rect::new(
            rect.x + inset,
            rect.y,
            (rect.width - 2.0 * inset).max(0.0),
            rect.height,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::element::Adjust;
    use crate::geometry::Point;
    use crate::program::{InputEvent, Key, Program};
    use crate::widget::test_support::{
        Look, Touch, adjust_at, adjust_by, assert_looks, look, render,
    };

    /// 21 positions: 0 to 20.
    const COUNT: usize = 21;

    fn slider(position: usize) -> Slider<usize> {
        Slider::new(position, COUNT, |position| position)
    }

    #[test]
    fn slider_click_at_middle_picks_middle_position() {
        let (element, _) = render(slider(0), Size::new(220.0, 32.0), None);

        let position = adjust_at(&element, element.rect().center());

        assert_eq!(position, Some(10));
    }

    #[test]
    fn slider_click_between_positions_picks_nearest() {
        let (element, _) = render(slider(0), Size::new(220.0, 32.0), None);
        // The track is 199 DIPs for 20 gaps: 1 DIP past the middle is
        // still position 10.
        let near_middle = Point::new(element.rect().center().x + 1.0, 16.0);

        assert_eq!(adjust_at(&element, near_middle), Some(10));
    }

    #[test]
    fn slider_gives_every_position_the_same_room() {
        // A list like DPI: 957 values, whatever their numbers are.
        let (element, _) = render(
            Slider::new(0, 957, |position| position),
            Size::new(220.0, 32.0),
            None,
        );
        let quarter = Point::new(10.5 + 199.0 / 4.0, 16.0);

        assert_eq!(adjust_at(&element, quarter), Some(239));
    }

    #[test]
    fn slider_arrows_move_one_position() {
        let (element, _) = render(slider(10), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_by(&element, Adjust::Step(1)), Some(11));
        assert_eq!(adjust_by(&element, Adjust::Step(-1)), Some(9));
    }

    #[test]
    fn slider_page_keys_move_ten_positions_and_home_end_jump() {
        let (element, _) = render(slider(10), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_by(&element, Adjust::Page(1)), Some(20));
        assert_eq!(adjust_by(&element, Adjust::Page(-1)), Some(0));
        assert_eq!(adjust_by(&element, Adjust::First), Some(0));
        assert_eq!(adjust_by(&element, Adjust::Last), Some(20));
    }

    #[test]
    fn slider_page_moves_by_page() {
        let (element, _) = render(slider(10).page(3), Size::new(220.0, 32.0), None);
        let (zero, _) = render(slider(10).page(0), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_by(&element, Adjust::Page(1)), Some(13));
        assert_eq!(adjust_by(&element, Adjust::Page(-2)), Some(4));
        assert_eq!(adjust_by(&zero, Adjust::Page(1)), Some(11));
    }

    #[test]
    fn slider_disabled_is_muted_and_sends_nothing() {
        let theme = Theme::dark();

        let (element, canvas) = render(slider(10).enabled(false), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_at(&element, Point::new(200.0, 16.0)), None);
        assert_eq!(element.clickable_ids(), Vec::new());
        assert_eq!(
            canvas.fill_colors(),
            vec![
                theme.colors.mark_quiet,
                theme.colors.track,
                theme.colors.mark_quiet
            ]
        );
    }

    #[test]
    fn slider_follows_a_held_key_unless_it_moves_once_per_press() {
        for (once, expected) in [(false, 13), (true, 11)] {
            let mut text = RecordingCanvas::new();
            let view = move |model: &usize| {
                let slider = slider(*model);
                if once {
                    slider.once_per_press()
                } else {
                    slider
                }
                .into()
            };
            let update = |model: &mut usize, position| *model = position;
            let mut program = Program::new(10, update, view, Theme::dark());
            program.resize(Size::new(220.0, 32.0), &mut text);
            program.handle(InputEvent::Key(Key::Tab), &mut text);

            program.handle(InputEvent::Key(Key::Right), &mut text);
            program.handle(InputEvent::KeyRepeat(Key::Right), &mut text);
            program.handle(InputEvent::KeyRepeat(Key::Right), &mut text);
            assert_eq!(*program.model(), expected);

            // Another press counts, and a held Tab still moves the focus.
            program.handle(InputEvent::Key(Key::Right), &mut text);
            assert_eq!(*program.model(), expected + 1);
            assert!(program.handle(InputEvent::KeyRepeat(Key::Tab), &mut text));
        }
    }

    #[test]
    fn slider_on_drag_tells_every_position_and_the_end_once() {
        let released = |at: Point| {
            let mut text = RecordingCanvas::new();
            let view = |_: &Vec<usize>| {
                Slider::new(10, 21, |position| position)
                    .on_drag(|position| 100 + position, 999)
                    .into()
            };
            let update = |told: &mut Vec<usize>, msg| told.push(msg);
            let mut program = Program::new(Vec::new(), update, view, Theme::dark());
            program.resize(Size::new(220.0, 32.0), &mut text);
            program.handle(InputEvent::PointerPressed(Point::new(0.0, 16.0)), &mut text);
            program.handle(InputEvent::PointerMoved(at), &mut text);
            program.handle(InputEvent::PointerReleased(at), &mut text);
            program.model().clone()
        };

        assert_eq!(released(Point::new(220.0, 16.0)).first(), Some(&100));
        assert_eq!(released(Point::new(220.0, 16.0)).last(), Some(&20));
        assert_eq!(released(Point::new(110.0, 16.0)).last(), Some(&999));
    }

    #[test]
    fn slider_never_leaves_its_positions() {
        let (middle, _) = render(slider(10), Size::new(220.0, 32.0), None);
        let (high, _) = render(slider(20), Size::new(220.0, 32.0), None);
        let (low, _) = render(slider(0), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_by(&middle, Adjust::To(7.0)), Some(20));
        assert_eq!(adjust_by(&middle, Adjust::To(-3.0)), Some(0));
        assert_eq!(adjust_by(&middle, Adjust::To(f32::NAN)), Some(0));
        assert_eq!(adjust_by(&middle, Adjust::Step(i32::MAX)), Some(20));
        assert_eq!(adjust_by(&middle, Adjust::Page(i32::MIN)), Some(0));
        // At an end nothing changes, so nothing is sent.
        assert_eq!(adjust_by(&high, Adjust::Step(1)), None);
        assert_eq!(adjust_by(&low, Adjust::Step(-1)), None);
    }

    #[test]
    fn slider_position_past_the_end_is_shown_at_the_end() {
        let (element, _) = render(slider(99), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_by(&element, Adjust::Last), None);
        assert_eq!(adjust_by(&element, Adjust::Step(-1)), Some(19));
    }

    #[test]
    fn slider_request_that_changes_nothing_sends_nothing() {
        let (element, _) = render(slider(10), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_at(&element, element.rect().center()), None);
    }

    /// The dot of the thumb is the last filled rectangle.
    fn dot(canvas: &RecordingCanvas) -> Rect {
        let rects: Vec<Rect> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::FillRect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        *rects.last().expect("a dot is painted")
    }

    #[test]
    fn slider_thumb_sits_at_the_position_inside_the_track() {
        let (_, canvas) = render(slider(10), Size::new(220.0, 32.0), None);
        let (_, at_start) = render(slider(0), Size::new(220.0, 32.0), None);
        let (_, at_end) = render(slider(20), Size::new(220.0, 32.0), None);

        // The ring is 21 wide, so the center of the thumb runs from 10.5 to 209.5.
        let centers = [&at_start, &canvas, &at_end].map(|canvas| dot(canvas).center().x);
        assert_eq!(centers, [10.5, 110.0, 209.5]);
    }

    #[test]
    fn slider_thumb_is_a_dot_in_a_ring_with_nothing_between_them() {
        let (_, canvas) = render(slider(10), Size::new(220.0, 32.0), None);

        let dot = dot(&canvas);
        let ring = canvas.calls().iter().find_map(|call| match call {
            DrawCall::StrokeRect {
                rect,
                radius,
                stroke,
            } => Some((*rect, *radius, stroke.width)),
            _ => None,
        });
        let (path, radius, width) = ring.expect("a ring is painted");
        assert_eq!((dot.width, dot.height, width), (10.0, 10.0, 1.5));
        assert_eq!((path.center(), radius), (dot.center(), path.width / 2.0));
        // What is inside the ring, and where the track goes on.
        let inside = path.inset(width / 2.0, width / 2.0);
        assert_eq!(dot.x - inside.x, 4.0);
        let bars = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect { rect, .. } if rect.height < dot.height => Some(*rect),
            _ => None,
        });
        let [filled, rest] = bars.collect::<Vec<_>>()[..] else {
            panic!("a filled part and the rest");
        };
        assert_eq!((filled.x, filled.right()), (0.0, inside.x));
        assert_eq!((rest.x, rest.right()), (inside.right(), 220.0));
    }

    #[test]
    fn slider_at_an_end_has_nothing_of_the_track_beyond_the_ring() {
        let colors = Theme::dark().colors;

        for (position, bar) in [(0, colors.track), (20, colors.accent)] {
            let (_, canvas) = render(slider(position), Size::new(220.0, 32.0), None);

            assert_eq!(canvas.fill_colors(), [bar, colors.accent]);
        }
    }

    #[test]
    fn slider_takes_the_mouse_over_all_of_its_place() {
        let (element, _) = render(slider(10), Size::new(220.0, 32.0), None);

        for y in [0.5, 31.5] {
            assert_eq!(adjust_at(&element, Point::new(0.5, y)), Some(0));
            assert_eq!(adjust_at(&element, Point::new(219.5, y)), Some(20));
        }
    }

    #[test]
    fn slider_paints_live_position_while_dragging() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            0,
            |model: &mut usize, position: usize| *model = position,
            |model: &usize| slider(*model).into(),
            Theme::dark(),
        );
        program.resize(Size::new(220.0, 32.0), &mut text);

        program.handle(
            InputEvent::PointerPressed(Point::new(160.0, 16.0)),
            &mut text,
        );
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);

        // 160 is 75% along the track (position 15), which is at 159.75.
        assert_eq!(dot(&canvas).center().x, 159.75);
        assert_eq!(*program.model(), 0);
    }

    #[test]
    fn slider_release_without_change_sends_nothing() {
        let (mut program, mut text, log) = logging_program(10);

        program.handle(
            InputEvent::PointerPressed(Point::new(110.0, 16.0)),
            &mut text,
        );
        program.handle(
            InputEvent::PointerReleased(Point::new(111.0, 16.0)),
            &mut text,
        );

        assert_eq!(*log.borrow(), Vec::<usize>::new());
    }

    #[test]
    fn slider_click_focuses_it_so_arrow_keys_work() {
        let (mut program, mut text, log) = logging_program(10);
        program.handle(
            InputEvent::PointerPressed(Point::new(110.0, 16.0)),
            &mut text,
        );
        program.handle(
            InputEvent::PointerReleased(Point::new(110.0, 16.0)),
            &mut text,
        );

        program.handle(InputEvent::Key(Key::Right), &mut text);

        assert_eq!(*log.borrow(), vec![11]);
    }

    #[test]
    fn slider_cancelled_pointer_drops_drag_without_sending() {
        let (mut program, mut text, log) = logging_program(0);
        program.handle(
            InputEvent::PointerPressed(Point::new(110.0, 16.0)),
            &mut text,
        );
        program.handle(InputEvent::PointerMoved(Point::new(150.0, 16.0)), &mut text);

        program.handle(InputEvent::PointerCancelled, &mut text);
        program.handle(InputEvent::PointerMoved(Point::new(200.0, 16.0)), &mut text);
        program.handle(
            InputEvent::PointerReleased(Point::new(200.0, 16.0)),
            &mut text,
        );

        assert_eq!(*log.borrow(), Vec::<usize>::new());
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        assert_eq!(dot(&canvas).center().x, 10.5);
    }

    #[test]
    fn slider_drag_is_dropped_when_a_rebuild_moves_it() {
        // A banner (itself adjustable, so it takes the old number) is added
        // above the slider, taller than it, shifting it down.
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut program = Program::new(
            false,
            move |banner: &mut bool, change: Option<usize>| match change {
                Some(position) => sink.borrow_mut().push(position),
                None => *banner = true,
            },
            |banner: &bool| {
                let mut rows: Vec<Element<Option<usize>>> = Vec::new();
                if *banner {
                    let banner: Element<Option<usize>> = Slider::new(0, COUNT, Some).into();
                    rows.push(banner.height(Length::Fixed(48.0)));
                }
                rows.push(Slider::new(0, COUNT, Some).into());
                Element::column(rows)
            },
            Theme::dark(),
        );
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(220.0, 200.0), &mut text);
        program.handle(
            InputEvent::PointerPressed(Point::new(110.0, 16.0)),
            &mut text,
        );

        program.dispatch(None, &mut text);
        program.handle(
            InputEvent::PointerReleased(Point::new(110.0, 16.0)),
            &mut text,
        );

        assert_eq!(*log.borrow(), Vec::<usize>::new());
    }

    fn logging_program(
        position: usize,
    ) -> (
        Program<usize, usize>,
        RecordingCanvas,
        Rc<RefCell<Vec<usize>>>,
    ) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut program = Program::new(
            position,
            move |model: &mut usize, position: usize| {
                *model = position;
                sink.borrow_mut().push(position);
            },
            |model: &usize| slider(*model).into(),
            Theme::dark(),
        );
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(220.0, 32.0), &mut text);
        (program, text, log)
    }

    #[test]
    fn slider_with_one_position_stays_at_the_start() {
        let (element, canvas) = render(
            Slider::new(0, 0, |position| position),
            Size::new(220.0, 32.0),
            None,
        );

        assert_eq!(adjust_by(&element, Adjust::Last), None);
        assert_eq!(dot(&canvas).center().x, 10.5);
    }

    #[test]
    fn slider_at_start_paints_no_fill() {
        let theme = Theme::dark();

        let (_, canvas) = render(slider(0), Size::new(220.0, 32.0), None);

        assert_eq!(
            canvas.fill_colors(),
            vec![theme.colors.track, theme.colors.accent]
        );
    }

    #[test]
    fn slider_drag_sends_message_on_release_only() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            0,
            |model: &mut usize, position: usize| *model = position,
            |model: &usize| slider(*model).into(),
            Theme::dark(),
        );
        program.resize(Size::new(220.0, 32.0), &mut text);
        let y = 16.0;

        program.handle(InputEvent::PointerPressed(Point::new(110.0, y)), &mut text);
        program.handle(InputEvent::PointerMoved(Point::new(150.0, y)), &mut text);
        let during_drag = *program.model();
        program.handle(InputEvent::PointerReleased(Point::new(211.0, y)), &mut text);

        assert_eq!(during_drag, 0);
        assert_eq!(*program.model(), 20);
    }

    #[test]
    fn slider_keys_adjust_focused_slider() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            10,
            |model: &mut usize, position: usize| *model = position,
            |model: &usize| slider(*model).into(),
            Theme::dark(),
        );
        program.resize(Size::new(220.0, 32.0), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);

        program.handle(InputEvent::Key(Key::Right), &mut text);
        program.handle(InputEvent::Key(Key::Up), &mut text);
        program.handle(InputEvent::Key(Key::Left), &mut text);
        assert_eq!(*program.model(), 11);
        program.handle(InputEvent::Key(Key::PageDown), &mut text);
        assert_eq!(*program.model(), 1);
        program.handle(InputEvent::Key(Key::End), &mut text);
        assert_eq!(*program.model(), 20);
        program.handle(InputEvent::Key(Key::Home), &mut text);
        assert_eq!(*program.model(), 0);
    }

    #[test]
    fn slider_with_field_shows_the_value_under_the_thumb_while_dragging() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            0,
            |model: &mut usize, position: usize| *model = position,
            |model: &usize| {
                let value = |position: usize| u32::try_from(position).unwrap_or(0) * 100;
                Slider::new(*model, COUNT, |position| position)
                    .with_field(NumberField::new(value(*model)), value)
            },
            Theme::dark(),
        );
        program.resize(Size::new(320.0, 32.0), &mut text);
        let mut before = RecordingCanvas::new();
        program.paint(&mut before);

        program.handle(InputEvent::PointerPressed(Point::new(9.0, 16.0)), &mut text);
        program.handle(InputEvent::PointerMoved(Point::new(400.0, 16.0)), &mut text);
        let mut during = RecordingCanvas::new();
        program.paint(&mut during);

        assert!(before.texts().contains(&"0"), "{:?}", before.texts());
        assert!(during.texts().contains(&"2000"), "{:?}", during.texts());
        assert_eq!(*program.model(), 0);
    }

    #[test]
    fn slider_looks_different_in_every_state() {
        let colors = Theme::dark().colors;
        let size = Size::new(220.0, 32.0);
        let expected = |fill, thumb| Look {
            fills: vec![fill, colors.track, thumb],
            outlines: vec![(thumb, 1.5)],
            ..Look::default()
        };

        assert_looks(&[
            (
                "rest",
                look(slider(10), size, Touch::No),
                expected(colors.accent, colors.accent),
            ),
            (
                "hovered",
                look(slider(10), size, Touch::Hovered),
                expected(colors.accent, colors.accent_hover),
            ),
            (
                "pressed",
                look(slider(10), size, Touch::Pressed),
                expected(colors.accent, colors.accent_pressed),
            ),
            (
                "disabled",
                look(slider(10).enabled(false), size, Touch::No),
                expected(colors.mark_quiet, colors.mark_quiet),
            ),
        ]);
    }

    #[test]
    fn slider_has_a_thin_track() {
        let (_, canvas) = render(slider(10), Size::new(220.0, 32.0), None);

        let heights = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect { rect, .. } => Some(rect.height),
            _ => None,
        });

        assert_eq!(heights.collect::<Vec<_>>(), [4.0, 4.0, 10.0]);
    }
}
