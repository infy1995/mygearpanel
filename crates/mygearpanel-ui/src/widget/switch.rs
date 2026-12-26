//! An on/off switch with a label, e.g. "Separate X and Y".

use crate::canvas::{Canvas, Fill, Stroke, TextMeasure, TextStyle};
use crate::element::{Align, Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Color, Space, TextRole, Theme};
use crate::widget::HelpButton;

/// A label with a small track at the right edge; the knob in the track is on
/// the right when on.
///
/// In a column the switch is as wide as the column, so all switches of a page
/// are in one line, and a click anywhere on it counts.
///
/// Clicking it sends its message; the app then shows the new state. A
/// switch without a message ([`Switch::on_toggle`]) is shown disabled.
/// Space or Enter toggles it again and again while held, unless
/// [`Switch::once_per_press`] says otherwise.
#[derive(Debug, Clone)]
pub struct Switch<Msg> {
    face: SwitchFace,
    on_toggle: Option<Msg>,
    once_per_press: bool,
    help: Option<HelpButton<Msg>>,
}

impl<Msg> Switch<Msg> {
    /// Creates a disabled switch with `label`, on or off.
    pub fn new(label: impl Into<String>, on: bool) -> Self {
        Self {
            face: SwitchFace {
                label: label.into(),
                on,
                enabled: false,
                is_title: false,
            },
            on_toggle: None,
            once_per_press: false,
            help: None,
        }
    }

    /// Returns the switch sending `msg` when clicked, which enables it.
    #[must_use]
    pub fn on_toggle(mut self, msg: Msg) -> Self {
        self.on_toggle = Some(msg);
        self.face.enabled = true;
        self
    }

    /// Returns the switch toggling once per press of a key, however long it is
    /// held, for a value whose every change costs the device something.
    #[must_use]
    pub const fn once_per_press(mut self) -> Self {
        self.once_per_press = true;
        self
    }

    /// Returns the switch with its label as the title of the card it is in,
    /// for a card with one setting that can be off.
    #[must_use]
    pub const fn as_title(mut self) -> Self {
        self.face.is_title = true;
        self
    }

    /// Returns the switch with `help` after its label. It stays usable while
    /// the switch is disabled.
    #[must_use]
    pub(super) fn help(mut self, help: HelpButton<Msg>) -> Self {
        self.help = Some(help);
        self
    }
}

impl<Msg: 'static> From<Switch<Msg>> for Element<Msg> {
    fn from(switch: Switch<Msg>) -> Self {
        let key = switch.face.label.clone();
        let element = match switch.help {
            Some(help) => Self::row(vec![
                Self::leaf(LabelSpace(switch.face.clone())),
                help.into(),
            ])
            .spacing(Space::Xs)
            .align(Align::Center)
            .width(Length::Fill)
            .background(switch.face),
            None => Self::leaf(switch.face),
        }
        .key(key);
        let element = if switch.once_per_press {
            element.once_per_press()
        } else {
            element
        };
        match switch.on_toggle {
            Some(msg) => element.on_click(msg),
            None => element,
        }
    }
}

/// Keeps the room of the label that the switch around it paints.
#[derive(Debug, Clone)]
struct LabelSpace(SwitchFace);

impl Draw for LabelSpace {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let style = self.0.text_style(theme);
        let label = text.measure_text(&self.0.label, &style, f32::INFINITY);
        Size::new(label.width, theme.metrics.control_height)
    }

    fn paint(&self, _rect: Rect, _canvas: &mut dyn Canvas, _theme: &Theme, _state: State) {}
}

/// What a [`Switch`] paints.
#[derive(Debug, Clone)]
struct SwitchFace {
    label: String,
    on: bool,
    enabled: bool,
    is_title: bool,
}

impl SwitchFace {
    fn text_style(&self, theme: &Theme) -> TextStyle {
        let color = if self.enabled {
            theme.colors.text
        } else {
            theme.colors.text_muted
        };
        TextStyle {
            color,
            ..theme.text_style(if self.is_title {
                TextRole::SectionTitle
            } else {
                TextRole::Control
            })
        }
    }

    /// Returns the colors of the track and the knob.
    fn colors(&self, theme: &Theme, state: State) -> (Color, Color) {
        let colors = &theme.colors;
        let active = state.hovered || state.pressed;
        match (self.enabled, self.on) {
            (false, _) => (colors.track, colors.text_muted),
            (true, true) if active => (colors.accent_hover, colors.text_on_accent),
            (true, true) => (colors.accent, colors.text_on_accent),
            (true, false) if active => (colors.control_hover, colors.text),
            (true, false) => (colors.track, colors.text),
        }
    }
}

impl Draw for SwitchFace {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let label = text.measure_text(&self.label, &self.text_style(theme), f32::INFINITY);
        let metrics = &theme.metrics;
        Size::new(
            metrics.switch_width + theme.spacing.s + label.width,
            metrics.control_height,
        )
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let metrics = &theme.metrics;
        let (track_color, knob_color) = self.colors(theme, state);
        let track = Rect::new(
            rect.right() - metrics.switch_width,
            rect.y + (rect.height - metrics.switch_height) / 2.0,
            metrics.switch_width,
            metrics.switch_height,
        );
        let radius = track.height / 2.0;
        canvas.fill_rect(track, radius, Fill::Solid(track_color));
        if !self.on {
            let border = metrics.border_width;
            canvas.stroke_rect(
                track.inset(border / 2.0, border / 2.0),
                radius,
                // The track alone hardly differs from the card.
                Stroke::solid(theme.colors.text_muted, border),
            );
        }
        let inset = theme.spacing.xs;
        let diameter = track.height - 2.0 * inset;
        let knob_x = if self.on {
            track.right() - inset - diameter
        } else {
            track.x + inset
        };
        let knob = Rect::new(knob_x, track.y + inset, diameter, diameter);
        canvas.fill_rect(knob, diameter / 2.0, Fill::Solid(knob_color));
        let label = Rect {
            width: rect.width - metrics.switch_width - theme.spacing.s,
            ..rect
        };
        canvas.text(&self.label, label, &self.text_style(theme));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::RecordingCanvas;
    use crate::geometry::Point;
    use crate::program::{InputEvent, Key, Program};
    use crate::widget::test_support::{measure, message_at, render};

    fn knob(canvas: &crate::RecordingCanvas) -> Rect {
        canvas
            .calls()
            .iter()
            .rev()
            .find_map(|call| match call {
                crate::canvas::DrawCall::FillRect { rect, .. } => Some(*rect),
                _ => None,
            })
            .expect("a knob is painted")
    }

    #[test]
    fn switch_on_paints_accent_track_with_knob_right() {
        let theme = Theme::dark();

        let (_, on) = render(
            Switch::new("XY", true).on_toggle(1),
            Size::new(200.0, 32.0),
            None,
        );
        let (_, off) = render(
            Switch::new("XY", false).on_toggle(1),
            Size::new(200.0, 32.0),
            None,
        );

        assert_eq!(
            on.fill_colors(),
            vec![theme.colors.accent, theme.colors.text_on_accent]
        );
        assert_eq!(
            off.fill_colors(),
            vec![theme.colors.track, theme.colors.text]
        );
        assert!(knob(&on).x > knob(&off).x);
        assert_eq!(on.texts(), vec!["XY"]);
    }

    #[test]
    fn switch_track_is_at_the_right_edge() {
        let theme = Theme::dark();

        let (_, canvas) = render(
            Switch::new("XY", true).on_toggle(1),
            Size::new(200.0, 32.0),
            None,
        );

        let right = knob(&canvas).right();
        assert!((right - (200.0 - theme.spacing.xs)).abs() < 0.01, "{right}");
    }

    #[test]
    fn switch_click_sends_message() {
        let (element, _) = render(
            Switch::new("XY", false).on_toggle(4),
            Size::new(200.0, 32.0),
            None,
        );

        assert_eq!(message_at(&element, Point::new(10.0, 16.0)), Some(4));
    }

    #[test]
    fn switch_follows_a_held_key_unless_it_toggles_once_per_press() {
        for key in [Key::Space, Key::Activate] {
            for (once, toggles) in [(false, 3), (true, 1)] {
                let mut text = RecordingCanvas::new();
                let view = move |count: &usize| {
                    let switch = Switch::new("Sleep", count % 2 == 1).on_toggle(());
                    if once {
                        switch.once_per_press()
                    } else {
                        switch
                    }
                    .into()
                };
                let update = |count: &mut usize, ()| *count += 1;
                let mut program = Program::new(0, update, view, Theme::dark());
                program.resize(Size::new(200.0, 32.0), &mut text);
                program.handle(InputEvent::Key(Key::Tab), &mut text);

                program.handle(InputEvent::Key(key), &mut text);
                program.handle(InputEvent::KeyRepeat(key), &mut text);
                program.handle(InputEvent::KeyRepeat(key), &mut text);
                assert_eq!(*program.model(), toggles, "{key:?}");

                program.handle(InputEvent::Key(key), &mut text);
                assert_eq!(*program.model(), toggles + 1, "another press counts");
            }
        }
    }

    #[test]
    fn switch_without_message_is_disabled() {
        let theme = Theme::dark();

        let (element, canvas) = render::<u8>(Switch::new("XY", true), Size::new(200.0, 32.0), None);

        assert_eq!(message_at(&element, Point::new(10.0, 16.0)), None);
        assert_eq!(
            canvas.fill_colors(),
            vec![theme.colors.track, theme.colors.text_muted]
        );
    }

    #[test]
    fn switch_measure_includes_track_and_label() {
        let theme = Theme::dark();
        let plain: Element<u8> = Switch::new("", false).into();
        let labelled: Element<u8> = Switch::new("Separate", false).into();

        assert_eq!(
            measure(&plain).width,
            theme.metrics.switch_width + theme.spacing.s
        );
        assert!(measure(&labelled).width > measure(&plain).width);
    }
}
