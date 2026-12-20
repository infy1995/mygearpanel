//! The app window: creation, message loop, painting and input.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::mpsc::{self, Receiver};

use omnigear_ui::theme::Color;
use omnigear_ui::{Cursor, Element, InputEvent, Key, Point, Program, Proxy, Size, Theme};
use windows::Win32::Foundation::{
    COLORREF, D2DERR_RECREATE_TARGET, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1CreateFactory, ID2D1Factory,
    ID2D1HwndRenderTarget,
};
use windows::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_BACK,
    VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetClientRect, GetMessageW, GetWindowLongPtrW, HTCLIENT,
    IDC_ARROW, IDC_HAND, IsWindow, LoadCursorW, MINMAXINFO, MSG, PostMessageW, PostQuitMessage,
    RegisterClassExW, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetCursor,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_APP,
    WM_CHAR, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_PAINT,
    WM_SETCURSOR, WM_SIZE, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};
use windows::core::{BOOL, HSTRING, PCWSTR, w};

use crate::Error;
use crate::canvas::{D2dCanvas, StrokeStyles};
use crate::icon::WindowIcons;
use crate::text::TextSystem;

/// Class name of the app's window; a second instance finds the first one's
/// window by it.
pub(crate) const WINDOW_CLASS: PCWSTR = w!("OmniGearWindow");

/// Posted by [`Proxy::send`] to make the UI thread read new messages.
const WM_APP_WAKE: u32 = WM_APP + 1;
/// "The mouse left the window" (winuser.h); defined here to avoid enabling
/// a whole API area of the `windows` crate for one constant.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// "The window lost the mouse capture" (winuser.h).
const WM_CAPTURECHANGED: u32 = 0x0215;
/// "Cancel any modal mouse state" (winuser.h), e.g. a dialog opened.
const WM_CANCELMODE: u32 = 0x001F;
/// "The window lost the keyboard focus" (winuser.h).
const WM_KILLFOCUS: u32 = 0x0008;
/// DPI at which one DIP is one pixel.
const BASE_DPI: f32 = 96.0;
/// One notch of a mouse wheel.
const WHEEL_DELTA: f32 = 120.0;

/// How the window looks when it opens.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowConfig {
    /// Title bar text.
    pub title: String,
    /// Initial size of the client area in DIPs.
    pub size: Size,
    /// Smallest size of the client area in DIPs.
    pub min_size: Size,
    /// Design tokens of the UI.
    pub theme: Theme,
    /// Resource id of the window icon in the executable (an `ICON` in its
    /// `.rc` file); `None` keeps the default icon of Windows.
    pub icon: Option<u16>,
}

/// Opens a window showing `view(&model)` and runs until it is closed.
///
/// Clicks become messages for `update`. `start` runs once when the window
/// is shown, and `update` on every message; both get a [`Proxy`] they can
/// clone into worker threads to send messages back later; they are handled
/// on the UI thread like clicks.
///
/// # Errors
///
/// Returns [`Error::Windows`] if the window or Direct2D cannot be created.
pub fn run_app<Model, Msg>(
    config: &WindowConfig,
    model: Model,
    start: impl FnOnce(&Proxy<Msg>),
    mut update: impl FnMut(&mut Model, Msg, &Proxy<Msg>) + 'static,
    view: impl Fn(&Model) -> Element<Msg> + 'static,
) -> Result<(), Error>
where
    Model: 'static,
    Msg: Clone + Send + 'static,
{
    // Fails if the process already chose its DPI mode (e.g. in a manifest);
    // that mode then stays, which is fine.
    // SAFETY: plain call without pointers.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let hwnd = create_window::<Model, Msg>(config)?;
    let hwnd_address = hwnd.0.addr();
    let (sender, receiver) = mpsc::channel();
    let proxy = Proxy::new(sender, move || {
        let hwnd = HWND(std::ptr::without_provenance_mut(hwnd_address));
        // A failure means the window is gone; nobody is left to wake.
        // SAFETY: posting a message never dereferences anything; an invalid
        // handle only makes the call fail.
        let _ = unsafe { PostMessageW(Some(hwnd), WM_APP_WAKE, WPARAM(0), LPARAM(0)) };
    });

    let update_proxy = proxy.clone();
    let program = Program::new(
        model,
        move |model: &mut Model, msg| update(model, msg, &update_proxy),
        view,
        config.theme.clone(),
    );
    let state = WindowState::new(program, receiver, config)?;
    let state = Box::new(RefCell::new(state));
    let address = isize::try_from(std::ptr::from_ref(&*state).expose_provenance()).unwrap_or(0);
    // SAFETY: `state` is boxed, so its address is stable, and it outlives
    // the window: the window is destroyed (and the pointer cleared at
    // WM_NCDESTROY) before `state` is dropped at the end of this function.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, address) };

    state.borrow_mut().resize(hwnd);
    state.borrow_mut().update_icons(hwnd);
    // SAFETY: `hwnd` is our window; the return value is the previous
    // visibility, not an error.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
    start(&proxy);

    let result = message_loop();
    // SAFETY: plain query of a handle.
    if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        // SAFETY: the window belongs to this thread; destroying it clears
        // the state pointer (WM_NCDESTROY) before `state` is dropped.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
    drop(state);
    result
}

/// Everything the window procedure needs, owned by [`run_app`].
struct WindowState<Model, Msg> {
    program: Program<Model, Msg>,
    receiver: Receiver<Msg>,
    factory: ID2D1Factory,
    target: Option<ID2D1HwndRenderTarget>,
    strokes: StrokeStyles,
    text: TextSystem,
    min_size: Size,
    icon: Option<u16>,
    /// The icons the window shows; kept alive until they are replaced.
    icons: Option<WindowIcons>,
    dpi: u32,
    tracking_mouse: bool,
}

impl<Model, Msg: Clone> WindowState<Model, Msg> {
    fn new(
        program: Program<Model, Msg>,
        receiver: Receiver<Msg>,
        config: &WindowConfig,
    ) -> Result<Self, Error> {
        // SAFETY: plain factory creation without options.
        let factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let text = TextSystem::new(&config.theme.fonts)?;
        Ok(Self {
            program,
            receiver,
            factory,
            target: None,
            strokes: StrokeStyles::default(),
            text,
            min_size: config.min_size,
            icon: config.icon,
            icons: None,
            dpi: 96,
            tracking_mouse: false,
        })
    }

    /// Handles one window message; `None` passes it to `DefWindowProcW`.
    fn handle(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_PAINT => {
                self.paint(hwnd);
                Some(LRESULT(0))
            }
            // The whole client area is painted by Direct2D; erasing it
            // first would only flicker.
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_SIZE => {
                self.resize(hwnd);
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                self.move_to_dpi(hwnd, lparam);
                Some(LRESULT(0))
            }
            WM_GETMINMAXINFO => {
                self.limit_size(lparam);
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                self.track_mouse(hwnd);
                let point = self.point(lparam);
                self.input(hwnd, InputEvent::PointerMoved(point));
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                self.tracking_mouse = false;
                self.input(hwnd, InputEvent::PointerLeft);
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                // Keeps mouse messages coming while the button is held
                // outside the window, so the release is seen.
                // SAFETY: `hwnd` is our window.
                unsafe { SetCapture(hwnd) };
                let point = self.point(lparam);
                self.input(hwnd, InputEvent::PointerPressed(point));
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let point = self.point(lparam);
                // Before releasing the capture, whose loss cancels a press.
                self.input(hwnd, InputEvent::PointerReleased(point));
                // Fails only without capture, which changes nothing.
                // SAFETY: plain call without pointers.
                let _ = unsafe { ReleaseCapture() };
                Some(LRESULT(0))
            }
            _ if cancel_event(msg).is_some() => {
                if let Some(event) = cancel_event(msg) {
                    self.input(hwnd, event);
                }
                // The default handling still runs (it releases the capture).
                None
            }
            WM_MOUSEWHEEL => {
                let notches = f32::from(high_word(wparam.0)) / WHEEL_DELTA;
                self.input(hwnd, InputEvent::Wheel { notches });
                Some(LRESULT(0))
            }
            WM_KEYDOWN => {
                let key = key_from(wparam)?;
                self.input(hwnd, InputEvent::Key(key));
                Some(LRESULT(0))
            }
            WM_CHAR => {
                let character = typed_character(wparam)?;
                self.input(hwnd, InputEvent::Text(character));
                Some(LRESULT(0))
            }
            WM_SETCURSOR if low_word_lparam(lparam) == HTCLIENT => {
                self.set_cursor();
                Some(LRESULT(1))
            }
            WM_APP_WAKE => {
                while let Ok(msg) = self.receiver.try_recv() {
                    self.program.dispatch(msg, &mut self.text);
                }
                invalidate(hwnd);
                Some(LRESULT(0))
            }
            WM_DESTROY => {
                // SAFETY: plain call without pointers.
                unsafe { PostQuitMessage(0) };
                Some(LRESULT(0))
            }
            WM_NCDESTROY => {
                // The window is gone: no later message may reach the state.
                // SAFETY: `hwnd` is still valid during WM_NCDESTROY.
                unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
                None
            }
            _ => None,
        }
    }

    fn scale(&self) -> f32 {
        f32::from(u16::try_from(self.dpi).unwrap_or(96)) / BASE_DPI
    }

    /// Converts the client coordinates in `lparam` from pixels to DIPs.
    fn point(&self, lparam: LPARAM) -> Point {
        let [x0, x1, y0, y1, ..] = lparam.0.to_le_bytes();
        let x = f32::from(i16::from_le_bytes([x0, x1]));
        let y = f32::from(i16::from_le_bytes([y0, y1]));
        let scale = self.scale();
        Point::new(x / scale, y / scale)
    }

    fn input(&mut self, hwnd: HWND, event: InputEvent) {
        if self.program.handle(event, &mut self.text) {
            invalidate(hwnd);
        }
        self.set_cursor();
    }

    /// Asks Windows for `WM_MOUSELEAVE` once the mouse leaves the window.
    fn track_mouse(&mut self, hwnd: HWND) {
        if self.tracking_mouse {
            return;
        }
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of_u32::<TRACKMOUSEEVENT>(),
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: `track` is valid and outlives the call.
        self.tracking_mouse = unsafe { TrackMouseEvent(&raw mut track) }.is_ok();
    }

    fn set_cursor(&self) {
        let name = match self.program.cursor() {
            Cursor::Arrow => IDC_ARROW,
            Cursor::Hand => IDC_HAND,
        };
        // SAFETY: loads a shared system cursor; nothing is freed later.
        if let Ok(cursor) = unsafe { LoadCursorW(None, name) } {
            // SAFETY: `cursor` is a valid shared cursor.
            unsafe { SetCursor(Some(cursor)) };
        }
    }

    /// Takes the client size and DPI of `hwnd` and lays the UI out again.
    fn resize(&mut self, hwnd: HWND) {
        // SAFETY: plain query of our window.
        self.dpi = unsafe { GetDpiForWindow(hwnd) }.max(1);
        let (width, height) = client_pixels(hwnd);
        if let Some(target) = &self.target {
            let dpi = f32::from(u16::try_from(self.dpi).unwrap_or(96));
            // SAFETY: plain setter on our render target.
            unsafe { target.SetDpi(dpi, dpi) };
            let size = D2D_SIZE_U { width, height };
            // A failure here shows up again in EndDraw, which recreates the
            // target.
            // SAFETY: `size` outlives the call.
            let _ = unsafe { target.Resize(&raw const size) };
        }
        let scale = self.scale();
        let size = Size::new(pixels_to_dips(width, scale), pixels_to_dips(height, scale));
        self.program.resize(size, &mut self.text);
        invalidate(hwnd);
    }

    /// Moves the window to the rectangle Windows suggests for a new DPI.
    fn move_to_dpi(&mut self, hwnd: HWND, lparam: LPARAM) {
        let suggested = std::ptr::with_exposed_provenance::<RECT>(lparam.0.cast_unsigned());
        // SAFETY: for WM_DPICHANGED, `lparam` points to a RECT that is valid
        // while the message is handled.
        let Some(rect) = (unsafe { suggested.as_ref() }).copied() else {
            return;
        };
        // WM_SIZE sent from here finds the state borrowed and is skipped;
        // `resize` below does its work instead.
        // SAFETY: `hwnd` is our window.
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        self.resize(hwnd);
        self.update_icons(hwnd);
    }

    /// Loads the window icons at the current DPI and shows them.
    fn update_icons(&mut self, hwnd: HWND) {
        let Some(icons) = self.icon.and_then(|id| WindowIcons::load(id, self.dpi)) else {
            return;
        };
        icons.apply(hwnd);
        // The window no longer uses the old icons, so they can go.
        drop(self.icons.replace(icons));
    }

    /// Sets the smallest window size for the current DPI.
    fn limit_size(&self, lparam: LPARAM) {
        let Ok((width, height)) = window_size_for_client(self.min_size, self.dpi) else {
            return;
        };
        let info = std::ptr::with_exposed_provenance_mut::<MINMAXINFO>(lparam.0.cast_unsigned());
        // SAFETY: for WM_GETMINMAXINFO, `lparam` points to a MINMAXINFO that
        // the window procedure may change.
        if let Some(info) = unsafe { info.as_mut() } {
            info.ptMinTrackSize.x = width;
            info.ptMinTrackSize.y = height;
        }
    }

    fn paint(&mut self, hwnd: HWND) {
        let mut paint = PAINTSTRUCT::default();
        // SAFETY: `paint` is a valid place for the result; EndPaint below
        // pairs with this call.
        let _ = unsafe { BeginPaint(hwnd, &raw mut paint) };
        if let Err(err) = self.render(hwnd)
            && err.code() == D2DERR_RECREATE_TARGET
        {
            // The graphics device was lost (driver update, remote desktop,
            // ...): drop the target and draw again with a new one.
            self.target = None;
            invalidate(hwnd);
        }
        // SAFETY: pairs with BeginPaint above.
        let _ = unsafe { EndPaint(hwnd, &raw const paint) };
    }

    fn render(&mut self, hwnd: HWND) -> windows::core::Result<()> {
        let target = if let Some(target) = &self.target {
            target.clone()
        } else {
            let target = self.create_target(hwnd)?;
            self.target = Some(target.clone());
            target
        };
        // SAFETY: starts drawing on our target; EndDraw below pairs with it.
        unsafe { target.BeginDraw() };
        let canvas = D2dCanvas::new(&target, &self.factory, &mut self.strokes, &mut self.text);
        if let Ok(mut canvas) = canvas {
            self.program.paint(&mut canvas);
        }
        // SAFETY: pairs with BeginDraw above; no tags wanted.
        unsafe { target.EndDraw(None, None) }
    }

    fn create_target(&self, hwnd: HWND) -> windows::core::Result<ID2D1HwndRenderTarget> {
        let (width, height) = client_pixels(hwnd);
        let dpi = f32::from(u16::try_from(self.dpi).unwrap_or(96));
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        };
        let hwnd_properties = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width, height },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        // SAFETY: both property structs outlive the call.
        unsafe {
            self.factory
                .CreateHwndRenderTarget(&raw const properties, &raw const hwnd_properties)
        }
    }
}

/// Registers the window class and creates the (still hidden) window, sized
/// for its monitor's DPI and with a dark title bar.
fn create_window<Model: 'static, Msg: Clone + Send + 'static>(
    config: &WindowConfig,
) -> Result<HWND, Error> {
    // SAFETY: asks for the handle of our own executable.
    let instance = unsafe { GetModuleHandleW(None)? };
    // SAFETY: loads a shared system cursor.
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW)? };
    let class_name = WINDOW_CLASS;
    let class = WNDCLASSEXW {
        cbSize: size_of_u32::<WNDCLASSEXW>(),
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(window_proc::<Model, Msg>),
        hInstance: instance.into(),
        hCursor: cursor,
        lpszClassName: class_name,
        ..Default::default()
    };
    // SAFETY: `class` is valid; its strings are static.
    if unsafe { RegisterClassExW(&raw const class) } == 0 {
        return Err(windows::core::Error::from_thread().into());
    }

    let title = HSTRING::from(config.title.as_str());
    // SAFETY: class and title are valid wide strings that outlive the call;
    // no parent, menu or creation data.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class_name,
            &title,
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            None,
            Some(instance.into()),
            None,
        )?
    };

    // SAFETY: plain query of our window.
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(1);
    let (width, height) = window_size_for_client(config.size, dpi)?;
    // SAFETY: `hwnd` is our window.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            width,
            height,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
    }
    style_title_bar(hwnd, &config.theme);
    Ok(hwnd)
}

/// Gives the window a dark title bar and border in the colors of `theme` and, on
/// Windows 11, the Mica material.
///
/// The caption color also wins over the "accent color on title bars" setting
/// of Windows, so the bar always blends with the window background. Older
/// Windows versions reject the attributes; the window then keeps the default
/// title bar, so errors are ignored.
fn style_title_bar(hwnd: HWND, theme: &Theme) {
    let dark = BOOL::from(true);
    set_dwm_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark);
    set_dwm_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &DWMSBT_MAINWINDOW);
    set_dwm_attribute(
        hwnd,
        DWMWA_CAPTION_COLOR,
        &to_colorref(theme.colors.background),
    );
    set_dwm_attribute(hwnd, DWMWA_TEXT_COLOR, &to_colorref(theme.colors.text));
    let border = blend_over(theme.colors.border, theme.colors.background);
    set_dwm_attribute(hwnd, DWMWA_BORDER_COLOR, &to_colorref(border));
}

/// Returns the opaque color `color` gives when painted over `background`.
fn blend_over(color: Color, background: Color) -> Color {
    let mix = |top: u8, bottom: u8| {
        let value = (u32::from(top) * u32::from(color.a)
            + u32::from(bottom) * (255 - u32::from(color.a)))
            / 255;
        u8::try_from(value).unwrap_or(u8::MAX)
    };
    Color::rgba(
        mix(color.r, background.r),
        mix(color.g, background.g),
        mix(color.b, background.b),
        255,
    )
}

/// Converts `color` to a Win32 `COLORREF` (`0x00BBGGRR`), ignoring alpha.
fn to_colorref(color: Color) -> COLORREF {
    COLORREF(u32::from(color.r) | u32::from(color.g) << 8 | u32::from(color.b) << 16)
}

fn set_dwm_attribute<T>(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) {
    let pointer = std::ptr::from_ref(value).cast::<c_void>();
    // SAFETY: `pointer` points to a live `T` of the size passed.
    let _ = unsafe { DwmSetWindowAttribute(hwnd, attribute, pointer, size_of_u32::<T>()) };
}

/// Returns the outer window size whose client area is `client` DIPs at
/// `dpi`.
fn window_size_for_client(client: Size, dpi: u32) -> Result<(i32, i32), Error> {
    let scale = f32::from(u16::try_from(dpi).unwrap_or(96)) / BASE_DPI;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: dips_to_pixels(client.width, scale),
        bottom: dips_to_pixels(client.height, scale),
    };
    // SAFETY: `rect` is a valid place for the result; the style is the
    // one every OmniGear window is created with.
    unsafe {
        AdjustWindowRectExForDpi(
            &raw mut rect,
            WS_OVERLAPPEDWINDOW,
            false,
            WINDOW_EX_STYLE::default(),
            dpi,
        )?;
    }
    Ok((rect.right - rect.left, rect.bottom - rect.top))
}

/// Runs the message loop until `WM_QUIT`.
fn message_loop() -> Result<(), Error> {
    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` is a valid place for the next message.
        let result = unsafe { GetMessageW(&raw mut msg, None, 0, 0) };
        match result.0 {
            0 => return Ok(()),
            -1 => return Err(windows::core::Error::from_thread().into()),
            _ => {
                // SAFETY: `msg` was filled in by GetMessageW.
                let _ = unsafe { TranslateMessage(&raw const msg) };
                // SAFETY: as above.
                unsafe { DispatchMessageW(&raw const msg) };
            }
        }
    }
}

/// The window procedure: hands messages to the [`WindowState`] stored in
/// the window, if any and if it is not busy.
extern "system" fn window_proc<Model: 'static, Msg: Clone + Send + 'static>(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: reads a value stored on our own window.
    let stored = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if let Ok(address) = usize::try_from(stored)
        && address != 0
    {
        let state = std::ptr::with_exposed_provenance::<RefCell<WindowState<Model, Msg>>>(address);
        // SAFETY: `run_app` stored this pointer to a live, boxed state and
        // clears it before the state is dropped (see `run_app`).
        let state = unsafe { &*state };
        // A message sent while another one is being handled (e.g. WM_SIZE
        // during SetWindowPos) finds the state borrowed and gets the
        // default handling.
        if let Ok(mut state) = state.try_borrow_mut()
            && let Some(result) = state.handle(hwnd, msg, wparam, lparam)
        {
            return result;
        }
    }
    // SAFETY: forwards the unchanged arguments Windows gave us.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Asks Windows to paint the whole window soon.
fn invalidate(hwnd: HWND) {
    // SAFETY: `hwnd` is our window; no rectangle means everything.
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

/// Returns the client area size in pixels.
fn client_pixels(hwnd: HWND) -> (u32, u32) {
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

/// Returns the event for window message `msg` if it takes a mouse press
/// away; losing the keyboard focus also drops digits typed into a field.
fn cancel_event(msg: u32) -> Option<InputEvent> {
    match msg {
        WM_KILLFOCUS => Some(InputEvent::FocusLost),
        WM_CAPTURECHANGED | WM_CANCELMODE => Some(InputEvent::PointerCancelled),
        _ => None,
    }
}

/// Maps a key to the UI's [`Key`]; `None` for keys the UI ignores.
fn key_from(wparam: WPARAM) -> Option<Key> {
    let code = u16::try_from(wparam.0).ok()?;
    match code {
        _ if code == VK_TAB.0 => {
            // SAFETY: plain query of the keyboard state of this thread.
            let shift_down = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
            Some(if shift_down { Key::BackTab } else { Key::Tab })
        }
        _ if code == VK_RETURN.0 => Some(Key::Activate),
        _ if code == VK_SPACE.0 => Some(Key::Space),
        _ if code == VK_ESCAPE.0 => Some(Key::Escape),
        _ if code == VK_LEFT.0 => Some(Key::Left),
        _ if code == VK_RIGHT.0 => Some(Key::Right),
        _ if code == VK_DOWN.0 => Some(Key::Down),
        _ if code == VK_UP.0 => Some(Key::Up),
        _ if code == VK_NEXT.0 => Some(Key::PageDown),
        _ if code == VK_PRIOR.0 => Some(Key::PageUp),
        _ if code == VK_HOME.0 => Some(Key::Home),
        _ if code == VK_END.0 => Some(Key::End),
        _ if code == VK_BACK.0 => Some(Key::Backspace),
        _ => None,
    }
}

/// Returns the character of a `WM_CHAR` message; `None` for control
/// characters (Enter, Tab, Escape and Backspace come as keys) and for
/// halves of a character outside the Basic Multilingual Plane, which no
/// field takes.
fn typed_character(wparam: WPARAM) -> Option<char> {
    let code = u32::try_from(wparam.0).ok()?;
    char::from_u32(code).filter(|character| !character.is_control())
}

/// Returns bits 16..32 of `value` as a signed number (e.g. wheel delta).
fn high_word(value: usize) -> i16 {
    let [_, _, low, high, ..] = value.to_le_bytes();
    i16::from_le_bytes([low, high])
}

/// Returns bits 0..16 of `lparam` (e.g. the hit-test code of
/// `WM_SETCURSOR`).
fn low_word_lparam(lparam: LPARAM) -> u32 {
    let [low, high, ..] = lparam.0.to_le_bytes();
    u32::from(u16::from_le_bytes([low, high]))
}

/// Returns the size of `T` for Windows' `cbSize` fields.
pub(crate) fn size_of_u32<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

/// Converts pixels to DIPs.
fn pixels_to_dips(pixels: u32, scale: f32) -> f32 {
    f32::from(u16::try_from(pixels).unwrap_or(u16::MAX)) / scale
}

/// Converts DIPs to whole pixels, rounding up.
#[expect(
    clippy::cast_possible_truncation,
    reason = "clamped to the i32 range of window sizes before the cast"
)]
fn dips_to_pixels(dips: f32, scale: f32) -> i32 {
    (dips * scale).ceil().clamp(0.0, 32_767.0) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_word_reads_negative_wheel_delta() {
        let wparam = 0xff88_0000_usize;

        assert_eq!(high_word(wparam), -120);
    }

    #[test]
    fn dips_to_pixels_rounds_up_at_scale() {
        assert_eq!(dips_to_pixels(100.0, 1.5), 150);
        assert_eq!(dips_to_pixels(10.1, 1.0), 11);
    }

    #[test]
    fn capture_loss_cancel_and_focus_loss_cancel_a_press() {
        assert_eq!(
            cancel_event(WM_CAPTURECHANGED),
            Some(InputEvent::PointerCancelled)
        );
        assert_eq!(
            cancel_event(WM_CANCELMODE),
            Some(InputEvent::PointerCancelled)
        );
        assert_eq!(cancel_event(WM_KILLFOCUS), Some(InputEvent::FocusLost));
        assert_eq!(cancel_event(WM_MOUSELEAVE), None);
    }

    #[test]
    fn key_from_maps_enter_to_activate_and_space_to_space() {
        assert_eq!(
            key_from(WPARAM(usize::from(VK_RETURN.0))),
            Some(Key::Activate)
        );
        assert_eq!(key_from(WPARAM(usize::from(VK_SPACE.0))), Some(Key::Space));
        assert_eq!(key_from(WPARAM(usize::from(VK_LEFT.0))), Some(Key::Left));
        assert_eq!(
            key_from(WPARAM(usize::from(VK_NEXT.0))),
            Some(Key::PageDown)
        );
        assert_eq!(key_from(WPARAM(usize::from(VK_END.0))), Some(Key::End));
        assert_eq!(
            key_from(WPARAM(usize::from(VK_BACK.0))),
            Some(Key::Backspace)
        );
        assert_eq!(key_from(WPARAM(0x41)), None);
    }

    #[test]
    fn typed_character_skips_control_characters() {
        assert_eq!(typed_character(WPARAM(usize::from(b'7'))), Some('7'));
        assert_eq!(typed_character(WPARAM(0x0105)), Some('ą'));
        for control in [0x08, 0x09, 0x0d, 0x1b] {
            assert_eq!(typed_character(WPARAM(control)), None, "{control:#x}");
        }
        // The first half of a surrogate pair is not a character.
        assert_eq!(typed_character(WPARAM(0xd83d)), None);
    }
}
