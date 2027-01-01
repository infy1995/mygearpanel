//! A clickable color swatch for picking a preset color.

use crate::canvas::{Canvas, Fill, Stroke, TextMeasure};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling, hex_of};
use crate::theme::{Color, Glyph, Theme};
use crate::widget::help_button::popup_text;
use crate::widget::ring::{paint_gap, paint_outer_ring, ring_reach};

/// Alpha applied to the swatch fill when the swatch is disabled.
const DISABLED_ALPHA: u8 = 0x55;

/// Perceived luma threshold (`0..=255_000`) above which a dark check mark is
/// drawn over the swatch color instead of a light one.
const LIGHT_LUMA_THRESHOLD: u32 = 128_000;

/// Contrast against the panel below which a color needs an outline to be seen.
const HIDDEN_CONTRAST: f32 = 1.5;

/// A clickable square tile showing a [`Color`], e.g. a lighting preset.
///
/// A color that the panel would hide, such as black, has an outline that is seen.
/// A selected swatch draws a check mark and has a ring around it, for which it gets a
/// little smaller: so a white one shows that too, no neighbor is covered, and the ring of
/// the focus lies outside. A swatch without
/// a message ([`ColorSwatch::on_click`]) is shown disabled, except a
/// [sample](ColorSwatch::sample).
#[derive(Debug, Clone)]
pub struct ColorSwatch<Msg> {
    face: SwatchFace,
    name: Option<String>,
    on_click: Option<Msg>,
}

impl<Msg> ColorSwatch<Msg> {
    /// Creates a disabled swatch showing `color`.
    #[must_use]
    pub const fn new(color: Color) -> Self {
        Self {
            face: SwatchFace {
                color,
                sign: None,
                selected: false,
                enabled: false,
                is_sample: false,
            },
            name: None,
            on_click: None,
        }
    }

    /// Creates a swatch that only shows `color`, as bright as it is.
    #[must_use]
    pub const fn sample(color: Color) -> Self {
        let mut swatch = Self::new(color);
        swatch.face.enabled = true;
        swatch.face.is_sample = true;
        swatch
    }

    /// Returns the [sample](Self::sample) enabled (the default) or as muted as what it belongs to.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.face.enabled = enabled;
        self
    }

    /// Returns the swatch with `sign` on it, for a color that means something,
    /// such as black for a light that is off. Its `name` shows while the mouse
    /// rests on it.
    #[must_use]
    pub fn sign(mut self, sign: Glyph, name: impl Into<String>) -> Self {
        self.face.sign = Some(sign);
        self.name = Some(name.into());
        self
    }

    /// Marks the swatch as the active selection (`true`) or not.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.face.selected = selected;
        self
    }

    /// Returns the swatch sending `msg` when clicked, which enables it.
    #[must_use]
    pub fn on_click(mut self, msg: Msg) -> Self {
        self.on_click = Some(msg);
        self.face.enabled = true;
        self
    }
}

impl<Msg: 'static> From<ColorSwatch<Msg>> for Element<Msg> {
    fn from(swatch: ColorSwatch<Msg>) -> Self {
        let key = swatch.face.color;
        let element = Self::leaf(swatch.face).key(key);
        // Also without a click: the sign is all that names it.
        let element = match swatch.name {
            Some(name) => element.popup_on_hover(move || popup_text(&name), false),
            None => element,
        };
        match swatch.on_click {
            Some(msg) => element.on_click(msg),
            None => element,
        }
    }
}

/// What a [`ColorSwatch`] paints; the message stays with the element.
#[derive(Debug, Clone, Copy)]
struct SwatchFace {
    color: Color,
    sign: Option<Glyph>,
    selected: bool,
    enabled: bool,
    /// See [`ColorSwatch::sample`].
    is_sample: bool,
}

impl SwatchFace {
    /// Returns the color of the check mark or the sign, the one with the higher
    /// contrast against `self.color`.
    const fn icon_color(self, theme: &Theme) -> Color {
        if !self.enabled {
            return theme.colors.text_muted;
        }
        let luma =
            self.color.r as u32 * 299 + self.color.g as u32 * 587 + self.color.b as u32 * 114;
        if luma >= LIGHT_LUMA_THRESHOLD {
            theme.colors.text_on_accent
        } else {
            theme.colors.text
        }
    }

    /// Returns the border color and stroke width for `state`, while it is not selected.
    fn border(self, theme: &Theme, state: State) -> (Color, f32) {
        if self.enabled && (state.hovered || state.pressed) {
            return (theme.colors.text_muted, theme.metrics.focus_width);
        }
        let hidden = self.color.contrast(theme.colors.surface) < HIDDEN_CONTRAST;
        let color = if hidden {
            theme.colors.text_muted
        } else {
            theme.colors.line
        };
        (color, theme.metrics.border_width)
    }
}

impl Draw for SwatchFace {
    fn measure(&self, _available: Size, _text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let side = theme.metrics.control_height;
        Size::new(side, side)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let radius = theme.radii.medium;
        let (place, radius) = if self.selected {
            let reach = ring_reach(theme);
            (rect.inset(reach, reach), radius - reach)
        } else {
            (rect, radius)
        };
        let fill = if self.enabled {
            self.color
        } else {
            self.color.with_alpha(DISABLED_ALPHA)
        };
        canvas.fill_rect(place, radius, Fill::Solid(fill));
        if self.selected {
            let ring = if self.enabled {
                theme.colors.focus
            } else {
                theme.colors.text_muted
            };
            paint_gap(place, radius, theme.colors.background, canvas, theme);
            paint_outer_ring(place, radius, ring, canvas, theme);
        } else {
            let (color, width) = self.border(theme, state);
            canvas.stroke_rect(
                rect.inset(width / 2.0, width / 2.0),
                radius,
                Stroke::solid(color, width),
            );
        }
        let icon = if self.selected {
            Some(Glyph::CHECK)
        } else {
            self.sign
        };
        if let Some(icon) = icon {
            canvas.icon(icon, rect, theme.metrics.icon_size, self.icon_color(theme));
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        let value = hex_of(self.color);
        if self.is_sample {
            return Telling {
                value,
                enabled: self.enabled,
                ..Telling::new(Kind::Picture)
            };
        }
        Telling {
            value,
            is_on: Some(self.selected),
            enabled: self.enabled,
            ..Telling::new(Kind::Choice)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::DrawCall;
    use crate::geometry::Point;
    use crate::program::InputEvent;
    use crate::widget::test_support::{measure, message_at, render};
    use crate::{Program, RecordingCanvas};

    #[test]
    fn color_swatch_paints_color_and_sends_message_on_click() {
        let cyan = Color::from_hex(0x00_cc_ff);

        let (element, canvas) = render(
            ColorSwatch::new(cyan).on_click(7),
            Size::new(32.0, 32.0),
            None,
        );

        assert_eq!(canvas.fill_colors(), vec![cyan]);
        assert_eq!(message_at(&element, Point::new(16.0, 16.0)), Some(7));
    }

    #[test]
    fn color_swatch_selected_draws_check_with_contrasting_color() {
        let theme = Theme::dark();

        let (_, light) = render(
            ColorSwatch::new(Color::from_hex(0xff_ff_ff))
                .selected(true)
                .on_click(1),
            Size::new(32.0, 32.0),
            None,
        );
        let (_, dark) = render(
            ColorSwatch::new(Color::from_hex(0x00_11_44))
                .selected(true)
                .on_click(2),
            Size::new(32.0, 32.0),
            None,
        );

        let check_color = |canvas: &crate::RecordingCanvas| {
            canvas.calls().iter().find_map(|call| match call {
                DrawCall::Icon {
                    glyph: Glyph::CHECK,
                    color,
                    ..
                } => Some(*color),
                _ => None,
            })
        };
        assert_eq!(check_color(&light), Some(theme.colors.text_on_accent));
        assert_eq!(check_color(&dark), Some(theme.colors.text));
    }

    /// A white one too: the ring round it is white as well.
    #[test]
    fn color_swatch_selected_has_a_ring_with_a_dark_gap_inside_its_place() {
        let colors = Theme::dark().colors;
        let white = Color::from_hex(0xff_ff_ff);
        let place = Rect::new(0.0, 0.0, 32.0, 32.0);
        let shown = |swatch: ColorSwatch<u8>| {
            let (_, canvas) = render(swatch.selected(true), place.size(), None);
            let calls = canvas.calls().iter();
            let outlines = calls.filter_map(|call| match call {
                DrawCall::StrokeRect { rect, stroke, .. } => {
                    let reach = -stroke.width / 2.0;
                    Some((rect.inset(reach, reach), stroke.color))
                }
                _ => None,
            });
            let outlines: Vec<_> = outlines.collect();
            let faces = canvas.calls().iter().filter_map(|call| match call {
                DrawCall::FillRect { rect, .. } => Some(*rect),
                _ => None,
            });
            (outlines, faces.collect::<Vec<_>>())
        };

        let gap = (place.inset(2.0, 2.0), colors.background);
        let (outlines, faces) = shown(ColorSwatch::new(white).on_click(1));
        assert_eq!(outlines, [gap, (place, colors.focus)]);
        assert_eq!(faces, [place.inset(4.0, 4.0)]);
        let (outlines, _) = shown(ColorSwatch::new(white));
        assert_eq!(outlines, [gap, (place, colors.text_muted)]);
    }

    #[test]
    fn color_swatch_under_the_mouse_has_a_thicker_outline_that_is_no_ring() {
        let theme = Theme::dark();
        let swatch = ColorSwatch::new(Color::from_hex(0xff_00_00)).on_click(1);

        let (_, canvas) = render(swatch, Size::new(32.0, 32.0), Some(Point::new(9.0, 9.0)));

        let outline = canvas.calls().iter().find_map(|call| match call {
            DrawCall::StrokeRect { stroke, .. } => Some((stroke.color, stroke.width)),
            _ => None,
        });
        let expected = (theme.colors.text_muted, theme.metrics.focus_width);
        assert_eq!(outline, Some(expected));
    }

    #[test]
    fn color_swatch_without_message_is_disabled_and_muted() {
        let red = Color::from_hex(0xff_00_00);

        let (element, canvas) = render::<u8>(ColorSwatch::new(red), Size::new(32.0, 32.0), None);

        assert_eq!(message_at(&element, Point::new(16.0, 16.0)), None);
        assert_eq!(canvas.fill_colors(), vec![red.with_alpha(DISABLED_ALPHA)]);
    }

    #[test]
    fn color_swatch_with_a_sign_shows_it_until_it_is_selected() {
        let black = Color::from_hex(0);
        let icons = |is_selected| {
            let swatch = ColorSwatch::new(black).sign(Glyph::OFF, "Off");
            let swatch = swatch.selected(is_selected).on_click(1);
            let (_, canvas) = render(swatch, Size::new(32.0, 32.0), None);
            let icons = canvas.calls().iter().filter_map(|call| match call {
                DrawCall::Icon { glyph, .. } => Some(*glyph),
                _ => None,
            });
            icons.collect::<Vec<_>>()
        };

        assert_eq!(icons(false), [Glyph::OFF]);
        assert_eq!(icons(true), [Glyph::CHECK]);
    }

    #[test]
    fn color_swatch_with_a_sign_tells_its_name_under_the_mouse() {
        let swatch = || {
            let swatch = ColorSwatch::new(Color::from_hex(0)).sign(Glyph::OFF, "Off");
            Element::column(vec![swatch.on_click(1).into()])
        };
        let mut program = Program::new((), |&mut (), _| {}, move |&()| swatch(), Theme::dark());
        let shows_name = |program: &Program<(), u8>| {
            let mut canvas = RecordingCanvas::new();
            program.paint(&mut canvas);
            canvas.texts().contains(&"Off")
        };
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(200.0, 200.0), &mut text);
        assert!(!shows_name(&program));

        program.handle(InputEvent::PointerMoved(Point::new(16.0, 16.0)), &mut text);
        program.open_hint(&mut text);

        assert!(shows_name(&program));
    }

    #[test]
    fn color_swatch_as_a_sample_has_its_full_color_and_cannot_be_clicked() {
        let red = Color::from_hex(0xff_00_00);

        let size = Size::new(32.0, 32.0);
        let (element, canvas) = render::<u8>(ColorSwatch::sample(red), size, None);

        assert_eq!(message_at(&element, Point::new(16.0, 16.0)), None);
        assert_eq!(canvas.fill_colors(), vec![red]);
    }

    #[test]
    fn color_swatch_that_the_card_would_hide_has_an_outline() {
        let theme = Theme::dark();
        let outline = |swatch: ColorSwatch<u8>| {
            let (_, canvas) = render(swatch, Size::new(32.0, 32.0), None);
            canvas.calls().iter().find_map(|call| match call {
                DrawCall::StrokeRect { stroke, .. } => Some(stroke.color),
                _ => None,
            })
        };
        let dark = Color::from_hex(0x0a_0c_14);
        let black = Color::from_hex(0);

        for hidden in [
            ColorSwatch::new(dark).on_click(1),
            ColorSwatch::sample(dark),
            ColorSwatch::new(black).sign(Glyph::OFF, "Off").on_click(1),
        ] {
            assert_eq!(outline(hidden), Some(theme.colors.text_muted));
        }
        for bright in [0xff_00_00, 0x00_55_ff, 0xff_ff_ff] {
            let swatch = ColorSwatch::new(Color::from_hex(bright)).on_click(1);
            assert_eq!(outline(swatch), Some(theme.colors.line), "{bright:06x}");
        }
    }

    #[test]
    fn color_swatch_measures_as_control_height_square() {
        let theme = Theme::dark();
        let swatch: Element<u8> = ColorSwatch::new(Color::from_hex(0x00_ff_00)).into();

        assert_eq!(
            measure(&swatch),
            Size::new(theme.metrics.control_height, theme.metrics.control_height)
        );
    }
}
