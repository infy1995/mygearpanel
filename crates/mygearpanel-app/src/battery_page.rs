//! The Battery tab of a device: how long its battery lasts, its last days, and
//! what the app does with it.

use mygearpanel_core::{Battery, Connection};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Banner, Card, Choices, Label, Switch};
use mygearpanel_ui::{Element, Length, Space, TextRole};

use crate::app::{HelpTopic, Msg};
use crate::battery_chart::{BatteryRange, battery_chart};
use crate::battery_history::{
    ENOUGH_POINTS, Pace, Reading, calendar_drain, charging, drain, drain_progress, last_charge,
    load_on_battery,
};
use crate::calendar::{Date, SECONDS_PER_DAY, weekday};
use crate::charged::{ChargeNotice, FULL};
use crate::devices::{BatteryPast, DeviceView};
use crate::preferences::Preferences;
use crate::setting_rows::{device_page, with_help};

/// The levels in percent offered as the low one.
const LOW_LEVELS: [u8; 4] = [10, 15, 20, 30];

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
    let cards = time.into_iter().chain([options]);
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
        /// A full battery lasts so many.
        full: f64,
    },
    /// It lasts until a day that is further away than tomorrow at this time.
    Until {
        now: u64,
        time: u64,
        /// The hours of use until then, if they are known.
        hours: Option<f64>,
        /// So many of the points that are needed for them were measured.
        progress: u32,
    },
    /// So many of the points that are needed were measured, if any can be.
    Unknown(Option<u32>),
}

impl Outlook {
    /// Returns the outlook of `view`, whose battery is low from `low_at` percent down.
    fn of(view: &DeviceView, past: Option<&BatteryPast>, low_at: u8) -> Self {
        let readings = readings(past);
        let Some(connection) = view.connection else {
            return Self::NotConnected;
        };
        let Some(Battery {
            percent,
            charging: is_charging,
        }) = view.battery
        else {
            return Self::Unknown(None);
        };
        if percent >= FULL && (connection == Connection::Wired || is_charging && percent == 100) {
            return Self::Full;
        }
        if is_charging {
            let pace = charging(readings);
            return Self::Charging(pace.map(|pace| pace.hours_for(100 - percent)));
        }
        let pace = drain_now(readings);
        let load = load_on_battery(readings).unwrap_or_default();
        let progress = drain_progress(readings, load);
        if percent > low_at
            && let Some(past) = past
            && let Some(calendar) = calendar_drain(readings, past.now)
            && calendar.hours_for(percent) >= 24.0
        {
            return Self::Until {
                now: past.now,
                time: past.now + calendar.seconds_for(percent),
                hours: pace.map(|pace| pace.hours_for(percent)),
                progress,
            };
        }
        pace.map_or(Self::Unknown(Some(progress)), |pace| Self::Lasts {
            hours: pace.hours_for(percent),
            full: pace.hours_for(100),
        })
    }

    /// Returns the large text.
    fn text(self, strings: &Strings) -> String {
        match self {
            Self::NotConnected => strings.not_connected.to_owned(),
            Self::Charging(_) => strings.battery_charges.to_owned(),
            Self::Full => strings.battery_full.to_owned(),
            Self::Lasts { hours, .. } => (strings.hours_of_use)(whole(hours)),
            Self::Until { now, time, .. } => until_text(now, time, strings),
            Self::Unknown(_) => strings.not_enough_data.to_owned(),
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
            Self::Lasts { full, .. } => (strings.full_battery)(whole(full).max(1)),
            Self::Until {
                hours: Some(hours), ..
            } => (strings.hours_of_use)(whole(hours)),
            Self::Until { progress, .. } | Self::Unknown(Some(progress)) => {
                (strings.measured_of)(progress, ENOUGH_POINTS)
            }
            Self::Unknown(None) => strings.not_enough_data_hint.to_owned(),
        }
    }
}

/// Returns until which day a battery lasts that is empty at `time`.
fn until_text(now: u64, time: u64, strings: &Strings) -> String {
    let days = (time / SECONDS_PER_DAY).saturating_sub(now / SECONDS_PER_DAY);
    match days {
        0 | 1 => strings.lasts_until_tomorrow.to_owned(),
        2..=6 => (strings.lasts_until)(strings.until_weekdays[weekday(time)]),
        7..=30 => (strings.lasts_until)(&Date::of(time).day_and_month(&strings.months)),
        _ => strings.lasts_over_a_month.to_owned(),
    }
}

/// Returns how fast the battery drains with the settings it has now, or had before
/// the cable was plugged in.
fn drain_now(readings: &[Reading]) -> Option<Pace> {
    drain(readings, load_on_battery(readings)?)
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
    let low_at = state.preferences.low_battery(view.key);
    let outlook = Outlook::of(view, state.past, low_at);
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
    Card::new()
        .title(strings.time_left)
        .child(time_left)
        .child(Choices::new(ranges, selected))
        .child(battery_chart(state.past, state.range, low_at, strings))
        .child(
            Element::row(vec![
                fact(strings.last_charge, charge_text(state.past, strings)),
                fact(strings.drain_rate, drain_text(readings, strings)),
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
fn drain_text(readings: &[Reading], strings: &Strings) -> String {
    drain_now(readings).map_or_else(
        || strings.not_enough_data.to_owned(),
        |pace| (strings.percent_per_hour)(whole(pace.points_per_hour() * 10.0).max(1)),
    )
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
    let notice = preferences.charge_notice(key);
    let notices = Choices::new(
        ChargeNotice::ALL.map(|notice| {
            let name = notice.percent().map_or_else(
                || strings.charge_notice_off.to_owned(),
                strings.charge_notice_at,
            );
            (name, Msg::SetChargeNotice(key, notice))
        }),
        ChargeNotice::ALL
            .iter()
            .position(|&other| other == notice)
            .unwrap_or_default(),
    );
    let on = preferences.show_on_taskbar(key);
    let switch =
        Switch::new(strings.show_on_taskbar, on).on_toggle(Msg::SetShowOnTaskbar(key, !on));
    let card = Card::new()
        .title(format!("{} (%)", strings.low_battery_level))
        .child(levels)
        .child(Label::new(strings.charge_notice).role(TextRole::SectionTitle))
        .child(notices)
        .child(switch);
    let text = strings.low_battery_level_hint;
    with_help(card, HelpTopic::LowBattery, text, help).into()
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{PollingRate, Setting};
    use mygearpanel_i18n::Language;

    use super::*;
    use crate::app::Msg as AppMsg;
    use crate::battery_history::{Load, PowerState};
    use crate::sample::{SampleState, sample_mouse, steps_in};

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
    fn outlook_tells_the_progress_until_enough_was_measured() {
        let view = mouse(50, PollingRate::Hz2000);
        let mut past = sample_past(SampleState::Connected);
        // Known in hours only, for a day.
        past.readings.drain(..past.readings.len() - 10);
        let known = Outlook::of(&view, Some(&past), 20);
        past.readings.drain(..past.readings.len() - 2);
        past.readings[1].percent = past.readings[0].percent - 3;

        for (outlook, language, shown) in [
            (
                Outlook::of(&view, None, 20),
                Language::English,
                pair("Not enough data yet", "Measured 0 of 5% of use"),
            ),
            (
                Outlook::of(&view, Some(&past), 20),
                Language::Polish,
                pair("Za mało danych", "Zmierzono 3 z 5% zużycia"),
            ),
            (
                known,
                Language::English,
                pair("About 23 h of use", "Full battery: about 47 h"),
            ),
            (
                known,
                Language::Polish,
                pair("Ok. 23 h używania", "Pełna bateria: ok. 47 h"),
            ),
        ] {
            assert_eq!(texts(outlook, &view, language), shown);
        }
    }

    #[test]
    fn until_text_names_the_day() {
        let day = |days: u64, language: Language| {
            until_text(NOW, NOW + days * SECONDS_PER_DAY, language.strings())
        };

        for (days, text) in [
            (1, "Lasts until tomorrow"),
            (2, "Lasts until Thursday"),
            (6, "Lasts until Monday"),
            (7, "Lasts until 5 Jan"),
            (30, "Lasts until 28 Jan"),
            (31, "Lasts more than a month"),
        ] {
            assert_eq!(day(days, Language::English), text);
        }
        assert_eq!(day(1, Language::Polish), "Wystarczy do jutra");
        assert_eq!(day(2, Language::Polish), "Wystarczy do czwartku");
        assert_eq!(day(7, Language::Polish), "Wystarczy do 5 sty");
        assert_eq!(day(31, Language::Polish), "Wystarczy na ponad miesiąc");
    }

    /// Returns the past of a battery that lost 10 points a day for four days and
    /// has `percent` left, in use for `hours` of each.
    fn slow_past(percent: u8, hours: Option<u64>) -> BatteryPast {
        let readings = (0..=4).rev().map(|days: u8| Reading {
            time: NOW - u64::from(days) * SECONDS_PER_DAY,
            percent: percent + 10 * days,
            power: PowerState::Battery,
            used: hours.map(|hours| hours * 3600),
            load: Load::default(),
        });
        BatteryPast {
            device: sample_mouse().key,
            now: NOW,
            readings: readings.collect(),
        }
    }

    #[test]
    fn outlook_tells_the_day_only_when_it_is_far_enough() {
        for (percent, hours, shown) in [
            (
                20,
                Some(5),
                pair("Lasts until Thursday", "About 10 h of use"),
            ),
            // The hours are still being learned.
            (
                20,
                None,
                pair("Lasts until Thursday", "Measured 0 of 5% of use"),
            ),
            // Not a whole day any more, and low.
            (
                9,
                Some(5),
                pair("About 5 h of use", "Full battery: about 50 h"),
            ),
            (
                15,
                Some(5),
                pair("About 8 h of use", "Full battery: about 50 h"),
            ),
            (
                9,
                None,
                pair("Not enough data yet", "Measured 0 of 5% of use"),
            ),
        ] {
            let view = mouse(percent, PollingRate::Hz1000);
            let past = slow_past(percent, hours);

            let outlook = Outlook::of(&view, Some(&past), 15);

            assert_eq!(texts(outlook, &view, Language::English), shown);
        }
    }

    #[test]
    fn outlook_tells_what_the_battery_does_otherwise() {
        let polish = Language::Polish;
        let mut view = mouse(60, PollingRate::Hz1000);
        let now = |view: &DeviceView, past: Option<&BatteryPast>| {
            texts(Outlook::of(view, past, 20), view, polish)
        };

        view.battery = Battery::new(60, true).ok();
        assert_eq!(now(&view, None), pair("Ładuje się", "60%"));
        view.connection = Some(Connection::Wired);
        view.battery = Battery::new(100, false).ok();
        assert_eq!(now(&view, None), pair("Naładowana", "Podłączona do kabla"));
        view.connection = None;
        assert_eq!(now(&view, None), pair("Brak połączenia", "ostatnio 100%"));
        view.connection = Some(Connection::Wireless);
        view.battery = None;
        let unknown = pair("Za mało danych", "Pokaże się po kilku godzinach używania");
        assert_eq!(now(&view, None), unknown);
        view.battery = Battery::new(0, false).ok();
        let past = sample_past(SampleState::Connected);
        assert_eq!(now(&view, Some(&past)).0, "Mniej niż 1 h używania");
    }

    #[test]
    fn outlook_on_the_cable_is_full_only_when_the_level_is_high() {
        let mut view = mouse(30, PollingRate::Hz1000);
        view.connection = Some(Connection::Wired);
        view.last_connection = Connection::Wired;
        assert!(matches!(Outlook::of(&view, None, 20), Outlook::Unknown(_)));

        // A headset says that it charges as long as the cable is there.
        view.connection = Some(Connection::Wireless);
        view.battery = Battery::new(100, true).ok();
        assert_eq!(Outlook::of(&view, None, 20), Outlook::Full);
    }

    #[test]
    fn drain_on_the_cable_is_that_of_the_rate_before() {
        let strings = Language::English.strings();
        let mut readings = sample_past(SampleState::Connected).readings;
        let before = drain_text(&readings, strings);
        let last = *readings.last().unwrap();
        for power in [PowerState::Cable, PowerState::Charging] {
            let load = Load {
                rate: Some(PollingRate::Hz1000),
                light: None,
            };
            readings.push(Reading {
                power,
                used: Some(0),
                load,
                ..last
            });
        }

        assert_eq!(drain_text(&readings, strings), before);
        assert_ne!(before, strings.not_enough_data);
    }

    #[test]
    fn charge_text_names_the_day_of_the_charge() {
        let day = |hours: u64| {
            let reading = |time, percent, power| Reading {
                time,
                percent,
                power,
                used: Some(3600),
                load: Load::default(),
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
}
