//! Buttons of which one is chosen, e.g. DPI steps, or several, e.g. the values on
//! a display.

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{Color, Glyph, Space, TextRole, Theme};
use crate::widget::color_sample;
use crate::widget::face::FramedFace;
use crate::widget::help_button::popup_text;
use crate::widget::ring::{paint_gap, paint_outer_ring};

/// Values side by side, each as wide as its label; at most one is chosen.
///
/// They are joined into one control: the values lie in a shared trough, which is
/// exactly as wide as they are. Where even the whole width is too narrow for them, they go
/// on in a next line inside the trough. Choices with
/// [samples](Choices::samples) are buttons of their own, which go on in a next line too.
///
/// Clicking a value sends its message; the app then shows the new choice.
/// Disabled choices ([`Choices::enabled`]) keep the chosen one visible and
/// send nothing.
#[derive(Debug, Clone)]
pub struct Choices<Msg> {
    options: Vec<(String, Msg)>,
    told: Vec<String>,
    samples: Vec<Vec<Vec<Color>>>,
    are_samples_alone: bool,
    selected: usize,
    enabled: bool,
    once_per_press: bool,
}

impl<Msg> Choices<Msg> {
    /// Creates choices of `options` (label and message each), with option
    /// `selected` (an index into `options`) chosen. An index past the end
    /// chooses none, e.g. for a value between the options.
    pub fn new(options: impl IntoIterator<Item = (String, Msg)>, selected: usize) -> Self {
        Self {
            options: options.into_iter().collect(),
            told: Vec::new(),
            samples: Vec::new(),
            are_samples_alone: false,
            selected,
            enabled: true,
            once_per_press: false,
        }
    }

    /// Returns the choices sending once per press of a key, however long it is
    /// held, for a value whose every change costs the device something.
    #[must_use]
    pub const fn once_per_press(mut self) -> Self {
        self.once_per_press = true;
        self
    }

    /// Returns the choices with a name for a screen reader in place of each label, one for each
    /// option in its order.
    #[must_use]
    pub fn told(mut self, names: impl IntoIterator<Item = String>) -> Self {
        self.told = names.into_iter().collect();
        self
    }

    /// Returns the choices with a small picture of colors before each label, one for each
    /// option in its order: rows from top to bottom, whose colors pass into each other from
    /// left to right. The chosen button stays dark, so its picture can be seen, and gets a ring.
    /// The buttons go on in a next line where the room ends.
    #[must_use]
    pub fn samples(mut self, samples: impl IntoIterator<Item = Vec<Vec<Color>>>) -> Self {
        self.samples = samples.into_iter().collect();
        self
    }

    /// Returns the choices with their [samples](Self::samples) alone: the label of one shows
    /// above it while the mouse rests on it.
    #[must_use]
    pub const fn samples_alone(mut self) -> Self {
        self.are_samples_alone = true;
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
        let mut samples = choices.samples;
        let is_joined = samples.is_empty();
        let are_samples_alone = choices.are_samples_alone;
        let labels: Vec<String> = choices.options.iter().map(|it| it.0.clone()).collect();
        let mut told = choices.told.into_iter();
        let buttons = choices
            .options
            .into_iter()
            .enumerate()
            .map(|(index, (label, msg))| {
                let joined = is_joined.then(Joined::default);
                // Equal labels are buttons of their own, told with a number.
                let before = labels[..index].iter().filter(|it| **it == label).count();
                let mut name = told.next();
                if before > 0 {
                    let equal = name.as_ref().unwrap_or(&label);
                    name = Some(format!("{equal} ({})", before + 1));
                }
                let key = label.clone();
                let hint = are_samples_alone.then(|| label.clone());
                let button = Self::leaf(Choice {
                    label: if are_samples_alone {
                        String::new()
                    } else {
                        label
                    },
                    icon: None,
                    sample: samples.get_mut(index).map(std::mem::take),
                    selected: index == selected,
                    enabled,
                    joined,
                    kind: Kind::Choice,
                })
                .key(key);
                let button = if before > 0 {
                    button.key((&labels[index], before))
                } else {
                    button
                };
                let button = match name {
                    Some(name) => button.told(name),
                    None => button,
                };
                let button = if once_per_press {
                    button.once_per_press()
                } else {
                    button
                };
                // Also without a click: the label is all that names it.
                let button = match hint {
                    Some(hint) => button.popup_on_hover(move || popup_text(&hint), false),
                    None => button,
                };
                if enabled {
                    button.on_click(msg)
                } else {
                    button
                }
            });
        if is_joined {
            // The outer row keeps the trough as wide as its values where the
            // choices are stretched.
            let values = Self::trough(buttons.collect()).background(Trough);
            Self::row(vec![values])
        } else {
            Self::wrapping_row(buttons.collect()).spacing(Space::S)
        }
    }
}

/// One button of a row that a page puts together by itself; [`Choices`] are the first thing
/// to use. A [`Button`](crate::widget::Button) is for actions.
///
/// A button without a message ([`ChoiceButton::on_click`]) is shown disabled.
#[derive(Debug, Clone)]
pub struct ChoiceButton<Msg> {
    face: Choice,
    on_click: Option<Msg>,
}

impl<Msg> ChoiceButton<Msg> {
    /// Creates a disabled button with `label`, which `is_chosen` or not.
    pub fn new(label: impl Into<String>, is_chosen: bool) -> Self {
        Self {
            face: Choice {
                label: label.into(),
                icon: None,
                sample: None,
                selected: is_chosen,
                enabled: false,
                joined: None,
                kind: Kind::Choice,
            },
            on_click: None,
        }
    }

    /// Returns the button with `glyph` before its label.
    #[must_use]
    pub const fn icon(mut self, glyph: Glyph) -> Self {
        self.face.icon = Some(glyph);
        self
    }

    /// Returns the button as one that is on or off by itself, for a row in which several can be on
    /// at once. It looks the same; a screen reader calls it a switch.
    #[must_use]
    pub const fn switched(mut self) -> Self {
        self.face.kind = Kind::Switch;
        self
    }

    /// Returns the button sending `msg` when clicked, which enables it.
    #[must_use]
    pub fn on_click(mut self, msg: Msg) -> Self {
        self.on_click = Some(msg);
        self.face.enabled = true;
        self
    }
}

impl<Msg: 'static> From<ChoiceButton<Msg>> for Element<Msg> {
    fn from(button: ChoiceButton<Msg>) -> Self {
        let key = button.face.label.clone();
        let element = Self::leaf(button.face).key(key);
        match button.on_click {
            Some(msg) => element.on_click(msg),
            None => element,
        }
    }
}

/// Buttons side by side, each switched on or off by itself. A check mark or a plus
/// before the label tells them apart from [`Choices`], where only one is chosen.
///
/// Clicking a button sends its message; the app then shows the new state.
#[derive(Debug, Clone)]
pub struct Toggles<Msg> {
    toggles: Vec<ChoiceButton<Msg>>,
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
        let sign = if is_on { Glyph::CHECK } else { Glyph::ADD };
        let button = ChoiceButton::new(label, is_on).icon(sign).switched();
        self.toggles.push(match on_toggle {
            Some(msg) => button.on_click(msg),
            None => button,
        });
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
        let buttons = toggles.toggles.into_iter().map(Self::from);
        Self::wrapping_row(buttons.collect()).spacing(Space::S)
    }
}

/// The trough that the values of joined [`Choices`] lie in.
#[derive(Debug, Clone, Copy)]
struct Trough;

impl Draw for Trough {
    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, _state: State) {
        let fill = Fill::Solid(theme.colors.control_pressed);
        canvas.fill_rect(rect, theme.radii.medium, fill);
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling::nothing()
    }
}

/// Which ends of a line of the trough a value of joined choices is at.
#[derive(Debug, Clone, Copy, Default)]
struct Joined {
    first: bool,
    last: bool,
}

impl Joined {
    /// Returns the room of the trough left and right of the value.
    fn room(self, theme: &Theme) -> (f32, f32) {
        let room = theme.metrics.trough_room;
        let at = |is_end| if is_end { room } else { 0.0 };
        (at(self.first), at(self.last))
    }

    /// Returns the part of `rect` that the value shows itself in: the room of the trough
    /// stays around it, but all of `rect` is clicked.
    fn face(self, rect: Rect, theme: &Theme) -> Rect {
        let (left, right) = self.room(theme);
        let above = theme.metrics.trough_room;
        Rect::new(
            rect.x + left,
            rect.y + above,
            rect.width - left - right,
            rect.height - 2.0 * above,
        )
    }
}

/// What one button of [`Choices`] or [`Toggles`], or a [`ChoiceButton`], looks like.
#[derive(Debug, Clone)]
struct Choice {
    /// Empty for a picture alone.
    label: String,
    icon: Option<Glyph>,
    sample: Option<Vec<Vec<Color>>>,
    selected: bool,
    enabled: bool,
    /// Set for a value on the trough of joined choices.
    joined: Option<Joined>,
    /// A choice, or a switch for [`ChoiceButton::switched`].
    kind: Kind,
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
        let color = self.framed().map_or(color, |face| face.text_color(theme));
        TextStyle {
            color,
            ..theme.text_style(role).aligned(TextAlign::Center)
        }
    }

    /// Returns the size of the picture of colors.
    const fn sample_size(&self) -> Size {
        if self.label.is_empty() {
            color_sample::SIZE_ALONE
        } else {
            color_sample::SIZE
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

    /// Returns the face of a button with a picture of colors; the others are filled with
    /// their [background](Self::background).
    fn framed(&self) -> Option<FramedFace> {
        self.sample.as_ref().map(|_| FramedFace {
            selected: self.selected,
            enabled: self.enabled,
        })
    }

    /// Returns the fill of a value on the trough, which has none while it rests.
    fn joined_background(&self, theme: &Theme, state: State) -> Option<Color> {
        let colors = &theme.colors;
        match (self.selected, state.pressed, state.hovered) {
            (true, ..) => Some(self.background(theme, state)),
            (false, true, _) => Some(colors.control),
            (false, false, true) => Some(colors.control_hover),
            (false, false, false) => None,
        }
    }

    /// Paints a value of joined choices on `rect`.
    fn paint_joined(
        &self,
        joined: Joined,
        rect: Rect,
        canvas: &mut dyn Canvas,
        theme: &Theme,
        state: State,
    ) {
        let face = joined.face(rect, theme);
        if let Some(color) = self.joined_background(theme, state) {
            canvas.fill_rect(face, theme.radii.small, Fill::Solid(color));
        }
        canvas.text(&self.label, face, &self.text_style(theme));
    }

    /// Returns the fill of a button without such a picture; disabled choices have no
    /// message, so they are never hovered or pressed.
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
    fn show_ends(&mut self, starts: bool, ends: bool) {
        if let Some(joined) = &mut self.joined {
            (joined.first, joined.last) = (starts, ends);
        }
    }

    fn measure(&self, _available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        if self.sample.is_some() && self.label.is_empty() {
            let width = color_sample::SIZE_ALONE.width + 2.0 * sample_gap(theme);
            return Size::new(width, theme.metrics.control_height);
        }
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
        if let Some(joined) = self.joined {
            self.paint_joined(joined, rect, canvas, theme, state);
            return;
        }
        let background = if let Some(face) = self.framed() {
            face.paint(rect, canvas, theme, state);
            face.fill(state, theme)
        } else {
            let color = self.background(theme, state);
            canvas.fill_rect(rect, theme.radii.medium, Fill::Solid(color));
            color
        };
        let style = self.text_style(theme);
        let icon_width = self.icon_width(theme);
        if let Some(glyph) = self.icon {
            let (_, icon) = rect.split_left(theme.metrics.control_padding);
            let (icon, _) = icon.split_left(theme.metrics.icon_size);
            canvas.icon(glyph, icon, theme.metrics.icon_size, style.color);
        }
        if let Some(sample) = &self.sample {
            let size = self.sample_size();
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
        if !self.label.is_empty() {
            let (_, label) = rect.split_left(icon_width);
            canvas.text(&self.label, label, &style);
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        Telling {
            name: self.label.clone(),
            is_on: Some(self.selected),
            enabled: self.enabled,
            ..Telling::new(self.kind)
        }
    }

    fn paint_focus(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        let color = theme.colors.focus;
        let Some(joined) = self.joined else {
            paint_outer_ring(rect, theme.radii.medium, color, canvas, theme);
            return;
        };
        // The gap is painted, or the ring would melt into a chosen neighbor.
        let (face, radius) = (joined.face(rect, theme), theme.radii.small);
        paint_gap(face, radius, theme.colors.control_pressed, canvas, theme);
        paint_outer_ring(face, radius, color, canvas, theme);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::Program;
    use crate::canvas::{BlendWay, DrawCall, FontWeight, RecordingCanvas};
    use crate::geometry::Point;
    use crate::widget::test_support::{Look, Touch, assert_looks, look, message_at, render};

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
        values(&element).iter().map(Element::rect).collect()
    }

    /// Returns the values of joined choices, which lie in the row on the trough.
    fn values<Msg>(element: &Element<Msg>) -> &[Element<Msg>] {
        element.children()[0].children()
    }

    /// Returns seven choices, the `selected` one of them chosen, laid out `width` wide.
    fn wrapped(width: f32, selected: usize) -> (Element<u32>, RecordingCanvas) {
        let rates = [125, 250, 500, 1000, 2000, 4000, 8000];
        let choices = Choices::new(rates.map(|rate| (rate.to_string(), rate)), selected);
        render(choices, Size::new(width, 400.0), None)
    }

    /// Returns the rectangle of the trough, the first that was filled.
    fn trough(canvas: &RecordingCanvas) -> Rect {
        let mut fills = canvas.calls().iter().filter_map(|call| match call {
            DrawCall::FillRect { rect, .. } => Some(*rect),
            _ => None,
        });
        fills.next().unwrap()
    }

    #[test]
    fn equal_labels_are_two_buttons() {
        let view = |_: &usize| {
            let options = ["800", "800/1600", "800"].map(|label| (label.to_owned(), 0));
            let names = ["800", "X 800, Y 1600", "800"].map(str::to_owned);
            Choices::new(options, 2).told(names).into()
        };
        let mut program = Program::new(0, |_, _| {}, view, Theme::dark());
        program.resize(SIZE, &mut RecordingCanvas::new());

        let nodes = program.describe().nodes;

        let ids: HashSet<_> = nodes.iter().map(|node| node.id).collect();
        assert_eq!(ids.len(), 3);
        let names: Vec<_> = nodes.iter().map(|node| &*node.telling.name).collect();
        assert_eq!(names, ["800", "X 800, Y 1600", "800 (2)"]);
    }

    #[test]
    fn choices_stay_in_one_line_where_they_fit() {
        let (element, canvas) = wrapped(1000.0, 3);

        let values = values(&element);
        let top = values[0].rect().y;
        assert!(
            values
                .iter()
                .all(|value| (value.rect().y - top).abs() < 0.01)
        );
        let width: f32 = values.iter().map(|value| value.rect().width).sum();
        assert_eq!(trough(&canvas).width, width);
        assert_eq!(trough(&canvas).height, 32.0);
    }

    #[test]
    fn choices_wrap_inside_one_trough_where_the_width_is_too_narrow() {
        let (element, canvas) = wrapped(200.0, 3);

        let trough = trough(&canvas);
        let rects: Vec<Rect> = values(&element).iter().map(Element::rect).collect();
        let lines = rects
            .iter()
            .filter(|rect| (rect.x - trough.x).abs() < 0.01)
            .count();
        assert!(lines > 1, "{rects:?}");
        assert!(trough.width <= 200.0, "{trough:?}");
        let lines = f32::from(u8::try_from(lines).unwrap());
        assert_eq!(trough.height, 32.0 * lines);
        assert_eq!(rects.last().unwrap().bottom(), trough.bottom());
        for rect in &rects {
            assert!(
                rect.x >= trough.x && rect.right() <= trough.right(),
                "{rect:?}"
            );
        }
    }

    #[test]
    fn choices_that_wrap_keep_the_room_of_the_trough_at_the_ends_of_every_line() {
        let theme = Theme::dark();
        let room = theme.metrics.trough_room;
        for selected in 0..7 {
            let (element, canvas) = wrapped(200.0, selected);

            let trough = trough(&canvas);
            let mut fills = canvas.calls().iter().filter_map(|call| match call {
                DrawCall::FillRect { rect, fill, .. }
                    if *fill == Fill::Solid(theme.colors.accent) =>
                {
                    Some(*rect)
                }
                _ => None,
            });
            let face = fills.next().unwrap();
            assert!(face.x >= trough.x + room, "{selected}: {face:?}");
            assert!(
                face.right() <= trough.right() - room,
                "{selected}: {face:?}"
            );
            let value = values(&element)[selected].rect();
            assert_eq!(face.y, value.y + room);
        }
    }

    #[test]
    fn choices_that_wrap_are_each_clicked_and_reached_in_their_order() {
        let (element, _) = wrapped(200.0, 3);

        let clicked: Vec<u32> = element
            .clickable_ids()
            .into_iter()
            .map(|id| {
                let center = element.find(id).unwrap().rect().center();
                message_at(&element, center).unwrap()
            })
            .collect();

        assert_eq!(clicked, [125, 250, 500, 1000, 2000, 4000, 8000]);
    }

    #[test]
    fn choices_that_wrap_have_a_whole_focus_ring_on_every_value() {
        let theme = Theme::dark();
        let (element, _) = wrapped(200.0, 3);

        for value in values(&element) {
            let mut canvas = RecordingCanvas::new();
            value.paint_focus(&mut canvas, &theme);

            let ring = canvas.calls().iter().find_map(|call| match call {
                DrawCall::StrokeRect { rect, stroke, .. } if stroke.color == theme.colors.focus => {
                    Some(*rect)
                }
                _ => None,
            });
            let (ring, face) = (ring.unwrap(), value.rect());
            assert!(ring.x < face.x && ring.right() > face.right());
            assert!(ring.y < face.y && ring.bottom() > face.bottom());
            // The stroke, half of it outside its rectangle, does not reach the face of a value
            // on the line above or below.
            let (reach, room) = (theme.metrics.focus_width / 2.0, theme.metrics.trough_room);
            let painted = ring.inset(-reach, -reach);
            let neighbours = values(&element).iter().map(Element::rect);
            for other in neighbours.filter(|other| (other.y - face.y).abs() > 0.01) {
                let other = other.inset(0.0, room);
                assert!(
                    painted.bottom() <= other.y || painted.y >= other.bottom(),
                    "{painted:?} {other:?}"
                );
            }
        }
    }

    #[test]
    fn choices_that_wrap_in_a_named_row_make_it_as_high_as_all_their_lines() {
        let theme = Theme::dark();
        let rates = [125, 250, 500, 1000, 2000, 4000, 8000];
        let choices = Choices::new(rates.map(|rate| (rate.to_string(), rate)), 3);
        let row = Element::named(Element::spacer(), choices.into());

        let (element, _) = render(Element::column(vec![row]), Size::new(200.0, 400.0), None);

        let row = &element.children()[0];
        let control = row.children()[1].rect();
        assert!(control.height > 2.0 * theme.metrics.control_height);
        assert_eq!(row.rect().bottom(), control.bottom() + theme.spacing.xs);
    }

    #[test]
    fn choices_take_a_held_key_once_only_where_it_is_wanted() {
        for (choices, expected) in [
            (dpi_choices(2), false),
            (dpi_choices(2).once_per_press(), true),
        ] {
            let element = Element::from(choices);
            let mut buttons = values(&element).iter();
            assert!(buttons.all(|button| button.is_once_per_press() == expected));
        }
    }

    #[test]
    fn choices_fill_only_the_chosen_value_with_accent_on_the_trough() {
        let colors = Theme::dark().colors;

        let (_, canvas) = render(dpi_choices(2), SIZE, None);

        assert_eq!(
            canvas.fill_colors(),
            [colors.control_pressed, colors.accent]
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
        let last = values(&element)[3].rect().center();

        assert_eq!(message_at(&element, last), Some(3200));
    }

    #[test]
    fn choices_disabled_keep_the_choice_visible_and_send_nothing() {
        let colors = Theme::dark().colors;

        let (element, canvas) = render(dpi_choices(3).enabled(false), SIZE, None);
        let last = values(&element)[3].rect().center();

        assert_eq!(message_at(&element, last), None);
        assert_eq!(
            canvas.fill_colors(),
            [colors.control_pressed, colors.selected_disabled]
        );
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
    fn choices_with_samples_alone_are_small_and_say_their_labels_as_hints() {
        let red = vec![vec![Color::from_hex(0xFF_00_00)]];
        let options = [("Across".to_owned(), 0), ("Down".to_owned(), 1)];
        let choices = Choices::new(options, 0).samples([red.clone(), red]);

        let choices = choices.samples_alone();
        let (element, canvas) = render(choices, SIZE, None);

        assert_eq!(canvas.texts(), [""; 0]);
        let buttons = element.children();
        assert_eq!(buttons[0].rect(), Rect::new(0.0, 0.0, 40.0, 32.0));
        assert_eq!(buttons[1].rect(), Rect::new(48.0, 0.0, 40.0, 32.0));
        assert_eq!(message_at(&element, Point::new(60.0, 16.0)), Some(1));
        assert!(
            buttons
                .iter()
                .all(|button| element.hint_at(button.rect().center()) == Some(button.id()))
        );
    }

    #[test]
    fn choices_that_are_disabled_have_dim_samples() {
        let red = Color::from_hex(0xFF_00_00);
        let choices = Choices::new([("Red".to_owned(), 0)], 9).samples([vec![vec![red]]]);

        let (_, canvas) = render(choices.enabled(false), SIZE, None);

        let dim = Theme::dark().colors.control_pressed.mix(red, 0.5);
        let is_dim = |call: &DrawCall| matches!(call, DrawCall::FillBlend { colors, .. } if colors[..] == [dim]);
        assert!(canvas.calls().iter().any(is_dim));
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
    fn choice_button_has_its_icon_before_the_label_and_sends_only_when_it_can() {
        let shown = |button: ChoiceButton<i32>| {
            let row = Element::row(vec![button.into()]);
            let (row, canvas) = render(row, SIZE, None);
            let rect = row.children()[0].rect();
            (rect.width, glyphs(&canvas), message_at(&row, rect.center()))
        };
        let button = ChoiceButton::new("A and D", true);
        let with_icon = button.clone().icon(Glyph::PLAY);

        let (plain, no_glyphs, nothing) = shown(button);
        let (wider, glyphs, message) = shown(with_icon.on_click(7));

        assert!(wider > plain);
        assert_eq!((no_glyphs, nothing), (vec![], None));
        assert_eq!((glyphs, message), (vec![Glyph::PLAY], Some(7)));
    }

    #[test]
    fn choices_past_the_end_choose_none() {
        let theme = Theme::dark();

        let (_, canvas) = render(dpi_choices(4), SIZE, None);

        assert_eq!(canvas.fill_colors(), [theme.colors.control_pressed]);
    }

    #[test]
    fn joined_choices_lie_side_by_side_in_a_trough_as_wide_as_they_are() {
        let theme = Theme::dark();
        let (element, canvas) = render(dpi_choices(1), SIZE, None);

        let trough = element.children()[0].rect();
        let values = rects(1);
        assert_eq!(trough.height, theme.metrics.control_height);
        assert!(
            values
                .iter()
                .all(|value| (value.height - trough.height).abs() < 0.01)
        );
        assert_eq!(values[0].x, trough.x);
        assert_eq!(values[3].right(), trough.right());
        for pair in values.windows(2) {
            assert_eq!(pair[0].right(), pair[1].x, "{values:?}");
        }
        let DrawCall::FillRect { rect, radius, .. } = &canvas.calls()[0] else {
            panic!("{:?}", canvas.calls());
        };
        assert_eq!((*rect, *radius), (trough, theme.radii.medium));
    }

    #[test]
    fn joined_choices_keep_two_dips_of_the_trough_around_the_values() {
        let theme = Theme::dark();
        let filled = |selected: usize| {
            let (_, canvas) = render(dpi_choices(selected), SIZE, None);
            let calls = canvas.calls().iter();
            let fills = calls.filter_map(|call| match call {
                DrawCall::FillRect { rect, radius, .. } => Some((*rect, *radius)),
                _ => None,
            });
            fills.collect::<Vec<_>>()[1]
        };
        let trough = {
            let (element, _) = render(dpi_choices(0), SIZE, None);
            element.children()[0].rect()
        };

        let [(first, radius), (last, _)] = [filled(0), filled(3)];

        assert_eq!(radius, theme.radii.small);
        assert_eq!((first.x, first.y), (trough.x + 2.0, trough.y + 2.0));
        assert_eq!(first.height, 28.0);
        assert_eq!(last.right(), trough.right() - 2.0);
    }

    #[test]
    fn joined_choices_click_over_their_whole_height_and_both_ends() {
        let (element, _) = render(dpi_choices(1), SIZE, None);
        let trough = element.children()[0].rect();

        for y in [trough.y + 0.5, trough.bottom() - 0.5] {
            assert_eq!(
                message_at(&element, Point::new(trough.x + 0.5, y)),
                Some(400)
            );
            assert_eq!(
                message_at(&element, Point::new(trough.right() - 0.5, y)),
                Some(3200)
            );
        }
    }

    #[test]
    fn joined_choices_look_different_in_every_state() {
        let colors = Theme::dark().colors;
        let shown = |selected: bool, enabled, touch| {
            let choices = Choices::new([("Sunset".to_owned(), 0)], usize::from(!selected));
            look(choices.enabled(enabled), SIZE, touch)
        };
        let expected = |fill: Option<Color>, text, weight| Look {
            fills: [Some(colors.control_pressed), fill]
                .into_iter()
                .flatten()
                .collect(),
            outlines: Vec::new(),
            texts: vec![(text, weight)],
        };
        let (regular, semibold) = (FontWeight::Regular, FontWeight::Semibold);

        assert_looks(&[
            (
                "rest",
                shown(false, true, Touch::No),
                expected(None, colors.text, regular),
            ),
            (
                "hovered",
                shown(false, true, Touch::Hovered),
                expected(Some(colors.control_hover), colors.text, regular),
            ),
            (
                "pressed",
                shown(false, true, Touch::Pressed),
                expected(Some(colors.control), colors.text, regular),
            ),
            (
                "chosen",
                shown(true, true, Touch::No),
                expected(Some(colors.accent), colors.text_on_accent, semibold),
            ),
            (
                "chosen, hovered",
                shown(true, true, Touch::Hovered),
                expected(Some(colors.accent_hover), colors.text_on_accent, semibold),
            ),
            (
                "chosen, pressed",
                shown(true, true, Touch::Pressed),
                expected(Some(colors.accent_pressed), colors.text_on_accent, semibold),
            ),
            (
                "disabled",
                shown(false, false, Touch::No),
                expected(None, colors.text_muted, regular),
            ),
            (
                "disabled, chosen",
                shown(true, false, Touch::No),
                expected(Some(colors.selected_disabled), colors.text, semibold),
            ),
        ]);
    }

    #[test]
    fn joined_choices_paint_the_gap_of_the_focus_ring_in_the_color_of_the_trough() {
        let theme = Theme::dark();
        let (element, _) = render(dpi_choices(1), SIZE, None);
        let value = &values(&element)[0];
        let mut canvas = RecordingCanvas::new();

        value.paint_focus(&mut canvas, &theme);

        let face = value.rect().inset(2.0, 2.0);
        let face = Rect::new(face.x, face.y, face.width + 2.0, face.height);
        let rings: Vec<_> = canvas
            .calls()
            .iter()
            .filter_map(|call| match call {
                DrawCall::StrokeRect { rect, stroke, .. } => Some((*rect, stroke.color)),
                _ => None,
            })
            .collect();
        assert_eq!(
            rings,
            [
                (face.inset(-1.0, -1.0), theme.colors.control_pressed),
                (face.inset(-3.0, -3.0), theme.colors.focus),
            ]
        );
    }

    /// Returns what the only button looks like, without its picture.
    fn choice_look(selected: bool, with_sample: bool, enabled: bool, touch: Touch) -> Look {
        if !with_sample {
            let button = ChoiceButton::new("Sunset", selected);
            let button = if enabled { button.on_click(0) } else { button };
            return look(Element::row(vec![button.into()]), SIZE, touch);
        }
        let choices = Choices::new([("Sunset".to_owned(), 0)], usize::from(!selected))
            .samples([vec![vec![Color::from_hex(0xFF_00_00)]]]);
        look(choices.enabled(enabled), SIZE, touch)
    }

    #[test]
    fn choice_buttons_look_different_in_every_state() {
        let colors = Theme::dark().colors;
        let shown = |selected, touch| choice_look(selected, false, true, touch);
        let expected = |fill, text, weight| Look {
            fills: vec![fill],
            outlines: Vec::new(),
            texts: vec![(text, weight)],
        };
        let (regular, semibold) = (FontWeight::Regular, FontWeight::Semibold);

        assert_looks(&[
            (
                "rest",
                shown(false, Touch::No),
                expected(colors.control, colors.text, regular),
            ),
            (
                "hovered",
                shown(false, Touch::Hovered),
                expected(colors.control_hover, colors.text, regular),
            ),
            (
                "pressed",
                shown(false, Touch::Pressed),
                expected(colors.control_pressed, colors.text, regular),
            ),
            (
                "chosen",
                shown(true, Touch::No),
                expected(colors.accent, colors.text_on_accent, semibold),
            ),
            (
                "chosen, hovered",
                shown(true, Touch::Hovered),
                expected(colors.accent_hover, colors.text_on_accent, semibold),
            ),
            (
                "chosen, pressed",
                shown(true, Touch::Pressed),
                expected(colors.accent_pressed, colors.text_on_accent, semibold),
            ),
            (
                "disabled",
                choice_look(false, false, false, Touch::No),
                expected(colors.control, colors.text_muted, regular),
            ),
            (
                "disabled, chosen",
                choice_look(true, false, false, Touch::No),
                expected(colors.selected_disabled, colors.text, semibold),
            ),
        ]);
    }

    #[test]
    fn choices_with_samples_stay_dark_and_look_different_in_every_state() {
        let colors = Theme::dark().colors;
        let shown = |selected, touch| choice_look(selected, true, true, touch);
        let plain = |fill, text| Look {
            fills: vec![fill],
            outlines: Vec::new(),
            texts: vec![(text, FontWeight::Regular)],
        };
        let chosen = |fill, ring, text| Look {
            fills: vec![fill],
            outlines: vec![(ring, 2.0)],
            texts: vec![(text, FontWeight::Semibold)],
        };

        assert_looks(&[
            (
                "rest",
                shown(false, Touch::No),
                plain(colors.control_pressed, colors.text),
            ),
            (
                "hovered",
                shown(false, Touch::Hovered),
                plain(colors.control_hover, colors.text),
            ),
            (
                "pressed",
                shown(false, Touch::Pressed),
                plain(colors.control, colors.text),
            ),
            (
                "chosen",
                shown(true, Touch::No),
                chosen(colors.control, colors.accent, colors.text),
            ),
            (
                "chosen, hovered",
                shown(true, Touch::Hovered),
                chosen(colors.control_hover, colors.accent, colors.text),
            ),
            (
                "chosen, pressed",
                shown(true, Touch::Pressed),
                chosen(colors.control_pressed, colors.accent, colors.text),
            ),
            (
                "disabled",
                choice_look(false, true, false, Touch::No),
                plain(colors.control_pressed, colors.text_muted),
            ),
            (
                "disabled, chosen",
                choice_look(true, true, false, Touch::No),
                chosen(colors.control, colors.text_muted, colors.text_muted),
            ),
        ]);
    }
}
