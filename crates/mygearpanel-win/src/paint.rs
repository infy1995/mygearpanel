//! Drawing a window's client area with Direct2D.
//!
//! The app window and the taskbar widgets paint the same way: a render
//! target bound to the window, made again when the graphics device is lost.

use mygearpanel_ui::canvas::Fill;
use mygearpanel_ui::{Canvas, Point, Rect, Size, Theme};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1CreateFactory, ID2D1Factory,
    ID2D1HwndRenderTarget,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::Error;
use crate::canvas::{D2dCanvas, StrokeStyles};
use crate::text::TextSystem;

/// DPI at which one DIP is one pixel.
pub(crate) const BASE_DPI: f32 = 96.0;

/// Everything needed to paint one window with Direct2D.
pub(crate) struct PaintTarget {
    factory: ID2D1Factory,
    /// Made at the first paint and again after the device was lost.
    target: Option<ID2D1HwndRenderTarget>,
    /// Pixel size and DPI the target was last set to.
    target_size: (u32, u32, u32),
    strokes: StrokeStyles,
    text: TextSystem,
}

impl PaintTarget {
    /// Creates the factories; the render target is made at the first paint.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Windows`] if Direct2D or DirectWrite cannot start.
    pub(crate) fn new(theme: &Theme) -> Result<Self, Error> {
        // SAFETY: plain factory creation without options.
        let factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let text = TextSystem::new(&theme.fonts)?;
        Ok(Self {
            factory,
            target: None,
            target_size: (0, 0, 0),
            strokes: StrokeStyles::default(),
            text,
        })
    }

    /// Returns the text system, which also lays text out between paints.
    pub(crate) fn text(&mut self) -> &mut TextSystem {
        &mut self.text
    }

    /// Whether the render target exists, so the window shows its last frame.
    pub(crate) fn has_target(&self) -> bool {
        self.target.is_some()
    }

    /// Answers `WM_PAINT` of `hwnd`: fills the client area with the
    /// background of `theme`, then lets `draw` paint it; the [`Rect`] is the
    /// client area in DIPs at `dpi`.
    ///
    /// When the graphics device was lost (driver update, remote desktop,
    /// ...), the target is dropped and the window painted again soon with a
    /// new one.
    pub(crate) fn paint(
        &mut self,
        hwnd: HWND,
        dpi: u32,
        theme: &Theme,
        draw: impl FnOnce(&mut dyn Canvas, Rect),
    ) {
        let mut paint = PAINTSTRUCT::default();
        // SAFETY: `paint` is a valid place for the result; EndPaint below
        // pairs with this call.
        let _ = unsafe { BeginPaint(hwnd, &raw mut paint) };
        if let Err(err) = self.render(hwnd, dpi, theme, draw)
            && err.code() == D2DERR_RECREATE_TARGET
        {
            self.target = None;
            invalidate(hwnd);
        }
        // SAFETY: pairs with BeginPaint above.
        let _ = unsafe { EndPaint(hwnd, &raw const paint) };
    }

    fn render(
        &mut self,
        hwnd: HWND,
        dpi: u32,
        theme: &Theme,
        draw: impl FnOnce(&mut dyn Canvas, Rect),
    ) -> windows::core::Result<()> {
        let (width, height) = client_pixels(hwnd);
        let target = self.target_for(hwnd, width, height, dpi)?;
        let scale = dpi_scale(dpi);
        let size = Size::new(pixels_to_dips(width, scale), pixels_to_dips(height, scale));
        let area = Rect::from_origin_size(Point::default(), size);
        // SAFETY: starts drawing on our target; EndDraw below pairs with it.
        unsafe { target.BeginDraw() };
        let canvas = D2dCanvas::new(&target, &self.factory, &mut self.strokes, &mut self.text);
        if let Ok(mut canvas) = canvas {
            canvas.fill_rect(area, 0.0, Fill::Solid(theme.colors.background));
            draw(&mut canvas, area);
        }
        // SAFETY: pairs with BeginDraw above; no tags wanted.
        unsafe { target.EndDraw(None, None) }
    }

    /// Returns the render target of `hwnd`, made or fitted to the client
    /// size `width` × `height` pixels at `dpi`.
    fn target_for(
        &mut self,
        hwnd: HWND,
        width: u32,
        height: u32,
        dpi: u32,
    ) -> windows::core::Result<ID2D1HwndRenderTarget> {
        let dpi_f = f32::from(u16::try_from(dpi).unwrap_or(96));
        if let Some(target) = &self.target {
            if self.target_size != (width, height, dpi) {
                // SAFETY: plain setter on our render target.
                unsafe { target.SetDpi(dpi_f, dpi_f) };
                let size = D2D_SIZE_U { width, height };
                // A failure here shows up again in EndDraw, which recreates
                // the target.
                // SAFETY: `size` outlives the call.
                let _ = unsafe { target.Resize(&raw const size) };
                self.target_size = (width, height, dpi);
            }
            return Ok(target.clone());
        }
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            dpiX: dpi_f,
            dpiY: dpi_f,
            ..Default::default()
        };
        let hwnd_properties = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width, height },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        // SAFETY: both property structs outlive the call.
        let target = unsafe {
            self.factory
                .CreateHwndRenderTarget(&raw const properties, &raw const hwnd_properties)?
        };
        self.target = Some(target.clone());
        self.target_size = (width, height, dpi);
        Ok(target)
    }
}

/// Asks Windows to paint the whole window soon.
pub(crate) fn invalidate(hwnd: HWND) {
    // SAFETY: `hwnd` is our window; no rectangle means everything.
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

/// Returns the client area size in pixels.
pub(crate) fn client_pixels(hwnd: HWND) -> (u32, u32) {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid place for the result.
    if unsafe { GetClientRect(hwnd, &raw mut rect) }.is_err() {
        return (0, 0);
    }
    (
        u32::try_from(rect.right - rect.left).unwrap_or(0),
        u32::try_from(rect.bottom - rect.top).unwrap_or(0),
    )
}

/// Returns the DPI of `hwnd`; 96 if the window has gone.
pub(crate) fn window_dpi(hwnd: HWND) -> u32 {
    // SAFETY: plain query of a window handle.
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        dpi => dpi,
    }
}

/// Returns how many pixels one DIP is at `dpi`.
pub(crate) fn dpi_scale(dpi: u32) -> f32 {
    f32::from(u16::try_from(dpi).unwrap_or(96)) / BASE_DPI
}

/// Converts pixels to DIPs.
pub(crate) fn pixels_to_dips(pixels: u32, scale: f32) -> f32 {
    f32::from(u16::try_from(pixels).unwrap_or(u16::MAX)) / scale
}

/// Converts DIPs to whole pixels, rounding up.
#[expect(
    clippy::cast_possible_truncation,
    reason = "clamped to the i32 range of window sizes before the cast"
)]
pub(crate) fn dips_to_pixels(dips: f32, scale: f32) -> i32 {
    (dips * scale).ceil().clamp(0.0, 32_767.0) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dips_to_pixels_rounds_up_at_scale() {
        assert_eq!(dips_to_pixels(100.0, 1.5), 150);
        assert_eq!(dips_to_pixels(10.1, 1.0), 11);
    }

    #[test]
    fn dpi_scale_is_one_at_base_dpi() {
        assert!((dpi_scale(96) - 1.0).abs() < f32::EPSILON);
        assert!((dpi_scale(144) - 1.5).abs() < f32::EPSILON);
    }
}
