//! Telling when the battery widgets on the taskbar must be placed again.
//!
//! The taskbar moves, resizes and hides without telling other apps.
//! [`TaskbarWatch`] listens to the events of its thread, and to another app
//! coming to the front, and posts a message to the host window.
//! [`Settling`] decides when to place the widgets after such a message.

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND,
    GetWindowThreadProcessId, OBJID_CURSOR, PostMessageW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP,
};

use crate::taskbar::find_taskbar;

/// Posted to the host window when the taskbar may have changed.
pub(crate) const WM_APP_TASKBAR_CHANGED: u32 = WM_APP + 7;

/// What the hook callback needs. Windows passes it no context, but calls
/// it on the thread that set the hook.
#[derive(Clone, Copy)]
struct Link {
    /// The window to tell; `None` while nothing is watched.
    host: Option<HWND>,
    /// Whether a message is on its way, so a burst of events is one message.
    posted: bool,
}

impl Link {
    /// Nobody to tell.
    const NONE: Self = Self {
        host: None,
        posted: false,
    };
}

thread_local! {
    static LINK: Cell<Link> = const { Cell::new(Link::NONE) };
}

/// Tells the host window when the taskbar or the app in front changed,
/// with [`WM_APP_TASKBAR_CHANGED`].
///
/// It belongs to the thread that made it, which must read messages; one
/// thread has at most one.
pub(crate) struct TaskbarWatch {
    /// The window that gets the message.
    host: HWND,
    /// The hook on the taskbar; `None` without a taskbar.
    taskbar: Option<TaskbarHook>,
    /// The hook on another app coming to the front, which can hide the
    /// taskbar or show it again.
    app_switches: Option<EventHook>,
}

/// The hook on the events of one taskbar.
struct TaskbarHook {
    bar: HWND,
    /// The thread of `bar`; a new taskbar could get the handle of an old one.
    thread: u32,
    _hook: EventHook,
}

impl TaskbarWatch {
    /// Prepares a watch that tells `host`; nothing is hooked before
    /// [`TaskbarWatch::watch`] asks for it.
    pub(crate) fn new(host: HWND) -> Self {
        Self {
            host,
            taskbar: None,
            app_switches: None,
        }
    }

    /// Starts or stops watching. Repeated while watching, it moves the hook
    /// to a new taskbar, if there is one, and sets again what failed.
    pub(crate) fn watch(&mut self, on: bool) {
        if !on {
            self.taskbar = None;
            self.app_switches = None;
            LINK.set(Link::NONE);
            return;
        }
        LINK.set(Link {
            host: Some(self.host),
            ..LINK.get()
        });
        if self.app_switches.is_none() {
            self.app_switches = EventHook::new(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
        }
        self.watch_taskbar();
    }

    /// Hooks the taskbar there is now, unless it is hooked already.
    fn watch_taskbar(&mut self) {
        let Some(bar) = find_taskbar() else {
            self.taskbar = None;
            return;
        };
        let mut process = 0;
        // SAFETY: `process` is a valid place for the result.
        let thread = unsafe { GetWindowThreadProcessId(bar, Some(&raw mut process)) };
        if self
            .taskbar
            .as_ref()
            .is_some_and(|hooked| hooked.bar == bar && hooked.thread == thread)
        {
            return;
        }
        self.taskbar = None;
        // Zero would mean every process and thread.
        if process == 0 || thread == 0 {
            return;
        }
        self.taskbar = EventHook::new(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_LOCATIONCHANGE,
            process,
            thread,
            WINEVENT_OUTOFCONTEXT,
        )
        .map(|hook| TaskbarHook {
            bar,
            thread,
            _hook: hook,
        });
    }

    /// Notes that the host read the message, so the next change posts a new
    /// one.
    #[expect(
        clippy::unused_self,
        reason = "only the host that has the watch gets the message"
    )]
    pub(crate) fn acknowledge(&self) {
        LINK.set(Link {
            posted: false,
            ..LINK.get()
        });
    }
}

impl Drop for TaskbarWatch {
    fn drop(&mut self) {
        self.watch(false);
    }
}

/// One event hook, removed on drop.
struct EventHook(HWINEVENTHOOK);

impl EventHook {
    /// Listens to the events `first` to `last` of the thread `thread` of
    /// `process` (zero: of all); `None` if Windows refuses.
    fn new(first: u32, last: u32, process: u32, thread: u32, flags: u32) -> Option<Self> {
        // SAFETY: the callback is a static function with the right
        // signature; out of context, so no module is needed.
        let hook =
            unsafe { SetWinEventHook(first, last, None, Some(on_event), process, thread, flags) };
        (!hook.is_invalid()).then_some(Self(hook))
    }
}

impl Drop for EventHook {
    fn drop(&mut self) {
        // Fails only if the hook is already gone.
        // SAFETY: the hook was set by this thread (the handle cannot leave
        // it) and is removed once.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

/// Whether an event about `object` may mean that the taskbar changed.
///
/// The mouse pointer is the one object that never does: moving it over the
/// taskbar sends hundreds of location events a second. Windows cannot leave
/// them out of the hook, so each still wakes this thread; ignoring them
/// saves the message to the host and the placing. Windows and their
/// contents count.
fn counts(object: i32) -> bool {
    object != OBJID_CURSOR.0
}

/// Called by Windows for every event of a hook, while the thread that set
/// it reads messages.
unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _window: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time_ms: u32,
) {
    if counts(object) {
        post_change();
    }
}

/// Posts [`WM_APP_TASKBAR_CHANGED`] to the host, unless one is on its way.
fn post_change() {
    let link = LINK.get();
    let Some(host) = link.host.filter(|_| !link.posted) else {
        return;
    };
    // SAFETY: posting a message never dereferences anything; a window that
    // has gone only makes the call fail.
    let sent = unsafe { PostMessageW(Some(host), WM_APP_TASKBAR_CHANGED, WPARAM(0), LPARAM(0)) };
    LINK.set(Link {
        posted: sent.is_ok(),
        ..link
    });
}

/// When to place the widgets again after a change of the taskbar.
///
/// The first change places them at once and starts a timer; the taskbar may
/// still be moving then, so they are placed once more when the timer fires,
/// and again for as long as changes keep coming.
#[derive(Debug, Default)]
pub(crate) struct Settling {
    /// Whether the timer runs.
    running: bool,
    /// Whether something changed since the timer was started or last fired.
    changed: bool,
}

impl Settling {
    /// Notes a change; returns whether to place the widgets now and start
    /// the timer.
    pub(crate) fn on_change(&mut self) -> bool {
        self.changed = self.running;
        !std::mem::replace(&mut self.running, true)
    }

    /// Notes that the timer fired, which always means placing the widgets;
    /// returns whether to let it run once more.
    pub(crate) fn on_timer(&mut self) -> bool {
        self.running = std::mem::take(&mut self.changed);
        self.running
    }

    /// Forgets everything: the timer was stopped.
    pub(crate) fn stop(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE, MSG, OBJID_CLIENT, OBJID_CURSOR,
        OBJID_WINDOW, PM_REMOVE, PeekMessageW, WINDOW_EX_STYLE, WINDOW_STYLE,
    };
    use windows::core::w;

    use super::*;

    #[test]
    fn settling_places_at_once_and_checks_once_more() {
        let mut settling = Settling::default();
        assert!(settling.on_change());
        assert!(!settling.on_timer());
        // At rest: the next change places at once again.
        assert!(settling.on_change());
    }

    #[test]
    fn settling_checks_again_while_changes_keep_coming() {
        let mut settling = Settling::default();
        assert!(settling.on_change());
        assert!(!settling.on_change());
        assert!(!settling.on_change());
        assert!(settling.on_timer());
        assert!(!settling.on_timer());
    }

    #[test]
    fn settling_stopped_starts_afresh() {
        let mut settling = Settling::default();
        assert!(settling.on_change());
        settling.stop();
        assert!(settling.on_change());
    }

    /// A window that only gets messages, destroyed on drop.
    struct MessageWindow(HWND);

    impl MessageWindow {
        fn new() -> Self {
            // SAFETY: a system class and static strings; no creation data.
            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("STATIC"),
                    w!(""),
                    WINDOW_STYLE::default(),
                    0,
                    0,
                    0,
                    0,
                    Some(HWND_MESSAGE),
                    None,
                    None,
                    None,
                )
            };
            Self(hwnd.unwrap())
        }

        /// Takes the [`WM_APP_TASKBAR_CHANGED`] messages out of the queue
        /// and returns how many there were.
        fn take_changes(&self) -> usize {
            let mut msg = MSG::default();
            let mut count = 0;
            // SAFETY: `msg` is a valid place for the message.
            while unsafe {
                PeekMessageW(
                    &raw mut msg,
                    Some(self.0),
                    WM_APP_TASKBAR_CHANGED,
                    WM_APP_TASKBAR_CHANGED,
                    PM_REMOVE,
                )
            }
            .as_bool()
            {
                count += 1;
            }
            count
        }
    }

    impl Drop for MessageWindow {
        fn drop(&mut self) {
            // SAFETY: the window was made by this thread.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    fn only_the_mouse_pointer_is_ignored() {
        assert!(!counts(OBJID_CURSOR.0));
        assert!(counts(OBJID_WINDOW.0));
        assert!(counts(OBJID_CLIENT.0));
    }

    #[test]
    #[expect(
        clippy::used_underscore_binding,
        reason = "only a test looks at the hook; the app just holds it"
    )]
    fn watch_can_be_repeated_and_turned_off() {
        let window = MessageWindow::new();
        let mut watch = TaskbarWatch::new(window.0);
        assert!(watch.app_switches.is_none());

        watch.watch(true);
        let hook = watch.app_switches.as_ref().map(|hook| hook.0);
        assert!(hook.is_some());
        // `None` on a machine without a taskbar.
        let taskbar_hook = watch.taskbar.as_ref().map(|hooked| hooked._hook.0);
        watch.watch(true);
        assert_eq!(watch.app_switches.as_ref().map(|hook| hook.0), hook);
        assert_eq!(
            watch.taskbar.as_ref().map(|hooked| hooked._hook.0),
            taskbar_hook
        );

        watch.watch(false);
        assert!(watch.app_switches.is_none());
        assert!(watch.taskbar.is_none());
        drop(watch);
    }

    #[test]
    fn a_burst_of_changes_is_one_message_until_it_is_read() {
        let window = MessageWindow::new();
        let watch = TaskbarWatch::new(window.0);

        // As the hooks do; none is set, so no real event interferes.
        LINK.set(Link {
            host: Some(window.0),
            posted: false,
        });
        post_change();
        post_change();
        assert_eq!(window.take_changes(), 1);

        post_change();
        assert_eq!(window.take_changes(), 0);
        watch.acknowledge();
        post_change();
        assert_eq!(window.take_changes(), 1);
    }

    #[test]
    fn turning_the_watch_off_forgets_an_unread_message() {
        let window = MessageWindow::new();
        let mut watch = TaskbarWatch::new(window.0);
        LINK.set(Link {
            host: Some(window.0),
            posted: true,
        });

        watch.watch(false);

        assert!(!LINK.get().posted);
        post_change();
        assert_eq!(window.take_changes(), 0);
    }

    #[test]
    fn a_failed_post_does_not_block_the_next_one() {
        let window = MessageWindow::new();
        let gone = window.0;
        drop(window);
        LINK.set(Link {
            host: Some(gone),
            posted: false,
        });

        post_change();

        assert!(!LINK.get().posted);
    }
}
