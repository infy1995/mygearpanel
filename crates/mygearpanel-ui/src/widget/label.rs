//! Text.

use crate::canvas::{Canvas, TextAlign, TextMeasure};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{TextRole, Theme};

/// A piece of text whose look comes from its [`TextRole`].
///
/// Long text wraps at the width of its parent, unless it is [`Label::trimmed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    text: String,
    role: TextRole,
    align: TextAlign,
    trimmed: bool,
    /// See [`Label::untold`].
    is_untold: bool,
    /// See [`Label::room_for`].
    room: Option<String>,
}

impl Label {
    /// Creates body text.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            role: TextRole::Body,
            align: TextAlign::Start,
            trimmed: false,
            is_untold: false,
            room: None,
        }
    }

    /// Returns the label with role `role`.
    #[must_use]
    pub fn role(mut self, role: TextRole) -> Self {
        self.role = role;
        self
    }

    /// Returns the label with alignment `align`.
    #[must_use]
    pub fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Returns the label on one line: what does not fit is cut and ends with an
    /// ellipsis.
    #[must_use]
    pub fn trimmed(mut self) -> Self {
        self.trimmed = true;
        self
    }

    /// Returns the label at least as wide as `text` is on one line, which is never shown:
    /// what stands beside a text that changes then stays where it is.
    #[must_use]
    pub fn room_for(mut self, text: impl Into<String>) -> Self {
        self.room = Some(text.into());
        self
    }

    /// Returns the label saying nothing to a screen reader, because what is beside it says
    /// the same.
    pub(super) const fn untold(mut self) -> Self {
        self.is_untold = true;
        self
    }
}

impl Draw for Label {
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let style = theme.text_style(self.role);
        if self.trimmed {
            let line = text.measure_text(&self.text, &style, f32::INFINITY);
            return Size::new(line.width.min(available.width), line.height);
        }
        let mut size = text.measure_text(&self.text, &style, available.width);
        if let Some(room) = &self.room {
            let room = text.measure_text(room, &style, f32::INFINITY).width;
            size.width = size.width.max(room.min(available.width));
        }
        size
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let style = theme.text_style(self.role).aligned(self.align);
        if self.trimmed {
            canvas.text_trimmed(&self.text, rect, &style);
        } else {
            canvas.text(&self.text, rect, &style);
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        if self.is_untold {
            return Telling::nothing();
        }
        let text = Telling::text(&self.text);
        match self.role {
            TextRole::PageTitle => Telling {
                kind: Kind::Heading(1),
                ..text
            },
            TextRole::SectionTitle => Telling {
                kind: Kind::Heading(2),
                ..text
            },
            _ => text,
        }
    }
}

impl<Msg> From<Label> for Element<Msg> {
    fn from(label: Label) -> Self {
        Self::leaf(label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::widget::test_support::{measure, message_at, render};

    #[test]
    fn label_has_the_room_of_a_longer_text() {
        let label: Element<u8> = Label::new("ab").room_for("abcd").into();

        let size = measure(&label);

        assert_eq!(size, Size::new(28.0, 17.5));
    }

    #[test]
    fn label_paints_text_in_role_style() {
        let theme = Theme::dark();

        let (_, canvas) = render::<u8>(
            Label::new("Hello").role(TextRole::Caption),
            Size::new(100.0, 20.0),
            None,
        );

        let [DrawCall::Text { text, style, .. }] = canvas.calls() else {
            panic!("unexpected calls: {:?}", canvas.calls());
        };
        assert_eq!(text, "Hello");
        assert_eq!(*style, theme.text_style(TextRole::Caption));
    }

    #[test]
    fn label_measures_its_text() {
        let label: Element<u8> = Label::new("abcd").into();

        let size = measure(&label);

        assert_eq!(size, Size::new(28.0, 17.5));
    }

    #[test]
    fn label_trimmed_stays_on_one_line() {
        let long = Label::new("abcd".repeat(100));
        let wrapped = measure(&Element::<u8>::from(long.clone()));

        let (element, canvas) = render::<u8>(long.trimmed(), Size::new(100.0, 20.0), None);

        assert!(wrapped.height > 17.5);
        assert_eq!(measure(&element), Size::new(1000.0, 17.5));
        let [DrawCall::Text { trimmed, .. }] = canvas.calls() else {
            panic!("unexpected calls: {:?}", canvas.calls());
        };
        assert!(trimmed);
    }

    #[test]
    fn label_is_not_clickable() {
        let (element, _) = render::<u8>(Label::new("Hello"), Size::new(100.0, 20.0), None);

        assert_eq!(message_at(&element, Point::new(5.0, 5.0)), None);
    }

    #[test]
    fn label_with_click_message_is_clickable() {
        let label = Element::from(Label::new("Hello")).on_click(4);

        let (element, _) = render(label, Size::new(100.0, 20.0), None);

        assert_eq!(message_at(&element, Point::new(5.0, 5.0)), Some(4));
    }
}
