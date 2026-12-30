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
    Connection, DeviceKind, Dpi, DpiRange, LiftOff, ScrollGuard, Setting, SettingKind, SurfaceMode,
    SwitchMode,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::Element;
use mygearpanel_ui::widget::{Banner, Card, Choices, NumberField, Slider, Switch};

use crate::app::{DeviceProblem, DpiAxis, HelpTopic, Msg};
use crate::devices::{DeviceFailure, DeviceView, FailedAction, FailureReason, SaveFailure};
use crate::headset_page;
use crate::setting_rows::{NumberSteps, device_page, slider_row, steps_row, with_help};

/// DPI values offered above the slider, where the device accepts them.
const DPI_PRESETS: [u32; 4] = [400, 800, 1600, 3200];

/// Digits the DPI field has room for (44 000).
const DPI_DIGITS: usize = 5;

/// Returns the settings cards of the mouse `view`.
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
) -> Element<Msg> {
    let cards = [
        dpi.and_then(|dpi| dpi_card(view, dpi, separate_xy, help, strings)),
        surface_card(view, help, strings),
        lift_off_card(view, help, strings),
    ];
    device_page(cards.into_iter().flatten().collect(), notice(view, strings))
}

/// Returns why the settings of the mouse `view` cannot be changed, if it is away.
pub(crate) fn notice(view: &DeviceView, strings: &Strings) -> Option<Banner<Msg>> {
    let is_away = view.connection.is_none();
    is_away.then(|| Banner::warning(strings.not_connected_hint))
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

/// Returns what to show next to the name of a device: not connected, its
/// battery level, or that it uses a cable. `None` when there is nothing to
/// say.
pub(crate) fn status(view: &DeviceView, strings: &Strings) -> Option<String> {
    match (view.connection, view.battery) {
        (None, _) => Some(absence(view, strings).to_owned()),
        (Some(_), Some(battery)) => {
            Some((strings.battery_level)(battery.percent, battery.charging))
        }
        (Some(Connection::Wired), None) => Some(strings.connection_cable.to_owned()),
        (Some(Connection::Wireless | Connection::Bluetooth), None) => None,
    }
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

/// Returns the line under the name of a device: how it is connected and its
/// battery ("Wireless receiver · 85%"), and where its settings are if it
/// stores them itself; or that it is not connected and the last level of its
/// battery.
pub(crate) fn header_line(view: &DeviceView, strings: &Strings) -> String {
    let connection = connection_text(view, strings);
    if view.connection.is_none() {
        return view.battery.map_or_else(
            || connection.to_owned(),
            |battery| format!("{connection} · {}", (strings.battery_last)(battery.percent)),
        );
    }
    let battery = view
        .battery
        .map(|battery| (strings.battery_level)(battery.percent, battery.charging));
    let kept = view.keeps_settings.then(|| {
        match view.info.kind {
            DeviceKind::Headset => strings.values_kept_by_headset,
            DeviceKind::Mouse | DeviceKind::Keyboard => strings.values_kept_by_keyboard,
        }
        .to_owned()
    });
    std::iter::once(connection.to_owned())
        .chain(battery)
        .chain(kept)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Returns the text of a problem of the device worker, with the device `view` if it is
/// about one.
pub(crate) fn problem_text(
    problem: DeviceProblem,
    view: Option<&DeviceView>,
    strings: &Strings,
) -> String {
    match problem {
        DeviceProblem::Failed(failure) => failure_text(failure, view, strings),
        DeviceProblem::NotSaved(SaveFailure::NoLocation) => strings.save_no_location.to_owned(),
        DeviceProblem::NotSaved(SaveFailure::Io(_)) => strings.save_failed.to_owned(),
        DeviceProblem::WorkerNotStarted(_) => strings.worker_failed.to_owned(),
    }
}

fn failure_text(failure: DeviceFailure, view: Option<&DeviceView>, strings: &Strings) -> String {
    let setting = match failure.setting {
        Some(SettingKind::Dpi) => strings.setting_dpi,
        Some(SettingKind::DpiXy) => strings.setting_dpi_xy,
        Some(SettingKind::PollingRate) => strings.setting_polling_rate,
        Some(SettingKind::LiftOff) => strings.setting_lift_off,
        Some(SettingKind::Surface) => strings.setting_surface,
        Some(SettingKind::Switches) => strings.setting_switches,
        Some(SettingKind::ScrollGuard) => strings.setting_scroll_guard,
        Some(SettingKind::Lighting) => strings.setting_lighting,
        Some(SettingKind::Brightness) => strings.setting_brightness,
        Some(SettingKind::Sleep) => strings.setting_sleep,
        Some(SettingKind::Debounce) => strings.setting_debounce,
        Some(SettingKind::StoredLight) => strings.setting_stored_light,
        Some(SettingKind::Headset(kind)) => headset_page::failure_name(kind, strings),
        None => strings.setting_all,
    };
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

/// Returns the sensitivity card: presets, one slider (two with separate X
/// and Y) and the X/Y switch, showing `x` and `y`.
fn dpi_card(
    view: &DeviceView,
    (x, y): (Dpi, Dpi),
    separate_xy: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let enabled = view.connection.is_some();
    let range = Rc::new(view.capabilities.dpi.clone()?);
    if !view.supported.contains(&SettingKind::Dpi) {
        return None;
    }
    let key = view.key;
    let has_xy = view.supported.contains(&SettingKind::DpiXy);
    let separate = has_xy && (separate_xy || x != y);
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
    .enabled(enabled);
    let slider = |axis: DpiAxis, name: &str, value: Dpi| {
        slider_row(
            name,
            dpi_slider(&range, value, enabled, move |dpi| {
                Msg::SetDpi(key, axis, dpi.get())
            }),
        )
    };
    let mut card = Card::new()
        .title(format!("{} ({})", strings.sensitivity, strings.unit_dpi))
        .child(presets);
    // Axis names are the same in every language.
    card = if separate {
        card.child(slider(DpiAxis::X, "X", x))
            .child(slider(DpiAxis::Y, "Y", y))
    } else {
        card.child(slider(DpiAxis::Both, strings.exact_value, x))
    };
    if has_xy {
        let switch = Switch::new(strings.dpi_separate_xy, separate);
        card = card.child(if enabled {
            switch.on_toggle(Msg::SetSeparateXy(key, !separate))
        } else {
            switch
        });
    }
    let text = format!("{} {}", strings.dpi_hint, strings.values_kept_by_app);
    Some(with_help(card, HelpTopic::Sensitivity, text, help).into())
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

fn surface_card(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let options = [
        (strings.surface_auto, Setting::Surface(SurfaceMode::Auto)),
        (
            strings.surface_gaming,
            Setting::Surface(SurfaceMode::Gaming),
        ),
        (
            strings.surface_standard,
            Setting::Surface(SurfaceMode::Standard),
        ),
    ];
    // The mouse stores every change.
    let choices = setting_choices(view, options)?.once_per_press();
    let card = Card::new().title(strings.surface).child(choices);
    let text = format!("{} {}", strings.surface_help, strings.stored_in_mouse);
    Some(with_help(card, HelpTopic::Surface, text, help).into())
}

fn lift_off_card(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let options = [
        (strings.lift_off_low, Setting::LiftOff(LiftOff::Low)),
        (strings.lift_off_medium, Setting::LiftOff(LiftOff::Medium)),
        (strings.lift_off_high, Setting::LiftOff(LiftOff::High)),
    ];
    let choices = setting_choices(view, options)?;
    let card = Card::new().title(strings.lift_off).child(choices);
    let text = format!("{} {}", strings.lift_off_hint, strings.lift_off_auto_hint);
    Some(with_help(card, HelpTopic::LiftOff, text, help).into())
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
) -> Element<Msg> {
    let cards = [
        switches_card(view, help, strings),
        scroll_guard_card(view, guard, help, strings),
    ];
    device_page(cards.into_iter().flatten().collect(), notice(view, strings))
}

fn switches_card(
    view: &DeviceView,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
    let options = [
        (
            strings.switches_hybrid,
            Setting::Switches(SwitchMode::Hybrid),
        ),
        (
            strings.switches_optical,
            Setting::Switches(SwitchMode::Optical),
        ),
    ];
    // The mouse stores every change.
    let choices = setting_choices(view, options)?.once_per_press();
    let card = Card::new().title(strings.main_buttons).child(choices);
    let text = format!("{} {}", strings.switches_help, strings.stored_in_mouse);
    Some(with_help(card, HelpTopic::Switches, text, help).into())
}

/// Returns the card with the filter for a single scroll step: a switch and the time,
/// which can be changed while it is on. Its height is the same either way.
fn scroll_guard_card(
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
    let card = Card::new().switch(switch).child(time);
    let text = format!(
        "{} {}",
        strings.scroll_guard_help, strings.values_kept_by_app
    );
    Some(with_help(card, HelpTopic::ScrollGuard, text, help).into())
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

        let text = problem_text(
            DeviceProblem::Failed(failure),
            None,
            Language::English.strings(),
        );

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

            let text = |language: Language| {
                problem_text(DeviceProblem::Failed(failure), None, language.strings())
            };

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
            let text = problem_text(DeviceProblem::Failed(failure), None, language.strings());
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

        let text = problem_text(
            DeviceProblem::Failed(failure),
            None,
            Language::English.strings(),
        );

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

        let text = |language: Language| {
            problem_text(DeviceProblem::Failed(failure), None, language.strings())
        };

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
            DeviceProblem::NotSaved(SaveFailure::Io(std::io::ErrorKind::PermissionDenied)),
            None,
            strings,
        );

        assert_eq!(text, strings.save_failed);
    }
}
