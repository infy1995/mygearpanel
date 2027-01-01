//! A strip from a full color down to black.

use std::rc::Rc;

use crate::canvas::{Canvas, Fill, LinearGradient, TextMeasure};
use crate::element::{Adjust, Drag, Draw, Element, State};
use crate::geometry::{Point, Rect, Size};
use crate::hsv::Hsv;
use crate::tell::{Kind, Range, Telling, whole};
use crate::theme::Theme;
use crate::widget::color_field::{END, OnPick, Picking, STEP, dim, paint_mark, percent, scaled};

/// How many steps Page Up and Page Down move.
const PAGE_STEPS: i32 = 5;

/// How far the handle reaches over the strip at the left and at the right, in DIPs.
const HANDLE_REACH: f32 = 4.0;

/// A strip of the values (brightness) of one hue and saturation: the full
/// color at the top, black at the bottom. A handle across the strip, a little
/// wider than it, marks the value.
///
/// Clicking or dragging picks the value under the mouse and keeps the hue and
/// the saturation. Its messages are those of a
/// [`ColorField`](crate::widget::ColorField), which it usually stands beside,
/// as high as that. The arrow keys move by two percent, Page Up and Page Down
/// by ten, Home goes to black and End to the full color. A strip without
/// [`ColorStrip::on_pick`] only shows its color; a disabled one is dimmed too.
pub struct ColorStrip<Msg> {
    face: Face,
    once_per_press: bool,
    on_pick: Option<OnPick<Msg>>,
}

impl<Msg> ColorStrip<Msg> {
    /// Creates a strip showing `color`.
    #[must_use]
    pub const fn new(color: Hsv) -> Self {
        Self {
            face: Face {
                color,
                enabled: true,
            },
            once_per_press: false,
            on_pick: None,
        }
    }

    /// Returns the strip enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.face.enabled = enabled;
        self
    }

    /// Returns the strip moving once per press of a key, however long it is
    /// held, for a color whose every change costs the device something.
    #[must_use]
    pub const fn once_per_press(mut self) -> Self {
        self.once_per_press = true;
        self
    }

    /// Returns the strip making its messages with `on_pick`.
    #[must_use]
    pub fn on_pick(mut self, on_pick: impl Fn(Hsv, Picking) -> Msg + 'static) -> Self {
        self.on_pick = Some(Rc::new(on_pick));
        self
    }
}

impl<Msg: Clone + 'static> From<ColorStrip<Msg>> for Element<Msg> {
    fn from(strip: ColorStrip<Msg>) -> Self {
        let color = strip.face.color;
        let enabled = strip.face.enabled;
        let element = Self::leaf(strip.face).key("color strip");
        let Some(on_pick) = strip.on_pick.filter(|_| enabled) else {
            return element;
        };
        let with = move |value: u8| Hsv::new(color.hue(), color.saturation(), value);
        let cancelled = on_pick(color, Picking::Cancelled);
        let preview = Rc::clone(&on_pick);
        let set = Rc::clone(&on_pick);
        let element = element
            .on_number(move |number| {
                let new = with(u8::try_from(whole(number, 0, 100)).unwrap_or_default());
                (new != color).then(|| set(new, Picking::Released))
            })
            .on_adjust(move |adjust| {
                let steps = match adjust {
                    Adjust::To(fraction) => {
                        let new = with(percent(scaled(fraction, 100)));
                        return Some(on_pick(new, Picking::Released));
                    }
                    Adjust::Step(steps) => steps,
                    Adjust::Page(pages) => pages.saturating_mul(PAGE_STEPS),
                    Adjust::First => -100,
                    Adjust::Last => 100,
                };
                let value = i32::from(color.value()).saturating_add(steps.saturating_mul(STEP));
                let new = with(u8::try_from(value.clamp(0, 100)).unwrap_or_default());
                (new != color).then(|| on_pick(new, Picking::Stepped))
            })
            .on_drag(
                move |drag| match drag {
                    Drag::Along(fraction) => {
                        let new = with(percent(scaled(fraction, 100)));
                        (new != color).then(|| preview(new, Picking::Preview))
                    }
                    Drag::At(_) => None,
                },
                cancelled,
            );
        if strip.once_per_press {
            element.once_per_press()
        } else {
            element
        }
    }
}

/// What a [`ColorStrip`] looks like.
#[derive(Clone, Copy)]
struct Face {
    color: Hsv,
    enabled: bool,
}

impl Draw for Face {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let metrics = &theme.metrics;
        Size::new(metrics.color_strip_width, metrics.color_field_height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let full = Hsv::new(self.color.hue(), self.color.saturation(), 100);
        let track = self.track(rect, theme);
        let gradient = LinearGradient {
            start: Point::new(rect.x, track.y),
            end: Point::new(rect.x, track.bottom()),
            from: full.color(),
            to: Hsv::new(0, 0, 0).color(),
        };
        canvas.fill_rect(rect, theme.radii.medium, Fill::Gradient(gradient));
        if !self.enabled {
            dim(rect, theme.radii.medium, canvas, theme);
        }
        let up = f32::from(self.color.value()) / 100.0;
        let height = theme.metrics.slider_thumb;
        let y = track.bottom() - track.height * up - height / 2.0;
        let handle = Rect::new(rect.x, y, rect.width, height).inset(-HANDLE_REACH, 0.0);
        paint_mark(
            handle,
            theme.radii.small,
            self.color.color(),
            self.enabled,
            canvas,
            theme,
        );
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            value: format!("{:.0}%", self.color.value()),
            range: Some(Range {
                value: f64::from(self.color.value()),
                min: 0.0,
                max: 100.0,
                step: 1.0,
            }),
            enabled: self.enabled,
            ..Telling::new(Kind::Slider)
        }
    }

    fn track(&self, rect: Rect, _theme: &Theme) -> Rect {
        rect.inset(0.0, END)
    }

    fn is_vertical(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::program::{InputEvent, Key, Program};
    use crate::theme::Color;
    use crate::widget::ColorField;

    type Sample = Program<(Hsv, Vec<(Hsv, Picking)>), (Hsv, Picking)>;

    fn height() -> f32 {
        Theme::dark().metrics.color_field_height
    }

    /// A field 300 DIPs wide with a strip beside it; the strip is at
    /// x = 300 and more.
    fn program(color: Hsv, enabled: bool) -> (Sample, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            (color, Vec::new()),
            |model: &mut (Hsv, Vec<(Hsv, Picking)>), (color, picking)| {
                model.0 = color;
                model.1.push((color, picking));
            },
            move |model: &(Hsv, Vec<(Hsv, Picking)>)| {
                let field = ColorField::new(model.0)
                    .enabled(enabled)
                    .on_pick(|color, picking| (color, picking));
                let strip = ColorStrip::new(model.0)
                    .enabled(enabled)
                    .on_pick(|color, picking| (color, picking));
                let field = Element::from(field).width(crate::Length::Fixed(300.0));
                Element::row(vec![field, strip.into()])
            },
            Theme::dark(),
        );
        program.resize(Size::new(400.0, height()), &mut text);
        (program, text)
    }

    fn send(sample: &mut (Sample, RecordingCanvas), events: &[InputEvent]) {
        for &event in events {
            sample.0.handle(event, &mut sample.1);
        }
    }

    /// A point of the strip `value` percent above its lower end.
    fn point(value: u8) -> Point {
        Point::new(
            310.0,
            height() - END - (height() - 2.0 * END) * f32::from(value) / 100.0,
        )
    }

    #[test]
    fn color_strip_drag_previews_and_releases_once() {
        let mut sample = program(Hsv::new(100, 50, 80), true);
        send(
            &mut sample,
            &[
                InputEvent::PointerPressed(point(80)),
                InputEvent::PointerMoved(point(30)),
                InputEvent::PointerMoved(Point::new(500.0, -50.0)),
                InputEvent::PointerReleased(Point::new(500.0, 900.0)),
            ],
        );

        assert_eq!(
            sample.0.model().1,
            [
                (Hsv::new(100, 50, 30), Picking::Preview),
                (Hsv::new(100, 50, 100), Picking::Preview),
                (Hsv::new(100, 50, 0), Picking::Released),
            ]
        );
    }

    #[test]
    fn color_strip_first_and_last_dip_are_the_full_color_and_black() {
        for (y, value) in [(0.0, 100), (height() - 1.0, 0)] {
            let mut sample = program(Hsv::new(100, 50, 80), true);
            let at = Point::new(310.0, y);
            send(
                &mut sample,
                &[
                    InputEvent::PointerPressed(at),
                    InputEvent::PointerReleased(at),
                ],
            );

            let released = (Hsv::new(100, 50, value), Picking::Released);
            assert_eq!(sample.0.model().1.last(), Some(&released), "{y}");
        }
    }

    #[test]
    fn color_strip_handle_is_filled_with_the_color() {
        let color = Hsv::new(120, 80, 25);
        let strip: Element<()> = ColorStrip::new(color).into();
        let size = Size::new(24.0, height());
        let canvas = crate::widget::test_support::render(strip, size, None).1;

        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::FillRect { fill: Fill::Solid(fill), .. } if *fill == color.color()
        )));
    }

    #[test]
    fn color_strip_click_where_it_is_still_releases() {
        let mut sample = program(Hsv::new(100, 50, 80), true);
        send(
            &mut sample,
            &[
                InputEvent::PointerPressed(point(80)),
                InputEvent::PointerReleased(point(80)),
            ],
        );

        let released = (Hsv::new(100, 50, 80), Picking::Released);
        assert_eq!(sample.0.model().1, [released]);
    }

    #[test]
    fn color_strip_escape_while_dragging_gives_back_the_color() {
        let mut sample = program(Hsv::new(100, 50, 80), true);
        send(
            &mut sample,
            &[
                InputEvent::PointerPressed(point(10)),
                InputEvent::Key(Key::Escape),
            ],
        );

        assert_eq!(
            sample.0.model().1,
            [
                (Hsv::new(100, 50, 10), Picking::Preview),
                (Hsv::new(100, 50, 80), Picking::Cancelled),
            ]
        );
    }

    #[test]
    fn color_strip_is_the_next_stop_of_tab_after_the_field() {
        let mut sample = program(Hsv::new(100, 50, 80), true);
        send(
            &mut sample,
            &[
                InputEvent::Key(Key::Tab),
                InputEvent::Key(Key::Right),
                InputEvent::Key(Key::Tab),
                InputEvent::Key(Key::Down),
            ],
        );

        assert_eq!(
            sample.0.model().1,
            [
                (Hsv::new(102, 50, 80), Picking::Stepped),
                (Hsv::new(102, 50, 78), Picking::Stepped),
            ]
        );
    }

    #[test]
    fn color_strip_keys_step_by_two_and_page_by_ten() {
        for (start, key, value) in [
            (50, Key::Up, Some(52)),
            (50, Key::Down, Some(48)),
            (50, Key::PageUp, Some(60)),
            (50, Key::PageDown, Some(40)),
            (50, Key::Home, Some(0)),
            (50, Key::End, Some(100)),
            (99, Key::Up, Some(100)),
            (100, Key::Up, None),
            (1, Key::PageDown, Some(0)),
            (0, Key::Down, None),
        ] {
            let mut sample = program(Hsv::new(100, 50, start), true);
            let tab = InputEvent::Key(Key::Tab);
            send(&mut sample, &[tab, tab, InputEvent::Key(key)]);

            let expected: Vec<_> = value
                .map(|value| (Hsv::new(100, 50, value), Picking::Stepped))
                .into_iter()
                .collect();
            assert_eq!(sample.0.model().1, expected, "{start} {key:?}");
        }
    }

    #[test]
    fn color_strip_held_key_goes_on_unless_it_moves_once_per_press() {
        for (once_per_press, expected) in [(false, 2), (true, 1)] {
            let mut text = RecordingCanvas::new();
            let mut program = Program::new(
                0,
                |count: &mut usize, ()| *count += 1,
                move |_| {
                    let strip = ColorStrip::new(Hsv::new(0, 0, 50)).on_pick(|_, _| ());
                    if once_per_press {
                        strip.once_per_press().into()
                    } else {
                        strip.into()
                    }
                },
                Theme::dark(),
            );
            program.resize(Size::new(24.0, height()), &mut text);
            program.handle(InputEvent::Key(Key::Tab), &mut text);
            program.handle(InputEvent::Key(Key::Up), &mut text);
            program.handle(InputEvent::KeyRepeat(Key::Up), &mut text);

            assert_eq!(*program.model(), expected);
        }
    }

    #[test]
    fn color_strip_disabled_takes_no_mouse_and_no_keys() {
        let mut sample = program(Hsv::new(100, 50, 80), false);
        send(
            &mut sample,
            &[
                InputEvent::PointerPressed(point(20)),
                InputEvent::PointerReleased(point(20)),
                InputEvent::Key(Key::Tab),
                InputEvent::Key(Key::Down),
            ],
        );

        assert_eq!(sample.0.model().1, []);
    }

    #[test]
    fn color_strip_paints_its_color_down_to_black_and_a_handle_at_the_value() {
        let strip: Element<()> = ColorStrip::new(Hsv::new(120, 100, 25)).into();
        let size = Size::new(24.0, height());
        let canvas = crate::widget::test_support::render(strip, size, None).1;

        let black = Color::from_hex(0);
        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::FillRect { fill: Fill::Gradient(gradient), .. }
                if gradient.from == Color::from_hex(0x00_ff_00) && gradient.to == black
        )));
        let handle = canvas.calls().iter().find_map(|call| match call {
            DrawCall::StrokeRect { rect, .. } => Some((rect.center(), rect.width > rect.height)),
            _ => None,
        });
        assert_eq!(
            handle,
            Some((
                Point::new(12.0, height() - END - (height() - 2.0 * END) * 0.25),
                true
            ))
        );
    }
}
