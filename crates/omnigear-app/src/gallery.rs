//! The gallery page (`--gallery`): every widget of `omnigear_ui::widget`
//! with sample values, laid out like a device dashboard.
//!
//! This is the living catalogue of reusable elements: a new widget gets a
//! place here in the same change that adds it (CONTRIBUTING.md, "UI: reuse
//! elements"). The values are samples, not real device data.

use omnigear_core::PollingRate;
use omnigear_i18n::{Language, Strings};
use omnigear_ui::widget::{
    Button, Card, Label, Pill, ProgressBar, RingGauge, SegmentedControl, Slider, StatTile, Tabs,
};
use omnigear_ui::{Align, Element, Glyph, Length, Space, TextRole};

use crate::app::{Msg, page};

/// DPI steps offered by the sample sensitivity control.
const DPI_STEPS: [u32; 4] = [400, 800, 1600, 3200];

/// Range and step of the sample sensitivity slider.
const SLIDER_RANGE: std::ops::RangeInclusive<u32> = 100..=44_000;
const SLIDER_STEP: u32 = 50;

/// Number of sample tabs; every language has the same number.
const TAB_COUNT: usize = Language::English.strings().gallery_tabs.len();

/// Sample devices: icon, name and battery level in percent (`None` for a
/// wired device).
const DEVICES: [(Glyph, &str, Option<u8>); 3] = [
    (Glyph::MOUSE, "PRO X SUPERLIGHT 2", Some(85)),
    (Glyph::KEYBOARD, "K100 RGB", None),
    (Glyph::HEADSET, "Virtuoso", Some(62)),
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
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            device: 0,
            tab: 0,
            dpi: 2,
            polling_rate: 3,
            sensitivity: 1600,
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
}

/// Changes `gallery` for `msg`; indexes out of range are ignored.
pub fn update(gallery: &mut Gallery, msg: GalleryMsg) {
    let (index, count, field) = match msg {
        GalleryMsg::SetSensitivity(value) => {
            gallery.sensitivity = value;
            return;
        }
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
            section("Pill", devices(gallery, strings)),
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
            section("StatTile, ProgressBar", stat_tiles(gallery, strings)),
            section("Card, SegmentedControl", settings(gallery, strings)),
            section("Slider", sensitivity(gallery, strings)),
            section("RingGauge, Button", status_and_buttons(strings)),
        ],
    )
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
    let pills = DEVICES
        .iter()
        .enumerate()
        .map(|(index, (glyph, name, battery))| {
            let detail = battery.map_or_else(|| strings.wired.to_owned(), percent);
            Pill::new(*glyph, *name)
                .detail(detail)
                .selected(index == gallery.device)
                .on_click(gallery_msg(GalleryMsg::SelectDevice(index)))
                .into()
        })
        .collect();
    Element::row(pills).spacing(Space::S)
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

fn sensitivity(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let slider = Slider::new(gallery.sensitivity, SLIDER_RANGE, SLIDER_STEP, |value| {
        gallery_msg(GalleryMsg::SetSensitivity(value))
    });
    Card::new()
        .title(strings.sensitivity)
        .child(Label::new(format!(
            "{} {}",
            gallery.sensitivity, strings.unit_dpi
        )))
        .child(slider)
        .into()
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
