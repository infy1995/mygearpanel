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
    use mygearpanel_core::DeviceKind;
    use mygearpanel_i18n::{Language, Strings};
    use mygearpanel_ui::theme::{Glyph, TextRole};
    use mygearpanel_ui::widget::{Badge, Button, Choices, Label, Menu, PageHead};
    use mygearpanel_ui::{Element, Space, Theme};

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
                strings.devices,
                strings.searching,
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
                // Heads without a control at the end; keyboards, which have their profiles
                // there, have a test of their own below.
                for head in heads {
                    let endless = Size::new(f32::INFINITY, f32::INFINITY);
                    let head = Element::from(head);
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
}
