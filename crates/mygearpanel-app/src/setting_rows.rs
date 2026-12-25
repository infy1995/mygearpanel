//! The parts that the pages of all devices are built from, so a mouse, a
//! keyboard and a headset look and work the same (docs/DESIGN.md, "Layout and
//! spacing").

use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Banner, Label};
use mygearpanel_ui::{Element, Length, Space, TextRole};

use crate::app::Msg;

/// Returns `cards` one below the other. When the device is not connected, a
/// note above them says why they are disabled; `note` below them says where
/// the values are kept.
pub(crate) fn device_page(
    cards: Vec<Element<Msg>>,
    note: Option<&str>,
    connected: bool,
    strings: &Strings,
) -> Element<Msg> {
    let mut parts = Vec::new();
    if !connected {
        parts.push(Banner::warning(strings.not_connected_hint).into());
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

/// Returns an explanation or a note.
pub(crate) fn muted(text: &str) -> Element<Msg> {
    Label::new(text).role(TextRole::Muted).into()
}
