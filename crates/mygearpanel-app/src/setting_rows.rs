//! The parts that the pages of all devices are built from, so a mouse, a
//! keyboard and a headset look and work the same (docs/DESIGN.md, "Layout and
//! spacing").

use mygearpanel_ui::theme::Glyph;
use mygearpanel_ui::widget::{Banner, Card, Icon, IconTone, Label, NumberField, Slider};
use mygearpanel_ui::{Align, Element, Length, Space, TextRole, Theme};

use crate::app::{HelpTopic, Msg};

/// How many groups of rows stand side by side in a wide card.
const GROUPS_BESIDE: usize = 2;

/// The gap between groups that stand side by side.
const GROUP_GAP: Space = Space::Xxl;

/// The end of a slider in percent.
const PERCENT_MAX: u8 = 100;

/// Returns `cards` one below the other. `notice` above them says why they are
/// disabled.
pub(crate) fn device_page(cards: Vec<Element<Msg>>, notice: Option<Banner<Msg>>) -> Element<Msg> {
    let notice = notice.map(Element::from);
    Element::column(notice.into_iter().chain(cards).collect()).spacing(Space::M)
}

/// Returns `slider` after its name. All names are equally wide, so the
/// sliders of a page start in one line.
pub(crate) fn slider_row(name: &str, slider: Element<Msg>) -> Element<Msg> {
    named_row(name, slider.width(Length::Fill))
}

/// Returns `control` after its name. All names are equally wide, so the
/// controls of a card start in one line.
pub(crate) fn named_row(name: &str, control: Element<Msg>) -> Element<Msg> {
    Element::row(vec![
        Element::from(Label::new(name)).width_from_theme(|theme| theme.metrics.row_label_width),
        control,
    ])
    .key(name)
    .spacing(Space::M)
}

/// Returns `groups` of rows: one below the other, or two side by side in a card
/// that is wide enough, so controls stay near their names. Empty groups are left
/// out.
pub(crate) fn row_groups(groups: Vec<Vec<Element<Msg>>>) -> Element<Msg> {
    let groups = groups.into_iter().filter(|rows| !rows.is_empty());
    let groups = groups.map(|rows| Element::column(rows).spacing(Space::M));
    Element::grid(1, GROUP_GAP, groups.collect())
        .spacing(Space::M)
        .widens_to(GROUPS_BESIDE, |theme| theme.metrics.group_min_width)
}

/// Returns how wide a card must be inside for [`row_groups`] side by side.
pub(crate) fn wide_groups_width(theme: &Theme) -> f32 {
    theme.columns_width(GROUPS_BESIDE, theme.metrics.group_min_width, GROUP_GAP)
}

/// Returns `row` never wider than on a narrow page, so what is at its right end
/// stays near its name.
pub(crate) fn short_row(row: impl Into<Element<Msg>>) -> Element<Msg> {
    let row: Element<Msg> = row.into();
    row.max_width_from_theme(|theme| theme.metrics.content_max_width)
}

/// Returns the first line of a card or of a part of it: a title with what
/// belongs beside it.
pub(crate) fn titled_row(parts: Vec<Element<Msg>>) -> Element<Msg> {
    Element::row(parts).spacing(Space::S).align(Align::Center)
}

/// Returns a slider with a number field for a `value` from 0 to 100, after
/// its `name` and the unit. The unit is there and not in the field, so all
/// fields of a card are equally wide.
pub(crate) fn percent_row(
    name: &str,
    value: u8,
    enabled: bool,
    on_set: impl Fn(u8) -> Msg + Copy + 'static,
) -> Element<Msg> {
    stepped_percent_row(name, value, PERCENT_MAX, enabled, on_set)
}

/// Returns a slider with a number field for a `value` from 0 to 100 with
/// `max_step + 1` discrete positions (`0..=max_step`), after its `name` and
/// the unit.
pub(crate) fn stepped_percent_row(
    name: &str,
    value: u8,
    max_step: u8,
    enabled: bool,
    on_set: impl Fn(u8) -> Msg + Copy + 'static,
) -> Element<Msg> {
    let max_step = max_step.max(1);
    let current_step = step_of_percent(value, max_step);
    let shown = percent_of_step(current_step, max_step);
    let set = move |step: u8| {
        let next = percent_of_step(step.min(max_step), max_step);
        (next != shown).then(|| on_set(next))
    };
    let field = NumberField::new(u32::from(shown))
        .digits(3)
        .enabled(enabled)
        .on_commit(move |number| set(step_of_percent(percent(number), max_step)))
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
    .enabled(enabled)
    .with_field(field, move |position| {
        let step = u8::try_from(position).unwrap_or(max_step).min(max_step);
        u32::from(percent_of_step(step, max_step))
    });
    slider_row(&format!("{name} (%)"), slider)
}

fn step_of_percent(value: u8, max_step: u8) -> u8 {
    let value = u16::from(value.min(PERCENT_MAX));
    let max = u16::from(max_step);
    u8::try_from((value * max + 50) / 100).unwrap_or(max_step)
}

fn percent_of_step(step: u8, max_step: u8) -> u8 {
    let step = u16::from(step.min(max_step));
    let max = u16::from(max_step);
    u8::try_from((step * 100 + max / 2) / max).unwrap_or(PERCENT_MAX)
}

/// Returns `number` in percent, at most 100.
fn percent(number: u32) -> u8 {
    u8::try_from(number).map_or(PERCENT_MAX, |percent| percent.min(PERCENT_MAX))
}

/// Returns `card` with a button that shows and hides its explanation `text`;
/// `open` is the topic that is shown now.
pub(crate) fn with_help(
    card: Card<Msg>,
    topic: HelpTopic,
    text: impl Into<String>,
    open: Option<HelpTopic>,
) -> Card<Msg> {
    card.help(text, open == Some(topic), Msg::ToggleHelp(topic))
}

/// Returns a warning about the value chosen above it.
pub(crate) fn warning(text: &str) -> Element<Msg> {
    Element::row(vec![
        Icon::new(Glyph::WARNING).tone(IconTone::Warning).into(),
        Element::from(Label::new(text).role(TextRole::Warning)).width(Length::Fill),
    ])
    .spacing(Space::S)
    .align(Align::Center)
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
