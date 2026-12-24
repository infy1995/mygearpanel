//! Text with DirectWrite: font selection, measuring and a cache of formats.

use std::collections::HashMap;

use mygearpanel_ui::canvas::{FontWeight, TextAlign, TextStyle};
use mygearpanel_ui::theme::Fonts;
use mygearpanel_ui::{Size, TextMeasure};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_REGULAR,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection,
    IDWriteInlineObject, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::core::{BOOL, HSTRING, w};

use crate::Error;

/// Largest width or height handed to DirectWrite; it rejects infinity.
const MAX_EXTENT: f32 = 100_000.0;

/// Which font family a format uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Family {
    /// The text font.
    Text,
    /// The icon font.
    Icon,
}

/// The DirectWrite factory, the chosen font families and the text formats
/// created so far.
pub(crate) struct TextSystem {
    factory: IDWriteFactory,
    text_family: HSTRING,
    icon_family: HSTRING,
    formats: HashMap<FormatKey, IDWriteTextFormat>,
    signs: HashMap<FormatKey, IDWriteInlineObject>,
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
        let icon_family = first_installed(collection.as_ref(), fonts.icon);
        Ok(Self {
            factory,
            text_family,
            icon_family,
            formats: HashMap::new(),
            signs: HashMap::new(),
        })
    }

    /// Returns a layout of `text` in `style`, `max_width` wide and
    /// `max_height` high, centred vertically.
    pub(crate) fn layout(
        &mut self,
        text: &str,
        family: Family,
        style: &TextStyle,
        max_width: f32,
        max_height: f32,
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
    pub(crate) fn trim_to_one_line(
        &mut self,
        layout: &IDWriteTextLayout,
        family: Family,
        style: &TextStyle,
    ) {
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
        let name = match family {
            Family::Text => &self.text_family,
            Family::Icon => &self.icon_family,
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
        // Measuring cannot report errors; a failure measures as empty, and
        // the same failure shows up (and is skipped) when drawing.
        let Ok(layout) = self.layout(text, Family::Text, style, max_width, MAX_EXTENT) else {
            return Size::ZERO;
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: `metrics` is a valid place for the result.
        if unsafe { layout.GetMetrics(&raw mut metrics) }.is_err() {
            return Size::ZERO;
        }
        Size::new(metrics.width.ceil(), metrics.height.ceil())
    }
}

/// Key of the format cache. The size is stored as bits because `f32` is
/// not `Eq`; equal sizes have equal bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct FormatKey {
    family: Family,
    size_bits: u32,
    weight: FontWeight,
    align: TextAlign,
}

impl FormatKey {
    fn new(family: Family, style: &TextStyle) -> Self {
        Self {
            family,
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
        FontWeight::Bold => DWRITE_FONT_WEIGHT_BOLD,
    }
}

fn text_alignment(align: TextAlign) -> DWRITE_TEXT_ALIGNMENT {
    match align {
        TextAlign::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
        TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
        TextAlign::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
    }
}
