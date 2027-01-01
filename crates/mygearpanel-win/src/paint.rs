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
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, ValidateRect,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::Error;
use crate::canvas::{D2dCanvas, StrokeStyles};
use crate::text::TextSystem;

/// DPI at which one DIP is one pixel.
pub(crate) const BASE_DPI: f32 = 96.0;

/// How long after a failed paint the window is painted again, in milliseconds.
const REPAINT_PAUSES_MS: [u32; 3] = [50, 500, 3_000];

/// Everything needed to paint one window with Direct2D.
pub(crate) struct PaintTarget {
    /// Made at the first paint, and again after the device was lost or
    /// [`PaintTarget::release`].
    graphics: Option<Graphics>,
    text: TextSystem,
    /// Failed paints in a row, except those with a lost device.
    failures: usize,
}

/// What Direct2D holds for one window. The factory keeps the graphics device
/// alive, and with it the threads of its driver, so all of it goes at once.
struct Graphics {
    factory: ID2D1Factory,
    target: ID2D1HwndRenderTarget,
    /// Pixel size and DPI the target was last set to.
    target_size: (u32, u32, u32),
    /// They belong to `factory`.
    strokes: StrokeStyles,
}

impl PaintTarget {
    /// Starts `DirectWrite`; Direct2D is only tried, and starts at the first
    /// paint.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Windows`] if Direct2D or DirectWrite cannot start.
    pub(crate) fn new(theme: &Theme) -> Result<Self, Error> {
        create_factory()?;
        let text = TextSystem::new(&theme.fonts)?;
        Ok(Self {
            graphics: None,
            text,
            failures: 0,
        })
    }

    /// Returns the text system, which also lays text out between paints.
    pub(crate) fn text(&mut self) -> &mut TextSystem {
        &mut self.text
    }

    /// Whether the render target exists, so the window shows its last frame.
    pub(crate) fn has_target(&self) -> bool {
        self.graphics.is_some()
    }

    /// Returns the DPI that Direct2D paints with; `None` without a target.
    #[cfg(test)]
    pub(crate) fn target_dpi(&self) -> Option<f32> {
        let (mut across, mut down) = (0.0, 0.0);
        let target = &self.graphics.as_ref()?.target;
        // SAFETY: both are valid places for the result.
        unsafe { target.GetDpi(&raw mut across, &raw mut down) };
        Some(across)
    }

    /// Gives back all that is held on the graphics card, for a window that
    /// nobody sees. The next paint makes it again, which takes a moment, and
    /// the NVIDIA driver keeps about 0.2 MiB and two handles of each round.
    pub(crate) fn release(&mut self) {
        self.graphics = None;
        self.failures = 0;
    }

    /// Answers `WM_PAINT` of `hwnd`: fills the client area with the
    /// background of `theme`, then lets `draw` paint it; the [`Rect`] is the
    /// client area in DIPs at `dpi`.
    ///
    /// When the graphics device was lost (driver update, remote desktop,
    /// ...), the target is dropped and the window painted again soon with a
    /// new one. After any other error the caller must have it painted again after
    /// the returned time in milliseconds; a few times in a row, then `None`.
    #[must_use]
    pub(crate) fn paint(
        &mut self,
        hwnd: HWND,
        dpi: u32,
        theme: &Theme,
        draw: impl FnOnce(&mut dyn Canvas, Rect),
    ) -> Option<u32> {
        let mut paint = PAINTSTRUCT::default();
        // SAFETY: `paint` is a valid place for the result; EndPaint below
        // pairs with this call.
        let _ = unsafe { BeginPaint(hwnd, &raw mut paint) };
        let result = self.render(hwnd, dpi, theme, draw);
        let is_lost =
            matches!(&result, Err(Error::Windows(err)) if err.code() == D2DERR_RECREATE_TARGET);
        let pause = if is_lost {
            self.release();
            invalidate(hwnd);
            None
        } else {
            self.pause_after(result.is_ok())
        };
        // SAFETY: pairs with BeginPaint above.
        let _ = unsafe { EndPaint(hwnd, &raw const paint) };
        pause
    }

    /// Returns when to paint again after a paint that worked (`is_painted`) or not;
    /// `None`: not at all. What failed is made anew then.
    fn pause_after(&mut self, is_painted: bool) -> Option<u32> {
        if is_painted {
            self.failures = 0;
            return None;
        }
        self.graphics = None;
        let pause = REPAINT_PAUSES_MS.get(self.failures).copied();
        self.failures += 1;
        pause
    }

    fn render(
        &mut self,
        hwnd: HWND,
        dpi: u32,
        theme: &Theme,
        draw: impl FnOnce(&mut dyn Canvas, Rect),
    ) -> Result<(), Error> {
        let (width, height) = client_pixels(hwnd);
        let graphics = match self.graphics.take() {
            Some(graphics) => graphics.fitted(width, height, dpi),
            None => Graphics::new(hwnd, width, height, dpi)?,
        };
        let graphics = self.graphics.insert(graphics);
        let target = &graphics.target;
        let scale = dpi_scale(dpi);
        let size = Size::new(pixels_to_dips(width, scale), pixels_to_dips(height, scale));
        let area = Rect::from_origin_size(Point::default(), size);
        // SAFETY: starts drawing on our target; EndDraw below pairs with it.
        unsafe { target.BeginDraw() };
        let canvas = D2dCanvas::new(
            target,
            &graphics.factory,
            &mut graphics.strokes,
            &mut self.text,
        );
        let drawn = canvas.map(|mut canvas| {
            canvas.fill_rect(area, 0.0, Fill::Solid(theme.colors.background));
            draw(&mut canvas, area);
        });
        // SAFETY: pairs with BeginDraw above; no tags wanted.
        unsafe { target.EndDraw(None, None) }?;
        // Without a canvas nothing was drawn.
        drawn
    }
}

impl Graphics {
    /// Starts Direct2D for `hwnd` with a client area of `width` × `height`
    /// pixels at `dpi`.
    fn new(hwnd: HWND, width: u32, height: u32, dpi: u32) -> windows::core::Result<Self> {
        let factory = create_factory()?;
        let dpi_f = dpi_f32(dpi);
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
            factory.CreateHwndRenderTarget(&raw const properties, &raw const hwnd_properties)?
        };
        Ok(Self {
            factory,
            target,
            target_size: (width, height, dpi),
            strokes: StrokeStyles::default(),
        })
    }

    /// Returns the graphics with the target fitted to `width` × `height` pixels
    /// at `dpi`.
    fn fitted(mut self, width: u32, height: u32, dpi: u32) -> Self {
        if self.target_size != (width, height, dpi) {
            let dpi_f = dpi_f32(dpi);
            // SAFETY: plain setter on our render target.
            unsafe { self.target.SetDpi(dpi_f, dpi_f) };
            let size = D2D_SIZE_U { width, height };
            // A failure here shows up again in EndDraw, which recreates
            // the target.
            // SAFETY: `size` outlives the call.
            let _ = unsafe { self.target.Resize(&raw const size) };
            self.target_size = (width, height, dpi);
        }
        self
    }
}

fn create_factory() -> windows::core::Result<ID2D1Factory> {
    // SAFETY: plain factory creation without options.
    unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
}

fn dpi_f32(dpi: u32) -> f32 {
    f32::from(u16::try_from(dpi).unwrap_or(96))
}

/// Asks Windows to paint the whole window soon.
pub(crate) fn invalidate(hwnd: HWND) {
    #[cfg(test)]
    tests::note_invalidation();
    // SAFETY: `hwnd` is our window; no rectangle means everything.
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

/// Tells Windows that `hwnd` needs no paint, so that `WM_PAINT` does not come
/// again.
pub(crate) fn validate(hwnd: HWND) {
    // SAFETY: `hwnd` is our window; no rectangle means everything.
    let _ = unsafe { ValidateRect(Some(hwnd), None) };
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
pub(crate) mod tests {
    use std::cell::Cell;

    use mygearpanel_ui::canvas::Stroke;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

    use super::*;

    thread_local! {
        static INVALIDATED: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn note_invalidation() {
        INVALIDATED.set(INVALIDATED.get() + 1);
    }

    /// Returns how often this thread asked for a paint. Windows can want one too, whenever it
    /// likes, so what it says of a window does not tell this.
    pub(crate) fn invalidations() -> usize {
        INVALIDATED.get()
    }

    #[test]
    fn failed_paints_are_tried_again_a_few_times() {
        let mut target = PaintTarget::new(&Theme::dark()).unwrap();
        let all = REPAINT_PAUSES_MS.map(Some);

        assert_eq!([(); 3].map(|()| target.pause_after(false)), all);
        assert_eq!(target.pause_after(false), None);

        // One that works, and a window that is hidden, start over.
        assert_eq!(target.pause_after(true), None);
        assert_eq!(target.pause_after(false), all[0]);
        target.release();
        assert_eq!(target.pause_after(false), all[0]);
    }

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

    #[test]
    fn release_gives_all_back_and_the_next_frame_draws_again() {
        let theme = Theme::dark();
        let mut painter = PaintTarget::new(&theme).unwrap();
        assert!(!painter.has_target());
        let hwnd = crate::window::hidden_window();
        for _ in 0..3 {
            // A style of a factory that is gone would fail the frame.
            let drawn = painter.render(hwnd, 96, &theme, |canvas, _| {
                let (from, to) = (Point::new(5.0, 5.0), Point::new(50.0, 5.0));
                let stroke = Stroke::solid(theme.colors.accent, 3.0).rounded();
                canvas.polyline(&[from, to], stroke);
            });
            assert!(drawn.is_ok(), "{drawn:?}");
            assert!(painter.has_target());

            painter.release();

            assert!(!painter.has_target());
        }
        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) }.unwrap();
    }
}
