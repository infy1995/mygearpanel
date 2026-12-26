//! The Battery tab of a device: how long it lasts, and what the app does
//! with it.

use mygearpanel_i18n::Strings;
use mygearpanel_ui::Element;
use mygearpanel_ui::widget::{Card, Choices, Switch};

use crate::app::{HelpTopic, Msg};
use crate::devices::DeviceView;
use crate::preferences::Preferences;
use crate::setting_rows::{device_page, short_row, with_help};

/// The levels in percent offered as the low one.
const LOW_LEVELS: [u8; 4] = [10, 15, 20, 30];

/// Returns the Battery tab of `view`. Nothing on it needs the device, so it
/// works the same while that is not connected.
pub(crate) fn battery_tab(
    view: &DeviceView,
    preferences: &Preferences,
    help: Option<HelpTopic>,
    strings: &Strings,
) -> Element<Msg> {
    device_page(vec![options_card(view, preferences, help, strings)], None)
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
        .child(short_row(switch));
    let text = strings.low_battery_level_hint;
    with_help(card, HelpTopic::LowBattery, text, help).into()
}
