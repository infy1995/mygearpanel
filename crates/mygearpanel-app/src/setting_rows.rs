//! The parts that the pages of all devices are built from, so a mouse, a
//! keyboard and a headset look and work the same (docs/DESIGN.md, "Layout and
//! spacing").

use mygearpanel_ui::widget::{Banner, Label, NumberField, Slider};
use mygearpanel_ui::{Element, Length, Space, TextRole};

use crate::app::Msg;

/// The end of a slider in percent.
const PERCENT_MAX: u8 = 100;

/// Returns `cards` one below the other. `notice` above them says why they are
/// disabled, `note` below them where the values are kept.
pub(crate) fn device_page(
    cards: Vec<Element<Msg>>,
    note: Option<&str>,
    notice: Option<&str>,
) -> Element<Msg> {
    let mut parts = Vec::new();
    if let Some(notice) = notice {
        parts.push(Banner::warning(notice).into());
    }
    parts.extend(cards);
    if let Some(note) = note {
        parts.push(muted(note));
    }
    Element::column(parts).spacing(Space::M)
}

/// Returns `slider` after its name. All names are equally wide, so the
/// sliders of a page start in one line.
pub(crate) fn slider_row(name: &str, slider: Element<Msg>) -> Element<Msg> {
    Element::row(vec![
        Element::from(Label::new(name)).width_from_theme(|theme| theme.metrics.row_label_width),
        slider.width(Length::Fill),
    ])
    .key(name)
    .spacing(Space::M)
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
    let set = move |percent: u8| (percent != value).then(|| on_set(percent));
    let field = NumberField::new(u32::from(value))
        .digits(3)
        .enabled(enabled)
        .on_commit(move |number| set(percent(number)))
        .on_step(move |steps| {
            let next = (i32::from(value) + steps).max(0).unsigned_abs();
            set(percent(next))
        });
    let slider = Slider::new(
        usize::from(value),
        usize::from(PERCENT_MAX) + 1,
        move |position| on_set(u8::try_from(position).unwrap_or(PERCENT_MAX)),
    )
    .enabled(enabled)
    .with_field(field, |position| {
        u32::try_from(position).unwrap_or(u32::from(PERCENT_MAX))
    });
    slider_row(&format!("{name} (%)"), slider)
}

/// Returns `number` in percent, at most 100.
fn percent(number: u32) -> u8 {
    u8::try_from(number).map_or(PERCENT_MAX, |percent| percent.min(PERCENT_MAX))
}

/// Returns an explanation or a note.
pub(crate) fn muted(text: &str) -> Element<Msg> {
    Label::new(text).role(TextRole::Muted).into()
}
