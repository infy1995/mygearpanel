//! Taking the color of a key on the drawing for what the user colors.
//!
//! While [`Model::takes_color`] is set, the next click on the drawing takes a color and
//! picks nothing.

use std::sync::Arc;

use mygearpanel_core::{KeyboardLayout, PartId, RgbColor};
use mygearpanel_ui::widget::{MapPick, Picking};

use crate::app::{self, DeviceTab, Effect, Model, Page};
use crate::color_picker::{ColorPlace, ColorTarget, Picked};
use crate::control::Source;
use crate::keyboard_page::LightsView;
use crate::selection::DrawingMsg;
use crate::stored_light_page::{has_colors_in_view, key_colors_layout};

/// Asks the user for a key whose color `target` gets, or no longer for `None`.
pub(crate) fn ask(model: &mut Model, target: Option<ColorTarget>) -> Effect {
    model.takes_color = target;
    Effect::None
}

/// Takes the color of the clicked key on the drawing with `layout`, if the user is asked
/// for one. Returns `None` if `msg` does its usual work.
pub(crate) fn click(
    model: &mut Model,
    layout: &KeyboardLayout,
    msg: &DrawingMsg,
) -> Option<Effect> {
    let target = model.takes_color.as_ref()?;
    match msg {
        DrawingMsg::Pick(MapPick::Part(index)) => {
            let part = layout.parts().nth(*index)?.id;
            let (target, color) = (target.clone(), color_of(model, target, part)?);
            // The arrow keys go on from there.
            model.selection.pick(layout, &MapPick::Cursor(*index));
            let color = Picked::Exact(color);
            Some(app::pick_color(model, &target, color, Picking::Released))
        }
        // A click with a hand that is not quite still.
        DrawingMsg::Pick(MapPick::Frame { .. }) => Some(Effect::None),
        _ => None,
    }
}

/// Returns the color that the user gave `part` of the keyboard of `target`, also while
/// that shows something else.
fn color_of(model: &Model, target: &ColorTarget, part: PartId) -> Option<RgbColor> {
    if matches!(target.place.over_keys(), ColorPlace::StoredKeys(_)) {
        let (keys, _) = app::changeable_keys(model, target.device)?;
        return Some(keys.color_of(part));
    }
    let control = model.preferences.control_config(target.device);
    Some(control.color_of(part))
}

/// Stops asking for a key once what its color is for is out of view.
pub(crate) fn follow(model: &mut Model) {
    if model.takes_color.is_none() {
        return;
    }
    let in_view = target_in_view(model);
    model.takes_color.take_if(|target| {
        let is_seen = |seen: &ColorTarget| {
            seen.device == target.device && seen.place == *target.place.over_keys()
        };
        !in_view.as_ref().is_some_and(is_seen)
    });
}

/// Returns the keys whose colors the user can change on the page now.
fn target_in_view(model: &Model) -> Option<ColorTarget> {
    let view = model.device_views.get(model.selected_device)?;
    let is_open = model.page == Page::Main && app::open_tab(model) == Some(DeviceTab::Lighting);
    if !is_open || !view.can_change() {
        return None;
    }
    if view.controlled_layout().is_some() {
        let control = app::control_in_use(model, view.key);
        let lights = app::controlled_lights(model, &control);
        let is_seen = control.source == Source::App && lights.view() == LightsView::Colors;
        return is_seen.then(|| lights.parts_target(view.key));
    }
    key_colors_layout(view)?;
    let light = app::shown_light(model, view);
    has_colors_in_view(light, model.lights_view).then(|| ColorTarget {
        device: view.key,
        place: ColorPlace::StoredKeys(Arc::new(model.selection.parts().clone())),
    })
}
