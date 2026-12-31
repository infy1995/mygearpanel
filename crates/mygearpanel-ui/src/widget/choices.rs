//! Buttons of which one is chosen, e.g. DPI steps, or several, e.g. the values on
//! a display.

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::theme::{Color, Glyph, Space, TextRole, Theme};
use crate::widget::color_sample;

/// Buttons side by side, each as wide as its label; at most one is chosen.
///
/// Clicking a button sends its message; the app then shows the new choice.
/// Disabled choices ([`Choices::enabled`]) keep the chosen one visible and
/// send nothing.
#[derive(Debug, Clone)]
pub struct Choices<Msg> {
    options: Vec<(String, Msg)>,
    icons: Vec<Option<Glyph>>,
    samples: Vec<Vec<Vec<Color>>>,
    selected: usize,
    enabled: bool,
    once_per_press: bool,
    columns: Option<usize>,
}

impl<Msg> Choices<Msg> {
    /// Creates buttons for `options` (label and message each), with option
    /// `selected` (an index into `options`) chosen. An index past the end
    /// chooses none, e.g. for a value between the options.
    pub fn new(options: impl IntoIterator<Item = (String, Msg)>, selected: usize) -> Self {
        Self {
            options: options.into_iter().collect(),
            icons: Vec::new(),
            samples: Vec::new(),
            selected,
            enabled: true,
            once_per_press: false,
            columns: None,
        }
    }

    /// Returns the choices sending once per press of a key, however long it is
    /// held, for a value whose every change costs the device something.
    #[must_use]
    pub const fn once_per_press(mut self) -> Self {
        self.once_per_press = true;
        self
    }

    /// Returns the choices in rows of `columns`, all equally wide, for more of them than
    /// fit side by side.
    #[must_use]
    pub const fn columns(mut self, columns: usize) -> Self {
        self.columns = Some(columns);
        self
    }

    /// Returns the choices with their `icons` before the labels, one for each
    /// option in its order; `None` for an option without one.
    #[must_use]
    pub fn icons(mut self, icons: impl IntoIterator<Item = Option<Glyph>>) -> Self {
        self.icons = icons.into_iter().collect();
        self
    }

    /// Returns the choices with a small picture of colors before each label, one for each
    /// option in its order: rows from top to bottom, whose colors pass into each other from
    /// left to right. The buttons go on in a next line where the room ends.
    #[must_use]
    pub fn samples(mut self, samples: impl IntoIterator<Item = Vec<Vec<Color>>>) -> Self {
        self.samples = samples.into_iter().collect();
        self
    }

    /// Returns the choices enabled (the default) or disabled.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl<Msg: 'static> From<Choices<Msg>> for Element<Msg> {
    fn from(choices: Choices<Msg>) -> Self {
        let selected = choices.selected;
        let enabled = choices.enabled;
        let once_per_press = choices.once_per_press;
        let columns = choices.columns;
        let icons = choices.icons;
        let mut samples = choices.samples;
        let wraps = !samples.is_empty();
        let buttons = choices
            .options
            .into_iter()
            .enumerate()
            .map(|(index, (label, msg))| {
                let key = label.clone();
                let button = Self::leaf(Choice {
                    label,
                    icon: icons.get(index).copied().flatten(),
                    sample: samples.get_mut(index).map(std::mem::take),
                    selected: index == selected,
                    enabled,
                })
                .key(key);
                let button = if once_per_press {
                    button.once_per_press()
                } else {
                    button
                };
                if enabled {
                    button.on_click(msg)
                } else {
                    button
                }
            });
        match columns {
            Some(columns) => {
                let buttons = buttons.map(|button| button.width(Length::Fill));
                Self::grid(columns, Space::S, buttons.collect()).spacing(Space::S)
            }
            None if wraps => Self::wrapping_row(buttons.collect()).spacing(Space::S),
            None => Self::row(buttons.collect()).spacing(Space::S),
        }
    }
}

/// Buttons side by side, each switched on or off by itself. A check mark or a plus
/// before the label tells them apart from [`Choices`], where only one is chosen.
///
/// Clicking a button sends its message; the app then shows the new state.
#[derive(Debug, Clone)]
pub struct Toggles<Msg> {
    toggles: Vec<(Choice, Option<Msg>)>,
}

impl<Msg> Toggles<Msg> {
    /// Creates no buttons yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            toggles: Vec::new(),
        }
    }

    /// Returns the buttons with another one, which `is_on` or off. Without
    /// `on_toggle` it is disabled.
    #[must_use]
    pub fn toggle(mut self, label: impl Into<String>, is_on: bool, on_toggle: Option<Msg>) -> Self {
        let face = Choice {
            label: label.into(),
            icon: Some(if is_on { Glyph::CHECK } else { Glyph::ADD }),
            sample: None,
            selected: is_on,
            enabled: on_toggle.is_some(),
        };
        self.toggles.push((face, on_toggle));
        self
    }
}

impl<Msg> Default for Toggles<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg: 'static> From<Toggles<Msg>> for Element<Msg> {
    fn from(toggles: Toggles<Msg>) -> Self {
        let buttons = toggles.toggles.into_iter().map(|(face, on_toggle)| {
            let key = face.label.clone();
            let button = Self::leaf(face).key(key);
            match on_toggle {
                Some(msg) => button.on_click(msg),
                None => button,
            }
        });
        Self::wrapping_row(buttons.collect()).spacing(Space::S)
    }
}

/// One button of [`Choices`] or [`Toggles`].
#[derive(Debug, Clone)]
struct Choice {
    label: String,
    icon: Option<Glyph>,
    sample: Option<Vec<Vec<Color>>>,
    selected: bool,
    enabled: bool,
}

impl Choice {
    fn text_style(&self, theme: &Theme) -> TextStyle {
        let role = if self.selected {
            TextRole::ControlSelected
        } else {
            TextRole::Control
        };
        let color = match (self.selected, self.enabled) {
            (true, true) => theme.colors.text_on_accent,
            (false, false) => theme.colors.text_muted,
            (true, false) | (false, true) => theme.colors.text,
        };
        TextStyle {
            color,
            ..theme.text_style(role).aligned(TextAlign::Center)
        }
    }

    /// Returns the width of the picture or the icon and the gap after it.
    fn icon_width(&self, theme: &Theme) -> f32 {
        if self.sample.is_some() {
            // The picture is as near to the edge as to the top.
            return sample_gap(theme) + color_sample::SIZE.width + theme.spacing.s
                - theme.metrics.control_padding;
        }
        self.icon
            .map_or(0.0, |_| theme.metrics.icon_size + theme.spacing.s)
    }

    /// Returns the fill; disabled choices have no message, so they are never
    /// hovered or pressed.
    const fn background(&self, theme: &Theme, state: State) -> Color {
        let colors = &theme.colors;
        match (self.selected, self.enabled) {
            (true, false) => colors.selected_disabled,
            (true, true) if state.pressed => colors.accent_pressed,
            (true, true) if state.hovered => colors.accent_hover,
            (true, true) => colors.accent,
            (false, _) if state.pressed => colors.control_pressed,
            (false, _) if state.hovered => colors.control_hover,
            (false, _) => colors.control,
        }
    }
}

/// Returns the room between the edge of a button and its small picture.
fn sample_gap(theme: &Theme) -> f32 {
    (theme.metrics.control_height - color_sample::SIZE.height) / 2.0
}

impl Draw for Choice {
    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        // Measured bold, so the buttons do not move when another is chosen.
        let style = theme.text_style(TextRole::ControlSelected);
        let label = text.measure_text(&self.label, &style, f32::INFINITY);
        let metrics = &theme.metrics;
        Size::new(
            label.width + self.icon_width(theme) + 2.0 * metrics.control_padding,
            metrics.control_height,
        )
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let background = self.background(theme, state);
        canvas.fill_rect(rect, theme.radii.medium, Fill::Solid(background));
        let style = self.text_style(theme);
        let icon_width = self.icon_width(theme);
        if let Some(glyph) = self.icon {
            let (_, icon) = rect.split_left(theme.metrics.control_padding);
            let (icon, _) = icon.split_left(theme.metrics.icon_size);
            canvas.icon(glyph, icon, theme.metrics.icon_size, style.color);
        }
        if let Some(sample) = &self.sample {
            let size = color_sample::SIZE;
            let x = rect.x + sample_gap(theme);
            let place = Rect::new(
                x,
                rect.center().y - size.height / 2.0,
                size.width,
                size.height,
            );
            if self.enabled {
                color_sample::paint(sample, place, background, canvas, theme);
            } else {
                let mut sample = sample.clone();
                for color in sample.iter_mut().flatten() {
                    *color = background.mix(*color, 0.5);
                }
                color_sample::paint(&sample, place, background, canvas, theme);
            }
        }
        let (_, label) = rect.split_left(icon_width);
        canvas.text(&self.label, label, &style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{BlendWay, DrawCall, RecordingCanvas};
    use crate::widget::test_support::{message_at, render};

    const SIZE: Size = Size::new(400.0, 32.0);

    fn dpi_choices(selected: usize) -> Choices<u32> {
        Choices::new(
            [400, 800, 1600, 3200].map(|dpi| (dpi.to_string(), dpi)),
            selected,
        )
    }

    /// Returns the icons in the order they are painted.
    fn glyphs(canvas: &RecordingCanvas) -> Vec<Glyph> {
        let calls = canvas.calls().iter();
        let icons = calls.filter_map(|call| match call {
            DrawCall::Icon { glyph, .. } => Some(*glyph),
            _ => None,
        });
        icons.collect()
    }

    fn rects(selected: usize) -> Vec<Rect> {
        let (element, _) = render(dpi_choices(selected), SIZE, None);
        element.children().iter().map(Element::rect).collect()
    }

    #[test]
    fn choices_take_a_held_key_once_only_where_it_is_wanted() {
        for (choices, expected) in [
            (dpi_choices(2), false),
            (dpi_choices(2).once_per_press(), true),
        ] {
            let element = Element::from(choices);
            let mut buttons = element.children().iter();
            assert!(buttons.all(|button| button.is_once_per_press() == expected));
        }
    }

    #[test]
    fn choices_fill_only_the_chosen_button_with_accent() {
        let colors = Theme::dark().colors;

        let (_, canvas) = render(dpi_choices(2), SIZE, None);

        assert_eq!(
            canvas.fill_colors(),
            [
                colors.control,
                colors.control,
                colors.accent,
                colors.control
            ]
        );
        assert_eq!(canvas.texts(), ["400", "800", "1600", "3200"]);
    }

    #[test]
    fn choices_are_as_wide_as_their_labels_and_do_not_move() {
        let widths: Vec<f32> = rects(0).iter().map(|rect| rect.width).collect();

        assert!(widths[0] < widths[2], "{widths:?}");
        assert_eq!(rects(0), rects(3));
    }

    #[test]
    fn choices_click_sends_message_of_button() {
        let (element, _) = render(dpi_choices(2), SIZE, None);
        let last = element.children()[3].rect().center();

        assert_eq!(message_at(&element, last), Some(3200));
    }

    #[test]
    fn choices_disabled_keep_the_choice_visible_and_send_nothing() {
        let colors = Theme::dark().colors;

        let (element, canvas) = render(dpi_choices(3).enabled(false), SIZE, None);
        let last = element.children()[3].rect().center();

        assert_eq!(message_at(&element, last), None);
        assert_eq!(canvas.fill_colors()[3], colors.selected_disabled);
    }

    #[test]
    fn choices_with_samples_paint_them_before_the_labels_and_wrap() {
        let [red, green] = [0xFF_00_00, 0x00_FF_00].map(Color::from_hex);
        let across = vec![vec![red, green]; 3];
        let down = vec![vec![red; 2], vec![green; 2]];
        let options = [("Across".to_owned(), 0), ("Down".to_owned(), 1)];
        let choices = Choices::new(options, 9).samples([across, down]);

        let (element, canvas) = render(choices, Size::new(120.0, 100.0), None);

        let buttons = [0, 1].map(|index| element.children()[index].rect());
        assert!(buttons[1].y >= buttons[0].bottom(), "{buttons:?}");
        let calls = canvas.calls().iter();
        let pictures: Vec<_> = calls
            .filter_map(|call| match call {
                DrawCall::FillBlend {
                    rect, colors, way, ..
                } => Some((*rect, colors.clone(), *way)),
                _ => None,
            })
            .collect();
        // Colors that differ in one direction only are one shape.
        assert_eq!(pictures.len(), 2, "{pictures:?}");
        for (at, way) in [(0, BlendWay::Across), (1, BlendWay::Down)] {
            assert!(buttons[at].contains(pictures[at].0.center()));
            assert_eq!(pictures[at].1, [red, green]);
            assert_eq!(pictures[at].2, way);
        }
    }

    #[test]
    fn choices_that_are_disabled_have_dim_samples() {
        let red = Color::from_hex(0xFF_00_00);
        let choices = Choices::new([("Red".to_owned(), 0)], 9).samples([vec![vec![red]]]);

        let (_, canvas) = render(choices.enabled(false), SIZE, None);

        let dim = Theme::dark().colors.control.mix(red, 0.5);
        let is_dim = |call: &DrawCall| matches!(call, DrawCall::FillBlend { colors, .. } if colors[..] == [dim]);
        assert!(canvas.calls().iter().any(is_dim));
    }

    #[test]
    fn choices_with_icons_paint_them_before_the_labels() {
        let icons = [Glyph::STOP, Glyph::PLAY, Glyph::NEXT, Glyph::MUTE];

        let (element, canvas) = render(dpi_choices(0).icons(icons.map(Some)), SIZE, None);

        assert_eq!(glyphs(&canvas), icons);
        assert!(element.children()[0].rect().width > rects(0)[0].width);
    }

    #[test]
    fn choices_in_columns_are_equally_wide_and_go_on_below() {
        let size = Size::new(400.0, 100.0);
        let (element, _) = render(dpi_choices(1).columns(3), size, None);

        let rects: Vec<_> = element.children().iter().map(Element::rect).collect();
        assert!(
            rects
                .iter()
                .all(|rect| (rect.width - rects[0].width).abs() < 0.01)
        );
        assert!(rects[2].right() > 399.0 && rects[2].y < 0.01);
        assert!(rects[3].x < 0.01 && rects[3].y > rects[0].height);
    }

    #[test]
    fn choices_without_an_icon_leave_no_place_and_shift_no_other_icon() {
        let icons = [None, Some(Glyph::PLAY), None];

        let (element, canvas) = render(dpi_choices(0).icons(icons), SIZE, None);

        assert_eq!(glyphs(&canvas), [Glyph::PLAY]);
        let widths = |rects: Vec<Rect>| rects.iter().map(|rect| rect.width).collect::<Vec<_>>();
        let plain = widths(rects(0));
        let shown = widths(element.children().iter().map(Element::rect).collect());
        assert_eq!(
            [shown[0], shown[2], shown[3]],
            [plain[0], plain[2], plain[3]]
        );
        assert!(shown[1] > plain[1]);
    }

    #[test]
    fn toggles_are_on_and_off_each_by_itself_and_do_not_move() {
        let colors = Theme::dark().colors;
        let shown = |clock: bool| {
            let toggles = Toggles::new()
                .toggle("Clock", clock, Some('c'))
                .toggle("RAM", true, Some('r'))
                .toggle("GPU", false, None);
            let (element, canvas) = render(toggles, SIZE, None);
            let rects: Vec<Rect> = element.children().iter().map(Element::rect).collect();
            let messages: Vec<Option<char>> = rects
                .iter()
                .map(|rect| message_at(&element, rect.center()))
                .collect();
            assert_eq!(messages, [Some('c'), Some('r'), None]);
            (rects, canvas.fill_colors(), glyphs(&canvas))
        };

        let (on, off) = (shown(true), shown(false));

        assert_eq!(on.1, [colors.accent, colors.accent, colors.control]);
        assert_eq!(off.1, [colors.control, colors.accent, colors.control]);
        let (check, plus) = (Glyph::CHECK, Glyph::ADD);
        assert_eq!(on.2, [check, check, plus]);
        assert_eq!(off.2, [plus, check, plus]);
        assert_eq!(on.0, off.0);
    }

    #[test]
    fn toggles_wrap_to_a_second_row_in_a_narrow_width() {
        let toggles = Toggles::new()
            .toggle("Clock", true, Some('c'))
            .toggle("Battery", true, Some('b'))
            .toggle("CPU", true, Some('p'));

        let (element, _) = render(toggles, Size::new(160.0, 120.0), None);
        let rects: Vec<Rect> = element.children().iter().map(Element::rect).collect();

        assert_eq!(rects.len(), 3);
        assert!(rects[2].y > rects[0].y);
        assert!(rects.iter().all(|rect| rect.right() <= 160.0));
    }

    #[test]
    fn choices_past_the_end_choose_none() {
        let theme = Theme::dark();

        let (_, canvas) = render(dpi_choices(4), SIZE, None);

        assert_eq!(canvas.fill_colors(), [theme.colors.control; 4]);
    }
}
