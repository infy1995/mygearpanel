//! A box for a short text, such as what to search for.

use crate::canvas::{Canvas, Fill, TextMeasure};
use crate::element::{Draw, Element, Length, State, Typing};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{Glyph, Space, TextRole, Theme};
use crate::widget::HelpButton;
use crate::widget::number_field::paint_box;

/// The least width of a field, in DIPs.
const MIN_WIDTH: f32 = 120.0;

/// A box for a short text that works while it is typed.
///
/// The app keeps the text and gets every change of it as [`Typing`], so what
/// the text is for can follow each letter. While the box is empty it shows a
/// hint. Escape empties it, and leaves it once it is empty; a cross at its end
/// does the same with the mouse. Letters always go to the end: nothing can be
/// selected or pasted. A long text shows its end.
pub struct TextField<Msg> {
    face: Face,
    on_type: Box<dyn Fn(Typing) -> Msg>,
    /// See [`TextField::clear_named`].
    clear_name: String,
}

impl<Msg> TextField<Msg> {
    /// Creates a field with `text`, or with `hint` while that is empty. `on_type`
    /// makes the message for a change.
    pub fn new(
        text: impl Into<String>,
        hint: impl Into<String>,
        on_type: impl Fn(Typing) -> Msg + 'static,
    ) -> Self {
        Self {
            face: Face {
                text: text.into(),
                hint: hint.into(),
                sign: None,
            },
            on_type: Box::new(on_type),
            clear_name: String::new(),
        }
    }

    /// Returns the field whose cross is told to a screen reader as `name`.
    #[must_use]
    pub fn clear_named(mut self, name: impl Into<String>) -> Self {
        self.clear_name = name.into();
        self
    }

    /// Returns the field with `sign` before the text, which says what it is for.
    #[must_use]
    pub const fn sign(mut self, sign: Glyph) -> Self {
        self.face.sign = Some(sign);
        self
    }
}

impl<Msg: 'static> From<TextField<Msg>> for Element<Msg> {
    fn from(field: TextField<Msg>) -> Self {
        let TextField {
            face,
            on_type,
            clear_name,
        } = field;
        let is_empty = face.text.is_empty();
        let mut parts = vec![
            Self::leaf(Room {
                has_cross: !is_empty,
            })
            .width(Length::Fill),
        ];
        if !is_empty {
            let clear = HelpButton::new("", false, on_type(Typing::Clear)).sign(Glyph::CROSS);
            let clear = clear.named(clear_name);
            // Escape does the same.
            parts.push(Self::from(clear).key("clear").skipped_by_tab());
        }
        Self::row(parts)
            .padding(Space::Xs, Space::None)
            .background(face)
            .key("text")
            .on_type(is_empty, on_type)
    }
}

/// The place that the [`Face`] paints the text on.
#[derive(Debug, Clone, Copy)]
struct Room {
    /// Whether the cross stands beside it. It changes nothing about the width of the field.
    has_cross: bool,
}

impl Draw for Room {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let (metrics, padding) = (&theme.metrics, 2.0 * theme.spacing.xs);
        let cross = if self.has_cross {
            metrics.icon_size + padding
        } else {
            0.0
        };
        Size::new(MIN_WIDTH - padding - cross, metrics.control_height)
    }

    fn paint(&self, _rect: Rect, _canvas: &mut dyn Canvas, _theme: &Theme, _state: State) {}

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::nothing()
    }
}

/// What a [`TextField`] looks like, but for its cross.
#[derive(Debug, Clone)]
struct Face {
    text: String,
    hint: String,
    sign: Option<Glyph>,
}

impl Face {
    /// Returns where the text is in the field at `rect`.
    fn text_area(&self, rect: Rect, theme: &Theme) -> Rect {
        let metrics = &theme.metrics;
        let mut area = rect.inset(metrics.control_padding, 0.0);
        if self.sign.is_some() {
            (_, area) = area.split_left(metrics.icon_size + theme.spacing.s);
        }
        if !self.text.is_empty() {
            // The cross begins inside the padding.
            area.width = (area.width - metrics.icon_size).max(0.0);
        }
        area
    }
}

impl Draw for Face {
    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let (colors, metrics) = (&theme.colors, &theme.metrics);
        paint_box(rect, canvas, theme, state, (true, state.focused));
        if let Some(sign) = self.sign {
            let inner = rect.inset(metrics.control_padding, 0.0);
            let (place, _) = inner.split_left(metrics.icon_size);
            canvas.icon(sign, place, metrics.icon_size, colors.text_muted);
        }

        let area = self.text_area(rect, theme);
        if self.text.is_empty() {
            canvas.text_trimmed(&self.hint, area, &theme.text_style(TextRole::Muted));
        }
        let style = theme.text_style(TextRole::Body);
        let full = canvas.measure_text(&self.text, &style, f32::INFINITY).width;
        // What was typed last stays in view.
        let start = area.x - (full - area.width).max(0.0);
        if !self.text.is_empty() {
            canvas.push_clip(area);
            // One more, or rounding could wrap the last letter.
            let line = Rect::new(start, area.y, full + 1.0, area.height);
            canvas.text(&self.text, line, &style);
            canvas.pop_clip();
        }
        if state.focused {
            let caret = Rect::new(start + full, rect.y, metrics.border_width, rect.height)
                .inset(0.0, metrics.control_padding / 2.0);
            canvas.fill_rect(caret, 0.0, Fill::Solid(colors.text));
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            name: self.hint.clone(),
            value: self.text.clone(),
            ..Telling::new(Kind::Field)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::geometry::Point;
    use crate::program::{InputEvent, Key, Program};

    /// A page with the field at the top, 200 wide, and a button of 20 below it. The
    /// model is the text and how often it changed.
    type Page = Program<(String, u32), Option<Typing>>;

    fn page(text: &str) -> (Page, RecordingCanvas) {
        let update = |(text, changes): &mut (String, u32), typing: Option<Typing>| {
            if let Some(typing) = typing {
                typing.apply(text, 24);
                *changes += 1;
            }
        };
        let view = |(text, _): &(String, u32)| {
            let field = TextField::new(text.as_str(), "Find", Some).sign(Glyph::SEARCH);
            let button = Element::spacer().height(Length::Fixed(20.0)).on_click(None);
            Element::column(vec![Element::from(field).width(Length::Fill), button])
        };
        let mut canvas = RecordingCanvas::new();
        let mut page = Program::new((text.to_owned(), 0), update, view, Theme::dark());
        page.resize(Size::new(200.0, 100.0), &mut canvas);
        (page, canvas)
    }

    #[test]
    fn least_width_is_the_same_with_and_without_the_cross() {
        let theme = Theme::dark();
        for text in ["", "a", "a long text to search for"] {
            let field = Element::from(TextField::new(text, "Find", Some).sign(Glyph::SEARCH));
            let size = field.measure(Size::new(900.0, 900.0), &mut RecordingCanvas::new(), &theme);
            assert_eq!(size.width, MIN_WIDTH, "{text}");
        }
    }

    const IN_FIELD: Point = Point::new(60.0, 10.0);

    fn press(page: &mut Page, canvas: &mut RecordingCanvas, point: Point) {
        page.handle(InputEvent::PointerPressed(point), canvas);
        page.handle(InputEvent::PointerReleased(point), canvas);
    }

    fn write(page: &mut Page, canvas: &mut RecordingCanvas, text: &str) {
        for character in text.chars() {
            page.handle(InputEvent::Text(character), canvas);
        }
    }

    fn drawn(page: &Page) -> Vec<DrawCall> {
        let mut canvas = RecordingCanvas::new();
        page.paint(&mut canvas);
        canvas.calls().to_vec()
    }

    /// Returns the texts that are drawn, with where they begin.
    fn texts(page: &Page) -> Vec<(String, f32)> {
        let calls = drawn(page).into_iter();
        calls
            .filter_map(|call| match call {
                DrawCall::Text { text, rect, .. } => Some((text, rect.x)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn typed_letters_reach_the_app_one_by_one_and_the_focus_stays() {
        let (mut page, mut canvas) = page("");
        write(&mut page, &mut canvas, "x");
        assert_eq!(page.model().1, 0, "nothing has the focus");

        press(&mut page, &mut canvas, IN_FIELD);
        // Windows tells of the key first, then of the character.
        write(&mut page, &mut canvas, "ś");
        page.handle(InputEvent::Key(Key::Space), &mut canvas);
        write(&mut page, &mut canvas, " +-");

        assert_eq!(*page.model(), ("ś +-".to_owned(), 4));
    }

    #[test]
    fn backspace_removes_the_last_letter() {
        let (mut page, mut canvas) = page("aś");
        press(&mut page, &mut canvas, IN_FIELD);

        for _ in 0..3 {
            page.handle(InputEvent::KeyRepeat(Key::Backspace), &mut canvas);
        }

        assert_eq!(*page.model(), (String::new(), 2), "the last did nothing");
    }

    #[test]
    fn escape_empties_the_field_and_then_leaves_it() {
        let (mut page, mut canvas) = page("abc");
        press(&mut page, &mut canvas, IN_FIELD);

        page.handle(InputEvent::Key(Key::Escape), &mut canvas);
        write(&mut page, &mut canvas, "d");
        assert_eq!(page.model().0, "d");
        page.handle(InputEvent::Key(Key::Escape), &mut canvas);
        page.handle(InputEvent::Key(Key::Escape), &mut canvas);
        write(&mut page, &mut canvas, "e");

        assert_eq!(page.model().0, "");
    }

    #[test]
    fn other_keys_change_nothing_and_tab_leaves_the_field() {
        let (mut page, mut canvas) = page("abc");
        press(&mut page, &mut canvas, IN_FIELD);

        for key in [Key::Left, Key::Right, Key::Up, Key::Home, Key::Activate] {
            page.handle(InputEvent::Key(key), &mut canvas);
        }
        write(&mut page, &mut canvas, "d");
        page.handle(InputEvent::Key(Key::Tab), &mut canvas);
        write(&mut page, &mut canvas, "e");

        assert_eq!(*page.model(), ("abcd".to_owned(), 1));
    }

    #[test]
    fn cross_is_there_only_with_a_text_and_leaves_the_focus_in_the_field() {
        let cross = Point::new(184.0, 16.0);
        let (mut page, mut canvas) = page("abc");

        press(&mut page, &mut canvas, cross);
        assert_eq!(*page.model(), (String::new(), 1));
        write(&mut page, &mut canvas, "d");
        assert_eq!(page.model().0, "d");

        page.handle(InputEvent::Key(Key::Tab), &mut canvas);
        page.handle(InputEvent::Key(Key::BackTab), &mut canvas);
        write(&mut page, &mut canvas, "e");
        assert_eq!(page.model().0, "de", "Tab does not stop at the cross");
    }

    #[test]
    fn hint_shows_only_while_the_field_is_empty() {
        assert_eq!(texts(&page("").0)[0].0, "Find");
        let with_text = texts(&page("abc").0);
        assert_eq!(with_text.len(), 1);
        assert_eq!(with_text[0].0, "abc");
    }

    #[test]
    fn long_text_shows_its_end() {
        let start = |text: &str| texts(&page(text).0)[0].1;
        let short = start("abc");

        assert!(start("abcdefghijklmnopqrstuvwx") < short);
        assert_eq!(start(""), short, "the hint begins where the text does");
    }

    #[test]
    fn caret_shows_only_with_the_focus() {
        let (mut page, mut canvas) = page("abc");
        let caret = |page: &Page| {
            let color = page.theme().colors.text;
            let mut calls = drawn(page).into_iter();
            calls.any(|call| {
                matches!(call, DrawCall::FillRect { fill: Fill::Solid(fill), .. } if fill == color)
            })
        };
        assert!(!caret(&page));

        press(&mut page, &mut canvas, IN_FIELD);

        assert!(caret(&page));
    }

    #[test]
    fn typing_stops_at_the_longest_text() {
        let mut text = String::new();
        for _ in 0..30 {
            Typing::Character('ś').apply(&mut text, 24);
        }

        assert_eq!(text.chars().count(), 24);
    }
}
