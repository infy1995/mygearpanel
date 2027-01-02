//! What stands where on the page of a device, and what the notice above the groups says:
//! every sample device, on each of its tabs, in every situation that it can be in.
//!
//! Everything is read from what the page paints, so a test does not depend on how the page
//! is built.

use std::collections::{BTreeMap, BTreeSet};

use mygearpanel_app::app::{self, Model, Msg, Page};
use mygearpanel_app::devices::{DeviceView, VendorApp};
use mygearpanel_app::preferences::Preferences;
use mygearpanel_app::sample::{SampleState, devices_in, steps_in};
use mygearpanel_core::{Connection, DeviceKind, SettingKind};
use mygearpanel_i18n::{Language, Strings};
use mygearpanel_ui::canvas::{DrawCall, Fill};
use mygearpanel_ui::element::Interaction;
use mygearpanel_ui::{Glyph, RecordingCanvas, Rect, Size, TextRole, Theme};

/// A window in which every page is in view whole.
const WINDOW: Size = Size::new(1280.0, 6000.0);

/// What stands above the groups, then where: the device, its situation and its tabs. Where a
/// sample differs from the others its name follows.
///
/// These are left out because they cannot be ([`Situation::of`]): the application of a
/// vendor for the Onionite, which has none; iCUE beside a connected device; Bluetooth for
/// all but the Onionite; a restart of a device that does not store its polling rate.
const NOTICES: &str = r#"
note: Buttons use their factory functions. Your own are still stored in the mouse. [Use the mouse's memory]
  PRO X SUPERLIGHT 2, Connected: Sensor in mouse-buttons-left-out, Buttons in mouse-buttons-left-out, Battery in mouse-buttons-left-out, Device in mouse-buttons-left-out
  PRO X SUPERLIGHT 2, Away: Sensor in mouse-buttons-left-out, Buttons in mouse-buttons-left-out, Battery in mouse-buttons-left-out, Device in mouse-buttons-left-out
  PRO X SUPERLIGHT 2, AppRuns: Sensor in mouse-buttons-left-out, Buttons in mouse-buttons-left-out, Battery in mouse-buttons-left-out, Device in mouse-buttons-left-out
  PRO X SUPERLIGHT 2, AppRunsAway: Sensor in mouse-buttons-left-out, Buttons in mouse-buttons-left-out, Battery in mouse-buttons-left-out, Device in mouse-buttons-left-out
note: Connect the cable or the receiver to change settings. What the keyboard has stored keeps working.
  ALU104 Onionite, Bluetooth: Lighting, Keys, Snap Tap, Device
note: MyGearPanel now controls the lighting and keys. The keyboard's own profiles and macros are still in its memory. [Use the keyboard's memory]
  K100 RGB, Connected: Lighting in keyboard and bar-2 and bar-4 and bar-6 and bar-10 and bar-all-states, Keys in keyboard and bar-2 and bar-4 and bar-6 and bar-10 and bar-all-states, Device in keyboard and bar-2 and bar-4 and bar-6 and bar-10 and bar-all-states
note: MyGearPanel now controls the lighting. The keyboard's own colors are still in its memory. [Use the keyboard's memory]
  Apex Pro, Connected: Lighting in keyboard-lights-first, Keys in keyboard-lights-first, Display in keyboard-lights-first, Device in keyboard-lights-first
note: On Bluetooth the keyboard does not tell whether it charges. The chart shows a charge once the level has risen.
  ALU104 Onionite, Bluetooth: Battery
note: The keyboard does not tell its color. Choose one, and the other options work again.
  ALU104 Onionite, Connected: Lighting in keyboard-light-unknown and keyboard-light-asleep
note: The keyboard shows the effect "Wave" now. It shows these colors when you turn them on or choose a color. [Turn on]
  ALU104 Onionite, Connected: Lighting in keyboard-light-keys-note
note: The mouse uses the settings in its own memory. [Control from MyGearPanel]
  PRO X SUPERLIGHT 2, Connected: Sensor in mouse-memory, Buttons in mouse-memory
note: The whole keyboard has the color chosen here. [Control from MyGearPanel]
  Apex Pro, Connected: Lighting in keyboard-memory
nothing
  ALU104 Onionite, Connected: Lighting, Keys, Snap Tap, Battery, Device
  ALU104 Onionite, Away: Lighting, Keys, Snap Tap, Battery, Device
  ALU104 Onionite, BluetoothAway: Lighting, Keys, Snap Tap, Battery, Device
  Apex Pro, Connected: Lighting, Keys, Display, Device
  Apex Pro, AppRuns: Lighting, Keys, Display, Device
  Arctis Nova 7 Wireless, Connected: Sound, Microphone, Battery, Device
  Arctis Nova 7 Wireless, Away: Sound, Microphone, Battery, Device
  Arctis Nova 7 Wireless, AppRuns: Sound, Microphone, Battery, Device
  Arctis Nova 7 Wireless, AppRunsAway: Sound, Microphone, Battery, Device
  K100 RGB, Connected: Lighting, Keys, Device
  K100 RGB, AppRunsAway: Lighting, Keys, Device
  K100 RGB, Restarts: Lighting, Keys, Device
  K100 RGB, AppRunsRestarts: Lighting, Keys, Device
  PRO X SUPERLIGHT 2, Connected: Sensor, Buttons, Battery, Device
  PRO X SUPERLIGHT 2, Away: Sensor, Buttons, Battery, Device
  PRO X SUPERLIGHT 2, AppRuns: Sensor, Buttons, Battery, Device
  PRO X SUPERLIGHT 2, AppRunsAway: Sensor, Buttons, Battery, Device
  PRO X Wireless, Connected: Sensor, Buttons, Battery, Device
  PRO X Wireless, Away: Sensor, Buttons, Battery, Device
  PRO X Wireless, AppRuns: Sensor, Buttons, Battery, Device
  PRO X Wireless, AppRunsAway: Sensor, Buttons, Battery, Device
  Stealth Pro II, Connected: Sound, Microphone, Controls, Battery, Device
  Stealth Pro II, Away: Sound, Microphone, Controls, Battery, Device
  Stealth Pro II, AppRuns: Sound, Microphone, Controls, Battery, Device
  Stealth Pro II, AppRunsAway: Sound, Microphone, Controls, Battery, Device
  Virtuoso, Connected: Battery, Device
  Virtuoso, Away: Battery, Device
  Virtuoso, AppRunsAway: Battery, Device
warning: A change of a macro was not finished. Finish it before you change a pair. [Open "Keys"]
  ALU104 Onionite, Connected: Snap Tap in keyboard-stored-macro-unfinished and keyboard-stored-macro-unfinished-ask and keyboard-stored-macro-finishing and keyboard-stored-macro-unfinished-removal and keyboard-stored-macro-unclear
  ALU104 Onionite, Away: Snap Tap in keyboard-stored-macro-unfinished and keyboard-stored-macro-unfinished-ask and keyboard-stored-macro-finishing and keyboard-stored-macro-unfinished-removal and keyboard-stored-macro-unclear
  ALU104 Onionite, BluetoothAway: Snap Tap in keyboard-stored-macro-unfinished and keyboard-stored-macro-unfinished-ask and keyboard-stored-macro-finishing and keyboard-stored-macro-unfinished-removal and keyboard-stored-macro-unclear
warning: The device is asleep, off or out of range. These values are applied when it connects again.
  Apex Pro, Away: Lighting, Keys, Display, Device
  Apex Pro, AppRunsAway: Lighting, Keys, Display, Device
  K100 RGB, Away: Device in several and failure
  K100 RGB, AppRunsAway: Device in several and failure
warning: The keyboard is not connected.
  K100 RGB, Away: Lighting, Keys, Device
"#;

/// What a device goes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Situation {
    /// It is connected and takes settings.
    Connected,
    /// It is asleep, off or out of range.
    Away,
    /// It is connected while the application of its vendor runs.
    AppRuns,
    /// It is away while that runs.
    AppRunsAway,
    /// It is connected with Bluetooth.
    Bluetooth,
    /// It is away and was connected with Bluetooth.
    BluetoothAway,
    /// It restarts after a change of its polling rate.
    Restarts,
    /// It restarts while the application of its vendor runs.
    AppRunsRestarts,
}

impl Situation {
    const ALL: [Self; 8] = [
        Self::Connected,
        Self::Away,
        Self::AppRuns,
        Self::AppRunsAway,
        Self::Bluetooth,
        Self::BluetoothAway,
        Self::Restarts,
        Self::AppRunsRestarts,
    ];

    /// Returns whether the application of the vendor runs.
    const fn has_app(self) -> bool {
        matches!(
            self,
            Self::AppRuns | Self::AppRunsAway | Self::AppRunsRestarts
        )
    }

    /// Returns `device` in this situation, unless it cannot be in it.
    fn of(self, device: &DeviceView) -> Option<DeviceView> {
        let app = app_of(device);
        if self.has_app() && app.is_none() {
            return None;
        }
        let bluetooth = matches!(self, Self::Bluetooth | Self::BluetoothAway);
        // The only driver that finds a device on Bluetooth is that of the Onionite.
        if bluetooth && device.info.vendor_id != 0x0c45 {
            return None;
        }
        // The worker closes the devices of Corsair while iCUE runs.
        if self == Self::AppRuns && app == Some(VendorApp::CorsairIcue) {
            return None;
        }
        // Only a device that stores its polling rate itself restarts for another one.
        let restarts = matches!(self, Self::Restarts | Self::AppRunsRestarts);
        let stores_rate =
            device.keeps_settings && device.supported.contains(&SettingKind::PollingRate);
        if restarts && !stores_rate {
            return None;
        }
        let last_connection = match (bluetooth, device.last_connection) {
            (true, _) => Connection::Bluetooth,
            (false, Connection::Bluetooth) => Connection::Wireless,
            (false, connection) => connection,
        };
        let is_connected = matches!(self, Self::Connected | Self::AppRuns | Self::Bluetooth);
        Some(DeviceView {
            connection: is_connected.then_some(last_connection),
            last_connection,
            takes_settings: !bluetooth,
            restarts,
            ..device.clone()
        })
    }
}

/// Returns the application that talks to the devices of the vendor of `device`.
fn app_of(device: &DeviceView) -> Option<VendorApp> {
    [
        VendorApp::LogitechGHub,
        VendorApp::SteelSeriesGg,
        VendorApp::TurtleBeachSwarm,
        VendorApp::CorsairIcue,
    ]
    .into_iter()
    .find(|app| app.vendor_id() == device.info.vendor_id)
}

/// A part of the page of a device, as it is painted.
#[derive(Debug, Clone, PartialEq)]
enum Part {
    /// The name of the device.
    Head,
    /// The names of the tabs.
    Tabs(Vec<String>),
    /// A message about a failure, a file or the application of a vendor.
    Banner,
    /// The notice above the groups with its tone, its text and the name of its button.
    Notice(String),
    /// The groups of options.
    Groups,
}

/// Returns the parts of the page of `model` in the order in which they are painted.
fn parts(model: &Model) -> Vec<(Part, Rect)> {
    let theme = Theme::dark();
    let mut root = app::view(model);
    let window = Rect::new(0.0, 0.0, WINDOW.width, WINDOW.height);
    root.layout(window, &mut RecordingCanvas::new(), &theme);
    // Beside the bar: the head and the page below it.
    let page = root.children().last().expect("a page");
    let mut canvas = RecordingCanvas::new();
    page.paint(&mut canvas, &theme, &Interaction::default());
    let tab_names = tab_names(model.strings());
    // An option may have the name of a tab.
    let bar = page.children().get(2).map(mygearpanel_ui::Element::rect);
    let is_tab = |text: &str, rect: Rect| {
        tab_names.contains(&text) && bar.is_some_and(|bar| bar.contains(rect.center()))
    };
    let mut found: Vec<(Part, Rect)> = Vec::new();
    let mut calls = canvas.calls();
    while let [call, rest @ ..] = calls {
        found.extend(message_at(calls, &theme, model.strings()));
        calls = rest;
        let DrawCall::Text {
            text, rect, style, ..
        } = call
        else {
            continue;
        };
        match found.last_mut() {
            _ if *style == theme.text_style(TextRole::PageTitle) => {
                found.push((Part::Head, *rect));
            }
            Some((Part::Head, _)) if is_tab(text, *rect) => {
                found.push((Part::Tabs(vec![text.clone()]), *rect));
            }
            Some((Part::Tabs(tabs), _)) if is_tab(text, *rect) => {
                tabs.push(text.clone());
            }
            _ => {}
        }
    }
    // They end what the tab shows, which ends what is on the panel.
    let options = page.children().last();
    let content = options.and_then(|options| options.children().last());
    let groups = content.and_then(|content| content.children().last());
    let shown = groups.filter(|groups| !groups.children().is_empty());
    found.extend(shown.map(|groups| (Part::Groups, groups.rect())));
    found
}

/// Returns the message that `calls` start with: its background, the
/// sign of its tone, its text and maybe a button on it.
fn message_at(calls: &[DrawCall], theme: &Theme, strings: &Strings) -> Option<(Part, Rect)> {
    let [
        DrawCall::FillRect {
            rect,
            fill: Fill::Solid(color),
            ..
        },
        DrawCall::Icon { glyph, .. },
        DrawCall::Text { text, .. },
        rest @ ..,
    ] = calls
    else {
        return None;
    };
    if ![theme.colors.control, theme.colors.failure_surface].contains(color) {
        return None;
    }
    // About a file or the application of a vendor.
    let banners = [
        strings.file_damaged,
        strings.g_hub_running,
        strings.g_hub_keeps_mouse,
        strings.steelseries_gg_running,
        strings.turtle_beach_swarm_running,
        strings.icue_running,
    ];
    let held = (strings.held_back)(VendorApp::SteelSeriesGg.name());
    // No notice is about a failure.
    if *glyph == Glyph::ERROR || banners.contains(&text.as_str()) || *text == held {
        return Some((Part::Banner, *rect));
    }
    let tone = match *glyph {
        Glyph::INFO => "note",
        Glyph::WARNING => "warning",
        _ => return None,
    };
    let button = rest
        .iter()
        .map_while(|call| match call {
            DrawCall::FillRect { rect: other, .. } | DrawCall::Text { rect: other, .. } => {
                rect.contains(other.center()).then_some(call)
            }
            _ => None,
        })
        .find_map(|call| match call {
            DrawCall::Text { text, .. } => Some(format!(" [{text}]")),
            _ => None,
        });
    let button = button.unwrap_or_default();
    Some((Part::Notice(format!("{tone}: {text}{button}")), *rect))
}

fn tab_names(strings: &Strings) -> [&'static str; 11] {
    [
        strings.sensor,
        strings.buttons,
        strings.lighting,
        strings.keys,
        strings.snap_tap,
        strings.display,
        strings.sound,
        strings.microphone,
        strings.controls,
        strings.battery,
        strings.device,
    ]
}

/// The page of a sample device.
struct Case {
    sample: &'static str,
    device: String,
    kind: DeviceKind,
    situation: Situation,
    /// The place of the tab among all that there are.
    place: Option<usize>,
    tab: String,
    parts: Vec<(Part, Rect)>,
}

/// Returns every device of every sample on each of its tabs in every situation.
fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for sample in SampleState::ALL {
        // It shows the settings of the app.
        if sample == SampleState::StartBlocked {
            continue;
        }
        let devices = devices_in(sample);
        for (index, device) in devices.iter().enumerate() {
            for situation in Situation::ALL {
                let Some(view) = situation.of(device) else {
                    continue;
                };
                let mut now = devices.clone();
                now[index] = view;
                let apps = app_of(device).filter(|_| situation.has_app());
                let msgs = std::iter::once(Msg::DevicesChanged(devices.clone()))
                    .chain(steps_in(sample))
                    .chain([
                        Msg::DevicesChanged(now),
                        Msg::VendorAppsRunning(apps.into_iter().collect()),
                        Msg::SelectDevice(index),
                    ]);
                let mut model = Model::new(
                    Page::Main,
                    Language::English,
                    Vec::new(),
                    Preferences::default(),
                );
                for msg in msgs {
                    app::update(&mut model, msg);
                }
                let strings = model.strings();
                let names = tab_names(strings);
                let tabs = parts(&model).into_iter().find_map(|(part, _)| match part {
                    Part::Tabs(tabs) => Some(tabs),
                    _ => None,
                });
                // The only tab of a device has no name on the page.
                let tabs = tabs.unwrap_or_else(|| vec![strings.device.to_owned()]);
                for (index, tab) in tabs.into_iter().enumerate() {
                    app::update(&mut model, Msg::SelectTab(index));
                    cases.push(Case {
                        sample: sample.name(),
                        device: device.info.name.clone(),
                        kind: device.info.kind,
                        situation,
                        place: names.iter().position(|name| *name == tab),
                        tab,
                        parts: parts(&model),
                    });
                }
            }
        }
    }
    cases
}

/// Returns what the page says above its groups: usually one thing or nothing.
fn notice(case: &Case) -> String {
    let parts = case.parts.iter().map(|(part, _)| part);
    let messages: Vec<&str> = parts
        .filter_map(|part| match part {
            Part::Notice(message) => Some(message.as_str()),
            _ => None,
        })
        .collect();
    if messages.is_empty() {
        "nothing".to_owned()
    } else {
        messages.join(" AND ")
    }
}

/// Returns the table of [`NOTICES`] for `cases`.
fn table(cases: &[Case]) -> Vec<String> {
    // Every tab of a device in a situation, with the samples in which it says each notice.
    let mut places: BTreeMap<_, BTreeMap<String, Vec<&str>>> = BTreeMap::new();
    for case in cases {
        let place = (&case.device, case.situation, case.place, &case.tab);
        let notices = places.entry(place).or_default();
        let samples = notices.entry(notice(case)).or_default();
        if !samples.contains(&case.sample) {
            samples.push(case.sample);
        }
    }
    let mut rows: BTreeMap<String, BTreeMap<_, Vec<String>>> = BTreeMap::new();
    for ((device, situation, _, tab), notices) in places {
        let usual = notices.values().map(Vec::len).max();
        // Two that come from equally many samples are both named, or a swap of them would
        // not be seen.
        let most = notices
            .values()
            .filter(|samples| Some(samples.len()) == usual);
        let is_tie = most.count() > 1;
        for (notice, samples) in &notices {
            let tab = if !is_tie && Some(samples.len()) == usual {
                tab.clone()
            } else {
                format!("{tab} in {}", samples.join(" and "))
            };
            let row = rows.entry(notice.clone()).or_default();
            row.entry((device, situation)).or_default().push(tab);
        }
    }
    let mut lines = Vec::new();
    for (notice, places) in rows {
        lines.push(notice);
        lines.extend(places.into_iter().map(|((device, situation), tabs)| {
            format!("  {device}, {situation:?}: {}", tabs.join(", "))
        }));
    }
    lines
}

#[test]
fn notice_says_the_same_in_every_situation_on_every_tab() {
    let table = table(&cases());

    let expected: Vec<&str> = NOTICES.trim().lines().collect();
    let differs = table
        .iter()
        .zip(&expected)
        .position(|(now, then)| now != then);
    let line = differs.unwrap_or(table.len().min(expected.len()));
    assert!(
        table == expected,
        "line {line} is {:?}, not {:?}, in\n{}",
        table.get(line),
        expected.get(line),
        table.join("\n")
    );
}

#[test]
fn battery_of_a_mouse_adds_no_notice() {
    let mut cases = cases();
    // Its note is about the buttons and stands on every tab.
    cases.retain(|case| case.sample != "mouse-buttons-left-out");
    let of_mice = cases
        .iter()
        .filter(|case| case.kind == DeviceKind::Mouse && case.tab == "Battery");
    let notices: BTreeSet<(Situation, String)> =
        of_mice.map(|case| (case.situation, notice(case))).collect();

    let nothing = |situation| (situation, "nothing".to_owned());
    let expected = [
        Situation::Connected,
        Situation::Away,
        Situation::AppRuns,
        Situation::AppRunsAway,
    ];
    assert_eq!(notices, expected.map(nothing).into());
}

/// Returns the places in the order in which they have to stand one below the other.
const fn order(part: &Part) -> usize {
    match part {
        Part::Head => 0,
        Part::Tabs(_) => 1,
        Part::Banner => 2,
        Part::Notice(_) => 3,
        Part::Groups => 4,
    }
}

#[test]
fn head_tabs_messages_notice_and_groups_stand_in_this_order_for_every_device() {
    for case in cases() {
        let name = format!("{} on {}, {:?}", case.sample, case.tab, case.situation);
        let mut seen = Vec::new();
        let mut bottom = 0.0;
        for (part, rect) in &case.parts {
            let place = order(part);
            assert!(rect.y >= bottom, "{name}: {part:?} is too high");
            bottom = rect.bottom();
            seen.push(place);
        }
        assert!(seen.is_sorted(), "{name}: {seen:?}");
        // Before anything was read of a headset, its settings have no groups. While it is
        // off a line says why.
        let has_groups = case.sample != "headset-simple-off"
            || case.tab == "Device"
            || matches!(case.situation, Situation::Away | Situation::AppRunsAway);
        let count = |place| seen.iter().filter(|&&other| other == place).count();
        assert_eq!(count(0), 1, "{name}: {seen:?}");
        assert!(count(4) > 0 || !has_groups, "{name}: no groups");
        assert!(count(1) <= 1 && count(3) <= 1, "{name}: {seen:?}");
    }
}
