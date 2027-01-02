//! The tab "Device", which is the same for every kind of device: where its settings come from,
//! the settings that belong to no part of it, its backup, and how it is connected, where its
//! settings are kept and the version of its firmware.
//!
//! Only the last group is always there, every other one when the device declares it. A new
//! setting of the device itself gets its group here and its tab in
//! [`device_tabs`](crate::device_tabs).

use mygearpanel_core::{DeviceKind, FirmwarePart, HeadsetSetting, Setting, SettingKind, SleepTime};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::Element;
use mygearpanel_ui::widget::{Banner, Choices, Group, Switch};

use crate::app::{HelpTopic, Msg};
use crate::control::{ControlChange, Source};
use crate::device_page::TabContent;
use crate::device_tabs::DeviceTab;
use crate::devices::DeviceView;
use crate::headset_page;
use crate::restore_group::restore_group;
use crate::setting_rows::{NumberSteps, muted, named_row, steps_row, warning, with_help};
use crate::settings_store::DeviceKey;

/// From this polling rate on, the computer has noticeably more to do.
const HIGH_RATE_HZ: u32 = 2000;

/// When a keyboard sleeps, as displayed on its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SleepState {
    /// The time chosen now.
    pub time: SleepTime,
    /// The time in minutes to go back to after [`SleepTime::NEVER`].
    pub last: SleepTime,
}

/// What the tab shows besides what the device reports.
#[derive(Debug, Clone)]
pub(crate) struct DeviceTabState {
    /// Whether MyGearPanel controls the device, if it can.
    pub is_controlled: Option<bool>,
    /// When it sleeps, if that is known.
    pub sleep: Option<SleepState>,
    /// The settings asked of a headset that it has not reported yet.
    pub asked_of_headset: Vec<HeadsetSetting>,
    /// How it is connected, or why it is not.
    pub connection: &'static str,
    /// The explanation that is open.
    pub help: Option<HelpTopic>,
}

/// Returns the tab of `view` with the settings of the device itself.
pub(crate) fn device_tab(
    view: &DeviceView,
    state: &DeviceTabState,
    strings: &Strings,
) -> TabContent {
    let help = state.help;
    let enabled = view.can_change();
    let own = [
        state
            .is_controlled
            .map(|is_on| source_group(view, is_on, help, strings)),
        polling_rate_group(view, enabled, help, strings),
        state
            .sleep
            .map(|sleep| sleep_group(view, sleep, enabled, help, strings)),
    ];
    let headset = headset_page::device_groups(view, &state.asked_of_headset, help, strings);
    let backup = restore_group(view, help, strings);
    let is_controlled = state.is_controlled == Some(true);
    let firmware = firmware_group(view, state.connection, is_controlled, strings);
    let groups = own.into_iter().flatten().chain(headset).chain(backup);
    TabContent::new(groups.chain([firmware]))
}

/// Returns the name of the own memory of `view`.
pub(crate) const fn memory_name(view: &DeviceView, strings: &Strings) -> &'static str {
    match view.info.kind {
        DeviceKind::Mouse => strings.mouse_memory,
        DeviceKind::Keyboard | DeviceKind::Headset => strings.keyboard_memory,
    }
}

/// Returns the group with which the user says where the settings of `view` come from:
/// MyGearPanel or its own memory.
fn source_group(
    view: &DeviceView,
    is_controlled: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let options = [
        (strings.controlled_by_app, Source::App),
        (memory_name(view, strings), Source::Device),
    ]
    .map(|(name, source)| (name.to_owned(), choose_source(view.key, source)));
    let choices =
        Choices::new(options, usize::from(!is_controlled)).enabled(view.connection.is_some());
    let group = Group::new().title(strings.settings_source).child(choices);
    let mut hint = strings.settings_source_hint.to_owned();
    if view.control.is_some_and(|can| can.keys) {
        hint = format!("{hint} {}", strings.source_keys_hint);
    }
    with_help(
        group,
        HelpTopic::Control,
        (strings.help_for)(strings.settings_source),
        hint,
        help,
    )
    .into()
}

/// Returns the message that takes the settings of `device` from `source`.
pub(crate) fn choose_source(device: DeviceKey, source: Source) -> Msg {
    Msg::ChangeControl(device, ControlChange::Source(source))
}

/// Returns the bar above the `tab` of `view`, which works from its own memory, if something of
/// that tab needs MyGearPanel. `one_color` says whether the user chose one color
/// for a whole keyboard.
pub(crate) fn memory_bar(
    view: &DeviceView,
    tab: DeviceTab,
    one_color: bool,
    strings: &Strings,
) -> Option<Banner<Msg>> {
    // Away, the page says that instead.
    view.connection?;
    let has_keys = view.control.is_some_and(|can| can.keys);
    let text = match tab {
        DeviceTab::Sensor | DeviceTab::Buttons => strings.memory_mouse,
        DeviceTab::Lighting if one_color => strings.memory_one_color,
        DeviceTab::Lighting => strings.memory_lights,
        DeviceTab::Keys if has_keys => strings.memory_keys,
        _ => return None,
    };
    Some(control_bar(view.key, text, strings))
}

/// Returns a bar with `text` and the button that lets MyGearPanel control `device`.
pub(crate) fn control_bar(
    device: DeviceKey,
    text: impl Into<String>,
    strings: &Strings,
) -> Banner<Msg> {
    let button = choose_source(device, Source::App);
    let bar = Banner::note(text).button(strings.control_from_app, button);
    bar.leaves_focus_next()
}

/// Returns the polling rate group with the rates the device reported for the
/// connection it uses, or used last. While a high rate is chosen, a warning
/// says what it costs.
fn polling_rate_group(
    view: &DeviceView,
    enabled: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Option<Element<Msg>> {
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
    let mut group = Group::new()
        .title(format!("{} ({})", strings.polling_rate, strings.unit_hz))
        .child(Choices::new(options, selected).enabled(enabled));
    if current.is_some_and(|rate| rate.as_hz() >= HIGH_RATE_HZ) {
        group = group.child(warning(strings.high_rate_hint));
    }
    let cost = if view.capabilities.battery {
        strings.polling_rate_battery_hint
    } else {
        strings.polling_rate_hint
    };
    let more = if view.info.kind == DeviceKind::Keyboard {
        strings.keyboard_rate_hint
    } else {
        strings.rates_depend
    };
    let text = format!("{cost} {more}");
    Some(
        with_help(
            group,
            HelpTopic::PollingRate,
            (strings.help_for)(strings.polling_rate),
            text,
            help,
        )
        .into(),
    )
}

/// Returns the group that says when the keyboard `view` sleeps: a switch and,
/// while it is on, the minutes. Its height is the same either way.
fn sleep_group(
    view: &DeviceView,
    state: SleepState,
    enabled: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let sleeps = state.time.minutes().is_some();
    // What the switch changes to, and what stands below it then.
    let other = if sleeps { SleepTime::NEVER } else { state.last };
    let switch = Switch::new(strings.sleep, sleeps).once_per_press();
    let switch = if enabled {
        switch.on_toggle(Msg::ApplySetting(view.key, Setting::Sleep(other)))
    } else {
        switch
    };
    let options = |time: SleepTime| match time.minutes() {
        Some(minutes) => sleep_control(view.key, minutes, enabled, strings),
        // A row centres it in the higher place of the slider.
        None => Element::row(vec![warning(strings.sleep_never_hint)]),
    };
    let options = options(state.time).room_for(vec![options(other)]);
    let group = Group::new().switch(switch).child(options);
    with_help(
        group,
        HelpTopic::Sleep,
        (strings.help_for)(strings.sleep),
        strings.sleep_help,
        help,
    )
    .into()
}

/// Returns the labelled slider and number field for the `minutes` after which
/// a keyboard sleeps. Every change makes the keyboard blink and store.
fn sleep_control(key: DeviceKey, minutes: u8, enabled: bool, strings: &Strings) -> Element<Msg> {
    let steps = NumberSteps {
        min: u32::from(SleepTime::MIN),
        max: u32::from(SleepTime::MAX),
        step: 1,
    };
    let name = strings.sleep_after;
    steps_row(name, u32::from(minutes), steps, enabled, move |minutes| {
        let minutes = u8::try_from(minutes).unwrap_or(SleepTime::MAX);
        let time = SleepTime::after_minutes(minutes).unwrap_or(SleepTime::DEFAULT);
        Msg::ApplySetting(key, Setting::Sleep(time))
    })
}

/// Returns who keeps the settings of `view`, if it keeps them itself. While MyGearPanel
/// controls it, what it has stored is not in force.
fn kept_by(view: &DeviceView, is_controlled: bool, strings: &Strings) -> Option<&'static str> {
    (view.keeps_settings && !is_controlled).then_some(match view.info.kind {
        DeviceKind::Headset => strings.values_kept_by_headset,
        DeviceKind::Mouse | DeviceKind::Keyboard => strings.values_kept_by_keyboard,
    })
}

/// Returns the group with how `view` is connected, where its settings are kept if it keeps
/// them itself and MyGearPanel does not control it (`is_controlled`), and the versions of the
/// firmware that are known. With the connection alone it has no row. It has nothing to
/// change, so it looks the same while the device is away.
fn firmware_group(
    view: &DeviceView,
    connection: &str,
    is_controlled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let kept = kept_by(view, is_controlled, strings);
    // One that tells none on this connection may have told it on another one.
    let has_versions = view.tells_firmware || !view.firmware.is_empty();
    if !has_versions && kept.is_none() {
        let group = Group::new().title(strings.connection);
        return group.child(muted(connection)).into();
    }
    let own_name = match view.info.kind {
        DeviceKind::Mouse => strings.key_mouse,
        DeviceKind::Keyboard => strings.key_keyboard,
        DeviceKind::Headset => strings.headset,
    };
    let parts = [
        (FirmwarePart::Device, own_name),
        (FirmwarePart::Receiver, strings.receiver),
    ];
    let title = if has_versions {
        strings.firmware_and_connection
    } else {
        strings.connection_and_settings
    };
    let mut group =
        Group::new()
            .title(title)
            .child(named_row(strings.connection, muted(connection), true));
    if let Some(kept) = kept {
        group = group.child(named_row(strings.settings, muted(kept), true));
    }
    for (part, name) in parts {
        let known = view.firmware.iter().find(|known| known.part == part);
        if let Some(known) = known {
            group = group.child(named_row(name, muted(&known.version), true));
        }
    }
    group.into()
}
