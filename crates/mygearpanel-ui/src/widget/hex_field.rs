//! A box showing a color code that can be typed over.

use std::rc::Rc;

use crate::canvas::{Canvas, TextMeasure};
use crate::element::{Draw, Edit, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling, hex_of};
use crate::theme::{Color, Theme};
use crate::widget::number_field::{box_size, paint_box, paint_typed};

/// A box showing a color as its code, `#rrggbb`; it looks like a
/// [`NumberField`](crate::widget::NumberField).
///
/// Clicking it (or moving to it with Tab) lets the user type the six
/// hexadecimal digits of a code over the shown one; other characters, `#`
/// included, are ignored, and Backspace on the shown code removes its last
/// digit. Enter, or moving the focus away within the window, sends the typed
/// color through [`HexField::on_commit`]; fewer than six digits, Escape, or
/// the window losing the focus drops them. Arrow up and down do nothing. A
/// field without `on_commit`, or a disabled one, only shows its code.
pub struct HexField<Msg> {
    face: Face,
    on_commit: Option<Rc<dyn Fn(Color) -> Option<Msg>>>,
}

impl<Msg> HexField<Msg> {
    /// Creates a field showing the code of `color`, its opacity aside.
    #[must_use]
    pub const fn new(color: Color) -> Self {
        Self {
            face: Face {
                value: u32::from_be_bytes([0, color.r, color.g, color.b]),
                enabled: true,
            },
            on_commit: None,
        }
    }

    /// Returns the field enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.face.enabled = enabled;
        self
    }

    /// Returns the field making the message for a typed color with
    /// `on_commit`; `None` sends nothing.
    #[must_use]
    pub fn on_commit(mut self, on_commit: impl Fn(Color) -> Option<Msg> + 'static) -> Self {
        self.on_commit = Some(Rc::new(on_commit));
        self
    }
}

impl<Msg: 'static> From<HexField<Msg>> for Element<Msg> {
    fn from(field: HexField<Msg>) -> Self {
        let Face { value, enabled } = field.face;
        let element = Self::leaf(field.face).key("hex");
        let Some(on_commit) = field.on_commit.filter(|_| enabled) else {
            return element;
        };
        element.on_edit_hex(value, move |edit| match edit {
            Edit::Commit(value) => on_commit(Color::from_hex(value)),
            Edit::Step(_) => None,
        })
    }
}

/// What a [`HexField`] looks like.
#[derive(Clone, Copy)]
struct Face {
    /// The color, as `0xrrggbb`.
    value: u32,
    enabled: bool,
}

impl Draw for Face {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        // Among the widest of the hexadecimal digits.
        box_size("#dddddd", 0.0, text, theme)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let shown = state.draft.map_or_else(
            || format!("#{:06x}", self.value),
            |draft| format!("#{}", draft.as_str()),
        );
        let area = rect.inset(theme.metrics.control_padding, 0.0);
        let is_typed = state.draft.is_some();
        paint_box(rect, canvas, theme, state, (self.enabled, is_typed));
        paint_typed(rect, area, &shown, canvas, theme, state, self.enabled);
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            value: hex_of(Color::from_hex(self.value)),
            enabled: self.enabled,
            ..Telling::new(Kind::Field)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::element::Element;
    use crate::geometry::{Point, Size};
    use crate::program::{InputEvent, Key, Program};
    use crate::theme::{Color, Theme};
    use crate::widget::NumberField;
    use crate::widget::test_support::{measure, render};

    /// The color of the field and every code it has sent.
    #[derive(Default)]
    struct Model {
        color: u32,
        sent: Vec<u32>,
    }

    type Sample = Program<Model, u32>;

    /// A focused field showing `#00ccff`.
    fn program() -> (Sample, RecordingCanvas) {
        let mut text = RecordingCanvas::new();
        let model = Model {
            color: 0x00_cc_ff,
            ..Model::default()
        };
        let mut program = Program::new(
            model,
            |model: &mut Model, color: u32| {
                model.color = color;
                model.sent.push(color);
            },
            |model: &Model| {
                HexField::new(Color::from_hex(model.color))
                    .on_commit(|color| Some(u32::from_be_bytes([0, color.r, color.g, color.b])))
                    .into()
            },
            Theme::dark(),
        );
        program.resize(Size::new(120.0, 32.0), &mut text);
        let point = Point::new(10.0, 16.0);
        program.handle(InputEvent::PointerPressed(point), &mut text);
        program.handle(InputEvent::PointerReleased(point), &mut text);
        (program, text)
    }

    fn type_text(program: &mut Sample, text: &mut RecordingCanvas, typed: &str) {
        for character in typed.chars() {
            program.handle(InputEvent::Text(character), text);
        }
    }

    fn shown(program: &Sample) -> Vec<String> {
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        canvas.texts().into_iter().map(str::to_owned).collect()
    }

    #[test]
    fn hex_field_shows_the_code_with_leading_zeros() {
        let field: HexField<u32> = HexField::new(Color::from_hex(0x00_00_0a));

        let (_, canvas) = render(field, Size::new(120.0, 32.0), None);

        assert_eq!(canvas.texts(), vec!["#00000a"]);
    }

    #[test]
    fn hex_field_is_as_wide_as_its_widest_code() {
        let theme = Theme::dark();
        let field: Element<u32> = HexField::new(Color::from_hex(0)).into();

        let size = measure(&field);

        // RecordingCanvas: 7 DIPs per character.
        assert_eq!(
            size,
            Size::new(
                49.0 + 2.0 * theme.metrics.control_padding,
                theme.metrics.control_height
            )
        );
    }

    #[test]
    fn hex_field_sends_a_typed_code_once_on_enter() {
        let (mut program, mut text) = program();

        type_text(&mut program, &mut text, "1EC8FF");
        let while_typing = shown(&program);
        program.handle(InputEvent::Key(Key::Activate), &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert_eq!(while_typing, vec!["#1ec8ff"]);
        assert_eq!(program.model().sent, vec![0x1e_c8_ff]);
        assert_eq!(shown(&program), vec!["#1ec8ff"]);
    }

    #[test]
    fn hex_field_drops_a_code_of_five_digits() {
        for key in [Key::Activate, Key::Tab] {
            let (mut program, mut text) = program();

            type_text(&mut program, &mut text, "1ec8f");
            program.handle(InputEvent::Key(key), &mut text);

            assert_eq!(program.model().sent, Vec::new(), "{key:?}");
            assert_eq!(shown(&program), vec!["#00ccff"], "{key:?}");
        }
    }

    #[test]
    fn hex_field_ignores_other_characters_and_a_seventh_digit() {
        let (mut program, mut text) = program();

        type_text(&mut program, &mut text, "#g 12-34x567");

        assert_eq!(shown(&program), vec!["#123456"]);
    }

    #[test]
    fn hex_field_backspace_on_the_shown_code_removes_its_last_digit() {
        let (mut program, mut text) = program();

        program.handle(InputEvent::Key(Key::Backspace), &mut text);

        assert_eq!(shown(&program), vec!["#00ccf"]);
    }

    #[test]
    fn hex_field_arrows_up_and_down_keep_the_typed_digits() {
        for key in [Key::Up, Key::Down] {
            let (mut program, mut text) = program();
            type_text(&mut program, &mut text, "1ec");

            let repaint = program.handle(InputEvent::Key(key), &mut text);

            assert!(!repaint, "{key:?}");
            assert_eq!(shown(&program), vec!["#1ec"], "{key:?}");
            assert_eq!(program.model().sent, Vec::new(), "{key:?}");
        }
    }

    #[test]
    fn hex_field_refused_letters_stay_out_of_a_number_field() {
        let mut text = RecordingCanvas::new();
        let mut program = Program::new(
            800,
            |model: &mut u32, value: u32| *model = value,
            |model: &u32| NumberField::new(*model).on_commit(Some).into(),
            Theme::dark(),
        );
        program.resize(Size::new(120.0, 32.0), &mut text);
        program.handle(InputEvent::Key(Key::Tab), &mut text);

        let repaint = program.handle(InputEvent::Text('c'), &mut text);
        program.handle(InputEvent::Key(Key::Activate), &mut text);

        assert!(!repaint);
        assert_eq!(*program.model(), 800);

        // A digit is taken there, so it was the letter that was refused.
        assert!(program.handle(InputEvent::Text('5'), &mut text));
        program.handle(InputEvent::Key(Key::Activate), &mut text);
        assert_eq!(*program.model(), 5);
    }

    #[test]
    fn hex_field_disabled_is_muted_and_takes_no_focus() {
        let theme = Theme::dark();
        let field = HexField::new(Color::from_hex(0x12_34_56))
            .on_commit(|_| Some(0))
            .enabled(false);

        let (element, canvas) = render(field, Size::new(120.0, 32.0), None);

        assert_eq!(element.clickable_ids(), Vec::new());
        let [DrawCall::StrokeRect { .. }, DrawCall::Text { style, .. }] = canvas.calls() else {
            panic!("unexpected calls: {:?}", canvas.calls());
        };
        assert_eq!(style.color, theme.colors.text_muted);
    }

    #[test]
    fn hex_field_without_on_commit_takes_no_focus() {
        let field: Element<u32> = HexField::new(Color::from_hex(0)).into();

        assert_eq!(field.clickable_ids(), Vec::new());
    }
}
