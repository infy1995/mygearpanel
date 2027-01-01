//! A box showing a number that can be typed over.

use std::rc::Rc;

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure};
use crate::element::{Draft, Draw, Edit, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling, whole, with_unit};
use crate::theme::{TextRole, Theme};
use crate::widget::face::OutlinedFace;

/// How many digits fit in the box unless [`NumberField::digits`] says.
const DIGITS: usize = 5;

/// A box showing a number, with an optional unit after it.
///
/// Clicking it (or moving to it with Tab) lets the user type digits over
/// the number, at most [`NumberField::digits`] of them; other characters,
/// Space included, are ignored, and Backspace on the shown number removes
/// its last digit. Enter, or moving the focus away within the window,
/// sends the typed number through [`NumberField::on_commit`]; Escape, no
/// digits left, or the window losing the focus drops it, and arrow up and
/// down send [`NumberField::on_step`]. The app decides what the typed number becomes
/// (DPI snaps it to a value the mouse takes) and shows it when it changes.
/// Beside a slider ([`Slider::with_field`](crate::widget::Slider::with_field))
/// it shows the value under the thumb while dragging. A field without
/// `on_commit`, or a disabled one, only shows its number.
pub struct NumberField<Msg> {
    face: Face,
    enabled: bool,
    once_per_press: bool,
    on_commit: Option<Rc<dyn Fn(u32) -> Option<Msg>>>,
    on_step: Option<Rc<dyn Fn(i32) -> Option<Msg>>>,
}

impl<Msg> NumberField<Msg> {
    /// Creates a field showing `value`.
    #[must_use]
    pub fn new(value: u32) -> Self {
        Self {
            face: Face {
                value,
                unit: None,
                digits: DIGITS,
                enabled: true,
                live: None,
            },
            enabled: true,
            once_per_press: false,
            on_commit: None,
            on_step: None,
        }
    }

    /// Returns the field with `unit` shown after the number.
    #[must_use]
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.face.unit = Some(unit.into());
        self
    }

    /// Returns the field wide enough for `digits` digits, taking at most
    /// that many.
    #[must_use]
    pub const fn digits(mut self, digits: usize) -> Self {
        self.face.digits = digits;
        self
    }

    /// Returns the field enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self.face.enabled = enabled;
        self
    }

    /// Returns the field stepping once per press of an arrow key, however long
    /// it is held, for a value whose every change costs the device something.
    #[must_use]
    pub const fn once_per_press(mut self) -> Self {
        self.once_per_press = true;
        self
    }

    /// Returns the field making the message for a typed number with
    /// `on_commit`; `None` sends nothing.
    #[must_use]
    pub fn on_commit(mut self, on_commit: impl Fn(u32) -> Option<Msg> + 'static) -> Self {
        self.on_commit = Some(Rc::new(on_commit));
        self
    }

    /// Returns the field making the message for arrow up (1) and down (-1)
    /// with `on_step`; `None` sends nothing.
    #[must_use]
    pub fn on_step(mut self, on_step: impl Fn(i32) -> Option<Msg> + 'static) -> Self {
        self.on_step = Some(Rc::new(on_step));
        self
    }

    /// Returns the number and the unit that the field shows.
    pub(super) fn shown(&self) -> (u32, Option<String>) {
        (self.face.value, self.face.unit.clone())
    }

    /// Returns the field showing `live(fraction)` while the slider beside
    /// it is dragged (see [`Element::share_drag`]).
    #[must_use]
    pub(crate) fn live(mut self, live: impl Fn(f32) -> u32 + 'static) -> Self {
        self.face.live = Some(Rc::new(live));
        self
    }
}

impl<Msg: 'static> From<NumberField<Msg>> for Element<Msg> {
    fn from(field: NumberField<Msg>) -> Self {
        let (value, digits) = (field.face.value, field.face.digits);
        let element = Self::leaf(field.face).key("number");
        let Some(on_commit) = field.on_commit.filter(|_| field.enabled) else {
            return element;
        };
        let on_step = field.on_step;
        let set = Rc::clone(&on_commit);
        let element = element.on_edit(value, digits, move |edit| match edit {
            Edit::Commit(value) => on_commit(value),
            Edit::Step(steps) => on_step.as_ref().and_then(|on_step| on_step(steps)),
        });
        // No more digits than can be typed.
        let most = (0..digits.clamp(1, Draft::MAX_DIGITS)).fold(0, |most, _| most * 10 + 9);
        let element = element.on_number(move |number| {
            let new = u32::try_from(whole(number, 0, most)).unwrap_or_default();
            (new != value).then(|| set(new)).flatten()
        });
        if field.once_per_press {
            element.once_per_press()
        } else {
            element
        }
    }
}

/// What a [`NumberField`] looks like.
#[derive(Clone)]
struct Face {
    value: u32,
    unit: Option<String>,
    digits: usize,
    enabled: bool,
    live: Option<Rc<dyn Fn(f32) -> u32>>,
}

impl Face {
    /// Returns the width of the unit and the gap before it.
    fn unit_width(&self, text: &mut dyn TextMeasure, theme: &Theme) -> f32 {
        self.unit.as_ref().map_or(0.0, |unit| {
            let style = theme.text_style(TextRole::Muted);
            text.measure_text(unit, &style, f32::INFINITY).width + theme.spacing.xs
        })
    }
}

impl Draw for Face {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let widest = "0".repeat(self.digits.max(1));
        let unit_width = self.unit_width(text, theme);
        box_size(&widest, unit_width, text, theme)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let shown = match (state.draft, state.drag, &self.live) {
            (Some(draft), _, _) => draft.as_str().to_owned(),
            (None, Some(fraction), Some(live)) => live(fraction).to_string(),
            _ => self.value.to_string(),
        };
        let unit_width = self.unit_width(canvas, theme);
        // In a narrower place the number stays whole and the room beside it shrinks.
        let missing = (self.measure(rect.size(), canvas, theme).width - rect.width).max(0.0);
        let inner = rect.inset(theme.metrics.control_padding - missing / 2.0, 0.0);
        let (number_area, unit_area) = inner.split_left(inner.width - unit_width);
        let is_typed = state.draft.is_some();
        paint_box(rect, canvas, theme, state, (self.enabled, is_typed));
        paint_typed(
            rect,
            number_area,
            &shown,
            canvas,
            theme,
            state,
            self.enabled,
        );
        if let Some(unit) = &self.unit {
            let (_, unit_rect) = unit_area.split_left(theme.spacing.xs);
            canvas.text(unit, unit_rect, &theme.text_style(TextRole::Muted));
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        let number = self.value.to_string();
        Telling {
            value: match &self.unit {
                Some(unit) => with_unit(&number, unit),
                None => number,
            },
            enabled: self.enabled,
            ..Telling::new(Kind::Number)
        }
    }
}

/// Returns the size of a box for typing: as wide as `widest` and what
/// follows it (`after`).
pub(super) fn box_size(
    widest: &str,
    after: f32,
    text: &mut dyn TextMeasure,
    theme: &Theme,
) -> Size {
    let style = theme.text_style(TextRole::Body);
    let width = text.measure_text(widest, &style, f32::INFINITY).width;
    Size::new(
        width + after + 2.0 * theme.metrics.control_padding,
        theme.metrics.control_height,
    )
}

/// Paints the box of a field that can be typed into: its background and border, which
/// stands out while the field `is_typed` into.
pub(super) fn paint_box(
    rect: Rect,
    canvas: &mut dyn Canvas,
    theme: &Theme,
    state: State,
    (enabled, is_typed): (bool, bool),
) {
    let face = OutlinedFace::new(enabled, state, theme);
    let face = if is_typed {
        face.outline(theme.colors.accent)
    } else {
        face
    };
    face.paint(rect, theme.radii.medium, canvas, theme);
}

/// Paints `shown` at the end of `area` inside the box at `rect`, with the
/// caret after it while it is typed.
pub(super) fn paint_typed(
    rect: Rect,
    area: Rect,
    shown: &str,
    canvas: &mut dyn Canvas,
    theme: &Theme,
    state: State,
    enabled: bool,
) {
    let metrics = &theme.metrics;
    let mut style = theme.text_style(TextRole::Body);
    if !enabled {
        style.color = theme.colors.text_muted;
    }
    canvas.text(shown, area, &style.aligned(TextAlign::End));
    if state.draft.is_some() {
        // The caret, after the last typed digit.
        let caret = Rect::new(
            area.right(),
            rect.y + metrics.control_padding / 2.0,
            metrics.border_width,
            rect.height - metrics.control_padding,
        );
        canvas.fill_rect(caret, 0.0, Fill::Solid(theme.colors.text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, FontWeight, RecordingCanvas};
    use crate::geometry::Point;
    use crate::program::{InputEvent, Key, Program};
    use crate::theme::Color;
    use crate::widget::test_support::{Look, Touch, assert_looks, look, measure, render};

    /// A model with a number that snaps typed values to multiples of 50
    /// within 100..=1000, the way the mouse page snaps DPI.
    fn snap(value: u32) -> u32 {
        (value.clamp(100, 1000) + 25) / 50 * 50
    }

    fn field(value: u32) -> NumberField<u32> {
        NumberField::new(value)
            .unit("DPI")
            .on_commit(move |typed| Some(snap(typed)).filter(|&new| new != value))
            .on_step(move |steps| {
                let new = snap(value.saturating_add_signed(steps * 50));
                (new != value).then_some(new)
            })
    }

    fn program(value: u32) -> (Program<u32, u32>, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            value,
            |model: &mut u32, value: u32| *model = value,
            |model: &u32| field(*model).into(),
            Theme::dark(),
        );
        program.resize(Size::new(120.0, 32.0), &mut text);
        (program, text)
    }

    fn type_text(program: &mut Program<u32, u32>, text: &mut RecordingCanvas, typed: &str) {
        for character in typed.chars() {
            program.handle(InputEvent::Text(character), text);
        }
    }

    fn click(program: &mut Program<u32, u32>, text: &mut RecordingCanvas, point: Point) {
        program.handle(InputEvent::PointerPressed(point), text);
        program.handle(InputEvent::PointerReleased(point), text);
    }

    fn shown(program: &Program<u32, u32>) -> Vec<String> {
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        canvas.texts().into_iter().map(str::to_owned).collect()
    }

    #[test]
    fn number_field_in_a_narrow_place_keeps_its_digits_whole() {
        let theme = Theme::dark();
        let field = || NumberField::<u32>::new(255).digits(3);
        let natural = measure(&field().into()).width;
        let place = Size::new(natural - 8.0, 32.0);

        let (_, canvas) = render(field(), place, None);

        let digits = natural - 2.0 * theme.metrics.control_padding;
        let mut calls = canvas.calls().iter();
        let number = calls.find_map(|call| match call {
            DrawCall::Text { rect, .. } => Some(*rect),
            _ => None,
        });
        assert_eq!(number, Some(Rect::new(10.0, 0.0, digits, 32.0)));
    }

    #[test]
    fn number_field_shows_value_and_unit() {
        let (_, canvas) = render(field(800), Size::new(120.0, 32.0), None);

        assert_eq!(canvas.texts(), vec!["800", "DPI"]);
    }

    #[test]
    fn number_field_is_as_wide_as_its_digits_and_unit() {
        let theme = Theme::dark();
        let plain: Element<u32> = NumberField::new(1).digits(4).into();

        let size = measure(&plain);

        // RecordingCanvas: 7 DIPs per character.
        assert_eq!(
            size,
            Size::new(
                28.0 + 2.0 * theme.metrics.control_padding,
                theme.metrics.control_height
            )
        );
    }

    #[test]
    fn number_field_typed_digits_snap_on_enter() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));

        type_text(&mut program, &mut text, "1x2a3");
        let while_typing = shown(&program);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(while_typing, vec!["123", "DPI"]);
        assert_eq!(*program.model(), 100);
        assert_eq!(shown(&program), vec!["100", "DPI"]);
    }

    #[test]
    fn number_field_out_of_range_snaps_to_the_ends() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));

        type_text(&mut program, &mut text, "99999");
        program.handle(InputEvent::Key(Key::Activate), &mut text);
        let high = *program.model();
        type_text(&mut program, &mut text, "7");
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(high, 1000);
        assert_eq!(*program.model(), 100);
    }

    #[test]
    fn number_field_without_digits_sends_nothing() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));

        for _ in 0..3 {
            program.handle(InputEvent::Key(Key::Backspace), &mut text);
        }
        let emptied = shown(&program);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(emptied, vec!["", "DPI"]);
        assert_eq!(*program.model(), 800);
        assert_eq!(shown(&program), vec!["800", "DPI"]);
    }

    #[test]
    fn number_field_takes_at_most_its_digits() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));

        type_text(&mut program, &mut text, "1234567");

        assert_eq!(shown(&program), vec!["12345", "DPI"]);
    }

    #[test]
    fn number_field_backspace_on_the_shown_value_removes_its_last_digit() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));

        program.handle(InputEvent::Key(Key::Backspace), &mut text);
        let after_backspace = shown(&program);
        type_text(&mut program, &mut text, "5");
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(after_backspace, vec!["80", "DPI"]);
        assert_eq!(*program.model(), 800);
        assert_eq!(shown(&program), vec!["800", "DPI"]);
    }

    #[test]
    fn number_field_ignores_space() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));
        type_text(&mut program, &mut text, "3 0");

        let repaint = program.handle(InputEvent::Key(Key::Space), &mut text);

        assert!(!repaint);
        assert_eq!(*program.model(), 800);
        assert_eq!(shown(&program), vec!["30", "DPI"]);
    }

    #[test]
    fn number_field_window_losing_focus_drops_typed_digits() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));
        type_text(&mut program, &mut text, "300");

        program.handle(InputEvent::FocusLost, &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(*program.model(), 800);
        assert_eq!(shown(&program), vec!["800", "DPI"]);
    }

    /// Types a digit into the second of two fields, adds a banner field
    /// above both, then presses Enter. Returns the name and value of every
    /// committed field.
    fn committed_after_a_field_came_above(keyed: bool) -> Vec<(u8, u32)> {
        let log = Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = Rc::clone(&log);
        let mut program = Program::new(
            false,
            move |banner: &mut bool, change: Option<(u8, u32)>| match change {
                Some(change) => sink.borrow_mut().push(change),
                None => *banner = true,
            },
            move |banner: &bool| {
                let field = |name: u8| -> Element<Option<(u8, u32)>> {
                    let field = Element::from(
                        NumberField::new(800).on_commit(move |value| Some(Some((name, value)))),
                    );
                    if keyed { field.key(name) } else { field }
                };
                let mut rows = Vec::new();
                if *banner {
                    rows.push(field(0).height(crate::Length::Fixed(48.0)));
                }
                rows.extend([field(1), field(2)]);
                Element::column(rows)
            },
            Theme::dark(),
        );
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(120.0, 300.0), &mut text);
        // The second field, below the first (each is 32 high).
        let second = Point::new(10.0, 48.0);
        program.handle(InputEvent::PointerPressed(second), &mut text);
        program.handle(InputEvent::PointerReleased(second), &mut text);
        program.handle(InputEvent::Text('5'), &mut text);

        program.dispatch(None, &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        log.take()
    }

    #[test]
    fn number_field_draft_moves_with_its_field() {
        assert_eq!(committed_after_a_field_came_above(true), vec![(2, 5)]);
    }

    #[test]
    fn number_field_draft_is_dropped_when_fields_cannot_be_told_apart() {
        assert_eq!(committed_after_a_field_came_above(false), Vec::new());
    }

    #[test]
    fn number_field_backspace_removes_the_last_digit() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));

        type_text(&mut program, &mut text, "6017");
        program.handle(InputEvent::Key(Key::Backspace), &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(*program.model(), 600);
    }

    #[test]
    fn number_field_escape_drops_typed_digits() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));

        type_text(&mut program, &mut text, "45");
        program.handle(InputEvent::Key(Key::Escape), &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(*program.model(), 800);
        assert_eq!(shown(&program), vec!["800", "DPI"]);
    }

    #[test]
    fn number_field_commits_when_the_focus_moves_away() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));
        type_text(&mut program, &mut text, "640");

        program.handle(InputEvent::Key(Key::Tab), &mut text);

        assert_eq!(*program.model(), 650);
    }

    #[test]
    fn number_field_commits_when_the_mouse_presses_elsewhere() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));
        type_text(&mut program, &mut text, "300");

        click(&mut program, &mut text, Point::new(110.0, 100.0));

        assert_eq!(*program.model(), 300);
    }

    #[test]
    fn number_field_arrows_step_from_the_value_shown() {
        let (mut program, mut text) = program(800);
        click(&mut program, &mut text, Point::new(10.0, 16.0));

        program.handle(InputEvent::Key(Key::Up), &mut text);
        program.handle(InputEvent::Key(Key::Up), &mut text);
        type_text(&mut program, &mut text, "1");
        program.handle(InputEvent::Key(Key::Down), &mut text);

        assert_eq!(*program.model(), 850);
    }

    #[test]
    fn number_field_follows_a_held_arrow_unless_it_steps_once_per_press() {
        for (once, expected) in [(false, 950), (true, 850)] {
            let mut text = RecordingCanvas::new();
            let view = move |model: &u32| {
                let field = field(*model);
                if once { field.once_per_press() } else { field }.into()
            };
            let update = |model: &mut u32, value| *model = value;
            let mut program = Program::new(800, update, view, Theme::dark());
            program.resize(Size::new(120.0, 32.0), &mut text);
            click(&mut program, &mut text, Point::new(10.0, 16.0));

            program.handle(InputEvent::Key(Key::Up), &mut text);
            program.handle(InputEvent::KeyRepeat(Key::Up), &mut text);
            program.handle(InputEvent::KeyRepeat(Key::Up), &mut text);
            assert_eq!(*program.model(), expected);

            // A held Backspace still removes digit after digit.
            type_text(&mut program, &mut text, "1234");
            program.handle(InputEvent::Key(Key::Backspace), &mut text);
            program.handle(InputEvent::KeyRepeat(Key::Backspace), &mut text);
            program.handle(InputEvent::KeyRepeat(Key::Backspace), &mut text);
            assert_eq!(shown(&program)[0], "1");
        }
    }

    #[test]
    fn number_field_without_focus_ignores_typing() {
        let (mut program, mut text) = program(800);

        let repaint = program.handle(InputEvent::Text('5'), &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert!(!repaint);
        assert_eq!(*program.model(), 800);
    }

    #[test]
    fn number_field_looks_different_in_every_state() {
        let colors = Theme::dark().colors;
        let size = Size::new(120.0, 32.0);
        let plain = || NumberField::new(800).on_commit(Some);
        let expected = |fill: Option<Color>, outline, text| Look {
            fills: fill.into_iter().collect(),
            outlines: vec![(outline, 1.0)],
            texts: vec![(text, FontWeight::Regular)],
        };
        let outline = colors.control_outline;

        assert_looks(&[
            (
                "rest",
                look(plain(), size, Touch::No),
                expected(None, outline, colors.text),
            ),
            (
                "hovered",
                look(plain(), size, Touch::Hovered),
                expected(Some(colors.control_hover), outline, colors.text),
            ),
            (
                "pressed",
                look(plain(), size, Touch::Pressed),
                expected(Some(colors.control_pressed), outline, colors.text),
            ),
            (
                "disabled",
                look(plain().enabled(false), size, Touch::No),
                expected(None, colors.line, colors.text_muted),
            ),
        ]);
    }

    #[test]
    fn number_field_has_a_bright_outline_while_it_is_typed_into() {
        let accent = Theme::dark().colors.accent;
        let (mut program, mut text) = program(800);
        let has_bright_outline = |program: &Program<u32, u32>| {
            let mut canvas = RecordingCanvas::new();
            program.paint(&mut canvas);
            canvas.calls().iter().any(
                |call| matches!(call, DrawCall::StrokeRect { stroke, .. } if stroke.color == accent),
            )
        };
        click(&mut program, &mut text, Point::new(10.0, 16.0));
        assert!(!has_bright_outline(&program));

        type_text(&mut program, &mut text, "4");

        assert!(has_bright_outline(&program));
    }

    #[test]
    fn number_field_disabled_takes_no_focus() {
        let (element, _) = render(field(800).enabled(false), Size::new(120.0, 32.0), None);

        assert_eq!(element.clickable_ids(), Vec::new());
    }
}
