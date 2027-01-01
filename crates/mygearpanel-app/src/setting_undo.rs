//! The step back after the last change of a simple setting: a slider, a number, a switch or
//! a choice.
//!
//! Only the value before the change is kept. Whether it can come back now is asked when the
//! page is built (`undoable`), so a device that sleeps needs no care here. The colors of
//! keys have a history of their own ([`selection`](crate::selection)).

use mygearpanel_core::{HeadsetSetting, HeadsetSettingKind, ScrollGuard, Setting, SettingKind};
use mygearpanel_i18n::Strings;

use crate::app::{Model, asked_of_headset, shown_dpi_levels};
use crate::devices::{DeviceFailure, DeviceView};
use crate::headset_page;
use crate::mouse_page;
use crate::settings_store::DeviceKey;

/// The last change of a setting that can be taken back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingUndo {
    /// The device that was changed.
    device: DeviceKey,
    /// The value that was shown before the first change in a row of this setting.
    before: Setting,
    /// Whether the next change of this setting is a step of its own.
    is_over: bool,
}

impl SettingUndo {
    /// Returns the device that was changed.
    pub(crate) const fn device(self) -> DeviceKey {
        self.device
    }
}

/// Returns the value that `view` can get back with one step, if there is one now: its settings
/// can be changed, and it shows another value than before the last change.
pub(crate) fn undoable(model: &Model, view: &DeviceView) -> Option<Setting> {
    let SettingUndo { device, before, .. } = model.setting_undo?;
    if device != view.key || !view.can_change() {
        return None;
    }
    let now = shown(model, view, before.kind())?;
    (now != before).then_some(before)
}

/// Returns what the button for the step back to `before` says: the setting and its old value, as
/// the page of `view` shows it. `None` for a setting without a step back.
pub(crate) fn back_to(view: &DeviceView, before: Setting, strings: &Strings) -> Option<String> {
    let before = match before {
        Setting::DpiLevels(levels) => match levels.in_use() {
            (x, y) if x == y => Setting::Dpi(x),
            (x, y) => Setting::DpiXy { x, y },
        },
        _ => before,
    };
    let value = match before {
        Setting::Dpi(dpi) => dpi.to_string(),
        Setting::DpiXy { x, y } => format!("{} / {y}", x.get()),
        Setting::LiftOff(height) => mouse_page::lift_off_name(height, strings).to_owned(),
        Setting::Surface(mode) => mouse_page::surface_name(mode, strings).to_owned(),
        Setting::Switches(mode) => mouse_page::switches_name(mode, strings).to_owned(),
        // Units are written the same in every language.
        Setting::ScrollGuard(guard) => match guard.ms() {
            Some(ms) => format!("{ms} ms"),
            None => strings.switch_off.to_owned(),
        },
        Setting::Sleep(time) => match time.minutes() {
            Some(minutes) => format!("{minutes} min"),
            None => strings.switch_off.to_owned(),
        },
        Setting::Debounce(level) => {
            format!("{} / {}", level.get(), view.capabilities.debounce_levels?)
        }
        Setting::Headset(setting) => {
            headset_page::value_text(setting, &view.capabilities, strings)?
        }
        Setting::DpiLevels(_)
        | Setting::PollingRate(_)
        | Setting::Lighting(_)
        | Setting::Brightness(_)
        | Setting::StoredLight(_) => return None,
    };
    let name = match before {
        // Their common name does not tell which one.
        Setting::Headset(HeadsetSetting::HubLight { light, .. }) => {
            headset_page::hub_light_name(light, strings)
        }
        _ => mouse_page::setting_name(before.kind(), strings),
    };
    Some((strings.back_to)(name, &value))
}

/// Keeps what `device` shows now, before it is asked for `setting`. More changes of the same
/// setting keep the value from before the first one, until one of them brings it back or
/// [`end_step`] is called.
pub(crate) fn note_change(model: &mut Model, device: DeviceKey, setting: Setting) {
    let kind = setting.kind();
    let mut views = model.device_views.iter();
    let view = views.find(|view| view.key == device);
    let before = view
        .filter(|_| has_undo(kind))
        .and_then(|view| shown(model, view, kind));
    match model.setting_undo {
        Some(undo)
            if !undo.is_over && undo.device == device && is_same(undo.before.kind(), kind) =>
        {
            if undo.before == setting {
                model.setting_undo = None;
            }
        }
        // A click on the chosen value.
        _ if before == Some(setting) => {}
        _ => {
            model.setting_undo = before.map(|before| SettingUndo {
                device,
                before,
                is_over: false,
            });
        }
    }
}

/// Makes the next change a step of its own. A DPI level that is chosen, added or removed, and
/// axes that are split or joined, would else go back together with what was changed before.
pub(crate) const fn end_step(model: &mut Model) {
    if let Some(undo) = &mut model.setting_undo {
        undo.is_over = true;
    }
}

/// Forgets the step back if its setting is the one of `failure`.
pub(crate) fn forget_failed(model: &mut Model, failure: DeviceFailure) {
    model.setting_undo.take_if(|undo| {
        let failed = failure.setting;
        undo.device == failure.device && failed.is_some_and(|it| is_same(it, undo.before.kind()))
    });
}

/// Tells whether a change of the setting `kind` can be taken back. Lights and equalizers are
/// more than one value, a new polling rate can restart the device, and the microphone is
/// muted on the headset.
pub(crate) const fn has_undo(kind: SettingKind) -> bool {
    use HeadsetSettingKind as Kind;

    match kind {
        SettingKind::Dpi
        | SettingKind::DpiXy
        | SettingKind::DpiLevels
        | SettingKind::LiftOff
        | SettingKind::Surface
        | SettingKind::Switches
        | SettingKind::ScrollGuard
        | SettingKind::Sleep
        | SettingKind::Debounce => true,
        SettingKind::PollingRate
        | SettingKind::Lighting
        | SettingKind::Brightness
        | SettingKind::StoredLight => false,
        SettingKind::Headset(kind) => match kind {
            Kind::AutoShutOff
            | Kind::WakeOnMotion
            | Kind::MicSensitivity
            | Kind::MicMonitoring
            | Kind::NoiseGate
            | Kind::NoiseGateLevel
            | Kind::HearingBoost
            | Kind::HearingBoostMode
            | Kind::HearingBoostLevel
            | Kind::NoiseCancellation
            | Kind::NoiseCancellationBalance
            | Kind::Wheel
            | Kind::Button
            | Kind::HubLight(_)
            | Kind::VolumeLimiter
            | Kind::MuteLedBrightness
            | Kind::BluetoothOnPowerUp
            | Kind::BluetoothCallAttenuation => true,
            Kind::MicMuted | Kind::GamePreset | Kind::MicPreset | Kind::EqualizerBand(..) => false,
        },
    }
}

/// Tells whether `kind` is a sensitivity: for both axes, for each, or all levels. The page
/// shows and changes only whole levels.
const fn is_dpi(kind: SettingKind) -> bool {
    matches!(
        kind,
        SettingKind::Dpi | SettingKind::DpiXy | SettingKind::DpiLevels
    )
}

/// Tells whether `one` and `other` are the same setting: all sensitivities are.
fn is_same(one: SettingKind, other: SettingKind) -> bool {
    one == other || (is_dpi(one) && is_dpi(other))
}

/// Returns the value of the setting `kind` that the page of `view` shows: the one asked for and
/// not answered yet, else the reported one.
fn shown(model: &Model, view: &DeviceView, kind: SettingKind) -> Option<Setting> {
    if is_dpi(kind) {
        return shown_dpi_levels(model, view).map(Setting::DpiLevels);
    }
    asked(model, view.key, kind).or_else(|| reported(view, kind))
}

/// Returns the value of the setting `kind` asked of `device` that waits for its answer.
fn asked(model: &Model, device: DeviceKey, kind: SettingKind) -> Option<Setting> {
    fn of<T: Copy>(pending: &[(DeviceKey, T)], device: DeviceKey) -> Option<T> {
        let mut pending = pending.iter();
        let found = pending.find(|(key, _)| *key == device);
        found.map(|&(_, value)| value)
    }
    match kind {
        SettingKind::ScrollGuard => {
            of(&model.pending_scroll_guard, device).map(Setting::ScrollGuard)
        }
        SettingKind::Sleep => of(&model.pending_sleep, device).map(Setting::Sleep),
        SettingKind::Debounce => of(&model.pending_debounce, device).map(Setting::Debounce),
        SettingKind::Headset(_) => {
            let pending = asked_of_headset(model, device).into_iter();
            pending.map(Setting::Headset).find(|it| it.kind() == kind)
        }
        _ => None,
    }
}

/// Returns the value of the setting `kind` that `view` has, as its page shows it.
fn reported(view: &DeviceView, kind: SettingKind) -> Option<Setting> {
    match kind {
        // The mouse cannot tell it, so without a saved one it is shown off.
        SettingKind::ScrollGuard => Some(Setting::ScrollGuard(
            mouse_page::scroll_guard(view).unwrap_or(ScrollGuard::OFF),
        )),
        _ => view.settings.iter().copied().find(|it| it.kind() == kind),
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{
        AutoShutOff, Band, Brightness, DebounceLevel, Dpi, DpiLevels, Equalizer, Gain, GamePreset,
        HeadsetSetting, HubLight, Level, LiftOff, Lighting, MicPreset, PollingRate, SleepTime,
        StoredLight, SurfaceMode, SwitchMode, WheelFunction,
    };
    use mygearpanel_i18n::Language;

    use super::*;
    use crate::app::{DpiAxis, Effect, LevelChange, Msg, Page, update};
    use crate::devices::{FailedAction, FailureReason};
    use crate::profiles::ProfileMsg;
    use crate::sample::{SampleState, devices_in, sample_mouse};

    fn model_with(devices: Vec<DeviceView>) -> Model {
        let mut model = Model::default();
        update(&mut model, Msg::DevicesChanged(devices));
        model
    }

    fn dpi(value: u32) -> Dpi {
        Dpi::new(value).unwrap()
    }

    /// Returns the levels of the sample mouse with `x` and `y` for the one in use.
    fn at(x: u32, y: u32) -> Setting {
        let levels: DpiLevels = "400 800 [1600] 3200".parse().unwrap();
        Setting::DpiLevels(levels.change(dpi(x), dpi(y)))
    }

    /// Returns the levels that a mouse was asked for.
    fn pending(model: &Model) -> Vec<Setting> {
        let pending = model.pending_dpi.iter();
        pending.map(|&(_, it)| Setting::DpiLevels(it)).collect()
    }

    fn monitoring(percent: u8) -> Setting {
        Setting::Headset(HeadsetSetting::MicMonitoring(Level::new(percent).unwrap()))
    }

    /// Returns `view` after it took `setting`.
    fn with(mut view: DeviceView, setting: Setting) -> DeviceView {
        view.settings
            .retain(|it| !is_same(it.kind(), setting.kind()));
        view.settings.push(setting);
        if let Setting::DpiLevels(levels) = setting {
            let (x, y) = levels.in_use();
            view.settings
                .extend([Setting::Dpi(x), Setting::DpiXy { x, y }]);
        }
        view
    }

    /// Lets the first device of `model` report that it took `setting`.
    fn take(model: &mut Model, setting: Setting) {
        let view = with(model.device_views[0].clone(), setting);
        let key = view.key;
        update(model, Msg::DevicesChanged(vec![view]));
        update(model, Msg::SettingTaken(key, setting));
    }

    /// Changes the first device of `model`, which takes the value.
    fn change(model: &mut Model, setting: Setting) {
        let key = model.device_views[0].key;
        update(model, Msg::ApplySetting(key, setting));
        take(model, setting);
    }

    fn set_dpi(model: &mut Model, axis: DpiAxis, value: u32) {
        let key = model.device_views[0].key;
        update(model, Msg::SetDpi(key, axis, value));
    }

    /// Returns what the first device of `model` can get back.
    fn offered(model: &Model) -> Option<Setting> {
        undoable(model, &model.device_views[0])
    }

    fn undo(model: &mut Model) -> Effect {
        let key = model.device_views[0].key;
        update(model, Msg::UndoSetting(key))
    }

    fn refused(model: &Model, kind: SettingKind) -> Msg {
        Msg::ApplyFailed(DeviceFailure {
            device: model.device_views[0].key,
            action: FailedAction::Apply,
            setting: Some(kind),
            reason: FailureReason::TimedOut,
        })
    }

    #[test]
    fn dpi_changed_twice_goes_back_to_the_first() {
        let mut model = model_with(vec![sample_mouse()]);
        let key = model.device_views[0].key;
        set_dpi(&mut model, DpiAxis::Both, 800);
        assert_eq!(offered(&model), Some(at(1600, 1600)));
        take(&mut model, at(800, 800));
        assert_eq!(offered(&model), Some(at(1600, 1600)));
        set_dpi(&mut model, DpiAxis::Both, 3200);
        assert_eq!(offered(&model), Some(at(1600, 1600)));
        take(&mut model, at(3200, 3200));

        let effect = undo(&mut model);

        let first = at(1600, 1600);
        assert_eq!(effect, Effect::ApplySetting(key, first));
        assert_eq!(pending(&model), [at(1600, 1600)]);
        take(&mut model, first);
        assert_eq!(offered(&model), None);
        assert_eq!(undo(&mut model), Effect::None, "there is one step");
    }

    #[test]
    fn undo_while_the_change_waits_sends_the_old_value_last() {
        let mut model = model_with(vec![sample_mouse()]);
        let key = model.device_views[0].key;
        set_dpi(&mut model, DpiAxis::Both, 800);

        let effect = undo(&mut model);

        let first = at(1600, 1600);
        assert_eq!(effect, Effect::ApplySetting(key, first));
        // The change that waited is answered first.
        take(&mut model, at(800, 800));
        assert_eq!(pending(&model), [at(1600, 1600)]);
        assert_eq!(offered(&model), None);
        take(&mut model, first);
        assert_eq!(offered(&model), None);
    }

    #[test]
    fn value_set_back_by_hand_ends_the_step() {
        let mut model = model_with(vec![sample_mouse()]);
        // Both axes at once, then one axis that makes them equal again.
        for (axis, value) in [
            (DpiAxis::Both, 800),
            (DpiAxis::Both, 1600),
            (DpiAxis::X, 800),
            (DpiAxis::X, 1600),
        ] {
            set_dpi(&mut model, axis, value);
        }
        take(&mut model, at(1600, 1600));

        // Changed on the mouse itself.
        take(&mut model, at(3200, 3200));
        assert_eq!(offered(&model), None);

        set_dpi(&mut model, DpiAxis::Both, 400);
        assert_eq!(offered(&model), Some(at(3200, 3200)));
    }

    #[test]
    fn different_axes_come_back_as_both() {
        let axes = at(1600, 800);
        let mut model = model_with(vec![with(sample_mouse(), axes)]);
        let key = model.device_views[0].key;
        set_dpi(&mut model, DpiAxis::X, 400);
        let other = at(400, 800);
        take(&mut model, other);
        // The other axis is a change of the same setting.
        set_dpi(&mut model, DpiAxis::Y, 900);
        take(&mut model, at(400, 900));
        assert_eq!(undo(&mut model), Effect::ApplySetting(key, axes));

        let equal = at(1600, 1600);
        let mut model = model_with(vec![sample_mouse()]);
        set_dpi(&mut model, DpiAxis::X, 400);
        take(&mut model, at(400, 1600));
        assert_eq!(undo(&mut model), Effect::ApplySetting(key, equal));
    }

    fn change_level(model: &mut Model, change: LevelChange) -> Effect {
        let key = model.device_views[0].key;
        update(model, Msg::DpiLevel(key, change))
    }

    fn levels(text: &str) -> Setting {
        Setting::DpiLevels(text.parse().unwrap())
    }

    #[test]
    fn undo_of_a_chosen_level_changes_no_level() {
        // Also where the user never changed a level, so none is saved.
        let mut never_changed = sample_mouse();
        never_changed
            .settings
            .retain(|it| it.kind() != SettingKind::DpiLevels);
        for mouse in [sample_mouse(), never_changed] {
            let mut model = model_with(vec![mouse]);
            let key = model.device_views[0].key;
            change_level(&mut model, LevelChange::Choose(0));
            take(&mut model, levels("[400] 800 1600 3200"));
            let back = levels("400 800 [1600] 3200");
            assert_eq!(offered(&model), Some(back));

            assert_eq!(undo(&mut model), Effect::ApplySetting(key, back));
            take(&mut model, back);
            assert_eq!(offered(&model), None);
        }
    }

    #[test]
    fn undo_takes_back_only_the_last_change_of_the_levels() {
        let mut model = model_with(vec![sample_mouse()]);
        let key = model.device_views[0].key;
        // Level 800, a new one, 400, then 3200.
        for (asked, then, back) in [
            (
                LevelChange::Choose(1),
                "400 [800] 1600 3200",
                "400 800 [1600] 3200",
            ),
            (
                LevelChange::Add,
                "400 800 [1200] 1600 3200",
                "400 [800] 1600 3200",
            ),
            (
                LevelChange::Choose(0),
                "[400] 800 1200 1600 3200",
                "400 800 [1200] 1600 3200",
            ),
            (
                LevelChange::Choose(4),
                "400 800 1200 1600 [3200]",
                "[400] 800 1200 1600 3200",
            ),
        ] {
            change_level(&mut model, asked);
            take(&mut model, levels(then));
            assert_eq!(offered(&model), Some(levels(back)), "{asked:?}");
        }

        let back = levels("[400] 800 1200 1600 3200");
        assert_eq!(undo(&mut model), Effect::ApplySetting(key, back));
    }

    #[test]
    fn slider_after_a_level_or_the_switch_starts_a_step_of_its_own() {
        let mut model = model_with(vec![sample_mouse()]);
        let key = model.device_views[0].key;
        change_level(&mut model, LevelChange::Choose(1));
        set_dpi(&mut model, DpiAxis::Both, 900);
        set_dpi(&mut model, DpiAxis::Both, 1000);
        assert_eq!(offered(&model), Some(levels("400 [800] 1600 3200")));

        update(&mut model, Msg::SetSeparateXy(key, true));
        set_dpi(&mut model, DpiAxis::X, 1100);
        set_dpi(&mut model, DpiAxis::Y, 1200);
        assert_eq!(offered(&model), Some(levels("400 [1000] 1600 3200")));

        update(&mut model, Msg::SetSeparateXy(key, false));
        assert_eq!(offered(&model), Some(levels("400 [1100,1200] 1600 3200")));
        set_dpi(&mut model, DpiAxis::Both, 1300);
        assert_eq!(offered(&model), Some(levels("400 [1100] 1600 3200")));
    }

    #[test]
    fn joining_equal_axes_ends_the_step() {
        let mut model = model_with(vec![sample_mouse()]);
        let key = model.device_views[0].key;
        update(&mut model, Msg::SetSeparateXy(key, true));
        set_dpi(&mut model, DpiAxis::X, 1100);
        set_dpi(&mut model, DpiAxis::Y, 1100);

        let joined = update(&mut model, Msg::SetSeparateXy(key, false));
        assert_eq!(joined, Effect::None);
        set_dpi(&mut model, DpiAxis::Both, 1200);

        assert_eq!(offered(&model), Some(at(1100, 1100)));
    }

    #[test]
    fn undo_brings_a_removed_level_back() {
        let mut model = model_with(vec![sample_mouse()]);
        let key = model.device_views[0].key;
        change_level(&mut model, LevelChange::Remove);
        take(&mut model, levels("400 [800] 3200"));

        let back = levels("400 800 [1600] 3200");
        assert_eq!(undo(&mut model), Effect::ApplySetting(key, back));
    }

    #[test]
    fn late_old_report_keeps_the_right_value() {
        let mut model = model_with(vec![sample_mouse()]);
        let before = model.device_views.clone();
        set_dpi(&mut model, DpiAxis::Both, 800);
        update(&mut model, Msg::DevicesChanged(before));
        assert_eq!(offered(&model), Some(at(1600, 1600)));
        // The second change starts from what is shown, not from the old report.
        set_dpi(&mut model, DpiAxis::Both, 3200);
        take(&mut model, at(800, 800));
        assert_eq!(offered(&model), Some(at(1600, 1600)));
        take(&mut model, at(3200, 3200));
        assert_eq!(offered(&model), Some(at(1600, 1600)));

        // The same for a choice, which the page shows only once it is reported.
        let mut model = model_with(vec![sample_mouse()]);
        let surface = Setting::Surface;
        change(&mut model, surface(SurfaceMode::Gaming));
        assert_eq!(offered(&model), Some(surface(SurfaceMode::Auto)));
        let key = model.device_views[0].key;
        update(
            &mut model,
            Msg::ApplySetting(key, surface(SurfaceMode::Standard)),
        );
        assert_eq!(offered(&model), Some(surface(SurfaceMode::Auto)));
        take(&mut model, surface(SurfaceMode::Standard));
        assert_eq!(offered(&model), Some(surface(SurfaceMode::Auto)));
    }

    #[test]
    fn another_setting_takes_the_step_and_a_click_on_the_chosen_value_does_not() {
        let mut model = model_with(vec![sample_mouse()]);
        change(&mut model, Setting::LiftOff(LiftOff::High));

        change(&mut model, Setting::Surface(SurfaceMode::Auto));
        assert_eq!(offered(&model), Some(Setting::LiftOff(LiftOff::Low)));
        change(&mut model, Setting::Surface(SurfaceMode::Gaming));
        assert_eq!(offered(&model), Some(Setting::Surface(SurfaceMode::Auto)));

        // Nothing is known of what was there before.
        let mut mouse = sample_mouse();
        mouse.settings.clear();
        let mut model = model_with(vec![mouse]);
        change(&mut model, Setting::LiftOff(LiftOff::High));
        assert_eq!(offered(&model), None);
        // The filter is shown off until one is saved.
        let guard = Setting::ScrollGuard(ScrollGuard::DEFAULT);
        change(&mut model, guard);
        assert_eq!(
            offered(&model),
            Some(Setting::ScrollGuard(ScrollGuard::OFF))
        );
    }

    #[test]
    fn refused_change_and_sleep_offer_no_undo() {
        let mut model = model_with(vec![sample_mouse()]);
        change(&mut model, Setting::LiftOff(LiftOff::High));
        let other = refused(&model, SettingKind::Surface);
        update(&mut model, other);
        assert!(offered(&model).is_some(), "another setting failed");
        let failed = refused(&model, SettingKind::LiftOff);
        update(&mut model, failed);
        assert_eq!(offered(&model), None);

        for kind in [SettingKind::Dpi, SettingKind::DpiXy, SettingKind::DpiLevels] {
            let mut model = model_with(vec![sample_mouse()]);
            set_dpi(&mut model, DpiAxis::Both, 800);
            take(&mut model, at(800, 800));
            let failed = refused(&model, kind);
            update(&mut model, failed);
            assert_eq!(offered(&model), None, "{kind:?}");
        }

        // A refused step back leaves the new value, and nothing to take back.
        let mut model = model_with(vec![sample_mouse()]);
        set_dpi(&mut model, DpiAxis::Both, 800);
        take(&mut model, at(800, 800));
        undo(&mut model);
        let failed = refused(&model, SettingKind::Dpi);
        update(&mut model, failed);
        assert_eq!(pending(&model), []);
        assert_eq!(model.failures.len(), 1);
        assert_eq!(offered(&model), None);
    }

    #[test]
    fn undo_is_back_after_waking() {
        let mut model = model_with(vec![sample_mouse()]);
        change(&mut model, Setting::LiftOff(LiftOff::High));
        let awake = model.device_views[0].clone();
        let mut asleep = awake.clone();
        asleep.connection = None;
        let mut closed = awake.clone();
        closed.takes_settings = false;

        for away in [asleep, closed] {
            update(&mut model, Msg::DevicesChanged(vec![away]));
            assert_eq!(offered(&model), None);
            assert_eq!(undo(&mut model), Effect::None);
            update(&mut model, Msg::DevicesChanged(vec![awake.clone()]));
            assert_eq!(offered(&model), Some(Setting::LiftOff(LiftOff::Low)));
        }
    }

    #[test]
    fn rounded_headset_level_can_be_undone() {
        let headset = devices_in(SampleState::Headset).remove(0);
        let mut model = model_with(vec![with(headset.clone(), monitoring(30))]);
        update(&mut model, Msg::ApplySetting(headset.key, monitoring(55)));
        update(
            &mut model,
            Msg::DevicesChanged(vec![with(headset.clone(), monitoring(60))]),
        );
        assert_eq!(offered(&model), Some(monitoring(30)));
        update(&mut model, Msg::SettingTaken(headset.key, monitoring(55)));
        assert_eq!(offered(&model), Some(monitoring(30)));

        let effect = undo(&mut model);

        assert_eq!(effect, Effect::ApplySetting(headset.key, monitoring(30)));
        assert_eq!(asked_of_headset(&model, headset.key).len(), 1);
    }

    #[test]
    fn other_tab_device_or_profile_ends_undo() {
        let headset = devices_in(SampleState::Headset).remove(0);
        for msg in [
            Msg::SelectTab(1),
            Msg::SelectDevice(1),
            Msg::ShowPage(Page::Settings),
        ] {
            let mouse = with(sample_mouse(), Setting::LiftOff(LiftOff::Low));
            let mut model = model_with(vec![mouse.clone(), headset.clone()]);
            let high = Setting::LiftOff(LiftOff::High);
            update(&mut model, Msg::ApplySetting(mouse.key, high));
            let views = vec![with(mouse, high), headset.clone()];
            update(&mut model, Msg::DevicesChanged(views));
            assert!(offered(&model).is_some());
            assert_eq!(undoable(&model, &model.device_views[1]), None);

            update(&mut model, msg.clone());

            assert_eq!(offered(&model), None, "{msg:?}");
        }

        let mut keyboard = devices_in(SampleState::KeyboardControlled).remove(0);
        keyboard.supported.push(SettingKind::Sleep);
        let key = keyboard.key;
        let keyboard = with(keyboard, Setting::Sleep(SleepTime::DEFAULT));
        let mut model = model_with(vec![keyboard]);
        for msg in crate::sample::steps_in(SampleState::KeyboardControlled) {
            update(&mut model, msg);
        }
        change(&mut model, Setting::Sleep(SleepTime::NEVER));
        assert!(offered(&model).is_some());
        update(&mut model, Msg::Profile(key, ProfileMsg::Add));
        assert_eq!(offered(&model), None);
    }

    #[test]
    fn click_that_changes_nothing_keeps_undo() {
        let custom = Setting::Headset(HeadsetSetting::MicPreset(MicPreset::Custom));
        let mut headset = devices_in(SampleState::Headset).remove(0);
        headset.custom_curves = vec![Equalizer::Mic];
        let key = headset.key;
        let mut model = model_with(vec![with(with(headset, custom), monitoring(30))]);
        change(&mut model, monitoring(60));

        update(&mut model, Msg::SelectTab(0));
        assert_eq!(offered(&model), Some(monitoring(30)));

        let effect = update(&mut model, Msg::ApplySetting(key, custom));
        assert!(matches!(effect, Effect::None));
        assert_eq!(offered(&model), Some(monitoring(30)));
    }

    #[test]
    fn lights_presets_and_bands_offer_no_undo() {
        let light: StoredLight = "on wave 100 3 right rainbow".parse().unwrap();
        let keyboard = [
            Setting::Lighting(Lighting::Onboard),
            Setting::Brightness(Brightness::new(40).unwrap()),
            Setting::StoredLight(light),
            Setting::PollingRate(PollingRate::Hz125),
        ];
        let band = |tenths| HeadsetSetting::EqualizerBand {
            equalizer: Equalizer::Game,
            band: Band::all().next().unwrap(),
            gain: Gain::new(tenths).unwrap(),
            frequency_hz: None,
        };
        let headset = [
            HeadsetSetting::GamePreset(GamePreset::Bass),
            HeadsetSetting::MicPreset(MicPreset::Flat),
            band(20),
            HeadsetSetting::MicMuted(true),
        ];
        let device = devices_in(SampleState::Headset).remove(0);
        let before = [
            Setting::Headset(HeadsetSetting::GamePreset(GamePreset::Signature)),
            Setting::Headset(HeadsetSetting::MicPreset(MicPreset::Signature)),
            Setting::Headset(band(0)),
            Setting::Headset(HeadsetSetting::MicMuted(false)),
            Setting::PollingRate(PollingRate::Hz1000),
            Setting::Brightness(Brightness::FULL),
        ];
        for setting in keyboard.into_iter().chain(headset.map(Setting::Headset)) {
            let device = before.into_iter().fold(device.clone(), with);
            let mut model = model_with(vec![with(device, monitoring(30))]);
            change(&mut model, monitoring(60));
            assert!(offered(&model).is_some());

            change(&mut model, setting);

            assert_eq!(offered(&model), None, "{setting:?}");
        }
    }

    /// Checks what the button says for each value of `view`, in Polish and in English.
    fn assert_texts<const N: usize>(view: &DeviceView, cases: [(Setting, &str, &str); N]) {
        for (setting, polish, english) in cases {
            for (language, text) in [
                (Language::Polish, format!("Wróć do: {polish}")),
                (Language::English, format!("Back to: {english}")),
            ] {
                assert_eq!(back_to(view, setting, language.strings()), Some(text));
            }
        }
    }

    #[test]
    fn undo_names_setting_and_value() {
        let axes = Setting::DpiXy {
            x: dpi(1600),
            y: dpi(800),
        };
        let guard = ScrollGuard::after_ms(300).unwrap();
        let (lod, surface) = (LiftOff::Low, SurfaceMode::Gaming);
        let switches = "tryb przełączników LIGHTFORCE, Tylko optyczne";
        let mouse = [
            (
                Setting::Dpi(dpi(1600)),
                "czułość, 1600 DPI",
                "sensitivity, 1600 DPI",
            ),
            (
                axes,
                "czułość X/Y, 1600 / 800 DPI",
                "X/Y sensitivity, 1600 / 800 DPI",
            ),
            (
                levels("400 [1600,800] 3200"),
                "czułość X/Y, 1600 / 800 DPI",
                "X/Y sensitivity, 1600 / 800 DPI",
            ),
            (
                Setting::LiftOff(lod),
                "odległość od powierzchni (LOD), Mała",
                "lift-off distance (LOD), Low",
            ),
            (
                Setting::Surface(surface),
                "tryb powierzchni, Dla graczy",
                "surface mode, Gaming",
            ),
            (
                Setting::Switches(SwitchMode::Optical),
                switches,
                "LIGHTFORCE switch mode, Optical only",
            ),
            (
                Setting::ScrollGuard(guard),
                "filtr skoków kółka (BHOP), 300 ms",
                "scroll step filter (BHOP), 300 ms",
            ),
            (
                Setting::ScrollGuard(ScrollGuard::OFF),
                "filtr skoków kółka (BHOP), wyłączone",
                "scroll step filter (BHOP), off",
            ),
        ];
        assert_texts(&sample_mouse(), mouse);

        let sleep = SleepTime::after_minutes(10).unwrap();
        let level = DebounceLevel::new(2).unwrap();
        let keyboard = [
            (
                Setting::Sleep(sleep),
                "czas usypiania, 10 min",
                "sleep time, 10 min",
            ),
            (
                Setting::Sleep(SleepTime::NEVER),
                "czas usypiania, wyłączone",
                "sleep time, off",
            ),
            (
                Setting::Debounce(level),
                "filtr drgań, 2 / 5",
                "debounce level, 2 / 5",
            ),
        ];
        assert_texts(&devices_in(SampleState::KeyboardLight)[0], keyboard);
    }

    #[test]
    fn undo_names_setting_and_value_of_a_headset() {
        use HeadsetSetting as Of;

        let noise = Of::NoiseCancellationBalance(Level::new(70).unwrap());
        let shut_off = Of::AutoShutOff(AutoShutOff::After10Minutes);
        let hub = |light| Of::HubLight {
            light,
            level: Level::new(40).unwrap(),
        };
        let headset = [
            (noise, "redukcja hałasu, 70%", "noise cancellation, 70%"),
            (
                shut_off,
                "wyłączanie po bezczynności, 10 min",
                "auto shut-off, 10 min",
            ),
            (
                Of::VolumeLimiter(false),
                "ogranicznik głośności, wyłączone",
                "volume limiter, off",
            ),
            (
                Of::VolumeLimiter(true),
                "ogranicznik głośności, włączone",
                "volume limiter, on",
            ),
            (
                Of::Wheel(WheelFunction::Bass),
                "funkcja pokrętła, Basy",
                "wheel function, Bass",
            ),
            // The two lights have the names of their sliders.
            (hub(HubLight::First), "Światło 1, 40%", "Light 1, 40%"),
            (hub(HubLight::Second), "Światło 2, 40%", "Light 2, 40%"),
        ];
        let headset = headset.map(|(setting, pl, en)| (Setting::Headset(setting), pl, en));
        let stealth = &devices_in(SampleState::Headset)[0];
        assert_texts(stealth, headset);

        // One headset has a percentage here, the other one names for its four levels.
        let percent = (monitoring(30), "odsłuch głosu, 30%", "mic monitoring, 30%");
        assert_texts(stealth, [percent]);
        let named = (
            monitoring(33),
            "odsłuch głosu, Niski",
            "mic monitoring, Low",
        );
        assert_texts(&devices_in(SampleState::HeadsetSimple)[0], [named]);
    }

    #[test]
    fn every_setting_of_the_samples_that_can_be_undone_has_a_text() {
        for state in SampleState::ALL {
            for view in devices_in(state) {
                for &setting in &view.settings {
                    let text = back_to(&view, setting, Language::English.strings());

                    assert_eq!(text.is_some(), has_undo(setting.kind()), "{setting:?}");
                }
            }
        }
    }
}
