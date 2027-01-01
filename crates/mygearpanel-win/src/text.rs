//! Text with DirectWrite: font selection, measuring and a cache of formats and
//! laid out texts.

use std::collections::HashMap;

use mygearpanel_ui::canvas::{FontFamily, FontWeight, TextAlign, TextStyle};
use mygearpanel_ui::theme::Fonts;
use mygearpanel_ui::{Size, TextMeasure};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection,
    IDWriteInlineObject, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::core::{BOOL, HSTRING, w};

use crate::Error;

/// Largest width or height handed to DirectWrite; it rejects infinity.
const MAX_EXTENT: f32 = 100_000.0;

/// How many laid out texts are kept: more than the fullest page paints. Each
/// takes about 19 KB.
const MAX_LAYOUTS: usize = 300;

/// How many sizes of texts are kept; they are small.
const MAX_SIZES: usize = 1000;

/// Which font family a format uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Family {
    /// The text font that the style names, see [`FontFamily`].
    Text,
    /// The icon font.
    Icon,
}

/// The DirectWrite factory, the chosen font families, and the text formats
/// and layouts created so far.
pub(crate) struct TextSystem {
    factory: IDWriteFactory,
    text_family: HSTRING,
    display_family: HSTRING,
    icon_family: HSTRING,
    formats: HashMap<FormatKey, IDWriteTextFormat>,
    signs: HashMap<FormatKey, IDWriteInlineObject>,
    /// Laying a text out costs more than painting it, and the next picture of
    /// something that moves has the same texts.
    layouts: HashMap<LayoutKey, IDWriteTextLayout>,
    /// The sizes of measured texts, without their layouts.
    sizes: HashMap<LayoutKey, Size>,
    keeps_layouts: bool,
}

impl TextSystem {
    /// Creates the factory and picks the first installed family of each
    /// list in `fonts`.
    pub(crate) fn new(fonts: &Fonts) -> Result<Self, Error> {
        // SAFETY: plain factory creation; the result is a reference-counted
        // COM pointer owned by `factory`.
        let factory: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let mut collection = None;
        // SAFETY: `collection` is a valid place for the out pointer.
        unsafe { factory.GetSystemFontCollection(&raw mut collection, false)? };
        let text_family = first_installed(collection.as_ref(), fonts.text);
        let display_family = first_installed(collection.as_ref(), fonts.display);
        let icon_family = first_installed(collection.as_ref(), fonts.icon);
        Ok(Self {
            factory,
            text_family,
            display_family,
            icon_family,
            formats: HashMap::new(),
            signs: HashMap::new(),
            layouts: HashMap::new(),
            sizes: HashMap::new(),
            keeps_layouts: true,
        })
    }

    /// Keeps laid out texts from now on (the default), or drops them and keeps
    /// no more, for a window that is not on the screen.
    pub(crate) fn keep_layouts(&mut self, keeps: bool) {
        self.keeps_layouts = keeps;
        if !keeps {
            self.layouts = HashMap::new();
            self.sizes = HashMap::new();
        }
    }

    /// Returns a layout of `text` in `style`, `max_width` wide and
    /// `max_height` high, centred vertically. With `is_trimmed` it is a single
    /// line that ends with an ellipsis where it does not fit.
    pub(crate) fn layout(
        &mut self,
        text: &str,
        family: Family,
        style: &TextStyle,
        (max_width, max_height): (f32, f32),
        is_trimmed: bool,
    ) -> Result<IDWriteTextLayout, Error> {
        let key = LayoutKey::new(text, family, style, (max_width, max_height), is_trimmed);
        if let Some(layout) = self.layouts.get(&key) {
            return Ok(layout.clone());
        }
        let layout = self.new_layout(text, family, style, (max_width, max_height))?;
        if style.is_underlined {
            let whole = DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: u32::MAX,
            };
            // SAFETY: the layout is a live COM object; a range may reach past the text.
            unsafe { layout.SetUnderline(true, whole)? };
        }
        if is_trimmed {
            self.trim_to_one_line(&layout, family, style);
        }
        if self.keeps_layouts {
            if self.layouts.len() >= MAX_LAYOUTS {
                self.layouts.clear();
            }
            self.layouts.insert(key, layout.clone());
        }
        Ok(layout)
    }

    fn new_layout(
        &mut self,
        text: &str,
        family: Family,
        style: &TextStyle,
        (max_width, max_height): (f32, f32),
    ) -> Result<IDWriteTextLayout, Error> {
        let format = self.format(family, style)?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: `wide` and `format` are valid for the duration of the call;
        // the layout copies the text.
        let layout = unsafe {
            self.factory.CreateTextLayout(
                &wide,
                &format,
                max_width.clamp(0.0, MAX_EXTENT),
                max_height.clamp(0.0, MAX_EXTENT),
            )?
        };
        Ok(layout)
    }

    /// Makes `layout` (made with `family` and `style`) a single line that
    /// ends with an ellipsis where the text does not fit its width.
    ///
    /// If DirectWrite refuses any step, the layout stays as it is: the text
    /// is then drawn wrapped instead of cut off.
    fn trim_to_one_line(&mut self, layout: &IDWriteTextLayout, family: Family, style: &TextStyle) {
        let Ok(sign) = self.ellipsis_sign(family, style) else {
            return;
        };
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            ..DWRITE_TRIMMING::default()
        };
        // SAFETY: `trimming` outlives the call; the layout and sign are live.
        if unsafe { layout.SetTrimming(&raw const trimming, &sign) }.is_err() {
            return;
        }
        // SAFETY: the layout is a live COM object. A failure leaves the text
        // wrapping, which is the fallback described above.
        let _ = unsafe { layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP) };
    }

    /// Returns the ellipsis for `family` and `style`, creating it once.
    fn ellipsis_sign(
        &mut self,
        family: Family,
        style: &TextStyle,
    ) -> Result<IDWriteInlineObject, Error> {
        let key = FormatKey::new(family, style);
        if let Some(sign) = self.signs.get(&key) {
            return Ok(sign.clone());
        }
        let format = self.format(family, style)?;
        // SAFETY: the format is a live COM object.
        let sign = unsafe { self.factory.CreateEllipsisTrimmingSign(&format)? };
        self.signs.insert(key, sign.clone());
        Ok(sign)
    }

    /// Returns the format for `family` and `style`, creating it once.
    fn format(&mut self, family: Family, style: &TextStyle) -> Result<IDWriteTextFormat, Error> {
        let key = FormatKey::new(family, style);
        if let Some(format) = self.formats.get(&key) {
            return Ok(format.clone());
        }
        let name = match (family, style.family) {
            (Family::Text, FontFamily::Text) => &self.text_family,
            (Family::Text, FontFamily::Display) => &self.display_family,
            (Family::Icon, _) => &self.icon_family,
        };
        // SAFETY: the name and locale are valid wide strings that outlive
        // the call; no font collection means the system collection.
        let format = unsafe {
            self.factory.CreateTextFormat(
                name,
                None,
                font_weight(style.weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                w!("en-us"),
            )?
        };
        // SAFETY: setting a valid enum value on a format we own.
        unsafe { format.SetTextAlignment(text_alignment(style.align))? };
        // SAFETY: as above.
        unsafe { format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)? };
        self.formats.insert(key, format.clone());
        Ok(format)
    }
}

impl TextMeasure for TextSystem {
    fn measure_text(&mut self, text: &str, style: &TextStyle, max_width: f32) -> Size {
        let place = (max_width, MAX_EXTENT);
        let key = LayoutKey::new(text, Family::Text, style, place, false);
        if let Some(size) = self.sizes.get(&key) {
            return *size;
        }
        // Measuring cannot report errors; a failure measures as empty, and
        // the same failure shows up (and is skipped) when drawing.
        let Ok(layout) = self.new_layout(text, Family::Text, style, place) else {
            return Size::ZERO;
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: `metrics` is a valid place for the result.
        if unsafe { layout.GetMetrics(&raw mut metrics) }.is_err() {
            return Size::ZERO;
        }
        let size = Size::new(metrics.width.ceil(), metrics.height.ceil());
        if self.keeps_layouts {
            if self.sizes.len() >= MAX_SIZES {
                self.sizes.clear();
            }
            self.sizes.insert(key, size);
        }
        size
    }
}

/// Key of the layout cache: everything a layout depends on. The color is not
/// part of a layout.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LayoutKey {
    text: String,
    format: FormatKey,
    size_bits: (u32, u32),
    is_trimmed: bool,
    is_underlined: bool,
}

impl LayoutKey {
    fn new(
        text: &str,
        family: Family,
        style: &TextStyle,
        (width, height): (f32, f32),
        is_trimmed: bool,
    ) -> Self {
        Self {
            text: text.to_owned(),
            format: FormatKey::new(family, style),
            size_bits: (width.to_bits(), height.to_bits()),
            is_trimmed,
            is_underlined: style.is_underlined,
        }
    }
}

/// Key of the format cache. The size is stored as bits because `f32` is
/// not `Eq`; equal sizes have equal bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct FormatKey {
    family: Family,
    text_family: FontFamily,
    size_bits: u32,
    weight: FontWeight,
    align: TextAlign,
}

impl FormatKey {
    fn new(family: Family, style: &TextStyle) -> Self {
        Self {
            family,
            text_family: style.family,
            size_bits: style.size.to_bits(),
            weight: style.weight,
            align: style.align,
        }
    }
}

/// Returns the first family of `names` that is installed, or the last one
/// (the most widely available) if none is found.
fn first_installed(collection: Option<&IDWriteFontCollection>, names: &[&str]) -> HSTRING {
    let installed = names.iter().find(|name| {
        let Some(collection) = collection else {
            return false;
        };
        let mut index = 0;
        let mut exists = BOOL(0);
        // SAFETY: the name is a valid wide string and both out pointers are
        // valid places for the results.
        let found = unsafe {
            collection.FindFamilyName(&HSTRING::from(**name), &raw mut index, &raw mut exists)
        };
        found.is_ok() && exists.as_bool()
    });
    HSTRING::from(installed.or(names.last()).copied().unwrap_or_default())
}

fn font_weight(weight: FontWeight) -> DWRITE_FONT_WEIGHT {
    match weight {
        FontWeight::Regular => DWRITE_FONT_WEIGHT_REGULAR,
        FontWeight::Semibold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
    }
}

fn text_alignment(align: TextAlign) -> DWRITE_TEXT_ALIGNMENT {
    match align {
        TextAlign::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
        TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
        TextAlign::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{
        DeviceKind, KeyboardLayout, KeyboardPart, PartKind, PartLabel, PartName, Place,
    };
    use mygearpanel_corsair::K100_LAYOUT;
    use mygearpanel_i18n::{Language, Strings};
    use mygearpanel_sonix::ALU104_LAYOUT;
    use mygearpanel_steelseries::APEX_PRO_LAYOUT;
    use mygearpanel_ui::theme::{Glyph, TextRole};
    use mygearpanel_ui::widget::Banner;
    use mygearpanel_ui::widget::{
        Badge, Button, CALLOUT_ROOM, ChoiceButton, Choices, EDGE_LIGHTS_BODY_MARGIN, HelpButton,
        Icon, KEYS_BODY_MARGIN, Label, MapPart, Menu, NumberField, PageHead, PartMap, Slider, Tabs,
    };
    use mygearpanel_ui::{Element, Length, Rect, Size, Space, Theme};

    use super::*;

    #[test]
    fn layout_is_made_once_for_the_same_text_and_place() {
        let theme = Theme::dark();
        let style = theme.text_style(TextRole::Body);
        let mut text = TextSystem::new(&theme.fonts).unwrap();
        let mut layout = |name, width, is_trimmed| {
            let size = (width, 20.0);
            text.layout(name, Family::Text, &style, size, is_trimmed)
                .unwrap()
        };

        let first = layout("Esc", 40.0, false);

        assert_eq!(layout("Esc", 40.0, false), first);
        assert_ne!(layout("F1", 40.0, false), first);
        assert_ne!(layout("Esc", 41.0, false), first);
        assert_ne!(layout("Esc", 40.0, true), first);
    }

    #[test]
    fn layouts_are_not_kept_for_a_hidden_window() {
        let theme = Theme::dark();
        let style = theme.text_style(TextRole::Body);
        let mut text = TextSystem::new(&theme.fonts).unwrap();
        let mut kept = |keeps| {
            text.keep_layouts(keeps);
            let size = text.measure_text("Esc", &style, 100.0);
            assert_eq!(text.measure_text("Esc", &style, 100.0), size);
            let place = (100.0, 20.0);
            text.layout("Esc", Family::Text, &style, place, true)
                .unwrap();
            (text.layouts.len(), text.sizes.len())
        };

        assert_eq!(kept(true), (1, 1));
        assert_eq!(kept(false), (0, 0));
        assert_eq!(kept(true), (1, 1));
    }

    #[test]
    fn layouts_do_not_pile_up() {
        let theme = Theme::dark();
        let style = theme.text_style(TextRole::Body);
        let mut text = TextSystem::new(&theme.fonts).unwrap();

        for number in 0..=MAX_SIZES {
            let name = number.to_string();
            text.measure_text(&name, &style, 100.0);
            text.layout(&name, Family::Text, &style, (100.0, 20.0), false)
                .unwrap();
        }

        assert!(text.layouts.len() <= MAX_LAYOUTS);
        assert!(text.sizes.len() <= MAX_SIZES);
    }

    #[test]
    fn layout_of_a_link_has_a_line_below_all_of_it() {
        let theme = Theme::dark();
        let mut text = TextSystem::new(&theme.fonts).unwrap();
        let mut is_underlined = |role| {
            let style = theme.text_style(role);
            let place = (100.0, 20.0);
            let layout = text.layout("Dismiss", Family::Text, &style, place, false);
            let layout = layout.unwrap();
            [0, 6].map(|position| {
                let mut has_line = BOOL(0);
                // SAFETY: `has_line` is a valid place for the result.
                unsafe { layout.GetUnderline(position, &raw mut has_line, None) }.unwrap();
                has_line.as_bool()
            })
        };

        // The same text in the same place is not taken for the other one.
        assert_eq!(is_underlined(TextRole::Body), [false; 2]);
        assert_eq!(is_underlined(TextRole::Link), [true; 2]);
        assert_eq!(is_underlined(TextRole::Body), [false; 2]);
    }

    /// Returns the short name of every model.
    fn short_names() -> Vec<&'static str> {
        let mut names: Vec<&str> = mygearpanel_logitech::MODELS
            .iter()
            .filter_map(|model| model.short_name)
            .collect();
        names.extend(mygearpanel_corsair::MODELS.iter().map(|it| it.short_name));
        names.extend(mygearpanel_sonix::MODELS.iter().map(|it| it.short_name));
        names.extend(
            mygearpanel_steelseries::MODELS
                .iter()
                .map(|it| it.short_name),
        );
        names.extend(
            mygearpanel_turtlebeach::MODELS
                .iter()
                .map(|it| it.short_name),
        );
        names
    }

    #[test]
    fn texts_of_the_bar_with_the_devices_fit_in_it_in_every_language() {
        // An item keeps this free on each side, within the margins of the bar.
        const ITEM_PADDING: f32 = 2.0;

        let mut theme = Theme::dark();
        let margins = 2.0 * (theme.spacing.xs + ITEM_PADDING);
        let room = theme.metrics.sidebar_width - margins;
        // The text and how many signs stand beside it.
        let mut texts: Vec<(String, u8)> = short_names()
            .into_iter()
            .map(|name| (name.to_owned(), 0))
            .collect();
        // The IDs stand there until the state is known. A muted microphone has a sign
        // after each state of a connected headset, a battery one before its level and
        // before "Error" too.
        texts.extend([("046d:c547".to_owned(), 0), ("15%".to_owned(), 2)]);
        texts.push(("100%".to_owned(), 2));
        for language in Language::ALL {
            let strings = language.strings();
            let alone = [
                strings.desk,
                strings.settings,
                strings.mouse,
                strings.keyboard,
                strings.headset,
                strings.bar_in_use,
                strings.bar_restarting,
                strings.bar_offline,
            ];
            let with_sign = [
                strings.bar_wireless,
                strings.connection_cable,
                strings.connection_bluetooth,
            ];
            texts.extend(alone.map(|text| (text.to_owned(), 0)));
            texts.extend(with_sign.map(|text| (text.to_owned(), 1)));
            texts.push((strings.bar_error.to_owned(), 2));
        }
        let sign = theme.metrics.icon_size_small + theme.spacing.xs;

        // Windows 10 has only the second family.
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let style = theme.text_style(TextRole::Caption);
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            for (text, signs) in &texts {
                let size = system.measure_text(text, &style, f32::INFINITY);
                let width = size.width + f32::from(*signs) * sign;
                assert!(width <= room, "{text}, {signs} signs, {family:?}: {width}");
            }
        }
    }

    #[test]
    fn callouts_fit_into_their_104() {
        let mut theme = Theme::dark();
        let room = CALLOUT_ROOM - theme.spacing.l;
        assert_eq!(room, 104.0);
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            for strings in Language::ALL.map(Language::strings) {
                let names = [strings.main_buttons_short, strings.wheel_bhop];
                let values = [
                    strings.switches_hybrid,
                    strings.switches_optical_short,
                    strings.snap_tap_off,
                    "1000 ms",
                ];
                let names = names.map(|text| (text, TextRole::Caption)).into_iter();
                let values = values.map(|text| (text, TextRole::SectionTitle));
                for (text, role) in names.chain(values) {
                    let style = theme.text_style(role);
                    let width = system.measure_text(text, &style, f32::INFINITY).width;
                    assert!(width > 0.0 && width <= room, "{text}, {family:?}: {width}");
                }
            }
        }
    }

    #[test]
    fn rows_of_a_headset_fit_between_its_cups() {
        // The smallest window leaves this much between them.
        const ROOM: f32 = 134.0;
        let mut theme = Theme::dark();
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            for strings in Language::ALL.map(Language::strings) {
                let names = [
                    strings.noise_cancellation,
                    strings.equalizer_short,
                    strings.volume_limiter,
                    strings.wheel,
                    strings.button,
                    strings.microphone,
                ];
                let values = [
                    "100%",
                    strings.mute_led_off,
                    strings.snap_tap_on,
                    strings.snap_tap_off,
                    strings.mic_muted,
                    strings.preset_signature,
                    strings.preset_bass_and_treble,
                    strings.mic_monitoring_short,
                    strings.wheel_game_chat,
                    strings.wheel_treble,
                    strings.noise_gate_short,
                    strings.equalizer_short,
                    strings.noise_cancellation,
                ];
                let names = names.map(|text| (text, TextRole::Caption)).into_iter();
                let values = values.map(|text| (text, TextRole::SectionTitle));
                for (text, role) in names.chain(values) {
                    let style = theme.text_style(role);
                    let width = system.measure_text(text, &style, f32::INFINITY).width;
                    assert!(width > 0.0 && width <= ROOM, "{text}, {family:?}: {width}");
                }
            }
        }
    }

    /// Returns the whole name of every model.
    fn whole_names() -> Vec<&'static str> {
        let mut names: Vec<&str> = mygearpanel_logitech::MODELS
            .iter()
            .map(|model| model.name)
            .collect();
        names.extend(mygearpanel_corsair::MODELS.iter().map(|it| it.name));
        names.extend(mygearpanel_sonix::MODELS.iter().map(|it| it.name));
        names.extend(mygearpanel_steelseries::MODELS.iter().map(|it| it.name));
        names.extend(mygearpanel_turtlebeach::MODELS.iter().map(|it| it.name));
        names
    }

    #[test]
    fn head_of_the_page_shows_every_name_and_state_whole_in_the_smallest_window() {
        const WINDOW: f32 = 880.0;

        let mut theme = Theme::dark();
        let page = WINDOW - theme.metrics.sidebar_width - 2.0 * theme.spacing.xxl;
        for family in [theme.fonts.display, &["Segoe UI"]] {
            theme.fonts.display = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            let pairs = |name| Language::ALL.map(|language| (name, language));
            for (name, language) in whole_names().into_iter().flat_map(pairs) {
                let strings = language.strings();
                let head = || PageHead::<()>::new(name).number(2);
                let last = (strings.battery_last)(100);
                let mut heads: Vec<_> = [strings.in_use, strings.not_connected, strings.restarting]
                    .into_iter()
                    .map(|why| head().state(format!("{why} · {last}")))
                    .collect();
                heads.push(
                    head()
                        .badge(Badge::warning((strings.low_battery_badge)(100)))
                        .badge(Badge::quiet(Glyph::MIC_OFF, strings.mic_muted)),
                );
                // Keyboards, which can have profiles at the end, have a test of their own below.
                for head in heads {
                    let endless = Size::new(f32::INFINITY, f32::INFINITY);
                    let head = Element::from(head.end(undo_button()));
                    let width = head.measure(endless, &mut system, &theme).width;
                    assert!(
                        width > 0.0 && width <= page,
                        "{name}, {language:?}: {width}"
                    );
                }
            }
        }
    }

    /// Returns the whole name of every model of a keyboard.
    fn keyboard_names() -> Vec<&'static str> {
        let corsair = mygearpanel_corsair::MODELS.iter();
        let sonix = mygearpanel_sonix::MODELS.iter();
        let steelseries = mygearpanel_steelseries::MODELS.iter();
        corsair
            .map(|it| (it.kind, it.name))
            .chain(sonix.map(|it| (it.kind, it.name)))
            .chain(steelseries.map(|it| (it.kind, it.name)))
            .filter_map(|(kind, name)| (kind == DeviceKind::Keyboard).then_some(name))
            .collect()
    }

    /// Returns the button for the step back to an old value, or its place, as `undo_button` in
    /// `device_page.rs` of the app makes it.
    fn undo_button() -> Element<()> {
        Button::square(Glyph::UNDO).into()
    }

    /// Returns what stands at the end of the head of a keyboard with `count` profiles, made
    /// of the same widgets as `view` in `profile_menu.rs` of the app: up to three (its
    /// `MOST_JOINED`) are joined beside "…", more are one button.
    fn profiles_control(count: usize, strings: &Strings) -> Element<()> {
        if count > 3 {
            let name = (strings.profile_named)(&count.to_string());
            let button = Button::secondary(name).chevron();
            return Menu::new(button, false, ()).into();
        }
        let options = (1..=count).map(|number| (number.to_string(), ()));
        let row = vec![
            Label::new(strings.profile).role(TextRole::Muted).into(),
            Choices::new(options, 0).into(),
            Menu::new(Button::square(Glyph::MORE), false, ()).into(),
        ];
        Element::row(row).spacing(Space::S)
    }

    #[test]
    fn head_of_a_keyboard_shows_its_name_and_state_whole_beside_its_profiles() {
        const WINDOW: f32 = 880.0;

        let mut theme = Theme::dark();
        let page = WINDOW - theme.metrics.sidebar_width - 2.0 * theme.spacing.xxl;
        for family in [theme.fonts.display, &["Segoe UI"]] {
            theme.fonts.display = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            let pairs = |name| Language::ALL.map(|language| (name, language));
            for (name, language) in keyboard_names().into_iter().flat_map(pairs) {
                let strings = language.strings();
                let head = || PageHead::<()>::new(name).number(2);
                let last = (strings.battery_last)(100);
                let low = Badge::warning((strings.low_battery_badge)(100));
                for count in [3, 5] {
                    let states = [strings.not_connected, strings.restarting];
                    let mut heads: Vec<_> = states
                        .into_iter()
                        .map(|why| head().state(format!("{why} · {last}")))
                        .collect();
                    heads.push(head().badge(low.clone()));
                    for head in heads {
                        let endless = Size::new(f32::INFINITY, f32::INFINITY);
                        let head = Element::from(head.end(profiles_control(count, strings)));
                        let width = head.measure(endless, &mut system, &theme).width;
                        assert!(
                            width > 0.0 && width <= page,
                            "{name}, {language:?}, {count} profiles: {width} in {page}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn head_of_a_silent_device_has_room_for_what_helps_in_the_smallest_window() {
        const WINDOW: f32 = 880.0;

        let mut theme = Theme::dark();
        let page = WINDOW - theme.metrics.sidebar_width - 2.0 * theme.spacing.xxl;
        for family in [theme.fonts.display, &["Segoe UI"]] {
            theme.fonts.display = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            for language in Language::ALL {
                let strings = language.strings();
                let mut assert_fits = |name: &str, helps: &str, count: usize| {
                    // The shortest form but one: only the level of the battery gives way.
                    let state = format!("{} · {helps}", strings.not_answering);
                    let head = PageHead::new(name).number(2).state(state);
                    let mut head = head.help("", "", false, ());
                    head = head.end(if count > 0 {
                        profiles_control(count, strings)
                    } else {
                        undo_button()
                    });
                    let endless = Size::new(f32::INFINITY, f32::INFINITY);
                    let width = Element::from(head)
                        .measure(endless, &mut system, &theme)
                        .width;
                    assert!(
                        width <= page,
                        "{name}, {language:?}, {count}: {width} in {page}"
                    );
                };
                for name in keyboard_names() {
                    for count in [0, 3, 5] {
                        assert_fits(name, strings.press_any_key, count);
                    }
                }
                for name in whole_names() {
                    assert_fits(name, strings.switch_on_headset, 0);
                    assert_fits(name, strings.move_mouse, 0);
                }
            }
        }
    }

    /// Returns the sets of five tabs a page can have, each with the narrowest options it
    /// can stand above: those of a keyboard that stores pairs, of one without a display, of
    /// a headset and of a mouse. The last two have tall drawings, beside which the options
    /// are narrow.
    fn five_tabs(strings: &Strings, theme: &Theme) -> [([&'static str; 5], f32); 4] {
        let s = strings;
        let keyboard = theme.metrics.options_width;
        let narrow = theme.metrics.options_width_narrow;
        [
            (
                [s.lighting, s.keys, s.snap_tap, s.display, s.device],
                keyboard,
            ),
            (
                [s.lighting, s.keys, s.snap_tap, s.battery, s.device],
                keyboard,
            ),
            (
                [s.sound, s.microphone, s.controls, s.battery, s.device],
                narrow,
            ),
            (
                [s.sensor, s.buttons, s.lighting, s.battery, s.device],
                narrow,
            ),
        ]
    }

    #[test]
    fn five_glued_tabs_fit_into_the_narrowest_options_of_their_device() {
        let mut theme = Theme::dark();
        // Also with the font of Windows 10, which is wider in places.
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            for language in Language::ALL {
                for (names, options) in five_tabs(language.strings(), &theme) {
                    // The tabs begin `spacing.m` from the left of the options.
                    let room = options - theme.spacing.m;
                    let tabs = names.map(|name| (name.to_owned(), ()));
                    let tabs = Element::from(Tabs::new(tabs, 0));
                    let endless = Size::new(f32::INFINITY, f32::INFINITY);

                    let size = tabs.measure(endless, &mut system, &theme);

                    assert!(size.width <= room, "{names:?}: {} in {room}", size.width);
                    assert_eq!(size.height, theme.metrics.tab_height);
                }
            }
        }
    }

    #[test]
    fn names_of_the_kinds_of_work_fit_on_their_tiles() {
        let mut theme = Theme::dark();
        let spacing = theme.spacing;
        // Four side by side in the narrowest panel, and eight from their least width on.
        let narrowest = theme.metrics.options_width_narrow - 2.0 * spacing.xl;
        let tile = ((narrowest - 3.0 * spacing.s) / 4.0).min(theme.metrics.kind_tile_width);
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            // As the name of the chosen tile.
            let style = TextStyle {
                weight: FontWeight::Semibold,
                ..theme.text_style(TextRole::Caption)
            };
            for language in Language::ALL {
                let strings = language.strings();
                for name in [
                    strings.key_default,
                    strings.key_or_shortcut,
                    strings.key_macro,
                    strings.key_media,
                    strings.key_mouse,
                    strings.key_keyboard,
                    strings.wheel_nothing,
                ] {
                    let width = system.measure_text(name, &style, f32::INFINITY).width;
                    let needed = width + 2.0 * spacing.xs;
                    assert!(needed <= tile, "{name}: {needed} in {tile}");
                }
            }
        }
    }

    #[test]
    fn names_of_what_fills_the_keys_fit_on_their_tiles() {
        let mut theme = Theme::dark();
        let spacing = theme.spacing;
        let tile = theme.metrics.blend_tile_width;
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            // As the name of the chosen tile.
            let style = TextStyle {
                weight: FontWeight::Semibold,
                ..theme.text_style(TextRole::Caption)
            };
            for language in Language::ALL {
                let strings = language.strings();
                for name in [
                    strings.stored_one_color,
                    strings.theme_sunset,
                    strings.theme_ocean,
                    strings.theme_forest,
                    strings.theme_lava,
                    strings.theme_neon,
                    strings.theme_own,
                ] {
                    let width = system.measure_text(name, &style, f32::INFINITY).width;
                    let needed = width + 2.0 * spacing.xs;
                    assert!(needed <= tile, "{name}: {needed} in {tile}");
                }
            }
        }
        // Four in a row beside the drawing, also in the smallest window.
        for room in [452.0, 512.0] {
            assert!((room - 3.0 * spacing.s) / 4.0 >= tile, "{tile} in {room}");
        }
    }

    /// The room for the options of a keyboard in the smallest window, and the other widths
    /// inside them beside the drawing and below it.
    const OPTIONS_WIDTHS: [f32; 4] = [452.0, 512.0, 640.0, 744.0];

    #[test]
    fn groups_of_keys_and_their_end_take_one_line_at_744_and_two_below() {
        let theme = Theme::dark();
        let mut text = TextSystem::new(&theme.fonts).unwrap();
        let (side, gap) = (theme.metrics.control_height, theme.spacing.xs);
        for language in Language::ALL {
            let strings = language.strings();
            let groups = [
                "WASD",
                strings.group_letters,
                strings.group_arrows,
                strings.group_function_keys,
                strings.group_digits,
                strings.g_keys,
                strings.group_edge,
            ];
            let mut row: Vec<Element<()>> = groups
                .into_iter()
                .map(|name| ChoiceButton::new(name, false).into())
                .collect();
            // What is picked, and the button that takes back a color.
            let square: Element<()> = Button::square(Glyph::UNDO).into();
            let end = square.width_from_theme(|theme| {
                let square = theme.metrics.control_height;
                theme.metrics.pick_button_width + theme.spacing.s + square
            });
            row.push(end);
            let row = Element::wrapping_row(row).spacing(Space::Xs);
            for width in OPTIONS_WIDTHS {
                let room = Size::new(width, f32::INFINITY);
                let height = row.measure(room, &mut text, &theme).height;
                let lines = if width < 744.0 { 2.0 } else { 1.0 };
                let expected = lines * side + (lines - 1.0) * gap;
                assert!(
                    (height - expected).abs() < 0.5,
                    "{language:?}, {width}: {height}"
                );
            }
        }
    }

    #[test]
    fn what_is_picked_fits_in_the_room_at_the_end_of_the_groups() {
        let theme = Theme::dark();
        let mut text = TextSystem::new(&theme.fonts).unwrap();
        let room = theme.metrics.pick_button_width;
        let size = Size::new(f32::INFINITY, f32::INFINITY);
        for language in Language::ALL {
            let strings = language.strings();
            for count in [1, 88, 999] {
                let button: Element<()> = Button::secondary((strings.parts_selected)(count)).into();
                // Its text is in the middle of the room, which leaves less beside it than a
                // button has by itself.
                let width = button.measure(size, &mut text, &theme).width;
                let needed = width - 2.0 * (theme.metrics.control_padding - theme.spacing.s);
                assert!(needed <= room, "{language:?}, {count}: {needed}");
            }
            for note in [strings.whole_keyboard, strings.several_colors] {
                let label: Element<()> = Label::new(note).role(TextRole::Muted).into();
                let width = label.measure(size, &mut text, &theme).width;
                assert!(width <= room, "{note}: {width}");
            }
        }
    }

    #[test]
    fn brightness_beside_the_views_has_a_slider_of_96_in_the_smallest_window() {
        let theme = Theme::dark();
        let mut text = TextSystem::new(&theme.fonts).unwrap();
        for language in Language::ALL {
            let strings = language.strings();
            let views = [strings.effect_colors, strings.effect, strings.indicators];
            let views = views.map(|name| (name.to_owned(), ()));
            // As `short_percent_slider` and `brightness_element` of the app build it.
            let field = NumberField::new(100).digits(3);
            let slider = Slider::new(50, 101, |_| ())
                .at_most(|theme| theme.metrics.head_slider_width)
                .with_field(field, |_| 100);
            let sun = Icon::new(Glyph::BRIGHTER);
            let brightness = Element::row(vec![sun.into(), slider])
                .spacing(Space::S)
                .width(Length::Fill);
            let help = HelpButton::new("", false, ());
            let mut head =
                Element::row(vec![Choices::new(views, 0).into(), brightness, help.into()])
                    .spacing(Space::S);
            head.layout(Rect::new(0.0, 0.0, 452.0, 40.0), &mut text, &theme);
            // The wrapping row, its slider first.
            let slider = head.children()[1].children()[1].children()[0].rect();
            let field = head.children()[1].children()[1].children()[1].rect();
            assert!(slider.width >= 96.0, "{language:?}: {slider:?}");
            assert!(field.y < slider.bottom(), "{language:?}: one line");
        }
    }

    #[test]
    fn numbers_of_a_color_fit_beside_the_field() {
        let mut theme = Theme::dark();
        let column = theme.metrics.color_numbers_width;
        let size = Size::new(f32::INFINITY, f32::INFINITY);
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let mut text = TextSystem::new(&theme.fonts).unwrap();
            for language in Language::ALL {
                let strings = language.strings();
                for name in [strings.take_color, strings.take_color_hint] {
                    let button: Element<()> = ChoiceButton::new(name, true).into();
                    let width = button.measure(size, &mut text, &theme).width;
                    assert!(width <= column, "{name}: {width}");
                }
            }
            // Three in the column; a narrow field has less room beside its number.
            let field: Element<()> = NumberField::new(255).digits(3).into();
            let width = field.measure(size, &mut text, &theme).width;
            let needed = width - 2.0 * (theme.metrics.control_padding - theme.spacing.s);
            let place = (column - 2.0 * theme.spacing.s) / 3.0;
            assert!(needed <= place, "{needed} in {place}");
        }
    }

    #[test]
    fn notices_take_one_line_in_the_smallest_window_and_two_with_dismiss() {
        let mut theme = Theme::dark();
        // The window is 880 wide; beside the bar, inside the panel.
        let inside = 880.0 - theme.metrics.sidebar_width - 2.0 * theme.spacing.xl;
        // The panel of a mouse is narrower: it stands beside the drawing.
        let beside = theme.metrics.options_width_narrow - 2.0 * theme.spacing.xl;
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            let mut height = |banner: Banner<()>, width| {
                let banner = Element::from(banner.in_panel());
                let room = Size::new(width, f32::INFINITY);
                banner.measure(room, &mut system, &theme).height
            };
            let one_line = height(Banner::note("x"), inside);
            for language in Language::ALL {
                let strings = language.strings();
                for text in [
                    strings.not_connected_hint,
                    strings.connect_keyboard,
                    strings.keyboard_on_bluetooth,
                    strings.charging_not_told,
                ] {
                    assert_eq!(height(Banner::note(text), inside), one_line, "{text}");
                }
                let mut dismissed = |text| {
                    let banner = Banner::note(text).action(strings.dismiss, ());
                    height(banner, beside)
                };
                let two_lines = dismissed("x\nx");
                let text = strings.buttons_left_out;
                assert!(dismissed(text) <= two_lines, "{text}");
            }
        }
    }

    #[test]
    fn letters_and_arrows_fit_on_every_bar_of_a_pair() {
        let mut theme = Theme::dark();
        // Inside the tile and its picture, and the shortest time a key works with the gap
        // after its bar.
        let rows = theme.metrics.pair_tile_width - 4.0 * theme.spacing.xs;
        let (shortest, gap) = (0.15, 2.0);
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            let style = theme.text_style(TextRole::Caption);
            let mut width = |name| system.measure_text(name, &style, f32::INFINITY).width;
            for names in [["W", "S"], ["A", "D"], ["←", "→"], ["↑", "↓"]] {
                let [first, second] = names.map(&mut width);
                let time = rows - first.max(second) - theme.spacing.xs;
                let bar = shortest * time - gap;

                assert!(
                    first.max(second) <= bar,
                    "{names:?}: {first}, {second} on {bar}"
                );
            }
        }
    }

    #[test]
    fn hint_to_choose_a_key_fits_beside_its_button() {
        let mut theme = Theme::dark();
        // The narrowest options of a keyboard.
        let room = theme.metrics.options_width - 2.0 * theme.spacing.xl;
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            for language in Language::ALL {
                let strings = language.strings();
                for hint in [strings.choose_key_hint, strings.key_cannot_be_chosen] {
                    let line = vec![
                        Label::new(hint).into(),
                        Button::<()>::secondary(strings.cancel).into(),
                    ];
                    let line = Element::row(line).spacing(Space::M);
                    let endless = Size::new(f32::INFINITY, f32::INFINITY);

                    let width = line.measure(endless, &mut system, &theme).width;

                    assert!(width <= room, "{hint}: {width} in {room}");
                }
            }
        }
    }

    #[test]
    fn names_of_what_a_wheel_can_do_fit_on_their_tiles() {
        let mut theme = Theme::dark();
        let spacing = theme.spacing;
        // Four side by side in the narrowest panel, and seven from their least width on.
        let narrowest = theme.metrics.options_width_narrow - 2.0 * spacing.xl;
        let tile = ((narrowest - 3.0 * spacing.s) / 4.0).min(theme.metrics.wheel_tile_width);
        for family in [theme.fonts.text, &["Segoe UI"]] {
            theme.fonts.text = family;
            let mut system = TextSystem::new(&theme.fonts).unwrap();
            // As the name of the chosen tile.
            let style = TextStyle {
                weight: FontWeight::Semibold,
                ..theme.text_style(TextRole::Caption)
            };
            for language in Language::ALL {
                let strings = language.strings();
                for name in [
                    strings.lighting_brightness,
                    strings.wheel_volume,
                    strings.wheel_tracks,
                    strings.wheel_scroll,
                    strings.wheel_scroll_sideways,
                    strings.wheel_zoom,
                    strings.wheel_nothing,
                ] {
                    let width = system.measure_text(name, &style, f32::INFINITY).width;
                    let needed = width + 2.0 * spacing.xs;
                    assert!(needed <= tile, "{name}: {needed} in {tile}");
                }
            }
        }
    }

    /// Returns the theme with two families every Windows has and that differ
    /// in width, the display one behind a family that no machine has.
    fn two_families() -> Theme {
        let mut theme = Theme::dark();
        theme.fonts.text = &["Arial"];
        theme.fonts.display = &["No Such Family", "Consolas"];
        theme
    }

    /// Returns the name of the family `layout` is drawn with.
    fn family_name(layout: &IDWriteTextLayout) -> String {
        let mut length = 0;
        // SAFETY: `length` is a valid place for the result.
        unsafe { layout.GetFontFamilyNameLength(0, &raw mut length, None) }.unwrap();
        let mut name = vec![0; length as usize + 1];
        // SAFETY: the buffer has room for the name and its end.
        unsafe { layout.GetFontFamilyName(0, &mut name, None) }.unwrap();
        String::from_utf16_lossy(&name[..length as usize])
    }

    #[test]
    fn styles_that_differ_only_in_the_family_share_no_layout_and_no_size() {
        let theme = two_families();
        let body = theme.text_style(TextRole::Body);
        let display = TextStyle {
            family: FontFamily::Display,
            ..body
        };
        let mut text = TextSystem::new(&theme.fonts).unwrap();

        let widths = [body, display].map(|style| text.measure_text("iiii", &style, 500.0).width);
        let names = [body, display].map(|style| {
            let layout = text.layout("iiii", Family::Text, &style, (500.0, 20.0), false);
            family_name(&layout.unwrap())
        });

        assert!(widths[0] < widths[1], "{widths:?}");
        assert_eq!(names, ["Arial", "Consolas"]);
    }

    #[test]
    fn an_ellipsis_is_drawn_in_the_family_of_its_text() {
        let theme = two_families();
        let body = theme.text_style(TextRole::Body);
        let display = TextStyle {
            family: FontFamily::Display,
            ..body
        };
        let mut text = TextSystem::new(&theme.fonts).unwrap();

        let widths = [body, display].map(|style| {
            let place = (40.0, 20.0);
            let layout = text.layout("A long name", Family::Text, &style, place, true);
            let mut trimming = DWRITE_TRIMMING::default();
            let mut sign = None;
            // SAFETY: both are valid places for the results.
            unsafe {
                layout
                    .unwrap()
                    .GetTrimming(&raw mut trimming, &raw mut sign)
            }
            .unwrap();
            // SAFETY: the sign is a live COM object.
            let sign = unsafe { sign.unwrap().GetMetrics() }.unwrap();

            let ellipsis = text.measure_text("\u{2026}", &style, 500.0);
            assert_eq!(sign.width.ceil(), ellipsis.width, "{:?}", style.family);
            ellipsis.width
        });

        assert_ne!(widths[0], widths[1]);
    }

    fn rect_of(place: Place) -> Rect {
        let (x, y) = (f32::from(place.x), f32::from(place.y));
        Rect::new(x, y, f32::from(place.width), f32::from(place.height))
    }

    /// Returns `parts` as the app draws them for `layout`: on a body.
    fn map_of(layout: &KeyboardLayout, parts: Vec<MapPart>) -> PartMap {
        let has_edge_lights = layout.parts().any(|part| part.kind == PartKind::Edge);
        let margin = if has_edge_lights {
            EDGE_LIGHTS_BODY_MARGIN
        } else {
            KEYS_BODY_MARGIN
        };
        let size = Size::new(f32::from(layout.size.0), f32::from(layout.size.1));
        PartMap::new(size, parts).body(margin)
    }

    /// Returns the labels of `layout` that are not the full ones on a drawing `width`
    /// wide, with what stands on the key then.
    fn changed_labels(
        layout: &KeyboardLayout,
        width: f32,
        text: &mut TextSystem,
    ) -> Vec<(&'static str, Option<String>)> {
        let parts = layout.parts().map(|part| {
            let rect = rect_of(part.place);
            match part.label {
                PartLabel::Printed(label) => MapPart::new(rect, label).shorter(part.short),
                // The logo is the one named part that has its name on it.
                PartLabel::Named(PartName::Logo) => MapPart::strip(rect).named("Logo"),
                PartLabel::Named(_) => MapPart::strip(rect),
            }
        });
        let map = map_of(layout, parts.collect());
        let shown = map.labels(width, text, &Theme::dark());
        layout
            .parts()
            .zip(shown)
            .filter_map(|(part, shown)| {
                let PartLabel::Printed(label) = part.label else {
                    return None;
                };
                (!label.is_empty() && shown != Some(label))
                    .then(|| (label, shown.map(str::to_owned)))
            })
            .collect()
    }

    #[test]
    fn keys_of_every_drawing_show_the_longest_label_that_fits() {
        let theme = Theme::dark();
        let mut text = TextSystem::new(&theme.fonts).unwrap();
        let on = |label, shown: &str| (label, Some(shown.to_owned()));
        let narrow = [
            on("Home", "Hm"),
            on("PgUp", "PgU"),
            on("Num", "Nm"),
            on("PgDn", "PgD"),
        ];
        let middle = [on("Home", "Hom"), on("PgUp", "PgU"), on("PgDn", "PgD")];
        let cases: [(&KeyboardLayout, f32, Vec<_>); 9] = [
            (&K100_LAYOUT, 602.0, narrow.to_vec()),
            (
                &K100_LAYOUT,
                652.0,
                vec![on("Home", "Hom"), on("PgUp", "PgU"), on("PgDn", "PgD")],
            ),
            (&K100_LAYOUT, 1160.0, Vec::new()),
            (&ALU104_LAYOUT, 602.0, narrow.to_vec()),
            (&ALU104_LAYOUT, 652.0, middle.to_vec()),
            (&ALU104_LAYOUT, 1160.0, Vec::new()),
            (&APEX_PRO_LAYOUT, 602.0, narrow.to_vec()),
            (&APEX_PRO_LAYOUT, 652.0, middle.to_vec()),
            (&APEX_PRO_LAYOUT, 1160.0, Vec::new()),
        ];

        for (index, (layout, width, expected)) in cases.into_iter().enumerate() {
            let changed = changed_labels(layout, width, &mut text);

            assert_eq!(changed, expected, "case {index} at {width}");
        }
    }

    #[test]
    fn logo_and_screen_of_a_drawing_are_written_in_full_on_the_narrowest_page() {
        let theme = Theme::dark();
        let mut text = TextSystem::new(&theme.fonts).unwrap();
        let logo = K100_LAYOUT
            .parts()
            .find(|part| part.label == PartLabel::Named(PartName::Logo))
            .unwrap();
        let screen = APEX_PRO_LAYOUT.screen.unwrap();

        for (layout, place, label) in [
            (&K100_LAYOUT, logo.place, "Logo"),
            (&APEX_PRO_LAYOUT, screen, "OLED"),
        ] {
            let part = MapPart::new(rect_of(place), label);
            let map = map_of(layout, vec![part]);

            assert_eq!(map.labels(602.0, &mut text, &theme), [Some(label)]);
        }
    }

    /// A key can be remapped to any other one, and then has its label on it.
    #[test]
    fn every_key_that_can_be_typed_is_written_on_a_key_as_wide_as_a_letter() {
        let theme = Theme::dark();
        let mut text = TextSystem::new(&theme.fonts).unwrap();

        for layout in [&K100_LAYOUT, &ALU104_LAYOUT, &APEX_PRO_LAYOUT] {
            let labels = layout.parts().filter_map(|part| match part.label {
                PartLabel::Printed(label) if !label.is_empty() => Some(label),
                _ => None,
            });
            // The signs of the functions of a keyboard that are words; "Cmd" may have
            // the sign of a lock in its place.
            for label in labels.chain(["B1", "B2", "B3", "?"]) {
                let is_labelled = |part: &&KeyboardPart| part.label == PartLabel::Printed(label);
                let short = layout
                    .parts()
                    .find(is_labelled)
                    .map_or(&[][..], |it| it.short);
                let place = Place {
                    x: 500,
                    y: 500,
                    width: 100,
                    height: 100,
                };
                let part = MapPart::new(rect_of(place), label).shorter(short);
                let map = map_of(layout, vec![part]);

                let shown = map.labels(602.0, &mut text, &theme);

                assert!(shown[0].is_some(), "{label}");
            }
        }
    }

    #[test]
    fn shortest_labels_fit_the_narrowest_key() {
        let theme = Theme::dark();
        let mut text = TextSystem::new(&theme.fonts).unwrap();
        let mut style = theme.text_style(TextRole::Caption);
        style.size = theme.metrics.label_min_size;

        for label in [
            "Hm", "Nm", "PgU", "PgD", "Spc", "Ent", "Shf", "Ctl", "Bsp", "Cap",
        ] {
            let width = text.measure_text(label, &style, 1000.0).width;

            assert!(width <= 22.0, "{label}: {width}");
        }
    }
}
