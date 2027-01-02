//! The page of the selected device, the same for every kind of device.
//!
//! It is the only place that puts the parts of such a page together: the head with the name,
//! the profiles and the state, the tabs, and what the open tab shows. Which tabs there are
//! is decided in [`device_tabs`](crate::device_tabs); what a tab shows comes from the module
//! of the tab.

use std::collections::BTreeSet;

use mygearpanel_core::{Connection, DeviceKind, KeyLayer, Lighting};
use mygearpanel_i18n::Strings;
use mygearpanel_ui::tell::Tone;
use mygearpanel_ui::widget::{Badge, Banner, Button, Group, Groups, PageHead, PartMap, Tabs};
use mygearpanel_ui::{Align, Element, Glyph, Length, Replay, Space};

use crate::app::{
    DeviceSummary, DeviceTab, HelpTopic, Model, Msg, Page, ShownFailure, asked_of_headset,
    bar_number, controlled_lights, device_line, failure_message, has_low_battery, is_in_use,
    is_left_alone, last_static_color, other_layer, shown_debounce, shown_dpi_levels,
    shown_key_pairs, shown_keys, shown_lighting, shown_on_page, shown_scroll_guard, shown_sleep,
    shown_stored_light, shown_works, source_in_use, vendor_app_texts,
};
use crate::battery_page::{self, BatteryState};
use crate::control::{ControlChange, ControlConfig, Source};
use crate::controlled_keys::ControlledKeys;
use crate::data_file::FileProblem;
use crate::device_tab::{self, DeviceTabState};
use crate::device_tabs::{tab_name, tabs_of};
use crate::devices::{DeviceView, FailedAction, MacrosState, VendorApp};
use crate::headset_page;
use crate::key_test_page;
use crate::keyboard_page::{self, Drawing, lights_map, plain_drawing};
use crate::keys_page;
use crate::macro_drafts::can_change_keys;
use crate::macro_rows::MacroRows;
use crate::mouse_page;
use crate::profile_menu::{self, ProfileList};
use crate::profiles::ControlProfiles;
use crate::programmed_keys::ProgrammedKeys;
use crate::setting_rows::muted;
use crate::setting_undo::{back_to, has_undo, undoable};
use crate::settings_store::DeviceKey;
use crate::snap_tap_page::{self, SnapTapState};
use crate::stored_light_page::{self, KeysState, StoredState};
use crate::stored_works::stored_keys_of;

/// What a tab hands over. The page puts it into its workbench ([`Element::workbench`]).
#[derive(Debug)]
pub(crate) struct TabContent {
    /// The drawing of the device that its options are about; `None` if they are about nothing on
    /// it.
    pub drawing: Option<Drawing>,
    /// What it alone has to say above its groups. A [`notice`] about the whole device takes its
    /// place.
    pub notice: Option<Banner<Msg>>,
    /// Its groups of options, one below the other.
    pub groups: Vec<Element<Msg>>,
    /// What it plays once.
    pub replay: Option<Replay>,
}

impl TabContent {
    /// Creates a tab with `groups`, which draws, says and plays nothing.
    pub fn new(groups: impl IntoIterator<Item = Element<Msg>>) -> Self {
        Self {
            drawing: None,
            notice: None,
            groups: groups.into_iter().collect(),
            replay: None,
        }
    }

    /// Returns its options as they lie on the panel, below its notice.
    pub fn options(self) -> Element<Msg> {
        let notice = self.notice.map(|notice| notice.in_panel().into());
        // By a name, so the focus stays when the notice comes or goes.
        let groups = Element::from(Groups::new(self.groups)).key("groups");
        Element::column(notice.into_iter().chain([groups]).collect()).replay(self.replay)
    }
}

/// Returns the page of `device`, the selected one: the [`head`], the drawing and the tabs, which
/// stay, and the panel with the [`banners`] and the options of the open tab, which scrolls. A
/// message moves only what is on the panel.
pub(crate) fn view(model: &Model, device: &DeviceSummary) -> Element<Msg> {
    let mut on_panel = banners(model, |banner| banner.in_panel().into());
    let mut drawing = None;
    let mut bar = None;
    if let Some(view) = model.device_views.get(model.selected_device) {
        let strings = model.strings();
        let tabs = tabs_of(view);
        let names = tabs.iter().enumerate();
        let names =
            names.map(|(index, tab)| (tab_name(*tab, strings).into(), Msg::SelectTab(index)));
        // As in the head, those of another device are others.
        bar =
            tabs_bar(names.collect(), model.selected_tab).map(|bar| bar.key((&device.ids, "tabs")));
        if let Some(&active) = tabs.get(model.selected_tab) {
            let profiles = profiles_of(model, view);
            let control = profiles.as_ref().map(ControlProfiles::current);
            let left_alone = is_left_alone(model, view);
            let why =
                notice(view, active, left_alone, strings).or_else(|| buttons_note(model, view));
            let on_memory = view.has_two_sources() && source_in_use(model, view.key) != Source::App;
            let is_release = |shown: &ShownFailure| {
                let failure = shown.failure;
                failure.device == view.key && failure.action == FailedAction::ReleaseControl
            };
            let has_failed = model.failures.iter().any(is_release);
            // The banner about the program of its vendor says enough, and one that it did not go
            // back to its memory says the opposite.
            let memory = (on_memory && !has_failed && vendor_app_texts(model).is_empty())
                .then(|| {
                    let mode = shown_lighting(model, view).mode;
                    let one_color = matches!(mode, Lighting::Static(_));
                    device_tab::memory_bar(view, active, one_color, strings)
                })
                .flatten();
            let mut content = tab_content(model, view, control, active);
            // Nothing was read of it yet, and an empty panel would look broken.
            if content.groups.is_empty()
                && let Some((_, reason)) = silence(view, left_alone, strings)
            {
                content.groups = vec![Group::new().child(muted(reason)).into()];
            }
            // Above the tab and by the same name on each: told once, not again on the next one.
            let note = source_note(model, view).filter(|_| why.is_none());
            content.notice = match note {
                Some(_) => None,
                None => why.or(memory).or(content.notice),
            };
            on_panel.extend(source_line(model, view, note));
            let own = content.drawing.take();
            drawing = own.or_else(|| still_drawing(model, view, profiles.as_ref()));
            // The banners belong to no device.
            on_panel.push(content.options().key((&device.ids, "tab")));
        }
    }
    let options = Element::column(on_panel)
        .width(Length::Fill)
        .scrollable()
        .scroll_name(shown_on_page(model));
    // The same for every tab, so it is named here.
    let name = (model.strings().drawing_of)(&device.name);
    let drawing = drawing.map(|(element, room)| (element.told(name), room));
    Element::workbench(head(model, device), drawing, bar, options)
}

/// Returns the head of the page of `device`, the selected one: its name, its state with the
/// badges, the step back to an old value, and its profiles.
fn head(model: &Model, device: &DeviceSummary) -> Element<Msg> {
    let strings = model.strings();
    let view = model.device_views.get(model.selected_device);
    let mut head = PageHead::new(&device.name);
    if let Some(number) = bar_number(model, model.selected_device) {
        head = head.number(number);
    }
    let low = view.filter(|view| has_low_battery(model, view));
    head = if let Some(battery) = low.and_then(|view| view.battery) {
        let badge = Badge::warning((strings.low_battery_badge)(battery.percent));
        head.badge(badge.told((strings.low_battery_told)(battery.percent)))
    } else if let Some(view) = view {
        if let Some((helps, reason)) = silence(view, is_left_alone(model, view), strings) {
            let (state, topic) = (strings.not_answering, HelpTopic::Away);
            let with_level = mouse_page::with_battery(state, view, strings);
            let whole = format!("{with_level} · {helps}");
            let told = mouse_page::told_state(&whole, view, strings);
            let head = head.state(whole).told_state(told);
            head.shorter(format!("{state} · {helps}"))
                .shorter(state)
                .help(
                    (strings.help_for)(state),
                    reason,
                    model.open_help == Some(topic),
                    Msg::ToggleHelp(topic),
                )
        } else {
            let state = device_line(model, view, mouse_page::head_state);
            let told = mouse_page::told_state(&state, view, strings);
            head.state(state).told_state(told)
        }
    } else {
        // Until the worker has reported the device there is nothing to say about it.
        head
    };
    if view.is_some_and(headset_page::is_mic_muted) {
        head = head.badge(Badge::quiet(Glyph::MIC_OFF, strings.mic_muted));
    }
    let news = view.and_then(|view| connection_news(model, view));
    let mut end = Vec::new();
    if let Some(view) = view
        && view.supported.iter().any(|&kind| has_undo(kind))
    {
        let undo = undo_text(model, view).map(|text| (view.key, text));
        end.push(undo_button(undo));
    }
    if let Some(view) = view
        && let Some(profiles) = profiles_of(model, view)
        && profiles.source() == Source::App
    {
        let numbers = 1..=profiles.all().len();
        let list = ProfileList {
            names: numbers.map(|number| number.to_string()).collect(),
            active: profiles.active(),
        };
        let open = model.profile_menu.filter(|(key, _)| *key == view.key);
        end.push(profile_menu::view(
            view.key,
            &list,
            open.map(|(_, menu)| menu),
            view.connection.is_some(),
            strings,
        ));
    }
    if !end.is_empty() {
        head = head.end(Element::row(end).spacing(Space::M).align(Align::Center));
    }
    // The same control of another device is another control: the keyboard focus must not
    // move there.
    let head = Element::from(head).key(&device.ids);
    match news {
        Some((tone, text)) => head.announced(tone, Some(text)),
        None => head,
    }
}

/// Returns what the step back of the setting of `view` changed last says, if there is one.
pub(crate) fn undo_text(model: &Model, view: &DeviceView) -> Option<String> {
    back_to(view, undoable(model, view)?, model.strings())
}

/// Returns what the head of the page of `view` tells by itself: that the device does not
/// answer ([`silence`]), and once it does again, that it is back.
fn connection_news(model: &Model, view: &DeviceView) -> Option<(Tone, String)> {
    let strings = model.strings();
    let name = crate::app::full_name(model, model.selected_device);
    match silence(view, is_left_alone(model, view), strings) {
        Some((helps, _)) => {
            // A sentence each, so what helps starts with a capital.
            let mut rest = helps.chars();
            let first = rest.next().into_iter().flat_map(char::to_uppercase);
            let helps: String = first.chain(rest).collect();
            let state = strings.not_answering.to_lowercase();
            Some((Tone::Polite, format!("{name}: {state}. {helps}")))
        }
        None => view.connection.map(|_| {
            let state = strings.connected.to_lowercase();
            (Tone::Over, format!("{name}: {state}"))
        }),
    }
}

/// Returns the button that gives the setting of a device changed last its old value back, with
/// its hint. Without `undo` only its place is there, so nothing moves when it comes or goes.
pub(crate) fn undo_button(undo: Option<(DeviceKey, String)>) -> Element<Msg> {
    let button = Button::square(Glyph::UNDO);
    match undo {
        Some((device, text)) => {
            // Told with its whole hint: on the desk the first line is only the device.
            let button = button.hint(text.clone()).on_click(Msg::UndoSetting(device));
            // On the desk the hint has two lines; a name has one.
            let button = Element::from(button).told(text.replace('\n', ", "));
            // The button goes with its click: the focus stays near it.
            button.leaves_focus_next()
        }
        None => Element::from(button).only_place(),
    }
}

/// Returns the profiles of the keyboard `view` with who controls it now, if MyGearPanel can.
pub(crate) fn profiles_of(model: &Model, view: &DeviceView) -> Option<ControlProfiles> {
    let can_control = view.control.is_some();
    let source = source_in_use(model, view.key);
    can_control.then(|| {
        let profiles = model.preferences.control_profiles(view.key);
        profiles.with_source(source)
    })
}

/// Returns the messages above the options of the selected device, above all devices or above
/// what the page without a device says, each as `place` puts it there. A failure of a
/// device of the list is said on its page alone; the line of the device with its state tells of it.
pub(crate) fn banners(model: &Model, place: fn(Banner<Msg>) -> Element<Msg>) -> Vec<Element<Msg>> {
    let strings = model.strings();
    let selected = model.device_views.get(model.selected_device);
    let selected = selected.filter(|_| !shows_all_devices(model));
    let apps = vendor_app_texts(model).into_iter();
    let apps = apps.map(|(app, text)| {
        let on_memory = |view: &&DeviceView| {
            view.has_memory && source_in_use(model, view.key) == Source::Device
        };
        if app == VendorApp::LogitechGHub
            && let Some(view) = selected.filter(on_memory)
        {
            return device_tab::control_bar(view.key, strings.g_hub_keeps_mouse, strings);
        }
        if let Some(text) = text {
            return Banner::warning(text);
        }
        // Not "still works": it waits for this program.
        let held = (strings.held_back)(app.name());
        match selected {
            Some(view) => device_tab::control_bar(view.key, held, strings),
            None => Banner::note(held),
        }
    });
    let mut banners: Vec<Element<Msg>> = apps.map(place).collect();
    if let Some(problem) = model.file_problem {
        let text = match problem {
            FileProblem::Damaged => strings.file_damaged,
            FileProblem::Unreadable => strings.file_unreadable,
        };
        let banner = Banner::warning(text).action(strings.dismiss, Msg::DismissFileProblem);
        // The banner below has the same button.
        banners.push(place(banner).key("file problem"));
    }
    if let Some(problem) = model.app_problem {
        let banner = Banner::danger(mouse_page::problem_text(problem, strings))
            .action(strings.dismiss, Msg::DismissProblem);
        // Its own button, whatever failures stand below it.
        banners.push(place(banner).key("app problem"));
    }
    // Each has the same button.
    banners.extend(failure_banners(model).map(|(device, banner)| place(banner).key(device)));
    banners
}

/// Returns the program of its vendor because of which MyGearPanel leaves the keyboard `view` to
/// itself: it runs, and nothing was ever chosen for the keyboard.
pub(crate) fn held_back_by(model: &Model, view: &DeviceView) -> Option<VendorApp> {
    view.control?;
    view.connection?;
    if model.preferences.control_source(view.key) != Source::Unchosen {
        return None;
    }
    let mut apps = model.running_vendor_apps.iter().copied();
    apps.find(|app| app.vendor_id() == view.key.vendor_id())
}

/// Returns whether the page shows all devices, and there are some.
pub(crate) fn shows_all_devices(model: &Model) -> bool {
    model.page == Page::Home && !model.device_views.is_empty()
}

/// Returns the messages about failures on the page of the selected device: its own, and
/// those of devices that are not in the list. The page with all devices has the latter alone.
fn failure_banners(model: &Model) -> impl Iterator<Item = (DeviceKey, Banner<Msg>)> {
    let strings = model.strings();
    let selected = model.device_views.get(model.selected_device);
    let selected = selected.filter(|_| !shows_all_devices(model));
    let selected = selected.map(|view| view.key);
    let shows = move |shown: &&ShownFailure| {
        let device = shown.failure.device;
        selected == Some(device) || model.device_views.iter().all(|view| view.key != device)
    };
    model.failures.iter().filter(shows).map(move |shown| {
        let device = shown.failure.device;
        let banner = Banner::danger(failure_message(model, shown))
            .announced_times(shown.times)
            .action(strings.dismiss, Msg::DismissFailure(device));
        (device, banner)
    })
}

/// Returns what helps with the device `view`, a wireless keyboard or mouse or a headset that
/// does not answer, in a few words, and the whole reason why it may not. The head says it,
/// because it happens many times a day and nothing may move then.
///
/// `None` if it answers, restarts or is left alone while the application of its vendor runs
/// (`left_alone`), and for all others, of which the [`notice`] tells.
fn silence(
    view: &DeviceView,
    left_alone: bool,
    strings: &Strings,
) -> Option<(&'static str, &'static str)> {
    if view.connection.is_some() || view.restarts || left_alone {
        return None;
    }
    match view.info.kind {
        DeviceKind::Keyboard if view.capabilities.battery => {
            Some((strings.press_any_key, strings.keyboard_asleep))
        }
        DeviceKind::Headset if view.answers_one_computer => {
            Some((strings.switch_on_headset, strings.headset_silent))
        }
        DeviceKind::Headset => Some((strings.switch_on_headset, strings.turn_on_headset)),
        DeviceKind::Mouse if view.capabilities.battery => {
            Some((strings.move_mouse, strings.not_connected_hint))
        }
        DeviceKind::Keyboard | DeviceKind::Mouse => None,
    }
}

/// Returns what `tab` of the device `view` says above its groups about the device: why its
/// settings cannot be changed now, unless the head says it ([`silence`]), or what is not
/// known on its connection. While the application of its vendor keeps it away
/// (`left_alone`), the banner about that says why.
///
/// No other place decides it. What it says, and on which tab, differs by kind.
fn notice(
    view: &DeviceView,
    tab: DeviceTab,
    left_alone: bool,
    strings: &Strings,
) -> Option<Banner<Msg>> {
    let is_battery = tab == DeviceTab::Battery;
    match view.info.kind {
        DeviceKind::Mouse => {
            let says = view.connection.is_none() && !view.capabilities.battery;
            says.then(|| Banner::warning(strings.not_connected_hint))
        }
        DeviceKind::Keyboard => match view.connection {
            None => keyboard_away(view, left_alone, strings),
            Some(connection) if is_battery => (connection == Connection::Bluetooth)
                .then(|| Banner::note(strings.charging_not_told)),
            Some(_) => (!view.takes_settings).then(|| Banner::note(strings.keyboard_on_bluetooth)),
        },
        DeviceKind::Headset => None,
    }
}

/// Returns the note that the assignments of the buttons of the mouse `view` are in its memory
/// alone, until the user hides it or lets the mouse use that.
fn buttons_note(model: &Model, view: &DeviceView) -> Option<Banner<Msg>> {
    let strings = model.strings();
    let dismiss = Msg::ButtonsLeftOut(view.key, false);
    let is_shown = model.buttons_left_out.contains(&view.key);
    if !is_shown || source_in_use(model, view.key) != Source::App {
        return None;
    }
    let note = Banner::note(strings.buttons_left_out);
    if !view.has_memory {
        return Some(note.action(strings.dismiss, dismiss));
    }
    let memory = device_tab::choose_source(view.key, Source::Device);
    let note = note.action(strings.use_mouse_memory, memory);
    Some(
        note.second_action(strings.dismiss, dismiss)
            .leaves_focus_next(),
    )
}

/// Returns the note that MyGearPanel controls the keyboard `view` since it is connected, with both
/// answers, until the user chose one of them. It waits while the keyboard is not controlled.
fn source_note(model: &Model, view: &DeviceView) -> Option<Banner<Msg>> {
    let can = view.control?;
    let is_running = view.connection.is_some()
        && view.is_controlled
        && source_in_use(model, view.key) == Source::App;
    let is_open = model.preferences.control_source(view.key) == Source::Unchosen
        || model.answered_note == Some(view.key);
    if !is_running || !is_open {
        return None;
    }
    let strings = model.strings();
    let text = if can.keys {
        strings.first_control
    } else {
        strings.first_control_lights
    };
    let choose = |source| Msg::ChangeControl(view.key, ControlChange::Source(source));
    let note = Banner::note(text)
        .action(strings.use_keyboard_memory, choose(Source::Device))
        .second_action(strings.keep_control, choose(Source::App));
    Some(note.leaves_focus_next())
}

/// Returns the place of the [`source_note`] of `view`: the `note`, or nothing to see, which tells
/// where its settings come from right after the user chose.
fn source_line(
    model: &Model,
    view: &DeviceView,
    note: Option<Banner<Msg>>,
) -> Option<Element<Msg>> {
    if !view.has_two_sources() {
        return None;
    }
    let strings = model.strings();
    let line = note.map_or_else(
        || {
            let source = match source_in_use(model, view.key) {
                Source::App => strings.controlled_by_app,
                Source::Device | Source::Unchosen => device_tab::memory_name(view, strings),
            };
            // No end (`Tone::Over`), which is heard only after a note.
            let told = (model.told_source == Some(view.key))
                .then(|| format!("{}: {source}", strings.settings_source));
            Element::column(Vec::new()).announced(Tone::Polite, told)
        },
        |note| note.in_panel().into(),
    );
    Some(line.key((&view.key, "source")))
}

/// Returns why the keyboard `view`, which is away, is, unless the head says it.
fn keyboard_away(view: &DeviceView, left_alone: bool, strings: &Strings) -> Option<Banner<Msg>> {
    match view.keeps_settings {
        true if left_alone || view.restarts => None,
        _ if view.capabilities.battery => None,
        false => Some(Banner::warning(strings.not_connected_hint)),
        true => Some(Banner::warning(strings.connect_keyboard)),
    }
}

fn tabs_bar(tabs: Vec<(String, Msg)>, selected: usize) -> Option<Element<Msg>> {
    if tabs.len() < 2 {
        return None;
    }
    Some(Tabs::new(tabs, selected).into())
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
    let tested = model.key_test.as_ref();
    keyboard_page::TabState {
        tested: tested.filter(|test| test.has_new_result()),
        shows_animations: !model.without_animations,
        help: model.open_help,
        pick: model.color_pick.as_ref(),
        last_colors: &model.preferences.last_colors,
        gradient: &model.preferences.gradient,
        own_gradient: model.preferences.own_gradient.as_ref(),
        last_fills: &model.last_fills,
        blend: &model.blend,
        takes_color: model.takes_color.is_some(),
        effect_filter: &model.effect_filter,
    }
}

/// Returns the tab "Sensor" of the mouse `view`.
fn sensor_tab(model: &Model, view: &DeviceView) -> TabContent {
    let separate = model.separate_xy.contains(&view.key);
    let levels = shown_dpi_levels(model, view);
    let reach = mouse_page::reach(model, view);
    mouse_page::settings(
        view,
        levels,
        separate,
        reach,
        model.open_help,
        model.strings(),
    )
}

/// Returns the tab with the keys that the keyboard `view` stores, if it stores any, and the
/// layer in view, if it has more than one.
fn stored_keys_tab(
    model: &Model,
    view: &DeviceView,
    tab: keyboard_page::TabState<'_>,
) -> Option<(TabContent, Option<KeyLayer>)> {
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
    let tab = keys_page::keys_tab(layout, &keys, editor, tab, strings);
    Some((tab, keys.layer))
}

/// Returns how the keyboard `view` filters double presses, if it has levels for that.
fn debounce(model: &Model, view: &DeviceView) -> Option<Element<Msg>> {
    let levels = view.capabilities.debounce_levels?;
    let (level, help) = (shown_debounce(model, view), model.open_help);
    let strings = model.strings();
    Some(keys_page::debounce_group(
        view, level, levels, help, strings,
    ))
}

/// Returns the tab "Keys" of the keyboard `view`, which MyGearPanel may `control`. The test of its
/// keys and how they react stand last, but not on the layer with Fn: that is only about what they
/// do there. While a test runs nothing else is there.
fn keys_tab(model: &Model, view: &DeviceView, control: Option<ControlConfig>) -> TabContent {
    let strings = model.strings();
    let running = model.key_test.as_ref().filter(|test| !test.is_over());
    if let Some((test, layout)) = running.zip(view.layout) {
        let drawing = key_test_page::drawing(test, layout, strings);
        let group = key_test_page::group(model, view, layout);
        return TabContent {
            drawing: Some(drawing),
            ..TabContent::new([group].into_iter().chain(debounce(model, view)))
        };
    }
    let state = keyboard_tab_state(model);
    let control = control.unwrap_or_default();
    let layout = view
        .controlled_layout()
        .filter(|_| control.source == Source::App);
    let mut tab = if let Some((tab, layer)) = stored_keys_tab(model, view, state) {
        if layer == Some(KeyLayer::WithFn) {
            return tab;
        }
        tab
    } else if !view.control.is_some_and(|can| can.keys) {
        // Nothing can be taken over.
        TabContent::new([])
    } else if let Some(layout) = layout {
        let editor = &model.key_editor;
        let keys = ControlledKeys {
            device: view,
            layout,
            control: &control,
            editor,
            is_recording: model.recording.is_some_and(|(key, _)| key == view.key),
            replay: model.macro_replay.as_ref(),
            strings,
        };
        keys_page::keys_tab(layout, &keys.view(), editor, state, strings)
    } else {
        TabContent::new([])
    };
    if let Some((test, layout)) = state.tested.zip(view.layout) {
        let drawing = || key_test_page::drawing(test, layout, strings);
        tab.drawing = tab.drawing.or_else(|| Some(drawing()));
    }
    let test = view.layout;
    let test = test.map(|layout| key_test_page::group(model, view, layout));
    tab.groups.extend(test);
    tab.groups.extend(debounce(model, view));
    tab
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
        pick: model.pair_pick.clone(),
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

/// Returns the light that the keyboard `view` stores, as its page shows it.
fn stored_state<'a>(model: &'a Model, view: &DeviceView) -> StoredState<'a> {
    let layout = stored_light_page::key_colors_layout(view);
    StoredState {
        light: shown_stored_light(model, view),
        last_color: last_static_color(model, view.key),
        keys: layout.map(|layout| KeysState {
            layout,
            colors: shown_keys(model, view),
            selection: &model.selection,
            shown: model.lights_view,
        }),
    }
}

/// Returns the drawing beside a tab of `view` that hands over none of its own, which is the same
/// on all of them. `None` for a device without one, on every tab.
///
/// No other place decides it. What it shows comes from the page of its kind.
fn still_drawing(
    model: &Model,
    view: &DeviceView,
    profiles: Option<&ControlProfiles>,
) -> Option<Drawing> {
    match view.info.kind {
        DeviceKind::Mouse => Some(mouse_page::drawing(model, view)),
        DeviceKind::Keyboard => still_map(model, view, profiles).map(plain_drawing),
        DeviceKind::Headset => Some(headset_page::drawing(model, view)),
    }
}

/// Returns the drawing of the keyboard `view` with its lights standing still, on which nothing
/// can be picked. `None` if its layout is not known.
pub(crate) fn still_map(
    model: &Model,
    view: &DeviceView,
    profiles: Option<&ControlProfiles>,
) -> Option<PartMap> {
    let layout = view.layout?;
    let frame = if let Some(effects) = stored_light_page::stored_effects(view) {
        stored_light_page::still_frame(layout, effects, &stored_state(model, view))
    } else {
        let control = profiles.map(ControlProfiles::current);
        keyboard_page::still_frame(layout, shown_lighting(model, view), control.as_ref())
    };
    let nothing = BTreeSet::new();
    Some(lights_map(
        layout,
        frame.as_ref(),
        &nothing,
        model.strings(),
    ))
}

/// Returns what the tab `active` of `view` hands over.
fn tab_content(
    model: &Model,
    view: &DeviceView,
    control: Option<ControlConfig>,
    active: DeviceTab,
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
                let state = stored_state(model, view);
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
        DeviceTab::Keys => keys_tab(model, view, control),
        DeviceTab::SnapTap => {
            let state = snap_tap_state(model, view);
            snap_tap_page::snap_tap_tab(view, &state, keyboard, strings)
        }
        DeviceTab::Device => {
            let state = DeviceTabState {
                is_controlled: view
                    .has_two_sources()
                    .then(|| source_in_use(model, view.key) == Source::App),
                sleep: shown_sleep(model, view),
                asked_of_headset: asked_of_headset(model, view.key),
                connection: connection_text(model, view),
                help: model.open_help,
            };
            device_tab::device_tab(view, &state, strings)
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
                past: past.filter(|past| past.device == view.key),
                view: model.battery_view,
                preferences: &model.preferences,
                help: model.open_help,
            };
            battery_page::battery_tab(view, state, strings)
        }
        DeviceTab::Sound | DeviceTab::Microphone | DeviceTab::Controls => {
            let asked = asked_of_headset(model, view.key);
            headset_page::tab(active, view, &asked, model.open_help, strings)
        }
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_ui::{RecordingCanvas, Theme};

    use super::*;

    #[test]
    fn tabs_bar_shown_only_with_two_or_more_tabs() {
        assert!(tabs_bar(vec![], 0).is_none());
        assert!(tabs_bar(vec![("Settings".to_owned(), Msg::SelectTab(0))], 0).is_none());

        let mut bar = tabs_bar(
            vec![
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
