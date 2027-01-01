//! The settings of the selected mouse on the main page, and how the page
//! words the state of a device and the problems of the device worker.
//!
//! Every control sends a [`Msg`]; [`update`](crate::app::update) turns it
//! into a request for the device worker, which checks the value against
//! the device before sending it. A mouse that is not connected (asleep, off,
//! out of range) keeps its last values on screen with every control
//! disabled.

use std::rc::Rc;

use mygearpanel_core::{
    Connection, Dpi, DpiRange, LiftOff, ScrollGuard, Setting, SettingKind, SurfaceMode, SwitchMode,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Choices, Group, Note, NumberField, Slider, Switch};
use mygearpanel_ui::{Element, Length};

use crate::app::{
    AppProblem, DeviceTab, DpiAxis, HelpTopic, Model, Msg, shown_dpi_xy, shown_scroll_guard,
};
use crate::device_page::TabContent;
use crate::devices::{DeviceFailure, DeviceView, FailedAction, FailureReason, SaveFailure};
use crate::drawings::{self, PartNote, mouse};
use crate::headset_page;
use crate::keyboard_page::Drawing;
use crate::setting_rows::{NumberSteps, row_name, steps_row, with_help};

/// DPI values offered above the slider, where the device accepts them.
const DPI_PRESETS: [u32; 4] = [400, 800, 1600, 3200];

/// Digits the DPI field has room for (44 000).
const DPI_DIGITS: usize = 5;

/// Returns the settings groups of the mouse `view`.
///
/// `dpi` is the X and Y sensitivity to show: what the user asked for until
/// the device worker reports it (see `Model::pending_dpi`), else the
/// reported one. `separate_xy` says whether the user switched on separate X
/// and Y; the switch is also on while X and Y differ. `help` is the
/// explanation that is open.
pub(crate) fn settings(
    view: &DeviceView,
    dpi: Option<(Dpi, Dpi)>,
    separate_xy: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> TabContent {
    let groups = [
        dpi.and_then(|dpi| dpi_group(view, dpi, separate_xy, help, strings)),
        surface_group(view, help, strings),
        lift_off_group(view, help, strings),
    ];
    TabContent::new(groups.into_iter().flatten())
}

/// Returns the X and Y sensitivity of `view`: the saved X/Y values, or the
/// saved DPI on both axes.
pub(crate) fn dpi_xy(view: &DeviceView) -> Option<(Dpi, Dpi)> {
    let mut plain = None;
    for setting in &view.settings {
        match *setting {
            Setting::DpiXy { x, y } => return Some((x, y)),
            Setting::Dpi(dpi) => plain = Some((dpi, dpi)),
            Setting::DpiLevels(_)
            | Setting::PollingRate(_)
            | Setting::LiftOff(_)
            | Setting::Surface(_)
            | Setting::Switches(_)
            | Setting::ScrollGuard(_)
            | Setting::Lighting(_)
            | Setting::Brightness(_)
            | Setting::Sleep(_)
            | Setting::Debounce(_)
            | Setting::StoredLight(_)
            | Setting::Headset(_) => {}
        }
    }
    plain
}

/// Returns why a device cannot be used now: it is not connected, or it
/// restarts.
const fn absence(view: &DeviceView, strings: &Strings) -> &'static str {
    if view.restarts {
        strings.restarting
    } else {
        strings.not_connected
    }
}

/// Returns the drawing of the mouse `view`, the same on each of its tabs: what it is set to
/// stands on it and beside it.
pub(crate) fn drawing(model: &Model, view: &DeviceView) -> Drawing {
    let strings = model.strings();
    let supports = |kind| view.supported.contains(&kind);
    let sensitivity = drawn_dpi_xy(model, view).map(|(x, y)| {
        // Axis names are the same in every language.
        let values = if x == y {
            vec![x.get().to_string()]
        } else {
            vec![format!("X {}", x.get()), format!("Y {}", y.get())]
        };
        let note = Note::Number {
            name: strings.sensor.to_owned(),
            at: mouse::ON_PALM,
            values,
            unit: strings.unit_dpi.to_owned(),
        };
        (mouse::DPI, DeviceTab::Sensor, note)
    });
    let callout = |part, from, name: &str, value: String| {
        let name = name.to_owned();
        let note = Note::Callout { from, name, value };
        (part, DeviceTab::Buttons, note)
    };
    let wheel = supports(SettingKind::ScrollGuard).then(|| {
        let time = shown_scroll_guard(model, view).guard.ms();
        let value = time.map_or_else(|| strings.snap_tap_off.to_owned(), |ms| format!("{ms} ms"));
        callout(mouse::WHEEL, mouse::ON_WHEEL, strings.wheel_bhop, value)
    });
    let switches = view.settings.iter().find_map(|setting| match setting {
        Setting::Switches(SwitchMode::Hybrid) => Some(strings.switches_hybrid),
        Setting::Switches(SwitchMode::Optical) => Some(strings.switches_optical_short),
        _ => None,
    });
    let main_buttons = switches
        .filter(|_| supports(SettingKind::Switches))
        .map(|mode| {
            let (part, from) = (mouse::MAIN_BUTTONS, mouse::ON_MAIN_BUTTON);
            callout(part, from, strings.main_buttons_short, mode.to_owned())
        });
    let notes = [sensitivity, wheel, main_buttons].into_iter().flatten();
    let notes = notes.map(|(part, tab, note)| PartNote { part, tab, note });
    mouse::SHEET.drawing(view, drawings::mouse(view.parts), notes.collect())
}

/// Returns the X and Y sensitivity for the drawing of `view`: as on its tab, and while a slider
/// is dragged the one under its thumb.
fn drawn_dpi_xy(model: &Model, view: &DeviceView) -> Option<(Dpi, Dpi)> {
    let (x, y) = shown_dpi_xy(model, view)?;
    let dragged = model.dragged_dpi.filter(|(key, ..)| *key == view.key);
    Some(match dragged {
        Some((_, DpiAxis::Both, dpi)) => (dpi, dpi),
        Some((_, DpiAxis::X, dpi)) => (dpi, y),
        Some((_, DpiAxis::Y, dpi)) => (x, dpi),
        None => (x, y),
    })
}

/// Returns how a device is connected, or why it cannot be used now.
pub(crate) const fn connection_text(view: &DeviceView, strings: &Strings) -> &'static str {
    match view.connection {
        None => absence(view, strings),
        Some(Connection::Wired) => strings.connection_cable,
        Some(Connection::Wireless) => strings.connection_wireless,
        Some(Connection::Bluetooth) => strings.connection_bluetooth,
    }
}

/// Returns how a device is connected and its battery ("Wireless receiver · 85%"); or that it
/// is not connected and the last level of its battery.
pub(crate) fn state_line(view: &DeviceView, strings: &Strings) -> String {
    with_battery(connection_text(view, strings), view, strings)
}

/// Returns `state` of `view` with the level of its battery, if it is known: the last one if
/// it is not connected.
pub(crate) fn with_battery(state: &str, view: &DeviceView, strings: &Strings) -> String {
    battery_text(view, strings).map_or_else(
        || state.to_owned(),
        |battery| format!("{state} · {battery}"),
    )
}

/// Returns the level of the battery of `view`, if it is known: the last one if it is not connected.
fn battery_text(view: &DeviceView, strings: &Strings) -> Option<String> {
    let battery = view.battery?;
    Some(if view.connection.is_none() {
        (strings.battery_last)(battery.percent)
    } else {
        (strings.battery_level)(battery.percent, battery.charging)
    })
}

/// Returns `state`, a text about `view`, as a screen reader is told: a level alone does not say
/// that it is the one of the battery, e.g. "Wireless receiver, battery 85%".
pub(crate) fn told_state(state: &str, view: &DeviceView, strings: &Strings) -> String {
    let told = state.replace(" · ", ", ");
    match battery_text(view, strings) {
        Some(level) => {
            let whole = format!("{} {level}", strings.battery.to_lowercase());
            told.replacen(&level, &whole, 1)
        }
        None => told,
    }
}

/// Returns what stands beside the name of a device while no badge stands there in its
/// place: how full its battery is; how it is connected if it has no battery; and while it
/// is not connected the same as its [state](state_line).
pub(crate) fn head_state(view: &DeviceView, strings: &Strings) -> String {
    match view.battery {
        Some(battery) if view.connection.is_some() => {
            (strings.battery_level)(battery.percent, battery.charging)
        }
        _ => state_line(view, strings),
    }
}

/// Returns the text of a problem of the app.
pub(crate) fn problem_text(problem: AppProblem, strings: &Strings) -> String {
    match problem {
        AppProblem::NotSaved(SaveFailure::NoLocation) => strings.save_no_location.to_owned(),
        AppProblem::NotSaved(SaveFailure::Io(_)) => strings.save_failed.to_owned(),
        AppProblem::WorkerNotStarted(_) => strings.worker_failed.to_owned(),
    }
}

/// Returns the name of the setting `kind` within a sentence.
pub(crate) const fn setting_name(kind: SettingKind, strings: &Strings) -> &'static str {
    match kind {
        SettingKind::Dpi | SettingKind::DpiLevels => strings.setting_dpi,
        SettingKind::DpiXy => strings.setting_dpi_xy,
        SettingKind::PollingRate => strings.setting_polling_rate,
        SettingKind::LiftOff => strings.setting_lift_off,
        SettingKind::Surface => strings.setting_surface,
        SettingKind::Switches => strings.setting_switches,
        SettingKind::ScrollGuard => strings.setting_scroll_guard,
        SettingKind::Lighting => strings.setting_lighting,
        SettingKind::Brightness => strings.setting_brightness,
        SettingKind::Sleep => strings.setting_sleep,
        SettingKind::Debounce => strings.setting_debounce,
        SettingKind::StoredLight => strings.setting_stored_light,
        SettingKind::Headset(kind) => headset_page::failure_name(kind, strings),
    }
}

/// Returns what the device `view` did not do, and why.
pub(crate) fn failure_text(
    failure: DeviceFailure,
    view: Option<&DeviceView>,
    strings: &Strings,
) -> String {
    let setting = failure.setting;
    let setting = setting.map_or(strings.setting_all, |kind| setting_name(kind, strings));
    let action = match failure.action {
        FailedAction::Apply => (strings.failure_apply)(setting),
        FailedAction::Restore => (strings.failure_restore)(setting),
        FailedAction::Read => (strings.failure_read)(setting),
        FailedAction::TakeControl => strings.failure_take_control.to_owned(),
        FailedAction::Save => strings.failure_save.to_owned(),
        FailedAction::ChangeKeyColors => (strings.failure_apply)(strings.setting_key_colors),
        FailedAction::ChangeKeyPair => (strings.failure_apply)(strings.setting_snap_tap),
        FailedAction::ChangeStoredKey => strings.failure_change_key.to_owned(),
    };
    format!("{action} {}", reason_text(failure.reason, view, strings))
}

/// Returns the sentence about `reason`, why the device `view` did not do something.
pub(crate) fn reason_text(
    reason: FailureReason,
    view: Option<&DeviceView>,
    strings: &Strings,
) -> &'static str {
    let answers_one_computer = view.is_some_and(|view| view.answers_one_computer);
    match reason {
        FailureReason::NotConnected if answers_one_computer => strings.headset_silent,
        FailureReason::NotConnected => strings.reason_not_connected,
        FailureReason::TimedOut => strings.reason_timed_out,
        FailureReason::InvalidValue => strings.reason_invalid_value,
        FailureReason::Unsupported => strings.reason_unsupported,
        FailureReason::Protocol => strings.reason_protocol,
        FailureReason::Transport => strings.reason_transport,
        FailureReason::NoBackup => strings.reason_no_backup,
        FailureReason::ChangedMeanwhile => strings.reason_changed_meanwhile,
    }
}

/// Returns the DPI presets of the mouse `view`, which has `x` and `y`: none is chosen while X
/// and Y are apart, as the switch `separate_xy` or their values say.
pub(crate) fn dpi_presets(
    view: &DeviceView,
    (x, y): (Dpi, Dpi),
    separate_xy: bool,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let range = view.capabilities.dpi.as_ref()?;
    if !view.supported.contains(&SettingKind::Dpi) {
        return None;
    }
    let key = view.key;
    let separate = is_separate(view, (x, y), separate_xy);
    let presets: Vec<u32> = DPI_PRESETS
        .into_iter()
        .filter(|&preset| Dpi::new(preset).is_ok_and(|dpi| range.contains(dpi)))
        .collect();
    let selected = presets
        .iter()
        .position(|&preset| !separate && preset == x.get())
        .unwrap_or(presets.len());
    let presets = Choices::new(
        presets
            .into_iter()
            .map(|preset| (preset.to_string(), Msg::SetDpi(key, DpiAxis::Both, preset))),
        selected,
    )
    .enabled(view.connection.is_some());
    let title = format!("{} ({})", strings.sensitivity, strings.unit_dpi);
    Some(Element::from(presets).told_group(title))
}

/// Tells whether X and Y of `view` are shown apart.
fn is_separate(view: &DeviceView, (x, y): (Dpi, Dpi), separate_xy: bool) -> bool {
    view.supported.contains(&SettingKind::DpiXy) && (separate_xy || x != y)
}

/// Returns the sensitivity group: presets, one slider (two with separate X
/// and Y) and the X/Y switch, showing `x` and `y`.
fn dpi_group(
    view: &DeviceView,
    (x, y): (Dpi, Dpi),
    separate_xy: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let presets = dpi_presets(view, (x, y), separate_xy, strings)?;
    let enabled = view.connection.is_some();
    let range = Rc::new(view.capabilities.dpi.clone()?);
    let key = view.key;
    let has_xy = view.supported.contains(&SettingKind::DpiXy);
    let separate = is_separate(view, (x, y), separate_xy);
    let slider = |axis: DpiAxis, name: &str, value: Dpi| {
        // A screen reader also gets the unit, and what an axis alone is a value of.
        let told = match axis {
            DpiAxis::Both => name.to_owned(),
            _ => format!("{} {name}", strings.exact_value),
        };
        let label = row_name(name, enabled).told(format!("{told} ({})", strings.unit_dpi));
        Element::named(
            label,
            dpi_slider(
                &range,
                value,
                enabled,
                move |dpi| Msg::SetDpi(key, axis, dpi.get()),
                move |dpi| Msg::DragDpi(dpi.map(|dpi| (key, axis, dpi))),
            )
            // A drag ends with the mouse that it is for.
            .key((key, axis))
            .width(Length::Fill),
        )
        .key(name)
    };
    let mut group = Group::new()
        .title(format!("{} ({})", strings.sensitivity, strings.unit_dpi))
        .child(presets);
    // Axis names are the same in every language.
    group = if separate {
        group
            .child(slider(DpiAxis::X, "X", x))
            .child(slider(DpiAxis::Y, "Y", y))
    } else {
        group.child(slider(DpiAxis::Both, strings.exact_value, x))
    };
    if has_xy {
        let switch = Switch::new(strings.dpi_separate_xy, separate);
        group = group.child(if enabled {
            switch.on_toggle(Msg::SetSeparateXy(key, !separate))
        } else {
            switch
        });
    }
    let text = format!("{} {}", strings.dpi_hint, strings.values_kept_by_app);
    Some(
        with_help(
            group,
            HelpTopic::Sensitivity,
            (strings.help_for)(strings.sensitivity),
            text,
            help,
        )
        .into(),
    )
}

/// Returns a slider over the DPI values the device takes, one position per
/// value, with a field for typing a value.
///
/// `on_set` makes the message for a new value. A typed value moves to the
/// nearest value the device takes; a saved value the device does not take
/// is shown at its nearest value.
/// `on_drag` makes the one for the value under the thumb while it is dragged; `None` ends a
/// drag that changed nothing.
pub(crate) fn dpi_slider(
    range: &Rc<DpiRange>,
    value: Dpi,
    enabled: bool,
    on_set: impl Fn(Dpi) -> Msg + Copy + 'static,
    on_drag: impl Fn(Option<Dpi>) -> Msg + 'static,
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
    let dragged = Rc::clone(range);
    let cancelled = on_drag(None);
    let shown = Rc::clone(range);
    Slider::new(position, range.count(), move |position| {
        on_set(changed.get(position).unwrap_or(value))
    })
    .on_drag(move |position| on_drag(dragged.get(position)), cancelled)
    .enabled(enabled)
    .with_field(field, move |position| {
        shown.get(position).map_or(0, Dpi::get)
    })
}

/// Returns the name of `mode` on the page.
pub(crate) const fn surface_name(mode: SurfaceMode, strings: &Strings) -> &'static str {
    match mode {
        SurfaceMode::Auto => strings.surface_auto,
        SurfaceMode::Gaming => strings.surface_gaming,
        SurfaceMode::Standard => strings.surface_standard,
    }
}

/// Returns the name of `height` on the page.
pub(crate) const fn lift_off_name(height: LiftOff, strings: &Strings) -> &'static str {
    match height {
        LiftOff::Low => strings.lift_off_low,
        LiftOff::Medium => strings.lift_off_medium,
        LiftOff::High => strings.lift_off_high,
    }
}

/// Returns the name of `mode` on the page.
pub(crate) const fn switches_name(mode: SwitchMode, strings: &Strings) -> &'static str {
    match mode {
        SwitchMode::Hybrid => strings.switches_hybrid,
        SwitchMode::Optical => strings.switches_optical,
    }
}

/// Returns the choices between `options`, the names and values of one setting of `view`,
/// or `None` if it does not support it. Nothing is chosen while the value is unknown.
fn setting_choices<const N: usize>(
    view: &DeviceView,
    options: [(&str, Setting); N],
) -> Option<Choices<Msg>> {
    let kind = options.first()?.1.kind();
    if !view.supported.contains(&kind) {
        return None;
    }
    let mut settings = options.iter().map(|(_, setting)| setting);
    let selected = settings.position(|setting| view.settings.contains(setting));
    let options =
        options.map(|(name, setting)| (name.to_owned(), Msg::ApplySetting(view.key, setting)));
    let choices = Choices::new(options, selected.unwrap_or(N));
    Some(choices.enabled(view.connection.is_some()))
}

fn surface_group(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let options = [
        SurfaceMode::Auto,
        SurfaceMode::Gaming,
        SurfaceMode::Standard,
    ];
    let options = options.map(|mode| (surface_name(mode, strings), Setting::Surface(mode)));
    // The mouse stores every change.
    let choices = setting_choices(view, options)?.once_per_press();
    let group = Group::new().title(strings.surface).child(choices);
    let text = format!("{} {}", strings.surface_help, strings.stored_in_mouse);
    Some(
        with_help(
            group,
            HelpTopic::Surface,
            (strings.help_for)(strings.surface),
            text,
            help,
        )
        .into(),
    )
}

fn lift_off_group(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let options = [LiftOff::Low, LiftOff::Medium, LiftOff::High];
    let options = options.map(|height| (lift_off_name(height, strings), Setting::LiftOff(height)));
    let choices = setting_choices(view, options)?;
    let group = Group::new().title(strings.lift_off).child(choices);
    let text = format!("{} {}", strings.lift_off_hint, strings.lift_off_auto_hint);
    Some(
        with_help(
            group,
            HelpTopic::LiftOff,
            (strings.help_for)(strings.lift_off),
            text,
            help,
        )
        .into(),
    )
}

/// The filter for a single scroll step, as displayed on the page of a mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScrollGuardState {
    /// The filter now.
    pub guard: ScrollGuard,
    /// The last one with a time, for switching it on again.
    pub last: ScrollGuard,
}

/// Returns the filter for a single scroll step that `view` reported.
pub(crate) fn scroll_guard(view: &DeviceView) -> Option<ScrollGuard> {
    view.settings.iter().find_map(|setting| match setting {
        Setting::ScrollGuard(guard) => Some(*guard),
        _ => None,
    })
}

/// Returns the tab with what the buttons and the wheel of the mouse `view` do.
pub(crate) fn buttons_tab(
    view: &DeviceView,
    guard: ScrollGuardState,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> TabContent {
    let groups = [
        switches_group(view, help, strings),
        scroll_guard_group(view, guard, help, strings),
    ];
    TabContent::new(groups.into_iter().flatten())
}

fn switches_group(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let options = [SwitchMode::Hybrid, SwitchMode::Optical];
    let options = options.map(|mode| (switches_name(mode, strings), Setting::Switches(mode)));
    // The mouse stores every change.
    let choices = setting_choices(view, options)?.once_per_press();
    let group = Group::new().title(strings.main_buttons).child(choices);
    let text = format!("{} {}", strings.switches_help, strings.stored_in_mouse);
    Some(
        with_help(
            group,
            HelpTopic::Switches,
            (strings.help_for)(strings.main_buttons),
            text,
            help,
        )
        .into(),
    )
}

/// Returns the group with the filter for a single scroll step: a switch and the time,
/// which can be changed while it is on. Its height is the same either way.
fn scroll_guard_group(
    view: &DeviceView,
    state: ScrollGuardState,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    if !view.supported.contains(&SettingKind::ScrollGuard) {
        return None;
    }
    let key = view.key;
    let enabled = view.connection.is_some();
    let is_on = state.guard.ms().is_some();
    let other = if is_on { ScrollGuard::OFF } else { state.last };
    let switch = Switch::new(strings.scroll_guard, is_on).once_per_press();
    let switch = if enabled {
        switch.on_toggle(Msg::ApplySetting(key, Setting::ScrollGuard(other)))
    } else {
        switch
    };
    let steps = NumberSteps {
        min: u32::from(ScrollGuard::MIN_MS),
        max: u32::from(ScrollGuard::MAX_MS),
        step: u32::from(ScrollGuard::STEP_MS),
    };
    let ms = state.guard.ms().or(state.last.ms());
    let ms = u32::from(ms.unwrap_or(ScrollGuard::MIN_MS));
    let name = strings.scroll_guard_time;
    let time = steps_row(name, ms, steps, enabled && is_on, move |ms| {
        let ms = u16::try_from(ms).unwrap_or(ScrollGuard::MAX_MS);
        let guard = ScrollGuard::after_ms(ms).unwrap_or(ScrollGuard::DEFAULT);
        Msg::ApplySetting(key, Setting::ScrollGuard(guard))
    });
    let group = Group::new().switch(switch).child(time);
    let text = format!(
        "{} {}",
        strings.scroll_guard_help, strings.values_kept_by_app
    );
    Some(
        with_help(
            group,
            HelpTopic::ScrollGuard,
            (strings.help_for)(strings.scroll_guard),
            text,
            help,
        )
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

        let text = failure_text(failure, None, Language::English.strings());

        assert_eq!(
            text,
            "Could not change the polling rate. The device did not answer in time."
        );
    }

    #[test]
    fn failure_text_names_what_could_not_be_changed() {
        let stored_light = Some(SettingKind::StoredLight);
        for (action, setting, english, polish) in [
            (
                FailedAction::Apply,
                Some(SettingKind::Debounce),
                "debounce level",
                "filtr drgań",
            ),
            (
                FailedAction::Apply,
                stored_light,
                "light effect",
                "efekt podświetlenia",
            ),
            (
                FailedAction::ChangeKeyColors,
                None,
                "key colors",
                "kolory klawiszy",
            ),
            (
                FailedAction::ChangeKeyPair,
                None,
                "Snap Tap pair",
                "Snap Tap",
            ),
        ] {
            let failure = DeviceFailure {
                device: DeviceKey::new(0x0c45, 0x80cc),
                action,
                setting,
                reason: FailureReason::TimedOut,
            };

            let text = |language: Language| failure_text(failure, None, language.strings());

            let english = format!("Could not change the {english}.");
            assert!(text(Language::English).starts_with(&english));
            let polish = format!("Nie udało się zmienić ustawienia „{polish}”.");
            assert!(text(Language::Polish).starts_with(&polish));
        }
    }

    #[test]
    fn failure_text_of_a_stored_key_is_a_sentence_of_its_own() {
        let failure = DeviceFailure {
            device: DeviceKey::new(0x0c45, 0x80cc),
            action: FailedAction::ChangeStoredKey,
            setting: None,
            reason: FailureReason::TimedOut,
        };
        for (language, sentence) in [
            (Language::English, "Could not change what the key does."),
            (
                Language::Polish,
                "Nie udało się zmienić działania klawisza.",
            ),
        ] {
            let text = failure_text(failure, None, language.strings());
            assert!(text.starts_with(sentence), "{text}");
        }
    }

    #[test]
    fn failure_text_without_a_backup_says_that_nothing_was_changed() {
        let failure = DeviceFailure {
            device: DeviceKey::new(0x0c45, 0x80cc),
            action: FailedAction::Apply,
            setting: Some(SettingKind::Sleep),
            reason: FailureReason::NoBackup,
        };

        let text = failure_text(failure, None, Language::English.strings());

        assert!(text.ends_with(
            "The settings of the device could not be saved first, so nothing was changed."
        ));
    }

    #[test]
    fn failure_text_of_keys_that_were_changed_meanwhile_says_to_try_again() {
        let failure = DeviceFailure {
            device: DeviceKey::new(0x0c45, 0x80cc),
            action: FailedAction::ChangeKeyPair,
            setting: None,
            reason: FailureReason::ChangedMeanwhile,
        };

        let text = |language: Language| failure_text(failure, None, language.strings());

        assert_eq!(
            text(Language::English),
            "Could not change the Snap Tap pair. The keys were changed meanwhile, so nothing was \
             stored. Try again."
        );
        assert_eq!(
            text(Language::Polish),
            "Nie udało się zmienić ustawienia „Snap Tap”. Klawisze zmieniły się w \
             międzyczasie, więc nic nie zapisano. Spróbuj jeszcze raz."
        );
    }

    #[test]
    fn problem_text_of_save_failure_has_no_system_message() {
        let strings = Language::Polish.strings();

        let text = problem_text(
            AppProblem::NotSaved(SaveFailure::Io(std::io::ErrorKind::PermissionDenied)),
            strings,
        );

        assert_eq!(text, strings.save_failed);
    }
}
