//! The settings of the selected mouse on the main page, and how the page
//! words the state of a device and the problems of the device worker.
//!
//! Every control sends a [`Msg`]; [`update`](crate::app::update) turns it
//! into a request for the device worker, which checks the value against
//! the device before sending it. A mouse that is not connected (asleep, off,
//! out of range) keeps its last values on screen with every control
//! disabled.

use std::rc::Rc;

use mygearpanel_core::{Connection, Dpi, DpiRange, LiftOff, Setting, SettingKind};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Card, Label, NumberField, SegmentedControl, Slider, Switch};
use mygearpanel_ui::{Align, Element, Length, Space, TextRole};

use crate::app::{DeviceProblem, DpiAxis, Msg};
use crate::devices::{DeviceFailure, DeviceView, FailedAction, FailureReason, SaveFailure};

/// DPI values offered above the slider, where the device accepts them.
const DPI_PRESETS: [u32; 4] = [400, 800, 1600, 3200];

/// Digits the DPI field has room for (44 000).
const DPI_DIGITS: usize = 5;

/// The lift-off distances, in the order shown.
const LIFT_OFFS: [LiftOff; 3] = [LiftOff::Low, LiftOff::Medium, LiftOff::High];

/// Returns the settings cards of the mouse `view`.
///
/// `dpi` is the X and Y sensitivity to show: what the user asked for until
/// the device worker reports it (see `Model::pending_dpi`), else the
/// reported one. `separate_xy` says whether the user switched on separate X
/// and Y; the switch is also on while X and Y differ.
pub(crate) fn settings(
    view: &DeviceView,
    dpi: Option<(Dpi, Dpi)>,
    separate_xy: bool,
    strings: &Strings,
) -> Element<Msg> {
    let enabled = view.connection.is_some();
    let side: Vec<Element<Msg>> = [
        lift_off_card(view, enabled, strings),
        polling_rate_card(view, enabled, strings),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut cards = Vec::new();
    if let Some(dpi) = dpi.and_then(|dpi| dpi_card(view, dpi, separate_xy, enabled, strings)) {
        cards.push(dpi.width(Length::Fill));
    }
    if !side.is_empty() {
        cards.push(Element::column(side).spacing(Space::Xl).width(Length::Fill));
    }
    let row = Element::row(cards).spacing(Space::Xl).align(Align::Start);
    if enabled {
        return row;
    }
    Element::column(vec![
        Label::new(strings.not_connected_hint)
            .role(TextRole::Muted)
            .into(),
        row,
    ])
    .spacing(Space::M)
}

/// Returns the X and Y sensitivity of `view`: the saved X/Y values, or the
/// saved DPI on both axes.
pub(crate) fn dpi_xy(view: &DeviceView) -> Option<(Dpi, Dpi)> {
    let mut plain = None;
    for setting in &view.settings {
        match *setting {
            Setting::DpiXy { x, y } => return Some((x, y)),
            Setting::Dpi(dpi) => plain = Some((dpi, dpi)),
            Setting::PollingRate(_)
            | Setting::LiftOff(_)
            | Setting::Lighting(_)
            | Setting::Brightness(_)
            | Setting::Headset(_) => {}
        }
    }
    plain
}

/// Returns what to show next to the name of a device: not connected, its
/// battery level, or that it uses a cable. `None` when there is nothing to
/// say.
pub(crate) fn status(view: &DeviceView, strings: &Strings) -> Option<String> {
    match (view.connection, view.battery) {
        (None, _) => Some(strings.not_connected.to_owned()),
        (Some(_), Some(battery)) => {
            Some((strings.battery_level)(battery.percent, battery.charging))
        }
        (Some(Connection::Wired), None) => Some(strings.connection_cable.to_owned()),
        (Some(Connection::Wireless), None) => None,
    }
}

/// Returns the line under the name of a device: how it is connected and its
/// battery ("Wireless receiver · 85%"), or the state when it is not
/// connected.
pub(crate) fn header_line(view: &DeviceView, strings: &Strings) -> Option<String> {
    let connection = match view.connection {
        None => return status(view, strings),
        Some(Connection::Wired) => strings.connection_cable,
        Some(Connection::Wireless) => strings.connection_wireless,
    };
    Some(match view.battery {
        Some(battery) => format!(
            "{connection} · {}",
            (strings.battery_level)(battery.percent, battery.charging)
        ),
        None => connection.to_owned(),
    })
}

/// Returns the text of a problem of the device worker.
pub(crate) fn problem_text(problem: DeviceProblem, strings: &Strings) -> String {
    match problem {
        DeviceProblem::Failed(failure) => failure_text(failure, strings),
        DeviceProblem::NotSaved(SaveFailure::NoLocation) => strings.save_no_location.to_owned(),
        DeviceProblem::NotSaved(SaveFailure::Io(_)) => strings.save_failed.to_owned(),
        DeviceProblem::WorkerNotStarted(_) => strings.worker_failed.to_owned(),
    }
}

fn failure_text(failure: DeviceFailure, strings: &Strings) -> String {
    let setting = match failure.setting {
        Some(SettingKind::Dpi) => strings.setting_dpi,
        Some(SettingKind::DpiXy) => strings.setting_dpi_xy,
        Some(SettingKind::PollingRate) => strings.setting_polling_rate,
        Some(SettingKind::LiftOff) => strings.setting_lift_off,
        Some(SettingKind::Lighting) => strings.setting_lighting,
        Some(SettingKind::Brightness) => strings.setting_brightness,
        Some(SettingKind::Headset(_)) | None => strings.setting_all,
    };
    let action = match failure.action {
        FailedAction::Apply => (strings.failure_apply)(setting),
        FailedAction::Restore => (strings.failure_restore)(setting),
        FailedAction::Read => (strings.failure_read)(setting),
        FailedAction::TakeControl => strings.failure_take_control.to_owned(),
    };
    let reason = match failure.reason {
        FailureReason::NotConnected => strings.reason_not_connected,
        FailureReason::TimedOut => strings.reason_timed_out,
        FailureReason::InvalidValue => strings.reason_invalid_value,
        FailureReason::Unsupported => strings.reason_unsupported,
        FailureReason::Protocol => strings.reason_protocol,
        FailureReason::Transport => strings.reason_transport,
    };
    format!("{action} {reason}")
}

/// Returns the sensitivity card: presets, one slider (two with separate X
/// and Y) and the X/Y switch, showing `x` and `y`.
fn dpi_card(
    view: &DeviceView,
    (x, y): (Dpi, Dpi),
    separate_xy: bool,
    enabled: bool,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let range = Rc::new(view.capabilities.dpi.clone()?);
    if !view.supported.contains(&SettingKind::Dpi) {
        return None;
    }
    let key = view.key;
    let has_xy = view.capabilities.dpi_xy && view.supported.contains(&SettingKind::DpiXy);
    let separate = has_xy && (separate_xy || x != y);
    let presets: Vec<u32> = DPI_PRESETS
        .into_iter()
        .filter(|&preset| Dpi::new(preset).is_ok_and(|dpi| range.contains(dpi)))
        .collect();
    let selected = presets
        .iter()
        .position(|&preset| !separate && preset == x.get())
        .unwrap_or(presets.len());
    let presets = SegmentedControl::new(
        presets
            .into_iter()
            .map(|preset| (preset.to_string(), Msg::SetDpi(key, DpiAxis::Both, preset))),
        selected,
    )
    .enabled(enabled);
    let slider = |axis: DpiAxis, name: Option<&str>, value: Dpi| {
        let children = name
            .map(|name| Label::new(name).into())
            .into_iter()
            .chain([dpi_slider(&range, value, enabled, strings, move |dpi| {
                Msg::SetDpi(key, axis, dpi.get())
            })])
            .collect();
        Element::row(children)
            .key(name)
            .spacing(Space::M)
            .align(Align::Center)
            .width(Length::Fill)
    };
    let mut card = Card::new().title(strings.sensitivity).child(presets);
    // Axis names are the same in every language.
    card = if separate {
        card.child(slider(DpiAxis::X, Some("X"), x))
            .child(slider(DpiAxis::Y, Some("Y"), y))
    } else {
        card.child(slider(DpiAxis::Both, None, x))
    };
    if has_xy {
        let switch = Switch::new(strings.dpi_separate_xy, separate);
        card = card.child(if enabled {
            switch.on_toggle(Msg::SetSeparateXy(key, !separate))
        } else {
            switch
        });
    }
    Some(card.into())
}

/// Returns a slider over the DPI values the device takes, one position per
/// value, with a field for typing a value.
///
/// `on_set` makes the message for a new value. A typed value moves to the
/// nearest value the device takes; a saved value the device does not take
/// is shown at its nearest value.
pub(crate) fn dpi_slider(
    range: &Rc<DpiRange>,
    value: Dpi,
    enabled: bool,
    strings: &Strings,
    on_set: impl Fn(Dpi) -> Msg + Copy + 'static,
) -> Element<Msg> {
    let set = move |dpi: Dpi| (dpi != value).then(|| on_set(dpi));
    let position = range
        .index_of(value)
        .or_else(|| range.index_of(range.nearest(value.get())))
        .unwrap_or_default();
    let field = {
        let typed = Rc::clone(range);
        let stepped = Rc::clone(range);
        NumberField::new(value.get())
            .unit(strings.unit_dpi)
            .digits(DPI_DIGITS)
            .enabled(enabled)
            .on_commit(move |number| set(typed.nearest(number)))
            .on_step(move |steps| {
                let next = if steps > 0 {
                    stepped.next(value)
                } else {
                    stepped.previous(value)
                };
                next.and_then(set)
            })
    };
    let changed = Rc::clone(range);
    let shown = Rc::clone(range);
    Slider::new(position, range.count(), move |position| {
        on_set(changed.get(position).unwrap_or(value))
    })
    .enabled(enabled)
    .with_field(field, move |position| {
        shown.get(position).map_or(0, Dpi::get)
    })
}

fn lift_off_card(view: &DeviceView, enabled: bool, strings: &Strings) -> Option<Element<Msg>> {
    if !view.capabilities.lift_off || !view.supported.contains(&SettingKind::LiftOff) {
        return None;
    }
    let current = view.settings.iter().find_map(|setting| match setting {
        Setting::LiftOff(lift_off) => Some(*lift_off),
        _ => None,
    });
    let selected = LIFT_OFFS
        .iter()
        .position(|&lift_off| Some(lift_off) == current)
        .unwrap_or(LIFT_OFFS.len());
    let key = view.key;
    let options = LIFT_OFFS.map(|lift_off| {
        let name = match lift_off {
            LiftOff::Low => strings.lift_off_low,
            LiftOff::Medium => strings.lift_off_medium,
            LiftOff::High => strings.lift_off_high,
        };
        (
            name.to_owned(),
            Msg::ApplySetting(key, Setting::LiftOff(lift_off)),
        )
    });
    Some(
        Card::new()
            .title(strings.lift_off)
            .child(SegmentedControl::new(options, selected).enabled(enabled))
            .child(Label::new(strings.lift_off_hint).role(TextRole::Muted))
            .child(Label::new(strings.lift_off_auto_hint).role(TextRole::Muted))
            .into(),
    )
}

/// Returns the polling rate card with the rates the device reported for the
/// connection it uses, named under them.
fn polling_rate_card(view: &DeviceView, enabled: bool, strings: &Strings) -> Option<Element<Msg>> {
    let rates = &view.capabilities.polling_rates;
    if rates.is_empty() || !view.supported.contains(&SettingKind::PollingRate) {
        return None;
    }
    let current = view.settings.iter().find_map(|setting| match setting {
        Setting::PollingRate(rate) => Some(*rate),
        _ => None,
    });
    let selected = rates
        .iter()
        .position(|&rate| Some(rate) == current)
        .unwrap_or(rates.len());
    let key = view.key;
    let options = rates.iter().map(|&rate| {
        (
            rate.as_hz().to_string(),
            Msg::ApplySetting(key, Setting::PollingRate(rate)),
        )
    });
    let card = Card::new()
        .title(format!("{} ({})", strings.polling_rate, strings.unit_hz))
        .child(SegmentedControl::new(options, selected).enabled(enabled));
    // While not connected, the rates are those of the last connection.
    let connection = match view.last_connection {
        Connection::Wireless => strings.rates_wireless,
        Connection::Wired => strings.rates_wired,
    };
    Some(
        card.child(Label::new(connection).role(TextRole::Muted))
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;

    use super::*;
    use crate::settings_store::DeviceKey;

    #[test]
    fn failure_text_names_action_setting_and_reason() {
        let failure = DeviceFailure {
            device: DeviceKey::new(0x046d, 0xc547),
            action: FailedAction::Apply,
            setting: Some(SettingKind::PollingRate),
            reason: FailureReason::TimedOut,
        };

        let text = problem_text(DeviceProblem::Failed(failure), Language::English.strings());

        assert_eq!(
            text,
            "Could not change the polling rate. The device did not answer in time."
        );
    }

    #[test]
    fn problem_text_of_save_failure_has_no_system_message() {
        let strings = Language::Polish.strings();

        let text = problem_text(
            DeviceProblem::NotSaved(SaveFailure::Io(std::io::ErrorKind::PermissionDenied)),
            strings,
        );

        assert_eq!(text, strings.save_failed);
    }
}
