//! The gallery page (`--gallery`): every widget of `omnigear_ui::widget`
//! with sample values, laid out like a device dashboard.
//!
//! This is the living catalogue of reusable elements: a new widget gets a
//! place here in the same change that adds it (CONTRIBUTING.md, "UI: reuse
//! elements"). The values are samples, not real device data.

use std::rc::Rc;

use omnigear_core::{
    Battery, Capabilities, Connection, DeviceInfo, DeviceKind, Dpi, DpiRange, DpiSegment, LiftOff,
    PollingRate, Setting, SettingKind,
};
use omnigear_i18n::{Language, Strings};
use omnigear_ui::widget::{
    Banner, BatteryBadge, Button, Card, Label, NavItem, ProgressBar, RingGauge, SegmentedControl,
    Sidebar, StatTile, Switch, Tabs,
};
use omnigear_ui::{Align, Element, Glyph, Length, Space, TextRole};

use crate::app::{Msg, page};
use crate::devices::DeviceView;
use crate::mouse_page;
use crate::settings_store::DeviceKey;

/// DPI steps offered by the sample sensitivity control.
const DPI_STEPS: [u32; 4] = [400, 800, 1600, 3200];

/// Number of sample tabs; every language has the same number.
const TAB_COUNT: usize = Language::English.strings().gallery_tabs.len();

/// Sample devices: icon, name and battery level in percent (`None` for a
/// wired device).
const DEVICES: [(Glyph, &str, Option<u8>); 4] = [
    (Glyph::MOUSE, "PRO X SUPERLIGHT 2", Some(85)),
    (Glyph::KEYBOARD, "K100 RGB", None),
    (Glyph::HEADSET, "Virtuoso", Some(62)),
    // A name too long for the sidebar: it ends with an ellipsis.
    (
        Glyph::HEADSET,
        "Turtle Beach Stealth Pro Wireless Gaming Headset",
        Some(40),
    ),
];

/// What the user changed on the gallery page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gallery {
    /// Selected sample device.
    pub device: usize,
    /// Selected tab.
    pub tab: usize,
    /// Selected index of the sample DPI steps.
    pub dpi: usize,
    /// Selected index in [`PollingRate::ALL`].
    pub polling_rate: usize,
    /// Value of the sample sensitivity slider.
    pub sensitivity: u32,
    /// Whether the sample switch is on.
    pub switch: bool,
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            device: 0,
            tab: 0,
            dpi: 2,
            polling_rate: 3,
            sensitivity: 1600,
            switch: false,
        }
    }
}

/// A change on the gallery page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryMsg {
    /// A sample device was picked.
    SelectDevice(usize),
    /// A tab was picked.
    SelectTab(usize),
    /// A DPI step was picked.
    SelectDpi(usize),
    /// A polling rate was picked.
    SelectPollingRate(usize),
    /// The sensitivity slider was released at a value.
    SetSensitivity(u32),
    /// The sample switch was clicked.
    ToggleSwitch,
    /// The action of a sample banner was clicked; the banner stays.
    DismissSample,
}

/// Changes `gallery` for `msg`; indexes out of range are ignored.
pub fn update(gallery: &mut Gallery, msg: GalleryMsg) {
    let (index, count, field) = match msg {
        GalleryMsg::SetSensitivity(value) => {
            gallery.sensitivity = value;
            return;
        }
        GalleryMsg::ToggleSwitch => {
            gallery.switch = !gallery.switch;
            return;
        }
        GalleryMsg::DismissSample => return,
        GalleryMsg::SelectDevice(index) => (index, DEVICES.len(), &mut gallery.device),
        GalleryMsg::SelectTab(index) => (index, TAB_COUNT, &mut gallery.tab),
        GalleryMsg::SelectDpi(index) => (index, DPI_STEPS.len(), &mut gallery.dpi),
        GalleryMsg::SelectPollingRate(index) => {
            (index, PollingRate::ALL.len(), &mut gallery.polling_rate)
        }
    };
    if index < count {
        *field = index;
    }
}

/// Describes the gallery page with the texts of `strings`.
#[must_use]
pub fn view(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    // Section captions name widget types, which are code and stay English.
    page(
        strings.gallery_title,
        strings.gallery_subtitle,
        vec![
            section(
                "Sidebar, NavItem",
                Element::row(vec![devices(gallery, strings)]),
            ),
            section(
                "Tabs",
                Tabs::new(
                    strings
                        .gallery_tabs
                        .iter()
                        .enumerate()
                        .map(|(index, name)| {
                            (
                                (*name).to_owned(),
                                gallery_msg(GalleryMsg::SelectTab(index)),
                            )
                        }),
                    gallery.tab,
                )
                .into(),
            ),
            section("StatTile, ProgressBar", stat_tiles(gallery, strings)),
            section("BatteryBadge", battery_badges()),
            section("Card, SegmentedControl", settings(gallery, strings)),
            section("Banner", banners(strings)),
            section("Slider, NumberField, Switch", sensitivity(gallery, strings)),
            section("RingGauge, Button", status_and_buttons(strings)),
        ],
    )
}

/// Returns a sample mouse as the device worker reports it, for screenshots
/// of the main page without a device (`--sample-devices`).
#[must_use]
pub fn sample_devices() -> Vec<DeviceView> {
    let dpi = Dpi::new(1600).ok();
    let settings = [
        dpi.map(Setting::Dpi),
        dpi.map(|dpi| Setting::DpiXy { x: dpi, y: dpi }),
        Some(Setting::PollingRate(PollingRate::Hz2000)),
        Some(Setting::LiftOff(LiftOff::Low)),
    ];
    vec![DeviceView {
        key: DeviceKey::new(0x046d, 0x40a9),
        info: DeviceInfo {
            vendor_id: 0x046d,
            product_id: 0x40a9,
            name: DEVICES[0].1.to_owned(),
            kind: DeviceKind::Mouse,
        },
        connection: Some(Connection::Wireless),
        last_connection: Connection::Wireless,
        capabilities: Capabilities {
            dpi: sample_dpi(),
            // The receiver of the Superlight 2 reports every rate, 125 to
            // 8000 Hz (0x007F, docs/protocols/logitech.md, "Extended
            // adjustable report rate"); the cable only up to 1000 Hz.
            polling_rates: PollingRate::ALL.to_vec(),
            lift_off: true,
            dpi_xy: true,
            battery: true,
        },
        supported: vec![
            SettingKind::Dpi,
            SettingKind::DpiXy,
            SettingKind::PollingRate,
            SettingKind::LiftOff,
        ],
        settings: settings.into_iter().flatten().collect(),
        battery: Battery::new(85, false).ok(),
    }]
}

/// Returns `element` under a small caption naming the widgets it shows.
fn section(caption: &str, element: Element<Msg>) -> Element<Msg> {
    Element::column(vec![
        Label::new(caption).role(TextRole::Caption).into(),
        element,
    ])
    .spacing(Space::S)
}

/// Returns a row whose children share the width and have equal heights.
fn equal_row(children: Vec<Element<Msg>>) -> Element<Msg> {
    let children = children
        .into_iter()
        .map(|child| child.width(Length::Fill))
        .collect();
    Element::row(children)
        .spacing(Space::L)
        .align(Align::Stretch)
}

fn devices(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let mut items: Vec<Element<Msg>> = DEVICES
        .iter()
        .enumerate()
        .map(|(index, (glyph, name, battery))| {
            let detail = battery.map_or_else(|| strings.connection_cable.to_owned(), percent);
            NavItem::new(*glyph, *name)
                .detail(detail)
                .selected(index == gallery.device)
                .on_click(gallery_msg(GalleryMsg::SelectDevice(index)))
                .into()
        })
        .collect();
    items.push(
        NavItem::new(Glyph::SETTINGS, strings.settings)
            .on_click(gallery_msg(GalleryMsg::DismissSample))
            .into(),
    );
    Sidebar::new()
        .child(Element::column(items).spacing(Space::Xs))
        .into()
}

fn stat_tiles(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let dpi = DPI_STEPS.get(gallery.dpi).copied().unwrap_or_default();
    let rate = PollingRate::ALL
        .get(gallery.polling_rate)
        .copied()
        .unwrap_or(PollingRate::Hz1000);
    equal_row(vec![
        StatTile::new(Glyph::TARGET, strings.sensitivity, dpi.to_string())
            .unit(strings.unit_dpi)
            .note((strings.dpi_stage)(gallery.dpi + 1, DPI_STEPS.len()))
            .into(),
        StatTile::new(Glyph::SPEED, strings.polling_rate, rate.as_hz().to_string())
            .unit(strings.unit_hz)
            .note((strings.report_interval)(1000.0 / f64::from(rate.as_hz())))
            .into(),
        StatTile::new(Glyph::BATTERY, strings.battery, "85")
            .unit("%")
            .note((strings.battery_time_left)(70))
            .footer(ProgressBar::new(0.85))
            .into(),
    ])
}

/// Normal, low and charging sample badges, as shown on the taskbar.
fn battery_badges() -> Element<Msg> {
    Element::row(vec![
        BatteryBadge::new(Glyph::MOUSE, 88, false).into(),
        BatteryBadge::new(Glyph::KEYBOARD, 15, false).into(),
        BatteryBadge::new(Glyph::HEADSET, 100, true).into(),
    ])
    .spacing(Space::M)
}

fn settings(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let dpi = SegmentedControl::new(
        DPI_STEPS
            .iter()
            .enumerate()
            .map(|(index, dpi)| (dpi.to_string(), gallery_msg(GalleryMsg::SelectDpi(index)))),
        gallery.dpi,
    );
    let rates = SegmentedControl::new(
        PollingRate::ALL.iter().enumerate().map(|(index, rate)| {
            (
                rate.as_hz().to_string(),
                gallery_msg(GalleryMsg::SelectPollingRate(index)),
            )
        }),
        gallery.polling_rate,
    );
    equal_row(vec![
        Card::new()
            .title(strings.sensitivity)
            .child(dpi)
            .child(Label::new(strings.dpi_hint).role(TextRole::Muted))
            .into(),
        Card::new()
            .title(format!("{} ({})", strings.polling_rate, strings.unit_hz))
            .child(rates)
            .child(Label::new(strings.polling_rate_hint).role(TextRole::Muted))
            .into(),
    ])
}

fn banners(strings: &Strings) -> Element<Msg> {
    Element::column(vec![
        Banner::warning(strings.g_hub_running).into(),
        Banner::danger(format!(
            "{} {}",
            (strings.failure_apply)(strings.setting_polling_rate),
            strings.reason_timed_out
        ))
        .action(strings.dismiss, gallery_msg(GalleryMsg::DismissSample))
        .into(),
    ])
    .spacing(Space::S)
}

/// The DPI values of the Superlight 2 (docs/protocols/logitech.md,
/// getDpiList): finer steps at low DPI.
fn sample_dpi() -> Option<DpiRange> {
    let segments = [
        (100, 200, 1),
        (200, 500, 2),
        (500, 1000, 5),
        (1000, 2000, 10),
        (2000, 5000, 20),
        (5000, 10_000, 50),
        (10_000, 20_000, 100),
        (20_000, 32_000, 125),
        (32_000, 44_000, 200),
    ]
    .map(|(from, to, step)| DpiSegment { from, to, step });
    DpiRange::new(segments.to_vec()).ok()
}

/// Returns an enabled slider and switch, and their disabled looks.
fn sensitivity(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let Some(range) = sample_dpi().map(Rc::new) else {
        return Element::column(Vec::new());
    };
    let value = range.nearest(gallery.sensitivity);
    let slider = |enabled| {
        mouse_page::dpi_slider(&range, value, enabled, strings, |dpi| {
            gallery_msg(GalleryMsg::SetSensitivity(dpi.get()))
        })
    };
    let switch = Switch::new(strings.dpi_separate_xy, gallery.switch);
    equal_row(vec![
        Card::new()
            .title(strings.sensitivity)
            .child(slider(true))
            .child(
                switch
                    .clone()
                    .on_toggle(gallery_msg(GalleryMsg::ToggleSwitch)),
            )
            .into(),
        Card::new()
            .title(strings.disabled)
            .child(slider(false))
            .child(switch)
            .child(
                SegmentedControl::new(
                    DPI_STEPS.map(|dpi| (dpi.to_string(), gallery_msg(GalleryMsg::SelectDpi(0)))),
                    gallery.dpi,
                )
                .enabled(false),
            )
            .into(),
    ])
}

fn status_and_buttons(strings: &Strings) -> Element<Msg> {
    let battery = Element::row(vec![
        RingGauge::new(0.85).icon(Glyph::BATTERY).into(),
        Element::column(vec![
            Label::new(percent(85)).role(TextRole::Display).into(),
            Label::new(strings.discharging).role(TextRole::Muted).into(),
        ])
        .spacing(Space::Xs),
    ])
    .spacing(Space::L);
    let headset = Element::row(vec![
        RingGauge::new(0.62).text(percent(62)).into(),
        Element::column(vec![
            Label::new(strings.headset).into(),
            Label::new((strings.charging_full_in)(1))
                .role(TextRole::Muted)
                .into(),
        ])
        .spacing(Space::Xs),
    ])
    .spacing(Space::L);
    let buttons = Element::column(vec![
        Element::row(vec![
            Button::primary(strings.apply)
                .icon(Glyph::CHECK)
                .on_click(Msg::Gallery(GalleryMsg::SelectTab(0)))
                .into(),
            Button::secondary(strings.reset)
                .on_click(Msg::Gallery(GalleryMsg::SelectTab(0)))
                .into(),
            Button::primary(strings.disabled).into(),
        ])
        .spacing(Space::S),
        Button::link(strings.show_all_settings)
            .on_click(Msg::Gallery(GalleryMsg::SelectTab(0)))
            .into(),
    ])
    .spacing(Space::M)
    .align(Align::Start);
    equal_row(vec![
        Card::new().title(strings.battery).child(battery).into(),
        Card::new().title(strings.charging).child(headset).into(),
        Card::new().title(strings.buttons).child(buttons).into(),
    ])
}

fn gallery_msg(msg: GalleryMsg) -> Msg {
    Msg::Gallery(msg)
}

/// Returns a battery level as text, e.g. "85%".
fn percent(level: u8) -> String {
    format!("{level}%")
}

#[cfg(test)]
mod tests {
    use omnigear_ui::element::Interaction;
    use omnigear_ui::{RecordingCanvas, Rect, Theme};

    use super::*;

    #[test]
    fn gallery_sidebar_sample_measures_and_lays_out_at_the_rail_width() {
        let theme = Theme::dark();
        let strings = Language::English.strings();
        let mut sample = devices(&Gallery::default(), strings);
        let mut canvas = RecordingCanvas::new();

        let measured = sample.measure(omnigear_ui::Size::new(1000.0, 1000.0), &mut canvas, &theme);
        sample.layout(
            Rect::new(0.0, 0.0, measured.width, measured.height),
            &mut canvas,
            &theme,
        );

        assert_eq!(measured.width, theme.metrics.sidebar_width);
        assert_eq!(sample.rect().width, theme.metrics.sidebar_width);
    }

    #[test]
    fn gallery_update_selects_dpi() {
        let mut gallery = Gallery::default();

        update(&mut gallery, GalleryMsg::SelectDpi(0));

        assert_eq!(gallery.dpi, 0);
    }

    #[test]
    fn gallery_update_sets_sensitivity() {
        let mut gallery = Gallery::default();

        update(&mut gallery, GalleryMsg::SetSensitivity(800));

        assert_eq!(gallery.sensitivity, 800);
    }

    #[test]
    fn gallery_update_toggles_switch() {
        let mut gallery = Gallery::default();

        update(&mut gallery, GalleryMsg::ToggleSwitch);

        assert!(gallery.switch);
    }

    #[test]
    fn sample_devices_is_one_connected_mouse_with_settings() {
        let devices = sample_devices();

        assert_eq!(devices.len(), 1);
        assert!(devices[0].connection.is_some());
        assert_eq!(devices[0].settings.len(), devices[0].supported.len());
    }

    #[test]
    fn gallery_update_out_of_range_is_ignored() {
        let mut gallery = Gallery::default();

        update(&mut gallery, GalleryMsg::SelectTab(99));

        assert_eq!(gallery, Gallery::default());
    }

    #[test]
    fn gallery_view_shows_every_widget_kind() {
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        let mut root = view(&Gallery::default(), Language::English.strings());
        root.layout(Rect::new(0.0, 0.0, 1100.0, 900.0), &mut canvas, &theme);

        root.paint(&mut canvas, &theme, &Interaction::default());

        let texts = canvas.texts();
        for expected in [
            "PRO X SUPERLIGHT 2",
            "Overview",
            "1600",
            "1000",
            "85%",
            "88%",
            "15%",
            "100%",
            "Apply",
        ] {
            assert!(texts.contains(&expected), "{expected} missing in {texts:?}");
        }
    }

    #[test]
    fn gallery_view_in_polish_shows_polish_tabs() {
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        let strings = Language::Polish.strings();
        let mut root = view(&Gallery::default(), strings);
        root.layout(Rect::new(0.0, 0.0, 1100.0, 900.0), &mut canvas, &theme);

        root.paint(&mut canvas, &theme, &Interaction::default());

        let texts = canvas.texts();
        for expected in strings.gallery_tabs {
            assert!(texts.contains(&expected), "{expected} missing in {texts:?}");
        }
    }
}
