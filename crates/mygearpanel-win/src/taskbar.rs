//! Battery widgets on the taskbar: small windows left of the notification
//! area.
//!
//! Each widget is a child window of the taskbar (`Shell_TrayWnd`), so it
//! moves with it: it slides in and out with an auto-hidden taskbar and goes
//! behind full-screen apps like the taskbar does. It is a layered window,
//! because Windows 11 shows no other kind inside the taskbar.
//! Each shows a native tooltip on hover.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::OnceLock;

use mygearpanel_ui::Theme;
use mygearpanel_ui::element::{Draw, State};
use mygearpanel_ui::shell::{TaskbarWidget, WidgetId, fit_widgets};
use mygearpanel_ui::widget::{BATTERY_BADGE_SIZE, BatteryBadge};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, QUERY_USER_NOTIFICATION_STATE, QUNS_BUSY,
    QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHAppBarMessage,
    SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, FindWindowW, GWLP_USERDATA,
    GetCursorPos, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HWND_TOP, IDC_ARROW,
    IsWindow, IsWindowVisible, LoadCursorW, MA_NOACTIVATE, PostMessageW, RegisterClassExW,
    RegisterWindowMessageW, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, WM_APP, WM_DPICHANGED_AFTERPARENT, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY, WM_RBUTTONDOWN, WM_RBUTTONUP, WNDCLASSEXW,
    WS_CHILD, WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOPARENTNOTIFY,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::layered::LayeredPainter;
use crate::paint::{dips_to_pixels, dpi_scale, pixels_to_dips, window_dpi};
use crate::tooltip::Tooltip;
use crate::tray::show_menu;
use crate::window::size_of_u32;

/// Posted by a widget window to the host window: `wparam` is the widget's
/// id, `lparam` a [`WidgetEvent`] code.
pub(crate) const WM_APP_WIDGET: u32 = WM_APP + 5;
/// Class name of the widget windows.
const WIDGET_CLASS: PCWSTR = w!("MyGearPanelTaskbarWidget");
/// Space between the notification area and the first widget, and between
/// two widgets, in DIPs.
const GAP: f32 = 4.0;
/// Share of the taskbar width, from its left edge, kept free for the task
/// buttons. This is a heuristic for the centred task buttons of Windows 11:
/// Windows does not tell where they end.
const TASK_BUTTONS_SHARE: i32 = 65;
/// Most windows read when looking for other programs' items.
const MAX_WINDOWS: usize = 4_096;
/// The left and right button flags in the `wparam` of mouse messages
/// (`MK_LBUTTON`, `MK_RBUTTON`).
const BUTTONS_HELD: usize = 0x0003;

/// What the user did with a widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WidgetAction {
    /// Clicked the widget.
    Click(WidgetId),
    /// Chose the context menu entry at this index on the widget.
    Menu(WidgetId, usize),
}

/// What a widget window reports to the host window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WidgetEvent {
    /// A left click.
    Click,
    /// A right click: the context menu is wanted.
    ContextMenu,
    /// The widget's DPI changed; the widgets must be placed again.
    DpiChanged,
}

impl WidgetEvent {
    /// Every event, at the index of its code.
    const ALL: [Self; 3] = [Self::Click, Self::ContextMenu, Self::DpiChanged];

    fn code(self) -> isize {
        match self {
            Self::Click => 0,
            Self::ContextMenu => 1,
            Self::DpiChanged => 2,
        }
    }

    fn from_code(code: isize) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.code() == code)
    }
}

/// One requested widget.
struct Wanted {
    id: WidgetId,
    /// What the widget draws.
    badge: BatteryBadge,
    /// Its hover text.
    tooltip: String,
}

/// The battery widgets on the taskbar, one window per requested widget,
/// shown while it fits.
///
/// Its windows report to the host window, which must pass its messages to
/// [`TaskbarWidgets::handle`].
pub(crate) struct TaskbarWidgets {
    /// The window that gets the widgets' events.
    host: HWND,
    /// The taskbar the windows are in; `None` before the first window.
    bar: Option<HWND>,
    /// Requested widgets in the order of the bar.
    requested: Vec<Wanted>,
    /// Theme the widgets are drawn with.
    theme: Theme,
    /// The widget windows, by id.
    windows: BTreeMap<WidgetId, WidgetWindow>,
    /// Ids of the widgets that were last placed, whether they fit or not.
    measured: Vec<WidgetId>,
    /// Ids of the widgets that fit, in order, when they were last placed.
    fitted: Vec<WidgetId>,
}

impl TaskbarWidgets {
    /// Prepares widgets that report to `host`; no window is made before
    /// [`TaskbarWidgets::update`] asks for one.
    pub(crate) fn new(host: HWND, theme: &Theme) -> Self {
        register_class();
        Self {
            host,
            bar: None,
            requested: Vec::new(),
            theme: theme.clone(),
            windows: BTreeMap::new(),
            measured: Vec::new(),
            fitted: Vec::new(),
        }
    }

    /// Shows `widgets` (in the order of the bar), as many as fit; returns the ids
    /// of the ones that fit (see [`TaskbarWidgets::fitted`]).
    pub(crate) fn update<Msg>(
        &mut self,
        widgets: &[TaskbarWidget<Msg>],
        theme: &Theme,
    ) -> Vec<WidgetId> {
        if *theme != self.theme {
            theme.clone_into(&mut self.theme);
            for window in self.windows.values_mut() {
                window.painted = false;
            }
        }
        self.requested = widgets
            .iter()
            .map(|widget| Wanted {
                id: widget.id,
                badge: widget.badge,
                tooltip: widget.tooltip.clone(),
            })
            .collect();
        self.sync();
        self.fitted.clone()
    }

    /// Ids of the widgets that fit on the taskbar, in order. This stays as
    /// it was while the taskbar is hidden, so the tray icon does not come and
    /// go with the taskbar.
    pub(crate) fn fitted(&self) -> &[WidgetId] {
        &self.fitted
    }

    /// Places the widgets again for the taskbar as it is now.
    pub(crate) fn place_again(&mut self) {
        if self.requested.is_empty() && self.windows.is_empty() {
            return;
        }
        self.sync();
    }

    /// Makes all windows again, e.g. after Explorer restarted: the old
    /// taskbar took its child windows with it.
    pub(crate) fn recreate(&mut self) {
        self.windows.clear();
        self.measured.clear();
        self.bar = None;
        self.sync();
    }

    /// Handles a message of the host window; returns what the user chose.
    ///
    /// A right click shows the context menu with `menu` and returns only
    /// after it closes.
    pub(crate) fn handle(
        &mut self,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        menu: &[String],
    ) -> Option<WidgetAction> {
        if msg != WM_APP_WIDGET {
            return None;
        }
        let id = WidgetId::try_from(wparam.0).ok()?;
        // The widget may have been removed after it posted the event.
        if !self.windows.contains_key(&id) {
            return None;
        }
        match WidgetEvent::from_code(lparam.0)? {
            WidgetEvent::Click => Some(WidgetAction::Click(id)),
            WidgetEvent::ContextMenu => {
                let mut at = POINT::default();
                // SAFETY: `at` is a valid place for the result.
                unsafe { GetCursorPos(&raw mut at) }.ok()?;
                show_menu(self.host, menu, at).map(|index| WidgetAction::Menu(id, index))
            }
            WidgetEvent::DpiChanged => {
                self.place_again();
                None
            }
        }
    }

    /// Makes the windows match the requested widgets and places them.
    fn sync(&mut self) {
        let bar = find_taskbar();
        if bar != self.bar {
            // A new taskbar: the windows of the old one are gone with it.
            self.windows.clear();
            self.measured.clear();
            self.bar = bar;
        }
        self.windows.retain(|id, window| {
            window.exists() && self.requested.iter().any(|wanted| wanted.id == *id)
        });
        if let Some(bar) = bar {
            for wanted in &self.requested {
                match self.windows.get_mut(&wanted.id) {
                    Some(window) => window.set_content(wanted.badge, &wanted.tooltip),
                    None => {
                        if let Some(window) = WidgetWindow::new(bar, self.host, wanted) {
                            self.windows.insert(wanted.id, window);
                        }
                    }
                }
            }
        }
        self.place(bar);
        self.show();
    }

    /// Gives the windows their places on `bar`, as many as fit.
    fn place(&mut self, bar: Option<HWND>) {
        let ids: Vec<WidgetId> = self
            .requested
            .iter()
            .map(|wanted| wanted.id)
            .filter(|id| self.windows.contains_key(id))
            .collect();
        // Other programs hide their items with the taskbar, so there is
        // nothing to measure then: the widgets keep their places.
        if ids == self.measured && bar.is_some_and(is_hidden) {
            return;
        }
        let measured = bar.and_then(|bar| measure(bar, &ids));
        let dpi = bar.map_or(96, taskbar_dpi);
        if ids == self.measured
            && measured
                .as_ref()
                .is_some_and(|measured| self.stays_put(&ids, measured, dpi))
        {
            return;
        }
        let rects: Vec<(WidgetId, RECT)> = measured.map_or_else(Vec::new, |measured| {
            let bar = measured.bar;
            measured
                .ideal
                .into_iter()
                .map(|(id, rect)| (id, relative_to(rect, bar)))
                .collect()
        });
        for (id, window) in &mut self.windows {
            let rect = rects
                .iter()
                .find(|(placed, _)| placed == id)
                .map(|&(_, rect)| rect);
            window.move_to(rect, dpi);
        }
        self.measured = ids;
    }

    /// Whether the placed windows among `ids` may stay where they are: they
    /// are drawn at `dpi` already and [`stays`] holds for them.
    fn stays_put(&self, ids: &[WidgetId], measured: &Measured, dpi: u32) -> bool {
        let mut current = Vec::new();
        for id in ids {
            let Some(window) = self.windows.get(id) else {
                continue;
            };
            let Some(place) = window.place else {
                continue;
            };
            if window.dpi != dpi {
                return false;
            }
            current.push((*id, from_relative(place, measured.bar)));
        }
        stays(&current, measured)
    }

    /// Paints the windows whose content changed, shows the placed ones and
    /// hides the rest.
    fn show(&mut self) {
        // The painter lives only while it paints: kept, it wakes the app now
        // and then.
        let needs_painter = self
            .windows
            .values()
            .any(|window| window.place.is_some() && !window.painted);
        let mut painter = needs_painter
            .then(|| LayeredPainter::new(&self.theme).ok())
            .flatten();
        for window in self.windows.values_mut() {
            window.show(painter.as_mut(), &self.theme);
        }
        // A widget that could not be painted is hidden: it counts as not
        // fitting, so the tray icon shows, and the next placing tries again.
        self.fitted = self
            .requested
            .iter()
            .map(|wanted| wanted.id)
            .filter(|id| self.windows.get(id).is_some_and(|window| window.visible))
            .collect();
    }
}

/// Whether moving a painted widget from `before` to `after` needs new
/// pixels: only a new size or DPI does, because a layered window keeps its
/// content when it moves.
fn needs_paint(before: Option<RECT>, after: RECT, dpi_before: u32, dpi_after: u32) -> bool {
    let size = |rect: RECT| (rect.right - rect.left, rect.bottom - rect.top);
    dpi_before != dpi_after || before.is_none_or(|before| size(before) != size(after))
}

/// One widget window and what it draws.
struct WidgetWindow {
    hwnd: HWND,
    /// Used by the window procedure through the window's user data; made by
    /// `Box::into_raw` and freed on drop, after the window.
    view: *mut WidgetView,
    /// The window's place on the taskbar; `None` if it does not fit.
    place: Option<RECT>,
    /// Whether the window holds the current content.
    painted: bool,
    /// Whether the window is shown.
    visible: bool,
    badge: BatteryBadge,
    /// DPI the window is drawn at.
    dpi: u32,
    /// What a screen reader calls it, the text of the window: the hover text.
    name: String,
    /// The hover text; `None` if the tooltip could not be made.
    tooltip: Option<Tooltip>,
}

impl WidgetWindow {
    /// Makes the (still hidden) window of widget `wanted` in taskbar `bar`.
    fn new(bar: HWND, host: HWND, wanted: &Wanted) -> Option<Self> {
        // SAFETY: asks for the handle of our own executable.
        let instance = unsafe { GetModuleHandleW(None) }.ok()?;
        // SAFETY: the class name is a static wide string; a `bar` that has
        // gone only makes the call fail.
        let hwnd = unsafe {
            CreateWindowExW(
                // No parent notifications: they would make our thread wait for
                // Explorer.
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY,
                WIDGET_CLASS,
                PCWSTR::null(),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                0,
                0,
                Some(bar),
                None,
                Some(instance.into()),
                None,
            )
        }
        .ok()?;
        let view = Box::into_raw(Box::new(WidgetView {
            id: wanted.id,
            host,
            pressed: Cell::new(None),
        }));
        let address = view.expose_provenance().cast_signed();
        // SAFETY: the pointed-to view lives until the drop of `WidgetWindow`,
        // which clears the pointer before it frees the view.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, address) };
        let mut window = Self {
            hwnd,
            view,
            place: None,
            painted: false,
            visible: false,
            badge: wanted.badge,
            dpi: 96,
            name: String::new(),
            tooltip: Tooltip::new(hwnd, &wanted.tooltip),
        };
        window.set_name(&wanted.tooltip);
        Some(window)
    }

    /// Whether the window is still there; Explorer may have destroyed it.
    fn exists(&self) -> bool {
        // SAFETY: plain query of a handle.
        unsafe { IsWindow(Some(self.hwnd)) }.as_bool()
    }

    /// Takes the badge to draw and the text shown on hover, which also names the
    /// window, from now on.
    fn set_content(&mut self, badge: BatteryBadge, tooltip: &str) {
        if let Some(shown) = &mut self.tooltip {
            shown.set_text(tooltip);
        }
        self.set_name(tooltip);
        if self.badge != badge {
            self.badge = badge;
            self.painted = false;
        }
    }

    /// Names the window for a screen reader.
    fn set_name(&mut self, name: &str) {
        if name != self.name {
            name.clone_into(&mut self.name);
            // SAFETY: `hwnd` is our window; Windows copies the text.
            let _ = unsafe { SetWindowTextW(self.hwnd, &HSTRING::from(name)) };
        }
    }

    /// Moves the window to `rect` (on the taskbar), to be drawn at `dpi`;
    /// `None` means it does not fit.
    fn move_to(&mut self, rect: Option<RECT>, dpi: u32) {
        if rect == self.place && dpi == self.dpi {
            return;
        }
        if rect.is_none_or(|rect| needs_paint(self.place, rect, self.dpi, dpi)) {
            self.painted = false;
        }
        self.dpi = dpi;
        self.place = rect.filter(|rect| {
            // SAFETY: `hwnd` is our window.
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOP),
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOACTIVATE,
                )
            }
            .is_ok()
        });
    }

    /// Shows the window if it has a place and its content is painted (now,
    /// if needed), otherwise hides it.
    fn show(&mut self, painter: Option<&mut LayeredPainter>, theme: &Theme) {
        if let (Some(rect), Some(painter), false) = (self.place, painter, self.painted) {
            let size = SIZE {
                cx: rect.right - rect.left,
                cy: rect.bottom - rect.top,
            };
            let badge = self.badge;
            self.painted = painter
                .paint(self.hwnd, size, self.dpi, |canvas, area| {
                    badge.paint(area, canvas, theme, State::default());
                })
                .is_ok();
        }
        let visible = self.place.is_some() && self.painted;
        if visible != self.visible {
            self.visible = visible;
            let command = if visible { SW_SHOWNA } else { SW_HIDE };
            // SAFETY: plain call; the result is the earlier visibility,
            // not an error.
            let _ = unsafe { ShowWindow(self.hwnd, command) };
        }
    }
}

impl Drop for WidgetWindow {
    fn drop(&mut self) {
        // The tooltip first, while the window it watches still exists.
        drop(self.tooltip.take());
        if self.exists() {
            // No later message may reach the view.
            // SAFETY: stores a value on our own window.
            unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
            // SAFETY: the window belongs to this thread.
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
        // SAFETY: `new` got the pointer from `Box::into_raw`; the window no
        // longer refers to it and it is freed only here.
        drop(unsafe { Box::from_raw(self.view) });
    }
}

/// What the window procedure of a widget needs.
struct WidgetView {
    id: WidgetId,
    host: HWND,
    /// What releasing the mouse button pressed on the widget will mean;
    /// `None` if none was pressed here.
    pressed: Cell<Option<WidgetEvent>>,
}

impl WidgetView {
    /// Handles one message of the widget window; `None` passes it to
    /// `DefWindowProcW`.
    fn handle(&self, msg: u32, wparam: WPARAM) -> Option<LRESULT> {
        match msg {
            WM_LBUTTONDOWN => {
                self.pressed.set(Some(WidgetEvent::Click));
                Some(LRESULT(0))
            }
            WM_RBUTTONDOWN => {
                self.pressed.set(Some(WidgetEvent::ContextMenu));
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                self.release(WidgetEvent::Click);
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                self.release(WidgetEvent::ContextMenu);
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                // The button was released somewhere else.
                if wparam.0 & BUTTONS_HELD == 0 {
                    self.pressed.set(None);
                }
                None
            }
            WM_DPICHANGED_AFTERPARENT => {
                self.report(WidgetEvent::DpiChanged);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    /// Reports `event` if its button was pressed on this widget too, not
    /// only released here at the end of a drag.
    fn release(&self, event: WidgetEvent) {
        if self.pressed.take() == Some(event) {
            self.report(event);
        }
    }

    /// Posts `event` to the host window, which handles it once the current
    /// message is done (a context menu must not run inside this one).
    fn report(&self, event: WidgetEvent) {
        let Ok(id) = usize::try_from(self.id) else {
            return;
        };
        // A failure means the host is gone; nobody is left to tell.
        // SAFETY: posting a message never dereferences anything.
        let _ = unsafe {
            PostMessageW(
                Some(self.host),
                WM_APP_WIDGET,
                WPARAM(id),
                LPARAM(event.code()),
            )
        };
    }
}

/// The window procedure of the widget windows: hands messages to the
/// [`WidgetView`] stored in the window, if any.
extern "system" fn widget_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        // A click must not take the focus from the app the user works in.
        WM_MOUSEACTIVATE => return LRESULT(isize::try_from(MA_NOACTIVATE).unwrap_or(0)),
        WM_NCDESTROY => {
            // The window is gone: no later message may reach the view.
            // SAFETY: `hwnd` is still valid during WM_NCDESTROY.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        }
        _ => {}
    }
    // SAFETY: reads a value stored on our own window.
    let stored = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    let address = stored.cast_unsigned();
    if address != 0 {
        let view = std::ptr::with_exposed_provenance::<WidgetView>(address);
        // SAFETY: `WidgetWindow::new` stored this pointer to a live view,
        // and it is cleared before the view is dropped (see
        // `WidgetWindow`'s Drop).
        let view = unsafe { &*view };
        if let Some(result) = view.handle(msg, wparam) {
            return result;
        }
    }
    // SAFETY: forwards the unchanged arguments Windows gave us.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Registers the widget window class; a failure shows up when a window is
/// made.
fn register_class() {
    // SAFETY: asks for the handle of our own executable.
    let Ok(instance) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    // SAFETY: loads a shared system cursor.
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let class = WNDCLASSEXW {
        cbSize: size_of_u32::<WNDCLASSEXW>(),
        lpfnWndProc: Some(widget_proc),
        hInstance: instance.into(),
        hCursor: cursor,
        lpszClassName: WIDGET_CLASS,
        ..Default::default()
    };
    // SAFETY: `class` is valid; its strings are static.
    unsafe { RegisterClassExW(&raw const class) };
}

/// Returns the taskbar of the primary monitor, if there is one.
pub(crate) fn find_taskbar() -> Option<HWND> {
    // SAFETY: the class name is a static wide string.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.ok()
}

/// Returns whether taskbar `bar` is off the screen or behind a full-screen
/// app.
fn is_hidden(bar: HWND) -> bool {
    window_rect(bar)
        .is_some_and(|rect| taskbar_hidden(auto_hidden(bar, rect), notification_state()))
}

/// What the taskbar looks like to the widgets, all in screen coordinates.
struct Measured {
    /// The taskbar.
    bar: RECT,
    /// Where widgets may go.
    band: RECT,
    /// Other programs' items.
    foreign: Vec<RECT>,
    /// Where the widgets would go now, in order, as many as fit.
    ideal: Vec<(WidgetId, RECT)>,
}

/// Measures taskbar `bar` for the widgets `ids`; `None` if it cannot be
/// measured.
fn measure(bar: HWND, ids: &[WidgetId]) -> Option<Measured> {
    let bar_rect = window_rect(bar)?;
    // SAFETY: the class name is a static wide string; `bar` is a handle
    // that may have gone, which only makes the call fail.
    let notify = unsafe { FindWindowExW(Some(bar), None, w!("TrayNotifyWnd"), PCWSTR::null()) };
    let notify_rect = notify.ok().and_then(window_rect)?;
    let band = free_band(bar_rect, notify_rect.left);
    let foreign = foreign_rects(bar, bar_rect);
    let limit = right_limit(notify_rect.left, &foreign, band);
    Some(Measured {
        bar: bar_rect,
        band,
        ideal: widget_rects(bar_rect, limit, dpi_scale(taskbar_dpi(bar)), ids),
        foreign,
    })
}

/// Whether `msg` is the message Windows broadcasts when the taskbar is
/// (re)created.
///
/// Needs no widgets, so the window procedure can ask it while the state is
/// borrowed.
pub(crate) fn is_taskbar_created(msg: u32) -> bool {
    let id = taskbar_created();
    // Zero means a failure, and is a real message too (WM_NULL).
    id != 0 && msg == id
}

/// The id of the message that Windows sends when the taskbar was
/// (re)created; zero if it has none.
pub(crate) fn taskbar_created() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| {
        // SAFETY: the name is a static wide string.
        unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
    })
}

/// Whether widgets standing at `current` (in order) may stay there.
///
/// Another program may place its item next to ours and make room for us at
/// the same time; if each moved at every difference, both would jump for
/// ever. So the widgets stay while they are uncovered and close to where
/// they would go: less than one widget width left of it (a gap that size
/// would be wasted room), and any distance to the right of it. The usual
/// cause of standing right of the ideal place is an item left of our
/// widget that pulls the ideal place further left while our widget is
/// still uncovered; moving then would only invite the item to move again.
///
/// They stay only if the ids of `measured.ideal` are the first ids of
/// `current`, in the same order; else a widget without a place could be
/// skipped while another one stands.
fn stays(current: &[(WidgetId, RECT)], measured: &Measured) -> bool {
    let Some(&(_, first)) = current.first() else {
        return false;
    };
    // Widgets that fit before must still fit; more may stay than the ideal
    // holds, because the neighbour may leave room for one only.
    if current.len() < measured.ideal.len() {
        return false;
    }
    if !measured
        .ideal
        .iter()
        .zip(current)
        .all(|(ideal, placed)| ideal.0 == placed.0)
    {
        return false;
    }
    let free = current.iter().all(|&(_, rect)| {
        inside(rect, measured.band) && !measured.foreign.iter().any(|&item| intersects(rect, item))
    });
    if !free {
        return false;
    }
    let Some(&(_, ideal)) = measured.ideal.first() else {
        return true;
    };
    let width = first.right - first.left;
    ideal.right - ideal.left == width
        && ideal.bottom - ideal.top == first.bottom - first.top
        && ideal.top == first.top
        && ideal.left - first.left < width
}

/// Returns `rect` measured from the top-left corner of `origin`.
fn relative_to(rect: RECT, origin: RECT) -> RECT {
    RECT {
        left: rect.left - origin.left,
        top: rect.top - origin.top,
        right: rect.right - origin.left,
        bottom: rect.bottom - origin.top,
    }
}

/// Returns `rect`, given from the top-left corner of `origin`, in the
/// coordinates `origin` is in (the inverse of [`relative_to`]).
fn from_relative(rect: RECT, origin: RECT) -> RECT {
    RECT {
        left: rect.left + origin.left,
        top: rect.top + origin.top,
        right: rect.right + origin.left,
        bottom: rect.bottom + origin.top,
    }
}

/// Returns the screen rectangles of other programs' windows on taskbar
/// `bar` (at `bar_rect`): its child windows, and top-level windows lying
/// on it, such as popups it owns.
///
/// A child window made by the taskbar's own process is a part of the taskbar
/// (seen on Windows 11); other programs' items belong to their process.
fn foreign_rects(bar: HWND, bar_rect: RECT) -> Vec<RECT> {
    // SAFETY: plain query.
    let own = unsafe { GetCurrentProcessId() };
    let taskbar = process_of(bar);
    let children = windows_under(Some(bar))
        .into_iter()
        .filter(|&child| {
            let process = process_of(child);
            visible(child) && process != own && process != taskbar
        })
        .filter_map(window_rect);
    let on_top = windows_under(None)
        .into_iter()
        .filter(|&window| window != bar && visible(window) && process_of(window) != own)
        .filter_map(window_rect)
        .filter(|&rect| lies_on(rect, bar_rect));
    children.chain(on_top).collect()
}

/// Returns the windows directly under `parent`, or the top-level windows
/// for `None`, front to back.
fn windows_under(parent: Option<HWND>) -> Vec<HWND> {
    let mut found = Vec::new();
    let mut after = None;
    // The cap guards against a window order that changes while it is read.
    while found.len() < MAX_WINDOWS {
        // SAFETY: no strings are passed; stale handles only make the call
        // fail, which ends the list.
        let Ok(next) = (unsafe { FindWindowExW(parent, after, PCWSTR::null(), PCWSTR::null()) })
        else {
            break;
        };
        found.push(next);
        after = Some(next);
    }
    found
}

/// Whether `hwnd` can be seen: it is shown and not cloaked.
fn visible(hwnd: HWND) -> bool {
    // SAFETY: plain query of a window handle.
    unsafe { IsWindowVisible(hwnd) }.as_bool() && !cloaked(hwnd)
}

/// Whether Windows keeps `hwnd` out of sight although it counts as shown,
/// e.g. on another virtual desktop.
fn cloaked(hwnd: HWND) -> bool {
    let mut reason = 0_u32;
    // SAFETY: `reason` is a valid place for the result, its size is passed
    // with it.
    let read = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut reason).cast::<c_void>(),
            size_of_u32::<u32>(),
        )
    };
    read.is_ok() && reason != 0
}

/// Returns the id of the process that made `hwnd`.
pub(crate) fn process_of(hwnd: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: `process` is a valid place for the result.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut process)) };
    process
}

/// Returns the DPI of taskbar `bar`, which the widgets on it use.
pub(crate) fn taskbar_dpi(bar: HWND) -> u32 {
    window_dpi(bar)
}

/// Returns the part of taskbar `bar` between the task buttons (see
/// [`TASK_BUTTONS_SHARE`]) and the notification area starting at
/// `notify_left`: the only place the widgets may go.
fn free_band(bar: RECT, notify_left: i32) -> RECT {
    RECT {
        left: buttons_end(bar),
        top: bar.top,
        right: notify_left,
        bottom: bar.bottom,
    }
}

/// Returns where the task buttons of taskbar `bar` are assumed to end.
fn buttons_end(bar: RECT) -> i32 {
    bar.left + (bar.right - bar.left) * TASK_BUTTONS_SHARE / 100
}

/// Returns the x the widgets must stay left of: the notification area at
/// `notify_left`, or the leftmost of the `foreign` windows (other programs'
/// items) that reach into `band`, so the widgets never cover them.
fn right_limit(notify_left: i32, foreign: &[RECT], band: RECT) -> i32 {
    foreign
        .iter()
        .filter(|rect| intersects(**rect, band))
        .map(|rect| rect.left)
        .fold(notify_left, i32::min)
}

/// Whether `rect` lies on the taskbar at `bar`: within its height and
/// not empty. Maximized windows reach a few pixels into the taskbar and
/// are not on it.
fn lies_on(rect: RECT, bar: RECT) -> bool {
    rect.top >= bar.top
        && rect.bottom <= bar.bottom
        && rect.left < rect.right
        && rect.top < rect.bottom
}

/// Whether `a` and `b` share an area.
fn intersects(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Lays out the widgets `ids` right to left, ending `GAP` left of `right`,
/// on taskbar `bar`, at `scale` pixels per DIP.
///
/// Only the widgets that fit between the task buttons and `right` are kept
/// (see [`TASK_BUTTONS_SHARE`]).
fn widget_rects(bar: RECT, right: i32, scale: f32, ids: &[WidgetId]) -> Vec<(WidgetId, RECT)> {
    if right <= bar.left {
        return Vec::new();
    }
    let width = dips_to_pixels(BATTERY_BADGE_SIZE.width, scale);
    let height = dips_to_pixels(BATTERY_BADGE_SIZE.height, scale);
    let gap = dips_to_pixels(GAP, scale);
    let top = bar.top + (bar.bottom - bar.top - height) / 2;
    let mut right = right - gap;
    // Counted in the whole pixels the widgets are placed with.
    let pixels = |length: i32| pixels_to_dips(u32::try_from(length).unwrap_or(0), 1.0);
    let available = pixels(right - buttons_end(bar));
    let placed = fit_widgets(available, pixels(width), pixels(gap), ids);
    placed
        .into_iter()
        .map(|id| {
            let rect = RECT {
                left: right - width,
                top,
                right,
                bottom: top + height,
            };
            right -= width + gap;
            (id, rect)
        })
        .collect()
}

/// Whether the taskbar is out of sight: it is auto-hidden, or the user
/// must not be disturbed (`state`, e.g. a full-screen game or a
/// presentation).
fn taskbar_hidden(auto_hidden: bool, state: Option<QUERY_USER_NOTIFICATION_STATE>) -> bool {
    auto_hidden
        || state.is_some_and(|state| {
            [
                QUNS_BUSY,
                QUNS_RUNNING_D3D_FULL_SCREEN,
                QUNS_PRESENTATION_MODE,
            ]
            .contains(&state)
        })
}

/// Whether taskbar `bar` (at `bar_rect`) is set to hide itself and is
/// hidden now, i.e. not fully on its monitor.
fn auto_hidden(bar: HWND, bar_rect: RECT) -> bool {
    let mut data = APPBARDATA {
        cbSize: size_of_u32::<APPBARDATA>(),
        ..Default::default()
    };
    // SAFETY: `data` is valid and outlives the call.
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &raw mut data) };
    if state & usize::try_from(ABS_AUTOHIDE).unwrap_or(0) == 0 {
        return false;
    }
    // SAFETY: plain query of a window handle.
    let monitor = unsafe { MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: size_of_u32::<MONITORINFO>(),
        ..Default::default()
    };
    // SAFETY: `info` is a valid place for the result.
    if !unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
        return false;
    }
    !inside(bar_rect, info.rcMonitor)
}

/// Asks Windows whether the user may be disturbed now; `None` if it cannot
/// tell.
fn notification_state() -> Option<QUERY_USER_NOTIFICATION_STATE> {
    // SAFETY: plain query.
    unsafe { SHQueryUserNotificationState() }.ok()
}

/// Whether `inner` lies fully inside `outer`.
fn inside(inner: RECT, outer: RECT) -> bool {
    inner.left >= outer.left
        && inner.top >= outer.top
        && inner.right <= outer.right
        && inner.bottom <= outer.bottom
}

/// Returns the screen rectangle of `hwnd`.
fn window_rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid place for the result.
    unsafe { GetWindowRect(hwnd, &raw mut rect) }.ok()?;
    Some(rect)
}

#[cfg(test)]
mod tests {
    use mygearpanel_ui::Glyph;
    use windows::Win32::UI::Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_QUIET_TIME};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;

    use super::*;
    use crate::window::hidden_window;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn widget_window_is_named_after_its_tooltip() {
        // The real class needs the manifest of the app, which a test has not.
        let hwnd = hidden_window();
        let badge = BatteryBadge::new(Glyph::MOUSE, 85, false);
        let mut window = WidgetWindow {
            hwnd,
            view: Box::into_raw(Box::new(WidgetView {
                id: 1,
                host: hwnd,
                pressed: Cell::new(None),
            })),
            place: None,
            painted: false,
            visible: false,
            badge,
            dpi: 96,
            name: String::new(),
            tooltip: None,
        };

        window.set_content(badge, "Mouse: 84%");

        let mut text = [0; 64];
        // SAFETY: a window of this thread; the buffer is valid during the call.
        let length = unsafe { GetWindowTextW(hwnd, &mut text) };
        let text = String::from_utf16_lossy(&text[..usize::try_from(length).unwrap()]);
        assert_eq!(text, "Mouse: 84%");
    }

    #[test]
    fn needs_paint_only_for_a_new_size_or_dpi() {
        let before = rect(100, 8, 172, 40);

        assert!(!needs_paint(Some(before), rect(60, 8, 132, 40), 96, 96));
        assert!(needs_paint(Some(before), rect(100, 8, 208, 56), 96, 144));
        assert!(needs_paint(Some(before), rect(100, 8, 172, 40), 96, 120));
        assert!(needs_paint(None, before, 96, 96));
    }

    /// A 1920 × 48 taskbar at the bottom of a 1080 px high monitor, with
    /// the notification area starting at x = 1700.
    const BAR: RECT = RECT {
        left: 0,
        top: 1032,
        right: 1920,
        bottom: 1080,
    };
    const NOTIFY: RECT = RECT {
        left: 1700,
        top: 1032,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn widget_rects_go_right_to_left_from_the_notification_area() {
        let rects = widget_rects(BAR, NOTIFY.left, 1.0, &[7, 8]);

        // 1700 - 4 = 1696 is the first right edge; centred: (48 - 32) / 2.
        assert_eq!(
            rects,
            vec![
                (7, rect(1624, 1040, 1696, 1072)),
                (8, rect(1548, 1040, 1620, 1072)),
            ]
        );
    }

    #[test]
    fn widget_rects_keep_only_what_fits_beside_the_task_buttons() {
        // The task buttons keep 65 % of 1920 = 1248. A right edge at 1704
        // leaves 1704 - 4 - 1248 = 452 px: 6 widgets (6 * 72 + 5 * 4 = 452,
        // the exact boundary) but not 7.
        let ids = [1, 2, 3, 4, 5, 6, 7];
        let rects = widget_rects(BAR, 1704, 1.0, &ids);
        let placed: Vec<WidgetId> = rects.iter().map(|&(id, _)| id).collect();
        assert_eq!(placed, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(rects[5].1.left, 1248);

        // One pixel less: the 6th would reach into the task buttons.
        assert_eq!(widget_rects(BAR, 1703, 1.0, &ids).len(), 5);

        // At 150 % a widget takes 108 px and a gap 6: 4 * 108 + 3 * 6 = 450
        // of the 1704 - 6 - 1248 = 450 px.
        assert_eq!(widget_rects(BAR, 1704, 1.5, &ids).len(), 4);
        assert_eq!(widget_rects(BAR, 1703, 1.5, &ids).len(), 3);
    }

    #[test]
    fn widget_rects_scale_size_and_gap() {
        let rects = widget_rects(BAR, NOTIFY.left, 1.5, &[1]);

        // 72 × 32 DIPs at 150 % = 108 × 48 px, 4 DIPs = 6 px.
        assert_eq!(rects, vec![(1, rect(1586, 1032, 1694, 1080))]);
    }

    #[test]
    fn right_limit_stops_at_the_leftmost_foreign_item_in_the_band() {
        let band = free_band(BAR, NOTIFY.left);
        assert_eq!(band, rect(1248, 1032, 1700, 1080));

        // Nothing foreign: the notification area is the limit.
        assert_eq!(right_limit(NOTIFY.left, &[], band), 1700);
        // Two items of another program next to the notification area.
        let items = [rect(1640, 1032, 1700, 1080), rect(1580, 1032, 1640, 1080)];
        assert_eq!(right_limit(NOTIFY.left, &items, band), 1580);
        // Items outside the band (a task button, the clock) do not count.
        let outside = [rect(600, 1032, 650, 1080), rect(1750, 1032, 1800, 1080)];
        assert_eq!(right_limit(NOTIFY.left, &outside, band), 1700);
    }

    #[test]
    fn widgets_go_left_of_foreign_items() {
        let band = free_band(BAR, NOTIFY.left);
        let limit = right_limit(NOTIFY.left, &[rect(1580, 1032, 1700, 1080)], band);

        let rects = widget_rects(BAR, limit, 1.0, &[1]);

        assert_eq!(rects, vec![(1, rect(1504, 1040, 1576, 1072))]);
    }

    #[test]
    fn lies_on_takes_windows_within_the_taskbar_height_only() {
        // A popup of another program sitting on the taskbar.
        assert!(lies_on(rect(1500, 1040, 1560, 1072), BAR));
        // A maximized window reaches a few pixels into the taskbar.
        assert!(!lies_on(rect(-8, -8, 1928, 1040), BAR));
        // Empty windows: no width, no height.
        assert!(!lies_on(rect(5, 1032, 5, 1080), BAR));
        assert!(!lies_on(rect(1500, 1050, 1560, 1050), BAR));
    }

    #[test]
    fn widget_rects_place_nothing_without_a_sane_notification_area() {
        assert_eq!(widget_rects(BAR, 0, 1.0, &[1]), vec![]);
        // Notification area inside the task buttons' share: no room.
        assert_eq!(widget_rects(BAR, 1000, 1.0, &[1]), vec![]);
    }

    #[test]
    fn taskbar_hidden_when_auto_hidden_or_user_busy() {
        assert!(taskbar_hidden(true, None));
        assert!(taskbar_hidden(false, Some(QUNS_BUSY)));
        assert!(taskbar_hidden(false, Some(QUNS_RUNNING_D3D_FULL_SCREEN)));
        assert!(taskbar_hidden(false, Some(QUNS_PRESENTATION_MODE)));
        assert!(!taskbar_hidden(false, Some(QUNS_ACCEPTS_NOTIFICATIONS)));
        assert!(!taskbar_hidden(false, Some(QUNS_QUIET_TIME)));
        assert!(!taskbar_hidden(false, None));
    }

    #[test]
    fn relative_to_measures_from_the_taskbar_corner() {
        let widget = rect(1624, 1040, 1696, 1072);

        assert_eq!(relative_to(widget, BAR), rect(1624, 8, 1696, 40));
        // The same place when the taskbar has slid out.
        let slid = rect(1624, 1086, 1696, 1118);
        let slid_bar = rect(0, 1078, 1920, 1126);
        assert_eq!(relative_to(slid, slid_bar), rect(1624, 8, 1696, 40));
    }

    #[test]
    fn inside_counts_shared_edges_as_inside() {
        let monitor = rect(0, 0, 1920, 1080);
        assert!(inside(BAR, monitor));
        // An auto-hidden bar slides down until 2 px are left on screen.
        assert!(!inside(rect(0, 1078, 1920, 1126), monitor));
    }

    /// The taskbar as the widgets `ids` see it at 100 % with `foreign` items.
    fn measured(foreign: Vec<RECT>, ids: &[WidgetId]) -> Measured {
        let band = free_band(BAR, NOTIFY.left);
        let limit = right_limit(NOTIFY.left, &foreign, band);
        Measured {
            bar: BAR,
            band,
            ideal: widget_rects(BAR, limit, 1.0, ids),
            foreign,
        }
    }

    #[test]
    fn widgets_stay_when_an_item_beside_them_moves_a_few_pixels() {
        let current = [(1, rect(1504, 1040, 1576, 1072))];

        // The ideal place is 8 px further right.
        let right = measured(vec![rect(1588, 1032, 1700, 1080)], &[1]);
        assert!(stays(&current, &right));
        // The ideal place is further left, with a gap of 1 px.
        let left = measured(vec![rect(1577, 1032, 1700, 1080)], &[1]);
        assert!(stays(&current, &left));
    }

    #[test]
    fn widgets_move_when_an_item_covers_them() {
        let current = [(1, rect(1504, 1040, 1576, 1072))];

        let covered = measured(vec![rect(1570, 1032, 1700, 1080)], &[1]);

        assert!(!stays(&current, &covered));
    }

    #[test]
    fn widgets_move_into_a_gap_of_a_whole_widget() {
        let current = [(1, rect(1504, 1040, 1576, 1072))];

        // The ideal place is 120 px further right.
        assert!(!stays(&current, &measured(vec![], &[1])));
        // Exactly one widget width further right: move.
        let one_width = measured(vec![rect(1652, 1032, 1700, 1080)], &[1]);
        assert!(!stays(&current, &one_width));
        // One pixel less: stay.
        let less = measured(vec![rect(1651, 1032, 1700, 1080)], &[1]);
        assert!(stays(&current, &less));
    }

    #[test]
    fn widgets_stay_beside_an_item_on_their_left() {
        let current = [(1, rect(1624, 1040, 1696, 1072))];

        let beside = measured(vec![rect(1560, 1032, 1620, 1080)], &[1]);

        assert!(stays(&current, &beside));
    }

    #[test]
    fn widgets_move_when_the_notification_area_reaches_them() {
        let current = [(1, rect(1640, 1040, 1712, 1072))];

        assert!(!stays(&current, &measured(vec![], &[1])));
    }

    #[test]
    fn both_widgets_stay_when_the_ideal_place_has_room_for_one() {
        let current = [
            (1, rect(1624, 1040, 1696, 1072)),
            (2, rect(1548, 1040, 1620, 1072)),
        ];

        // 138 px of room left of the item: `ideal` holds one widget only.
        let tight = measured(vec![rect(1390, 1032, 1500, 1080)], &[1, 2]);

        assert_eq!(tight.ideal.len(), 1);
        assert!(stays(&current, &tight));
    }

    #[test]
    fn widgets_move_for_a_new_size() {
        let current = [(1, rect(1586, 1032, 1694, 1080))];

        assert!(!stays(&current, &measured(vec![], &[1])));
    }

    #[test]
    fn two_programs_that_make_room_for_each_other_come_to_rest() {
        let mut ours = measured(vec![], &[1]).ideal[0].1;
        let start = ours;
        for _ in 0..10 {
            // The neighbour ends 4 px left of our widget.
            let item = rect(ours.left - 4 - 60, 1032, ours.left - 4, 1080);
            let seen = measured(vec![item], &[1]);
            if !stays(&[(1, ours)], &seen) {
                ours = seen.ideal[0].1;
            }
            assert_eq!(ours, start);
        }
    }

    #[test]
    fn widgets_move_when_a_widget_without_a_place_would_be_skipped() {
        // Widget 1 has no place; only widget 2 stands, at the place of 1.
        let ideal = measured(vec![], &[1]);
        let current = [(2, ideal.ideal[0].1)];

        assert!(!stays(&current, &ideal));
    }

    #[test]
    fn widgets_move_when_one_stands_and_the_ideal_holds_two() {
        let both = measured(vec![], &[1, 2]);
        assert_eq!(both.ideal.len(), 2);
        let current = [both.ideal[0]];

        assert!(!stays(&current, &both));
    }

    #[test]
    fn widgets_move_when_only_the_top_differs() {
        let ideal = measured(vec![], &[1]);
        let mut place = ideal.ideal[0].1;
        place.top -= 1;
        place.bottom -= 1;

        assert!(!stays(&[(1, place)], &ideal));
        assert!(stays(&[ideal.ideal[0]], &ideal));
    }

    #[test]
    fn relative_places_round_trip_on_a_taskbar_that_does_not_start_at_zero() {
        let bar = rect(1920, 1032, 3840, 1080);
        let widget = rect(3544, 1040, 3616, 1072);

        let relative = relative_to(widget, bar);

        assert_eq!(relative, rect(1624, 8, 1696, 40));
        assert_eq!(from_relative(relative, bar), widget);
    }

    #[test]
    fn widget_event_codes_round_trip() {
        for event in WidgetEvent::ALL {
            assert_eq!(WidgetEvent::from_code(event.code()), Some(event));
        }
        assert_eq!(WidgetEvent::from_code(9), None);
    }
}
