//! A field of all hues and saturations to choose a color on.

use std::rc::Rc;

use crate::canvas::{Canvas, Fill, LinearGradient, Stroke, TextMeasure};
use crate::element::{Drag, Draw, Element, Length, Pick, State};
use crate::geometry::{Point, Rect, Size};
use crate::hsv::Hsv;
use crate::tell::{Kind, Telling, hex_of};
use crate::theme::{Color, Theme};

/// Opacity of the surface color over a disabled field or strip.
const DIMMING: u8 = 0xaa;

/// How a color is being chosen, see [`ColorField::on_pick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picking {
    /// The mouse is still down: show the color, do not send it on.
    Preview,
    /// The mouse was released on this color.
    Released,
    /// An arrow or Page key went to this color.
    Stepped,
    /// The drag ended without a release: this is the color from before it.
    Cancelled,
}

/// How far one press of an arrow key goes: degrees of hue, or percent.
pub(super) const STEP: i32 = 2;

/// The largest hue of a field, at its right edge.
const LAST_HUE: u16 = 359;

/// The parts of the hues, each a sixth of the circle wide.
const SIXTHS: u16 = 6;

/// How far a band of the field reaches under its neighbor, in DIPs, so no
/// seam shows between two of them at any scale.
const OVERLAP: f32 = 1.0;

/// How far inside each end of a field or strip the end is already reached, in
/// DIPs. The mouse tells whole pixels and the right and bottom edges are
/// outside, so without it the last color could not be clicked. A pixel is one
/// DIP or less at every scale.
pub(super) const END: f32 = 1.0;

/// What makes the message for a chosen color.
pub(super) type OnPick<Msg> = Rc<dyn Fn(Hsv, Picking) -> Msg>;

/// A field of colors: the hue grows from left to right and the saturation
/// from the top (white) to the bottom (full color). A ring marks the color.
///
/// It takes the full width of its place. Clicking or dragging picks the
/// color under the mouse, the nearest one for a mouse outside; the value
/// (brightness) stays as it was. While the button is down the field sends
/// [`Picking::Preview`] for every new color and ends the drag with one
/// [`Picking::Released`], also for the color it started from, or with
/// [`Picking::Cancelled`]. The arrow keys move by two degrees or two percent;
/// the hue goes round, the saturation stops at its ends. It is usually used
/// with a [`ColorStrip`](crate::widget::ColorStrip). A field without
/// [`ColorField::on_pick`] only shows its color; a disabled one is dimmed too.
///
/// Give the group around it a [key](Element::key) that names what it colors,
/// so a drag ends when that changes.
pub struct ColorField<Msg> {
    face: Face,
    once_per_press: bool,
    on_pick: Option<OnPick<Msg>>,
}

impl<Msg> ColorField<Msg> {
    /// Creates a field showing `color`.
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

    /// Returns the field enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.face.enabled = enabled;
        self
    }

    /// Returns the field moving once per press of an arrow key, however long
    /// it is held, for a color whose every change costs the device something.
    #[must_use]
    pub const fn once_per_press(mut self) -> Self {
        self.once_per_press = true;
        self
    }

    /// Returns the field making its messages with `on_pick`.
    #[must_use]
    pub fn on_pick(mut self, on_pick: impl Fn(Hsv, Picking) -> Msg + 'static) -> Self {
        self.on_pick = Some(Rc::new(on_pick));
        self
    }
}

impl<Msg: Clone + 'static> From<ColorField<Msg>> for Element<Msg> {
    fn from(field: ColorField<Msg>) -> Self {
        let color = field.face.color;
        let enabled = field.face.enabled;
        let element = Self::leaf(field.face)
            .key("color field")
            .width(Length::Fill);
        let Some(on_pick) = field.on_pick.filter(|_| enabled) else {
            return element;
        };
        let at = move |point: Point| {
            let hue = scaled(point.x, LAST_HUE);
            let saturation = percent(scaled(point.y, 100));
            Hsv::new(hue, saturation, color.value())
        };
        let cancelled = on_pick(color, Picking::Cancelled);
        let preview = Rc::clone(&on_pick);
        let element = element
            .on_pick(move |pick| match pick {
                Pick::Area(area) => Some(on_pick(at(area.to), Picking::Released)),
                Pick::Move(right, down) => {
                    let new = moved(color, right, down);
                    (new != color).then(|| on_pick(new, Picking::Stepped))
                }
                Pick::Toggle | Pick::Part(_) | Pick::Cursor(_) | Pick::Clear => None,
            })
            .on_drag(
                move |drag| match drag {
                    Drag::At(area) => {
                        let new = at(area.to);
                        (new != color).then(|| preview(new, Picking::Preview))
                    }
                    Drag::Along(_) => None,
                },
                cancelled,
            );
        if field.once_per_press {
            element.once_per_press()
        } else {
            element
        }
    }
}

/// Returns `color` after the arrow keys went `right` and `down`.
fn moved(color: Hsv, right: i8, down: i8) -> Hsv {
    let hue = i32::from(color.hue()) + STEP * i32::from(right);
    let saturation = i32::from(color.saturation()) + STEP * i32::from(down);
    Hsv::new(
        u16::try_from(hue.rem_euclid(360)).unwrap_or_default(),
        u8::try_from(saturation.clamp(0, 100)).unwrap_or_default(),
        color.value(),
    )
}

/// Returns the number at `part` of the way from 0 to `last`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the part is clamped to 0..=1, so the result is at most `last`"
)]
pub(super) fn scaled(part: f32, last: u16) -> u16 {
    (part.clamp(0.0, 1.0) * f32::from(last)).round() as u16
}

/// Returns `number` as a saturation or value, which are at most 100.
pub(super) fn percent(number: u16) -> u8 {
    u8::try_from(number).unwrap_or(u8::MAX)
}

/// Paints the ring around the chosen color, filled with `fill`: white with a
/// dark edge, so it is seen on every color. The fill keeps the ground from
/// showing through where the ring reaches over an edge.
pub(super) fn paint_ring(
    center: Point,
    fill: Color,
    enabled: bool,
    canvas: &mut dyn Canvas,
    theme: &Theme,
) {
    let side = theme.metrics.slider_thumb;
    let place = Rect::new(center.x - side / 2.0, center.y - side / 2.0, side, side);
    paint_mark(place, side / 2.0, fill, enabled, canvas, theme);
}

/// Paints such a mark over the whole of `place`, with corners of radius `radius`.
pub(super) fn paint_mark(
    place: Rect,
    radius: f32,
    fill: Color,
    enabled: bool,
    canvas: &mut dyn Canvas,
    theme: &Theme,
) {
    let metrics = &theme.metrics;
    let line = metrics.focus_width;
    let edged = line + 2.0 * metrics.border_width;
    // The strokes are centred on the path.
    let path = place.inset(edged / 2.0, edged / 2.0);
    let radius = radius - edged / 2.0;
    let white = if enabled {
        Hsv::new(0, 0, 100).color()
    } else {
        theme.colors.text_muted
    };
    let black = Hsv::new(0, 0, 0).color();
    canvas.fill_rect(path, radius, Fill::Solid(fill));
    if !enabled {
        dim(path, radius, canvas, theme);
    }
    canvas.stroke_rect(path, radius, Stroke::solid(black, edged));
    canvas.stroke_rect(path, radius, Stroke::solid(white, line));
}

/// Dims what was painted in `rect` for a disabled field or strip.
pub(super) fn dim(rect: Rect, radius: f32, canvas: &mut dyn Canvas, theme: &Theme) {
    let veil = theme.colors.surface.with_alpha(DIMMING);
    canvas.fill_rect(rect, radius, Fill::Solid(veil));
}

/// What a [`ColorField`] looks like.
#[derive(Clone, Copy)]
struct Face {
    color: Hsv,
    enabled: bool,
}

impl Draw for Face {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let height = theme.metrics.color_field_height;
        Size::new(height, height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let radius = theme.radii.medium;
        // The colors lie along the track, so each is where a click gives it.
        let track = self.track(rect, theme);
        let width = track.width / f32::from(SIXTHS);
        let left = |sixth: u16| track.x + width * f32::from(sixth);
        let band = |canvas: &mut dyn Canvas, sixth: u16, part: Rect, radius: f32| {
            let hue = |sixth: u16| Hsv::new(sixth % SIXTHS * 60, 100, 100).color();
            let gradient = LinearGradient {
                start: Point::new(left(sixth), rect.y),
                end: Point::new(left(sixth + 1), rect.y),
                from: hue(sixth),
                to: hue(sixth + 1),
            };
            canvas.fill_rect(part, radius, Fill::Gradient(gradient));
        };
        // The bands begin below the top, where the white over them is opaque:
        // their soft edges would tint its edge and corners.
        let (top, height) = (rect.y + OVERLAP, rect.height - OVERLAP);
        let upright = |from: f32, to: f32| Rect::new(from, top, to - from, height);
        // The two bands with the round corners go first: the straight ones
        // between them cover their inner corners.
        let last = SIXTHS - 1;
        band(canvas, 0, upright(rect.x, left(1) + radius), radius);
        band(
            canvas,
            last,
            upright(left(last) - radius, rect.right()),
            radius,
        );
        for sixth in 1..last {
            let part = upright(left(sixth), left(sixth + 1) + OVERLAP);
            band(canvas, sixth, part, 0.0);
        }
        let white = Hsv::new(0, 0, 100).color();
        let fading = LinearGradient {
            start: Point::new(rect.x, track.y),
            end: Point::new(rect.x, track.bottom()),
            from: white,
            to: white.with_alpha(0),
        };
        canvas.fill_rect(rect, radius, Fill::Gradient(fading));
        if !self.enabled {
            dim(rect, radius, canvas, theme);
        }
        let across = f32::from(self.color.hue()) / f32::from(LAST_HUE);
        let down = f32::from(self.color.saturation()) / 100.0;
        let center = Point::new(
            track.x + track.width * across,
            track.y + track.height * down,
        );
        let fill = Hsv::new(self.color.hue(), self.color.saturation(), 100).color();
        paint_ring(center, fill, self.enabled, canvas, theme);
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            value: hex_of(self.color.color()),
            enabled: self.enabled,
            ..Telling::new(Kind::Picture)
        }
    }

    fn track(&self, rect: Rect, _theme: &Theme) -> Rect {
        rect.inset(END, END)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::program::{InputEvent, Key, Program};
    use crate::theme::Color;

    /// The color shown and every message.
    struct Model {
        color: Hsv,
        enabled: bool,
        once_per_press: bool,
        sent: Vec<(Hsv, Picking)>,
    }

    type Sample = Program<Model, (Hsv, Picking)>;

    // One DIP is a degree of hue, one and a half a percent of saturation.
    const WIDTH: f32 = 359.0;

    fn height() -> f32 {
        Theme::dark().metrics.color_field_height
    }

    /// The point of the field that stands for `hue` and `saturation`.
    fn point(hue: u16, saturation: u8) -> Point {
        Point::new(
            END + (WIDTH - 2.0 * END) * f32::from(hue) / 359.0,
            END + (height() - 2.0 * END) * f32::from(saturation) / 100.0,
        )
    }

    fn view(model: &Model) -> Element<(Hsv, Picking)> {
        let field = ColorField::new(model.color)
            .enabled(model.enabled)
            .on_pick(|color, picking| (color, picking));
        let field = if model.once_per_press {
            field.once_per_press()
        } else {
            field
        };
        Element::column(vec![field.into()])
    }

    fn program_of(model: Model) -> (Sample, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            model,
            |model: &mut Model, (color, picking): (Hsv, Picking)| {
                model.color = color;
                model.sent.push((color, picking));
            },
            view,
            Theme::dark(),
        );
        program.resize(Size::new(WIDTH, 400.0), &mut text);
        (program, text)
    }

    fn at(color: Hsv) -> (Sample, RecordingCanvas) {
        program_of(Model {
            color,
            enabled: true,
            once_per_press: false,
            sent: Vec::new(),
        })
    }

    fn send(sample: &mut (Sample, RecordingCanvas), events: &[InputEvent]) {
        for &event in events {
            sample.0.handle(event, &mut sample.1);
        }
    }

    /// Sends `key` to the focused field and returns what it sent.
    fn step(color: Hsv, key: Key) -> Vec<(Hsv, Picking)> {
        let mut sample = at(color);
        send(
            &mut sample,
            &[InputEvent::Key(Key::Tab), InputEvent::Key(key)],
        );
        sample.0.model().sent.clone()
    }

    /// Clicks a field `width` DIPs wide and returns the hue and saturation.
    fn click(width: f32, at_point: Point) -> (u16, u8) {
        let mut sample = at(Hsv::new(100, 50, 80));
        sample.0.resize(Size::new(width, 400.0), &mut sample.1);
        send(
            &mut sample,
            &[
                InputEvent::PointerPressed(at_point),
                InputEvent::PointerReleased(at_point),
            ],
        );
        let (color, picking) = *sample.0.model().sent.last().expect("a release");
        assert_eq!(picking, Picking::Released);
        assert_eq!(color.value(), 80);
        (color.hue(), color.saturation())
    }

    #[test]
    fn color_field_first_and_last_dip_are_the_ends_of_hue_and_saturation() {
        // The mouse tells whole pixels, the last one a pixel before the end.
        let bottom = height() - 1.0;
        // As narrow as in a group, and wider.
        for width in [260.0, 359.0, 900.0] {
            let right = width - 1.0;

            assert_eq!(click(width, Point::new(0.0, 0.0)), (0, 0), "{width}");
            assert_eq!(click(width, Point::new(right, 0.0)), (359, 0), "{width}");
            assert_eq!(click(width, Point::new(0.0, bottom)), (0, 100), "{width}");
            assert_eq!(
                click(width, Point::new(right, bottom)),
                (359, 100),
                "{width}"
            );
        }
    }

    #[test]
    fn color_field_release_outside_counts_as_the_nearest_edge() {
        let mut sample = at(Hsv::new(100, 50, 80));
        send(
            &mut sample,
            &[
                InputEvent::PointerPressed(point(100, 50)),
                InputEvent::PointerReleased(Point::new(-40.0, 900.0)),
            ],
        );

        let released = (Hsv::new(0, 100, 80), Picking::Released);
        assert_eq!(sample.0.model().sent, [released]);
    }

    #[test]
    fn color_field_drag_previews_changes_and_releases_once() {
        let mut sample = at(Hsv::new(100, 50, 80));
        send(
            &mut sample,
            &[
                InputEvent::PointerPressed(point(100, 50)),
                InputEvent::PointerMoved(point(200, 50)),
                InputEvent::PointerMoved(point(200, 50)),
                InputEvent::PointerMoved(point(100, 50)),
                InputEvent::PointerReleased(point(100, 50)),
            ],
        );

        assert_eq!(
            sample.0.model().sent,
            [
                (Hsv::new(200, 50, 80), Picking::Preview),
                (Hsv::new(100, 50, 80), Picking::Preview),
                (Hsv::new(100, 50, 80), Picking::Released),
            ]
        );
    }

    #[test]
    fn color_field_escape_while_dragging_gives_back_the_color() {
        let mut sample = at(Hsv::new(100, 50, 80));
        send(
            &mut sample,
            &[
                InputEvent::PointerPressed(point(200, 20)),
                InputEvent::Key(Key::Escape),
                InputEvent::PointerReleased(point(200, 20)),
            ],
        );

        assert_eq!(
            sample.0.model().sent,
            [
                (Hsv::new(200, 20, 80), Picking::Preview),
                (Hsv::new(100, 50, 80), Picking::Cancelled),
            ]
        );
    }

    #[test]
    fn color_field_arrows_step_by_two_and_wrap_the_hue() {
        let color = Hsv::new(100, 50, 80);
        let stepped = |hue, saturation| vec![(Hsv::new(hue, saturation, 80), Picking::Stepped)];

        assert_eq!(step(color, Key::Right), stepped(102, 50));
        assert_eq!(step(color, Key::Left), stepped(98, 50));
        assert_eq!(step(color, Key::Down), stepped(100, 52));
        assert_eq!(step(color, Key::Up), stepped(100, 48));
        assert_eq!(step(Hsv::new(359, 50, 80), Key::Right), stepped(1, 50));
        assert_eq!(step(Hsv::new(0, 50, 80), Key::Left), stepped(358, 50));
    }

    #[test]
    fn color_field_arrows_stop_at_the_ends_of_the_saturation() {
        assert_eq!(step(Hsv::new(100, 100, 80), Key::Down), []);
        assert_eq!(step(Hsv::new(100, 0, 80), Key::Up), []);
        let stepped = (Hsv::new(100, 100, 80), Picking::Stepped);
        assert_eq!(step(Hsv::new(100, 99, 80), Key::Down), [stepped]);
    }

    #[test]
    fn color_field_held_key_goes_on_unless_it_moves_once_per_press() {
        for (once_per_press, expected) in [(false, 3), (true, 1)] {
            let mut sample = program_of(Model {
                color: Hsv::new(100, 50, 80),
                enabled: true,
                once_per_press,
                sent: Vec::new(),
            });
            send(
                &mut sample,
                &[
                    InputEvent::Key(Key::Tab),
                    InputEvent::Key(Key::Right),
                    InputEvent::KeyRepeat(Key::Right),
                    InputEvent::KeyRepeat(Key::Right),
                ],
            );

            assert_eq!(sample.0.model().sent.len(), expected);
        }
    }

    #[test]
    fn color_field_disabled_takes_no_mouse_and_no_keys() {
        let mut sample = program_of(Model {
            color: Hsv::new(100, 50, 80),
            enabled: false,
            once_per_press: false,
            sent: Vec::new(),
        });
        send(
            &mut sample,
            &[
                InputEvent::PointerPressed(point(200, 20)),
                InputEvent::PointerMoved(point(210, 20)),
                InputEvent::PointerReleased(point(210, 20)),
                InputEvent::Key(Key::Tab),
                InputEvent::Key(Key::Right),
            ],
        );

        assert_eq!(sample.0.model().sent, []);
    }

    /// Paints a field of 359 DIPs on its own.
    fn painted(color: Hsv, enabled: bool) -> RecordingCanvas {
        let field: Element<()> = ColorField::new(color).enabled(enabled).into();
        let size = Size::new(WIDTH, height());
        crate::widget::test_support::render(field, size, None).1
    }

    #[test]
    fn color_field_paints_six_hues_under_white() {
        let canvas = painted(Hsv::new(0, 0, 100), true);
        let gradients: Vec<_> = (canvas.calls().iter())
            .filter_map(|call| match call {
                DrawCall::FillRect {
                    fill: Fill::Gradient(gradient),
                    ..
                } => Some(*gradient),
                _ => None,
            })
            .collect();

        assert_eq!(gradients.len(), 7);
        for hue in (0..6).map(|sixth| sixth * 60) {
            let color = Hsv::new(hue, 100, 100).color();
            assert!(gradients[..6].iter().any(|gradient| gradient.from == color));
        }
        let white = Color::from_hex(0xff_ff_ff);
        assert_eq!(gradients[6].from, white);
        assert_eq!(gradients[6].to, white.with_alpha(0));
    }

    #[test]
    fn color_field_ring_stands_where_the_pointer_is() {
        for width in [260.0, 1240.0] {
            for x in [0.0, 1.0, 40.0, width / 2.0, width - 2.0, width - 1.0] {
                let y = (height() - 1.0) * (x / width);
                let (hue, saturation) = click(width, Point::new(x, y));
                let field: Element<()> = ColorField::new(Hsv::new(hue, saturation, 100)).into();
                let size = Size::new(width, height());
                let canvas = crate::widget::test_support::render(field, size, None).1;
                let ring = canvas.calls().iter().find_map(|call| match call {
                    DrawCall::StrokeRect { rect, .. } => Some(rect.center()),
                    _ => None,
                });

                // Off by the rounding of the color, or by the pixel at an end.
                let off = ring.map(|ring| (ring.x - x).hypot(ring.y - y));
                assert!(off.is_some_and(|off| off <= 2.0), "{width} {x}: {off:?}");
            }
        }
    }

    #[test]
    fn color_field_ring_is_filled_with_the_hue_and_saturation() {
        let canvas = painted(Hsv::new(200, 70, 40), true);
        let color = Hsv::new(200, 70, 100).color();

        assert!(canvas.calls().iter().any(|call| matches!(
            call,
            DrawCall::FillRect { fill: Fill::Solid(fill), .. } if *fill == color
        )));
    }

    #[test]
    fn color_field_ring_stands_on_the_color() {
        let canvas = painted(Hsv::new(359, 100, 40), true);
        let rings: Vec<_> = (canvas.calls().iter())
            .filter_map(|call| match call {
                DrawCall::StrokeRect { rect, stroke, .. } => Some((rect.center(), stroke.color)),
                _ => None,
            })
            .collect();

        let corner = Point::new(WIDTH - END, height() - END);
        let black = Color::from_hex(0);
        let white = Color::from_hex(0xff_ff_ff);
        assert_eq!(rings, [(corner, black), (corner, white)]);
    }
}
