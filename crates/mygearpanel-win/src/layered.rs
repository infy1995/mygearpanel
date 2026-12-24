//! Painting a layered window: one whose pixels carry their own opacity.
//!
//! The taskbar widgets are layered, which makes them visible inside the
//! Windows 11 taskbar and gives them smooth round corners. Such a window
//! gets no `WM_PAINT`; it is handed a finished bitmap instead.

use std::ffi::c_void;

use mygearpanel_ui::{Canvas, Point, Rect, Size, Theme};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
    ID2D1DCRenderTarget, ID2D1Factory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

use crate::Error;
use crate::canvas::{D2dCanvas, StrokeStyles};
use crate::paint::{dpi_scale, pixels_to_dips};
use crate::text::TextSystem;
use crate::window::size_of_u32;

/// Everything needed to paint one layered window with Direct2D.
pub(crate) struct LayeredPainter {
    factory: ID2D1Factory,
    target: ID2D1DCRenderTarget,
    strokes: StrokeStyles,
    text: TextSystem,
}

impl LayeredPainter {
    /// Creates the factories and the render target.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Windows`] if Direct2D or DirectWrite cannot start.
    pub(crate) fn new(theme: &Theme) -> Result<Self, Error> {
        // SAFETY: plain factory creation without options.
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let text = TextSystem::new(&theme.fonts)?;
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            // The graphics driver keeps its own threads awake, so the badge
            // is drawn by the CPU.
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        };
        // SAFETY: `properties` outlives the call.
        let target = unsafe { factory.CreateDCRenderTarget(&raw const properties)? };
        // ClearType needs an opaque background, which this window has not.
        // SAFETY: plain setter on our render target.
        unsafe { target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
        Ok(Self {
            factory,
            target,
            strokes: StrokeStyles::default(),
            text,
        })
    }

    /// Sets the size of `hwnd` to `size` pixels and its content to what
    /// `draw` paints; the [`Rect`] is the window's area in DIPs at `dpi`.
    /// What `draw` leaves out stays transparent.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Windows`] if the content could not be painted; the
    /// window then keeps its earlier one.
    pub(crate) fn paint(
        &mut self,
        hwnd: HWND,
        size: SIZE,
        dpi: u32,
        draw: impl Fn(&mut dyn Canvas, Rect),
    ) -> Result<(), Error> {
        let bitmap = MemoryBitmap::new(size)?;
        self.render(&bitmap, dpi, &draw)?;
        let blend = BLENDFUNCTION {
            SourceConstantAlpha: 255,
            AlphaFormat: u8::try_from(AC_SRC_ALPHA).unwrap_or(1),
            ..Default::default()
        };
        // SAFETY: every pointer is to a live value and the device context
        // holds a bitmap of `size`; the window stays where it is.
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                None,
                Some(&raw const size),
                Some(bitmap.dc),
                Some(&raw const ORIGIN),
                COLORREF(0),
                Some(&raw const blend),
                ULW_ALPHA,
            )?;
        }
        Ok(())
    }

    fn render(
        &mut self,
        bitmap: &MemoryBitmap,
        dpi: u32,
        draw: &impl Fn(&mut dyn Canvas, Rect),
    ) -> Result<(), Error> {
        let target = &self.target;
        let whole = RECT {
            right: bitmap.size.cx,
            bottom: bitmap.size.cy,
            ..Default::default()
        };
        // SAFETY: the device context and `whole` outlive the call.
        unsafe { target.BindDC(bitmap.dc, &raw const whole)? };
        let dpi_f = f32::from(u16::try_from(dpi).unwrap_or(96));
        // SAFETY: plain setter on our render target.
        unsafe { target.SetDpi(dpi_f, dpi_f) };
        let scale = dpi_scale(dpi);
        let dips = |pixels| pixels_to_dips(u32::try_from(pixels).unwrap_or(0), scale);
        let size = Size::new(dips(bitmap.size.cx), dips(bitmap.size.cy));
        // SAFETY: starts drawing on our target; EndDraw below pairs with it.
        unsafe { target.BeginDraw() };
        // SAFETY: no color means transparent.
        unsafe { target.Clear(None) };
        let canvas = D2dCanvas::new(target, &self.factory, &mut self.strokes, &mut self.text)
            .map(|mut canvas| draw(&mut canvas, Rect::from_origin_size(Point::default(), size)));
        // SAFETY: pairs with BeginDraw above; no tags wanted.
        unsafe { target.EndDraw(None, None)? };
        canvas
    }
}

/// Where the bitmap's content starts.
static ORIGIN: POINT = POINT { x: 0, y: 0 };

/// A device context with a 32-bit bitmap to draw on.
struct MemoryBitmap {
    dc: HDC,
    bitmap: HBITMAP,
    /// What the device context held before; put back before it goes.
    before: HGDIOBJ,
    size: SIZE,
}

impl MemoryBitmap {
    fn new(size: SIZE) -> windows::core::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of_u32::<BITMAPINFOHEADER>(),
                biWidth: size.cx,
                // Negative: the first row is the top one.
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: `info` and `bits` outlive the call; the bits belong to
        // the bitmap and are not used here.
        let bitmap = unsafe {
            CreateDIBSection(
                None,
                &raw const info,
                DIB_RGB_COLORS,
                &raw mut bits,
                None,
                0,
            )?
        };
        // SAFETY: plain call; a failure is an invalid handle.
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            let err = windows::core::Error::from_thread();
            // SAFETY: the bitmap is ours and in no device context.
            let _ = unsafe { DeleteObject(bitmap.into()) };
            return Err(err);
        }
        // SAFETY: both handles are ours.
        let before = unsafe { SelectObject(dc, bitmap.into()) };
        Ok(Self {
            dc,
            bitmap,
            before,
            size,
        })
    }
}

impl Drop for MemoryBitmap {
    fn drop(&mut self) {
        // SAFETY: puts back what the device context held before.
        unsafe { SelectObject(self.dc, self.before) };
        // SAFETY: the device context is ours and no longer used.
        let _ = unsafe { DeleteDC(self.dc) };
        // SAFETY: the bitmap is ours and in no device context any more.
        let _ = unsafe { DeleteObject(self.bitmap.into()) };
    }
}
