//! The start page ("Desk" in the bar): all devices at once, each with its drawing, its state
//! and one setting.
//!
//! Everything here belongs to the device that it stands at. What a page of a device does with
//! the selected one (its tabs, its picked keys) has no place here. The drawings stand still,
//! and nothing is read for them.

use std::borrow::Cow;

use mygearpanel_core::{DeviceKind, DpiLevels, Lighting, SettingKind};
use mygearpanel_ui::widget::{DrawingButton, KEYS_BODY_MARGIN, PageHead, PartMap, ShapeMap};
use mygearpanel_ui::{DeskItem, Element, Glyph, Length, Size, Space};

use crate::app::{
    Model, Msg, asked_of_headset, bar_line, full_name, shown_dpi_levels, shown_light,
    shown_lighting, shown_on_page, told_state_lines,
};
use crate::control::Source;
use crate::device_page::{banners, profiles_of, still_map, undo_button, undo_text};
use crate::devices::DeviceView;
use crate::drawings::{self, Sheet, headset, mouse};
use crate::headset_page;
use crate::keyboard_page;
use crate::mouse_page;
use crate::stored_light_page;

/// The width that the DPI levels of a mouse need, in DIPs: at the ends of them all, around the
/// text of each, and for each character. They always have one line.
const LEVELS_ENDS: f32 = 4.0;
const LEVEL_ROOM: f32 = 28.0;
const LEVEL_CHARACTER: f32 = 8.0;

/// The least width of what stands below a drawing, in DIPs.
const SETTING_WIDTH: f32 = 216.0;

/// The size of the drawing of a keyboard with an unknown layout without its body, in the unit of
/// a layout.
const UNKNOWN_KEYBOARD: Size = Size::new(2300.0, 700.0);

/// Returns the page with the devices of `model`, of which there is one at least.
pub(crate) fn view(model: &Model) -> Element<Msg> {
    let mut views: Vec<_> = model.device_views.iter().enumerate().collect();
    views.sort_by_key(|(_, view)| match view.info.kind {
        DeviceKind::Keyboard => 0,
        DeviceKind::Mouse => 1,
        DeviceKind::Headset => 2,
    });
    let devices = views
        .iter()
        .map(|&(index, view)| device(model, index, view));
    let mut parts = banners(model, Element::from);
    // The head begins where the region does, which is where that of a device page begins. The
    // devices have more room beside them.
    let desk = Element::desk(devices.collect());
    let desk = Element::column(vec![desk]).padding(Space::Xs, Space::None);
    parts.push(desk.height(Length::Fill));
    let undo = views.iter().find_map(|&(index, view)| {
        let text = undo_text(model, view)?;
        // The button stands at no device, so it says which one.
        Some((view.key, format!("{}\n{text}", full_name(model, index))))
    });
    let head = PageHead::new(model.strings().desk).end(undo_button(undo));
    Element::column(parts)
        .spacing(Space::M)
        .padding(Space::M, Space::M)
        .scrollable()
        .scroll_name(shown_on_page(model))
        .under_head(head.into())
}

/// Returns what the drawing of `view`, the device at `index`, needs, the drawing and what
/// stands below it.
fn device(
    model: &Model,
    index: usize,
    view: &DeviceView,
) -> (DeskItem, Element<Msg>, Element<Msg>) {
    let (drawing, proportion) = drawing(model, view, view.connection.is_some());
    let kind = view.info.kind;
    let item = DeskItem {
        proportion,
        // The name and the state need room also above one short level.
        least_width: shown_dpi_levels(model, view)
            .map_or(0.0, levels_width)
            .max(SETTING_WIDTH),
        is_wide: kind == DeviceKind::Keyboard,
    };
    let name = (model.strings().open_device)(&full_name(model, index));
    let drawing = DrawingButton::new(drawing, name, Msg::SelectDevice(index));

    // The controls of a device that is away are disabled, so one that cannot be changed for
    // another reason is shown as such a one.
    let shown = if view.can_change() {
        Cow::Borrowed(view)
    } else {
        Cow::Owned(DeviceView {
            connection: None,
            ..view.clone()
        })
    };
    let name = full_name(model, index);
    let state = told_state_lines(model, index);
    let line = Element::from(bar_line(model, index));
    let line = line.told(name.clone()).told_value(state);
    let below = std::iter::once(line).chain(control(model, &shown));
    let below = Element::column(below.collect())
        .spacing(Space::Xs)
        .key(("setting", view.key))
        .told_of(name);
    (
        item,
        Element::from(drawing).key(("drawing", view.key)),
        below,
    )
}

/// Returns the drawing of `view`, as of a device that is on or off, without anything to click,
/// and its height for each DIP of its width.
fn drawing(model: &Model, view: &DeviceView, is_on: bool) -> (Element<Msg>, f32) {
    let of_shapes = |sheet: &Sheet, shapes| {
        let map = ShapeMap::new(sheet.units, shapes).enabled(is_on);
        (map.into(), sheet.units.height / sheet.units.width)
    };
    match view.info.kind {
        DeviceKind::Mouse => of_shapes(&mouse::SHEET, drawings::mouse(view.parts)),
        DeviceKind::Headset => {
            let shapes = headset_page::shapes(view, Some(headset::CUPS));
            of_shapes(&headset::SHEET, shapes)
        }
        DeviceKind::Keyboard => {
            let profiles = profiles_of(model, view);
            let map = still_map(model, view, profiles.as_ref());
            let map = map.unwrap_or_else(unknown_keyboard);
            let proportion = map.proportion();
            (map.enabled(is_on).into(), proportion)
        }
    }
}

/// Returns the drawing of a keyboard with an unknown layout: a body with the glyph of a keyboard.
fn unknown_keyboard() -> PartMap {
    let body = PartMap::new(UNKNOWN_KEYBOARD, Vec::new()).body(KEYS_BODY_MARGIN);
    body.glyph(Glyph::KEYBOARD)
}

/// Returns how wide the DPI `levels` are.
fn levels_width(levels: DpiLevels) -> f32 {
    let widths = levels.levels().iter().map(|&level| {
        let label = mouse_page::level_label(level);
        label
            .chars()
            .fold(LEVEL_ROOM, |width, _| width + LEVEL_CHARACTER)
    });
    widths.fold(LEVELS_ENDS, |all, width| all + width)
}

/// Returns the one setting of `view` on this page; `None` if it has none of those.
fn control(model: &Model, view: &DeviceView) -> Option<Element<Msg>> {
    match view.info.kind {
        DeviceKind::Mouse => {
            let levels = shown_dpi_levels(model, view)?;
            mouse_page::level_choices(view, levels, model.strings())
        }
        DeviceKind::Headset => {
            let asked = asked_of_headset(model, view.key);
            let page = headset_page::Page::new(view, &asked, None, model.strings());
            let switch = page.noise_cancellation_switch();
            let switch = switch.or_else(|| page.volume_limiter_switch());
            switch.map(Element::from)
        }
        DeviceKind::Keyboard => brightness(model, view),
    }
}

/// Returns the brightness of the lights of the keyboard `view`, if it can be set as they are
/// now.
fn brightness(model: &Model, view: &DeviceView) -> Option<Element<Msg>> {
    if let Some(light) = shown_light(model, view) {
        let can_change = view.can_change();
        return Some(stored_light_page::brightness_slider(
            view.key,
            can_change,
            light,
            model.strings(),
        ));
    }
    let shown = shown_lighting(model, view);
    let is_controlled = view.layout.is_some()
        && profiles_of(model, view).is_some_and(|profiles| profiles.source() == Source::App);
    let has_one = if is_controlled {
        keyboard_page::has_brightness(view)
    } else if view.supported.contains(&SettingKind::Lighting) {
        keyboard_page::has_lighting_brightness(view) && matches!(shown.mode, Lighting::Static(_))
    } else {
        keyboard_page::brightness(view).is_some()
    };
    has_one.then(|| keyboard_page::head_brightness(view, shown.brightness, model.strings()))
}
