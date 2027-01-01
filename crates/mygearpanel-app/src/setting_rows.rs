//! The parts that the pages of all devices are built from, so a mouse, a
//! keyboard and a headset look and work the same (docs/DESIGN.md, "Layout and
//! spacing").

use mygearpanel_core::Level;
use mygearpanel_i18n::Strings;
use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{
    Choices, Group, Icon, IconTone, Label, NumberField, ProgressBar, Slider, Tiles,
};
use mygearpanel_ui::{Align, Element, Length, Space, TextRole, Theme};

use crate::app::{HelpTopic, Msg};

/// How many short rows stand side by side on a wide panel.
const COLUMNS: usize = 2;

/// The gap between rows that stand side by side.
const COLUMN_GAP: Space = Space::Xxl;

/// The end of a slider in percent.
const PERCENT_MAX: u8 = 100;

/// What a held key does to a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeldKey {
    /// It goes on changing the value.
    Repeats,
    /// It changes the value once, because every change costs the device something.
    MovesOnce,
}

impl HeldKey {
    /// Returns `slider` with this behavior.
    pub fn slider(self, slider: Slider<Msg>) -> Slider<Msg> {
        match self {
            Self::Repeats => slider,
            Self::MovesOnce => slider.once_per_press(),
        }
    }

    /// Returns `field` with this behavior.
    pub fn field(self, field: NumberField<Msg>) -> NumberField<Msg> {
        match self {
            Self::Repeats => field,
            Self::MovesOnce => field.once_per_press(),
        }
    }

    /// Returns the choices with this behavior.
    pub fn choices(self, choices: Choices<Msg>) -> Choices<Msg> {
        match self {
            Self::Repeats => choices,
            Self::MovesOnce => choices.once_per_press(),
        }
    }

    /// Returns the tiles with this behavior.
    pub fn tiles(self, tiles: Tiles<Msg>) -> Tiles<Msg> {
        match self {
            Self::Repeats => tiles,
            Self::MovesOnce => tiles.once_per_press(),
        }
    }

    /// Returns any other control with this behavior.
    pub fn element(self, element: Element<Msg>) -> Element<Msg> {
        match self {
            Self::Repeats => element,
            Self::MovesOnce => element.once_per_press(),
        }
    }
}

/// The positions of a percentage from 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PercentSteps {
    /// The highest position, for 100 %; the lowest one, for 0 %, is 0.
    pub last: u8,
    /// Whether 0 % is something else than a low value, such as off. Then a typed
    /// number above 0 is never rounded down to it.
    pub zero_is_off: bool,
}

/// Returns a `level` that can only be seen, after its `name`: a bar and the percent. Unlike
/// [`percent_row`] it has nothing to drag.
pub(crate) fn level_row(name: &str, level: Level) -> Element<Msg> {
    let percent = level.get();
    let bar = ProgressBar::new(f32::from(percent) / f32::from(Level::MAX));
    let shown = Element::row(vec![
        Element::from(bar).width(Length::Fill),
        Label::new(format!("{percent}%")).into(),
    ])
    .spacing(Space::M)
    .align(Align::Center);
    named_row(name, shown.width(Length::Fill), true)
}

/// Returns `slider` after its name. All names are equally wide, so the
/// sliders of a page start in one line. `enabled` as in [`named_row`].
pub(crate) fn slider_row(name: &str, slider: Element<Msg>, enabled: bool) -> Element<Msg> {
    named_row(name, slider.width(Length::Fill), enabled)
}

/// The numbers that [`steps_row`] offers: from `min` to `max`, each a `step` from the
/// next one.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NumberSteps {
    pub min: u32,
    pub max: u32,
    pub step: u32,
}

impl NumberSteps {
    /// Returns the offered number nearest to `asked`.
    const fn nearest(self, asked: u32) -> u32 {
        let asked = if asked < self.min {
            self.min
        } else if asked > self.max {
            self.max
        } else {
            asked
        };
        self.min + (asked - self.min + self.step / 2) / self.step * self.step
    }

    /// Returns the number at `position`; the first one is `min`.
    fn at(self, position: usize) -> u32 {
        let position = u32::try_from(position).unwrap_or(u32::MAX);
        self.nearest(self.min.saturating_add(position.saturating_mul(self.step)))
    }

    const fn position(self, value: u32) -> usize {
        ((self.nearest(value) - self.min) / self.step) as usize
    }
}

/// Returns the labelled slider and number field for `value`, one of `steps`; `set` makes
/// the message for another one. A held key changes it once, for a setting whose every
/// change costs the device something.
pub(crate) fn steps_row(
    name: &str,
    value: u32,
    steps: NumberSteps,
    enabled: bool,
    set: impl Fn(u32) -> Msg + Copy + 'static,
) -> Element<Msg> {
    let change = move |asked: u32| {
        let asked = steps.nearest(asked);
        (asked != value).then(|| set(asked))
    };
    let digits = steps.max.to_string().len();
    let field = NumberField::new(value)
        .digits(digits)
        .enabled(enabled)
        .once_per_press()
        .on_commit(change)
        .on_step(move |by| {
            let by = by.saturating_mul(steps.step.cast_signed());
            change(value.saturating_add_signed(by))
        });
    let count = steps.position(steps.max) + 1;
    let slider = Slider::new(steps.position(value), count, move |position| {
        set(steps.at(position))
    })
    .enabled(enabled)
    .once_per_press()
    .with_field(field, move |position| steps.at(position));
    slider_row(name, slider, enabled)
}

/// Returns `control` after its name. All names are equally wide, so the
/// controls of a group start in one line; one that does not fit beside its name stands
/// below it ([`Element::named`]). The name is muted unless `enabled`: while nothing
/// of the control can be changed. What only tells something is always `enabled`.
pub(crate) fn named_row(name: &str, control: Element<Msg>, enabled: bool) -> Element<Msg> {
    Element::named(row_name(name, enabled), control).key(name)
}

/// Returns the name of a row, `enabled` as in [`named_row`], for a row of another width.
pub(crate) fn row_name(name: &str, enabled: bool) -> Element<Msg> {
    let role = if enabled {
        TextRole::Body
    } else {
        TextRole::Muted
    };
    Label::new(name).role(role).into()
}

/// Returns `rows` that are short: one below the other, or in two columns where a group is as
/// wide as it can be, so each stays near its name.
pub(crate) fn short_rows(rows: Vec<Element<Msg>>) -> Element<Msg> {
    Element::grid(1, COLUMN_GAP, rows)
        .spacing(Space::S)
        .widens_to(COLUMNS, |theme| {
            (theme.metrics.content_max_width - theme.spacing.get(COLUMN_GAP)) / 2.0
        })
}

/// Returns `left` and `right` side by side where each half has room for the field that picks a
/// color, else one below the other.
pub(crate) fn halves(left: Element<Msg>, right: Element<Msg>) -> Element<Msg> {
    Element::grid(1, COLUMN_GAP, vec![left, right])
        .spacing(Space::M)
        .widens_to(COLUMNS, |theme| theme.metrics.half_min_width)
}

/// Returns the first line of a group or of a part of it: a title with what
/// belongs beside it.
pub(crate) fn titled_row(parts: Vec<Element<Msg>>) -> Element<Msg> {
    Element::row(parts).spacing(Space::S).align(Align::Center)
}

/// Returns `text` as an explanation or a note.
pub(crate) fn muted(text: &str) -> Element<Msg> {
    Label::new(text).role(TextRole::Muted).into()
}

/// Returns `line` in the middle of the place it gets.
pub(crate) fn centered(line: Vec<Element<Msg>>) -> Element<Msg> {
    let ends = |mut line: Vec<Element<Msg>>| {
        line.insert(0, Element::spacer());
        line.push(Element::spacer());
        line
    };
    let line = titled_row(ends(line));
    Element::column(ends(vec![line]))
}

/// Returns a slider with a number field for a `value` from 0 to 100, after
/// its `name` and the unit. The unit is there and not in the field, so all
/// fields of a group are equally wide.
pub(crate) fn percent_row(
    name: &str,
    value: u8,
    enabled: bool,
    on_set: impl Fn(u8) -> Msg + Copy + 'static,
) -> Element<Msg> {
    let steps = PercentSteps {
        last: PERCENT_MAX,
        zero_is_off: false,
    };
    stepped_percent_row(name, value, steps, enabled, HeldKey::Repeats, on_set)
}

/// Returns a slider with a number field for a `value` from 0 to 100 with
/// the positions of `steps`, after its `name` and the unit. `held` says what a
/// held arrow key does.
pub(crate) fn stepped_percent_row(
    name: &str,
    value: u8,
    steps: PercentSteps,
    enabled: bool,
    held: HeldKey,
    on_set: impl Fn(u8) -> Msg + Copy + 'static,
) -> Element<Msg> {
    let slider = percent_slider(value, steps, enabled, held, None, None, on_set);
    slider_row(&format!("{name} (%)"), slider, enabled)
}

/// Returns the slider of [`stepped_percent_row`] with its field, without a name and short
/// enough for [`brightness_element`].
pub(crate) fn short_percent_slider(
    value: u8,
    steps: PercentSteps,
    enabled: bool,
    held: HeldKey,
    on_set: impl Fn(u8) -> Msg + Copy + 'static,
    strings: &Strings,
) -> Element<Msg> {
    let longest = |theme: &Theme| theme.metrics.head_slider_width;
    // The sun before it has no words.
    let name = format!("{} (%)", strings.lighting_brightness);
    percent_slider(
        value,
        steps,
        enabled,
        held,
        Some(longest),
        Some(name),
        on_set,
    )
}

/// Returns the brightness of the lights for the first row of their options: `slider` after a
/// sun, which stands for its name.
pub(crate) fn brightness_element(slider: Element<Msg>) -> Element<Msg> {
    let sun = Icon::new(Glyph::BRIGHTER).tone(IconTone::Muted);
    titled_row(vec![sun.into(), slider])
        .key("brightness")
        .width(Length::Fill)
}

fn percent_slider(
    value: u8,
    steps: PercentSteps,
    enabled: bool,
    held: HeldKey,
    longest: Option<fn(&Theme) -> f32>,
    name: Option<String>,
    on_set: impl Fn(u8) -> Msg + Copy + 'static,
) -> Element<Msg> {
    let max_step = steps.last.max(1);
    let current_step = step_of_percent(value, max_step);
    let shown = percent_of_step(current_step, max_step);
    let set = move |step: u8| {
        let next = percent_of_step(step.min(max_step), max_step);
        (next != shown).then(|| on_set(next))
    };
    let field = NumberField::new(u32::from(shown))
        .digits(3)
        .enabled(enabled)
        .on_commit(move |number| {
            let lowest = u8::from(steps.zero_is_off && number > 0);
            set(step_of_percent(percent(number), max_step).max(lowest))
        })
        .on_step(move |steps| {
            let next = (i32::from(current_step) + steps).clamp(0, i32::from(max_step));
            set(u8::try_from(next).unwrap_or(max_step))
        });
    let page = usize::from(max_step / 2).clamp(1, 10);
    let slider = Slider::new(
        usize::from(current_step),
        usize::from(max_step) + 1,
        move |position| {
            let step = u8::try_from(position).unwrap_or(max_step).min(max_step);
            on_set(percent_of_step(step, max_step))
        },
    )
    .page(page)
    .enabled(enabled);
    let slider = held.slider(slider);
    let slider = match longest {
        Some(longest) => slider.at_most(longest),
        None => slider,
    };
    let slider = match name {
        Some(name) => slider.named(name),
        None => slider,
    };
    slider.with_field(held.field(field), move |position| {
        let step = u8::try_from(position).unwrap_or(max_step).min(max_step);
        u32::from(percent_of_step(step, max_step))
    })
}

/// Maps a percent `value` (`0..=100`) to the nearest discrete step in
/// `0..=max_step`.
pub(crate) fn step_of_percent(value: u8, max_step: u8) -> u8 {
    let value = u16::from(value.min(PERCENT_MAX));
    let max = u16::from(max_step);
    u8::try_from((value * max + 50) / 100).unwrap_or(max_step)
}

/// Maps a discrete `step` in `0..=max_step` to a percent (`0..=100`).
pub(crate) fn percent_of_step(step: u8, max_step: u8) -> u8 {
    let step = u16::from(step.min(max_step));
    let max = u16::from(max_step);
    u8::try_from((step * 100 + max / 2) / max).unwrap_or(PERCENT_MAX)
}

/// Returns `number` in percent, at most 100.
fn percent(number: u32) -> u8 {
    u8::try_from(number).map_or(PERCENT_MAX, |percent| percent.min(PERCENT_MAX))
}

/// Returns `group` with a button that shows and hides its explanation `text`;
/// `open` is the topic that is shown now, and `name` is what a screen reader is told in
/// place of the button.
pub(crate) fn with_help(
    group: Group<Msg>,
    topic: HelpTopic,
    name: String,
    text: impl Into<String>,
    open: Option<HelpTopic>,
) -> Group<Msg> {
    group.help(name, text, open == Some(topic), Msg::ToggleHelp(topic))
}

/// Returns a warning about the value chosen above it.
pub(crate) fn warning(text: &str) -> Element<Msg> {
    Element::row(vec![
        Icon::new(Glyph::WARNING)
            .tone(IconTone::Warning)
            .on_first_line()
            .into(),
        Element::from(Label::new(text).role(TextRole::Warning)).width(Length::Fill),
    ])
    .spacing(Space::S)
    .align(Align::Start)
    .width(Length::Fill)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepped_percent_moves_one_hardware_level_per_step() {
        // 8 microphone levels (0..=7): level 4 is 57 %, one step up is level 5 (71 %).
        let step = step_of_percent(57, 7);
        assert_eq!(step, 4);
        assert_eq!(percent_of_step(step + 1, 7), 71);
        assert_eq!(percent_of_step(step - 1, 7), 43);

        // 4 sidetone levels (0..=3): 0 %, 33 %, 67 %, 100 %.
        assert_eq!(step_of_percent(0, 3), 0);
        assert_eq!(percent_of_step(1, 3), 33);
        assert_eq!(percent_of_step(2, 3), 67);
        assert_eq!(percent_of_step(3, 3), 100);
    }
}
