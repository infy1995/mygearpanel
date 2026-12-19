//! A track with a thumb for picking a number from a range.

use std::ops::RangeInclusive;
use std::rc::Rc;

use crate::canvas::{Canvas, Fill, TextMeasure};
use crate::element::{Adjust, Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::theme::Theme;

/// How many steps Page Up and Page Down move.
const PAGE_STEPS: i64 = 10;

/// A horizontal slider over `range` in multiples of `step`.
///
/// It takes the full width of its parent. Clicking or dragging picks the
/// position under the mouse, snapped to the nearest step; the arrow keys
/// move by one step, Page Up and Page Down by ten, Home and End jump to the
/// ends. The thumb follows the mouse while dragging, but the message is sent
/// once, when the button is released, so a drag over a wide range (DPI) does
/// not send a request to the device for every pixel. Nothing is sent when
/// the value would not change. The app then shows the new value.
pub struct Slider<Msg> {
    value: u32,
    range: RangeInclusive<u32>,
    step: u32,
    on_change: Rc<dyn Fn(u32) -> Msg>,
}

impl<Msg> Slider<Msg> {
    /// Creates a slider showing `value` within `range`, moving in multiples
    /// of `step` counted from the start of the range (a step of 0 counts as
    /// 1). `on_change` makes the message for a new value.
    ///
    /// A `value` off the steps or outside the range is shown at the nearest
    /// reachable value.
    pub fn new(
        value: u32,
        range: RangeInclusive<u32>,
        step: u32,
        on_change: impl Fn(u32) -> Msg + 'static,
    ) -> Self {
        Self {
            value,
            range,
            step,
            on_change: Rc::new(on_change),
        }
    }
}

/// The values a slider can take, and how to move between them.
#[derive(Debug, Clone, Copy)]
struct Scale {
    start: u32,
    end: u32,
    step: u32,
}

impl Scale {
    fn new(range: &RangeInclusive<u32>, step: u32) -> Self {
        let start = *range.start();
        // An empty range is a single value.
        Self {
            start,
            end: (*range.end()).max(start),
            step: step.max(1),
        }
    }

    /// Returns the reachable value nearest to `value`.
    fn snap(self, value: i64) -> u32 {
        let start = i64::from(self.start);
        let step = i64::from(self.step);
        let offset = (value.clamp(start, i64::from(self.end)) - start + step / 2) / step;
        let mut snapped = start + offset * step;
        // Rounding up may pass the end when it is not on a step.
        if snapped > i64::from(self.end) {
            snapped -= step;
        }
        u32::try_from(snapped).unwrap_or(self.start)
    }

    /// Returns the value for `fraction` of the way along the range.
    fn at_fraction(self, fraction: f32) -> u32 {
        let fraction = if fraction.is_nan() {
            0.0
        } else {
            f64::from(fraction).clamp(0.0, 1.0)
        };
        let span = f64::from(self.end - self.start);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "within 0..=u32::MAX after the clamp"
        )]
        let offset = (fraction * span).round() as i64;
        self.snap(i64::from(self.start) + offset)
    }

    /// Returns how far along the range `value` is, from 0.0 to 1.0.
    fn fraction_of(self, value: u32) -> f32 {
        if self.end == self.start {
            return 0.0;
        }
        let value = self.snap(i64::from(value));
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a fraction of a pixel is enough"
        )]
        let fraction = (f64::from(value - self.start) / f64::from(self.end - self.start)) as f32;
        fraction
    }

    /// Returns the value after `adjust`, starting from `value`.
    fn adjust(self, value: u32, adjust: Adjust) -> u32 {
        let current = i64::from(self.snap(i64::from(value)));
        let step = i64::from(self.step);
        match adjust {
            Adjust::To(fraction) => self.at_fraction(fraction),
            Adjust::Step(steps) => {
                self.snap(current.saturating_add(i64::from(steps).saturating_mul(step)))
            }
            Adjust::Page(pages) => self.snap(
                current.saturating_add(
                    i64::from(pages)
                        .saturating_mul(PAGE_STEPS)
                        .saturating_mul(step),
                ),
            ),
            Adjust::First => self.start,
            Adjust::Last => self.snap(i64::from(self.end)),
        }
    }
}

impl<Msg: 'static> From<Slider<Msg>> for Element<Msg> {
    fn from(slider: Slider<Msg>) -> Self {
        let scale = Scale::new(&slider.range, slider.step);
        let value = slider.value;
        let on_change = slider.on_change;
        Self::leaf(Face { value, scale })
            .width(Length::Fill)
            .on_adjust(move |adjust| {
                let new = scale.adjust(value, adjust);
                (new != value).then(|| on_change(new))
            })
    }
}

/// What a [`Slider`] looks like.
#[derive(Debug, Clone, Copy)]
struct Face {
    value: u32,
    scale: Scale,
}

impl Draw for Face {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        Size::new(0.0, theme.metrics.control_height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let metrics = &theme.metrics;
        let track = self.track(rect, theme);
        let fraction = state
            .drag
            .map_or(self.scale.fraction_of(self.value), |fraction| {
                self.scale.fraction_of(self.scale.at_fraction(fraction))
            });
        let center_y = rect.y + rect.height / 2.0;
        let bar = Rect::new(
            rect.x,
            center_y - metrics.progress_height / 2.0,
            rect.width,
            metrics.progress_height,
        );
        let radius = theme.radii.full.min(bar.height / 2.0);
        canvas.fill_rect(bar, radius, Fill::Solid(colors.track));
        let thumb_x = track.x + track.width * fraction;
        if fraction > 0.0 {
            let filled = Rect::new(bar.x, bar.y, thumb_x - bar.x, bar.height);
            canvas.fill_rect(filled, radius, Fill::Solid(colors.accent));
        }
        let color = if state.pressed || state.drag.is_some() {
            colors.accent_pressed
        } else if state.hovered {
            colors.accent_hover
        } else {
            colors.accent
        };
        let diameter = metrics.slider_thumb;
        let thumb = Rect::new(
            thumb_x - diameter / 2.0,
            center_y - diameter / 2.0,
            diameter,
            diameter,
        );
        canvas.fill_rect(thumb, diameter / 2.0, Fill::Solid(color));
    }

    fn track(&self, rect: Rect, theme: &Theme) -> Rect {
        // The thumb's center never goes closer to the ends than its radius,
        // so the thumb stays inside the rectangle.
        let inset = theme.metrics.slider_thumb / 2.0;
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
    use crate::widget::test_support::{adjust_at, adjust_by, render};

    const RANGE: std::ops::RangeInclusive<u32> = 100..=1100;

    fn slider(value: u32) -> Slider<u32> {
        Slider::new(value, RANGE, 50, |value| value)
    }

    #[test]
    fn slider_click_at_middle_snaps_to_step() {
        let (element, _) = render(slider(100), Size::new(220.0, 32.0), None);

        let value = adjust_at(&element, element.rect().center());

        // The middle of 100..=1100 is 600, a multiple of the step from 100.
        assert_eq!(value, Some(600));
    }

    #[test]
    fn slider_click_between_steps_snaps_to_nearest() {
        let (element, _) = render(slider(100), Size::new(220.0, 32.0), None);
        // Track runs between the thumb's edge insets; 1 DIP past the middle
        // is 1/200 of 1000, i.e. 5 units: still 600.
        let near_middle = Point::new(element.rect().center().x + 1.0, 16.0);

        assert_eq!(adjust_at(&element, near_middle), Some(600));
    }

    #[test]
    fn slider_arrow_right_adds_step() {
        let (element, _) = render(slider(600), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_by(&element, Adjust::Step(1)), Some(650));
        assert_eq!(adjust_by(&element, Adjust::Step(-1)), Some(550));
    }

    #[test]
    fn slider_page_keys_move_ten_steps_and_home_end_jump() {
        let (element, _) = render(slider(600), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_by(&element, Adjust::Page(1)), Some(1100));
        assert_eq!(adjust_by(&element, Adjust::Page(-1)), Some(100));
        assert_eq!(adjust_by(&element, Adjust::First), Some(100));
        assert_eq!(adjust_by(&element, Adjust::Last), Some(1100));
    }

    #[test]
    fn slider_never_leaves_range() {
        let (middle, _) = render(slider(600), Size::new(220.0, 32.0), None);
        let (high, _) = render(slider(1100), Size::new(220.0, 32.0), None);
        let (low, _) = render(slider(100), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_by(&middle, Adjust::To(7.0)), Some(1100));
        assert_eq!(adjust_by(&middle, Adjust::To(-3.0)), Some(100));
        assert_eq!(adjust_by(&middle, Adjust::To(f32::NAN)), Some(100));
        assert_eq!(adjust_by(&middle, Adjust::Step(i32::MAX)), Some(1100));
        assert_eq!(adjust_by(&middle, Adjust::Page(i32::MIN)), Some(100));
        // At an end nothing changes, so nothing is sent.
        assert_eq!(adjust_by(&high, Adjust::Step(1)), None);
        assert_eq!(adjust_by(&low, Adjust::Step(-1)), None);
    }

    #[test]
    fn slider_request_that_changes_nothing_sends_nothing() {
        let (element, _) = render(slider(600), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_at(&element, element.rect().center()), None);
    }

    /// The thumb is the last filled rectangle.
    fn thumb(canvas: &RecordingCanvas) -> Rect {
        let rects: Vec<Rect> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::FillRect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        *rects.last().expect("a thumb is painted")
    }

    #[test]
    fn slider_thumb_sits_at_the_value_inside_the_track() {
        let (_, canvas) = render(slider(600), Size::new(220.0, 32.0), None);
        let (_, at_start) = render(slider(100), Size::new(220.0, 32.0), None);
        let (_, at_end) = render(slider(1100), Size::new(220.0, 32.0), None);

        // Width 220, thumb 18: the thumb's center runs from 9 to 211.
        assert_eq!(thumb(&canvas).x, 101.0);
        assert_eq!(thumb(&canvas).width, 18.0);
        assert_eq!(thumb(&at_start).x, 0.0);
        assert_eq!(thumb(&at_end).right(), 220.0);
    }

    #[test]
    fn slider_paints_live_value_while_dragging() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            100,
            |model: &mut u32, value: u32| *model = value,
            |model: &u32| slider(*model).into(),
            Theme::dark(),
        );
        program.resize(Size::new(220.0, 32.0), &mut text);

        program.handle(
            InputEvent::PointerPressed(Point::new(160.0, 16.0)),
            &mut text,
        );
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);

        // 160 is 75% along the track (850), thumb center at 160.5.
        assert_eq!(thumb(&canvas).x, 151.5);
        assert_eq!(*program.model(), 100);
    }

    #[test]
    fn slider_release_without_change_sends_nothing() {
        let (mut program, mut text, log) = logging_program(600);

        program.handle(
            InputEvent::PointerPressed(Point::new(110.0, 16.0)),
            &mut text,
        );
        program.handle(
            InputEvent::PointerReleased(Point::new(111.0, 16.0)),
            &mut text,
        );

        assert_eq!(*log.borrow(), Vec::<u32>::new());
    }

    #[test]
    fn slider_click_focuses_it_so_arrow_keys_work() {
        let (mut program, mut text, log) = logging_program(600);
        program.handle(
            InputEvent::PointerPressed(Point::new(110.0, 16.0)),
            &mut text,
        );
        program.handle(
            InputEvent::PointerReleased(Point::new(110.0, 16.0)),
            &mut text,
        );

        program.handle(InputEvent::Key(Key::Right), &mut text);

        assert_eq!(*log.borrow(), vec![650]);
    }

    #[test]
    fn slider_cancelled_pointer_drops_drag_without_sending() {
        let (mut program, mut text, log) = logging_program(100);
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

        assert_eq!(*log.borrow(), Vec::<u32>::new());
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        assert_eq!(thumb(&canvas).x, 0.0);
    }

    #[test]
    fn slider_drag_is_dropped_when_a_rebuild_moves_it() {
        // A banner (itself adjustable, so it takes the old number) is added
        // above the slider, taller than it, shifting it down.
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut program = Program::new(
            false,
            move |banner: &mut bool, change: Option<u32>| match change {
                Some(value) => sink.borrow_mut().push(value),
                None => *banner = true,
            },
            |banner: &bool| {
                let mut rows: Vec<Element<Option<u32>>> = Vec::new();
                if *banner {
                    let banner: Element<Option<u32>> = Slider::new(100, RANGE, 50, Some).into();
                    rows.push(banner.height(Length::Fixed(48.0)));
                }
                rows.push(Slider::new(100, RANGE, 50, Some).into());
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

        assert_eq!(*log.borrow(), Vec::<u32>::new());
    }

    fn logging_program(value: u32) -> (Program<u32, u32>, RecordingCanvas, Rc<RefCell<Vec<u32>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut program = Program::new(
            value,
            move |model: &mut u32, value: u32| {
                *model = value;
                sink.borrow_mut().push(value);
            },
            |model: &u32| slider(*model).into(),
            Theme::dark(),
        );
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(220.0, 32.0), &mut text);
        (program, text, log)
    }

    #[test]
    fn slider_end_stays_on_a_step_when_range_is_not_a_multiple() {
        let (element, _) = render(
            Slider::new(0, 0..=10, 4, |value| value),
            Size::new(220.0, 32.0),
            None,
        );

        assert_eq!(adjust_by(&element, Adjust::Last), Some(8));
        assert_eq!(adjust_by(&element, Adjust::To(1.0)), Some(8));
    }

    #[test]
    fn slider_value_off_step_is_shown_on_nearest_step() {
        let (element, _) = render(slider(612), Size::new(220.0, 32.0), None);

        assert_eq!(adjust_by(&element, Adjust::Step(1)), Some(650));
    }

    #[test]
    fn slider_paints_track_fill_and_thumb() {
        let theme = Theme::dark();

        let (_, canvas) = render(slider(600), Size::new(220.0, 32.0), None);

        assert_eq!(
            canvas.fill_colors(),
            vec![theme.colors.track, theme.colors.accent, theme.colors.accent]
        );
    }

    #[test]
    fn slider_at_minimum_paints_no_fill() {
        let theme = Theme::dark();

        let (_, canvas) = render(slider(100), Size::new(220.0, 32.0), None);

        assert_eq!(
            canvas.fill_colors(),
            vec![theme.colors.track, theme.colors.accent]
        );
    }

    #[test]
    fn slider_drag_shows_live_value_and_sends_message_on_release_only() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            100,
            |model: &mut u32, value: u32| *model = value,
            |model: &u32| slider(*model).into(),
            Theme::dark(),
        );
        program.resize(Size::new(220.0, 32.0), &mut text);
        let y = 16.0;

        program.handle(InputEvent::PointerPressed(Point::new(110.0, y)), &mut text);
        program.handle(InputEvent::PointerMoved(Point::new(150.0, y)), &mut text);
        let during_drag = *program.model();
        program.handle(InputEvent::PointerReleased(Point::new(210.0, y)), &mut text);

        assert_eq!(during_drag, 100);
        assert_eq!(*program.model(), 1100);
    }

    #[test]
    fn slider_keys_adjust_focused_slider() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            600,
            |model: &mut u32, value: u32| *model = value,
            |model: &u32| slider(*model).into(),
            Theme::dark(),
        );
        program.resize(Size::new(220.0, 32.0), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);

        program.handle(InputEvent::Key(Key::Right), &mut text);
        program.handle(InputEvent::Key(Key::Up), &mut text);
        program.handle(InputEvent::Key(Key::Left), &mut text);
        assert_eq!(*program.model(), 650);
        program.handle(InputEvent::Key(Key::PageDown), &mut text);
        assert_eq!(*program.model(), 150);
        program.handle(InputEvent::Key(Key::End), &mut text);
        assert_eq!(*program.model(), 1100);
        program.handle(InputEvent::Key(Key::Home), &mut text);
        assert_eq!(*program.model(), 100);
    }
}
