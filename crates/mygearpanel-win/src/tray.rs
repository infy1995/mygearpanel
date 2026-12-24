//! The tray icon: tooltip, click, context menu and notifications.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_STATE, NIF_TIP, NIIF_NONE, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NINF_KEY, NIS_HIDDEN,
    NOTIFY_ICON_MESSAGE, NOTIFY_ICON_STATE, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, HICON, KillTimer, MF_STRING, PostMessageW,
    RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, SetTimer, TPM_BOTTOMALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_CONTEXTMENU,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_NULL, WM_TIMER,
};
use windows::core::{HSTRING, w};

use crate::icon::{destroy_icon, load_icon};
use crate::paint::window_dpi;
use crate::taskbar::{find_taskbar, taskbar_dpi};
use crate::window::{NOTIFY_TIMER, TRAY_RETRY_TIMER, size_of_u32};

/// Sent by the shell to the owner window for events on the icon.
pub(crate) const WM_APP_TRAY: u32 = WM_APP + 2;
/// The id of our one icon among the owner window's icons.
const ICON_ID: u32 = 1;
/// How long the icon stays after a notification while it is not needed.
const NOTIFY_SHOW_MS: u32 = 10_000;
/// The pauses before each new try after the shell did not take the icon, in
/// milliseconds: soon after a short hiccup, up to 81 s in all for a slow
/// sign-in.
const RETRY_PAUSES_MS: [u32; 4] = [1_000, 5_000, 15_000, 60_000];
/// A selection made with the keyboard (shellapi.h: `NIN_SELECT | NINF_KEY`).
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

/// What the user did with the tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrayAction {
    /// Clicked the icon or its notification (or selected the icon with
    /// the keyboard).
    Click,
    /// Chose the context menu entry at this index.
    Menu(usize),
}

/// An event on the icon, read from a [`WM_APP_TRAY`] message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayEvent {
    /// The icon or its notification was clicked, or the icon was selected
    /// with the keyboard.
    Select,
    /// The context menu was asked for at this screen point.
    ContextMenu(POINT),
}

/// The app's icon in the notification area of the taskbar.
///
/// It is registered for as long as it lives, hidden while the app does
/// not need it, and removed on drop.
#[derive(Debug)]
pub(crate) struct Tray {
    /// The window that gets the icon's messages.
    owner: HWND,
    /// Resource id of the icon in the executable.
    icon_resource: Option<u16>,
    /// The icon shown; owned.
    icon: Option<HICON>,
    /// DPI the icon was loaded for.
    icon_dpi: u32,
    /// The message Windows broadcasts when the taskbar is (re)created.
    taskbar_created: u32,
    /// Hover text.
    tooltip: String,
    /// Labels of the context menu entries.
    menu: Vec<String>,
    /// Whether the app wants the icon visible.
    visible: bool,
    /// Whether the icon is shown for a notification.
    notifying: bool,
    /// The title and body of a notification the shell did not take yet.
    notification: Option<(String, String)>,
    /// Whether the icon was removed for good (see [`Tray::remove`]).
    removed: bool,
    /// Whether the shell has the icon, and the tries left.
    link: ShellLink,
}

impl Tray {
    /// Adds the (still hidden) icon of resource `icon_resource` for
    /// `owner`, which must pass its messages to [`Tray::handle`].
    ///
    /// Returns `None` if the `TaskbarCreated` message cannot be registered.
    /// If the taskbar is not there yet or too busy, the icon is added later.
    pub(crate) fn new(owner: HWND, icon_resource: Option<u16>) -> Option<Self> {
        // SAFETY: the name is a static wide string.
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        if taskbar_created == 0 {
            return None;
        }
        let mut tray = Self {
            owner,
            icon_resource,
            icon: None,
            icon_dpi: 0,
            taskbar_created,
            tooltip: String::new(),
            menu: Vec::new(),
            visible: false,
            notifying: false,
            removed: false,
            notification: None,
            link: ShellLink::new(),
        };
        tray.send(Cause::Taskbar);
        Some(tray)
    }

    /// Shows or hides the icon and sets its tooltip and menu labels.
    pub(crate) fn update(&mut self, visible: bool, tooltip: &str, menu: &[&str]) {
        if !self
            .menu
            .iter()
            .map(String::as_str)
            .eq(menu.iter().copied())
        {
            self.menu = menu.iter().map(|&label| label.to_owned()).collect();
        }
        if visible == self.visible && tooltip == self.tooltip {
            return;
        }
        self.visible = visible;
        tooltip.clone_into(&mut self.tooltip);
        self.send(Cause::Change);
    }

    /// Shows a notification with `title` and `body`. When the shell does not
    /// take it now, it waits for the next tries and is dropped after the
    /// last. The icon stays shown for at least 10 s, also when the app stops
    /// needing it meanwhile (e.g. a taskbar widget gets placed).
    pub(crate) fn notify(&mut self, title: &str, body: &str) {
        self.notification = Some(join_notifications(self.notification.take(), title, body));
        self.send(Cause::Change);
    }

    /// Handles a message of the owner window: icon events, the end of a
    /// notification and a new taskbar. Returns what the user chose.
    ///
    /// A right click shows the context menu and returns only after it
    /// closes.
    pub(crate) fn handle(
        &mut self,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<TrayAction> {
        match msg {
            WM_APP_TRAY => match tray_event(wparam, lparam)? {
                TrayEvent::Select => Some(TrayAction::Click),
                TrayEvent::ContextMenu(at) => {
                    show_menu(self.owner, &self.menu, at).map(TrayAction::Menu)
                }
            },
            WM_TIMER if wparam.0 == NOTIFY_TIMER => {
                // Fails only if the timer is already gone.
                // SAFETY: `owner` is the window of this thread.
                let _ = unsafe { KillTimer(Some(self.owner), NOTIFY_TIMER) };
                self.notifying = false;
                self.send(Cause::Change);
                None
            }
            WM_TIMER if wparam.0 == TRAY_RETRY_TIMER => {
                self.send(Cause::Retry);
                None
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE => {
                self.follow_taskbar_dpi();
                None
            }
            _ if msg == self.taskbar_created => {
                self.send(Cause::Taskbar);
                None
            }
            _ => None,
        }
    }

    /// Removes the icon for good, while its owner window still exists;
    /// later calls do nothing. Without this the icon stays until the mouse
    /// passes over it.
    pub(crate) fn remove(&mut self) {
        if self.removed {
            return;
        }
        self.removed = true;
        // SAFETY: `owner` is the window of this thread; fails only if the
        // timer is not set.
        let _ = unsafe { KillTimer(Some(self.owner), NOTIFY_TIMER) };
        self.stop_retry_timer();
        let data = self.data();
        // A failure means the taskbar is gone, and the icon with it.
        // SAFETY: `data` is valid and outlives the call.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) };
    }

    /// Brings the icon in the shell up to date because of `cause`, unless it
    /// was removed. When the shell does not take it, a timer tries again.
    fn send(&mut self, cause: Cause) {
        if self.removed {
            return;
        }
        // The taskbar may come back at another DPI.
        let old = if self.dpi() == self.icon_dpi {
            None
        } else {
            self.reload_icon()
        };
        let mut data = self.data();
        if let Some((title, body)) = &self.notification {
            data.dwInfoFlags = NIIF_NONE;
            copy_wide(&mut data.szInfoTitle, title);
            copy_wide(&mut data.szInfo, body);
        }
        let flags = data.uFlags;
        let notification = self.notification.is_some();
        let next = self
            .link
            .send(cause, notification, |message, with_notification| {
                data.uFlags = if with_notification {
                    flags | NIF_INFO
                } else {
                    flags
                };
                // One field holds the version and a timeout that only
                // Windows 2000 and XP read.
                data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                // SAFETY: `data` is valid and outlives the call.
                unsafe { Shell_NotifyIconW(message, &raw const data) }.as_bool()
            });
        match next {
            Next::Done => {
                self.stop_retry_timer();
                if self.notification.take().is_some() {
                    self.notifying = true;
                    // Hides the icon later if it is not needed; setting it
                    // again restarts the wait.
                    // SAFETY: `owner` is the window of this thread; no
                    // callback, so the owner gets WM_TIMER.
                    unsafe { SetTimer(Some(self.owner), NOTIFY_TIMER, NOTIFY_SHOW_MS, None) };
                }
            }
            Next::Wait => {}
            Next::RetryIn(pause) => {
                // SAFETY: as above.
                unsafe { SetTimer(Some(self.owner), TRAY_RETRY_TIMER, pause, None) };
            }
            Next::GiveUp => {
                self.stop_retry_timer();
                // It would be out of date by the time there is an icon.
                self.notification = None;
            }
        }
        // The shell copied the new icon, so the old one can go.
        if let Some(old) = old {
            destroy_icon(old);
        }
    }

    /// Stops the timer for the next try to add the icon.
    fn stop_retry_timer(&self) {
        // SAFETY: `owner` is the window of this thread; fails only if the
        // timer is not set.
        let _ = unsafe { KillTimer(Some(self.owner), TRAY_RETRY_TIMER) };
    }

    /// Loads the icon again if the taskbar's DPI changed since it was
    /// loaded, and shows it.
    pub(crate) fn follow_taskbar_dpi(&mut self) {
        if self.dpi() != self.icon_dpi {
            self.send(Cause::Change);
        }
    }

    /// Returns the DPI the icon is drawn for: the taskbar's, which is not
    /// the app window's when that is on another monitor; the owner's while
    /// there is no taskbar.
    fn dpi(&self) -> u32 {
        find_taskbar().map_or_else(|| window_dpi(self.owner), taskbar_dpi)
    }

    /// Loads the icon at the taskbar's current DPI; returns the icon it
    /// replaces, which the caller destroys once the shell has the new one.
    fn reload_icon(&mut self) -> Option<HICON> {
        let dpi = self.dpi();
        self.icon_dpi = dpi;
        let icon = self
            .icon_resource
            .and_then(|id| load_icon(id, SM_CXSMICON, dpi));
        std::mem::replace(&mut self.icon, icon)
    }

    /// Whether the icon is shown now.
    fn shown(&self) -> bool {
        self.visible || self.notifying || self.notification.is_some()
    }

    /// Describes the icon as it should be now.
    fn data(&self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of_u32::<NOTIFYICONDATAW>(),
            hWnd: self.owner,
            uID: ICON_ID,
            // Version 4 shows the tooltip only with NIF_SHOWTIP.
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP | NIF_STATE,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: self.icon.unwrap_or_default(),
            dwState: if self.shown() {
                NOTIFY_ICON_STATE(0)
            } else {
                NIS_HIDDEN
            },
            dwStateMask: NIS_HIDDEN,
            ..Default::default()
        };
        copy_wide(&mut data.szTip, &self.tooltip);
        data
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // Usually done already, before the owner window was destroyed.
        self.remove();
        if let Some(icon) = self.icon.take() {
            destroy_icon(icon);
        }
    }
}

/// Shows a context menu with `labels` at the screen point `at` and returns
/// the index of the chosen entry. Returns only after the menu closes.
pub(crate) fn show_menu(owner: HWND, labels: &[String], at: POINT) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    // SAFETY: plain call; the menu is destroyed below.
    let menu = unsafe { CreatePopupMenu() }.ok()?;
    for (index, label) in labels.iter().enumerate() {
        let label = HSTRING::from(label.as_str());
        // Ids start at 1: TrackPopupMenu returns 0 when nothing is chosen.
        // A failed entry is left out.
        // SAFETY: `menu` is ours and `label` outlives the call.
        let _ = unsafe { AppendMenuW(menu, MF_STRING, index + 1, &label) };
    }
    // Without the foreground the menu does not close on a click elsewhere.
    // SAFETY: plain call; a refusal is reported by the return value only.
    let _ = unsafe { SetForegroundWindow(owner) };
    // SAFETY: `menu` and `owner` are valid; returns the chosen id.
    let chosen = unsafe {
        TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            at.x,
            at.y,
            None,
            owner,
            None,
        )
    };
    // Lets the menu close properly when it is opened again right away.
    // SAFETY: posting a message never dereferences anything.
    let _ = unsafe { PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0)) };
    // Fails only for an invalid menu, and ours is valid.
    // SAFETY: `menu` is ours and no longer shown.
    let _ = unsafe { DestroyMenu(menu) };
    usize::try_from(chosen.0).ok()?.checked_sub(1)
}

/// Reads a [`WM_APP_TRAY`] message of icon version 4: the event is in the
/// low word of `lparam`, the point of a context menu in `wparam`.
///
/// A left click arrives as `WM_LBUTTONUP` followed by `NIN_SELECT`; only the
/// latter is used, so one click is one event. A click on the notification
/// (`NIN_BALLOONUSERCLICK`) counts as a click on the icon.
fn tray_event(wparam: WPARAM, lparam: LPARAM) -> Option<TrayEvent> {
    let [low, high, ..] = lparam.0.to_le_bytes();
    match u32::from(u16::from_le_bytes([low, high])) {
        NIN_SELECT | NIN_KEYSELECT | NIN_BALLOONUSERCLICK => Some(TrayEvent::Select),
        WM_CONTEXTMENU => {
            let [x0, x1, y0, y1, ..] = wparam.0.to_le_bytes();
            Some(TrayEvent::ContextMenu(POINT {
                x: i32::from(i16::from_le_bytes([x0, x1])),
                y: i32::from(i16::from_le_bytes([y0, y1])),
            }))
        }
        _ => None,
    }
}

/// Why the shell gets a message about the icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    /// The app started or there is a new taskbar.
    Taskbar,
    /// The pause before the next try is over.
    Retry,
    /// The icon looks different now or has a notification to show.
    Change,
}

/// What to do after [`ShellLink::send`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// The shell has the icon as it should be now.
    Done,
    /// The timer for the next try is running already.
    Wait,
    /// Try again after this many milliseconds.
    RetryIn(u32),
    /// Every try failed.
    GiveUp,
}

/// Whether the shell has the icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Registration {
    /// It took the icon and its last change.
    Added,
    /// It did not take the icon or a change; another try comes.
    Waiting,
    /// Every try failed. The next [`Cause`] tries again.
    GaveUp,
}

/// Keeps the icon in the shell: tries again when the shell does not take a
/// message, e.g. while Explorer is busy after sign-in. The tries end, so a
/// Windows without a taskbar does not wake the app forever.
#[derive(Debug)]
struct ShellLink {
    registration: Registration,
    /// How many of [`RETRY_PAUSES_MS`] were used.
    pauses_used: usize,
}

impl ShellLink {
    const fn new() -> Self {
        Self {
            registration: Registration::GaveUp,
            pauses_used: 0,
        }
    }

    /// Brings the icon in the shell up to date through `notify`, which sends
    /// one message, with the waiting notification or without it, and tells
    /// whether the shell took it. `notification` tells whether one waits.
    fn send(
        &mut self,
        cause: Cause,
        notification: bool,
        mut notify: impl FnMut(NOTIFY_ICON_MESSAGE, bool) -> bool,
    ) -> Next {
        match (cause, self.registration) {
            (Cause::Change, Registration::Waiting) => return Next::Wait,
            (Cause::Change, Registration::Added) => {
                if notify(NIM_MODIFY, notification) {
                    return Next::Done;
                }
                self.pauses_used = 0;
                return self.wait_or_give_up();
            }
            (Cause::Change, Registration::GaveUp) if notification => self.pauses_used = 0,
            (Cause::Taskbar, _) => self.pauses_used = 0,
            (Cause::Change | Cause::Retry, _) => {}
        }
        // The shell refuses to add an icon that is already there:
        // TaskbarCreated also comes while the taskbar lives on (e.g. after a
        // DPI change), and a busy shell may take the icon but answer too
        // late. Changing the icon works then.
        let taken = (notify(NIM_ADD, false) || notify(NIM_MODIFY, false))
            && notify(NIM_SETVERSION, false)
            && (!notification || notify(NIM_MODIFY, true));
        if taken {
            self.registration = Registration::Added;
            Next::Done
        } else {
            self.wait_or_give_up()
        }
    }

    /// Plans the next try, as long as there are pauses left.
    fn wait_or_give_up(&mut self) -> Next {
        if let Some(&pause) = RETRY_PAUSES_MS.get(self.pauses_used) {
            self.pauses_used += 1;
            self.registration = Registration::Waiting;
            Next::RetryIn(pause)
        } else {
            self.registration = Registration::GaveUp;
            Next::GiveUp
        }
    }
}
/// Returns the notification to show when one with `title` and `body` comes
/// while `waiting` was not shown yet: both texts under the same title,
/// otherwise the new one.
fn join_notifications(
    waiting: Option<(String, String)>,
    title: &str,
    body: &str,
) -> (String, String) {
    let body = match waiting {
        Some((other, before)) if other == title => format!("{before}\n{body}"),
        _ => body.to_owned(),
    };
    (title.to_owned(), body)
}

/// Copies `text` into the fixed, NUL-terminated wide string `target`, cut
/// at a character boundary when it is too long.
fn copy_wide(target: &mut [u16], text: &str) {
    target.fill(0);
    let room = target.len().saturating_sub(1);
    let mut used = 0;
    for ch in text.chars() {
        let mut units = [0; 2];
        let units = ch.encode_utf16(&mut units);
        if used + units.len() > room {
            break;
        }
        target[used..used + units.len()].copy_from_slice(units);
        used += units.len();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;

    use super::*;

    #[test]
    fn copy_wide_cuts_at_a_character_and_keeps_the_terminator() {
        let mut target = [0xffff_u16; 4];
        copy_wide(&mut target, "ab😀");
        // The emoji needs two units and only one is left before the NUL.
        assert_eq!(target, [u16::from(b'a'), u16::from(b'b'), 0, 0]);

        copy_wide(&mut target, "😀");
        assert_eq!(target, [0xd83d, 0xde00, 0, 0]);
    }

    /// A shell that answers from a list, then takes everything.
    #[derive(Default)]
    struct FakeShell {
        /// Whether it takes the next messages.
        answers: VecDeque<bool>,
        /// Every message, and whether it carried the notification.
        sent: Vec<(NOTIFY_ICON_MESSAGE, bool)>,
    }

    impl FakeShell {
        /// Sends through `link`; the shell answers with `answers`, then
        /// takes everything. Returns what to do next.
        fn send(
            &mut self,
            link: &mut ShellLink,
            cause: Cause,
            notification: bool,
            answers: &[bool],
        ) -> Next {
            self.sent.clear();
            self.answers = answers.iter().copied().collect();
            link.send(cause, notification, |message, with_notification| {
                self.sent.push((message, with_notification));
                self.answers.pop_front().unwrap_or(true)
            })
        }
    }

    /// What a shell that is too busy answers.
    const BUSY: &[bool] = &[false; 4];

    /// A link whose icon the shell took.
    fn added() -> ShellLink {
        let mut link = ShellLink::new();
        FakeShell::default().send(&mut link, Cause::Taskbar, false, &[]);
        link
    }

    #[test]
    fn new_icon_is_added_with_its_version() {
        let mut shell = FakeShell::default();

        let next = shell.send(&mut ShellLink::new(), Cause::Taskbar, false, &[]);

        assert_eq!(next, Next::Done);
        assert_eq!(shell.sent, [(NIM_ADD, false), (NIM_SETVERSION, false)]);
    }

    #[test]
    fn icon_that_is_already_there_is_changed_and_gets_its_version() {
        let mut shell = FakeShell::default();

        let next = shell.send(&mut ShellLink::new(), Cause::Taskbar, false, &[false]);

        assert_eq!(next, Next::Done);
        assert_eq!(
            shell.sent,
            [
                (NIM_ADD, false),
                (NIM_MODIFY, false),
                (NIM_SETVERSION, false)
            ]
        );
    }

    #[test]
    fn busy_shell_is_tried_again_with_longer_pauses_until_it_gives_up() {
        let mut shell = FakeShell::default();
        let mut link = ShellLink::new();

        let mut nexts = vec![shell.send(&mut link, Cause::Taskbar, false, BUSY)];
        for _ in 0..4 {
            nexts.push(shell.send(&mut link, Cause::Retry, false, BUSY));
        }

        assert_eq!(
            nexts,
            [
                Next::RetryIn(1_000),
                Next::RetryIn(5_000),
                Next::RetryIn(15_000),
                Next::RetryIn(60_000),
                Next::GiveUp
            ]
        );
        // A new taskbar starts over.
        assert_eq!(
            shell.send(&mut link, Cause::Taskbar, false, BUSY),
            Next::RetryIn(1_000)
        );
    }

    #[test]
    fn notification_sent_while_the_icon_is_missing_is_shown_once_it_is_there() {
        let mut shell = FakeShell::default();
        let mut link = ShellLink::new();
        shell.send(&mut link, Cause::Taskbar, false, BUSY);

        // The running timer brings the change; a busy shell gets no more.
        assert_eq!(shell.send(&mut link, Cause::Change, true, &[]), Next::Wait);
        assert_eq!(shell.sent, []);

        assert_eq!(shell.send(&mut link, Cause::Retry, true, &[]), Next::Done);
        assert_eq!(
            shell.sent,
            [
                (NIM_ADD, false),
                (NIM_SETVERSION, false),
                (NIM_MODIFY, true)
            ]
        );
    }

    #[test]
    fn waiting_notification_is_joined_with_the_next_of_the_same_title() {
        let low = |body: &str| ("Low battery".to_owned(), body.to_owned());

        assert_eq!(
            join_notifications(Some(low("Mouse: 15%")), "Low battery", "Headset: 10%"),
            low("Mouse: 15%\nHeadset: 10%")
        );
        assert_eq!(
            join_notifications(Some(low("Mouse: 15%")), "Update", "Ready"),
            ("Update".to_owned(), "Ready".to_owned())
        );
    }

    #[test]
    fn change_the_shell_did_not_take_is_tried_again() {
        let mut shell = FakeShell::default();
        let mut link = added();

        assert_eq!(
            shell.send(&mut link, Cause::Change, false, BUSY),
            Next::RetryIn(1_000)
        );
        // The icon is there, so adding it fails and changing it works.
        assert_eq!(
            shell.send(&mut link, Cause::Retry, false, &[false]),
            Next::Done
        );
        shell.send(&mut link, Cause::Change, true, &[]);
        assert_eq!(shell.sent, [(NIM_MODIFY, true)]);
    }

    #[test]
    fn after_giving_up_a_change_tries_once_and_a_notification_starts_over() {
        let mut shell = FakeShell::default();
        let mut link = ShellLink::new();
        shell.send(&mut link, Cause::Taskbar, false, BUSY);
        for _ in 0..4 {
            shell.send(&mut link, Cause::Retry, false, BUSY);
        }

        assert_eq!(
            shell.send(&mut link, Cause::Change, false, BUSY),
            Next::GiveUp
        );
        assert_eq!(
            shell.send(&mut link, Cause::Change, true, BUSY),
            Next::RetryIn(1_000)
        );
    }

    #[test]
    fn tray_event_reads_select_and_context_menu_point() {
        let event = |code: u32| LPARAM(isize::try_from(code).unwrap_or(0) | (1 << 16));

        assert_eq!(
            tray_event(WPARAM(0), event(NIN_SELECT)),
            Some(TrayEvent::Select)
        );
        assert_eq!(
            tray_event(WPARAM(0), event(NIN_KEYSELECT)),
            Some(TrayEvent::Select)
        );
        // A click on the low-battery notification.
        assert_eq!(
            tray_event(WPARAM(0), event(NIN_BALLOONUSERCLICK)),
            Some(TrayEvent::Select)
        );
        assert_eq!(tray_event(WPARAM(0), event(WM_LBUTTONUP)), None);
        // x = 1800, y = -5 (a taskbar above a monitor at a negative y).
        let point = WPARAM(0xfffb_0708);
        assert_eq!(
            tray_event(point, event(WM_CONTEXTMENU)),
            Some(TrayEvent::ContextMenu(POINT { x: 1800, y: -5 }))
        );
    }
}
