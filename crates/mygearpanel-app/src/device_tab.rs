//! The tab "Device", which is the same for every kind of device: who controls it, and the
//! settings that belong to no part of it.
//!
//! A card is there only when the device declares it. A new setting of the device itself
//! gets its card here and its tab in [`device_tabs`](crate::device_tabs).

use mygearpanel_core::{
    DebounceLevel, DeviceKind, HeadsetSetting, Setting, SettingKind, SleepTime,
};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::Element;
use mygearpanel_ui::widget::{Banner, Card, Choices, NumberField, Slider, Steps, Switch};

use crate::app::{HelpTopic, Msg};
use crate::control::ControlChange;
use crate::devices::DeviceView;
use crate::headset_page;
use crate::keyboard_page::{control_hint, settings_notice};
use crate::mouse_page;
use crate::restore_card::restore_card;
use crate::setting_rows::{device_page, muted, slider_row, titled_row, warning, with_help};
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
    /// Whether its vendor application runs.
    pub app_runs: bool,
    /// The explanation that is open.
    pub help: Option<HelpTopic>,
}

/// Returns the tab of `view` with the settings of the device itself.
pub(crate) fn device_tab(
    view: &DeviceView,
    state: DeviceTabState,
    strings: &Strings,
) -> Element<Msg> {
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
    let cards = own.into_iter().flatten().chain(headset).chain(backup);
    device_page(cards.collect(), notice(view, state.app_runs, strings))
}

/// Returns why the cards of `view` are disabled, if they are.
fn notice(view: &DeviceView, app_runs: bool, strings: &Strings) -> Option<Banner<Msg>> {
    match view.info.kind {
        DeviceKind::Keyboard => settings_notice(view, app_runs, strings),
        DeviceKind::Headset => {
            headset_page::away_text(view, app_runs, strings).map(Banner::warning)
        }
        DeviceKind::Mouse => mouse_page::notice(view, strings),
    }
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
    let card = Card::new().title(strings.controlled_by).child(choices);
    with_help(card, HelpTopic::Control, control_hint(view, strings), help).into()
}

/// Returns the polling rate card with the rates the device reported for the
/// connection it uses, or used last. While a high rate is chosen, a warning
/// says what it costs.
pub(crate) fn polling_rate_card(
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
    let mut card = Card::new()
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
        None => warning(strings.sleep_never_hint),
    };
    let options = options(state.time).room_for(vec![options(other)]);
    let card = Card::new().switch(switch).child(options);
    with_help(card, HelpTopic::Sleep, strings.sleep_help, help).into()
}

/// Returns the labelled slider and number field for the `minutes` after which
/// a keyboard sleeps. A held key changes them once: every change makes the
/// keyboard blink and store.
fn sleep_control(key: DeviceKey, minutes: u8, enabled: bool, strings: &Strings) -> Element<Msg> {
    let nearest = |asked: u32| {
        let asked = u8::try_from(asked).unwrap_or(SleepTime::MAX);
        asked.clamp(SleepTime::MIN, SleepTime::MAX)
    };
    // The first position is the shortest time.
    let at = move |position: usize| {
        let position = u32::try_from(position).unwrap_or(u32::MAX);
        nearest(position.saturating_add(u32::from(SleepTime::MIN)))
    };
    let set = move |minutes: u8| {
        let time = SleepTime::after_minutes(minutes).unwrap_or(SleepTime::DEFAULT);
        Msg::ApplySetting(key, Setting::Sleep(time))
    };
    let change = move |asked: u32| {
        let asked = nearest(asked);
        (asked != minutes).then(|| set(asked))
    };
    let field = NumberField::new(u32::from(minutes))
        .digits(2)
        .enabled(enabled)
        .once_per_press()
        .on_commit(change)
        .on_step(move |steps| change(u32::from(minutes).saturating_add_signed(steps)));
    let slider = Slider::new(
        usize::from(minutes - SleepTime::MIN),
        usize::from(SleepTime::MAX - SleepTime::MIN) + 1,
        move |position| set(at(position)),
    )
    .enabled(enabled)
    .once_per_press()
    .with_field(field, move |position| u32::from(at(position)));
    slider_row(strings.sleep_after, slider)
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
    let card = Card::new().title(strings.debounce).child(row);
    with_help(card, HelpTopic::Debounce, strings.debounce_help, help).into()
}
