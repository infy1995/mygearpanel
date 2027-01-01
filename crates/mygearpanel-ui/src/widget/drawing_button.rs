//! A drawing of a device that is one button.

use crate::canvas::{Canvas, Fill};
use crate::element::{Draw, Element, Length, State};
use crate::geometry::Rect;
use crate::tell::{Kind, Telling};
use crate::theme::Theme;
use crate::widget::help_button::popup_text;

/// The drawing of a device as one button, for a page that shows several devices: a ground
/// around the drawing tells that a click opens it. The drawing takes no clicks of its own, so
/// make it without messages.
#[derive(Debug)]
pub struct DrawingButton<Msg> {
    drawing: Element<Msg>,
    name: String,
    msg: Msg,
}

impl<Msg> DrawingButton<Msg> {
    /// Creates the button with `drawing`, which sends `msg`. `name` says what it does, beside
    /// the mouse that rests on it; it is the key of the element too.
    pub fn new(drawing: impl Into<Element<Msg>>, name: impl Into<String>, msg: Msg) -> Self {
        Self {
            drawing: drawing.into(),
            name: name.into(),
            msg,
        }
    }
}

impl<Msg: 'static> From<DrawingButton<Msg>> for Element<Msg> {
    fn from(button: DrawingButton<Msg>) -> Self {
        let DrawingButton { drawing, name, msg } = button;
        let drawing = drawing.width(Length::Fill).height(Length::Fill);
        Self::column(vec![drawing])
            .width(Length::Fill)
            .background(Ground)
            .key(&name)
            .on_click(msg)
            .popup_on_hover(move || popup_text(&name), false)
    }
}

/// The ground of the button while the mouse is on it. It is larger than the drawing.
#[derive(Debug, Clone, Copy)]
struct Ground;

impl Draw for Ground {
    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        if state.hovered || state.pressed {
            let around = -theme.spacing.s;
            let color = theme.colors.drawing_shell;
            canvas.fill_rect(
                rect.inset(around, around),
                theme.radii.large,
                Fill::Solid(color),
            );
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::new(Kind::Button)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, RecordingCanvas};
    use crate::geometry::{Point, Size};
    use crate::widget::test_support::{message_at, render};
    use crate::widget::{MapPart, Outline, PartMap, Shape, ShapeLook, ShapeMap};

    const PLACE: Size = Size::new(200.0, 100.0);

    fn keyboard() -> Element<u8> {
        let key = MapPart::new(Rect::new(0.0, 0.0, 10.0, 10.0), "A");
        PartMap::new(Size::new(20.0, 10.0), vec![key]).into()
    }

    fn mouse() -> Element<u8> {
        let rect = Rect::new(0.0, 0.0, 20.0, 10.0);
        let body = Shape {
            outline: Outline::Rounded(rect, 2.0),
            mirrored: false,
            look: ShapeLook::Body,
            shade: (Point::new(0.0, 0.0), Point::new(0.0, 10.0)),
            part: None,
            warns: false,
        };
        ShapeMap::new(rect, vec![body]).into()
    }

    /// Returns what fills the ground around the drawing with the mouse at `pointer`.
    fn ground(drawing: Element<u8>, pointer: Option<Point>) -> bool {
        let theme = Theme::dark();
        let button = DrawingButton::new(drawing, "Open", 1);
        let (_, canvas): (_, RecordingCanvas) = render(button, PLACE, pointer);
        let expected = DrawCall::FillRect {
            rect: Rect::new(-8.0, -8.0, 216.0, 116.0),
            radius: theme.radii.large,
            fill: Fill::Solid(theme.colors.drawing_shell),
        };
        canvas.calls().first() == Some(&expected)
    }

    #[test]
    fn drawing_button_has_a_ground_around_it_only_under_the_mouse() {
        for drawing in [keyboard, mouse] {
            assert!(!ground(drawing(), None));
            assert!(ground(drawing(), Some(Point::new(150.0, 50.0))));
        }
    }

    #[test]
    fn drawing_button_is_one_stop_and_sends_its_message_from_every_point() {
        for drawing in [keyboard, mouse] {
            let (button, _) = render(DrawingButton::new(drawing(), "Open", 7), PLACE, None);

            assert_eq!(button.clickable_ids().len(), 1);
            for (x, y) in [(1.0, 1.0), (100.0, 50.0), (199.0, 99.0)] {
                assert_eq!(message_at(&button, Point::new(x, y)), Some(7));
            }
        }
    }
}
