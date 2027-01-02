//! The app window: creation, message loop, painting and input.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use mygearpanel_ui::element::Identity;
use mygearpanel_ui::growth::content_dpi;
use mygearpanel_ui::program::{HINT_DELAY, SMOOTH_PICTURE};
use mygearpanel_ui::shell::{SessionState, ShellState, WidgetId, tray_needed, tray_tooltip};
use mygearpanel_ui::theme::Color;
use mygearpanel_ui::{
    Cursor, DoubleClick, Element, HeldKey, InputEvent, Key, Point, Program, Proxy, Size,
    TextMeasure, Theme,
};
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::StationsAndDesktops::{
    GetThreadDesktop, GetUserObjectInformationW, UOI_IO,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetSystemMetricsForDpi,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetDoubleClickTime, GetFocus, GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE,
    TRACKMOUSEEVENT, TrackMouseEvent, VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT,
    VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetForegroundWindow, GetMessageTime, GetMessageW,
    GetWindowLongPtrW, HTCLIENT, IDC_ARROW, IDC_HAND, IsIconic, IsWindow, IsWindowVisible,
    KillTimer, LoadCursorW, MINMAXINFO, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND,
    PBT_APMSUSPEND, PostMessageW, PostQuitMessage, RegisterClassExW, SM_CXDOUBLECLK,
    SM_CYDOUBLECLK, SPI_GETCLIENTAREAANIMATION, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetCursor, SetForegroundWindow,
    SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage,
    USER_TIMER_MINIMUM, WINDOW_EX_STYLE, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ENDSESSION, WM_ENTERMENULOOP, WM_ERASEBKGND, WM_EXITSIZEMOVE,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCDESTROY, WM_PAINT, WM_POWERBROADCAST, WM_SETCURSOR, WM_SETFOCUS, WM_SIZE,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
    WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};
use windows::core::{BOOL, HSTRING, PCWSTR, w};

use crate::Error;
use crate::held_keys::{
    KeyReader, KeyStroke, MessageClock, is_alt_f4, is_character, is_key_down, key_of_character,
    raw_key,
};
use crate::icon::WindowIcons;
use crate::paint::{
    PaintTarget, client_pixels, dips_to_pixels, dpi_scale, invalidate, pixels_to_dips, validate,
    window_dpi,
};
use crate::taskbar::{
    TaskbarWidgets, WM_APP_WIDGET, WidgetAction, is_taskbar_created, process_of, taskbar_created,
};
use crate::taskbar_watch::{Settling, TaskbarWatch, WM_APP_TASKBAR_CHANGED};
use crate::told::{self, Changes, Told, WM_APP_ACT, WM_APP_TELL, WM_APP_TOLD};
use crate::tray::{Tray, TrayAction, WM_APP_TRAY};
use crate::user_input::{UserInput, is_num_lock_on, send_input};

/// Class name of the app's window; a second instance finds the first one's
/// window by it.
pub(crate) const WINDOW_CLASS: PCWSTR = w!("MyGearPanelWindow");

/// Posted by [`Proxy::send`] to make the UI thread read new messages.
const WM_APP_WAKE: u32 = WM_APP + 1;
/// Posted by [`Shell::show_window`] to show the window once no message is
/// being handled, so the size messages of a restore reach the layout.
/// (`WM_APP + 2` is the tray icon's message, `WM_APP + 5` the taskbar
/// widgets', `WM_APP + 7` the taskbar watch's,
/// `WM_APP + 8` to `+ 10` those of [`crate::told`].)
const WM_APP_SHOW: u32 = WM_APP + 3;
/// Posted by [`Shell::hide_window`], so a show and a hide asked for in one
/// update keep their order.
const WM_APP_HIDE: u32 = WM_APP + 4;
/// Posted by [`crate::show_running_window`] of a second copy of the app,
/// after it brought the window to the front; becomes the shell state's
/// `on_shown_by_another_copy`.
pub(crate) const WM_APP_SHOWN_BY_ANOTHER_COPY: u32 = WM_APP + 6;
/// The app window's timer that hides the tray icon after a notification.
pub(crate) const NOTIFY_TIMER: usize = 1;
/// The app window's timer that places the taskbar widgets once more after
/// a change.
const SETTLE_TIMER: usize = 2;
/// How long after a change the taskbar widgets are placed once more, in
/// milliseconds.
const SETTLE_MS: u32 = 1_000;

/// Id of the timer that stands for a new taskbar missed while the window
/// was busy (see [`missed_timer`]).
const MISSED_TASKBAR_TIMER: usize = 3;

/// Id of the timer that stands for a display change missed while the window
/// was busy.
const MISSED_DISPLAY_TIMER: usize = 4;
/// Id of the timer that stands for a missed session lock while busy.
const MISSED_SESSION_LOCK_TIMER: usize = 5;
/// Id of the timer that stands for a missed session unlock while busy.
const MISSED_SESSION_UNLOCK_TIMER: usize = 6;
/// Id of the timer that stands for a missed system suspend while busy.
const MISSED_SUSPEND_TIMER: usize = 7;
/// Id of the timer that stands for a missed system resume while busy.
const MISSED_RESUME_TIMER: usize = 8;
/// Id of the timer that stands for a keyboard focus lost while busy.
const MISSED_FOCUS_TIMER: usize = 11;
/// How long it waits, in milliseconds: until then a recording goes on.
const MISSED_FOCUS_MS: u32 = 50;
/// The app window's timer that tries to add the tray icon again.
pub(crate) const TRAY_RETRY_TIMER: usize = 9;
/// The timer for the next picture of something that moves in the window.
const PICTURE_TIMER: usize = 10;
/// The timer for the popup of something that the mouse rests on. It fires once.
const HINT_TIMER: usize = 12;
/// The timer that paints the window again after a paint that failed.
const REPAINT_TIMER: usize = 13;

/// The virtual-key code of a key that no keyboard has. Start opens as a Windows key comes up with
/// no other key pressed meanwhile, so this one keeps it closed.
// Source: Microsoft, "Virtual-Key Codes": unassigned. That it keeps Start closed is not documented
// by Microsoft, but seen in our trial on Windows 11 (2027-01-02).
const CODE_OF_NO_KEY: u16 = 0xE8;

/// The timer that ends that a page takes every key. It runs only meanwhile and fires once.
const RAW_KEYS_TIMER: usize = 14;
/// Remembers a [`WM_APP_TOLD`] that came while the window was busy.
const MISSED_TOLD_TIMER: usize = 15;

/// "The mouse left the window" (winuser.h); defined here to avoid enabling
/// a whole API area of the `windows` crate for one constant.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// "The window lost the mouse capture" (winuser.h).
const WM_CAPTURECHANGED: u32 = 0x0215;
/// "Cancel any modal mouse state" (winuser.h), e.g. a dialog opened.
const WM_CANCELMODE: u32 = 0x001F;
/// "The window lost the keyboard focus" (winuser.h).
const WM_KILLFOCUS: u32 = 0x0008;
/// `NOTIFY_FOR_THIS_SESSION` for `WTSRegisterSessionNotification`.
const NOTIFY_FOR_THIS_SESSION: u32 = 0;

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
    /// Start with the window hidden, so only the taskbar widgets or the
    /// tray icon show; the app still runs.
    pub start_hidden: bool,
}

/// What `update` may do to the app's place in the desktop shell: show,
/// hide or close the window and notify the user.
///
/// It lives on the UI thread and cannot be sent to another one.
#[derive(Debug)]
pub struct Shell {
    /// The app window.
    hwnd: HWND,
    /// The tray icon, which shows notifications; `None` if it could not
    /// be made.
    tray: Option<Rc<RefCell<Tray>>>,
    /// Set once the window is closed for good.
    closed: Rc<Cell<bool>>,
    /// Window calls belong to the thread that made the window.
    _not_send: PhantomData<*const ()>,
}

impl Shell {
    /// Shows the window, restored if it was minimized, and brings it to the
    /// front, as soon as the current message is handled.
    pub fn show_window(&self) {
        // A failure means the window is gone; there is nothing to show.
        // SAFETY: posting a message never dereferences anything.
        let _ = unsafe { PostMessageW(Some(self.hwnd), WM_APP_SHOW, WPARAM(0), LPARAM(0)) };
    }

    /// Hides the window, as soon as the current message is handled; the
    /// app keeps running.
    pub fn hide_window(&self) {
        // A failure means the window is gone; there is nothing to hide.
        // SAFETY: posting a message never dereferences anything.
        let _ = unsafe { PostMessageW(Some(self.hwnd), WM_APP_HIDE, WPARAM(0), LPARAM(0)) };
    }

    /// Hides the window if the user works in it, otherwise shows it like
    /// [`Shell::show_window`], as soon as the current message is handled.
    /// Returns whether it shows the window.
    #[must_use]
    pub fn toggle_window(&self) -> bool {
        // SAFETY: plain query.
        let in_front = unsafe { GetForegroundWindow() } == self.hwnd;
        // The widget and tray menus bring the window to the foreground even
        // while it is hidden or minimized.
        // SAFETY: plain query of a window handle.
        let visible = unsafe { IsWindowVisible(self.hwnd) }.as_bool();
        // SAFETY: plain query of a window handle.
        let minimized = unsafe { IsIconic(self.hwnd) }.as_bool();
        let hide = in_front && visible && !minimized;
        if hide {
            self.hide_window();
        } else {
            self.show_window();
        }
        !hide
    }

    /// Returns the width in pixels of the monitor that the window is on, or nearest to;
    /// `None` if Windows does not tell.
    #[must_use]
    pub fn screen_width(&self) -> Option<u32> {
        // SAFETY: plain query of a window handle.
        let monitor = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: size_of_u32::<MONITORINFO>(),
            ..Default::default()
        };
        // SAFETY: `info` is a valid place for the result.
        let told = unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool();
        let width = info.rcMonitor.right - info.rcMonitor.left;
        told.then(|| u32::try_from(width).ok()).flatten()
    }

    /// Closes the window for good, which ends [`run_app`].
    pub fn quit(&self) {
        // Before the window goes: WM_DESTROY comes while `update` runs, so
        // it cannot reach the shell host.
        self.closed.set(true);
        // The tray icon goes while its owner window still exists.
        if let Some(tray) = &self.tray
            && let Ok(mut tray) = tray.try_borrow_mut()
        {
            tray.remove();
        }
        // Fails only if the window is already gone, which also ends the app.
        // SAFETY: `hwnd` is the app window of this thread.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }

    /// Shows a notification with `title` and `body` from the tray icon.
    pub fn notify(&self, title: &str, body: &str) {
        if let Some(tray) = &self.tray
            && let Ok(mut tray) = tray.try_borrow_mut()
        {
            tray.notify(title, body);
        }
    }
}

thread_local! {
    /// What [`on_session_end`] was given. Not in the [`WindowState`], which may be
    /// in use when Windows ends the session.
    static SESSION_END: Cell<Option<Box<dyn FnOnce()>>> = const { Cell::new(None) };
}

/// Registers what the app must finish when Windows signs out or shuts down while
/// the window of this thread runs ([`run_app`]). An installer that closes the app
/// counts too.
///
/// Windows may end the process as soon as `finish` returned, so [`run_app`]
/// mostly does not return then. It waits about five seconds for it.
pub fn on_session_end(finish: impl FnOnce() + 'static) {
    SESSION_END.set(Some(Box::new(finish)));
}

/// Opens a window showing `view(&model)` and runs until it is closed.
///
/// Clicks become messages for `update`. `start` runs once when the window
/// is shown, and `update` on every message; both get a [`Proxy`] they can
/// clone into worker threads to send messages back later; they are handled
/// on the UI thread like clicks. `update` also gets the [`Shell`].
///
/// After `start` and after every message, `shell(&model)` tells what the
/// desktop shell should show. Closing the window only hides it while
/// `close_to_background(&model)` is true; otherwise it ends the app.
///
/// # Errors
///
/// Returns [`Error::Windows`] if the window or Direct2D cannot be created.
pub fn run_app<Model, Msg>(
    config: &WindowConfig,
    model: Model,
    start: impl FnOnce(&Proxy<Msg>),
    mut update: impl FnMut(&mut Model, Msg, &Proxy<Msg>, &Shell) + 'static,
    view: impl Fn(&Model) -> Element<Msg> + 'static,
    shell: impl Fn(&Model) -> ShellState<Msg> + 'static,
    close_to_background: impl Fn(&Model) -> bool + 'static,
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

    let tray = Tray::new(hwnd, config.icon).map(|tray| Rc::new(RefCell::new(tray)));
    let update_proxy = proxy.clone();
    let closed = Rc::new(Cell::new(false));
    let update_shell = Shell {
        hwnd,
        tray: tray.clone(),
        closed: Rc::clone(&closed),
        _not_send: PhantomData,
    };
    let updated = Rc::new(Cell::new(false));
    let program = Program::new(
        model,
        {
            let updated = Rc::clone(&updated);
            move |model: &mut Model, msg| {
                update(model, msg, &update_proxy, &update_shell);
                updated.set(true);
            }
        },
        view,
        config.theme.clone(),
    );
    let hooks = ShellHooks {
        shell: Box::new(shell),
        close_to_background: Box::new(close_to_background),
        updated,
        closed,
    };
    let shell_host = ShellHost {
        hwnd,
        current: None,
        tray,
        widgets: TaskbarWidgets::new(hwnd, &config.theme),
        fitted: Vec::new(),
        watch: TaskbarWatch::new(hwnd),
        settling: Settling::default(),
    };
    let state = match WindowState::new(program, receiver, hooks, shell_host, config) {
        Ok(state) => state,
        Err(err) => {
            // SAFETY: the window belongs to this thread and holds no state.
            let _ = unsafe { DestroyWindow(hwnd) };
            return Err(err);
        }
    };
    let state = Box::new(RefCell::new(state));
    let address = std::ptr::from_ref(&*state)
        .expose_provenance()
        .cast_signed();
    // SAFETY: `state` is boxed, so its address is stable, and it outlives
    // the window: the window is destroyed (and the pointer cleared at
    // WM_NCDESTROY) before `state` is dropped at the end of this function.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, address) };

    state.borrow_mut().resize(hwnd);
    state.borrow_mut().update_icons(hwnd);
    // Receive session lock/unlock notifications on this window so OLED updates
    // pause while the screen is locked (failure is non-fatal).
    // SAFETY: `hwnd` is our valid top-level window.
    let session_registered =
        unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) }.is_ok();
    state.borrow_mut().session.registered = session_registered;
    // The window is created without `WS_VISIBLE`, so a hidden start has
    // nothing to do. Calling `ShowWindow(SW_HIDE)` would be wrong: the first
    // `ShowWindow` call of a process takes its command from the way the
    // process was started, not from the argument.
    if !config.start_hidden {
        // SAFETY: `hwnd` is our window; the return value is the previous
        // visibility, not an error.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
    }
    start(&proxy);
    {
        let mut state = state.borrow_mut();
        state.update_shell();
        state.follow_visibility(hwnd);
        state.follow_focus(hwnd);
    }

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

/// Tells what the desktop shell should show for a model.
type ShellView<Model, Msg> = Box<dyn Fn(&Model) -> ShellState<Msg>>;

/// The app's answers about the desktop shell, given to [`run_app`].
struct ShellHooks<Model, Msg> {
    /// What the shell should show for a model.
    shell: ShellView<Model, Msg>,
    /// Whether closing the window only hides it.
    close_to_background: Box<dyn Fn(&Model) -> bool>,
    /// Set by the program's update, so the shell is asked again.
    updated: Rc<Cell<bool>>,
    /// Set once the window is closed for good; the shell is then left as
    /// it is.
    closed: Rc<Cell<bool>>,
}

/// Keeps the desktop shell (tray icon, taskbar widgets) in step with the
/// last [`ShellState`].
struct ShellHost<Msg> {
    /// The app window, which gets the timer messages.
    hwnd: HWND,
    /// What the shell shows now.
    current: Option<ShellState<Msg>>,
    /// The tray icon; `None` if it could not be made.
    tray: Option<Rc<RefCell<Tray>>>,
    /// The battery widgets on the taskbar.
    widgets: TaskbarWidgets,
    /// Ids of the fitting widgets the tray was last updated for.
    fitted: Vec<WidgetId>,
    /// Tells when the widgets must be placed again.
    watch: TaskbarWatch,
    /// Decides when to place them once more after a change.
    settling: Settling,
}

impl<Msg: Clone> ShellHost<Msg> {
    /// Shows `state`, drawing the widgets with `theme`.
    fn show(&mut self, state: ShellState<Msg>, theme: &Theme) {
        // Without widgets nothing has to wake the app.
        self.watch.watch(!state.widgets.is_empty());
        if state.widgets.is_empty() {
            self.settling.stop();
            stop_timer(self.hwnd, SETTLE_TIMER);
        }
        self.fitted = self.widgets.update(&state.widgets, theme);
        self.current = Some(state);
        self.update_tray();
    }

    /// Whether the shell shows widgets, or would if they fitted.
    fn has_widgets(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|state| !state.widgets.is_empty())
    }

    /// Places the widgets again and follows the taskbar with everything
    /// else that depends on it.
    fn place_widgets(&mut self) {
        self.widgets.place_again();
        // There may be a new taskbar.
        self.watch.watch(true);
        // The taskbar's DPI may change without the app window's.
        if let Some(tray) = &self.tray
            && let Ok(mut tray) = tray.try_borrow_mut()
        {
            tray.follow_taskbar_dpi();
        }
    }

    /// Shows or hides the tray icon for the widgets that fit on the
    /// taskbar, and lists the others in its tooltip. While the taskbar is
    /// hidden the last fit counts (see [`TaskbarWidgets::fitted`]).
    fn update_tray(&self) {
        let (Some(tray), Some(state)) = (&self.tray, &self.current) else {
            return;
        };
        let Ok(mut tray) = tray.try_borrow_mut() else {
            return;
        };
        let requested: Vec<WidgetId> = state.widgets.iter().map(|widget| widget.id).collect();
        let tooltip = tray_tooltip(
            &state.tray_title,
            &state.tray_lines,
            &state.tray_more,
            &self.fitted,
        );
        let menu: Vec<&str> = state.menu.iter().map(|item| item.label.as_str()).collect();
        tray.update(tray_needed(&requested, &self.fitted), &tooltip, &menu);
    }

    /// Removes the tray icon for good, while the window still exists.
    fn remove_tray(&self) {
        if let Some(tray) = &self.tray
            && let Ok(mut tray) = tray.try_borrow_mut()
        {
            tray.remove();
        }
    }

    /// Handles a window message meant for the shell; returns the message
    /// for `update` that the user's choice sends.
    fn handle(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<Msg> {
        if msg == WM_APP_SHOWN_BY_ANOTHER_COPY {
            return self
                .current
                .as_ref()
                .map(|state| state.on_shown_by_another_copy.clone());
        }
        // A message missed while the window was busy comes now. Its own
        // parameters are lost, but nothing here reads them.
        let msg = if msg == WM_TIMER
            && let Some(missed) = missed_message(wparam.0)
        {
            stop_timer(self.hwnd, wparam.0);
            missed
        } else {
            msg
        };
        let chosen = self
            .handle_tray(msg, wparam, lparam)
            .or_else(|| self.handle_widgets(msg, wparam, lparam));
        // Any of the messages above may have moved the widgets.
        if self.widgets.fitted() != self.fitted {
            self.fitted = self.widgets.fitted().to_vec();
            self.update_tray();
        }
        chosen
    }

    /// Lets the tray icon handle `msg`.
    fn handle_tray(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<Msg> {
        let action = self
            .tray
            .as_ref()?
            .try_borrow_mut()
            .ok()?
            .handle(msg, wparam, lparam)?;
        let state = self.current.as_ref()?;
        match action {
            TrayAction::Click => Some(state.on_tray_click.clone()),
            TrayAction::Menu(index) => state.menu.get(index).map(|item| item.msg.clone()),
        }
    }

    /// Lets the taskbar widgets handle `msg`: their clicks, a new taskbar
    /// and the moments the taskbar may have moved.
    fn handle_widgets(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<Msg> {
        match msg {
            WM_APP_TASKBAR_CHANGED => {
                self.watch.acknowledge();
                if self.has_widgets() && self.settling.on_change() {
                    self.place_widgets();
                    start_timer(self.hwnd, SETTLE_TIMER);
                }
                None
            }
            WM_TIMER if wparam.0 == SETTLE_TIMER => {
                // A change that came while the window was busy is still
                // unread (see `window_proc`).
                self.watch.acknowledge();
                if !self.settling.on_timer() {
                    stop_timer(self.hwnd, SETTLE_TIMER);
                }
                if self.has_widgets() {
                    self.place_widgets();
                }
                None
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE if self.has_widgets() => {
                self.place_widgets();
                if self.settling.on_change() {
                    start_timer(self.hwnd, SETTLE_TIMER);
                }
                None
            }
            _ if is_taskbar_created(msg) => {
                self.widgets.recreate();
                if self.has_widgets() {
                    self.watch.watch(true);
                    if self.settling.on_change() {
                        start_timer(self.hwnd, SETTLE_TIMER);
                    }
                }
                None
            }
            WM_APP_WIDGET => {
                let state = self.current.as_ref()?;
                let menu: Vec<String> = state.menu.iter().map(|item| item.label.clone()).collect();
                match self.widgets.handle(msg, wparam, lparam, &menu)? {
                    WidgetAction::Click(id) => state
                        .widgets
                        .iter()
                        .find(|widget| widget.id == id)
                        .map(|widget| widget.on_click.clone()),
                    WidgetAction::Menu(_, index) => {
                        state.menu.get(index).map(|item| item.msg.clone())
                    }
                }
            }
            _ => None,
        }
    }
}

/// Starts the timer `id` of window `hwnd`; it fires every [`SETTLE_MS`], or
/// every [`MISSED_FOCUS_MS`] for a missed loss of the keyboard focus.
fn start_timer(hwnd: HWND, id: usize) {
    let pause = if id == MISSED_FOCUS_TIMER {
        MISSED_FOCUS_MS
    } else {
        SETTLE_MS
    };
    // SAFETY: `hwnd` is our window; no callback, so it gets WM_TIMER.
    unsafe { SetTimer(Some(hwnd), id, pause, None) };
}

/// Stops the timer `id` of window `hwnd`.
fn stop_timer(hwnd: HWND, id: usize) {
    // Fails only if the timer is not running.
    // SAFETY: `hwnd` is our window.
    let _ = unsafe { KillTimer(Some(hwnd), id) };
}

/// Returns the timer that remembers `msg` when it comes while the window
/// is busy, for the messages that must not get lost. The tray icon needs
/// them too: Explorer forgets it when it restarts.
fn missed_timer(msg: u32) -> Option<usize> {
    match msg {
        WM_APP_TASKBAR_CHANGED => Some(SETTLE_TIMER),
        WM_DISPLAYCHANGE => Some(MISSED_DISPLAY_TIMER),
        WM_KILLFOCUS => Some(MISSED_FOCUS_TIMER),
        _ if is_taskbar_created(msg) => Some(MISSED_TASKBAR_TIMER),
        _ => None,
    }
}

/// Returns the message for the shell that `timer` remembers. [`SETTLE_TIMER`]
/// and [`MISSED_FOCUS_TIMER`] have none: they do the work themselves.
fn missed_message(timer: usize) -> Option<u32> {
    match timer {
        MISSED_TASKBAR_TIMER => Some(taskbar_created()),
        MISSED_DISPLAY_TIMER => Some(WM_DISPLAYCHANGE),
        _ => None,
    }
}

/// Returns `(timer_to_start, opposing_timer_to_cancel)` for a session lock,
/// unlock, suspend or resume message that arrived while the window state was
/// borrowed, so the latest state transition is replayed once it is free.
fn missed_session_timer(msg: u32, wparam: WPARAM) -> Option<(usize, usize)> {
    match msg {
        WM_WTSSESSION_CHANGE => match u32::try_from(wparam.0).ok() {
            Some(WTS_SESSION_LOCK) => {
                Some((MISSED_SESSION_LOCK_TIMER, MISSED_SESSION_UNLOCK_TIMER))
            }
            Some(WTS_SESSION_UNLOCK) => {
                Some((MISSED_SESSION_UNLOCK_TIMER, MISSED_SESSION_LOCK_TIMER))
            }
            _ => None,
        },
        WM_POWERBROADCAST => match u32::try_from(wparam.0).ok() {
            Some(PBT_APMSUSPEND) => Some((MISSED_SUSPEND_TIMER, MISSED_RESUME_TIMER)),
            Some(PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => {
                Some((MISSED_RESUME_TIMER, MISSED_SUSPEND_TIMER))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Returns the `(msg, wparam)` remembered by a missed session/power timer.
fn missed_session_message(timer: usize) -> Option<(u32, WPARAM)> {
    match timer {
        MISSED_SESSION_LOCK_TIMER => {
            Some((WM_WTSSESSION_CHANGE, WPARAM(WTS_SESSION_LOCK as usize)))
        }
        MISSED_SESSION_UNLOCK_TIMER => {
            Some((WM_WTSSESSION_CHANGE, WPARAM(WTS_SESSION_UNLOCK as usize)))
        }
        MISSED_SUSPEND_TIMER => Some((WM_POWERBROADCAST, WPARAM(PBT_APMSUSPEND as usize))),
        MISSED_RESUME_TIMER => Some((WM_POWERBROADCAST, WPARAM(PBT_APMRESUMEAUTOMATIC as usize))),
        _ => None,
    }
}

/// Tracks desktop lock and system sleep state so each change of the state fires once.
#[derive(Default)]
struct SessionPause {
    registered: bool,
    locked: bool,
    suspended: bool,
}

impl SessionPause {
    const fn state(&self) -> SessionState {
        if self.suspended {
            SessionState::Asleep
        } else if self.locked {
            SessionState::Locked
        } else {
            SessionState::Active
        }
    }

    const fn is_paused(&self) -> bool {
        !self.state().is_active()
    }

    /// Returns whether the session runs again after it `was_paused`.
    const fn has_resumed(&self, was_paused: bool) -> bool {
        was_paused && !self.is_paused()
    }

    /// Updates lock/suspend flags from `(msg, wparam)` and returns the
    /// Win32 `LRESULT` if `msg` is a session or power broadcast.
    fn apply(&mut self, msg: u32, wparam: WPARAM) -> Option<LRESULT> {
        match msg {
            WM_WTSSESSION_CHANGE => {
                match u32::try_from(wparam.0).ok() {
                    Some(WTS_SESSION_LOCK) => self.locked = true,
                    Some(WTS_SESSION_UNLOCK) => self.locked = false,
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_POWERBROADCAST => {
                match u32::try_from(wparam.0).ok() {
                    Some(PBT_APMSUSPEND) => self.suspended = true,
                    Some(PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => {
                        self.suspended = false;
                    }
                    _ => {}
                }
                Some(LRESULT(1))
            }
            _ => None,
        }
    }
}

/// Everything the window procedure needs, owned by [`run_app`].
struct WindowState<Model, Msg> {
    program: Program<Model, Msg>,
    receiver: Receiver<Msg>,
    hooks: ShellHooks<Model, Msg>,
    shell_host: ShellHost<Msg>,
    painter: PaintTarget,
    min_size: Size,
    icon: Option<u16>,
    /// The icons the window shows; kept alive until they are replaced.
    icons: Option<WindowIcons>,
    /// The scale of the screen: for the window itself, its frame and its icons.
    dpi: u32,
    /// The scale of what the window shows, which a large window makes larger ([`content_dpi`]):
    /// for the layout, the mouse and the paint. Only [`WindowState::resize`] changes it.
    content_dpi: u32,
    tracking_mouse: bool,
    session: SessionPause,
    /// Whether the app was last told that the window is on the screen.
    visible: bool,
    /// Whether the app was last told that the window has the keyboard focus.
    focused: bool,
    /// When the state was made: presses of the mouse button are timed from here.
    started: Instant,
    /// Up to when what moves was moved on, while [`PICTURE_TIMER`] runs.
    picture_since: Option<Instant>,
    /// The same from an event or the timer until the paint after it, which starts the
    /// timer: the time that the paint takes counts too.
    moved_at: Option<Instant>,
    /// What the mouse rests on while [`HINT_TIMER`] runs.
    hint: Option<Identity>,
    /// The keys that are down.
    keys: KeyReader,
    /// Tells whether a key with a virtual-key code is down: [`is_key_down`], but in a test.
    is_key_down: fn(u16) -> bool,
    /// Sends keys to Windows: [`send_input`], but in a test.
    send_input: fn(&[UserInput]) -> Result<(), Error>,
    /// While the page takes every key ([`Element::on_raw_key`]): the clock for them.
    raw_keys: Option<MessageClock>,
    /// Since another program asked what the window shows.
    told: Option<Told>,
}

impl<Model, Msg: Clone> WindowState<Model, Msg> {
    fn new(
        program: Program<Model, Msg>,
        receiver: Receiver<Msg>,
        hooks: ShellHooks<Model, Msg>,
        shell_host: ShellHost<Msg>,
        config: &WindowConfig,
    ) -> Result<Self, Error> {
        let mut painter = PaintTarget::new(&config.theme)?;
        // Not on the screen yet (see `tell_visibility`).
        painter.text().keep_layouts(false);
        Ok(Self {
            program,
            receiver,
            hooks,
            shell_host,
            painter,
            min_size: config.min_size,
            icon: config.icon,
            icons: None,
            dpi: 96,
            content_dpi: 96,
            tracking_mouse: false,
            session: SessionPause::default(),
            visible: false,
            focused: false,
            started: Instant::now(),
            picture_since: None,
            moved_at: None,
            hint: None,
            keys: KeyReader::default(),
            is_key_down,
            send_input,
            raw_keys: None,
            told: None,
        })
    }

    /// Handles session lock/unlock and sleep/resume window messages, plus
    /// missed-session timers replayed once the window state is free.
    fn handle_session_message(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM) -> Option<LRESULT> {
        let (msg, wparam, override_result) = if msg == WM_TIMER
            && let Some((replayed_msg, replayed_wparam)) = missed_session_message(wparam.0)
        {
            stop_timer(hwnd, wparam.0);
            (replayed_msg, replayed_wparam, Some(LRESULT(0)))
        } else {
            (msg, wparam, None)
        };
        let before = self.session.state();
        let result = self.session.apply(msg, wparam)?;
        // A directly delivered message supersedes any pending missed timer
        // of the same category.
        match msg {
            WM_WTSSESSION_CHANGE => {
                stop_timer(hwnd, MISSED_SESSION_LOCK_TIMER);
                stop_timer(hwnd, MISSED_SESSION_UNLOCK_TIMER);
            }
            WM_POWERBROADCAST => {
                stop_timer(hwnd, MISSED_SUSPEND_TIMER);
                stop_timer(hwnd, MISSED_RESUME_TIMER);
            }
            _ => {}
        }
        let state_now = self.session.state();
        if !state_now.is_active() {
            self.forget_keys(hwnd);
        }
        if before != state_now {
            let event = self
                .shell_host
                .current
                .as_ref()
                .and_then(|shell| match state_now {
                    SessionState::Active => shell.on_session_resumed.clone(),
                    SessionState::Locked => shell.on_session_locked.clone(),
                    SessionState::Asleep => shell.on_session_asleep.clone(),
                });
            if let Some(event) = event {
                self.dispatch(event);
            }
        }
        if self.session.has_resumed(!before.is_active()) {
            // Only a paint starts the timer for what moves.
            invalidate(hwnd);
        }
        Some(override_result.unwrap_or(result))
    }

    /// Shows the window in front of the others.
    fn show(&mut self, hwnd: HWND) {
        bring_to_front(hwnd);
        // Restoring a minimized window sends WM_SIZE while the state is
        // borrowed; lay out again here instead.
        self.resize(hwnd);
        self.follow_visibility(hwnd);
        self.follow_focus(hwnd);
    }

    /// Hides the window; the app keeps running.
    fn hide(&mut self, hwnd: HWND) {
        // SAFETY: `hwnd` is our window; the result is the earlier
        // visibility, not an error.
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        self.follow_visibility(hwnd);
        self.follow_focus(hwnd);
    }

    /// Tells the app when the window came on the screen or left it. A window that
    /// is not there gives its graphics back: the threads of the graphics driver
    /// wake many times a second as long as anything is held.
    fn follow_visibility(&mut self, hwnd: HWND) {
        let visible = is_on_screen(hwnd);
        self.tell_visibility(hwnd, visible);
        // Also when the app knew: a window that another copy showed may have
        // painted before that was told.
        if !visible {
            self.painter.release();
            self.moved_at = None;
        }
    }

    /// Tells the app whether the window is on the screen, unless it knows.
    fn tell_visibility(&mut self, hwnd: HWND, visible: bool) {
        if visible == self.visible || self.hooks.closed.get() {
            return;
        }
        // Before the first shell state nobody can be told; `run_app` asks
        // again after it.
        let Some(state) = &self.shell_host.current else {
            return;
        };
        self.visible = visible;
        // Nothing is held for a window that nobody sees.
        self.painter.text().keep_layouts(visible);
        let event = if visible {
            state.on_window_visible.clone()
        } else {
            state.on_window_hidden.clone()
        };
        if !visible {
            // No popup for the mouse waits or stays open, and no paint comes that
            // would stop its timer.
            self.program
                .handle(InputEvent::PointerLeft, self.painter.text());
            self.wait_for_hint(hwnd);
            self.forget_keys(hwnd);
        }
        if let Some(event) = event {
            self.dispatch(event);
        }
    }

    /// Takes the mouse press away that window message `msg` ends.
    fn cancel(&mut self, hwnd: HWND, msg: u32) {
        if let Some(event) = cancel_event(msg) {
            self.input(hwnd, event);
        }
        if msg == WM_KILLFOCUS {
            // The program did with the event above.
            self.keys.clear();
            self.tell_focus(hwnd, false);
        }
    }

    /// Shows the keys that go down and come up on the drawings of keyboards, from the
    /// messages of this window alone, or hands them to a page that takes every key. Returns
    /// whether that is all that the message `msg` does; otherwise what a key does is handled
    /// apart from that.
    fn follow_keys(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        let takes = self.raw_keys.is_some();
        if is_character(msg) {
            let key = key_of_character(lparam);
            return takes || key.is_some_and(|key| self.keys.is_taken(key));
        }
        let now = Instant::now();
        let (changes, at, is_taken) = match msg {
            WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
                // Left over from before: nobody would tell when such a key comes up.
                if !self.focused || self.session.is_paused() {
                    return takes;
                }
                // SAFETY: plain query without arguments.
                let time = unsafe { GetMessageTime() }.cast_unsigned();
                let Some(stroke) = KeyStroke::read(msg, wparam, lparam, time, is_num_lock_on())
                else {
                    return takes;
                };
                if takes && stroke.is_windows_press() {
                    let tap =
                        [UserInput::KeyDown, UserInput::KeyUp].map(|half| half(CODE_OF_NO_KEY));
                    // Without it Start may open, which harms nothing.
                    let _ = (self.send_input)(&tap);
                }
                let was_taken = self.keys.is_taken(stroke.key());
                if takes && !was_taken && is_alt_f4(msg, wparam) {
                    return false;
                }
                let is_old = self.keys.is_old_press(stroke);
                let mut changes = self.keys.read(stroke, now, self.is_key_down);
                let clock = self.raw_keys.as_mut();
                let at = clock.map_or(now, |clock| clock.at(stroke.time(), now));
                if takes {
                    self.keys.take_all();
                    // It was pressed before the window or the page heard of it.
                    if is_old {
                        changes.retain(|change| !matches!(change, HeldKey::Down(_)));
                    }
                }
                (changes, at, takes || was_taken)
            }
            // The menu gets the messages from now on.
            WM_ENTERMENULOOP => (self.keys.release_all(now), now, false),
            // The release may have gone to a menu, to the mouse that moved the window, or
            // to the screen of Ctrl+Alt+Del.
            WM_MOUSEMOVE | WM_EXITSIZEMOVE | WM_APP_TRAY | WM_APP_WIDGET => {
                (self.keys.check(now, self.is_key_down), now, false)
            }
            _ => return false,
        };
        for change in changes {
            if !takes {
                self.input(hwnd, InputEvent::Held(change));
            } else if let Some(key) = raw_key(change, at) {
                self.input(hwnd, InputEvent::RawKey(key));
            }
        }
        is_taken
    }

    /// Follows whether the page takes every key, after the model changed. The timer is the
    /// only one for that.
    fn follow_raw_keys(&mut self, hwnd: HWND) {
        let longest = self.program.longest_raw_keys();
        if longest.is_some() == self.raw_keys.is_some() {
            return;
        }
        self.raw_keys = longest.map(|_| MessageClock::default());
        let Some(longest) = longest else {
            stop_timer(hwnd, RAW_KEYS_TIMER);
            return;
        };
        // They do nothing else when they come up, e.g. open the menu.
        self.keys.take_all();
        let pause = u32::try_from(longest.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: `hwnd` is our window; no callback, so it gets WM_TIMER.
        unsafe { SetTimer(Some(hwnd), RAW_KEYS_TIMER, pause, None) };
    }

    /// Lets all keys come up on the drawings: from now on nobody tells when they do.
    fn forget_keys(&mut self, hwnd: HWND) {
        self.keys.clear();
        self.input(hwnd, InputEvent::Held(HeldKey::AllLost));
    }

    /// Handles the timer for a keyboard focus that was lost while the window
    /// was busy, also if the focus is back since. Returns whether `msg` is it.
    fn handle_missed_focus(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM) -> bool {
        let is_missed = msg == WM_TIMER && wparam.0 == MISSED_FOCUS_TIMER;
        if is_missed {
            self.cancel(hwnd, WM_KILLFOCUS);
            self.follow_focus(hwnd);
        }
        is_missed
    }

    /// Tells the app when the window got or lost the keyboard focus. The
    /// messages about it are missed while the window is busy, e.g. while it is
    /// being shown or a menu is open.
    fn follow_focus(&mut self, hwnd: HWND) {
        if has_focus(hwnd) {
            self.tell_focus(hwnd, true);
        } else if self.focused && !self.hooks.closed.get() {
            // The program has not heard of the loss either.
            self.cancel(hwnd, WM_KILLFOCUS);
        }
    }

    /// Tells the app whether the window is `focused`, unless it knows.
    fn tell_focus(&mut self, hwnd: HWND, focused: bool) {
        if !focused {
            // A missed loss is told now, or was before.
            stop_timer(hwnd, MISSED_FOCUS_TIMER);
        }
        if focused == self.focused || self.hooks.closed.get() {
            return;
        }
        // As in `tell_visibility`.
        let Some(state) = &self.shell_host.current else {
            return;
        };
        self.focused = focused;
        let event = if focused {
            state.on_focus_gained.clone()
        } else {
            state.on_focus_lost.clone()
        };
        if let Some(event) = event {
            self.dispatch(event);
            invalidate(hwnd);
        }
    }

    /// Hands what the shell should show for the current model to the shell
    /// host, unless the window is closed for good.
    fn update_shell(&mut self) {
        self.hooks.updated.set(false);
        if self.hooks.closed.get() {
            return;
        }
        let state = (self.hooks.shell)(self.program.model());
        self.shell_host.show(state, self.program.theme());
    }

    /// Updates the shell if a message changed the model since the last time.
    fn update_shell_if_updated(&mut self) {
        if self.hooks.updated.get() {
            self.update_shell();
        }
    }

    /// Hands `msg` to `update`, then updates the shell.
    fn dispatch(&mut self, msg: Msg) {
        self.program.dispatch(msg, self.painter.text());
        self.follow_raw_keys(self.shell_host.hwnd);
        self.update_shell_if_updated();
    }

    /// Handles the messages sent through the [`Proxy`] and paints again,
    /// unless one of them (or an earlier one) closed the window for good.
    fn read_proxy(&mut self, hwnd: HWND) {
        // Some messages are only for a window with the keyboard focus.
        self.follow_focus(hwnd);
        while !self.hooks.closed.get()
            && let Ok(msg) = self.receiver.try_recv()
        {
            self.dispatch(msg);
        }
        if !self.hooks.closed.get() {
            invalidate(hwnd);
        }
    }

    /// Unregisters session notifications and tears down the tray on window destroy.
    fn on_destroy(&mut self, hwnd: HWND) {
        if self.session.registered {
            self.session.registered = false;
            // SAFETY: `hwnd` was registered with `WTSRegisterSessionNotification`.
            let _ = unsafe { WTSUnRegisterSessionNotification(hwnd) };
        }
        self.hooks.closed.set(true);
        self.shell_host.remove_tray();
    }

    /// Handles one window message; `None` passes it to `DefWindowProcW`.
    fn handle(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        if let Some(chosen) = self.shell_host.handle(msg, wparam, lparam) {
            self.dispatch(chosen);
        }
        if let Some(result) = self.handle_session_message(hwnd, msg, wparam) {
            return Some(result);
        }
        match msg {
            _ if self.follow_keys(hwnd, msg, wparam, lparam) => Some(LRESULT(0)),
            WM_APP_TRAY | WM_APP_WIDGET => {
                // The context menu's modal loop passed the wakes and paints that
                // came meanwhile to the default handling; catch up on them.
                self.read_proxy(hwnd);
                // So did the messages about the size.
                self.follow_visibility(hwnd);
                Some(LRESULT(0))
            }
            WM_CLOSE if (self.hooks.close_to_background)(self.program.model()) => {
                self.hide(hwnd);
                Some(LRESULT(0))
            }
            WM_APP_SHOW => {
                self.show(hwnd);
                Some(LRESULT(0))
            }
            WM_APP_HIDE => {
                self.hide(hwnd);
                Some(LRESULT(0))
            }
            WM_DESTROY => {
                // Closed without `Shell::quit`, e.g. with close to the
                // background turned off.
                self.on_destroy(hwnd);
                Some(LRESULT(0))
            }
            WM_PAINT => {
                self.paint(hwnd);
                Some(LRESULT(0))
            }
            _ if self.handle_missed_focus(hwnd, msg, wparam) => Some(LRESULT(0)),
            _ if self.handle_picture_message(hwnd, msg, wparam) => Some(LRESULT(0)),
            // The whole client area is painted by Direct2D; erasing it
            // first would only flicker. Until the first frame the default
            // handling fills it with the background color of the class.
            WM_ERASEBKGND if self.painter.has_target() => Some(LRESULT(1)),
            WM_SIZE => {
                self.resize(hwnd);
                self.follow_visibility(hwnd);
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
                self.cancel(hwnd, msg);
                // The default handling still runs (it releases the capture).
                None
            }
            WM_MOUSEWHEEL => {
                self.input(hwnd, wheel_event(wparam));
                Some(LRESULT(0))
            }
            WM_KEYDOWN => {
                let event = key_event(wparam, lparam)?;
                self.input(hwnd, event);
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
                self.read_proxy(hwnd);
                Some(LRESULT(0))
            }
            _ => self.handle_question(hwnd, msg),
        }
    }

    /// Handles the messages of the providers in [`crate::told`].
    fn handle_question(&mut self, hwnd: HWND, msg: u32) -> Option<LRESULT> {
        match msg {
            WM_APP_TELL => {
                told::describe(&self.program, self.content_dpi);
                Some(LRESULT(1))
            }
            WM_APP_ACT => {
                self.act(hwnd);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    /// Returns whether the window can answer a program that asks what it shows, and prepares
    /// that at the first question. A window that closes does not answer.
    fn can_answer(&mut self, hwnd: HWND) -> bool {
        if self.hooks.closed.get() {
            return false;
        }
        if self.told.is_none() {
            self.told = Told::new(hwnd).ok();
        }
        self.told.is_some()
    }

    /// Looks, after a message, whether the page may have news for a program that reads it.
    fn follow_page(&mut self) {
        if let Some(told) = &mut self.told {
            told.follow(self.focused, self.program.revision());
        }
    }

    /// Returns what there is to tell by itself, see [`Told::changes`].
    fn changes(&mut self, is_heard: bool) -> Option<Changes> {
        let told = self.told.as_mut()?;
        told.changes(&self.program, self.content_dpi, is_heard)
    }

    /// Returns how many pixels one DIP of the content is.
    fn scale(&self) -> f32 {
        dpi_scale(self.content_dpi)
    }

    /// Returns what counts as a double click on the content.
    fn double_click(&self) -> DoubleClick {
        double_click(self.dpi, self.scale())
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
        // Whether something goes down or begins to move now for a moment, which counts from
        // now, not from the last picture, and may need the next one sooner than the timer
        // that runs.
        let is_timed = match event {
            InputEvent::PointerReleased(_) | InputEvent::Key(_) | InputEvent::KeyRepeat(_) => true,
            InputEvent::Held(HeldKey::Up { key, .. }) => self.program.is_key_down(key),
            InputEvent::Held(HeldKey::Down(key)) => self.program.shows_key(key),
            _ => false,
        };
        let started = self.started;
        let is_press = matches!(event, InputEvent::PointerPressed(_));
        let double_click = is_press.then(|| self.double_click());
        self.use_page(hwnd, is_timed, |program, text| {
            if let Some(double_click) = double_click {
                program.catch_up(started.elapsed());
                program.set_double_click(double_click);
            }
            program.handle(event, text)
        });
        self.set_cursor();
    }

    /// Does what the programs that read the page asked for.
    fn act(&mut self, hwnd: HWND) {
        for (node, act) in told::take_asks() {
            if self.hooks.closed.get() {
                return;
            }
            self.use_page(hwnd, true, |program, text| program.act(node, act, text));
        }
    }

    /// Lets `work` use the page, which returns whether to paint it again. `is_timed` tells
    /// that something may go down or begin to move with it.
    fn use_page(
        &mut self,
        hwnd: HWND,
        is_timed: bool,
        work: impl FnOnce(&mut Program<Model, Msg>, &mut dyn TextMeasure) -> bool,
    ) {
        let now = Instant::now();
        if is_timed {
            self.move_on(hwnd);
            self.program.set_animations(shows_animations());
        }
        // What it sets in motion counts from now.
        let is_first =
            self.picture_since.is_none() && self.moved_at.is_none() && is_on_screen(hwnd);
        if is_first {
            self.moved_at = Some(now);
        }
        if work(&mut self.program, self.painter.text()) {
            invalidate(hwnd);
        } else if is_first {
            // No paint follows.
            self.moved_at = None;
        }
        // A click or a key may have sent a message.
        self.follow_raw_keys(hwnd);
        self.update_shell_if_updated();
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
        self.fit(hwnd, window_dpi(hwnd), client_pixels(hwnd));
    }

    /// Lays the UI out for a client area of `width` × `height` pixels on a screen with
    /// `dpi`.
    fn fit(&mut self, hwnd: HWND, dpi: u32, (width, height): (u32, u32)) {
        self.dpi = dpi;
        // A minimized window has no size and comes back with the one it had.
        if width > 0 && height > 0 {
            let scale = dpi_scale(dpi);
            let client = Size::new(pixels_to_dips(width, scale), pixels_to_dips(height, scale));
            self.set_content_dpi(hwnd, content_dpi(dpi, client));
        }
        // The render target follows the new size at the next paint.
        let scale = self.scale();
        let size = Size::new(pixels_to_dips(width, scale), pixels_to_dips(height, scale));
        self.program.resize(size, self.painter.text());
        invalidate(hwnd);
    }

    /// Takes a new scale of the content. What is under the mouse is another element then,
    /// so a press ends without a click and nothing is pointed at until the mouse moves.
    fn set_content_dpi(&mut self, hwnd: HWND, dpi: u32) {
        if dpi == self.content_dpi {
            return;
        }
        for event in [InputEvent::PointerCancelled, InputEvent::PointerLeft] {
            self.program.handle(event, self.painter.text());
        }
        self.content_dpi = dpi;
        // The end of a drag may have sent a message.
        self.follow_raw_keys(hwnd);
        self.update_shell_if_updated();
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
        if !is_on_screen(hwnd) {
            // Nobody would see it, and the graphics would be made again for it.
            validate(hwnd);
            self.moved_at = None;
            return;
        }
        // A paint can wait for the screen and take a whole step of the timer, so the timer
        // of a smooth movement must run before.
        let next = self.program.next_picture();
        if next.is_some_and(|next| next <= SMOOTH_PICTURE) {
            self.wait_for_picture(hwnd);
        }
        let program = &self.program;
        let repaint = self
            .painter
            .paint(hwnd, self.content_dpi, program.theme(), |canvas, _| {
                program.paint(canvas);
            });
        if let Some(pause) = repaint {
            // SAFETY: `hwnd` is our window; no callback, so it gets WM_TIMER.
            unsafe { SetTimer(Some(hwnd), REPAINT_TIMER, pause, None) };
        }
        // After a failed paint only the repaints above are tried, a few times.
        if self.painter.has_target() {
            self.wait_for_picture(hwnd);
        } else if self.picture_since.take().is_some() {
            stop_timer(hwnd, PICTURE_TIMER);
        }
        self.wait_for_hint(hwnd);
    }

    /// Starts the timer for a popup when the mouse came to rest on something that
    /// has one, and stops it when the mouse went on. The window is painted again
    /// after both.
    fn wait_for_hint(&mut self, hwnd: HWND) {
        let awaited = self.program.awaited_hint();
        if awaited == self.hint {
            return;
        }
        self.hint = awaited;
        if awaited.is_none() {
            stop_timer(hwnd, HINT_TIMER);
            return;
        }
        let pause = u32::try_from(HINT_DELAY.as_millis()).unwrap_or(u32::MAX);
        // It replaces one that runs already.
        // SAFETY: `hwnd` is our window; no callback, so it gets WM_TIMER.
        unsafe { SetTimer(Some(hwnd), HINT_TIMER, pause, None) };
    }

    /// Starts the timer for the next picture of what moves, if anything does.
    ///
    /// Only a painted window asks for it, so nothing runs while it is hidden or
    /// minimized. Neither does it behind another window, e.g. a game: the
    /// picture stands still until the window is active again.
    fn wait_for_picture(&mut self, hwnd: HWND) {
        let moved_at = self.moved_at.take();
        let Some(next) = self.program.next_picture() else {
            return;
        };
        // Unlike the foreground window it is known during an unlock, and
        // `WM_SETFOCUS` tells when it comes back.
        let is_active = has_focus(hwnd);
        let is_running = self.picture_since.is_some();
        if is_running || !is_active || self.session.is_paused() || !shows_animations() {
            return;
        }
        // SAFETY: `hwnd` is our window; no callback, so it gets WM_TIMER.
        let timer = unsafe { SetTimer(Some(hwnd), PICTURE_TIMER, picture_pause(next), None) };
        let since = moved_at.unwrap_or_else(Instant::now);
        self.picture_since = (timer != 0).then_some(since);
    }

    /// Moves what moves on to now and ends the wait for the next picture; painting
    /// it starts the timer again. Nothing happens while no timer runs.
    fn move_on(&mut self, hwnd: HWND) {
        if let Some(since) = self.picture_since.take() {
            stop_timer(hwnd, PICTURE_TIMER);
            let now = Instant::now();
            self.program.advance(now.saturating_duration_since(since));
            // Without a paint after it, it would go stale until the window is back.
            self.moved_at = is_on_screen(hwnd).then_some(now);
            invalidate(hwnd);
        }
    }

    /// Handles the messages that make what moves go on, the one that opens a popup,
    /// the one that paints again after a failure and the one after which the page takes no
    /// keys any more. Returns whether `msg` is one of them.
    fn handle_picture_message(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM) -> bool {
        match msg {
            WM_TIMER if wparam.0 == PICTURE_TIMER => {
                stop_timer(hwnd, PICTURE_TIMER);
                self.move_on(hwnd);
                true
            }
            WM_TIMER if wparam.0 == REPAINT_TIMER => {
                stop_timer(hwnd, REPAINT_TIMER);
                invalidate(hwnd);
                true
            }
            WM_TIMER if wparam.0 == RAW_KEYS_TIMER => {
                stop_timer(hwnd, RAW_KEYS_TIMER);
                self.input(hwnd, InputEvent::RawKeysOver);
                true
            }
            WM_TIMER if wparam.0 == HINT_TIMER => {
                stop_timer(hwnd, HINT_TIMER);
                self.hint = None;
                self.program.open_hint(self.painter.text());
                invalidate(hwnd);
                true
            }
            WM_SETFOCUS => {
                self.follow_focus(hwnd);
                invalidate(hwnd);
                true
            }
            _ => false,
        }
    }
}

/// Returns for how long to set the timer for a picture that is due after `next`, in
/// milliseconds. A timer fires with the next step of the clock of Windows, usually every
/// 15.6 ms, so one of 16 ms often takes two steps. A smooth movement asks for less, which
/// gives a picture with every step.
fn picture_pause(next: Duration) -> u32 {
    if next <= SMOOTH_PICTURE {
        USER_TIMER_MINIMUM
    } else {
        u32::try_from(next.as_millis()).unwrap_or(u32::MAX)
    }
}

/// Tells whether `hwnd` is neither hidden nor minimized.
fn is_on_screen(hwnd: HWND) -> bool {
    // SAFETY: plain query of a window handle.
    let is_shown = unsafe { IsWindowVisible(hwnd) }.as_bool();
    // SAFETY: plain query of a window handle.
    is_shown && !unsafe { IsIconic(hwnd) }.as_bool()
}

/// Tells whether `hwnd`, a window of this thread, has the keyboard focus.
fn has_focus(hwnd: HWND) -> bool {
    // SAFETY: plain query without arguments.
    unsafe { GetFocus() == hwnd }
}

/// Tells whether the window the user works in belongs to this program. Any
/// thread may ask, and unlike the focus messages of a window the answer is
/// never late.
///
/// Windows does not say which window is in front while an administrator prompt
/// or the lock screen covers the desktop, so the answer is no then.
#[must_use]
pub fn is_app_in_front() -> bool {
    if !is_input_desktop() {
        return false;
    }
    // SAFETY: plain query without arguments.
    let hwnd = unsafe { GetForegroundWindow() };
    process_of(hwnd) == std::process::id()
}

/// Tells whether the user's input goes to the desktop of the calling thread, and
/// not to the one of an administrator prompt or the lock screen. When Windows
/// does not tell, the answer is no.
fn is_input_desktop() -> bool {
    // SAFETY: plain query without arguments.
    let thread = unsafe { GetCurrentThreadId() };
    // SAFETY: plain query; the handle needs no closing.
    let Ok(desktop) = (unsafe { GetThreadDesktop(thread) }) else {
        return false;
    };
    let mut is_input = BOOL::default();
    // SAFETY: `UOI_IO` writes one BOOL, for which `is_input` has room.
    let result = unsafe {
        GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_IO,
            Some((&raw mut is_input).cast()),
            size_of_u32::<BOOL>(),
            None,
        )
    };
    result.is_ok() && is_input.as_bool()
}

/// Returns what the user has set in Windows as a double click, on a screen with `dpi`,
/// for content with `scale` pixels per DIP.
fn double_click(dpi: u32, scale: f32) -> DoubleClick {
    // SAFETY: plain query without arguments.
    let time = unsafe { GetDoubleClickTime() };
    let dips = |metric| {
        // SAFETY: plain query without pointers.
        let pixels = unsafe { GetSystemMetricsForDpi(metric, dpi) };
        pixels_to_dips(pixels.cast_unsigned(), scale)
    };
    DoubleClick {
        time: Duration::from_millis(time.into()),
        area: Size::new(dips(SM_CXDOUBLECLK), dips(SM_CYDOUBLECLK)),
    }
}

/// Tells whether the user lets Windows show animations ("Animation effects"
/// in the settings of Windows).
#[must_use]
pub fn shows_animations() -> bool {
    let mut is_on = BOOL::default();
    let answer = (&raw mut is_on).cast();
    // SAFETY: this query writes one BOOL, for which `answer` has room.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(answer),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
        )
    };
    result.is_ok() && is_on.as_bool()
}

/// Shows `hwnd`, also when it is hidden or minimized, and brings it to the
/// front.
///
/// Windows may refuse to switch the foreground window; it then flashes the
/// window's taskbar button instead.
pub(crate) fn bring_to_front(hwnd: HWND) {
    // SAFETY: plain call; the result is the earlier visibility, not an
    // error.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
    // SAFETY: plain query of a window handle.
    if unsafe { IsIconic(hwnd) }.as_bool() {
        // SAFETY: plain call; the result is the earlier visibility, not an
        // error.
        let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
    }
    // SAFETY: plain call; a refusal is reported by the return value only.
    let _ = unsafe { SetForegroundWindow(hwnd) };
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
    // Fills the window until its first frame is drawn, which takes a while
    // because the graphics device starts with it; without a brush the window
    // is white until then. The class owns the brush, so it is never deleted
    // here.
    // SAFETY: plain call without pointers.
    let background = unsafe { CreateSolidBrush(to_colorref(config.theme.colors.background)) };
    let class = WNDCLASSEXW {
        cbSize: size_of_u32::<WNDCLASSEXW>(),
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(window_proc::<Model, Msg>),
        hInstance: instance.into(),
        hCursor: cursor,
        hbrBackground: background,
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

    let dpi = window_dpi(hwnd);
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
    set_dwm_attribute(hwnd, DWMWA_BORDER_COLOR, &to_colorref(theme.colors.line));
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
    let scale = dpi_scale(dpi);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: dips_to_pixels(client.width, scale),
        bottom: dips_to_pixels(client.height, scale),
    };
    // SAFETY: `rect` is a valid place for the result; the style is the
    // one every MyGearPanel window is created with.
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
    // Handled without the state, which is borrowed when `update` closes the
    // window through `Shell::quit`.
    match msg {
        WM_DESTROY => {
            // The state, when it is free, still closes the shell below.
            // SAFETY: plain call without pointers.
            unsafe { PostQuitMessage(0) };
        }
        WM_NCDESTROY => {
            // The window is gone: no later message may reach the state.
            // SAFETY: `hwnd` is still valid during WM_NCDESTROY.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
            told::forget(hwnd);
        }
        // Zero: another program refused, and the session goes on.
        WM_ENDSESSION if wparam.0 != 0 => {
            if let Some(finish) = SESSION_END.take() {
                finish();
            }
            // SAFETY: plain call without pointers.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: reads a value stored on our own window.
    let stored = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    let address = stored.cast_unsigned();
    if address != 0 {
        let state = std::ptr::with_exposed_provenance::<RefCell<WindowState<Model, Msg>>>(address);
        // SAFETY: `run_app` stored this pointer to a live, boxed state and
        // clears it before the state is dropped (see `run_app`).
        let state = unsafe { &*state };
        if told::is_question(msg, lparam) {
            // A busy window answers only if it was asked before. Windows may call the window
            // again before it has the answer, so nothing is borrowed for it here.
            let mut free = state.try_borrow_mut();
            let can_answer = free.as_mut().map_or(true, |state| state.can_answer(hwnd));
            drop(free);
            if can_answer && let Some(result) = told::answer(hwnd, wparam, lparam) {
                return result;
            }
        }
        // A message sent while another one is being handled (e.g. WM_SIZE
        // during SetWindowPos) finds the state borrowed and gets the
        // default handling.
        if msg == WM_APP_TOLD || (msg == WM_TIMER && wparam.0 == MISSED_TOLD_TIMER) {
            tell_changes(hwnd, state);
            return LRESULT(0);
        }
        match state.try_borrow_mut() {
            Ok(mut state) => {
                let result = state.handle(hwnd, msg, wparam, lparam);
                state.follow_page();
                if let Some(result) = result {
                    return result;
                }
            }
            // E.g. while a context menu is open. A change must not get
            // lost: no other WM_APP_TASKBAR_CHANGED is posted before this one
            // is acknowledged, and Windows tells about a new taskbar, a
            // changed display and a lost keyboard focus once. The timer
            // repeats until the state is free.
            Err(_) => {
                if msg == WM_APP_ACT {
                    // A click that comes late is worse than none.
                    drop(told::take_asks());
                } else if let Some((timer, opposing)) = missed_session_timer(msg, wparam) {
                    stop_timer(hwnd, opposing);
                    start_timer(hwnd, timer);
                } else if let Some(timer) = missed_timer(msg) {
                    start_timer(hwnd, timer);
                }
            }
        }
    }
    // SAFETY: forwards the unchanged arguments Windows gave us.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Tells the programs that listen what changed on the page, if the user works in the window.
/// Nothing stays borrowed while Windows runs: it may call the window.
fn tell_changes<Model, Msg: Clone>(hwnd: HWND, state: &RefCell<WindowState<Model, Msg>>) {
    let Ok(mut free) = state.try_borrow_mut() else {
        // It repeats until the state is free.
        start_timer(hwnd, MISSED_TOLD_TIMER);
        return;
    };
    stop_timer(hwnd, MISSED_TOLD_TIMER);
    let is_in_front = free.focused;
    let Some(told) = &mut free.told else {
        return;
    };
    told.has_come();
    drop(free);
    if !is_in_front {
        return;
    }
    let is_heard = told::is_heard();
    let free = state.try_borrow_mut().ok();
    let changes = free.and_then(|mut state| state.changes(is_heard));
    if let Some(changes) = changes {
        told::raise(&changes);
    }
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

/// Returns what a `WM_KEYDOWN` message means for the UI: a press, or a repeat
/// when the key was down already; `None` for keys the UI ignores.
// Bit 30 of `lparam`: the previous state of the key.
fn key_event(wparam: WPARAM, lparam: LPARAM) -> Option<InputEvent> {
    let key = key_from(wparam)?;
    let was_down = lparam.0 & (1 << 30) != 0;
    Some(if was_down {
        InputEvent::KeyRepeat(key)
    } else {
        InputEvent::Key(key)
    })
}

/// Returns the event of a `WM_MOUSEWHEEL` message. Its low word has the keys and
/// buttons held; Windows also sets Ctrl there for a pinch on a touchpad.
fn wheel_event(wparam: WPARAM) -> InputEvent {
    const MK_CONTROL: usize = 0x0008;
    let notches = f32::from(high_word(wparam.0)) / WHEEL_DELTA;
    if wparam.0 & MK_CONTROL == 0 {
        InputEvent::Wheel { notches }
    } else {
        InputEvent::Zoom { notches }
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

/// Returns a hidden window of a class of Windows, for a test that destroys it.
#[cfg(test)]
pub(crate) fn hidden_window() -> HWND {
    // SAFETY: plain call; the class is one of Windows and the window has no parent.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            None,
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            100,
            100,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Once;

    use mygearpanel_ui::tell::{Act, Tone};
    use mygearpanel_ui::widget::{Button, MapPart, NumberField, PartMap, Slider, Tabs};
    use mygearpanel_ui::{Length, RawKey, RawKeyChange, RecordingCanvas, Rect, ScanCode};
    use windows::Win32::Foundation::{E_INVALIDARG, POINT};
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetPixel, GetUpdateRect, ReleaseDC, SelectObject, UpdateWindow,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        IInvokeProvider, IRawElementProviderFragment, IRawElementProviderSimple,
        ISelectionItemProvider, IUIAutomationElement, IUIAutomationInvokePattern,
        IUIAutomationRangeValuePattern, IUIAutomationSelectionItemPattern,
        IUIAutomationSelectionPattern, IValueProvider, NavigateDirection_FirstChild,
        NavigateDirection_LastChild, TreeScope_Descendants, UIA_E_ELEMENTNOTAVAILABLE,
        UIA_E_ELEMENTNOTENABLED, UIA_InvokePatternId, UIA_IsOffscreenPropertyId,
        UIA_NamePropertyId, UIA_RangeValuePatternId, UIA_SelectionItemPatternId,
        UIA_SelectionPatternId, UIA_WindowControlTypeId, UiaRect,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SetKeyboardState, VIRTUAL_KEY, VK_CONTROL, VK_F4, VK_F10, VK_HOME, VK_LSHIFT, VK_LWIN,
        VK_MENU, VK_NUMLOCK, VK_RSHIFT, VK_RWIN, VK_SHIFT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, PM_REMOVE, PeekMessageW, SHOW_WINDOW_CMD, SW_SHOWMINNOACTIVE,
        SW_SHOWNOACTIVATE, SendMessageW, WM_GETOBJECT, WM_NULL, WM_SYSCHAR, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW,
    };
    use windows::core::{BSTR, HSTRING, Interface};

    use super::*;
    use crate::paint::tests::invalidations;
    use crate::told::tests::{
        Client, alone, assert_asked_here, descriptions, has_page, providers, pump, pump_until,
        root_provider,
    };

    type TestState = Box<RefCell<WindowState<(), u8>>>;

    #[test]
    fn window_before_its_first_frame_is_filled_with_the_background() {
        let config = WindowConfig {
            title: "test".to_owned(),
            size: Size::new(200.0, 100.0),
            min_size: Size::new(100.0, 50.0),
            theme: Theme::dark(),
            icon: None,
            start_hidden: true,
        };
        let hwnd = create_window::<(), ()>(&config).unwrap();
        // SAFETY: plain call; the screen is released below.
        let screen = unsafe { GetDC(None) };
        // SAFETY: `screen` is a valid device context; deleted below.
        let memory = unsafe { CreateCompatibleDC(Some(screen)) };
        // SAFETY: as above.
        let bitmap = unsafe { CreateCompatibleBitmap(screen, 50, 50) };
        // SAFETY: both belong to this test.
        let previous = unsafe { SelectObject(memory, bitmap.into()) };

        let device = WPARAM(memory.0.expose_provenance());
        // SAFETY: `memory` stays valid while the message is handled.
        unsafe { SendMessageW(hwnd, WM_ERASEBKGND, Some(device), None) };
        // SAFETY: plain query of our device context.
        let color = unsafe { GetPixel(memory, 10, 10) };

        // SAFETY: puts the first bitmap back, so ours can be deleted.
        unsafe { SelectObject(memory, previous) };
        // SAFETY: nothing uses the bitmap any more.
        let _ = unsafe { DeleteObject(bitmap.into()) };
        // SAFETY: nothing uses the device context any more.
        let _ = unsafe { DeleteDC(memory) };
        // SAFETY: pairs with GetDC above.
        unsafe { ReleaseDC(None, screen) };
        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) }.unwrap();
        assert_eq!(color, to_colorref(config.theme.colors.background));
    }

    #[test]
    fn high_word_reads_negative_wheel_delta() {
        let wparam = 0xff88_0000_usize;

        assert_eq!(high_word(wparam), -120);
    }

    #[test]
    fn a_message_missed_while_busy_comes_back_from_its_timer() {
        for msg in [taskbar_created(), WM_DISPLAYCHANGE] {
            let timer = missed_timer(msg).unwrap();
            assert_eq!(missed_message(timer), Some(msg));
        }
        assert_ne!(
            missed_timer(taskbar_created()),
            missed_timer(WM_DISPLAYCHANGE)
        );
        assert_eq!(missed_timer(WM_PAINT), None);
        assert_eq!(missed_message(SETTLE_TIMER), None);
        assert_eq!(missed_message(MISSED_FOCUS_TIMER), None);
        assert_eq!(missed_message(NOTIFY_TIMER), None);
    }

    #[test]
    fn only_a_smooth_movement_gets_a_picture_with_every_step_of_the_timer() {
        for (next, expected) in [(0, 10), (3, 10), (16, 10), (17, 17), (50, 50), (120, 120)] {
            assert_eq!(picture_pause(Duration::from_millis(next)), expected);
        }
        assert_eq!(picture_pause(Duration::MAX), u32::MAX);
    }

    thread_local! {
        /// The virtual-key codes of the keys that are down for a test, see [`set_down`].
        static DOWN: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
        /// What a test would have sent to Windows.
        static SENT: RefCell<Vec<UserInput>> = const { RefCell::new(Vec::new()) };
    }

    /// Returns the state of a window that knows it has the keyboard focus, and
    /// where its messages go: 1 for a lost focus, 2 for one it got, 3 for a click
    /// anywhere.
    fn focused_state(hwnd: HWND) -> (WindowState<(), u8>, Rc<RefCell<Vec<u8>>>) {
        let theme = Theme::dark();
        let told = Rc::new(RefCell::new(Vec::new()));
        let update = {
            let told = Rc::clone(&told);
            move |(): &mut (), msg| told.borrow_mut().push(msg)
        };
        let view = |(): &()| {
            Element::column(vec![Element::spacer()])
                .on_click(3)
                .popup_on_hover(Element::spacer, false)
                .key("all")
        };
        let hooks = ShellHooks {
            shell: Box::new(|()| shell_state()),
            close_to_background: Box::new(|()| false),
            updated: Rc::default(),
            closed: Rc::default(),
        };
        let shell_host = ShellHost {
            hwnd,
            current: Some(shell_state()),
            tray: None,
            widgets: TaskbarWidgets::new(hwnd, &theme),
            fitted: Vec::new(),
            watch: TaskbarWatch::new(hwnd),
            settling: Settling::default(),
        };
        let config = WindowConfig {
            title: "test".to_owned(),
            size: Size::new(200.0, 100.0),
            min_size: Size::new(100.0, 50.0),
            theme: theme.clone(),
            icon: None,
            start_hidden: true,
        };
        let program = Program::new((), update, view, theme);
        let receiver = mpsc::channel().1;
        let mut state = WindowState::new(program, receiver, hooks, shell_host, &config).unwrap();
        state.focused = true;
        state.is_key_down = |code| DOWN.with_borrow(|down| down.contains(&code));
        state.send_input = |inputs| {
            SENT.with_borrow_mut(|sent| sent.extend(inputs));
            Ok(())
        };
        (state, told)
    }

    fn shell_state() -> ShellState<u8> {
        ShellState {
            widgets: Vec::new(),
            tray_title: String::new(),
            tray_lines: Vec::new(),
            tray_more: Vec::new(),
            on_tray_click: 0,
            on_shown_by_another_copy: 0,
            on_session_locked: None,
            on_session_asleep: None,
            on_session_resumed: None,
            on_window_visible: None,
            on_window_hidden: None,
            on_focus_gained: Some(2),
            on_focus_lost: Some(1),
            menu: Vec::new(),
        }
    }

    /// Runs `test` with a hidden window that lost the keyboard focus while it was
    /// busy, its state and where its messages go (see [`focused_state`]).
    fn with_missed_focus(
        test: impl FnOnce(HWND, &RefCell<WindowState<(), u8>>, &RefCell<Vec<u8>>),
    ) {
        let hwnd = hidden_window();
        let (state, told) = focused_state(hwnd);
        let state = Box::new(RefCell::new(state));
        let address = std::ptr::from_ref(&*state).expose_provenance();
        // SAFETY: `state` outlives the window.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, address.cast_signed()) };
        let busy = state.borrow_mut();
        send_to(hwnd, WM_KILLFOCUS, 0);
        // Still busy when the timer fires first.
        send_to(hwnd, WM_TIMER, MISSED_FOCUS_TIMER);
        drop(busy);
        assert_eq!(*told.borrow(), [0; 0]);

        test(hwnd, &state, &told);

        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) }.unwrap();
    }

    /// Runs `test` with a window that is shown beside the screen, its state and
    /// where its messages go (see [`focused_state`]; 4 for hidden). Windows sends
    /// its messages to the real window procedure.
    fn with_shown_window(
        test: impl FnOnce(HWND, &RefCell<WindowState<(), u8>>, &RefCell<Vec<u8>>),
    ) {
        let (hwnd, state, told) = window_beside_the_screen();
        show_as(hwnd, SW_SHOWNOACTIVATE);
        send(hwnd, WM_PAINT);
        assert!(state.borrow().painter.has_target());

        test(hwnd, &state, &told);

        // SAFETY: the state is not reached any more.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) }.unwrap();
    }

    /// Returns a window that is not shown yet and would be beside the screen, its state,
    /// which must outlive it, and where its messages go (see [`with_shown_window`]).
    fn window_beside_the_screen() -> (HWND, TestState, Rc<RefCell<Vec<u8>>>) {
        static CLASS: Once = Once::new();
        let class_name = w!("MyGearPanelTestWindow");
        CLASS.call_once(|| {
            let class = WNDCLASSEXW {
                cbSize: size_of_u32::<WNDCLASSEXW>(),
                lpfnWndProc: Some(window_proc::<(), u8>),
                lpszClassName: class_name,
                ..Default::default()
            };
            // SAFETY: `class` is valid; its strings are static.
            assert_ne!(unsafe { RegisterClassExW(&raw const class) }, 0);
        });
        // SAFETY: a window of the class above; destroyed below.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class_name,
                w!("Test"),
                WS_OVERLAPPEDWINDOW,
                -5000,
                0,
                300,
                200,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let (mut state, told) = focused_state(hwnd);
        state.focused = false;
        state.shell_host.current.as_mut().unwrap().on_window_hidden = Some(4);
        let state = Box::new(RefCell::new(state));
        let address = std::ptr::from_ref(&*state).expose_provenance();
        // SAFETY: `state` outlives the window.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, address.cast_signed()) };
        (hwnd, state, told)
    }

    /// Shows `hwnd` as [`WindowState::show`] does, but not in front of the others.
    fn show_again(hwnd: HWND, state: &RefCell<WindowState<(), u8>>) {
        show_as(hwnd, SW_SHOWNOACTIVATE);
        let mut state = state.borrow_mut();
        state.resize(hwnd);
        state.follow_visibility(hwnd);
    }

    fn show_as(hwnd: HWND, how: SHOW_WINDOW_CMD) {
        // SAFETY: the window belongs to this thread; the result is not an error.
        let _ = unsafe { ShowWindow(hwnd, how) };
    }

    fn send(hwnd: HWND, msg: u32) {
        // SAFETY: the window belongs to this thread; `msg` has no arguments.
        unsafe { SendMessageW(hwnd, msg, None, None) };
    }

    #[test]
    fn window_makes_nothing_for_other_programs_before_one_asks() {
        let (hwnd, state, _) = window_beside_the_screen();
        send(hwnd, WM_PAINT);
        // OBJID_CLIENT: the older interface, which Windows answers itself.
        // SAFETY: the window belongs to this thread; the message takes numbers.
        unsafe { SendMessageW(hwnd, WM_GETOBJECT, None, Some(LPARAM(-4))) };

        assert!(state.borrow().told.is_none());
        assert_eq!(providers(), (0, 0));
        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) }.unwrap();
    }

    #[test]
    fn program_that_asks_finds_the_window_and_leaves_nothing_behind() {
        let (hwnd, state, _) = window_beside_the_screen();
        let client = Client::new(hwnd);

        let heard = client.ask().unwrap();

        let expected = (
            "Test".to_owned(),
            UIA_WindowControlTypeId,
            "MyGearPanel".to_owned(),
        );
        assert_eq!(heard, expected);
        assert_asked_here();
        let _alone = client.leave();
        pump_until(|| providers().1 == 0);
        assert!(providers().0 > 0);
        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) }.unwrap();
        drop(state);
    }

    #[test]
    fn program_that_asks_about_a_window_that_is_gone_gets_an_error() {
        let (hwnd, state, _) = window_beside_the_screen();
        let client = Client::new(hwnd);
        client.ask().unwrap();

        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) }.unwrap();
        drop(state);

        assert!(client.ask().is_err());
        let _alone = client.leave();
    }

    #[test]
    fn busy_window_answers_a_program_that_knows_it_and_no_new_one() {
        let (hwnd, state, _) = window_beside_the_screen();
        let client = Client::new(hwnd);
        let busy = state.borrow_mut();
        let (_, _, framework) = client.ask().unwrap();
        assert_ne!(framework, "MyGearPanel");
        assert_eq!(providers(), (0, 0));
        drop(busy);
        drop(client.leave());

        let client = Client::new(hwnd);
        client.ask().unwrap();
        let busy = state.borrow_mut();
        let (_, _, framework) = client.ask().unwrap();
        assert_eq!(framework, "MyGearPanel");
        drop(busy);
        let _alone = client.leave();
        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) }.unwrap();
        drop(state);
    }

    /// A page with a button, whose name can change and which can go, tabs and a slider, in a
    /// window that is not shown and has its [`Told`], as after a first question.
    struct ToldPage {
        hwnd: HWND,
        state: TestState,
        /// The name of the button; `None` while it is gone.
        name: Rc<RefCell<Option<&'static str>>>,
        /// The position of the slider.
        level: Rc<Cell<usize>>,
        clicks: Rc<Cell<u32>>,
    }

    impl ToldPage {
        fn new() -> Self {
            let (hwnd, state, _) = window_beside_the_screen();
            let name = Rc::new(RefCell::new(Some("Open")));
            let clicks = Rc::new(Cell::new(0));
            let level = Rc::new(Cell::new(1));
            let position = Rc::clone(&level);
            let counted = Rc::clone(&clicks);
            let shown = Rc::clone(&name);
            let update = move |(): &mut (), msg| counted.set(counted.get() + u32::from(msg));
            let view = move |(): &()| {
                let button = |name: &str| {
                    let button = Element::from(Button::primary(name).on_click(1));
                    button.announced(Tone::Polite, Some(name.to_owned()))
                };
                let button = shown
                    .borrow()
                    .map(|name| Element::key(button(name), "open"));
                let tabs = ["Keys", "Lights"].map(|name| (name.to_owned(), 0));
                let tabs = Element::from(Tabs::new(tabs, 1)).key("tabs");
                let level = Slider::new(position.get(), 5, |position| {
                    10 * u8::try_from(position).unwrap()
                });
                let level = Element::from(level).told("Level").key("level");
                Element::column(button.into_iter().chain([tabs, level]).collect())
            };
            let mut page = state.borrow_mut();
            page.program = Program::new((), update, view, Theme::dark());
            page.resize(hwnd);
            assert!(page.can_answer(hwnd));
            drop(page);
            Self {
                hwnd,
                state,
                name,
                level,
                clicks,
            }
        }

        fn key(&self, key: Key) {
            let mut state = self.state.borrow_mut();
            let state = &mut *state;
            state
                .program
                .handle(InputEvent::Key(key), state.painter.text());
        }

        /// Names the button anew, or takes it away.
        fn rename(&self, state: &mut WindowState<(), u8>, name: Option<&'static str>) {
            self.name.replace(name);
            state.program.dispatch(0, state.painter.text());
        }

        /// Returns the provider of the button, asked as Windows does.
        fn button(&self) -> IRawElementProviderFragment {
            let root = root_provider(self.hwnd).unwrap();
            // SAFETY: a provider of this thread.
            unsafe { root.Navigate(NavigateDirection_FirstChild) }.unwrap()
        }

        /// Destroys the window, as `run_app` does at the end.
        fn close(self) {
            // SAFETY: the window belongs to this thread.
            unsafe { DestroyWindow(self.hwnd) }.unwrap();
            drop(self.state);
        }
    }

    fn name_of(provider: &IRawElementProviderFragment) -> windows::core::Result<String> {
        let provider: IRawElementProviderSimple = provider.cast()?;
        // SAFETY: a provider of this thread.
        let name = unsafe { provider.GetPropertyValue(UIA_NamePropertyId) }?;
        Ok(String::from_utf16_lossy(&BSTR::try_from(&name)?))
    }

    fn invoke(provider: &IRawElementProviderFragment) -> windows::core::Result<()> {
        let provider: IInvokeProvider = provider.cast()?;
        // SAFETY: a provider of this thread.
        unsafe { provider.Invoke() }
    }

    fn code_of<T>(result: windows::core::Result<T>) -> Option<u32> {
        result.err().map(|err| err.code().0.cast_unsigned())
    }

    /// Lets `client` look for the element `name` and keep it.
    fn hold(client: &Client, name: &'static str) {
        client.run(move |found| {
            let name = VARIANT::from(name);
            // SAFETY: COM is initialised on the thread of the client.
            let named = unsafe {
                found
                    .automation
                    .CreatePropertyCondition(UIA_NamePropertyId, &name)
            };
            // SAFETY: as above.
            let element = unsafe {
                found
                    .window
                    .FindFirst(TreeScope_Descendants, &named.unwrap())
            };
            found.held = Some(element.unwrap());
        });
    }

    /// Returns the name of what `client` [holds](hold).
    fn held_name(client: &Client) -> windows::core::Result<String> {
        client.run(|found| {
            // SAFETY: plain query of a live element.
            let name = unsafe { found.held.as_ref().unwrap().CurrentName() }?;
            Ok(String::from_utf16_lossy(&name))
        })
    }

    /// Lets `client` invoke what it [holds](hold).
    fn invoke_held(client: &Client) -> windows::core::Result<()> {
        client.run(|found| {
            let held = found.held.as_ref().unwrap();
            // SAFETY: plain query of a live element.
            let invoke: IUIAutomationInvokePattern =
                unsafe { held.GetCurrentPatternAs(UIA_InvokePatternId) }?;
            // SAFETY: as above.
            unsafe { invoke.Invoke() }
        })
    }

    #[test]
    fn client_finds_a_button_by_name_and_invokes_it() {
        let page = ToldPage::new();
        let client = Client::new(page.hwnd);

        hold(&client, "Open");
        let is_window = client.run(|found| {
            // SAFETY: plain queries of live elements.
            let window = unsafe { found.window.CurrentBoundingRectangle() }.unwrap();
            // SAFETY: as above.
            let hwnd = unsafe { found.window.CurrentNativeWindowHandle() }.unwrap();
            let mut rect = RECT::default();
            // SAFETY: `rect` is a valid place for the result.
            unsafe { GetWindowRect(hwnd, &raw mut rect) }.unwrap();
            window == rect
        });
        invoke_held(&client).unwrap();
        pump_until(|| page.clicks.get() > 0);

        assert!(is_window, "Windows tells where the window is");
        assert_eq!(page.clicks.get(), 1);
        assert_asked_here();
        let _alone = client.leave();
        page.close();
    }

    #[test]
    fn client_walks_over_the_page_forth_and_back() {
        let page = ToldPage::new();
        let client = Client::new(page.hwnd);

        let (names, is_same) = client.run(|found| {
            // SAFETY: plain query.
            let walker = unsafe { found.automation.RawViewWalker() }.unwrap();
            let name = |element: &IUIAutomationElement| {
                // SAFETY: plain query of a live element.
                String::from_utf16_lossy(&unsafe { element.CurrentName() }.unwrap())
            };
            // The frame of the window comes before the page.
            // SAFETY: plain queries of live elements.
            let level = unsafe { walker.GetLastChildElement(&found.window) }.unwrap();
            // SAFETY: as above.
            let tabs = unsafe { walker.GetPreviousSiblingElement(&level) }.unwrap();
            // SAFETY: as above.
            let open = unsafe { walker.GetPreviousSiblingElement(&tabs) }.unwrap();
            // SAFETY: as above.
            let forth = unsafe { walker.GetNextSiblingElement(&open) }.unwrap();
            // SAFETY: as above.
            let parent = unsafe { walker.GetParentElement(&open) }.unwrap();
            let is_same = [&tabs, &level].map(|other| {
                // SAFETY: as above.
                let is_same = unsafe { found.automation.CompareElements(&forth, other) };
                is_same.unwrap().as_bool()
            });
            ([open, level, parent].map(|it| name(&it)), is_same)
        });

        assert_eq!(names, ["Open", "Level", "Test"]);
        assert_eq!(is_same, [true, false]);
        let _alone = client.leave();
        page.close();
    }

    #[test]
    fn client_moves_a_slider_within_its_range() {
        let page = ToldPage::new();
        let client = Client::new(page.hwnd);
        hold(&client, "Level");

        let (range, too_much) = client.run(|found| {
            let held = found.held.as_ref().unwrap();
            // SAFETY: plain query of a live element.
            let level: IUIAutomationRangeValuePattern =
                unsafe { held.GetCurrentPatternAs(UIA_RangeValuePatternId) }.unwrap();
            // SAFETY: as above.
            let value = unsafe { level.CurrentValue() }.unwrap();
            // SAFETY: as above.
            let max = unsafe { level.CurrentMaximum() }.unwrap();
            // SAFETY: as above.
            let too_much = unsafe { level.SetValue(max + 1.0) };
            // SAFETY: as above.
            unsafe { level.SetValue(max) }.unwrap();
            ((value, max), too_much)
        });
        pump_until(|| page.clicks.get() > 0);

        assert!(range.0 < range.1, "{range:?}");
        assert_eq!(code_of(too_much), Some(E_INVALIDARG.0.cast_unsigned()));
        assert_eq!(page.clicks.get(), 40, "the last of five positions");
        let _alone = client.leave();
        page.close();
    }

    #[test]
    fn client_finds_the_chosen_tab_and_its_tabs() {
        let page = ToldPage::new();
        let client = Client::new(page.hwnd);
        hold(&client, "Lights");

        let is_same = client.run(|found| {
            let held = found.held.as_ref().unwrap();
            // SAFETY: plain query of a live element.
            let tab: IUIAutomationSelectionItemPattern =
                unsafe { held.GetCurrentPatternAs(UIA_SelectionItemPatternId) }.unwrap();
            // SAFETY: as above.
            let tabs = unsafe { tab.CurrentSelectionContainer() }.unwrap();
            // SAFETY: as above.
            let tabs: IUIAutomationSelectionPattern =
                unsafe { tabs.GetCurrentPatternAs(UIA_SelectionPatternId) }.unwrap();
            // SAFETY: as above.
            let chosen = unsafe { tabs.GetCurrentSelection() }.unwrap();
            // SAFETY: as above.
            assert_eq!(unsafe { chosen.Length() }.unwrap(), 1);
            // SAFETY: as above.
            let chosen = unsafe { chosen.GetElement(0) }.unwrap();
            // SAFETY: as above.
            unsafe { found.automation.CompareElements(held, &chosen) }.unwrap()
        });

        assert!(is_same.as_bool());
        let _alone = client.leave();
        page.close();
    }

    #[test]
    fn number_field_refuses_a_text_and_takes_its_own_value() {
        let _alone = alone();
        let page = ToldPage::new();
        let view = |(): &()| {
            let field = NumberField::new(1600).digits(4).on_commit(|_| Some(1));
            Element::from(field.unit("DPI")).told("Level").key("field")
        };
        page.state.borrow_mut().program =
            Program::new((), |(): &mut (), _| (), view, Theme::dark());
        page.state.borrow_mut().resize(page.hwnd);
        let field: IValueProvider = page.button().cast().unwrap();
        let set = |text: &str| {
            let text = HSTRING::from(text);
            // SAFETY: a provider of this thread; the text outlives the call.
            code_of(unsafe { field.SetValue(&text) })
        };

        let refused = Some(E_INVALIDARG.0.cast_unsigned());
        for text in ["abc", "", "12345", "12 DPI"] {
            assert_eq!(set(text), refused, "{text}");
        }
        assert_eq!(set("1600 DPI"), None);
        assert_eq!(set("800"), None);
        let asks: Vec<_> = told::take_asks().map(|(_, act)| act).collect();
        assert_eq!(asks, ["1600", "800"].map(|text| Act::Text(text.to_owned())));
        drop(field);
        page.close();
    }

    /// Shows `view` in `page` and returns what it sends. It is given the last of that, or `first`.
    fn show_model(
        page: &ToldPage,
        first: u8,
        view: impl Fn(u8) -> Element<u8> + 'static,
    ) -> Rc<RefCell<Vec<u8>>> {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let (told, seen) = (Rc::clone(&sent), Rc::clone(&sent));
        let update = move |(): &mut (), msg| told.borrow_mut().push(msg);
        let view = move |(): &()| view(seen.borrow().last().copied().unwrap_or(first));
        page.state.borrow_mut().program = Program::new((), update, view, Theme::dark());
        page.state.borrow_mut().resize(page.hwnd);
        sent
    }

    #[test]
    fn last_selection_decides_also_for_what_was_chosen_at_first() {
        let _alone = alone();
        let page = ToldPage::new();
        let sent = show_model(&page, 0, |chosen| {
            let tabs = [("Keys".to_owned(), 0), ("Lights".to_owned(), 1)];
            Element::from(Tabs::new(tabs, usize::from(chosen))).key("tabs")
        });
        let tabs = page.button();
        // SAFETY: a provider of this thread.
        let keys = unsafe { tabs.Navigate(NavigateDirection_FirstChild) }.unwrap();
        // SAFETY: as above.
        let lights = unsafe { tabs.Navigate(NavigateDirection_LastChild) }.unwrap();
        let [keys, lights] = [keys, lights].map(|tab| {
            let tab: ISelectionItemProvider = tab.cast().unwrap();
            tab
        });
        // SAFETY: a provider of this thread.
        let select = |tab: &ISelectionItemProvider| unsafe { tab.Select() }.unwrap();

        select(&keys);
        send(page.hwnd, WM_APP_ACT);
        assert_eq!(*sent.borrow(), [0; 0], "it is chosen");

        select(&lights);
        select(&keys);
        send(page.hwnd, WM_APP_ACT);
        assert_eq!(*sent.borrow(), [1, 0]);

        drop((tabs, keys, lights));
        page.close();
    }

    #[test]
    fn own_value_of_a_field_takes_typed_digits_away_and_sends_nothing() {
        let _alone = alone();
        for own in ["70", "70 ms"] {
            let page = ToldPage::new();
            let sent = show_model(&page, 70, |value| {
                let field = NumberField::new(value.into()).on_commit(|value| value.try_into().ok());
                Element::from(field.unit("ms")).told("Sleep").key("field")
            });
            let field: IValueProvider = page.button().cast().unwrap();
            let write = |text: &str| {
                // SAFETY: a provider of this thread; the text outlives the call.
                unsafe { field.SetValue(&HSTRING::from(text)) }.unwrap();
            };
            page.key(Key::Tab);
            for digit in ['8', '0'] {
                let mut state = page.state.borrow_mut();
                let state = &mut *state;
                let typed = InputEvent::Text(digit);
                assert!(state.program.handle(typed, state.painter.text()));
            }

            write(own);
            send(page.hwnd, WM_APP_ACT);
            page.key(Key::Tab);
            assert_eq!(*sent.borrow(), [0; 0], "{own}");

            write("90");
            write(own);
            send(page.hwnd, WM_APP_ACT);
            assert_eq!(*sent.borrow(), [90, 70], "{own}");
            drop(field);
            page.close();
        }
    }

    #[test]
    fn node_of_a_minimized_window_is_off_screen() {
        let _alone = alone();
        let page = ToldPage::new();
        let button: IRawElementProviderSimple = page.button().cast().unwrap();
        let is_off_screen = || {
            // SAFETY: a provider of this thread.
            let value = unsafe { button.GetPropertyValue(UIA_IsOffscreenPropertyId) }.unwrap();
            bool::try_from(&value).unwrap()
        };
        assert!(!is_off_screen());

        // So it hears nothing of a new size, which Windows does not always tell anyway.
        let busy = page.state.borrow_mut();
        show_as(page.hwnd, SW_SHOWMINNOACTIVE);
        drop(busy);
        assert!(is_off_screen());

        show_as(page.hwnd, SW_HIDE);
        drop(button);
        page.close();
    }

    #[test]
    fn rect_is_in_screen_pixels_at_150_percent() {
        let _alone = alone();
        let page = ToldPage::new();
        page.state.borrow_mut().content_dpi = 144;
        let rect = page.state.borrow().program.describe().nodes[0].rect;
        let mut origin = POINT::default();
        // SAFETY: `origin` is a valid place for the result.
        assert!(unsafe { ClientToScreen(page.hwnd, &raw mut origin) }.as_bool());

        // SAFETY: a provider of this thread.
        let told = unsafe { page.button().BoundingRectangle() }.unwrap();

        let pixels = |dips: f32| f64::from(dips) * 1.5;
        let expected = UiaRect {
            left: f64::from(origin.x) + pixels(rect.x),
            top: f64::from(origin.y) + pixels(rect.y),
            width: pixels(rect.width),
            height: pixels(rect.height),
        };
        assert!(told.width > 0.0);
        assert_eq!(told, expected);
        page.close();
    }

    #[test]
    fn gone_node_answers_not_available() {
        let _alone = alone();
        let page = ToldPage::new();
        let button = page.button();
        assert_eq!(name_of(&button).unwrap(), "Open");

        page.rename(&mut page.state.borrow_mut(), None);

        assert_eq!(code_of(name_of(&button)), Some(UIA_E_ELEMENTNOTAVAILABLE));
        assert_eq!(code_of(invoke(&button)), Some(UIA_E_ELEMENTNOTAVAILABLE));
        drop(button);
        page.close();
    }

    #[test]
    fn busy_window_answers_from_the_last_page() {
        let page = ToldPage::new();
        let client = Client::new(page.hwnd);
        hold(&client, "Open");

        let mut busy = page.state.borrow_mut();
        page.rename(&mut busy, Some("Close"));
        assert_eq!(held_name(&client).unwrap(), "Open");
        drop(busy);

        assert_eq!(held_name(&client).unwrap(), "Close");
        let _alone = client.leave();
        page.close();
    }

    #[test]
    fn busy_window_that_was_asked_before_answers_a_new_program() {
        let page = ToldPage::new();
        let busy = page.state.borrow_mut();
        let client = Client::new(page.hwnd);

        let (_, _, framework) = client.ask().unwrap();

        assert_eq!(framework, "MyGearPanel");
        drop(busy);
        hold(&client, "Open");
        let _alone = client.leave();
        page.close();
    }

    #[test]
    fn busy_window_refuses_a_click_and_does_none_later() {
        let _alone = alone();
        let page = ToldPage::new();
        let button = page.button();

        let busy = page.state.borrow_mut();
        assert_eq!(code_of(invoke(&button)), Some(UIA_E_ELEMENTNOTENABLED));
        drop(busy);
        // It was free when it was asked, but is busy when it comes to it.
        invoke(&button).unwrap();
        let busy = page.state.borrow_mut();
        pump();
        drop(busy);
        pump();
        assert_eq!(page.clicks.get(), 0);

        invoke(&button).unwrap();
        pump();
        assert_eq!(page.clicks.get(), 1);
        drop(button);
        page.close();
    }

    #[test]
    fn page_is_described_once_for_many_questions() {
        let _alone = alone();
        let page = ToldPage::new();
        let button = page.button();
        for _ in 0..5 {
            name_of(&button).unwrap();
        }
        assert_eq!(descriptions(), 1);

        page.rename(&mut page.state.borrow_mut(), Some("Close"));
        assert_eq!(name_of(&button).unwrap(), "Close");
        assert_eq!(descriptions(), 2);
        drop(button);
        page.close();
    }

    #[test]
    fn page_goes_with_the_last_provider() {
        let _alone = alone();
        let page = ToldPage::new();
        let [first, second] = [page.button(), page.button()];

        drop(first);
        assert!(has_page());
        drop(second);

        assert!(!has_page());
        page.close();
    }

    #[test]
    fn provider_of_an_earlier_window_finds_nothing_in_the_next() {
        let _alone = alone();
        let earlier = ToldPage::new();
        let button = earlier.button();
        earlier.close();
        let next = ToldPage::new();
        let other = next.button();

        assert_eq!(code_of(name_of(&button)), Some(UIA_E_ELEMENTNOTAVAILABLE));
        drop(button);

        assert!(has_page(), "only its own provider keeps the page");
        assert_eq!(name_of(&other).unwrap(), "Open");
        drop(other);
        next.close();
    }

    #[test]
    fn page_is_gone_when_the_window_is_while_a_program_holds_a_node() {
        let page = ToldPage::new();
        let client = Client::new(page.hwnd);
        hold(&client, "Open");
        assert!(has_page());

        // As `Shell::quit` does, from within an update.
        let busy = page.state.borrow_mut();
        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(page.hwnd) }.unwrap();
        assert!(!has_page());
        assert_eq!(code_of(held_name(&client)), Some(UIA_E_ELEMENTNOTAVAILABLE));
        drop(busy);
        drop(page.state);

        assert!(held_name(&client).is_err());
        let _alone = client.leave();
    }

    /// Returns how many [`WM_APP_TOLD`] wait for `hwnd`, and takes them.
    fn take_told(hwnd: HWND) -> usize {
        let mut msg = MSG::default();
        // SAFETY: `msg` is a valid place for the next message.
        let next = || unsafe {
            PeekMessageW(
                &raw mut msg,
                Some(hwnd),
                WM_APP_TOLD,
                WM_APP_TOLD,
                PM_REMOVE,
            )
        };
        std::iter::repeat_with(next)
            .take_while(|it| it.as_bool())
            .count()
    }

    #[test]
    fn window_behind_posts_nothing() {
        let _alone = alone();
        let page = ToldPage::new();

        page.rename(&mut page.state.borrow_mut(), Some("Close"));
        send(page.hwnd, WM_NULL);

        assert_eq!(take_told(page.hwnd), 0);
        // One that was posted before it went behind.
        send(page.hwnd, WM_APP_TOLD);
        assert_eq!(descriptions(), 0);
        page.close();
    }

    #[test]
    fn window_never_asked_posts_nothing() {
        let (hwnd, state, _) = window_beside_the_screen();
        state.borrow_mut().focused = true;

        state
            .borrow_mut()
            .program
            .dispatch(0, &mut RecordingCanvas::new());
        send(hwnd, WM_NULL);

        assert_eq!(take_told(hwnd), 0);
        send(hwnd, WM_APP_TOLD);
        assert_eq!(descriptions(), 0);
        // SAFETY: the window belongs to this thread.
        unsafe { DestroyWindow(hwnd) }.unwrap();
    }

    #[test]
    fn window_in_front_posts_once_for_what_changed() {
        let _alone = alone();
        let page = ToldPage::new();
        page.state.borrow_mut().focused = true;

        send(page.hwnd, WM_NULL);
        page.rename(&mut page.state.borrow_mut(), Some("Close"));
        send(page.hwnd, WM_NULL);
        assert_eq!(take_told(page.hwnd), 1);

        // Handled, it waits for the next change.
        send(page.hwnd, WM_APP_TOLD);
        send(page.hwnd, WM_NULL);
        assert_eq!(take_told(page.hwnd), 0);
        page.rename(&mut page.state.borrow_mut(), Some("Open"));
        send(page.hwnd, WM_NULL);
        assert_eq!(take_told(page.hwnd), 1);
        page.close();
    }

    #[test]
    fn busy_window_looks_for_news_once_it_is_free() {
        let _alone = alone();
        let page = ToldPage::new();
        // SAFETY: `hwnd` is our window.
        let takes_timer = || unsafe { KillTimer(Some(page.hwnd), MISSED_TOLD_TIMER) }.is_ok();
        page.state.borrow_mut().focused = true;
        send(page.hwnd, WM_NULL);

        let busy = page.state.borrow_mut();
        send(page.hwnd, WM_APP_TOLD);
        drop(busy);
        send(page.hwnd, WM_NULL);

        assert_eq!(take_told(page.hwnd), 1, "only the one that came");
        assert!(takes_timer());
        send_to(page.hwnd, WM_TIMER, MISSED_TOLD_TIMER);
        send(page.hwnd, WM_NULL);
        assert_eq!(take_told(page.hwnd), 0);
        assert!(!takes_timer());
        page.close();
    }

    #[test]
    fn client_hears_news_the_focus_and_a_new_value() {
        let page = ToldPage::new();
        let client = Client::new(page.hwnd);
        let listened = client.listen();
        let mut so_far = Vec::new();
        let mut hear = |expected: &str| {
            send(page.hwnd, WM_NULL);
            pump_until(|| {
                so_far.extend(listened.try_iter());
                so_far.iter().any(|it| it == expected)
            });
            so_far.clear();
        };

        page.state.borrow_mut().focused = true;
        hear("Open 4");
        for _ in 0..4 {
            page.key(Key::Tab);
        }
        hear("focus Level");
        page.level.set(3);
        page.rename(&mut page.state.borrow_mut(), Some("Close"));
        hear("value 3.0");

        // A button has no value for Windows, so it is a part of the name.
        let level = Rc::clone(&page.level);
        let view = move |(): &()| {
            let mouse = Element::from(Button::primary("Mouse").on_click(1));
            mouse
                .told_value(format!("battery {}", level.get()))
                .key("mouse")
        };
        page.state.borrow_mut().program =
            Program::new((), |(): &mut (), _| (), view, Theme::dark());
        page.state.borrow_mut().resize(page.hwnd);
        page.key(Key::Tab);
        hear("focus Mouse, battery 3");
        page.level.set(2);
        page.rename(&mut page.state.borrow_mut(), None);
        hear("name Mouse, battery 2");

        // SAFETY: plain call.
        client
            .run(|found| unsafe { found.automation.RemoveAllEventHandlers() })
            .unwrap();
        let _alone = client.leave();
        page.close();
    }

    /// Returns how often the app was told that the window is hidden. Windows can give a shown
    /// window the keyboard focus and take it again meanwhile, which the app is told too.
    fn times_hidden(told: &RefCell<Vec<u8>>) -> usize {
        told.borrow().iter().filter(|msg| matches!(msg, 4)).count()
    }

    #[test]
    fn hidden_window_holds_no_graphics_and_gets_them_again() {
        with_shown_window(|hwnd, state, told| {
            state.borrow_mut().visible = true;
            for _ in 0..3 {
                state.borrow_mut().hide(hwnd);
                assert!(!state.borrow().painter.has_target());

                // A stray paint makes nothing.
                send(hwnd, WM_PAINT);
                assert!(!state.borrow().painter.has_target());

                show_again(hwnd, state);
                send(hwnd, WM_PAINT);
                assert!(state.borrow().painter.has_target());
            }
            assert_eq!(times_hidden(told), 3);
        });
    }

    #[test]
    fn minimized_window_holds_no_graphics_and_gets_them_again() {
        with_shown_window(|hwnd, state, told| {
            state.borrow_mut().visible = true;
            let change_to = |how| {
                show_as(hwnd, how);
                // On a busy machine Windows sometimes minimizes a window without telling it.
                send(hwnd, WM_SIZE);
            };

            change_to(SW_SHOWMINNOACTIVE);
            assert!(!state.borrow().painter.has_target());
            send(hwnd, WM_PAINT);
            assert!(!state.borrow().painter.has_target());
            assert_eq!(times_hidden(told), 1);

            change_to(SW_SHOWNOACTIVATE);
            send(hwnd, WM_PAINT);
            assert!(state.borrow().painter.has_target());

            // Hidden while it is minimized: told once.
            change_to(SW_SHOWMINNOACTIVE);
            state.borrow_mut().hide(hwnd);
            assert!(!state.borrow().painter.has_target());
            assert_eq!(times_hidden(told), 2);
        });
    }

    #[test]
    fn graphics_made_before_the_app_knew_of_the_window_go_when_it_hides() {
        with_shown_window(|hwnd, state, told| {
            // As after another copy showed it and it painted at once.
            state.borrow_mut().visible = false;

            state.borrow_mut().hide(hwnd);

            assert!(!state.borrow().painter.has_target());
            assert_eq!(times_hidden(told), 0);
        });
    }

    #[test]
    fn window_whose_paint_failed_is_painted_by_the_timer() {
        with_shown_window(|hwnd, state, _| {
            // As after an error: painted for Windows, and nothing to show.
            state.borrow_mut().painter.release();
            validate(hwnd);

            send_to(hwnd, WM_TIMER, REPAINT_TIMER);
            // SAFETY: the window belongs to this thread.
            let _ = unsafe { UpdateWindow(hwnd) };

            assert!(state.borrow().painter.has_target());
        });
    }

    #[test]
    fn paint_while_hidden_starts_no_timer() {
        with_shown_window(|hwnd, state, _| {
            state.borrow_mut().hide(hwnd);
            let rest = InputEvent::PointerMoved(Point::new(5.0, 5.0));
            {
                let mut state = state.borrow_mut();
                let state = &mut *state;
                state.program.handle(rest, state.painter.text());
                assert!(state.program.awaited_hint().is_some());
            }

            send(hwnd, WM_PAINT);
            assert_eq!(state.borrow().hint, None);

            show_as(hwnd, SW_SHOWNOACTIVATE);
            send(hwnd, WM_PAINT);
            assert!(state.borrow().hint.is_some());
        });
    }

    #[test]
    fn popup_opens_after_the_mouse_rested_on_its_sign() {
        with_shown_window(|hwnd, state, told| {
            let rest = InputEvent::PointerMoved(Point::new(5.0, 5.0));
            {
                let mut state = state.borrow_mut();
                let state = &mut *state;
                state.program.handle(rest, state.painter.text());
            }
            send(hwnd, WM_PAINT);
            assert!(state.borrow().program.awaited_hint().is_some());
            state.borrow_mut().focused = true;

            send_to(hwnd, WM_TIMER, HINT_TIMER);

            assert_eq!(state.borrow().program.awaited_hint(), None);
            // The keyboard focus stays, so typing and recording go on.
            assert!(state.borrow().focused);
            assert_eq!(*told.borrow(), [0; 0]);
        });
    }

    #[test]
    fn hint_of_a_disabled_button_waits_and_opens_as_the_mouse_comes_from_nothing() {
        with_shown_window(|hwnd, state, _| {
            let view = |(): &()| {
                let button = Button::<u8>::secondary("Undo").hint("Nothing to take back");
                Element::column(vec![Element::row(vec![button.into()])])
            };
            {
                let mut state = state.borrow_mut();
                let state = &mut *state;
                state.program = Program::new((), |(), _| (), view, Theme::dark());
                let size = Size::new(200.0, 100.0);
                state.program.resize(size, state.painter.text());
            }
            // Moves the mouse there; returns whether the window paints for it, and whether the
            // timer of the hint runs then.
            let move_to = |place: (i16, i16)| {
                send_mouse(&mut state.borrow_mut(), hwnd, WM_MOUSEMOVE, place);
                // SAFETY: the window belongs to this thread.
                let is_painted = unsafe { GetUpdateRect(hwnd, None, false) }.as_bool();
                // SAFETY: as above.
                let _ = unsafe { UpdateWindow(hwnd) };
                (is_painted, state.borrow().hint.is_some())
            };
            move_to((190, 90));

            assert_eq!(move_to((180, 90)), (false, false));
            assert_eq!(move_to((5, 5)), (true, true));
            assert_eq!(move_to((6, 5)), (false, true));
            assert_eq!(move_to((190, 90)), (true, false), "no timer runs on");
            assert_eq!(move_to((5, 5)), (true, true));

            send_to(hwnd, WM_TIMER, HINT_TIMER);

            assert!(state.borrow().program.root().open_popup().is_some());
            assert_eq!(state.borrow().hint, None);
        });
    }

    #[test]
    fn every_timer_has_a_number_of_its_own() {
        let timers = [
            NOTIFY_TIMER,
            SETTLE_TIMER,
            MISSED_TASKBAR_TIMER,
            MISSED_DISPLAY_TIMER,
            MISSED_SESSION_LOCK_TIMER,
            MISSED_SESSION_UNLOCK_TIMER,
            MISSED_SUSPEND_TIMER,
            MISSED_RESUME_TIMER,
            MISSED_FOCUS_TIMER,
            MISSED_TOLD_TIMER,
            TRAY_RETRY_TIMER,
            PICTURE_TIMER,
            HINT_TIMER,
            REPAINT_TIMER,
            RAW_KEYS_TIMER,
        ];

        assert_eq!(HashSet::from(timers).len(), timers.len());
    }

    fn send_to(hwnd: HWND, msg: u32, wparam: usize) {
        window_proc::<(), u8>(hwnd, msg, WPARAM(wparam), LPARAM(0));
    }

    #[test]
    fn end_of_the_session_finishes_once_also_while_the_window_is_busy() {
        with_shown_window(|hwnd, state, _| {
            let finished = Rc::new(Cell::new(0));
            let count = Rc::clone(&finished);
            on_session_end(move || count.set(count.get() + 1));

            // Another program refused to close.
            send_to(hwnd, WM_ENDSESSION, 0);
            assert_eq!(finished.get(), 0);

            let busy = state.borrow_mut();
            send_to(hwnd, WM_ENDSESSION, 1);
            drop(busy);
            send_to(hwnd, WM_ENDSESSION, 1);
            assert_eq!(finished.get(), 1);

            // The message loop ends, in case Windows leaves the process.
            message_loop().unwrap();
        });
    }

    #[test]
    fn input_that_can_click_ends_the_wait_for_the_next_picture() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let point = Point::new(5.0, 5.0);
            let cases = [
                (InputEvent::PointerMoved(point), false),
                (InputEvent::PointerReleased(point), true),
                (InputEvent::Key(Key::Space), true),
                (InputEvent::KeyRepeat(Key::Right), true),
            ];
            for (event, ends) in cases {
                // SAFETY: `hwnd` is our window; the test ends before it fires.
                unsafe { SetTimer(Some(hwnd), PICTURE_TIMER, 60_000, None) };
                state.picture_since = Some(Instant::now());

                state.input(hwnd, event);

                assert_eq!(state.picture_since.is_none(), ends, "{event:?}");
                // SAFETY: `hwnd` is our window.
                let ran = unsafe { KillTimer(Some(hwnd), PICTURE_TIMER) }.is_ok();
                assert_eq!(ran, !ends, "{event:?}");
            }
        });
    }

    #[test]
    fn press_knows_how_long_ago_the_last_one_was_while_nothing_moves() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            // Every click puts another element under the mouse.
            let clicks = Rc::new(Cell::new(0));
            let (counted, shown) = (Rc::clone(&clicks), Rc::clone(&clicks));
            let update = move |(): &mut (), _| counted.set(counted.get() + 1);
            let view = move |(): &()| {
                let map = PartMap::new(Size::new(1.0, 1.0), Vec::new());
                Element::from(map).on_click(0).key(shown.get())
            };
            state.program = Program::new((), update, view, Theme::dark());
            let size = Size::new(200.0, 100.0);
            let window = &mut *state;
            window.program.resize(size, window.painter.text());
            let point = Point::new(50.0, 50.0);
            let click = |state: &mut WindowState<(), u8>| {
                state.input(hwnd, InputEvent::PointerPressed(point));
                state.input(hwnd, InputEvent::PointerReleased(point));
                clicks.get()
            };

            assert_eq!(click(&mut state), 1);
            assert_eq!(click(&mut state), 1);
            // As if the first two were that long ago.
            state.started -= double_click(96, 1.0).time + Duration::from_millis(1);
            assert_eq!(click(&mut state), 2);
        });
    }

    #[test]
    fn double_click_has_a_time_and_an_area() {
        let DoubleClick { time, area } = double_click(96, 1.0);

        assert!(time > Duration::ZERO && time <= Duration::from_secs(5));
        assert!(area.width >= 1.0 && area.height >= 1.0, "{area:?}");
    }

    #[test]
    fn double_click_has_the_same_area_on_the_screen_at_every_scale_of_the_content() {
        let plain = double_click(96, 1.0).area;
        let grown = double_click(96, 1.25).area;

        assert!((grown.width * 1.25 - plain.width).abs() < 0.01);
        assert!((grown.height * 1.25 - plain.height).abs() < 0.01);
    }

    /// Shows a page of 3000 DIPs in `state` with a button of 100 x 40 DIPs, 30 DIPs from
    /// the left and from the top; returns how often it was clicked.
    fn show_button(state: &mut WindowState<(), u8>) -> Rc<Cell<u32>> {
        let clicks = Rc::new(Cell::new(0));
        let counted = Rc::clone(&clicks);
        let update = move |(): &mut (), _| counted.set(counted.get() + 1);
        let view = |(): &()| {
            let button = Element::spacer()
                .width(Length::Fixed(100.0))
                .height(Length::Fixed(40.0))
                .on_click(0);
            let space = |side| {
                Element::spacer()
                    .width(Length::Fixed(side))
                    .height(Length::Fixed(side))
            };
            Element::column(vec![
                space(30.0),
                Element::row(vec![space(30.0), button]),
                space(2930.0),
            ])
            .scrollable()
        };
        state.program = Program::new((), update, view, Theme::dark());
        clicks
    }

    /// Sends mouse message `msg` at the pixel `x`, `y` of the client area.
    fn send_mouse(state: &mut WindowState<(), u8>, hwnd: HWND, msg: u32, (x, y): (i16, i16)) {
        let [x0, x1] = x.to_le_bytes();
        let [y0, y1] = y.to_le_bytes();
        let at = i32::from_le_bytes([x0, x1, y0, y1]);
        state.handle(hwnd, msg, WPARAM(0), LPARAM(at as isize));
    }

    #[test]
    fn click_hits_what_is_painted_there_at_every_scale() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let state = &mut *state;
            let clicks = show_button(state);
            // A small, a large and a very large window on a screen at 100 %.
            for (client, dpi) in [(SMALL, 96), (LARGE, 110), ((3840, 2100), 123)] {
                state.fit(hwnd, 96, client);
                state.paint(hwnd);
                let scale = state.painter.target_dpi().unwrap() / 96.0;
                assert_eq!(state.content_dpi, dpi);
                assert!((scale - dpi_scale(dpi)).abs() < 0.001, "{dpi}: {scale}");
                // Two pixels inside and outside the corners of the painted button.
                let pixel =
                    |dips: f32, by: i16| i16::try_from(dips_to_pixels(dips, scale)).unwrap() + by;
                for (at, hits) in [
                    ((pixel(30.0, 2), pixel(30.0, 2)), true),
                    ((pixel(130.0, -3), pixel(70.0, -3)), true),
                    ((pixel(30.0, -3), pixel(30.0, 2)), false),
                    ((pixel(130.0, 2), pixel(70.0, -3)), false),
                    ((pixel(130.0, -3), pixel(70.0, 2)), false),
                ] {
                    clicks.set(0);
                    send_mouse(state, hwnd, WM_LBUTTONDOWN, at);
                    send_mouse(state, hwnd, WM_LBUTTONUP, at);
                    assert_eq!(clicks.get(), u32::from(hits), "{dpi}, {at:?}");
                }
            }
        });
    }

    /// The client areas of a new window and of one large enough for larger content, in pixels.
    const SMALL: (u32, u32) = (1100, 760);
    const LARGE: (u32, u32) = (2560, 1400);

    #[test]
    fn content_grows_by_the_size_in_dips_of_the_screen_and_keeps_its_scale() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let cases = [
                (96, LARGE, 110),
                // Just over the border: smaller once it is divided by the growth.
                (96, (2200, 1200), 110),
                (96, (2199, 1200), 96),
                (144, LARGE, 144),
                (144, (3840, 2100), 165),
                (192, (3840, 2100), 192),
            ];
            for (dpi, client, content_dpi) in cases {
                for _ in 0..3 {
                    state.fit(hwnd, dpi, client);
                    assert_eq!(state.content_dpi, content_dpi, "{dpi}, {client:?}");
                    assert_eq!(state.dpi, dpi, "the frame and the icons");
                }
            }
        });
    }

    #[test]
    fn double_click_has_the_same_area_on_the_screen_in_a_large_window() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            state.fit(hwnd, 96, SMALL);
            let usual = state.double_click().area.width;

            state.fit(hwnd, 96, LARGE);

            let grown = state.double_click().area.width;
            assert!(
                (grown * 110.0 / 96.0 - usual).abs() < 0.01,
                "{grown}, {usual}"
            );
        });
    }

    #[test]
    fn window_that_gets_large_keeps_how_far_it_is_scrolled() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            show_button(&mut state);
            state.fit(hwnd, 96, SMALL);
            send_mouse(&mut state, hwnd, WM_MOUSEMOVE, (60, 60));
            state.input(hwnd, InputEvent::Wheel { notches: -3.0 });
            let scrolled = state.program.scrolls().to_vec();
            assert!(scrolled[0] > 0.0);

            for client in [LARGE, (3840, 2100), SMALL] {
                state.fit(hwnd, 96, client);

                assert_eq!(state.program.scrolls(), scrolled, "{client:?}");
            }
            assert_eq!(state.content_dpi, 96);
        });
    }

    #[test]
    fn press_ends_without_a_click_when_the_scale_of_the_content_changes() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let state = &mut *state;
            for (client, expected) in [((1200, 800), 1), (LARGE, 0)] {
                let clicks = show_button(state);
                state.fit(hwnd, 96, SMALL);
                let on_button = (60, 60);
                send_mouse(state, hwnd, WM_MOUSEMOVE, on_button);
                send_mouse(state, hwnd, WM_LBUTTONDOWN, on_button);

                state.fit(hwnd, 96, client);

                let is_pointed_at = state.program.cursor() == Cursor::Hand;
                assert_eq!(is_pointed_at, expected == 1, "{client:?}");
                // The button is still there.
                send_mouse(state, hwnd, WM_LBUTTONUP, on_button);
                assert_eq!(clicks.get(), expected, "{client:?}");
            }
        });
    }

    #[test]
    fn minimized_window_keeps_the_scale_of_its_content() {
        with_shown_window(|hwnd, state, _| {
            state.borrow_mut().fit(hwnd, 96, LARGE);

            // The size that Windows gives a minimized window.
            state.borrow_mut().fit(hwnd, 96, (0, 0));

            assert_eq!(state.borrow().content_dpi, 110);
        });
    }

    /// The key W on the keyboard.
    const KEY_W: ScanCode = ScanCode::new(0x11);

    /// Shows a drawing of a keyboard with the key W in `state`, which knows that its
    /// window has the keyboard focus.
    fn show_drawing(state: &mut WindowState<(), u8>) {
        let view = |(): &()| {
            let key = MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "W");
            let map = PartMap::new(Size::new(1.0, 1.0), vec![key.pressed_by(Some(KEY_W))]);
            Element::column(vec![map.into()])
        };
        state.program = Program::new((), |(), _| (), view, Theme::dark());
        state
            .program
            .resize(Size::new(200.0, 100.0), state.painter.text());
        state.focused = true;
    }

    /// Hands `msg` about the key W to `state` and checks that Windows gets it too.
    fn send_key(hwnd: HWND, state: &mut WindowState<(), u8>, msg: u32) {
        let result = state.handle(hwnd, msg, WPARAM(0x57), LPARAM(0x0011_0001));
        assert!(result.is_none());
    }

    #[test]
    fn key_messages_hold_the_key_of_the_drawing_and_are_left_to_windows() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            show_drawing(&mut state);
            state.program.set_animations(true);
            for (down, up) in [(WM_KEYDOWN, WM_KEYUP), (WM_SYSKEYDOWN, WM_SYSKEYUP)] {
                send_key(hwnd, &mut state, down);
                assert!(state.program.is_key_down(KEY_W));

                send_key(hwnd, &mut state, up);
                state.program.advance(Duration::from_millis(150));
                assert!(!state.program.is_key_down(KEY_W));
            }
        });
    }

    #[test]
    fn time_of_what_moves_counts_from_the_event_and_through_the_paint() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            show_drawing(&mut state);

            // Moving over nothing paints nothing.
            state.input(hwnd, InputEvent::PointerMoved(Point::new(5.0, 90.0)));
            state.moved_at = None;
            state.input(hwnd, InputEvent::PointerMoved(Point::new(6.0, 90.0)));
            assert_eq!(state.moved_at, None);

            let before = Instant::now();
            state.input(hwnd, InputEvent::Held(HeldKey::Down(KEY_W)));
            let began = state.moved_at.unwrap();
            assert!(began >= before);
            // Before the paint something else happens.
            state.input(hwnd, InputEvent::Held(HeldKey::Down(KEY_W)));
            assert_eq!(state.moved_at, Some(began));

            // The next picture goes on from the time up to which this one was moved.
            state.moved_at = None;
            state.picture_since = Some(began);
            state.move_on(hwnd);
            assert!(state.moved_at.unwrap() >= began);
            assert_eq!(state.picture_since, None);

            // Nothing is made up for once the window is active again.
            state.session.locked = true;
            state.wait_for_picture(hwnd);
            assert_eq!((state.moved_at, state.picture_since), (None, None));
        });
    }

    #[test]
    fn hidden_window_makes_nothing_up_for_what_moves_once_it_is_back() {
        with_shown_window(|hwnd, state, _| {
            show_drawing(&mut state.borrow_mut());
            let timer = |state: &mut WindowState<(), u8>| {
                let timer = WPARAM(PICTURE_TIMER);
                assert!(state.handle_picture_message(hwnd, WM_TIMER, timer));
            };
            let key = |state: &mut WindowState<(), u8>, change| {
                state.input(hwnd, InputEvent::Held(change));
            };
            let effect_runs = |state: &mut WindowState<(), u8>| {
                state.visible = true;
                state.moved_at = Some(Instant::now());
                state.picture_since = state.moved_at;
            };

            // The timer fires once more after the window is gone, or before.
            effect_runs(&mut state.borrow_mut());
            state.borrow_mut().hide(hwnd);
            timer(&mut state.borrow_mut());
            assert_eq!(state.borrow().moved_at, None);
            show_again(hwnd, state);
            effect_runs(&mut state.borrow_mut());
            timer(&mut state.borrow_mut());
            key(&mut state.borrow_mut(), HeldKey::Down(KEY_W));
            state.borrow_mut().hide(hwnd);
            assert_eq!(state.borrow().moved_at, None);
            // What happens while nobody sees the window is not painted.
            key(&mut state.borrow_mut(), HeldKey::Down(KEY_W));
            assert_eq!(state.borrow().moved_at, None);

            show_again(hwnd, state);
            assert_eq!(state.borrow().moved_at, None);
        });
    }

    #[test]
    fn repeated_key_message_paints_nothing() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            show_drawing(&mut state);
            send_key(hwnd, &mut state, WM_KEYDOWN);
            // As while an effect moves: the wait for its next picture goes on.
            state.picture_since = Some(Instant::now());
            let before = invalidations();

            send_key(hwnd, &mut state, WM_KEYDOWN);

            assert!(state.picture_since.is_some());
            assert_eq!(invalidations(), before);
        });
    }

    #[test]
    fn keys_come_up_when_nobody_would_tell_that_they_do() {
        type Change = fn(HWND, &mut WindowState<(), u8>);
        let changes: [(&str, Change); 5] = [
            ("focus lost", |hwnd, state| state.cancel(hwnd, WM_KILLFOCUS)),
            ("hidden", |hwnd, state| {
                state.visible = true;
                state.hide(hwnd);
            }),
            ("locked", |hwnd, state| {
                let lock = WPARAM(WTS_SESSION_LOCK as usize);
                state.handle(hwnd, WM_WTSSESSION_CHANGE, lock, LPARAM(0));
            }),
            ("menu of the window opened", |hwnd, state| {
                state.handle(hwnd, WM_ENTERMENULOOP, WPARAM(0), LPARAM(0));
                state.program.advance(Duration::from_millis(150));
            }),
            (
                "mouse moved after the release went elsewhere",
                |hwnd, state| {
                    state.handle(hwnd, WM_MOUSEMOVE, WPARAM(0), LPARAM(0));
                    state.program.advance(Duration::from_millis(150));
                },
            ),
        ];
        for (name, change) in changes {
            with_shown_window(|hwnd, state, _| {
                let mut state = state.borrow_mut();
                show_drawing(&mut state);
                send_key(hwnd, &mut state, WM_KEYDOWN);

                change(hwnd, &mut state);

                assert!(!state.program.is_key_down(KEY_W), "{name}");
                assert!(state.keys.is_empty(), "{name}");
            });
        }
    }

    #[test]
    fn key_message_left_over_from_before_holds_nothing() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            show_drawing(&mut state);

            state.focused = false;
            send_key(hwnd, &mut state, WM_KEYDOWN);
            assert!(state.keys.is_empty());

            state.focused = true;
            state.session.locked = true;
            send_key(hwnd, &mut state, WM_KEYDOWN);
            assert!(state.keys.is_empty());
        });
    }

    /// Makes the page of `state` take every key, and returns what it is told: each key with
    /// what happened to it, and `None` once its time is over. It asks as long as the flag
    /// is set.
    fn take_keys(hwnd: HWND, state: &mut WindowState<(), u8>) -> (Rc<Cell<bool>>, Told) {
        thread_local! {
            static KEYS: RefCell<Vec<RawKey>> = const { RefCell::new(Vec::new()) };
        }
        const TAKEN: u8 = 10;
        const OVER: u8 = 11;
        KEYS.take();
        let told = Told::default();
        let takes = Rc::new(Cell::new(true));
        let update = {
            let told = Rc::clone(&told);
            move |(): &mut (), msg| match msg {
                TAKEN => told.borrow_mut().extend(KEYS.take().into_iter().map(Some)),
                OVER => told.borrow_mut().push(None),
                _ => panic!("a key did something on the page"),
            }
        };
        let view = {
            let takes = Rc::clone(&takes);
            move |(): &()| {
                let key = MapPart::new(Rect::new(0.0, 0.0, 1.0, 1.0), "W");
                let map = PartMap::new(Size::new(1.0, 1.0), vec![key.pressed_by(Some(KEY_W))]);
                let button = Element::column(vec![Element::spacer()])
                    .on_click(3)
                    .key("all");
                let page = Element::column(vec![map.into(), button]);
                if !takes.get() {
                    return page;
                }
                let on_key = |key| {
                    KEYS.with_borrow_mut(|keys| keys.push(key));
                    TAKEN
                };
                page.on_raw_key(on_key, Duration::from_secs(60), OVER)
            }
        };
        state.program = Program::new((), update, view, Theme::dark());
        let size = Size::new(200.0, 100.0);
        state.program.resize(size, state.painter.text());
        state.focused = true;
        state.follow_raw_keys(hwnd);
        (takes, told)
    }

    /// See [`take_keys`].
    type Told = Rc<RefCell<Vec<Option<RawKey>>>>;

    /// Makes exactly the keys with these virtual-key codes be down for the windows of this test.
    /// Windows is not asked: it can replace the key state of a thread whenever it likes.
    fn set_down(codes: &[VIRTUAL_KEY]) {
        set_keys(codes, &[]);
    }

    /// Does what [`set_down`] does, with these of the keys that lock something `on`.
    fn set_keys(codes: &[VIRTUAL_KEY], on: &[VIRTUAL_KEY]) {
        DOWN.set(codes.iter().map(|code| code.0).collect());
        let mut state = [0; 256];
        for code in on {
            state[usize::from(code.0)] = 1;
        }
        // SAFETY: plain call with a table of the right size.
        unsafe { SetKeyboardState(&state) }.unwrap();
    }

    /// Returns what the page was told since the last time.
    fn told_keys(told: &Told) -> Vec<(ScanCode, RawKeyChange)> {
        let told = told.take().into_iter().flatten();
        told.map(|key| (key.key, key.change)).collect()
    }

    /// Hands a message about the key with this virtual-key code and scan code to `state`;
    /// returns whether Windows gets it too. A press comes with bit 30 if it `is_repeat`.
    fn send_code(
        hwnd: HWND,
        state: &mut WindowState<(), u8>,
        (msg, code, scan): (u32, VIRTUAL_KEY, isize),
        is_repeat: bool,
    ) -> bool {
        let flags = if is_repeat { 1 << 30 } else { 0 };
        let lparam = LPARAM(flags | (scan << 16) | 1);
        let wparam = WPARAM(usize::from(code.0));
        state.handle(hwnd, msg, wparam, lparam).is_none()
    }

    #[test]
    fn page_that_takes_every_key_leaves_nothing_of_it_to_windows() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let state = &mut *state;
            let (_, told) = take_keys(hwnd, state);
            state
                .program
                .handle(InputEvent::Key(Key::Tab), state.painter.text());
            for (code, scan) in [
                (VK_RETURN, 0x1C),
                (VK_SPACE, 0x39),
                (VK_TAB, 0x0F),
                (VK_ESCAPE, 0x01),
                (VK_LEFT, 0x14B),
                // Alone they open the menu of the window.
                (VK_MENU, 0x38),
                (VK_F10, 0x44),
            ] {
                let key = if scan > 0xFF {
                    ScanCode::extended(0x4B)
                } else {
                    ScanCode::new(u8::try_from(scan).unwrap())
                };
                for (down, char, up) in [
                    (WM_KEYDOWN, WM_CHAR, WM_KEYUP),
                    (WM_SYSKEYDOWN, WM_SYSCHAR, WM_SYSKEYUP),
                ] {
                    assert!(!send_code(hwnd, state, (down, code, scan), false));
                    assert!(!send_code(hwnd, state, (down, code, scan), true));
                    assert!(!send_code(hwnd, state, (char, code, scan), false));
                    assert!(!send_code(hwnd, state, (up, code, scan), true));

                    let expected = [(key, RawKeyChange::Down), (key, RawKeyChange::Up)];
                    assert_eq!(told_keys(&told), expected);
                }
            }
            assert!(state.keys.is_empty());
        });
    }

    const KEPT_CLOSED: [UserInput; 2] = [
        UserInput::KeyDown(CODE_OF_NO_KEY),
        UserInput::KeyUp(CODE_OF_NO_KEY),
    ];

    #[test]
    fn windows_key_on_a_page_that_takes_every_key_keeps_start_closed() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let state = &mut *state;
            let (_, told) = take_keys(hwnd, state);
            let fails: fn(&[UserInput]) -> Result<(), Error> = |inputs| {
                SENT.with_borrow_mut(|sent| sent.extend(inputs));
                Err(windows::core::Error::empty().into())
            };
            // An error changes nothing for the page.
            for send_input in [state.send_input, fails] {
                state.send_input = send_input;
                for (code, scan, place) in [(VK_LWIN, 0x15B, 0x5B), (VK_RWIN, 0x15C, 0x5C)] {
                    set_down(&[code]);
                    for is_repeat in [false, true] {
                        assert!(!send_code(hwnd, state, (WM_KEYDOWN, code, scan), is_repeat));
                        assert_eq!(SENT.take(), KEPT_CLOSED);
                    }
                    set_down(&[]);
                    assert!(!send_code(hwnd, state, (WM_KEYUP, code, scan), true));
                    assert_eq!(SENT.take(), []);

                    let key = ScanCode::extended(place);
                    let expected = [(key, RawKeyChange::Down), (key, RawKeyChange::Up)];
                    assert_eq!(told_keys(&told), expected);
                }
            }
        });
    }

    #[test]
    fn nothing_is_sent_for_another_key_or_while_no_page_takes_every_key() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let state = &mut *state;
            let (takes, _) = take_keys(hwnd, state);
            let windows = (WM_KEYDOWN, VK_LWIN, 0x15B);
            for (msg, code, scan) in [
                (WM_KEYDOWN, VK_CONTROL, 0x1D),
                (WM_SYSKEYDOWN, VK_MENU, 0x38),
                (WM_SYSKEYDOWN, VK_F10, 0x44),
                (WM_KEYDOWN, VIRTUAL_KEY(0x41), 0x1E),
            ] {
                send_code(hwnd, state, (msg, code, scan), false);
            }
            state.focused = false;
            send_code(hwnd, state, windows, false);
            state.focused = true;
            state.session.locked = true;
            send_code(hwnd, state, windows, false);
            state.session.locked = false;
            takes.set(false);
            state.dispatch(11);
            assert!(state.raw_keys.is_none());
            send_code(hwnd, state, windows, false);

            assert_eq!(SENT.take(), []);
        });
    }

    #[test]
    fn key_that_keeps_start_closed_tells_the_page_nothing() {
        assert_eq!(
            crate::user_input::scan_code(CODE_OF_NO_KEY),
            0,
            "no keyboard has it"
        );
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let state = &mut *state;
            let (takes, told) = take_keys(hwnd, state);
            for does_take in [true, false] {
                takes.set(does_take);
                state.dispatch(11);
                assert_eq!(state.raw_keys.is_some(), does_take);
                told.take();
                for msg in [WM_KEYDOWN, WM_KEYUP] {
                    let key = (msg, VIRTUAL_KEY(CODE_OF_NO_KEY), 0);
                    assert_eq!(send_code(hwnd, state, key, false), !does_take);
                }
                assert_eq!(told.take(), []);
                assert!(state.keys.is_empty());
            }
            assert_eq!(SENT.take(), []);
        });
    }

    #[test]
    fn alt_f4_closes_also_while_the_page_takes_every_key() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let (_, told) = take_keys(hwnd, &mut state);

            let alt = (WM_SYSKEYDOWN, VK_MENU, 0x38);
            assert!(!send_code(hwnd, &mut state, alt, false));
            let f4 = (WM_SYSKEYDOWN, VK_F4, 0x3E);
            assert!(send_code(hwnd, &mut state, f4, false));

            let alt = ScanCode::new(0x38);
            assert_eq!(told_keys(&told), [(alt, RawKeyChange::Down)]);
            // Without Alt it is a key like any other.
            assert!(!send_code(
                hwnd,
                &mut state,
                (WM_KEYDOWN, VK_F4, 0x3E),
                false
            ));
        });
    }

    #[test]
    fn key_held_as_the_page_starts_or_ends_to_take_every_key_does_nothing_more() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let state = &mut *state;
            show_drawing(state);
            send_key(hwnd, state, WM_KEYDOWN);
            let (takes, told) = take_keys(hwnd, state);

            // Held from before, W by the window and Alt not even by that.
            let (w, alt) = (VIRTUAL_KEY(0x57), ScanCode::new(0x38));
            set_down(&[w, VK_MENU, VK_RETURN]);
            assert!(!send_code(hwnd, state, (WM_KEYDOWN, w, 0x11), true));
            assert!(!send_code(
                hwnd,
                state,
                (WM_SYSKEYDOWN, VK_MENU, 0x38),
                true
            ));
            assert_eq!(told_keys(&told), []);
            assert!(!send_code(hwnd, state, (WM_KEYUP, w, 0x11), true));
            assert!(!send_code(hwnd, state, (WM_SYSKEYUP, VK_MENU, 0x38), true));
            let ups = [(KEY_W, RawKeyChange::Up), (alt, RawKeyChange::Up)];
            assert_eq!(told_keys(&told), ups);

            // Down when it ends. The page takes no key from its first message on.
            let enter = |msg| (msg, VK_RETURN, 0x1C);
            assert!(!send_code(
                hwnd,
                state,
                (WM_SYSKEYDOWN, VK_MENU, 0x38),
                false
            ));
            takes.set(false);
            assert!(!send_code(hwnd, state, enter(WM_KEYDOWN), false));
            assert!(state.raw_keys.is_none());
            told.take();
            state
                .program
                .handle(InputEvent::Key(Key::Tab), state.painter.text());
            assert!(!send_code(hwnd, state, enter(WM_CHAR), false));
            assert!(!send_code(hwnd, state, enter(WM_KEYDOWN), true));
            assert!(!send_code(hwnd, state, enter(WM_KEYUP), true));
            assert!(!send_code(
                hwnd,
                state,
                (WM_SYSKEYDOWN, VK_MENU, 0x38),
                true
            ));
            assert!(!send_code(hwnd, state, (WM_SYSKEYUP, VK_MENU, 0x38), true));
            assert_eq!(told.take(), []);

            // From the next press on they work as always.
            set_down(&[]);
            assert!(send_code(
                hwnd,
                state,
                (WM_SYSKEYDOWN, VK_MENU, 0x38),
                false
            ));
            assert!(send_code(hwnd, state, (WM_SYSKEYUP, VK_MENU, 0x38), true));
            assert!(state.keys.is_empty());
        });
    }

    #[test]
    fn page_that_takes_every_key_hears_of_both_modifiers_of_a_pair() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let (_, told) = take_keys(hwnd, &mut state);
            let w = VIRTUAL_KEY(0x57);
            for (code, scans, sides) in [
                (VK_SHIFT, [0x2A, 0x36], [VK_LSHIFT, VK_RSHIFT]),
                (VK_CONTROL, [0x1D, 0x11D], [VK_CONTROL; 2]),
                (VK_MENU, [0x38, 0x138], [VK_MENU; 2]),
            ] {
                set_down(&[code, sides[0], sides[1], w]);
                // Windows has one code for both, so the second one looks like a repeat.
                for (msg, code, scan, is_repeat) in [
                    (WM_KEYDOWN, code, scans[0], false),
                    (WM_KEYDOWN, code, scans[0], true),
                    (WM_KEYDOWN, code, scans[1], true),
                    (WM_KEYDOWN, code, scans[1], true),
                    (WM_KEYDOWN, w, 0x11, false),
                ] {
                    send_code(hwnd, &mut state, (msg, code, scan), is_repeat);
                }

                let place = |scan: isize| {
                    let [code, prefix, ..] = scan.to_le_bytes();
                    if prefix == 0 {
                        ScanCode::new(code)
                    } else {
                        ScanCode::extended(code)
                    }
                };
                let keys = [place(scans[0]), place(scans[1]), KEY_W];
                let downs = keys.map(|key| (key, RawKeyChange::Down));
                assert_eq!(told_keys(&told), downs);
                state.keys.clear();
            }
        });
    }

    #[test]
    fn page_that_takes_every_key_hears_of_alt_gr_that_nobody_pressed_ctrl() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let (_, told) = take_keys(hwnd, &mut state);
            set_down(&[VK_CONTROL, VK_MENU]);
            let (ctrl, alt) = ((VK_CONTROL, 0x1D), (VK_MENU, 0x138));

            // All messages of a test have the same time, as the two of AltGr do. The app's
            // `key_recording` is tested with what comes out here.
            for (msg, (code, scan), is_repeat) in [
                (WM_KEYDOWN, ctrl, false),
                (WM_KEYDOWN, alt, false),
                (WM_KEYDOWN, ctrl, true),
                (WM_KEYDOWN, alt, true),
                (WM_KEYUP, ctrl, true),
                (WM_KEYUP, alt, true),
            ] {
                assert!(!send_code(hwnd, &mut state, (msg, code, scan), is_repeat));
            }

            let (ctrl, alt) = (ScanCode::new(0x1D), ScanCode::extended(0x38));
            let expected = [
                (ctrl, RawKeyChange::Down),
                (ctrl, RawKeyChange::NeverDown),
                (alt, RawKeyChange::Down),
                (alt, RawKeyChange::Up),
            ];
            assert_eq!(told_keys(&told), expected);
        });
    }

    #[test]
    fn page_that_takes_every_key_hears_that_shift_stayed_down_for_the_number_pad() {
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let (_, told) = take_keys(hwnd, &mut state);
            let (shift, home) = ((VK_SHIFT, 0x2A), (VK_HOME, 0x47));

            // All have the same time here too. The app is tested with what comes out.
            for (msg, (code, scan), down) in [
                (WM_KEYDOWN, shift, &[VK_SHIFT, VK_LSHIFT][..]),
                (WM_KEYUP, shift, &[]),
                (WM_KEYDOWN, home, &[VK_HOME]),
                (WM_KEYUP, home, &[]),
                (WM_KEYDOWN, shift, &[VK_SHIFT, VK_LSHIFT]),
            ] {
                set_keys(down, &[VK_NUMLOCK]);
                assert!(!send_code(hwnd, &mut state, (msg, code, scan), false));
            }

            let (shift, pad) = (ScanCode::new(0x2A), ScanCode::new(0x47));
            let expected = [
                (shift, RawKeyChange::Down),
                (shift, RawKeyChange::Up),
                (shift, RawKeyChange::NeverUp),
                (pad, RawKeyChange::Down),
                (pad, RawKeyChange::Up),
            ];
            assert_eq!(told_keys(&told), expected);
        });
    }

    #[test]
    fn timer_for_the_page_that_takes_every_key_runs_only_meanwhile() {
        // SAFETY: `hwnd` is our window.
        let takes_timer = |hwnd| unsafe { KillTimer(Some(hwnd), RAW_KEYS_TIMER) }.is_ok();
        with_shown_window(|hwnd, state, _| {
            let mut state = state.borrow_mut();
            let (takes, told) = take_keys(hwnd, &mut state);
            assert!(takes_timer(hwnd));

            let timer = WPARAM(RAW_KEYS_TIMER);
            takes.set(false);
            assert!(state.handle(hwnd, WM_TIMER, timer, LPARAM(0)).is_some());
            assert_eq!(told.take(), [None]);
            assert!(state.raw_keys.is_none());

            takes.set(true);
            state.dispatch(11);
            assert!(state.raw_keys.is_some());
            takes.set(false);
            state.dispatch(11);
            assert!(state.raw_keys.is_none());
            assert!(!takes_timer(hwnd));
        });
    }

    /// Tells whether the timer for a missed loss of the focus runs, and stops it.
    fn take_focus_timer(hwnd: HWND) -> bool {
        // SAFETY: `hwnd` is our window.
        unsafe { KillTimer(Some(hwnd), MISSED_FOCUS_TIMER) }.is_ok()
    }

    #[test]
    fn focus_lost_while_busy_is_told_once_the_window_is_free() {
        with_missed_focus(|hwnd, _, told| {
            send_to(hwnd, WM_TIMER, MISSED_FOCUS_TIMER);

            assert_eq!(*told.borrow(), [1]);
            assert!(!take_focus_timer(hwnd));
        });
    }

    #[test]
    fn focus_lost_while_busy_is_not_made_up_for_once_it_was_told() {
        with_missed_focus(|hwnd, state, told| {
            // As when the window reads its messages: it has no focus.
            state.borrow_mut().follow_focus(hwnd);

            assert_eq!(*told.borrow(), [1]);
            assert!(!take_focus_timer(hwnd));
        });
    }

    #[test]
    fn focus_lost_while_busy_takes_a_held_press_away() {
        for is_lost in [false, true] {
            with_missed_focus(|hwnd, state, told| {
                let mut state = state.borrow_mut();
                let state = &mut *state;
                let point = Point::new(5.0, 5.0);
                let text = state.painter.text();
                state.program.resize(Size::new(200.0, 100.0), text);
                state
                    .program
                    .handle(InputEvent::PointerPressed(point), text);

                if is_lost {
                    state.follow_focus(hwnd);
                }
                let text = state.painter.text();
                state
                    .program
                    .handle(InputEvent::PointerReleased(point), text);

                let expected = if is_lost { 1 } else { 3 };
                assert_eq!(*told.borrow(), [expected]);
            });
        }
    }

    #[test]
    fn focus_lost_while_busy_is_made_up_for_quickly() {
        with_missed_focus(|hwnd, _, _| {
            let missed = Instant::now();
            let mut msg = MSG::default();
            // SAFETY: `msg` is a valid place for the next message.
            let _ = unsafe { GetMessageW(&raw mut msg, Some(hwnd), WM_TIMER, WM_TIMER) };

            assert_eq!(msg.wParam, WPARAM(MISSED_FOCUS_TIMER));
            let waited = missed.elapsed();
            assert!(waited < Duration::from_millis(500), "{waited:?}");
        });
    }

    #[test]
    fn session_resumes_once_when_neither_locked_nor_asleep() {
        let resumed = |messages: &[(u32, u32)]| {
            let mut pause = SessionPause::default();
            let results = messages.iter().map(|&(msg, event)| {
                let was_paused = pause.is_paused();
                pause.apply(msg, WPARAM(event as usize)).unwrap();
                pause.has_resumed(was_paused)
            });
            results.collect::<Vec<_>>()
        };
        let lock = (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK);
        let unlock = (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK);
        let sleep = (WM_POWERBROADCAST, PBT_APMSUSPEND);
        let wake = (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC);

        assert_eq!(resumed(&[lock, unlock, unlock]), [false, true, false]);
        assert_eq!(resumed(&[sleep, wake, wake]), [false, true, false]);
        assert_eq!(
            resumed(&[lock, sleep, wake, unlock]),
            [false, false, false, true]
        );
    }

    #[test]
    fn sleep_counts_more_than_a_locked_desktop() {
        let mut pause = SessionPause::default();
        let mut state_after = |msg, event: u32| {
            pause.apply(msg, WPARAM(event as usize)).unwrap();
            pause.state()
        };

        let locked = state_after(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK);
        assert_eq!(locked, SessionState::Locked);
        let asleep = state_after(WM_POWERBROADCAST, PBT_APMSUSPEND);
        assert_eq!(asleep, SessionState::Asleep);
        let awake = state_after(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC);
        assert_eq!(awake, SessionState::Locked);
        let unlocked = state_after(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK);
        assert_eq!(unlocked, SessionState::Active);
    }

    #[test]
    fn missed_session_and_power_messages_round_trip_and_cancel_opposites() {
        let cases = [
            (
                WM_WTSSESSION_CHANGE,
                WPARAM(WTS_SESSION_LOCK as usize),
                MISSED_SESSION_LOCK_TIMER,
                MISSED_SESSION_UNLOCK_TIMER,
                WPARAM(WTS_SESSION_LOCK as usize),
            ),
            (
                WM_WTSSESSION_CHANGE,
                WPARAM(WTS_SESSION_UNLOCK as usize),
                MISSED_SESSION_UNLOCK_TIMER,
                MISSED_SESSION_LOCK_TIMER,
                WPARAM(WTS_SESSION_UNLOCK as usize),
            ),
            (
                WM_POWERBROADCAST,
                WPARAM(PBT_APMSUSPEND as usize),
                MISSED_SUSPEND_TIMER,
                MISSED_RESUME_TIMER,
                WPARAM(PBT_APMSUSPEND as usize),
            ),
            (
                WM_POWERBROADCAST,
                WPARAM(PBT_APMRESUMESUSPEND as usize),
                MISSED_RESUME_TIMER,
                MISSED_SUSPEND_TIMER,
                WPARAM(PBT_APMRESUMEAUTOMATIC as usize),
            ),
        ];

        let mut pause = SessionPause::default();
        for (msg, wparam, expected_timer, expected_opposing, replayed_wparam) in cases {
            assert_eq!(
                missed_session_timer(msg, wparam),
                Some((expected_timer, expected_opposing))
            );
            let (replayed_msg, replayed_wp) = missed_session_message(expected_timer).unwrap();
            assert_eq!((replayed_msg, replayed_wp), (msg, replayed_wparam));
            assert!(pause.apply(replayed_msg, replayed_wp).is_some());
        }
        assert!(!pause.is_paused());
        assert_eq!(missed_session_timer(WM_PAINT, WPARAM(0)), None);
        assert_eq!(missed_session_message(MISSED_DISPLAY_TIMER), None);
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
    fn key_event_is_a_repeat_when_the_key_was_down_already() {
        let event = |lparam| key_event(WPARAM(usize::from(VK_RIGHT.0)), LPARAM(lparam));

        // Scan code 0x4D, extended key, repeat count 1.
        assert_eq!(event(0x014D_0001), Some(InputEvent::Key(Key::Right)));
        assert_eq!(event(0x414D_0001), Some(InputEvent::KeyRepeat(Key::Right)));
        // The neighbours of the bit mean something else.
        assert_eq!(event(0xA14D_0001), Some(InputEvent::Key(Key::Right)));
        assert_eq!(key_event(WPARAM(0x41), LPARAM(0x4000_0001)), None);
    }

    #[test]
    fn wheel_event_tells_zoom_by_the_control_key() {
        let wheel = |notches| InputEvent::Wheel { notches };
        let zoom = |notches| InputEvent::Zoom { notches };

        assert_eq!(wheel_event(WPARAM(0x0078_0000)), wheel(1.0));
        // Shift and the left button.
        assert_eq!(wheel_event(WPARAM(0x0078_0005)), wheel(1.0));
        assert_eq!(wheel_event(WPARAM(0x0078_0008)), zoom(1.0));
        assert_eq!(wheel_event(WPARAM(0xff88_000c)), zoom(-1.0));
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
