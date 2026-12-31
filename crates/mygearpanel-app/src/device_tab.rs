//! The tab "Device", which is the same for every kind of device: who controls it, the
//! settings that belong to no part of it, its backup, and how it is connected, where its
//! settings are kept and the version of its firmware.
//!
//! Only the last card is always there, every other one when the device declares it. A new
//! setting of the device itself gets its card here and its tab in
//! [`device_tabs`](crate::device_tabs).

use mygearpanel_core::{
    DebounceLevel, DeviceKind, FirmwarePart, HeadsetSetting, Setting, SettingKind, SleepTime,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::Element;
use mygearpanel_ui::widget::{Choices, Group, Steps, Switch};

use crate::app::{HelpTopic, Msg};
use crate::control::ControlChange;
use crate::device_page::TabContent;
use crate::devices::DeviceView;
use crate::headset_page;
use crate::keyboard_page::control_hint;
use crate::restore_card::restore_card;
use crate::setting_rows::{
    NumberSteps, muted, named_row, steps_row, titled_row, warning, with_help,
};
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
    /// How it filters double presses, if that is known.
    pub debounce: Option<DebounceLevel>,
    /// The settings of a headset.
    pub headset: Vec<HeadsetSetting>,
    /// How it is connected, or why it is not.
    pub connection: &'static str,
    /// The explanation that is open.
    pub help: Option<HelpTopic>,
}

/// Returns the tab of `view` with the settings of the device itself.
pub(crate) fn device_tab(
    view: &DeviceView,
    state: DeviceTabState,
    strings: &Strings,
) -> TabContent {
    let help = state.help;
    let enabled = view.can_change();
    let levels = view.capabilities.debounce_levels;
    let own = [
        state
            .is_controlled
            .map(|is_on| control_card(view, is_on, help, strings)),
        polling_rate_card(view, enabled, help, strings),
        state
            .sleep
            .map(|sleep| sleep_card(view, sleep, enabled, help, strings)),
        levels.map(|levels| debounce_card(view, state.debounce, levels, help, strings)),
    ];
    let headset = headset_page::device_cards(view, state.headset, help, strings);
    let backup = restore_card(view, help, strings);
    let is_controlled = state.is_controlled == Some(true);
    let firmware = firmware_card(view, state.connection, is_controlled, strings);
    let cards = own.into_iter().flatten().chain(headset).chain(backup);
    TabContent::new(cards.chain([firmware]))
}

/// Returns the card that says who controls the keyboard `view`.
fn control_card(
    view: &DeviceView,
    is_controlled: bool,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let options = [
        (strings.controlled_by_keyboard, false),
        (strings.controlled_by_app, true),
    ]
    .map(|(name, enabled)| {
        (
            name.to_owned(),
            Msg::ChangeControl(view.key, ControlChange::Enabled(enabled)),
        )
    });
    let choices =
        Choices::new(options, usize::from(is_controlled)).enabled(view.connection.is_some());
    let card = Group::new().title(strings.controlled_by).child(choices);
    with_help(card, HelpTopic::Control, control_hint(view, strings), help).into()
}

/// Returns the polling rate card with the rates the device reported for the
/// connection it uses, or used last. While a high rate is chosen, a warning
/// says what it costs.
fn polling_rate_card(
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
    let mut card = Group::new()
        .title(format!("{} ({})", strings.polling_rate, strings.unit_hz))
        .child(Choices::new(options, selected).enabled(enabled));
    if current.is_some_and(|rate| rate.as_hz() >= HIGH_RATE_HZ) {
        card = card.child(warning(strings.high_rate_hint));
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
    Some(with_help(card, HelpTopic::PollingRate, text, help).into())
}

/// Returns the card that says when the keyboard `view` sleeps: a switch and,
/// while it is on, the minutes. Its height is the same either way.
fn sleep_card(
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
    let card = Group::new().switch(switch).child(options);
    with_help(card, HelpTopic::Sleep, strings.sleep_help, help).into()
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

/// Returns the card with how strictly the keyboard `view` filters double presses, with
/// one bar for each of its `levels`. No bar is filled while the `level` is unknown.
fn debounce_card(
    view: &DeviceView,
    level: Option<DebounceLevel>,
    levels: u8,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let key = view.key;
    let position = level.map_or(0, |level| usize::from(level.get() - DebounceLevel::MIN));
    let steps = Steps::new(position, usize::from(levels), move |position| {
        let level = u8::try_from(position).unwrap_or(levels);
        let level = DebounceLevel::new(level.saturating_add(DebounceLevel::MIN));
        let level = level.unwrap_or(DebounceLevel::LOWEST);
        Msg::ApplySetting(key, Setting::Debounce(level))
    })
    .chosen(level.is_some())
    .enabled(view.can_change());
    let row = titled_row(vec![
        muted(strings.debounce_faster),
        steps.into(),
        muted(strings.debounce_safer),
    ]);
    let card = Group::new().title(strings.debounce).child(row);
    with_help(card, HelpTopic::Debounce, strings.debounce_help, help).into()
}

/// Returns who keeps the settings of `view`, if it keeps them itself. While MyGearPanel
/// controls it, what it has stored is not in force.
fn kept_by(view: &DeviceView, is_controlled: bool, strings: &Strings) -> Option<&'static str> {
    (view.keeps_settings && !is_controlled).then_some(match view.info.kind {
        DeviceKind::Headset => strings.values_kept_by_headset,
        DeviceKind::Mouse | DeviceKind::Keyboard => strings.values_kept_by_keyboard,
    })
}

/// Returns the card with how `view` is connected, where its settings are kept if it keeps
/// them itself and MyGearPanel does not control it (`is_controlled`), and the versions of the
/// firmware that are known. With the connection alone it has no row. It has nothing to
/// change, so it looks the same while the device is away.
fn firmware_card(
    view: &DeviceView,
    connection: &str,
    is_controlled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let kept = kept_by(view, is_controlled, strings);
    // One that tells none on this connection may have told it on another one.
    let has_versions = view.tells_firmware || !view.firmware.is_empty();
    if !has_versions && kept.is_none() {
        let card = Group::new().title(strings.connection);
        return card.child(muted(connection)).into();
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
    let mut card = Group::new()
        .title(title)
        .child(named_row(strings.connection, muted(connection)));
    if let Some(kept) = kept {
        card = card.child(named_row(strings.settings, muted(kept)));
    }
    for (part, name) in parts {
        let known = view.firmware.iter().find(|known| known.part == part);
        if let Some(known) = known {
            card = card.child(named_row(name, muted(&known.version)));
        }
    }
    card.into()
}
