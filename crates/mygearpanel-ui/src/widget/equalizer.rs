//! Vertical sliders side by side, one for each band of an equalizer.

use std::rc::Rc;

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure};
use crate::element::{Adjust, Align, Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Range, Telling, whole};
use crate::theme::{Space, TextRole, Theme};
use crate::widget::Label;
use crate::widget::slider::thumb_color;

/// How many steps Page Up and Page Down move a band.
const PAGE_STEPS: i32 = 6;

/// Vertical sliders from `-limit` to `limit` with a line at zero, one for
/// each band.
///
/// Above a slider is its value, below it the name of the band. Clicking or
/// dragging picks the step under the mouse; the arrow keys move by one step,
/// Page Up and Page Down by six, Home and End jump to the ends. A value
/// between two steps is shown as it is and moves to the next step. The value
/// follows the mouse while dragging, but the message is sent once, when the
/// button is released. A disabled equalizer ([`Equalizer::enabled`]) is muted
/// and sends nothing.
///
/// It takes the full width of its parent; the bands share it.
pub struct Equalizer<Msg> {
    scale: Scale,
    /// See [`Equalizer::per_decibel`].
    per_decibel: i32,
    text: Rc<dyn Fn(i32) -> String>,
    enabled: bool,
    bands: Vec<Band<Msg>>,
    /// See [`Equalizer::told`].
    told: Option<Told>,
}

/// How a screen reader is told a band and its value.
type Told = (Box<dyn Fn(&str) -> String>, Rc<dyn Fn(i32) -> String>);

/// One band of an [`Equalizer`].
struct Band<Msg> {
    name: String,
    value: i32,
    on_change: Rc<dyn Fn(i32) -> Msg>,
}

impl<Msg> Equalizer<Msg> {
    /// Creates an equalizer without bands, for values from `-limit` to
    /// `limit` in steps of `step` (both at least one). `text` writes a value.
    pub fn new(limit: i32, step: i32, text: impl Fn(i32) -> String + 'static) -> Self {
        Self {
            scale: Scale {
                limit: limit.max(1),
                step: step.max(1),
            },
            per_decibel: 1,
            text: Rc::new(text),
            enabled: true,
            bands: Vec::new(),
            told: None,
        }
    }

    /// Returns the equalizer with one more band on the right, called `name`
    /// and set to `value`. `on_change` makes the message for a new value.
    #[must_use]
    pub fn band(
        mut self,
        name: impl Into<String>,
        value: i32,
        on_change: impl Fn(i32) -> Msg + 'static,
    ) -> Self {
        self.bands.push(Band {
            name: name.into(),
            value,
            on_change: Rc::new(on_change),
        });
        self
    }

    /// Returns the equalizer with values of which `count` (at least one, the default) make a
    /// decibel: 10 for tenths. A screen reader gets its range in decibels.
    #[must_use]
    pub const fn per_decibel(mut self, count: i32) -> Self {
        self.per_decibel = if count < 1 { 1 } else { count };
        self
    }

    /// Returns the equalizer with the words that a screen reader gets where the page has
    /// short ones: `band` for the name of a band, such as "32 Hz", and `value` for its
    /// value, such as "+3 dB".
    #[must_use]
    pub fn told(
        mut self,
        band: impl Fn(&str) -> String + 'static,
        value: impl Fn(i32) -> String + 'static,
    ) -> Self {
        self.told = Some((Box::new(band), Rc::new(value)));
        self
    }

    /// Returns the equalizer enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl<Msg: 'static> From<Equalizer<Msg>> for Element<Msg> {
    fn from(equalizer: Equalizer<Msg>) -> Self {
        let Equalizer {
            scale,
            per_decibel,
            text,
            enabled,
            bands,
            told,
        } = equalizer;
        // Built like a band, so its numbers are level with the tracks.
        let ends = column(
            caption(""),
            Self::leaf(Ends {
                scale,
                text: Rc::clone(&text),
            }),
            caption(""),
        );
        let bands = bands.into_iter().enumerate().map(|(index, band)| {
            let value = Value {
                current: band.value,
                scale,
                text: Rc::clone(&text),
                enabled,
            };
            let (name, told_text) = match &told {
                Some((name, value)) => (name(&band.name), Rc::clone(value)),
                None => (band.name.clone(), Rc::clone(&text)),
            };
            let slider = Track {
                name,
                text: told_text,
                value: band.value,
                scale,
                per_decibel,
                enabled,
            };
            let mut slider = Self::leaf(slider).key("band").width(Length::Fill);
            if enabled {
                let (current, on_change) = (band.value, band.on_change);
                let set = Rc::clone(&on_change);
                slider = slider.on_number(move |decibels| {
                    let value = decibels * f64::from(per_decibel);
                    let new = scale.nearest(value);
                    let is_now = whole(value, -scale.limit, scale.limit) == current;
                    (!is_now && new != current).then(|| set(new))
                });
                slider = slider.on_adjust(move |adjust| {
                    let new = scale.adjust(current, adjust);
                    (new != current).then(|| on_change(new))
                });
            }
            let value = Self::leaf(value).width(Length::Fill);
            column(value, slider, caption(&band.name))
                .share_drag()
                .key(index.to_string())
                .width(Length::Fill)
        });
        Self::row(std::iter::once(ends).chain(bands).collect())
            .align(Align::Start)
            .width(Length::Fill)
    }
}

/// Returns the three parts of a band one below the other.
fn column<Msg>(top: Element<Msg>, middle: Element<Msg>, bottom: Element<Msg>) -> Element<Msg> {
    Element::column(vec![top, middle, bottom]).spacing(Space::Xs)
}

/// Returns the name below a slider, which the slider says itself.
fn caption<Msg>(text: &str) -> Element<Msg> {
    Element::from(
        Label::new(text)
            .role(TextRole::Caption)
            .align(TextAlign::Center)
            .untold(),
    )
    .width(Length::Fill)
}

/// The values a band can take, and how to move between them.
#[derive(Debug, Clone, Copy)]
struct Scale {
    limit: i32,
    step: i32,
}

impl Scale {
    /// Returns the step nearest to `fraction` of the way from the lowest to
    /// the highest value.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the fraction is clamped to 0..=1, so the result fits"
    )]
    fn at_fraction(self, fraction: f32) -> i32 {
        let fraction = if fraction.is_nan() { 0.5 } else { fraction };
        let from_middle = f64::from(fraction.clamp(0.0, 1.0)) * 2.0 - 1.0;
        let steps = from_middle * f64::from(self.limit) / f64::from(self.step);
        self.clamp((steps.round() as i32).saturating_mul(self.step))
    }

    /// Returns how far `value` is from the lowest to the highest value, from
    /// 0.0 to 1.0.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a fraction of a pixel is enough"
    )]
    fn fraction_of(self, value: i32) -> f32 {
        let limit = f64::from(self.limit);
        ((f64::from(self.clamp(value)) + limit) / (2.0 * limit)) as f32
    }

    /// Returns the step nearest to `value`, or the end that it reaches.
    fn nearest(self, value: f64) -> i32 {
        if value.abs() >= f64::from(self.limit) {
            return whole(value, -self.limit, self.limit);
        }
        let steps = whole(value / f64::from(self.step), -self.limit, self.limit);
        self.clamp(steps.saturating_mul(self.step))
    }

    fn clamp(self, value: i32) -> i32 {
        value.clamp(-self.limit, self.limit)
    }

    /// Returns `value` moved by `steps`; one between two steps goes to the
    /// next one first.
    fn moved(self, value: i32, steps: i32) -> i32 {
        let below = value.div_euclid(self.step);
        let is_between = value.rem_euclid(self.step) != 0;
        let from = below.saturating_add(i32::from(is_between && steps < 0));
        self.clamp(from.saturating_add(steps).saturating_mul(self.step))
    }

    /// Returns the value after `adjust`, starting from `value`.
    fn adjust(self, value: i32, adjust: Adjust) -> i32 {
        match adjust {
            Adjust::To(fraction) => self.at_fraction(fraction),
            Adjust::Step(steps) => self.moved(value, steps),
            Adjust::Page(pages) => self.moved(value, pages.saturating_mul(PAGE_STEPS)),
            Adjust::First => -self.limit,
            Adjust::Last => self.limit,
        }
    }

    /// Returns the value to show: the one under the mouse while dragging.
    fn shown(self, value: i32, state: State) -> i32 {
        state
            .drag
            .map_or(value, |fraction| self.at_fraction(fraction))
    }
}

/// The value above a band.
struct Value {
    current: i32,
    scale: Scale,
    text: Rc<dyn Fn(i32) -> String>,
    enabled: bool,
}

impl Draw for Value {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let style = theme.text_style(TextRole::Caption);
        text.measure_text(&(self.text)(self.current), &style, f32::INFINITY)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let value = self.scale.shown(self.current, state);
        let mut style = theme
            .text_style(TextRole::Caption)
            .aligned(TextAlign::Center);
        if self.enabled && value != 0 {
            style.color = theme.colors.text;
        }
        canvas.text(&(self.text)(value), rect, &style);
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        // The slider below says it.
        Telling::nothing()
    }
}

/// The highest value, zero and the lowest one, left of the bands.
struct Ends {
    scale: Scale,
    text: Rc<dyn Fn(i32) -> String>,
}

impl Ends {
    const fn values(&self) -> [i32; 3] {
        [self.scale.limit, 0, -self.scale.limit]
    }
}

impl Draw for Ends {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let style = theme.text_style(TextRole::Caption);
        let width = self
            .values()
            .map(|value| text.measure_text(&(self.text)(value), &style, f32::INFINITY))
            .iter()
            .fold(0.0, |width: f32, size| width.max(size.width));
        Size::new(width, theme.metrics.equalizer_height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let style = theme.text_style(TextRole::Caption);
        let track = track_of(rect, theme);
        for value in self.values() {
            let text = (self.text)(value);
            let height = canvas.measure_text(&text, &style, rect.width).height;
            let center = height_at(track, self.scale.fraction_of(value));
            let line = Rect::new(rect.x, center - height / 2.0, rect.width, height);
            canvas.text(&text, line, &style);
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        // The range of every slider says it.
        Telling::nothing()
    }
}

/// The slider of a band.
struct Track {
    name: String,
    text: Rc<dyn Fn(i32) -> String>,
    value: i32,
    scale: Scale,
    /// See [`Equalizer::per_decibel`].
    per_decibel: i32,
    enabled: bool,
}

impl Draw for Track {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        Size::new(theme.metrics.slider_thumb, theme.metrics.equalizer_height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let metrics = &theme.metrics;
        let value = self.scale.shown(self.value, state);
        let track = track_of(rect, theme);
        let zero = height_at(track, self.scale.fraction_of(0));
        let center = height_at(track, self.scale.fraction_of(value));
        let middle = rect.x + rect.width / 2.0;

        // Every band draws its part of the line at zero.
        let line = Rect::new(
            rect.x,
            zero - metrics.border_width / 2.0,
            rect.width,
            metrics.border_width,
        );
        canvas.fill_rect(line, 0.0, Fill::Solid(colors.track));
        let bar = |top: f32, bottom: f32| {
            Rect::new(
                middle - metrics.slider_track / 2.0,
                top,
                metrics.slider_track,
                bottom - top,
            )
        };
        let radius = theme.radii.full.min(metrics.slider_track / 2.0);
        canvas.fill_rect(
            bar(rect.y, rect.bottom()),
            radius,
            Fill::Solid(colors.track),
        );
        let color = thumb_color(self.enabled, colors, state);
        if value != 0 {
            let fill = if self.enabled {
                colors.accent
            } else {
                colors.mark_quiet
            };
            canvas.fill_rect(
                bar(zero.min(center), zero.max(center)),
                0.0,
                Fill::Solid(fill),
            );
        }
        let diameter = metrics.slider_thumb;
        let thumb = Rect::new(
            middle - diameter / 2.0,
            center - diameter / 2.0,
            diameter,
            diameter,
        );
        canvas.fill_rect(thumb, diameter / 2.0, Fill::Solid(color));
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        let decibels = |value: i32| f64::from(value) / f64::from(self.per_decibel);
        Telling {
            name: self.name.clone(),
            value: (self.text)(self.value),
            range: Some(Range {
                value: decibels(self.scale.clamp(self.value)),
                min: decibels(-self.scale.limit),
                max: decibels(self.scale.limit),
                step: decibels(self.scale.step),
            }),
            enabled: self.enabled,
            ..Telling::new(Kind::Slider)
        }
    }

    fn track(&self, rect: Rect, theme: &Theme) -> Rect {
        track_of(rect, theme)
    }

    fn is_vertical(&self) -> bool {
        true
    }
}

/// Returns where the center of the thumb can be, so the thumb stays inside
/// `rect`.
fn track_of(rect: Rect, theme: &Theme) -> Rect {
    rect.inset(0.0, theme.metrics.slider_thumb / 2.0)
}

/// Returns the height of `fraction` of the way up `track`.
fn height_at(track: Rect, fraction: f32) -> f32 {
    track.bottom() - track.height * fraction
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::geometry::Point;
    use crate::program::{InputEvent, Key, Program};
    use crate::widget::test_support::{adjust_at, adjust_by, render};

    const SIZE: Size = Size::new(240.0, 200.0);

    fn one_band(value: i32) -> Equalizer<i32> {
        Equalizer::new(90, 5, |value| value.to_string()).band("125", value, |value| value)
    }

    /// Returns the area of the only slider.
    fn slider_rect(element: &Element<i32>) -> Rect {
        let id = element.clickable_ids()[0];
        element.find(id).unwrap().rect()
    }

    fn thumb(canvas: &RecordingCanvas) -> Rect {
        let mut rects = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect { rect, .. } => Some(*rect),
            _ => None,
        });
        rects.next_back().expect("a thumb is painted")
    }

    #[test]
    fn equalizer_top_is_the_highest_value_and_middle_is_zero() {
        let (element, _) = render(one_band(20), SIZE, None);
        let rect = slider_rect(&element);
        let x = rect.center().x;

        assert_eq!(adjust_at(&element, Point::new(x, rect.y + 1.0)), Some(90));
        assert_eq!(adjust_at(&element, rect.center()), Some(0));
        let bottom = Point::new(x, rect.bottom() - 1.0);
        assert_eq!(adjust_at(&element, bottom), Some(-90));
    }

    #[test]
    fn equalizer_mouse_picks_the_nearest_step() {
        let (element, _) = render(one_band(0), SIZE, None);
        let rect = slider_rect(&element);

        // The track is 118 DIPs long: a step is about 3.3 DIPs.
        for (up, value) in [(2.0, 5), (5.0, 10), (10.0, 15), (-10.0, -15), (-40.0, -60)] {
            let at = Point::new(rect.center().x, rect.center().y - up);

            assert_eq!(adjust_at(&element, at), Some(value), "{up} up");
        }
    }

    #[test]
    fn equalizer_keys_move_by_steps_and_stay_in_range() {
        let (element, _) = render(one_band(0), SIZE, None);
        let (high, _) = render(one_band(90), SIZE, None);

        assert_eq!(adjust_by(&element, Adjust::Step(1)), Some(5));
        assert_eq!(adjust_by(&element, Adjust::Step(-1)), Some(-5));
        assert_eq!(adjust_by(&element, Adjust::Page(1)), Some(30));
        assert_eq!(adjust_by(&element, Adjust::First), Some(-90));
        assert_eq!(adjust_by(&element, Adjust::Page(i32::MAX)), Some(90));
        assert_eq!(adjust_by(&high, Adjust::Step(1)), None);
        assert_eq!(adjust_by(&element, Adjust::To(f32::NAN)), None);
    }

    #[test]
    fn equalizer_value_between_steps_goes_to_the_next_step() {
        let (element, _) = render(one_band(-11), SIZE, None);

        assert_eq!(adjust_by(&element, Adjust::Step(1)), Some(-10));
        assert_eq!(adjust_by(&element, Adjust::Step(-1)), Some(-15));
    }

    #[test]
    fn equalizer_shows_name_value_and_the_ends() {
        let (_, canvas) = render(one_band(-11), SIZE, None);

        let texts = canvas.texts();

        for text in ["90", "0", "-90", "-11", "125"] {
            assert!(texts.contains(&text), "{text} in {texts:?}");
        }
    }

    #[test]
    fn equalizer_disabled_is_muted_and_sends_nothing() {
        let colors = Theme::dark().colors;

        let (element, canvas) = render(one_band(40).enabled(false), SIZE, None);

        assert_eq!(element.clickable_ids(), Vec::new());
        let fills = canvas.fill_colors();
        // The bar from zero and the thumb.
        let muted = fills.iter().filter(|&&color| color == colors.mark_quiet);
        assert_eq!(muted.count(), 2, "{fills:?}");
        assert!(!fills.contains(&colors.accent) && !fills.contains(&colors.text_muted));
    }

    #[test]
    fn equalizer_drag_shows_the_value_and_sends_it_once_on_release() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            Vec::new(),
            |sent: &mut Vec<i32>, value| sent.push(value),
            |_: &Vec<i32>| one_band(0).into(),
            Theme::dark(),
        );
        program.resize(SIZE, &mut text);
        let rect = slider_rect(program.root());
        let top = Point::new(rect.center().x, rect.y + 1.0);

        program.handle(InputEvent::PointerPressed(rect.center()), &mut text);
        // The mouse may leave the slider sideways.
        let away = Point::new(top.x + 60.0, top.y);
        program.handle(InputEvent::PointerMoved(away), &mut text);
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);

        assert_eq!(
            canvas.texts().iter().filter(|text| **text == "90").count(),
            2
        );
        assert_eq!(program.model(), &Vec::<i32>::new());
        program.handle(InputEvent::PointerReleased(away), &mut text);
        assert_eq!(program.model(), &[90]);
    }

    /// Shows a band below a row that gets one more button when the model
    /// has a value, like the presets of a headset.
    fn with_buttons(model: &[i32]) -> Element<i32> {
        let button = |name: &str| Element::from(Label::new(name)).key(name).on_click(0);
        let mut buttons = vec![button("Bass")];
        if !model.is_empty() {
            buttons.push(button("Custom"));
        }
        Element::column(vec![Element::row(buttons), one_band(0).into()])
    }

    fn program_with_buttons(text: &mut RecordingCanvas) -> Program<Vec<i32>, i32> {
        let update = |sent: &mut Vec<i32>, value| sent.push(value);
        let mut program = Program::new(
            Vec::new(),
            update,
            |sent: &Vec<i32>| with_buttons(sent),
            Theme::dark(),
        );
        program.resize(SIZE, text);
        program
    }

    #[test]
    fn equalizer_drag_goes_on_when_a_button_appears_before_it() {
        let mut text = RecordingCanvas::new();
        let mut program = program_with_buttons(&mut text);
        let id = *program.root().clickable_ids().last().unwrap();
        let rect = program.root().find(id).unwrap().rect();
        program.handle(InputEvent::PointerPressed(rect.center()), &mut text);

        program.dispatch(1, &mut text);
        let top = Point::new(rect.center().x, rect.y);
        program.handle(InputEvent::PointerMoved(top), &mut text);
        program.handle(InputEvent::PointerReleased(top), &mut text);

        assert_eq!(program.model(), &[1, 90]);
    }

    #[test]
    fn equalizer_keeps_the_focus_when_a_button_appears_before_it() {
        let mut text = RecordingCanvas::new();
        let mut program = program_with_buttons(&mut text);
        program.handle(InputEvent::Key(Key::BackTab), &mut text);

        program.handle(InputEvent::Key(Key::Up), &mut text);
        program.handle(InputEvent::Key(Key::Down), &mut text);

        assert_eq!(program.model(), &[5, -5]);
    }

    #[test]
    fn equalizer_keeps_focus_when_two_bands_share_the_same_name() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            [0_i32, 0],
            |bands: &mut [i32; 2], (index, value)| bands[index] = value,
            |bands: &[i32; 2]| {
                Equalizer::new(90, 5, |value| value.to_string())
                    .band("10k", bands[0], |value| (0, value))
                    .band("10k", bands[1], |value| (1, value))
                    .into()
            },
            Theme::dark(),
        );
        program.resize(SIZE, &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);

        program.handle(InputEvent::Key(Key::Up), &mut text);
        program.handle(InputEvent::Key(Key::Up), &mut text);

        assert_eq!(program.model(), &[0, 10]);
    }

    #[test]
    fn equalizer_drag_follows_the_page_when_the_wheel_scrolls_it() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            Vec::new(),
            |sent: &mut Vec<i32>, value| sent.push(value),
            |_: &Vec<i32>| one_band(0).into(),
            Theme::dark(),
        );
        program.resize(Size::new(240.0, 120.0), &mut text);
        let start = slider_rect(program.root()).center();
        program.handle(InputEvent::PointerPressed(start), &mut text);

        program.handle(InputEvent::Wheel { notches: -1.0 }, &mut text);
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        program.handle(InputEvent::PointerReleased(start), &mut text);

        let [sent] = program.model().as_slice() else {
            panic!("one value is sent: {:?}", program.model());
        };
        assert!(canvas.texts().contains(&sent.to_string().as_str()));
    }

    #[test]
    fn equalizer_thumb_stays_inside_the_slider() {
        for value in [-90, 0, 90] {
            let (element, canvas) = render(one_band(value), SIZE, None);
            let rect = slider_rect(&element);

            let thumb = thumb(&canvas);

            assert!(thumb.y >= rect.y && thumb.bottom() <= rect.bottom());
        }
    }

    #[test]
    fn equalizer_has_a_thin_track() {
        let (element, canvas) = render(one_band(40), SIZE, None);
        let slider = slider_rect(&element);

        let bars = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect { rect, .. } => {
                (rect.height > slider.height / 4.0).then_some(rect.width)
            }
            _ => None,
        });

        assert_eq!(bars.collect::<Vec<_>>(), [4.0], "from end to end");
    }
}
