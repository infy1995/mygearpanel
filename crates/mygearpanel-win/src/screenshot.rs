//! Rendering a UI tree to a PNG file, without a window.

use std::path::Path;

use mygearpanel_ui::element::Interaction;
use mygearpanel_ui::program::paint_root;
use mygearpanel_ui::{Element, Point, Rect, Size, Theme, growth};
use windows::Win32::Foundation::{GENERIC_WRITE, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Factory, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppPBGRA, IWICBitmap,
    IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance,
    CoInitializeEx, CoUninitialize,
};
use windows::core::HSTRING;

use crate::Error;
use crate::canvas::{D2dCanvas, StrokeStyles};
use crate::text::TextSystem;

/// Largest screenshot side in DIPs.
const MAX_SIDE: f32 = 8192.0;

/// How often the height of a whole page is measured.
const CONTENT_TRIES: usize = 4;

/// How high the image of a page is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureHeight {
    /// At least as high as asked and as high as the content, so nothing is cut
    /// off.
    Content,
    /// Exactly as high as asked: what a window of that size shows, with its
    /// scroll bars.
    Window,
}

/// Renders `root` with `theme` to a PNG file at `path`, creating the folder of
/// `path` if needed. `scale` is that of the screen: 1.0 is 96 DPI.
///
/// The image is `size.width` wide, in DIPs of the screen, and `size.height` high or higher,
/// as `picture` says. A large `size` makes the content larger, as in a window ([`growth()`]).
/// Returns the size of the image in pixels.
///
/// # Errors
///
/// Returns [`Error::InvalidSize`] if `size`, also with `scale`, is not
/// positive and finite (or larger than 8192), [`Error::Io`] if the folder of `path` cannot be
/// created, and [`Error::Windows`] if Direct2D, DirectWrite or WIC fail,
/// e.g. when `path` cannot be written.
pub fn render_to_png<Msg>(
    mut root: Element<Msg>,
    theme: &Theme,
    (size, picture): (Size, PictureHeight),
    scale: f32,
    path: &Path,
) -> Result<(u32, u32), Error> {
    let valid =
        |side: f32| (1.0..=MAX_SIDE).contains(&side) && (1.0..=MAX_SIDE).contains(&(side * scale));
    if !valid(size.width) || !valid(size.height) {
        return Err(Error::InvalidSize {
            width: size.width,
            height: size.height,
        });
    }
    if let Some(folder) = path.parent()
        && !folder.as_os_str().is_empty()
    {
        std::fs::create_dir_all(folder)?;
    }
    let _com = ComApartment::enter()?;
    let mut text = TextSystem::new(&theme.fonts)?;
    // From the size asked for: a long page is no large window.
    let growth = growth(size);
    let viewport = |height: f32| Size::new(size.width / growth, height / growth);
    let height = match picture {
        PictureHeight::Window => size.height,
        PictureHeight::Content => {
            // A page may be laid out wider in a higher window, up to a limit, so
            // the height settles after a few tries.
            (0..CONTENT_TRIES).fold(size.height, |height, _| {
                let window = viewport(height);
                let content = root.measure(window, &mut text, theme);
                if content.height <= window.height {
                    return height;
                }
                (content.height * growth).clamp(height, MAX_SIDE / scale.max(1.0))
            })
        }
    };
    let viewport = Rect::from_origin_size(Point::default(), viewport(height));
    root.layout(viewport, &mut text, theme);

    let width_px = whole_pixels(size.width * scale);
    let height_px = whole_pixels(height * scale);
    // SAFETY: creates the in-process WIC factory; COM is initialised above.
    let wic: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
    // SAFETY: the pixel format GUID outlives the call.
    let bitmap = unsafe {
        wic.CreateBitmap(
            width_px,
            height_px,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapCacheOnLoad,
        )?
    };

    // SAFETY: plain factory creation without options.
    let factory: ID2D1Factory =
        unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
    let target = bitmap_target(&factory, &bitmap, 96.0 * scale * growth)?;
    // SAFETY: starts drawing on our target; EndDraw below pairs with it.
    unsafe { target.BeginDraw() };
    let mut strokes = StrokeStyles::default();
    if let Ok(mut canvas) = D2dCanvas::new(&target, &factory, &mut strokes, &mut text) {
        paint_root(&root, viewport, &mut canvas, theme, &Interaction::default());
    }
    // SAFETY: pairs with BeginDraw above; no tags wanted.
    unsafe { target.EndDraw(None, None)? };

    save_png(&wic, &bitmap, path, width_px, height_px)?;
    Ok((width_px, height_px))
}

/// COM initialised on this thread for as long as the value lives.
pub(crate) struct ComApartment {
    initialised: bool,
}

impl ComApartment {
    /// Initialises COM, or uses the apartment the thread is already in.
    pub(crate) fn enter() -> Result<Self, Error> {
        Self::enter_as(COINIT_APARTMENTTHREADED)
    }

    /// Like [`ComApartment::enter`], for a thread that reads no window
    /// messages.
    pub(crate) fn enter_multithreaded() -> Result<Self, Error> {
        Self::enter_as(COINIT_MULTITHREADED)
    }

    fn enter_as(model: COINIT) -> Result<Self, Error> {
        // SAFETY: plain call; balanced by CoUninitialize in `drop` when it
        // succeeds.
        let result = unsafe { CoInitializeEx(None, model) };
        if result.is_ok() {
            Ok(Self { initialised: true })
        } else if result == RPC_E_CHANGED_MODE {
            // The thread already uses another apartment model; WIC, the shell
            // and the sound devices work in either, and that apartment is not
            // ours to end.
            Ok(Self { initialised: false })
        } else {
            Err(windows::core::Error::from(result).into())
        }
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.initialised {
            // SAFETY: balances the successful CoInitializeEx in `enter`; all
            // COM objects made in it are dropped before this guard.
            unsafe { CoUninitialize() };
        }
    }
}

/// Creates a Direct2D target that draws into `bitmap` at `dpi`.
pub(crate) fn bitmap_target(
    factory: &ID2D1Factory,
    bitmap: &IWICBitmap,
    dpi: f32,
) -> Result<ID2D1RenderTarget, Error> {
    let properties = D2D1_RENDER_TARGET_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        ..Default::default()
    };
    // SAFETY: `properties` and `bitmap` outlive the call.
    let target = unsafe { factory.CreateWicBitmapRenderTarget(bitmap, &raw const properties)? };
    // ClearType needs an opaque target that knows its pixel layout; a
    // bitmap gets grayscale anti-aliasing.
    // SAFETY: plain setter on our target.
    unsafe { target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
    Ok(target)
}

/// Encodes `bitmap` as PNG into the file at `path`.
fn save_png(
    wic: &IWICImagingFactory,
    bitmap: &IWICBitmap,
    path: &Path,
    width: u32,
    height: u32,
) -> Result<(), Error> {
    // SAFETY: plain object creation.
    let stream = unsafe { wic.CreateStream()? };
    let path = HSTRING::from(path.as_os_str());
    // SAFETY: `path` is a valid wide string that outlives the call.
    unsafe { stream.InitializeFromFilename(&path, GENERIC_WRITE.0)? };
    // SAFETY: the format GUID outlives the call; no preferred vendor.
    let encoder = unsafe { wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())? };
    // SAFETY: `stream` is a live stream opened for writing.
    unsafe { encoder.Initialize(&stream, WICBitmapEncoderNoCache)? };
    let mut frame = None;
    let mut options = None;
    // SAFETY: both out pointers are valid places for the results.
    unsafe { encoder.CreateNewFrame(&raw mut frame, &raw mut options)? };
    let frame =
        frame.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_POINTER))?;
    // SAFETY: `options` is the property bag the encoder just gave us.
    unsafe { frame.Initialize(options.as_ref())? };
    // SAFETY: plain setter.
    unsafe { frame.SetSize(width, height)? };
    let mut format = GUID_WICPixelFormat32bppPBGRA;
    // SAFETY: `format` is valid; the encoder may change it to the nearest
    // format it supports and converts the pixels then.
    unsafe { frame.SetPixelFormat(&raw mut format)? };
    // SAFETY: `bitmap` is live; no rectangle means the whole bitmap.
    unsafe { frame.WriteSource(bitmap, std::ptr::null())? };
    // SAFETY: plain call on a fully written frame.
    unsafe { frame.Commit()? };
    // SAFETY: plain call after the only frame was committed.
    unsafe { encoder.Commit()? };
    Ok(())
}

/// Converts a validated size in DIPs (at 96 DPI, so pixels) to whole
/// pixels.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "sides are checked to be within 1..=8192 before the cast"
)]
fn whole_pixels(dips: f32) -> u32 {
    dips.ceil().clamp(1.0, MAX_SIDE) as u32
}

#[cfg(test)]
mod tests {
    use mygearpanel_ui::canvas::Fill;
    use mygearpanel_ui::element::{Draw, State};
    use mygearpanel_ui::tell::Telling;
    use mygearpanel_ui::{Canvas, Color, Length};

    use super::*;

    /// A color from edge to edge.
    struct Plain(Color);

    impl Draw for Plain {
        fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, _theme: &Theme, _state: State) {
            canvas.fill_rect(rect, 0.0, Fill::Solid(self.0));
        }

        fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
            Telling::nothing()
        }
    }

    #[test]
    fn render_to_png_with_zero_size_is_rejected() {
        let root: Element<()> = Element::column(vec![]);

        let result = render_to_png(
            root,
            &Theme::dark(),
            (Size::new(0.0, 10.0), PictureHeight::Content),
            1.0,
            Path::new("x.png"),
        );

        assert!(matches!(result, Err(Error::InvalidSize { .. })));
    }

    /// Renders an empty strip above a region of 300 DIPs, filled with one color
    /// from `from` on and scrolled up by `scroll`, and returns the PNG file.
    fn png_scrolled_by(scroll: f32, from: f32) -> Vec<u8> {
        let empty = Element::<()>::spacer().height(Length::Fixed(from));
        let filled = Element::<()>::column(Vec::new())
            .background(Plain(Theme::dark().colors.control))
            .height(Length::Fixed(300.0 - from));
        let region = Element::column(vec![empty, filled])
            .height(Length::Fixed(100.0))
            .scrollable();
        let strip = Element::spacer().height(Length::Fixed(20.0));
        let mut root = Element::column(vec![strip, region]);
        root.set_scrolls(&[scroll]);
        let name = format!(
            "mygearpanel-clip-{}-{scroll}-{from}.png",
            std::process::id()
        );
        let path = std::env::temp_dir().join(name);

        let size = (Size::new(100.0, 140.0), PictureHeight::Content);
        render_to_png(root, &Theme::dark(), size, 1.0, &path).unwrap();

        let png = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        png
    }

    #[test]
    fn render_to_png_clips_a_region_to_its_visible_part() {
        let nothing_above = png_scrolled_by(50.0, 50.0);
        let scrolled = png_scrolled_by(50.0, 0.0);
        let scrolled_away = png_scrolled_by(1000.0, 0.0);

        // The visible part is the same either way; without the clip the
        // scrolled content would cover the strip above the region.
        assert!(nothing_above == scrolled);
        assert!(nothing_above != scrolled_away);
    }

    #[test]
    fn render_to_png_is_as_high_as_the_content_or_the_window() {
        let height = |picture| {
            let tall = Element::<()>::spacer().height(Length::Fixed(300.0));
            let root = Element::column(vec![tall]).scrollable();
            let name = format!("mygearpanel-{picture:?}-{}.png", std::process::id());
            let path = std::env::temp_dir().join(name);
            let size = (Size::new(100.0, 140.0), picture);
            let made = render_to_png(root, &Theme::dark(), size, 1.0, &path).unwrap();
            std::fs::remove_file(&path).unwrap();
            made
        };

        assert_eq!(height(PictureHeight::Content), (100, 300));
        assert_eq!(height(PictureHeight::Window), (100, 140));
    }

    /// Renders `root` into a window of `size` at `scale`, and returns the size of the
    /// picture and the PNG file.
    fn picture_of(
        root: Element<()>,
        size: Size,
        picture: PictureHeight,
        scale: f32,
        name: &str,
    ) -> ((u32, u32), Vec<u8>) {
        let name = format!("mygearpanel-{name}-{}.png", std::process::id());
        let path = std::env::temp_dir().join(name);
        let made = render_to_png(root, &Theme::dark(), (size, picture), scale, &path).unwrap();
        let png = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        (made, png)
    }

    #[test]
    fn render_to_png_grows_the_content_by_the_size_without_the_scale_of_the_screen() {
        let pixels = |size, picture, scale| {
            let tall = Element::spacer().height(Length::Fixed(2100.0));
            let root = Element::column(vec![tall]).scrollable();
            picture_of(root, size, picture, scale, "growth").0
        };
        let (new, large) = (Size::new(1280.0, 700.0), Size::new(2560.0, 1400.0));

        // The content has as many pixels per DIP as the screen, or 8/7 of that.
        assert_eq!(pixels(new, PictureHeight::Content, 2.0), (2560, 4200));
        assert_eq!(pixels(large, PictureHeight::Content, 1.0), (2560, 2400));
        // A window keeps its own size.
        assert_eq!(pixels(new, PictureHeight::Window, 2.0), (2560, 1400));
        assert_eq!(pixels(large, PictureHeight::Window, 1.0), (2560, 1400));
        let largest = Size::new(3840.0, 2100.0);
        assert_eq!(pixels(largest, PictureHeight::Window, 1.0), (3840, 2100));
    }

    #[test]
    fn render_to_png_of_a_page_that_is_too_long_shows_its_lower_end_also_when_it_grew() {
        let png = |line| {
            let tall = Element::spacer().height(Length::Fixed(20_000.0));
            let page = Element::column(vec![tall])
                .height(Length::Fill)
                .scrollable();
            let line = Element::column(Vec::new())
                .background(Plain(line))
                .height(Length::Fixed(20.0));
            let root = Element::column(vec![page, line]);
            let size = Size::new(2200.0, 1200.0);
            picture_of(root, size, PictureHeight::Content, 1.0, "long")
        };

        let colors = Theme::dark().colors;
        let (size, with_line) = png(colors.control);

        assert_eq!(size, (2200, 8192));
        assert!(with_line != png(colors.surface).1);
    }

    #[test]
    fn whole_pixels_rounds_up() {
        assert_eq!(whole_pixels(10.2), 11);
    }
}
