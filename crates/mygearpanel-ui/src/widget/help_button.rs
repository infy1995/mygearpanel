//! The small button that shows and hides an explanation.

use crate::canvas::{Canvas, Fill, TextMeasure};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{Glyph, Space, Theme};
use crate::widget::{Label, Surface, SurfaceTone};

/// An information icon beside the title of a group, with an explanation in a
/// popup ([`Element::popup`]). It sends its message when the popup should
/// open or close.
///
/// Groups add it themselves with [`Group::help`](crate::widget::Group::help). In a
/// tile ([`Tile::help`](crate::widget::Tile::help)) the popup is also open while
/// the mouse rests on the button.
#[derive(Debug, Clone)]
pub struct HelpButton<Msg> {
    text: String,
    is_open: bool,
    sign: Glyph,
    opens_on_hover: bool,
    /// See [`HelpButton::named`].
    name: Option<String>,
    on_click: Msg,
}

impl<Msg> HelpButton<Msg> {
    /// Creates the button for the explanation `text`, which is shown while
    /// `is_open`. Each line of the text is a paragraph.
    pub fn new(text: impl Into<String>, is_open: bool, on_click: Msg) -> Self {
        Self {
            text: text.into(),
            is_open,
            sign: Glyph::INFO,
            opens_on_hover: false,
            name: None,
            on_click,
        }
    }

    /// Returns the button with the `name` that a screen reader is told, such as
    /// "Help: Lighting". While the explanation is open, it is told as its help.
    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Returns the button with `sign` in place of the information icon. Say in
    /// the explanation what it means.
    #[must_use]
    pub const fn sign(mut self, sign: Glyph) -> Self {
        self.sign = sign;
        self
    }

    /// Returns the button with a popup that is also open while the mouse rests
    /// on it.
    pub(super) const fn opens_on_hover(mut self) -> Self {
        self.opens_on_hover = true;
        self
    }
}

impl<Msg: 'static> From<HelpButton<Msg>> for Element<Msg> {
    fn from(button: HelpButton<Msg>) -> Self {
        let face = HelpFace {
            is_open: button.is_open,
            sign: button.sign,
        };
        let mut element = Self::leaf(face).key("help").on_click(button.on_click);
        if let Some(name) = button.name {
            element = element.told(name);
        }
        let text = button.text;
        let explanation = move || popup_text(&text);
        if button.opens_on_hover {
            element.popup_on_hover(explanation, button.is_open)
        } else if button.is_open {
            element.popup(explanation())
        } else {
            element
        }
    }
}

/// Returns the content of a popup with `text`; each line of it is a paragraph.
pub(super) fn popup_text<Msg: 'static>(text: &str) -> Element<Msg> {
    let paragraphs = text.lines().map(|text| Label::new(text).into());
    Element::column(paragraphs.collect())
        .spacing(Space::S)
        .padding(Space::M, Space::S)
        .background(Surface::new(SurfaceTone::Popup))
}

/// What a [`HelpButton`] paints.
#[derive(Debug, Clone, Copy)]
pub(super) struct HelpFace {
    pub is_open: bool,
    pub sign: Glyph,
}

impl HelpFace {
    /// Returns how wide and how high the button is.
    pub(super) fn side(theme: &Theme) -> f32 {
        theme.metrics.icon_size + 2.0 * theme.spacing.xs
    }
}

impl Draw for HelpFace {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let side = Self::side(theme);
        Size::new(side, side)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let background = if state.pressed {
            Some(colors.control_pressed)
        } else if state.hovered {
            Some(colors.control_hover)
        } else {
            self.is_open.then_some(colors.control)
        };
        if let Some(color) = background {
            canvas.fill_rect(rect, theme.radii.medium, Fill::Solid(color));
        }
        let color = if self.is_open || state.hovered || state.focused {
            colors.text
        } else {
            colors.text_muted
        };
        let xs = theme.spacing.xs;
        canvas.icon(
            self.sign,
            rect.inset(xs, xs),
            theme.metrics.icon_size,
            color,
        );
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            is_on: self.is_open.then_some(true),
            ..Telling::new(Kind::Button)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::Interaction;
    use crate::geometry::Point;
    use crate::widget::test_support::{message_at, render};

    #[test]
    fn help_button_click_sends_message() {
        let (element, _) = render(
            HelpButton::new("Why", false, 5),
            Size::new(24.0, 24.0),
            None,
        );

        assert_eq!(message_at(&element, Point::new(12.0, 12.0)), Some(5));
    }

    #[test]
    fn help_button_shows_its_text_only_while_open() {
        let theme = Theme::dark();
        let shown = |is_open| {
            let button = HelpButton::new("Why", is_open, 1);
            let (element, mut canvas) = render(button, Size::new(24.0, 24.0), None);
            element.paint_popup(&mut canvas, &theme, &Interaction::default());
            canvas.texts().join(", ")
        };

        assert_eq!(shown(false), "");
        assert_eq!(shown(true), "Why");
    }
}
