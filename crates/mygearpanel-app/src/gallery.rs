//! The gallery page (`--gallery`): every widget of `mygearpanel_ui::widget`
//! with sample values, laid out like a device dashboard.
//!
//! This is the living catalogue of reusable elements: a new widget gets a
//! place here in the same change that adds it (CONTRIBUTING.md, "UI: reuse
//! elements"). The values are samples, not real device data.

use std::rc::Rc;

use mygearpanel_core::{PairRule, PollingRate, RgbColor};
use mygearpanel_i18n::{Language, Strings};
use mygearpanel_ui::widget::{
    Badge, Banner, BarChange, BarState, BarTone, BatteryBadge, Button, CALLOUT_ROOM, Card,
    ChoiceButton, Choices, ColorField, ColorStrip, ColorSwatch, DeviceLine, DevicePicture,
    DrawingButton, EDGE_LIGHTS_BODY_MARGIN, Equalizer, GradientBar, GradientStop, Group, Groups,
    HelpButton, HexField, KEYS_BODY_MARGIN, KeyCaps, Label, LevelChart, LevelLine, LevelPoint,
    MapPart, MapSign, Menu, MenuItem, NavItem, Note, Outline, PageHead, PartMap, PartTone,
    PictureKind, PixelScreen, PlugPicture, ProgressBar, Readout, RingGauge, Shape, ShapeLook,
    ShapeMap, Sidebar, StatTile, Steps, Surface, SurfaceTone, Switch, Tabs, TextField, Tile,
    TileMap, Tiles, TimeBar, TimeLine, Toggles,
};
use mygearpanel_ui::{
    Align, Color, DeskItem, Element, Glyph, Hsv, Length, Point, Rect, ScanCode, Size, Space, Step,
    TextRole, Typing,
};

use crate::app::{Msg, page};
use crate::color_picker;
use crate::keyboard_page::{keyboard_map, map_part, unlit_outlines};
use crate::mouse_page;
use crate::sample::sample_dpi;
use crate::setting_rows::{named_row, warning};
use crate::snap_tap_page::{pair_scene, rule_tile};

/// DPI steps offered by the sample sensitivity control.
const DPI_STEPS: [u32; 4] = [400, 800, 1600, 3200];

/// Number of bars of the sample [`Steps`].
const LEVELS: usize = 5;

/// Frequencies of the bands of the sample [`Equalizer`], in hertz.
const FREQUENCIES: [u16; 5] = [63, 250, 1000, 1600, 16000];

/// Sample colors shown in the [`ColorSwatch`] section.
const SWATCH_COLORS: [u32; 8] = [
    0xff_00_00, 0xff_66_00, 0x00_cc_44, 0x00_cc_ff, 0x99_33_ff, 0xff_ff_ff,
    // Nearly the color of the card.
    0x0a_0c_14, 0,
];

/// Number of sample tabs; every language has the same number.
const TAB_COUNT: usize = Language::English.strings().gallery_tabs.len();

/// Sample devices in the bar: the kind, the short name, and the number of one whose name is there
/// twice.
const DEVICES: [(PictureKind, &str, Option<usize>); 5] = [
    (PictureKind::Mouse, "Superlight 2", None),
    (PictureKind::Keyboard, "K100", None),
    // Too long with its number: the name ends with an ellipsis.
    (PictureKind::Headset, "Stealth Pro II", Some(2)),
    (PictureKind::Keyboard, "Apex Pro", None),
    (PictureKind::Keyboard, "Onionite", None),
];

/// Heights in which the bar with these devices just fits, roomy and tight.
const ROOMY_BAR: f32 = 492.0;
const TIGHT_BAR: f32 = 390.0;

/// Heights of the sample pages of a device: the options fit, as a region inside the page does
/// not scroll on its own.
const WORKBENCH: f32 = 560.0;
const WORKBENCH_BARE: f32 = 290.0;

/// Height of the sample with several devices: one row.
const DESK: f32 = 280.0;

/// Height of the sample drawings made of shapes: one DIP for each of their units.
const SHAPES: f32 = 300.0;

/// The left one of the two large parts of these drawings.
const HALF: [Step; 6] = [
    Step::Move(-6.0, 10.0),
    Step::Line(-26.0, 10.0),
    Step::Curve([-54.0, 10.0, -78.0, 34.0, -78.0, 62.0]),
    Step::Line(-78.0, 92.0),
    Step::Line(-6.0, 92.0),
    Step::Line(-6.0, 10.0),
];

/// Number of profiles in the sample menu.
const PROFILES: usize = 3;

/// Widths of the sample panels with groups: one so narrow that a banner wraps, and one as
/// wide as the content gets.
const PANELS: [f32; 2] = [348.0, 808.0];

/// Room left of the sample menu and below its button, so that it covers nothing.
const MENU_ROOM: (f32, f32) = (120.0, 200.0);

/// What the sample menu shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryMenu {
    /// Nothing.
    Closed,
    /// Its items.
    Items,
    /// The question that one of them asks.
    Question,
}

/// What the user changed on the gallery page.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// Chosen bar of the sample steps.
    pub level: usize,
    /// Whether the sample switch is on.
    pub switch: bool,
    /// Whether the sample explanation is open.
    pub help: bool,
    /// What the sample menu shows.
    pub menu: GalleryMenu,
    /// Selected index of the profiles in it.
    pub profile: usize,
    /// Selected index of the sample color swatches.
    pub swatch: usize,
    /// Color of the sample color field and strip.
    pub picked: Hsv,
    /// Where the colors of the sample gradient bar are, in percent.
    pub places: [u8; 3],
    /// Index of the chosen one of them.
    pub chosen_place: usize,
    /// Color of the sample hex field, as `0xrrggbb`.
    pub code: u32,
    /// Text of the sample text field.
    pub text: String,
    /// Gains of the sample equalizer, in tenths of a decibel.
    pub gains: [i32; 5],
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            device: 0,
            tab: 0,
            dpi: 2,
            polling_rate: 3,
            sensitivity: 1600,
            level: 2,
            switch: false,
            help: false,
            // A picture of the page shows it too.
            menu: GalleryMenu::Items,
            profile: 1,
            swatch: 3,
            picked: Hsv::new(195, 85, 90),
            places: [0, 40, 100],
            chosen_place: 1,
            code: 0x00_cc_ff,
            text: String::new(),
            gains: [60, 35, 0, -20, -45],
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
    /// A bar of the sample steps was picked.
    SelectLevel(usize),
    /// The sample switch was clicked.
    ToggleSwitch,
    /// The help button of a sample card was clicked.
    ToggleHelp,
    /// The sample menu shows something else.
    ShowMenu(GalleryMenu),
    /// A profile of the sample menu was picked.
    SelectProfile(usize),
    /// A color swatch was picked.
    SelectSwatch(usize),
    /// A color was chosen on the sample field or strip.
    PickColor(Hsv),
    /// A color of the sample gradient bar was chosen or moved.
    ChangeBar(BarChange),
    /// A color code was typed into the sample hex field.
    SetCode(u32),
    /// The text of the sample text field changes.
    Type(Typing),
    /// A band of the sample equalizer (its index) was set to a gain.
    SetGain(usize, i32),
    /// The action of a sample banner was clicked; the banner stays.
    DismissSample,
}

/// Changes `gallery` for `msg`; indexes out of range are ignored.
pub fn update(gallery: &mut Gallery, msg: GalleryMsg) {
    let (index, count, field) = match msg {
        GalleryMsg::PickColor(color) => {
            gallery.picked = color;
            return;
        }
        GalleryMsg::ChangeBar(change) => {
            if let BarChange::Choose(index) | BarChange::Move(index, _) = change {
                gallery.chosen_place = index;
            }
            if let BarChange::Move(index, at) = change
                && let Some(place) = gallery.places.get_mut(index)
            {
                *place = at;
            }
            return;
        }
        GalleryMsg::SetCode(code) => {
            gallery.code = code;
            return;
        }
        GalleryMsg::Type(typing) => {
            typing.apply(&mut gallery.text, 24);
            return;
        }
        GalleryMsg::SetSensitivity(value) => {
            gallery.sensitivity = value;
            return;
        }
        GalleryMsg::ToggleSwitch => {
            gallery.switch = !gallery.switch;
            return;
        }
        GalleryMsg::ToggleHelp => {
            gallery.help = !gallery.help;
            return;
        }
        GalleryMsg::ShowMenu(menu) => {
            gallery.menu = menu;
            return;
        }
        GalleryMsg::SelectProfile(index) => {
            gallery.menu = GalleryMenu::Closed;
            (index, PROFILES, &mut gallery.profile)
        }
        GalleryMsg::SetGain(band, tenths) => {
            if let Some(gain) = gallery.gains.get_mut(band) {
                *gain = tenths;
            }
            return;
        }
        GalleryMsg::DismissSample => return,
        GalleryMsg::SelectDevice(index) => (index, DEVICES.len(), &mut gallery.device),
        GalleryMsg::SelectTab(index) => (index, TAB_COUNT, &mut gallery.tab),
        GalleryMsg::SelectDpi(index) => (index, DPI_STEPS.len(), &mut gallery.dpi),
        GalleryMsg::SelectPollingRate(index) => {
            (index, PollingRate::ALL.len(), &mut gallery.polling_rate)
        }
        GalleryMsg::SelectLevel(index) => (index, LEVELS, &mut gallery.level),
        GalleryMsg::SelectSwatch(index) => (index, SWATCH_COLORS.len(), &mut gallery.swatch),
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
            section("Sidebar, NavItem", devices(gallery, strings)),
            section("DevicePicture, PlugPicture", device_pictures()),
            section("Tabs", Tabs::new(sample_tabs(strings), gallery.tab).into()),
            section("StatTile, ProgressBar", stat_tiles(gallery, strings)),
            section("BatteryBadge", battery_badges()),
            section("PageHead", page_heads(strings)),
            section("Element::workbench", workbenches(gallery, strings)),
            section("Element::desk, DrawingButton, DeviceLine", desk(strings)),
            section("Group, Groups, Banner", panels(gallery, strings)),
            section("Badge", state_badges(strings)),
            section("Choices", settings(gallery, strings)),
            section("Card, Choices with samples", sample_choices(strings)),
            section("ChoiceButton", choice_buttons(gallery, strings)),
            section("Menu, MenuItem", menus(gallery, strings)),
            section("Banner", banners(strings)),
            section("Slider, NumberField, Switch", sensitivity(gallery, strings)),
            section("Steps", steps(gallery)),
            section("Equalizer", equalizers(gallery, strings)),
            section("LevelChart", level_chart(strings)),
            section("ColorSwatch", color_swatches(gallery, strings)),
            section("ColorField, ColorStrip", color_fields(gallery, strings)),
            section("GradientBar", gradient_bars(gallery)),
            section("HexField", hex_fields(gallery, strings)),
            section("TextField", text_field(gallery, strings)),
            section("PartMap", part_maps()),
            section("PartMap, MapSign, PartTone", part_map_signs()),
            section("ShapeMap", shape_maps()),
            section("KeyCaps", key_caps()),
            section("TimeLine", time_lines(strings)),
            section("PixelScreen", pixel_screens()),
            section("Tiles", tiles()),
            section("Tiles, SpanRow", span_tiles()),
            section("PairScene", pair_scenes(strings)),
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
    .key(caption)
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

/// Shows the bar roomy and tight, as in a higher and a lower window, with every state of a
/// device.
fn devices(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let bars = [false, true].map(|is_tight| {
        let states = [
            BarState::new(percent(85)),
            BarState::new(strings.connection_cable),
            BarState::new(percent(15))
                .tone(BarTone::Warning)
                .sign(Glyph::BATTERY_LOW)
                .warning_sign(Glyph::MIC_OFF),
            BarState::new(strings.bar_error).tone(BarTone::Danger),
            BarState::new(percent(40)).sign(Glyph::CHARGING),
        ];
        let items = DEVICES.iter().zip(states).enumerate();
        let items = items.map(|(index, ((kind, name, number), state))| {
            let item = NavItem::device(DevicePicture::new(*kind), *name);
            let item = match number {
                Some(number) => item.number(*number),
                None => item,
            };
            item.state(state)
                .selected(index == gallery.device)
                .hint(*name)
                .on_click(gallery_msg(GalleryMsg::SelectDevice(index)))
                .into()
        });
        let settings = NavItem::glyph(Glyph::SETTINGS, strings.settings)
            .on_click(gallery_msg(GalleryMsg::DismissSample));
        Element::from(Sidebar::new(items.collect(), settings))
            .height(Length::Fixed(if is_tight { TIGHT_BAR } else { ROOMY_BAR }))
            // Both have the same items.
            .key(is_tight)
    });
    Element::row(bars.into())
        .spacing(Space::Xl)
        .align(Align::Start)
}

fn device_pictures() -> Element<Msg> {
    let kinds = [
        PictureKind::Mouse,
        PictureKind::Keyboard,
        PictureKind::Headset,
    ];
    let pictures = kinds.map(|kind| DevicePicture::new(kind).into());
    let plug = std::iter::once(PlugPicture.into());
    Element::row(pictures.into_iter().chain(plug).collect()).spacing(Space::L)
}

fn stat_tiles(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let dpi = DPI_STEPS.get(gallery.dpi).copied().unwrap_or_default();
    let rate = PollingRate::ALL
        .get(gallery.polling_rate)
        .copied()
        .unwrap_or(PollingRate::Hz1000);
    let tiles = equal_row(vec![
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
    ]);
    let too_much = StatTile::new(Glyph::RECORD, strings.macro_space, "528")
        .unit("/ 512")
        .note(strings.macros_are_full)
        .footer(ProgressBar::new(1.03).warning(true));
    Element::column(vec![tiles, too_much.into()]).spacing(Space::M)
}

/// Heads of pages: with a state and a control at the end, with a reason, and with badges.
fn page_heads(strings: &Strings) -> Element<Msg> {
    let known = PageHead::new("K100 RGB")
        .state(strings.connection_cable)
        .end(Label::new(strings.profile).role(TextRole::Muted));
    let silent = PageHead::new("ALU104 Onionite")
        .state(format!(
            "{} · {}",
            strings.not_answering, strings.press_any_key
        ))
        .help(
            (strings.help_for)(strings.not_answering),
            strings.keyboard_asleep,
            false,
            gallery_msg(GalleryMsg::DismissSample),
        );
    let attention = PageHead::new("Arctis Nova 7 Wireless")
        .badge(Badge::warning((strings.low_battery_badge)(15)))
        .badge(Badge::quiet(Glyph::MIC_OFF, strings.mic_muted));
    Element::column(vec![known.into(), silent.into(), attention.into()]).spacing(Space::M)
}

/// The badges of a state that needs attention, as beside the name of a device.
fn state_badges(strings: &Strings) -> Element<Msg> {
    Element::row(vec![
        Badge::warning((strings.low_battery_badge)(15)).into(),
        Badge::quiet(Glyph::MIC_OFF, strings.mic_muted).into(),
    ])
    .spacing(Space::M)
}

/// Returns the names of the sample tabs, each with the message that opens it.
fn sample_tabs(strings: &Strings) -> impl Iterator<Item = (String, Msg)> {
    let names = strings.gallery_tabs.into_iter().enumerate();
    names.map(|(index, name)| (name.to_owned(), gallery_msg(GalleryMsg::SelectTab(index))))
}

/// Returns the page of a device with a drawing, which stands beside the options in a wide
/// window and above them in a narrow one, and one without a drawing.
fn workbenches(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let page = |drawing: Option<PartMap>, name: &str, height| {
        let head = PageHead::new(name).state(strings.connection_cable);
        let tabs = Tabs::new(sample_tabs(strings), gallery.tab);
        let drawing = drawing.map(|map| {
            let proportion = map.proportion();
            (map.into(), proportion.into())
        });
        let options = workbench_options(gallery, strings);
        Element::workbench(head.into(), drawing, Some(tabs.into()), options)
            .height(Length::Fixed(height))
            // Both have the same tabs and options.
            .key(name)
    };
    Element::column(vec![
        page(Some(rainbow_keyboard(strings)), "K100 RGB", WORKBENCH),
        page(None, "Superlight 2", WORKBENCH_BARE),
    ])
    .spacing(Space::L)
}

/// Returns the drawing of a keyboard with a color on every key.
fn rainbow_keyboard(strings: &Strings) -> PartMap {
    let layout = &mygearpanel_devices::K100_LAYOUT;
    let keys = layout.parts().map(|part| {
        // From red at the left to violet at the right.
        let hue = 300 * u32::from(part.place.x) / u32::from(layout.size.0);
        let light = Hsv::new(u16::try_from(hue).unwrap_or(0), 85, 95).color();
        map_part(layout, part, strings).light(Some(light))
    });
    keyboard_map(layout, keys.collect()).scenery(unlit_outlines(layout, strings))
}

/// Returns several devices at once: a keyboard, and beside it two other devices of which
/// one is away and has a name too long for its line.
fn desk(strings: &Strings) -> Element<Msg> {
    let item = |proportion, is_wide| DeskItem {
        proportion,
        least_width: 216.0,
        is_wide,
    };
    let device =
        |need, drawing: Element<Msg>, name: &str, line: DeviceLine, control: Switch<Msg>| {
            let drawing = DrawingButton::new(drawing, name, gallery_msg(GalleryMsg::DismissSample));
            let control = Element::from(control).key((name, "control"));
            let caption = Element::column(vec![line.into(), control]).spacing(Space::Xs);
            (need, drawing.into(), caption)
        };
    let switch = || Switch::new(strings.noise_cancellation, true);
    let mouse = |is_on| {
        let bounds = Rect::new(-90.0, 0.0, 180.0, 300.0);
        ShapeMap::new(bounds, sample_shapes()).enabled(is_on)
    };
    let keyboard = rainbow_keyboard(strings);
    let low = BarState::new(percent(15))
        .tone(BarTone::Warning)
        .sign(Glyph::BATTERY_LOW)
        .warning_sign(Glyph::MIC_OFF);
    Element::desk(vec![
        device(
            item(5.0 / 3.0, false),
            mouse(true).into(),
            "Superlight 2",
            DeviceLine::new("Superlight 2", low),
            switch().on_toggle(gallery_msg(GalleryMsg::DismissSample)),
        ),
        device(
            item(5.0 / 3.0, false),
            mouse(false).into(),
            "Superlight 2 (2)",
            DeviceLine::new(
                "A name too long for its line",
                BarState::new(strings.bar_error).tone(BarTone::Danger),
            )
            .number(2),
            switch(),
        ),
        device(
            item(keyboard.proportion(), true),
            keyboard.into(),
            "K100 RGB",
            DeviceLine::new("K100", BarState::new(strings.connection_cable)),
            switch().on_toggle(gallery_msg(GalleryMsg::DismissSample)),
        ),
    ])
    .height(Length::Fixed(DESK))
    .key("desk")
}

/// Returns groups and banners as they lie on the panel with the options, narrow and wide.
fn panels(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let panels = PANELS.map(|width| {
        let dismiss = || gallery_msg(GalleryMsg::DismissSample);
        let banners = [
            Banner::note(strings.stored_colors_wait).button(strings.turn_on, dismiss()),
            Banner::note(strings.stored_colors_wait)
                .action(strings.turn_on, dismiss())
                .second_action(strings.dismiss, dismiss()),
            Banner::danger((strings.failure_apply)(strings.setting_polling_rate))
                .action(strings.dismiss, dismiss()),
        ];
        let mut parts: Vec<Element<Msg>> = (0_usize..)
            .zip(banners)
            .map(|(at, banner)| Element::from(banner.in_panel()).key(("banner", at)))
            .collect();
        parts.push(sample_groups(gallery, strings).into());
        let panel = Element::column(parts)
            .padding(Space::Xl, Space::L)
            .background(Surface::new(SurfaceTone::Panel))
            .width(Length::Fixed(width));
        // In a row, or the panel would be as wide as the page. Both have the same groups.
        Element::row(vec![panel]).key(u8::from(width > PANELS[0]))
    });
    Element::column(panels.into()).spacing(Space::L)
}

/// Returns groups with a title, with switches alone and with a warning.
fn sample_groups(gallery: &Gallery, strings: &Strings) -> Groups<Msg> {
    let switch = |name, is_on| {
        let switch = Switch::new(name, is_on).on_toggle(gallery_msg(GalleryMsg::ToggleSwitch));
        Group::new().switch(switch)
    };
    Groups::new(vec![
        Group::new()
            .title(strings.sensitivity)
            .help(
                (strings.help_for)(strings.sensitivity),
                strings.dpi_hint,
                gallery.help,
                gallery_msg(GalleryMsg::ToggleHelp),
            )
            .note(strings.whole_keyboard)
            .badge(Badge::quiet(Glyph::MIC_OFF, strings.mic_muted))
            .child(dpi_choices(gallery))
            .into(),
        switch(strings.dpi_separate_xy, gallery.switch).into(),
        switch(strings.start_with_windows, !gallery.switch).into(),
        Group::new()
            .title(format!("{} ({})", strings.polling_rate, strings.unit_hz))
            .child(rate_choices(gallery))
            .child(warning(strings.high_rate_hint))
            .into(),
        sample_rows(gallery, strings).into(),
    ])
}

/// Returns rows whose controls stand beside their names, or below them where the panel is
/// too narrow.
fn sample_rows(gallery: &Gallery, strings: &Strings) -> Group<Msg> {
    let swatches = SWATCH_COLORS.iter().enumerate().map(|(index, &rgb)| {
        ColorSwatch::new(Color::from_hex(rgb))
            .selected(index == gallery.swatch)
            .on_click(gallery_msg(GalleryMsg::SelectSwatch(index)))
            .into()
    });
    let swatches = Element::row(swatches.collect()).spacing(Space::Xs);
    Group::new()
        .title(strings.lighting)
        .child(named_row(
            strings.sensitivity,
            dpi_choices(gallery).into(),
            true,
        ))
        .child(named_row(strings.lighting_presets, swatches, true))
}

/// Returns two groups of options, few enough to fit without scrolling.
fn workbench_options(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let group = |title: &str, control: Choices<Msg>| {
        let name = Label::new(title).role(TextRole::SectionTitle);
        Element::column(vec![name.into(), control.into()])
            .spacing(Space::S)
            .key(title)
    };
    Element::column(vec![
        group(strings.sensitivity, dpi_choices(gallery)),
        group(strings.polling_rate, rate_choices(gallery)),
    ])
    .spacing(Space::Xl)
}

/// Normal, low, charging and not connected sample badges, as shown on the taskbar.
fn battery_badges() -> Element<Msg> {
    Element::row(vec![
        BatteryBadge::new(Glyph::MOUSE, 88, false).into(),
        BatteryBadge::new(Glyph::KEYBOARD, 15, false).into(),
        BatteryBadge::new(Glyph::HEADSET, 100, true).into(),
        BatteryBadge::not_connected(Glyph::MOUSE, 64).into(),
    ])
    .spacing(Space::M)
}

fn dpi_choices(gallery: &Gallery) -> Choices<Msg> {
    Choices::new(
        DPI_STEPS
            .iter()
            .enumerate()
            .map(|(index, dpi)| (dpi.to_string(), gallery_msg(GalleryMsg::SelectDpi(index)))),
        gallery.dpi,
    )
}

fn rate_choices(gallery: &Gallery) -> Choices<Msg> {
    Choices::new(
        PollingRate::ALL.iter().enumerate().map(|(index, rate)| {
            (
                rate.as_hz().to_string(),
                gallery_msg(GalleryMsg::SelectPollingRate(index)),
            )
        }),
        gallery.polling_rate,
    )
}

fn settings(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    Element::column(vec![
        Group::new()
            .title(strings.sensitivity)
            .child(dpi_choices(gallery))
            .into(),
        Group::new()
            .title(format!("{} ({})", strings.polling_rate, strings.unit_hz))
            .child(rate_choices(gallery))
            .child(warning(strings.high_rate_hint))
            .into(),
    ])
    .spacing(Space::M)
}

/// Returns choices with pictures of colors, of which the first is chosen, the same with the
/// pictures alone, and disabled ones.
fn sample_choices(strings: &Strings) -> Element<Msg> {
    let themes = [
        (
            strings.theme_sunset,
            [0x00ff_5e3a, 0x00ff_2a78, 0x006e_28c8],
        ),
        (strings.effect_second_color, [0x00ff_ffff; 3]),
    ];
    let choices = |enabled: bool, alone: bool| {
        let options = themes.map(|(name, _)| {
            let msg = gallery_msg(GalleryMsg::DismissSample);
            (name.to_owned(), msg)
        });
        let samples = themes.map(|(_, colors)| vec![colors.map(Color::from_hex).to_vec()]);
        let choices = Choices::new(options, 0).samples(samples).enabled(enabled);
        if alone {
            Element::from(choices.samples_alone()).key("alone")
        } else {
            choices.into()
        }
    };
    let card = |enabled| {
        let both = [false, true].map(|alone| choices(enabled, alone));
        Card::new()
            .child(Element::column(both.into()).spacing(Space::S).key(enabled))
            .into()
    };
    equal_row(vec![card(true), card(false)])
}

/// Returns buttons as a page puts them together by itself: at rest, chosen, with an icon
/// and, without a message, disabled.
fn choice_buttons(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let msg = gallery_msg(GalleryMsg::ToggleSwitch);
    let button = |label: &str, is_chosen| ChoiceButton::new(label, is_chosen);
    let [clock, battery] = [strings.oled_metric_clock, strings.oled_metric_battery];
    let enabled = [
        button(clock, gallery.switch).on_click(msg.clone()),
        button(battery, !gallery.switch).on_click(msg.clone()),
        button(strings.take_color, false)
            .icon(Glyph::ADD)
            .on_click(msg),
    ];
    let disabled = [button(clock, false), button(battery, true)];
    let row = |buttons: Vec<Element<Msg>>| Element::wrapping_row(buttons).spacing(Space::S);
    Card::new()
        .child(row(enabled.map(Element::from).into()).key("choice buttons"))
        .child(row(disabled.map(Element::from).into()).key("choice buttons disabled"))
        .into()
}

fn menus(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let show = |menu| gallery_msg(GalleryMsg::ShowMenu(menu));
    let name = |index: usize| (strings.profile_named)(&(index + 1).to_string());
    let is_open = gallery.menu != GalleryMenu::Closed;
    let toggle = show(if is_open {
        GalleryMenu::Closed
    } else {
        GalleryMenu::Items
    });
    let button = Button::secondary(name(gallery.profile)).chevron();
    let mut menu = Menu::new(button, is_open, toggle);
    for index in 0..PROFILES {
        let item = MenuItem::new(name(index), gallery_msg(GalleryMsg::SelectProfile(index)));
        menu = menu.item(item.selected(index == gallery.profile));
    }
    let add = MenuItem::new(strings.add_profile, show(GalleryMenu::Closed));
    let mut menu = menu
        .line()
        .item(
            add.note((strings.count_of)(PROFILES, PROFILES))
                .enabled(false),
        )
        .item(MenuItem::new(
            (strings.delete_profile)(&(gallery.profile + 1).to_string()),
            show(GalleryMenu::Question),
        ));
    if gallery.menu == GalleryMenu::Question {
        let answer = |text| Button::secondary(text).on_click(show(GalleryMenu::Closed));
        let question = (strings.ask_delete_profile)(&(gallery.profile + 1).to_string());
        menu = menu.question(
            gallery.profile,
            Label::new(question),
            answer(strings.cancel),
            answer(strings.delete),
        );
    }
    let more = |enabled: bool| {
        let menu = Menu::new(
            Button::square(Glyph::MORE),
            false,
            gallery_msg(GalleryMsg::DismissSample),
        );
        let menu = Element::from(menu.enabled(enabled)).told(strings.profile_options);
        menu.key(("more", enabled))
    };
    let (left, below) = MENU_ROOM;
    let buttons = Element::row(vec![
        Element::spacer().width(Length::Fixed(left)),
        menu.into(),
        more(true),
        more(false),
    ]);
    Element::column(vec![
        buttons.spacing(Space::S),
        Element::spacer().height(Length::Fixed(below)),
    ])
}

fn banners(strings: &Strings) -> Element<Msg> {
    Element::column(vec![
        Banner::note(strings.keyboard_on_bluetooth).into(),
        Banner::note(strings.stored_colors_wait)
            .button(strings.turn_on, gallery_msg(GalleryMsg::DismissSample))
            .into(),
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

/// Returns the chart of a battery that was charged on Wednesday, rested on
/// Friday and was not measured before the last evening.
fn level_chart(strings: &Strings) -> Element<Msg> {
    let points = |points: &[(f32, f32)]| {
        let points = points.iter();
        points
            .map(|&(along, level)| LevelPoint { along, level })
            .collect()
    };
    let used = points(&[(0.0, 58.0), (0.1, 41.0), (0.18, 32.0), (0.29, 9.0)]);
    let charged = points(&[(0.29, 9.0), (0.32, 100.0)]);
    let used_again = points(&[(0.32, 100.0), (0.42, 86.0), (0.48, 80.0)]);
    let rested = points(&[(0.48, 80.0), (0.58, 79.0)]);
    let last = points(&[(0.67, 70.0), (0.74, 61.0), (0.8, 54.0)]);
    let days = (0_u8..).zip(strings.weekdays);
    let chart = LevelChart::new()
        .line(LevelLine::Used, used)
        .line(LevelLine::Charged, charged)
        .line(LevelLine::Used, used_again)
        .line(LevelLine::Rested, rested)
        .line(LevelLine::Used, last)
        .now(0.8, strings.now)
        .expected(points(&[(0.8, 54.0), (1.0, 33.0)]))
        .low(20, strings.battery_low)
        .on_hover(|along| Readout {
            level: Some(50.0),
            text: format!("{:.0}%", along * 100.0),
        });
    let chart = days.fold(chart, |chart, (day, name)| {
        chart.time(f32::from(day) / 7.0, name)
    });
    Group::new().title(strings.battery).child(chart).into()
}

/// Returns an equalizer and its disabled look.
fn equalizers(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let equalizer = |enabled| {
        gallery.gains.iter().zip(FREQUENCIES).enumerate().fold(
            Equalizer::new(90, 5, strings.gain)
                .per_decibel(10)
                .enabled(enabled),
            |equalizer, (band, (&gain, hertz))| {
                equalizer.band((strings.frequency)(hertz), gain, move |tenths| {
                    gallery_msg(GalleryMsg::SetGain(band, tenths))
                })
            },
        )
    };
    equal_row(vec![
        Group::new()
            .title(strings.equalizer)
            .child(equalizer(true))
            .into(),
        Group::new()
            .title(strings.disabled)
            .child(equalizer(false))
            .into(),
    ])
}

/// Returns a slider, switches that are on and off and toggles, and their disabled looks.
fn sensitivity(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let Some(range) = sample_dpi().map(Rc::new) else {
        return Element::column(Vec::new());
    };
    let value = range.nearest(gallery.sensitivity);
    let slider = |enabled| {
        mouse_page::dpi_slider(
            &range,
            value,
            enabled,
            |dpi| gallery_msg(GalleryMsg::SetSensitivity(dpi.get())),
            |_| Msg::DragDpi(None),
        )
    };
    let switches = || {
        [
            (strings.dpi_separate_xy, gallery.switch),
            (strings.start_with_windows, !gallery.switch),
        ]
        .map(|(name, is_on)| Switch::new(name, is_on))
    };
    let [first, second] = switches().map(|switch| {
        let msg = gallery_msg(GalleryMsg::ToggleSwitch);
        Element::from(switch.on_toggle(msg))
    });
    let [first_disabled, second_disabled] = switches();
    equal_row(vec![
        Group::new()
            .title(strings.sensitivity)
            .child(slider(true))
            .child(first)
            .child(second)
            .child(
                [
                    (strings.oled_metric_clock, gallery.switch),
                    (strings.oled_metric_battery, !gallery.switch),
                ]
                .into_iter()
                .fold(Toggles::new(), |toggles, (label, is_on)| {
                    let msg = gallery_msg(GalleryMsg::ToggleSwitch);
                    toggles.toggle(label, is_on, Some(msg))
                }),
            )
            .into(),
        Group::new()
            .title(strings.disabled)
            .child(slider(false))
            .child(first_disabled)
            .child(second_disabled)
            .child(
                Choices::new(
                    DPI_STEPS.map(|dpi| (dpi.to_string(), gallery_msg(GalleryMsg::SelectDpi(0)))),
                    gallery.dpi,
                )
                .enabled(false),
            )
            .child(
                Toggles::new()
                    .toggle(strings.oled_metric_clock, true, None)
                    .toggle(strings.oled_metric_battery, false, None),
            )
            .into(),
    ])
}

/// Returns a color field with its strip and their disabled look.
fn color_fields(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let pair = |enabled: bool| {
        let pick = |color, _| gallery_msg(GalleryMsg::PickColor(color));
        let field = ColorField::new(gallery.picked)
            .enabled(enabled)
            .on_pick(pick);
        let strip = ColorStrip::new(gallery.picked)
            .enabled(enabled)
            .on_pick(pick);
        // Both pairs are on one row, so they need keys of their own.
        let field = Element::from(field).told(strings.color);
        let strip = Element::from(strip).told(strings.color_brightness);
        Element::row(vec![field, strip])
            .spacing(Space::M)
            .key(enabled)
    };
    equal_row(vec![pair(true), pair(false)])
}

/// Returns a bar with the colors of a gradient and its disabled look.
fn gradient_bars(gallery: &Gallery) -> Element<Msg> {
    let colors = [0x00ff_5e3a, 0x00ff_2a78, 0x006e_28c8].map(Color::from_hex);
    let bar = |enabled: bool| {
        let stops = gallery.places.into_iter().zip(colors);
        let stops = stops.map(|(at, color)| GradientStop { at, color });
        let bar = GradientBar::new(stops.collect(), gallery.chosen_place)
            .enabled(enabled)
            .on_change(|change, _| gallery_msg(GalleryMsg::ChangeBar(change)));
        // Both bars are on one row, so they need keys of their own.
        Element::column(vec![bar.into()]).key(enabled)
    };
    equal_row(vec![bar(true), bar(false)])
}

/// Returns a hex field and its disabled look.
fn hex_fields(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let field = |enabled| {
        let field = HexField::new(Color::from_hex(gallery.code))
            .enabled(enabled)
            .on_commit(|color| {
                let code = u32::from_be_bytes([0, color.r, color.g, color.b]);
                Some(gallery_msg(GalleryMsg::SetCode(code)))
            });
        Element::from(field).told(strings.color).key(enabled)
    };
    Element::row(vec![field(true), field(false)]).spacing(Space::L)
}

/// Returns a text field.
fn text_field(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let on_type = |typing| gallery_msg(GalleryMsg::Type(typing));
    let field = TextField::new(gallery.text.as_str(), "Search", on_type)
        .clear_named(strings.clear_text)
        .sign(Glyph::SEARCH);
    Element::row(vec![Element::from(field).width(Length::Fixed(200.0))])
}

/// Returns rising bars, their disabled look and bars of which none is chosen.
fn steps(gallery: &Gallery) -> Element<Msg> {
    let bars = |enabled| {
        let bars = Steps::new(gallery.level, LEVELS, |level| {
            gallery_msg(GalleryMsg::SelectLevel(level))
        });
        // Both are on one row, so they need keys of their own.
        Element::from(bars.enabled(enabled))
            .told("Steps")
            .key(enabled)
    };
    let unknown = Steps::new(0, LEVELS, |level| {
        gallery_msg(GalleryMsg::SelectLevel(level))
    });
    let unknown = Element::from(unknown.chosen(false))
        .told("Steps")
        .key("none chosen");
    Element::row(vec![bars(true), bars(false), unknown]).spacing(Space::L)
}

/// Returns clickable sample color swatches, a disabled one and one that only
/// shows the chosen color.
fn color_swatches(gallery: &Gallery, strings: &Strings) -> Element<Msg> {
    let mut items: Vec<Element<Msg>> = SWATCH_COLORS
        .iter()
        .enumerate()
        .map(|(index, &rgb)| {
            let swatch = ColorSwatch::new(Color::from_hex(rgb));
            let swatch = if rgb == 0 {
                swatch.sign(Glyph::OFF, strings.color_off)
            } else {
                swatch
            };
            let swatch = swatch
                .selected(index == gallery.swatch)
                .on_click(gallery_msg(GalleryMsg::SelectSwatch(index)));
            told_swatch(swatch, rgb, strings)
        })
        .collect();
    let first = ColorSwatch::new(Color::from_hex(SWATCH_COLORS[0]));
    items.push(told_swatch(first, SWATCH_COLORS[0], strings).key("disabled"));
    let chosen = SWATCH_COLORS[gallery.swatch];
    let sample = ColorSwatch::sample(Color::from_hex(chosen));
    items.push(told_swatch(sample, chosen, strings).key("sample"));
    Element::row(items).spacing(Space::S)
}

/// Returns `swatch` of the color `rgb`, told as the picker tells it.
fn told_swatch(swatch: ColorSwatch<Msg>, rgb: u32, strings: &Strings) -> Element<Msg> {
    let [_, r, g, b] = rgb.to_be_bytes();
    let name = color_picker::color_name(RgbColor::new(r, g, b), strings);
    Element::from(swatch).told(name)
}

/// Returns a small screen with a picture and a dark one.
fn pixel_screens() -> Element<Msg> {
    let picture = vec![
        0b0011_1100_u8,
        0b0100_0010,
        0b1010_0101,
        0b1000_0001,
        0b1010_0101,
        0b1001_1001,
        0b0100_0010,
        0b0011_1100,
    ];
    let screen = PixelScreen::new(8, 8);
    Element::row(vec![
        screen.clone().picture(Some(picture)).into(),
        screen.into(),
    ])
    .spacing(Space::S)
}

/// Returns a small map with a picked and a marked part, a round one in its ring, and
/// a quiet shape, and a disabled map.
fn part_maps() -> Element<Msg> {
    let parts = || {
        let light = Some(Color::from_hex(SWATCH_COLORS[0]));
        vec![
            MapPart::new(Rect::new(0.0, 0.0, 95.0, 90.0), "Q").light(light),
            MapPart::new(Rect::new(100.0, 0.0, 95.0, 90.0), "W")
                .light(light)
                .selected(true),
            MapPart::new(Rect::new(200.0, 0.0, 95.0, 90.0), "E")
                .light(light)
                .marked(true),
            MapPart::new(Rect::new(300.0, 0.0, 95.0, 90.0), "Play")
                .icon(Some(Glyph::PLAY))
                .light(light),
            MapPart::new(Rect::new(422.0, 17.0, 86.0, 86.0), "Wheel")
                .icon(Some(Glyph::TURN))
                .round()
                .light(light),
            MapPart::ring(Rect::new(400.0, -5.0, 130.0, 130.0), 18.0).light(light),
            MapPart::strip(Rect::new(0.0, 100.0, 195.0, 20.0)).light(light),
            MapPart::strip(Rect::new(200.0, 100.0, 195.0, 20.0))
                .light(light)
                .selected(true),
            MapPart::new(Rect::new(540.0, 0.0, 95.0, 90.0), "R"),
            MapPart::strip(Rect::new(640.0, 0.0, 145.0, 90.0))
                .named("Logo")
                .light(light),
        ]
    };
    let size = Size::new(1000.0, 120.0);
    let scenery = || vec![MapPart::new(Rect::new(800.0, 90.0, 180.0, 30.0), "")];
    equal_row(vec![
        PartMap::new(size, parts())
            .scenery(scenery())
            .screen(Rect::new(800.0, 5.0, 180.0, 80.0), "OLED")
            .body(EDGE_LIGHTS_BODY_MARGIN)
            .into(),
        PartMap::new(size, parts())
            .scenery(scenery())
            .enabled(false)
            .body(EDGE_LIGHTS_BODY_MARGIN)
            .into(),
    ])
}

/// Returns the shapes of a device with two large parts, a wheel, a button that cannot be set
/// and a microphone that warns.
fn sample_shapes() -> Vec<Shape> {
    let shape = |outline, look, (top, bottom), part| Shape {
        outline,
        mirrored: false,
        look,
        shade: (Point::new(0.0, top), Point::new(0.0, bottom)),
        part,
        warns: false,
    };
    let rounded = |[x, y, width, height]: [f32; 4], radius, look, part| {
        let rect = Rect::new(x, y, width, height);
        shape(Outline::Rounded(rect, radius), look, (y, y + height), part)
    };
    let body = rounded([-86.0, 2.0, 172.0, 296.0], 60.0, ShapeLook::Body, None);
    let half = shape(Outline::Path(&HALF), ShapeLook::Part, (10.0, 92.0), Some(0));
    let rib = |y| {
        let line = Outline::Line(Point::new(-7.0, y), Point::new(7.0, y));
        shape(line, ShapeLook::Groove, (y, y), None)
    };
    vec![
        body,
        rounded([-88.0, 110.0, 12.0, 40.0], 5.0, ShapeLook::Quiet, None),
        rounded([-78.0, 98.0, 156.0, 192.0], 52.0, ShapeLook::Shell, None),
        half,
        Shape {
            mirrored: true,
            ..half
        },
        rounded([-12.0, 22.0, 24.0, 56.0], 12.0, ShapeLook::Groove, None),
        rounded([-7.0, 27.0, 14.0, 46.0], 7.0, ShapeLook::Raised, Some(1)),
        rib(40.0),
        rib(50.0),
        rib(60.0),
        Shape {
            warns: true,
            ..rounded([-25.0, 252.0, 50.0, 28.0], 14.0, ShapeLook::Raised, Some(3))
        },
    ]
}

/// Returns a drawing made of shapes with every kind of text and sign, the same with the mouse
/// on a part, and a disabled one.
fn shape_maps() -> Element<Msg> {
    let callout = |from, name: &str, value: &str| Note::Callout {
        from,
        name: name.to_owned(),
        value: value.to_owned(),
    };
    let row = |name: &str, value: &str, warns| Note::Row {
        name: name.to_owned(),
        value: value.to_owned(),
        warns,
        only_if_low_and_warns: false,
    };
    let number = Note::Number {
        name: "Sensor".to_owned(),
        at: Point::new(0.0, 124.0),
        values: vec!["1600".to_owned()],
        unit: "DPI".to_owned(),
    };
    let sign = Note::Sign {
        at: Point::new(0.0, 266.0),
        glyph: Glyph::MIC_OFF,
    };
    let map = ShapeMap::new(Rect::new(-90.0, 0.0, 180.0, 300.0), sample_shapes())
        .beside(CALLOUT_ROOM)
        .rows(-70.0, 70.0)
        .note(Some(1), callout(Point::new(0.0, 32.0), "Wheel", "300 ms"))
        .note(
            Some(0),
            callout(Point::new(50.0, 80.0), "Main buttons", "Hybrid"),
        )
        .note(Some(2), number)
        .note(
            Some(0),
            row("Equalizer", "A name too long for its row", false),
        )
        .note(Some(3), row("Microphone", "Muted", true))
        .note(Some(3), sign);
    let maps = [
        map.clone(),
        map.clone().shown_hovered(0),
        map.enabled(false),
    ];
    let maps = (0_usize..).zip(maps).map(|(index, map)| {
        let map = map.on_part(|_| None).key(("shapes", index));
        map.height(Length::Fixed(SHAPES))
    });
    equal_row(maps.collect())
}

/// Returns the scene of A and D, which follows these keys, and a disabled one with long
/// names.
fn pair_scenes(strings: &Strings) -> Element<Msg> {
    let scene = |names: [&str; 2]| pair_scene(names.map(str::to_owned), None, strings);
    let keys = [0x1E, 0x20].map(|code| Some(ScanCode::new(code)));
    let shifts = [(strings.left_key)("Shift"), (strings.right_key)("Shift")];
    let shifts = shifts.each_ref().map(String::as_str);
    equal_row(vec![
        scene(["A", "D"]).pressed_by(keys).into(),
        scene(shifts).enabled(false).into(),
    ])
}

/// Returns a time line in the middle of a replay, one with more keys than rows and
/// a picked bar, an empty one and a disabled one.
fn time_lines(strings: &Strings) -> Element<Msg> {
    let line = |names: &[&str], bars: &[(usize, f32, f32)]| {
        let names = names.iter().map(|&name| name.to_owned()).collect();
        let bars = bars.iter().map(|&(row, start, end)| TimeBar {
            row,
            time: start..end,
        });
        TimeLine::new(names, bars.collect()).others(strings.macro_more_keys)
    };
    let copy = line(
        &["Ctrl", "C", "V"],
        &[(0, 0.0, 0.55), (1, 0.1, 0.3), (2, 0.75, 1.0)],
    );
    let names = ["1", "2", "3", "4", "5", "6", "7"];
    let typed = (0_u8..14).map(|index| {
        let start = f32::from(index) / 14.0;
        (usize::from(index % 7), start, start + 0.05)
    });
    let typed = line(&names, &typed.collect::<Vec<_>>());
    let ends = |line: TimeLine| line.ends("0", (strings.seconds)(570));
    Element::column(vec![
        equal_row(vec![
            ends(copy.clone()).at(0.2).into(),
            ends(typed).picked(Some(2)).into(),
        ]),
        equal_row(vec![
            TimeLine::new(Vec::new(), Vec::new()).into(),
            ends(copy).enabled(false).into(),
        ]),
    ])
    .spacing(Space::L)
}

/// Returns one key, a long one and two that are pressed together.
fn key_caps() -> Element<Msg> {
    let caps = [vec!["G"], vec!["Print Screen"], vec!["Fn", "G"]];
    let caps = caps.map(|names| KeyCaps::new(names.into_iter().map(str::to_owned).collect()));
    Element::row(caps.map(Element::from).into()).spacing(Space::L)
}

/// Returns maps of what the keys do: dim ones without a function, tinted ones
/// with a sign in place of the label, a picked and a marked one of both, the plain Fn
/// key, and the same disabled.
fn part_map_signs() -> Element<Msg> {
    let signs = [
        MapSign::Text("B1".to_owned()),
        MapSign::Icon(Glyph::BLUETOOTH),
        MapSign::Icon(Glyph::REFRESH),
        MapSign::Icon(Glyph::PAIR),
        MapSign::Icon(Glyph::BATTERY),
        MapSign::Icon(Glyph::EFFECT),
        MapSign::Icon(Glyph::COLOR),
        MapSign::Icon(Glyph::BRIGHTER),
        MapSign::Icon(Glyph::DIMMER),
        MapSign::Icon(Glyph::FASTER),
        MapSign::Icon(Glyph::SLOWER),
        MapSign::Icon(Glyph::OFF),
        MapSign::Icon(Glyph::LOCK),
        MapSign::Icon(Glyph::OPEN),
        MapSign::Icon(Glyph::WARNING),
    ];
    let place = |column: u8, row: u8| {
        let (x, y) = (f32::from(column) * 66.0, f32::from(row) * 66.0);
        Rect::new(x, y, 64.0, 64.0)
    };
    let map = || {
        let dim = |column, label| MapPart::new(place(column, 0), label).tone(PartTone::Dim);
        let tinted = |column, row| MapPart::new(place(column, row), "").tone(PartTone::Tinted);
        let mut parts = vec![
            MapPart::new(place(0, 0), "Fn"),
            dim(1, "W"),
            dim(2, "Mute").icon(Some(Glyph::MUTE)),
            dim(3, "E").marked(true),
            dim(4, "R").selected(true),
            tinted(5, 0).sign(MapSign::Icon(Glyph::OFF)).selected(true),
            tinted(6, 0)
                .sign(MapSign::Text("B2".to_owned()))
                .marked(true),
        ];
        let signs = (0..).zip(signs.clone());
        parts.extend(signs.map(|(column, sign)| tinted(column, 1).sign(sign)));
        PartMap::new(Size::new(990.0, 132.0), parts).body(KEYS_BODY_MARGIN)
    };
    equal_row(vec![map().into(), map().enabled(false).into()])
}

/// Returns tiles with the first one chosen, and disabled ones.
fn tiles() -> Element<Msg> {
    let tiles = || {
        let colors: Vec<_> = SWATCH_COLORS.map(Color::from_hex).into();
        let parts = (0_u8..).take(colors.len());
        let parts = parts.map(|at| Some(Rect::new(20.0 * f32::from(at), 0.0, 18.0, 40.0)));
        let width = 20.0 * f32::from(u8::try_from(colors.len()).unwrap_or(1));
        let map = TileMap::new(Size::new(width, 40.0), parts);
        let help = HelpButton::new("Why", false, gallery_msg(GalleryMsg::SelectTab(0)));
        [
            Tile::new(Glyph::KEYBOARD, "Keyboard"),
            Tile::new(Glyph::MUSIC, "Media"),
            Tile::map(map, move || colors.clone(), "Colors").help(help),
        ]
        .map(|tile| (tile, gallery_msg(GalleryMsg::SelectTab(0))))
    };
    equal_row(vec![
        Element::from(Tiles::new(tiles(), 3, 0)).key("tiles"),
        Element::from(Tiles::new(tiles(), 3, 0).enabled(false)).key("disabled tiles"),
    ])
}

/// Returns tiles that show what comes of two keys held one after the other, with
/// the first one chosen, and disabled ones.
fn span_tiles() -> Element<Msg> {
    let tiles = || {
        [
            (PairRule::Latest, "Latest"),
            (PairRule::First, "Always A"),
            (PairRule::Second, "Always D"),
            (PairRule::Neither, "Neither"),
        ]
        .map(|(rule, name)| {
            let msg = gallery_msg(GalleryMsg::SelectTab(0));
            (rule_tile(rule, ["A", "D"], name), msg)
        })
    };
    Element::column(vec![
        Element::from(Tiles::new(tiles(), 4, 0)).key("span tiles"),
        Element::from(Tiles::new(tiles(), 4, 0).enabled(false)).key("disabled span tiles"),
    ])
    .spacing(Space::S)
}

fn status_and_buttons(strings: &Strings) -> Element<Msg> {
    let battery = Element::row(vec![
        RingGauge::new(0.85).icon(Glyph::BATTERY).into(),
        Element::column(vec![
            Label::new(percent(85)).role(TextRole::Display).into(),
            Label::new(strings.discharging).role(TextRole::Muted).into(),
        ])
        .spacing(Space::Xs)
        .width(Length::Fill),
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
        .spacing(Space::Xs)
        .width(Length::Fill),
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
        ])
        .spacing(Space::S),
        Element::row(vec![
            Element::from(Button::primary(strings.disabled)).key("disabled primary"),
            Element::from(Button::secondary(strings.disabled)).key("disabled secondary"),
        ])
        .spacing(Space::S),
        Button::link(strings.show_all_settings)
            .on_click(Msg::Gallery(GalleryMsg::SelectTab(0)))
            .into(),
        Element::from(Button::link(strings.disabled)).key("disabled link"),
    ])
    .spacing(Space::M)
    .align(Align::Start);
    equal_row(vec![
        Group::new().title(strings.battery).child(battery).into(),
        Group::new().title(strings.charging).child(headset).into(),
        Group::new().title(strings.buttons).child(buttons).into(),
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
    use mygearpanel_ui::canvas::{DrawCall, TextMeasure};
    use mygearpanel_ui::element::Interaction;
    use mygearpanel_ui::{InputEvent, Key, Program, RecordingCanvas, Rect, Size, Theme};

    use super::*;
    use crate::app::WINDOW_MIN_SIZE;

    #[test]
    fn gallery_shows_the_bar_in_both_densities_without_scrolling() {
        let theme = Theme::dark();
        let strings = Language::English.strings();
        let mut sample = devices(&Gallery::default(), strings);

        sample.layout(
            Rect::new(0.0, 0.0, 600.0, 600.0),
            &mut RecordingCanvas::new(),
            &theme,
        );

        let bars: Vec<_> = sample
            .regions()
            .iter()
            .map(|list| {
                let item = list.children()[0].rect();
                (list.rect().width, item.height, list.scroll_limit())
            })
            .collect();
        let width = theme.metrics.sidebar_width;
        assert_eq!(bars, [(width, 78.0, Some(0.0)), (width, 64.0, Some(0.0))]);
    }

    #[test]
    fn gallery_shows_a_drawing_beside_and_above_options_that_fit() {
        for language in Language::ALL {
            for (width, is_beside) in [(816.0, false), (1216.0, true)] {
                let mut sample = workbenches(&Gallery::default(), language.strings());

                sample.layout(
                    Rect::new(0.0, 0.0, width, 900.0),
                    &mut RecordingCanvas::new(),
                    &Theme::dark(),
                );

                let page = &sample.children()[0];
                let (drawing, options) = (page.children()[1].rect(), page.children()[3].rect());
                assert!(drawing.width >= 602.0, "{width}");
                assert_eq!(options.x >= drawing.right(), is_beside, "{width}");
                // The tabs are glued to the panel with the options.
                let tab = page.children()[2].children()[0].rect();
                assert_eq!(tab.bottom(), options.y, "{width}");
                // A region inside the page of the gallery does not scroll on its own.
                let limits = sample.regions().into_iter().map(Element::scroll_limit);
                assert_eq!(limits.collect::<Vec<_>>(), [Some(0.0); 2], "{width}");
            }
        }
    }

    #[test]
    fn text_of_the_first_glued_tab_stands_over_the_content_of_the_panel() {
        let theme = Theme::dark();
        let strings = Language::English.strings();
        let mut sample = workbenches(&Gallery::default(), strings);
        let mut canvas = RecordingCanvas::new();

        sample.layout(Rect::new(0.0, 0.0, 816.0, 900.0), &mut canvas, &theme);
        sample.paint(&mut canvas, &theme, &Interaction::default());

        let first = |wanted: &str| {
            let calls = canvas.calls().iter();
            let mut texts = calls.filter_map(|call| match call {
                DrawCall::Text {
                    text, rect, style, ..
                } if text == wanted => Some((*rect, *style)),
                _ => None,
            });
            texts.next().expect("painted")
        };
        let (place, style) = first(strings.gallery_tabs[0]);
        let (content, _) = first(strings.sensitivity);
        // The tab centres its text.
        let width = canvas.measure_text(strings.gallery_tabs[0], &style, f32::INFINITY);
        let left = place.center().x - width.width / 2.0;
        assert!((left - content.x).abs() <= 0.5, "{left} over {}", content.x);
    }

    #[test]
    fn gallery_shows_choice_button_in_every_state() {
        let strings = Language::English.strings();
        let mut buttons = choice_buttons(&Gallery::default(), strings);
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();

        buttons.layout(Rect::new(0.0, 0.0, 600.0, 200.0), &mut canvas, &theme);
        buttons.paint(&mut canvas, &theme, &Interaction::default());

        let colors = &theme.colors;
        for fill in [colors.control, colors.accent, colors.selected_disabled] {
            assert!(canvas.fill_colors().contains(&fill), "{fill:?}");
        }
        assert_eq!(buttons.clickable_ids().len(), 3);
        assert!(canvas.texts().contains(&strings.take_color));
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
    fn gallery_update_sets_gain_of_a_band() {
        let mut gallery = Gallery::default();

        update(&mut gallery, GalleryMsg::SetGain(1, -15));
        update(&mut gallery, GalleryMsg::SetGain(9, 15));

        assert_eq!(gallery.gains, [60, -15, 0, -20, -45]);
    }

    #[test]
    fn gallery_update_toggles_switch() {
        let mut gallery = Gallery::default();

        update(&mut gallery, GalleryMsg::ToggleSwitch);

        assert!(gallery.switch);
    }

    #[test]
    fn gallery_menu_shows_its_items_then_the_question_and_closes_with_a_choice() {
        let theme = Theme::dark();
        let texts = |gallery: &Gallery| {
            let mut canvas = RecordingCanvas::new();
            let mut root = view(gallery, Language::English.strings());
            // High enough to have the button in view.
            root.layout(Rect::new(0.0, 0.0, 1100.0, 6000.0), &mut canvas, &theme);
            root.paint_popup(&mut canvas, &theme, &Interaction::default());
            canvas.texts().join(", ")
        };
        let mut gallery = Gallery::default();
        assert_eq!(
            texts(&gallery),
            "Profile 1, Profile 2, Profile 3, 3 of 3, Add profile, Delete profile 2"
        );

        update(&mut gallery, GalleryMsg::ShowMenu(GalleryMenu::Question));
        let question = (Language::English.strings().ask_delete_profile)("2");
        assert_eq!(texts(&gallery), format!("{question}, Cancel, Delete"));

        update(&mut gallery, GalleryMsg::SelectProfile(2));
        assert_eq!((gallery.profile, gallery.menu), (2, GalleryMenu::Closed));
        assert_eq!(texts(&gallery), "");
    }

    #[test]
    fn gallery_question_that_enter_opens_has_the_focus_on_cancel() {
        let mut text = RecordingCanvas::new();
        let view = |gallery: &Gallery| view(gallery, Language::English.strings());
        let update = |gallery: &mut Gallery, msg| {
            if let Msg::Gallery(msg) = msg {
                update(gallery, msg);
            }
        };
        let mut program = Program::new(Gallery::default(), update, view, Theme::dark());
        // High enough to have the button in view.
        program.resize(Size::new(1100.0, 6000.0), &mut text);

        for key in [Key::Down, Key::End, Key::Activate] {
            program.handle(InputEvent::Key(key), &mut text);
        }

        assert_eq!(program.model().menu, GalleryMenu::Question);
        let mut canvas = RecordingCanvas::new();
        program.paint(&mut canvas);
        let place_of = |wanted| {
            let mut calls = canvas.calls().iter().rev();
            calls.find_map(|call| match call {
                DrawCall::Text { text, rect, .. } if text == wanted => Some(*rect),
                _ => None,
            })
        };
        let Some(DrawCall::StrokeRect { rect: ring, .. }) = canvas.calls().last() else {
            panic!("the ring comes last");
        };
        let strings = Language::English.strings();
        assert!(ring.contains(place_of(strings.cancel).unwrap().center()));
        assert!(!ring.contains(place_of(strings.delete).unwrap().center()));
    }

    #[test]
    fn gallery_update_selects_swatch() {
        let mut gallery = Gallery::default();

        update(&mut gallery, GalleryMsg::SelectSwatch(1));

        assert_eq!(gallery.swatch, 1);
    }

    #[test]
    fn gallery_update_picks_color() {
        let mut gallery = Gallery::default();
        let color = Hsv::new(30, 40, 50);

        update(&mut gallery, GalleryMsg::PickColor(color));

        assert_eq!(gallery.picked, color);
    }

    #[test]
    fn gallery_update_selects_level() {
        let mut gallery = Gallery::default();

        update(&mut gallery, GalleryMsg::SelectLevel(4));
        update(&mut gallery, GalleryMsg::SelectLevel(LEVELS));

        assert_eq!(gallery.level, 4);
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
            "Superlight 2",
            "(2)",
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

    /// Asserts that `element` and everything in it end left of `right`.
    fn assert_ends_before(element: &Element<Msg>, right: f32) {
        let rect = element.rect();
        assert!(rect.right() <= right, "{rect:?} ends after {right}");
        for child in element.children() {
            assert_ends_before(child, right);
        }
    }

    #[test]
    fn gallery_status_and_button_cards_hold_their_content_at_minimum_width() {
        let theme = Theme::dark();
        let width = WINDOW_MIN_SIZE.width - 2.0 * theme.spacing.get(Space::Xxl);
        for language in Language::ALL {
            let mut canvas = RecordingCanvas::new();
            let mut row = status_and_buttons(language.strings());

            row.layout(Rect::new(0.0, 0.0, width, 300.0), &mut canvas, &theme);

            for card in row.children() {
                assert_ends_before(card, card.rect().right());
            }
        }
    }
}
