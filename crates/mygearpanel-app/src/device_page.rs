//! The page of the selected device, the same for every kind of device.
//!
//! It is the only place that puts the parts of such a page together: the head with the name,
//! the profiles and the state, the tabs, and what the open tab shows. Which tabs there are
//! is decided in [`device_tabs`](crate::device_tabs); what a tab shows comes from the module
//! of the tab.

use mygearpanel_core::{Connection, DeviceKind, KeyLayer};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Badge, Banner, PageHead, Tabs};
use mygearpanel_ui::{Element, Glyph, Replay, Space};

use crate::app::{
    DeviceSummary, DeviceTab, Model, Msg, ShownFailure, asked_of_headset, bar_number,
    controlled_lights, device_line, failure_message, has_low_battery, has_running_app, is_in_use,
    last_static_color, other_layer, shown_debounce, shown_dpi_xy, shown_key_pairs, shown_keys,
    shown_lighting, shown_scroll_guard, shown_sleep, shown_stored_light, shown_works,
    vendor_app_texts,
};
use crate::battery_page::{self, BatteryState};
use crate::control::ControlConfig;
use crate::controlled_keys::ControlledKeys;
use crate::data_file::FileProblem;
use crate::device_tab::{self, DeviceTabState};
use crate::device_tabs::{tab_name, tabs_of};
use crate::devices::{DeviceView, MacrosState};
use crate::headset_page;
use crate::keyboard_page;
use crate::keys_page;
use crate::macro_drafts::can_change_keys;
use crate::macro_rows::MacroRows;
use crate::mouse_page;
use crate::profile_menu::{self, ProfileList};
use crate::profiles::ControlProfiles;
use crate::programmed_keys::ProgrammedKeys;
use crate::snap_tap_page::{self, SnapTapState};
use crate::stored_light_page::{self, KeysState, StoredState};
use crate::stored_works::stored_keys_of;

/// What a tab hands over. The page puts it below the head and the tabs.
#[derive(Debug)]
pub(crate) struct TabContent {
    /// What it alone has to say above its cards. A [`notice`] about the whole device takes its
    /// place.
    pub notice: Option<Banner<Msg>>,
    /// Its cards, one below the other.
    pub cards: Vec<Element<Msg>>,
    /// What it plays once.
    pub replay: Option<Replay>,
}

impl TabContent {
    /// Creates a tab with `cards`, which says and plays nothing.
    pub fn new(cards: impl IntoIterator<Item = Element<Msg>>) -> Self {
        Self {
            notice: None,
            cards: cards.into_iter().collect(),
            replay: None,
        }
    }
}

impl From<TabContent> for Element<Msg> {
    fn from(content: TabContent) -> Self {
        let notice = content.notice.map(Self::from);
        Self::column(notice.into_iter().chain(content.cards).collect())
            .spacing(Space::M)
            .replay(content.replay)
    }
}

/// Returns the head of the page of `device`, the selected one: its name, its state with the
/// badges, and its profiles.
pub(crate) fn head(model: &Model, device: &DeviceSummary) -> Element<Msg> {
    let strings = model.strings();
    let view = model.device_views.get(model.selected_device);
    let mut head = PageHead::new(&device.name);
    if let Some(number) = bar_number(model, model.selected_device) {
        head = head.number(number);
    }
    let low = view.filter(|view| has_low_battery(model, view));
    head = if let Some(battery) = low.and_then(|view| view.battery) {
        head.badge(Badge::warning((strings.low_battery_badge)(battery.percent)))
    } else {
        // Until the worker has reported the device there is nothing to say about it.
        match view {
            Some(view) => head.state(device_line(model, view, mouse_page::head_state)),
            None => head,
        }
    };
    if view.is_some_and(headset_page::is_mic_muted) {
        head = head.badge(Badge::quiet(Glyph::MIC_OFF, strings.mic_muted));
    }
    if let Some(view) = view
        && let Some(profiles) = profiles_of(model, view)
        && profiles.is_enabled()
    {
        let numbers = 1..=profiles.all().len();
        let list = ProfileList {
            names: numbers.map(|number| number.to_string()).collect(),
            active: profiles.active(),
        };
        let open = model.profile_menu.filter(|(key, _)| *key == view.key);
        head = head.end(profile_menu::view(
            view.key,
            &list,
            open.map(|(_, menu)| menu),
            view.connection.is_some(),
            strings,
        ));
    }
    // The same control of another device is another control: the keyboard focus must not
    // move there.
    Element::from(head).key(&device.ids)
}

/// Returns the profiles of the keyboard `view`, if MyGearPanel can control it.
fn profiles_of(model: &Model, view: &DeviceView) -> Option<ControlProfiles> {
    let can_control = view.control.is_some();
    can_control.then(|| model.preferences.control_profiles(view.key))
}

/// Returns what is below the [`head`] of the page of `device`, the selected one: the tabs,
/// then the [`banners`] and what the open tab shows. A message moves only what is below the
/// tabs.
pub(crate) fn sections(model: &Model, device: &DeviceSummary) -> Vec<Element<Msg>> {
    let strings = model.strings();
    let mut sections = Vec::new();
    let mut below = banners(model);
    if let Some(view) = model.device_views.get(model.selected_device) {
        let tabs = tabs_of(view);
        let tab_items: Vec<(String, Msg)> = tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| (tab_name(*tab, strings).to_owned(), Msg::SelectTab(index)))
            .collect();
        let profiles = profiles_of(model, view);
        let control = profiles.as_ref().map(ControlProfiles::current);
        if let Some(bar) = tabs_bar(&tab_items, model.selected_tab) {
            // As in the head, those of another device are others.
            sections.push(bar.key((&device.ids, "tabs")));
        }
        let active = tabs.get(model.selected_tab).copied();
        let content = active.map(|active| {
            let app_runs = has_running_app(model, view);
            let why = notice(view, active, app_runs, strings);
            let content = tab_content(model, view, control, active, why.is_some());
            TabContent {
                notice: why.or(content.notice),
                ..content
            }
        });
        // The banners belong to no device.
        below.extend(content.map(|content| Element::from(content).key((&device.ids, "tab"))));
    }
    sections.push(Element::column(below).spacing(Space::M));
    sections
}

/// Returns the messages above the cards of the selected device, or above the card that no
/// device was found.
pub(crate) fn banners(model: &Model) -> Vec<Element<Msg>> {
    let strings = model.strings();
    let apps = vendor_app_texts(model).into_iter();
    let mut banners: Vec<Element<Msg>> = apps.map(|text| Banner::warning(text).into()).collect();
    if let Some(problem) = model.file_problem {
        let text = match problem {
            FileProblem::Damaged => strings.file_damaged,
            FileProblem::Unreadable => strings.file_unreadable,
        };
        banners.push(
            Element::from(
                Banner::warning(text).action(strings.dismiss, Msg::DismissFileProblem),
            )
            // The banner below has the same button.
            .key("file problem"),
        );
    }
    if let Some(problem) = model.app_problem {
        let banner = Banner::danger(mouse_page::problem_text(problem, strings))
            .action(strings.dismiss, Msg::DismissProblem);
        // Its own button, whatever failures stand below it.
        banners.push(Element::from(banner).key("app problem"));
    }
    banners.extend(failure_banners(model));
    banners
}

/// Returns the messages about failures on the page of the selected device: its own, and
/// those of devices that are not in the list.
fn failure_banners(model: &Model) -> impl Iterator<Item = Element<Msg>> {
    let strings = model.strings();
    let selected = model.device_views.get(model.selected_device);
    let selected = selected.map(|view| view.key);
    let shows = move |shown: &&ShownFailure| {
        let device = shown.failure.device;
        selected == Some(device) || model.device_views.iter().all(|view| view.key != device)
    };
    model.failures.iter().filter(shows).map(move |shown| {
        let device = shown.failure.device;
        let banner = Banner::danger(failure_message(model, shown))
            .action(strings.dismiss, Msg::DismissFailure(device));
        // Each has the same button.
        Element::from(banner).key(device)
    })
}

/// Returns what `tab` of the device `view` says above its cards about the device: why its
/// settings cannot be changed now, or what is not known on its connection. While the
/// application of its vendor runs (`app_runs`), the banner about that says why a device that
/// stores its settings itself is away.
///
/// No other place decides it. What it says, and on which tab, differs by kind.
fn notice(
    view: &DeviceView,
    tab: DeviceTab,
    app_runs: bool,
    strings: &Strings,
) -> Option<Banner<Msg>> {
    let is_battery = tab == DeviceTab::Battery;
    match view.info.kind {
        // Nothing on that tab needs the mouse.
        DeviceKind::Mouse if is_battery => None,
        DeviceKind::Mouse => {
            let is_away = view.connection.is_none();
            is_away.then(|| Banner::warning(strings.not_connected_hint))
        }
        DeviceKind::Keyboard => match view.connection {
            None => keyboard_away(view, app_runs, strings),
            Some(connection) if is_battery => (connection == Connection::Bluetooth)
                .then(|| Banner::note(strings.charging_not_told)),
            Some(_) => (!view.takes_settings).then(|| Banner::note(strings.keyboard_on_bluetooth)),
        },
        DeviceKind::Headset if view.connection.is_some() || app_runs => None,
        // It may be on though it seems off. That is no warning where nothing needs it.
        DeviceKind::Headset if view.answers_one_computer && is_battery => {
            Some(Banner::note(strings.headset_silent))
        }
        DeviceKind::Headset if view.answers_one_computer => {
            Some(Banner::warning(strings.headset_silent))
        }
        DeviceKind::Headset if is_battery => None,
        DeviceKind::Headset => Some(Banner::warning(strings.turn_on_headset)),
    }
}

/// Returns why the keyboard `view`, which is away, is.
fn keyboard_away(view: &DeviceView, app_runs: bool, strings: &Strings) -> Option<Banner<Msg>> {
    match view.keeps_settings {
        true if app_runs => None,
        true if view.restarts => Some(Banner::warning(strings.keyboard_restarts)),
        // One with a battery sleeps many times a day, so this is no warning.
        _ if view.capabilities.battery => Some(Banner::note(strings.keyboard_asleep)),
        false => Some(Banner::warning(strings.not_connected_hint)),
        true => Some(Banner::warning(strings.connect_keyboard)),
    }
}

fn tabs_bar(tabs: &[(String, Msg)], selected: usize) -> Option<Element<Msg>> {
    if tabs.len() < 2 {
        return None;
    }
    Some(Tabs::new(tabs.iter().cloned(), selected).into())
}

/// Returns how `view` is connected, or why it is not, as its page says it.
fn connection_text(model: &Model, view: &DeviceView) -> &'static str {
    if is_in_use(model, view) {
        model.strings().in_use
    } else {
        mouse_page::connection_text(view, model.strings())
    }
}

/// Returns what the tabs of a keyboard need besides it.
fn keyboard_tab_state(model: &Model) -> keyboard_page::TabState<'_> {
    keyboard_page::TabState {
        shows_animations: !model.without_animations,
        help: model.open_help,
        pick: model.color_pick.as_ref(),
        last_colors: &model.preferences.last_colors,
        gradient: &model.preferences.gradient,
        blend: &model.blend,
        takes_color: model.takes_color.is_some(),
        effect_filter: &model.effect_filter,
    }
}

/// Returns the tab "Sensor" of the mouse `view`.
fn sensor_tab(model: &Model, view: &DeviceView) -> TabContent {
    let separate = model.separate_xy.contains(&view.key);
    let dpi = shown_dpi_xy(model, view);
    mouse_page::settings(view, dpi, separate, model.open_help, model.strings())
}

/// Returns the tab with the keys that the keyboard `view` stores, if it stores any.
fn stored_keys_tab(
    model: &Model,
    view: &DeviceView,
    tab: keyboard_page::TabState<'_>,
) -> Option<TabContent> {
    let strings = model.strings();
    let (spec, layout) = stored_keys_of(view)?;
    let editor = &model.key_editor;
    let layer = editor.layer();
    let works = shown_works(model, view, layer);
    let others = shown_works(model, view, other_layer(layer));
    let keys = ProgrammedKeys {
        device: view,
        spec,
        layout,
        works: works.as_ref(),
        others: others.as_ref(),
        editor,
        can_change: can_change_keys(model, view),
        macros: MacroRows::new(model, view, layout),
        strings,
    };
    let keys = keys.view();
    Some(keys_page::keys_tab(layout, &keys, editor, tab, strings))
}

/// Returns what the tab with the pairs of keys of `view` shows.
fn snap_tap_state(model: &Model, view: &DeviceView) -> SnapTapState {
    let pairs = shown_key_pairs(model, view);
    let shows = |device, pair| {
        let shown = pairs.as_ref().and_then(|it| model.pair_pick.shown_in(it));
        let is_shown = shown.is_some_and(|it| it.is(pair));
        device == view.key && is_shown && model.pair_pick.new_pair().is_none()
    };
    let example = model.pair_example;
    let example = example.filter(|example| shows(example.device, example.pair));
    let macros = view.macros.as_ref();
    let is_unfinished = macros.is_some_and(|macros| macros.state == MacrosState::Unfinished);
    let mut tabs = tabs_of(view).into_iter();
    let keys_tab = tabs.position(|tab| tab == DeviceTab::Keys);
    let both_arrive = model.both_arrive;
    let both_arrive = both_arrive.is_some_and(|(device, pair)| shows(device, pair));
    SnapTapState {
        pairs,
        pick: model.pair_pick,
        works: [KeyLayer::Plain, KeyLayer::WithFn].map(|layer| shown_works(model, view, layer)),
        example: example.map(|example| example.number),
        both_arrive: both_arrive && view.pairs_on != Some(false),
        can_change: can_change_keys(model, view),
        open_keys: is_unfinished
            .then_some(keys_tab)
            .flatten()
            .map(Msg::SelectTab),
        has_asked: model.asked_keys.of(view.key).next().is_some(),
        switched: model.pairs_switched,
    }
}

/// Returns what the tab `active` of `view` hands over. `has_notice` says whether something
/// stands above its cards already.
fn tab_content(
    model: &Model,
    view: &DeviceView,
    control: Option<ControlConfig>,
    active: DeviceTab,
    has_notice: bool,
) -> TabContent {
    let strings = model.strings();
    let keyboard = keyboard_tab_state(model);
    match active {
        DeviceTab::Sensor => sensor_tab(model, view),
        DeviceTab::Buttons => {
            let guard = shown_scroll_guard(model, view);
            mouse_page::buttons_tab(view, guard, model.open_help, strings)
        }
        DeviceTab::Lighting => {
            if let Some(effects) = stored_light_page::stored_effects(view) {
                let layout = stored_light_page::key_colors_layout(view);
                let state = StoredState {
                    light: shown_stored_light(model, view),
                    last_color: last_static_color(model, view.key),
                    keys: layout.map(|layout| KeysState {
                        layout,
                        colors: shown_keys(model, view),
                        selection: &model.selection,
                        shown: model.lights_view,
                    }),
                };
                return stored_light_page::stored_light_tab(
                    view, effects, &state, keyboard, strings,
                );
            }
            let lighting = shown_lighting(model, view);
            let lights = control
                .as_ref()
                .map(|control| controlled_lights(model, control));
            keyboard_page::lighting_tab(view, lighting, lights, keyboard, strings)
        }
        DeviceTab::Keys => {
            if let Some(tab) = stored_keys_tab(model, view, keyboard) {
                return tab;
            }
            let control = control.unwrap_or_default();
            let Some(layout) = view.controlled_layout().filter(|_| control.enabled) else {
                let card = keyboard_page::take_over_card(view, model.open_help, strings);
                return TabContent::new([card]);
            };
            let keys = ControlledKeys {
                device: view,
                layout,
                control: &control,
                editor: &model.key_editor,
                is_recording: model.recording.is_some_and(|(key, _)| key == view.key),
                replay: model.macro_replay.as_ref(),
                strings,
            };
            let editor = &model.key_editor;
            keys_page::keys_tab(layout, &keys.view(), editor, keyboard, strings)
        }
        DeviceTab::SnapTap => {
            let state = snap_tap_state(model, view);
            snap_tap_page::snap_tap_tab(view, &state, keyboard, strings)
        }
        DeviceTab::Device => {
            let state = DeviceTabState {
                is_controlled: control.map(|control| control.enabled),
                sleep: shown_sleep(model, view),
                debounce: shown_debounce(model, view),
                headset: headset_page::shown_settings(view, &asked_of_headset(model, view.key)),
                connection: connection_text(model, view),
                help: model.open_help,
            };
            device_tab::device_tab(view, state, strings)
        }
        DeviceTab::Display => {
            let oled = model.preferences.oled_config(view.key);
            let picture = model.oled_picture.as_ref();
            let picture = picture.filter(|picture| picture.device == view.key);
            keyboard_page::oled_tab(view, (&oled, picture), keyboard, strings)
        }
        DeviceTab::Battery => {
            let past = model.battery_past.as_ref();
            let state = BatteryState {
                has_notice,
                past: past.filter(|past| past.device == view.key),
                view: model.battery_view,
                preferences: &model.preferences,
                help: model.open_help,
            };
            battery_page::battery_tab(view, state, strings)
        }
        DeviceTab::Sound | DeviceTab::Microphone | DeviceTab::Controls => {
            let asked = asked_of_headset(model, view.key);
            let settings = headset_page::shown_settings(view, &asked);
            headset_page::tab(active, view, settings, model.open_help, strings)
        }
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_ui::{RecordingCanvas, Theme};

    use super::*;

    #[test]
    fn tabs_bar_shown_only_with_two_or_more_tabs() {
        assert!(tabs_bar(&[], 0).is_none());
        assert!(tabs_bar(&[("Settings".to_owned(), Msg::SelectTab(0))], 0).is_none());

        let mut bar = tabs_bar(
            &[
                ("Settings".to_owned(), Msg::SelectTab(0)),
                ("Lighting".to_owned(), Msg::SelectTab(1)),
            ],
            0,
        )
        .expect("tab bar for two tabs");
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        bar.layout(
            mygearpanel_ui::Rect::new(0.0, 0.0, 600.0, 100.0),
            &mut canvas,
            &theme,
        );
        bar.paint(
            &mut canvas,
            &theme,
            &mygearpanel_ui::element::Interaction::default(),
        );
        let rendered = canvas.texts();
        assert!(rendered.contains(&"Settings"), "{rendered:?}");
        assert!(rendered.contains(&"Lighting"), "{rendered:?}");
    }
}
