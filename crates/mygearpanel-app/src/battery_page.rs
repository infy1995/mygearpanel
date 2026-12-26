//! The Battery tab of a device: how long its battery lasts, its last days, and
//! what the app does with it.

use mygearpanel_core::{Battery, Connection, PollingRate, Setting};
use mygearpanel_devices::rated_battery_hours;
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Banner, Card, Choices, Icon, IconTone, Label, ProgressBar, Switch};
use mygearpanel_ui::{Align, Element, Glyph, Length, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::battery_chart::{BatteryRange, battery_chart};
use crate::battery_history::{
    Pace, PowerState, Reading, charging, drain, last_charge, measured_rates,
};
use crate::calendar::{Date, SECONDS_PER_DAY, weekday};
use crate::devices::{BatteryPast, DeviceView};
use crate::preferences::Preferences;
use crate::setting_rows::{device_page, with_help};

/// The levels in percent offered as the low one.
const LOW_LEVELS: [u8; 4] = [10, 15, 20, 30];

/// From which level on a battery on the cable that does not charge is full. A
/// lower one failed to charge.
const FULL: u8 = 95;

/// What the Battery tab shows besides the device.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BatteryState<'a> {
    /// What is known of the last months; `None` until the worker told it.
    pub past: Option<&'a BatteryPast>,
    /// How far back the chart goes.
    pub range: BatteryRange,
    pub preferences: &'a Preferences,
    pub help: Option<HelpTopic>,
}

/// Returns the Battery tab of `view`. Nothing on it needs the device, so it
/// works the same while that is not connected; `notice` above the cards says why
/// a keyboard is not. With a notice, a battery of which nothing is known yet has
/// no card for its time.
pub(crate) fn battery_tab(
    view: &DeviceView,
    state: BatteryState<'_>,
    notice: Option<Banner<Msg>>,
    strings: &Strings,
) -> Element<Msg> {
    let readings = readings(state.past);
    let is_known = view.battery.is_some() || !readings.is_empty();
    let time = (is_known || notice.is_none()).then(|| time_card(view, state, strings));
    let options = options_card(view, state.preferences, state.help, strings);
    let cards = time
        .into_iter()
        .chain(rates_card(view, readings, strings))
        .chain([options]);
    device_page(cards.collect(), notice)
}

fn readings(past: Option<&BatteryPast>) -> &[Reading] {
    past.map_or(&[], |past| &past.readings)
}

/// How long the battery still lasts, or why that is not told.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Outlook {
    NotConnected,
    /// It charges, and is full in so many hours if that is known.
    Charging(Option<f64>),
    Full,
    /// It lasts so many hours of use.
    Lasts {
        hours: f64,
        /// Whether that follows from what was measured here.
        is_measured: bool,
    },
    Unknown,
}

impl Outlook {
    fn of(view: &DeviceView, readings: &[Reading]) -> Self {
        let Some(connection) = view.connection else {
            return Self::NotConnected;
        };
        let Some(Battery {
            percent,
            charging: is_charging,
        }) = view.battery
        else {
            return Self::Unknown;
        };
        if percent >= FULL && (connection == Connection::Wired || is_charging && percent == 100) {
            return Self::Full;
        }
        if is_charging {
            let pace = charging(readings);
            return Self::Charging(pace.map(|pace| pace.hours_for(100 - percent)));
        }
        let rate = rate_on_battery(view, readings);
        let measured = drain(readings, rate);
        match measured.or_else(|| rated(view, rate)) {
            Some(pace) => Self::Lasts {
                hours: pace.hours_for(percent),
                is_measured: measured.is_some(),
            },
            None => Self::Unknown,
        }
    }

    /// Returns the large text.
    fn text(self, strings: &Strings) -> String {
        match self {
            Self::NotConnected => strings.not_connected.to_owned(),
            Self::Charging(_) => strings.battery_charges.to_owned(),
            Self::Full => strings.battery_full.to_owned(),
            Self::Lasts { hours, .. } => (strings.hours_of_use)(whole(hours)),
            Self::Unknown => strings.not_enough_data.to_owned(),
        }
    }

    /// Returns the line below it. There is always one, so nothing moves when
    /// the state changes.
    fn note(self, view: &DeviceView, strings: &Strings) -> String {
        let level = view.battery.map(|battery| battery.percent);
        match self {
            Self::NotConnected => level.map_or_default(strings.battery_last),
            Self::Charging(Some(hours)) => (strings.full_in)(whole(hours).max(1)),
            Self::Charging(None) => {
                level.map_or_default(|level| (strings.battery_level)(level, false))
            }
            Self::Full => strings.battery_full_hint.to_owned(),
            Self::Lasts { is_measured, .. } if is_measured => strings.measured_here.to_owned(),
            Self::Lasts { .. } => strings.model_estimate.to_owned(),
            Self::Unknown => strings.not_enough_data_hint.to_owned(),
        }
    }
}

/// Returns the polling rate that `view` has on its battery: the one now, or while
/// it is on the cable, which has a rate of its own, the last one before.
fn rate_on_battery(view: &DeviceView, readings: &[Reading]) -> Option<PollingRate> {
    let is_wired = view.last_connection == Connection::Wired;
    let mut on_battery = readings.iter().rev();
    let last = on_battery.find(|reading| reading.power == PowerState::Battery);
    last.filter(|_| is_wired)
        .and_then(|reading| reading.rate)
        .or_else(|| polling_rate(view))
}

/// Returns the polling rate that `view` has now, if it has one.
fn polling_rate(view: &DeviceView) -> Option<PollingRate> {
    view.settings.iter().find_map(|setting| match setting {
        Setting::PollingRate(rate) => Some(*rate),
        _ => None,
    })
}

/// Returns how fast others found the battery of this model to drain at `rate`.
fn rated(view: &DeviceView, rate: Option<PollingRate>) -> Option<Pace> {
    let hours = rated_battery_hours(view.info.vendor_id, view.info.product_id, rate)?;
    Some(Pace::of_full_battery(hours))
}

/// Returns `number` as a whole one; nothing here is negative or large.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "converting a float saturates"
)]
fn whole(number: f64) -> u32 {
    number.round() as u32
}

/// Returns the card with the time left, the chart, and two facts below it.
fn time_card(view: &DeviceView, state: BatteryState<'_>, strings: &Strings) -> Element<Msg> {
    let readings = readings(state.past);
    let outlook = Outlook::of(view, readings);
    let time_left = Element::column(vec![
        Label::new(outlook.text(strings))
            .role(TextRole::Display)
            .into(),
        Label::new(outlook.note(view, strings))
            .role(TextRole::Muted)
            .into(),
    ])
    .spacing(Space::Xs);
    let ranges = BatteryRange::ALL
        .map(|range| (range.name(strings).to_owned(), Msg::ShowBatteryRange(range)));
    let selected = BatteryRange::ALL
        .iter()
        .position(|&range| range == state.range)
        .unwrap_or_default();
    let low_at = state.preferences.low_battery(view.key);
    Card::new()
        .title(strings.time_left)
        .child(time_left)
        .child(Choices::new(ranges, selected))
        .child(battery_chart(state.past, state.range, low_at, strings))
        .child(
            Element::row(vec![
                fact(strings.last_charge, charge_text(state.past, strings)),
                fact(strings.drain_rate, drain_text(view, readings, strings)),
            ])
            .spacing(Space::L),
        )
        .into()
}

/// Returns a value below its name.
fn fact(name: &str, value: String) -> Element<Msg> {
    Element::column(vec![
        Label::new(name).role(TextRole::Caption).into(),
        Label::new(value).into(),
    ])
    .spacing(Space::Xs)
    .width(Length::Fill)
}

/// Returns when the battery was charged last, and to which level.
fn charge_text(past: Option<&BatteryPast>, strings: &Strings) -> String {
    let charge = past.and_then(|past| Some((last_charge(&past.readings)?, past.now)));
    let Some((charge, now)) = charge else {
        return strings.no_charge_yet.to_owned();
    };
    let days = (now / SECONDS_PER_DAY).saturating_sub(charge.time / SECONDS_PER_DAY);
    let day = match days {
        0 => strings.today.to_owned(),
        1 => strings.yesterday.to_owned(),
        2..=6 => strings.weekday_names[weekday(charge.time)].to_owned(),
        _ => Date::of(charge.time).day_and_month(&strings.months),
    };
    (strings.charged_to)(&day, charge.percent)
}

/// Returns how fast the battery drains, as measured here.
fn drain_text(view: &DeviceView, readings: &[Reading], strings: &Strings) -> String {
    drain(readings, rate_on_battery(view, readings)).map_or_else(
        || strings.not_enough_data.to_owned(),
        |pace| (strings.percent_per_hour)(whole(pace.points_per_hour() * 10.0).max(1)),
    )
}

/// Returns the card that compares the polling rates, or `None` if nothing is
/// known of any.
fn rates_card(view: &DeviceView, readings: &[Reading], strings: &Strings) -> Option<Element<Msg>> {
    let measured = measured_rates(readings);
    if view.capabilities.polling_rates.is_empty() {
        return None;
    }
    let current = rate_on_battery(view, readings);
    // Not only the rates it can have now: on the cable there are fewer.
    let hours: Vec<(PollingRate, f64, bool)> = PollingRate::ALL
        .into_iter()
        .filter_map(|rate| {
            let own = measured.iter().find(|(measured, _)| *measured == rate);
            let own = own.map(|(_, pace)| *pace);
            let pace = own.or_else(|| rated(view, Some(rate)))?;
            Some((rate, pace.hours_for(100), own.is_some()))
        })
        .collect();
    let longest = hours.iter().map(|(_, hours, _)| *hours).fold(0.0, f64::max);
    if longest <= 0.0 {
        return None;
    }
    let rows = hours.iter().map(|&(rate, hours, is_measured)| {
        let is_current = current == Some(rate);
        rate_row(
            rate,
            hours,
            hours / longest,
            (is_current, is_measured),
            strings,
        )
    });
    let is_any_measured = hours.iter().any(|(.., is_measured)| *is_measured);
    let note = if is_any_measured {
        Element::row(vec![
            Icon::new(Glyph::CHECK).tone(IconTone::Accent).into(),
            Label::new(strings.measured_here)
                .role(TextRole::Muted)
                .into(),
        ])
        .spacing(Space::S)
        .align(Align::Center)
    } else {
        Label::new(strings.model_estimate)
            .role(TextRole::Muted)
            .into()
    };
    let card = Card::new()
        .title(strings.full_battery_lasts)
        .child(Element::column(rows.collect()).spacing(Space::S))
        .child(note);
    Some(card.into())
}

/// Returns the bar of `rate`, `share` of the longest one; `marks` says whether it
/// is the current one and whether it was measured here.
fn rate_row(
    rate: PollingRate,
    hours: f64,
    share: f64,
    marks: (bool, bool),
    strings: &Strings,
) -> Element<Msg> {
    let (is_current, is_measured) = marks;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a part of a bar needs no more"
    )]
    let bar = ProgressBar::new(share as f32);
    let role = if is_current {
        TextRole::ControlSelected
    } else {
        TextRole::Muted
    };
    let name = Label::new(format!("{} {}", rate.as_hz(), strings.unit_hz)).role(role);
    let hours = Label::new((strings.short_hours)(whole(hours))).role(role);
    let mark: Element<Msg> = if is_measured {
        Icon::new(Glyph::CHECK).tone(IconTone::Accent).into()
    } else {
        Element::spacer()
    };
    Element::row(vec![
        Element::from(name).width_from_theme(|theme| theme.metrics.bar_name_width),
        Element::from(bar).width(Length::Fill),
        Element::from(hours).width_from_theme(|theme| theme.metrics.bar_value_width),
        mark.width_from_theme(|theme| theme.metrics.icon_size),
    ])
    .spacing(Space::M)
    .align(Align::Center)
}

/// Returns the card with what the app does with the battery level.
fn options_card(
    view: &DeviceView,
    preferences: &Preferences,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    let key = view.key;
    let low_at = preferences.low_battery(key);
    let selected = LOW_LEVELS.iter().position(|&level| level == low_at);
    let levels = Choices::new(
        LOW_LEVELS.map(|level| (level.to_string(), Msg::SetLowBattery(key, level))),
        selected.unwrap_or(LOW_LEVELS.len()),
    );
    let on = preferences.show_on_taskbar(key);
    let switch =
        Switch::new(strings.show_on_taskbar, on).on_toggle(Msg::SetShowOnTaskbar(key, !on));
    let card = Card::new()
        .title(format!("{} (%)", strings.low_battery_level))
        .child(levels)
        .child(switch);
    let text = strings.low_battery_level_hint;
    with_help(card, HelpTopic::LowBattery, text, help).into()
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::DeviceKind;
    use mygearpanel_i18n::Language;

    use super::*;
    use crate::app::Msg as AppMsg;
    use crate::sample::{SampleState, devices_in, sample_mouse, steps_in};

    /// 2026-12-29, a Tuesday, 20:00.
    const NOW: u64 = 20_816 * SECONDS_PER_DAY + 20 * 3600;

    fn sample_past(state: SampleState) -> BatteryPast {
        let steps = steps_in(state).into_iter();
        let mut pasts = steps.filter_map(|msg| match msg {
            AppMsg::BatteryPast(past) => Some(past),
            _ => None,
        });
        pasts.next().unwrap()
    }

    /// Returns a mouse at `percent` on its receiver at `rate`.
    fn mouse(percent: u8, rate: PollingRate) -> DeviceView {
        DeviceView {
            battery: Battery::new(percent, false).ok(),
            settings: vec![Setting::PollingRate(rate)],
            ..sample_mouse()
        }
    }

    fn texts(outlook: Outlook, view: &DeviceView, language: Language) -> (String, String) {
        let strings = language.strings();
        (outlook.text(strings), outlook.note(view, strings))
    }

    fn pair(large: &str, small: &str) -> (String, String) {
        (large.to_owned(), small.to_owned())
    }

    #[test]
    fn outlook_estimates_until_enough_was_measured() {
        let english = Language::English;
        for (rate, texts_shown) in [
            (
                PollingRate::Hz1000,
                pair("About 48 h of use", "Estimate for this model"),
            ),
            (
                PollingRate::Hz2000,
                pair("About 26 h of use", "Estimate for this model"),
            ),
            (
                PollingRate::Hz8000,
                pair("Not enough data yet", "It shows after a few hours of use"),
            ),
        ] {
            let view = mouse(50, rate);
            let outlook = Outlook::of(&view, &[]);

            assert_eq!(texts(outlook, &view, english), texts_shown, "{rate:?}");
        }
        let view = mouse(85, PollingRate::Hz2000);
        let past = sample_past(SampleState::Connected);
        let outlook = Outlook::of(&view, &past.readings);
        assert!(
            matches!(outlook, Outlook::Lasts { hours, is_measured: true } if hours < 45.0),
            "{outlook:?}"
        );
    }

    #[test]
    fn outlook_tells_what_the_battery_does_otherwise() {
        let polish = Language::Polish;
        let mut view = mouse(60, PollingRate::Hz1000);
        let now = |view: &DeviceView, readings: &[Reading]| {
            texts(Outlook::of(view, readings), view, polish)
        };

        view.battery = Battery::new(60, true).ok();
        assert_eq!(now(&view, &[]), pair("Ładuje się", "60%"));
        view.connection = Some(Connection::Wired);
        view.battery = Battery::new(100, false).ok();
        assert_eq!(now(&view, &[]), pair("Naładowana", "Podłączona do kabla"));
        view.connection = None;
        assert_eq!(now(&view, &[]), pair("Brak połączenia", "ostatnio 100%"));
        view.connection = Some(Connection::Wireless);
        view.battery = None;
        assert_eq!(now(&view, &[]).0, "Za mało danych");
        view.battery = Battery::new(0, false).ok();
        assert_eq!(now(&view, &[]).0, "Mniej niż 1 h używania");
    }

    #[test]
    fn outlook_on_the_cable_is_full_only_when_the_level_is_high() {
        let mut view = mouse(30, PollingRate::Hz1000);
        view.connection = Some(Connection::Wired);
        view.last_connection = Connection::Wired;
        assert!(matches!(Outlook::of(&view, &[]), Outlook::Lasts { .. }));

        // A headset says that it charges as long as the cable is there.
        view.connection = Some(Connection::Wireless);
        view.battery = Battery::new(100, true).ok();
        assert_eq!(Outlook::of(&view, &[]), Outlook::Full);
    }

    #[test]
    fn drain_on_the_cable_is_that_of_the_rate_before() {
        let strings = Language::English.strings();
        let past = sample_past(SampleState::Connected);
        let wireless = mouse(85, PollingRate::Hz2000);
        let mut wired = mouse(85, PollingRate::Hz1000);
        wired.connection = Some(Connection::Wired);
        wired.last_connection = Connection::Wired;

        let drain = |view: &DeviceView| drain_text(view, &past.readings, strings);
        assert_eq!(drain(&wired), drain(&wireless));
        assert_ne!(drain(&wired), strings.not_enough_data);
    }

    #[test]
    fn charge_text_names_the_day_of_the_charge() {
        let day = |hours: u64| {
            let reading = |time, percent, power| Reading {
                time,
                percent,
                power,
                used: Some(3600),
                rate: None,
            };
            let end = NOW - hours * 3600;
            let past = BatteryPast {
                device: sample_mouse().key,
                now: NOW,
                readings: vec![
                    reading(end - 3600, 10, PowerState::Charging),
                    reading(end, 100, PowerState::Battery),
                ],
            };
            charge_text(Some(&past), Language::English.strings())
        };

        assert_eq!(day(20), "Today, to 100%");
        assert_eq!(day(21), "Yesterday, to 100%");
        assert_eq!(day(48), "Sunday, to 100%");
        assert_eq!(day(7 * 24), "22 Dec, to 100%");
        let strings = Language::Polish.strings();
        assert_eq!(charge_text(None, strings), "Jeszcze nie było");
    }

    #[test]
    fn rates_card_is_only_for_devices_whose_rates_are_known() {
        let strings = Language::English.strings();
        let known = mouse(50, PollingRate::Hz1000);
        assert!(rates_card(&known, &[], strings).is_some());

        let mut unknown = known;
        unknown.info.product_id = 1;
        assert!(rates_card(&unknown, &[], strings).is_none());

        let headset = devices_in(SampleState::Headset).remove(0);
        assert_eq!(headset.info.kind, DeviceKind::Headset);
        let past = sample_past(SampleState::Headset);
        assert!(rates_card(&headset, &past.readings, strings).is_none());
        assert!(matches!(
            Outlook::of(&headset, &[]),
            Outlook::Lasts { is_measured: false, hours } if (39.0..41.0).contains(&hours)
        ));
    }
}
