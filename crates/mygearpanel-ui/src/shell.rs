//! Description of the OS shell surfaces: taskbar widgets, tray icon and menu.
//!
//! The app describes what the shell should show as a [`ShellState`]; a
//! platform backend turns it into real windows. The rules that decide how
//! many widgets fit and what the tray tooltip says live here, so they are
//! tested on any OS.

use crate::widget::BatteryBadge;

/// Identifies one taskbar widget (one device with a battery).
pub type WidgetId = u32;

/// The longest tray tooltip, in UTF-16 units (the `szTip` limit).
const TOOLTIP_MAX_UTF16: usize = 127;

/// Whether the user can use the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionState {
    /// The desktop is unlocked and the computer is awake.
    #[default]
    Active,
    /// The desktop is locked and the computer is awake.
    Locked,
    /// The computer goes to sleep, whether the desktop is locked or not.
    Asleep,
}

impl SessionState {
    /// Tells whether the user can use the desktop.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// One battery widget on the taskbar.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskbarWidget<Msg> {
    /// Stable id of the widget.
    pub id: WidgetId,
    /// What the widget draws.
    pub badge: BatteryBadge,
    /// Hover text of the widget.
    pub tooltip: String,
    /// Sent when the widget is clicked.
    pub on_click: Msg,
}

/// One entry of the shared context menu.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuItem<Msg> {
    /// Text of the entry.
    pub label: String,
    /// Sent when the entry is chosen.
    pub msg: Msg,
}

/// One line of the tray tooltip: a device with a battery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLine {
    /// The device's widget, or `None` when it has no widget requested.
    pub widget: Option<WidgetId>,
    /// The text of the line, e.g. "Mouse 88%".
    pub text: String,
}

/// Everything the shell should show right now.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellState<Msg> {
    /// Requested widgets, in the order of the bar.
    pub widgets: Vec<TaskbarWidget<Msg>>,
    /// First line of the tray tooltip.
    pub tray_title: String,
    /// One line per device with a battery.
    pub tray_lines: Vec<TrayLine>,
    /// Last line of the tray tooltip when some lines have no room: entry
    /// `n - 1` says that `n` are left out, e.g. "+2 more".
    pub tray_more: Vec<String>,
    /// Sent when the tray icon is clicked.
    pub on_tray_click: Msg,
    /// Sent when a second copy of the app brought the window to the front.
    pub on_shown_by_another_copy: Msg,
    /// Sent when the desktop is locked and the computer is awake.
    pub on_session_locked: Option<Msg>,
    /// Sent when the computer goes to sleep.
    pub on_session_asleep: Option<Msg>,
    /// Sent when the desktop is unlocked and the computer is awake again.
    pub on_session_resumed: Option<Msg>,
    /// Sent when the window comes on the screen, also at start.
    pub on_window_visible: Option<Msg>,
    /// Sent when the window is hidden or minimized.
    pub on_window_hidden: Option<Msg>,
    /// Sent when the window gets the keyboard focus, also at start.
    pub on_focus_gained: Option<Msg>,
    /// Sent when the window loses the keyboard focus.
    pub on_focus_lost: Option<Msg>,
    /// Menu shared by the tray icon and the widgets.
    pub menu: Vec<MenuItem<Msg>>,
}

/// Returns the first widgets of `requested` that fit in `available`.
///
/// `n` widgets fit while `n * widget_width + (n - 1) * gap <= available`.
/// Order is kept; the widgets that do not fit are left out.
#[must_use]
pub fn fit_widgets(
    available: f32,
    widget_width: f32,
    gap: f32,
    requested: &[WidgetId],
) -> Vec<WidgetId> {
    let mut placed = Vec::new();
    let mut used = 0.0_f32;
    for &id in requested {
        let next = if placed.is_empty() {
            widget_width
        } else {
            used + gap + widget_width
        };
        if next > available {
            break;
        }
        used = next;
        placed.push(id);
    }
    placed
}

/// Tells whether the tray icon must be visible: no widget was requested, or
/// some requested widget is not placed.
#[must_use]
pub fn tray_needed(requested: &[WidgetId], placed: &[WidgetId]) -> bool {
    requested.is_empty() || requested.iter().any(|id| !placed.contains(id))
}

/// Builds the tray tooltip: the title, then one line for each device whose
/// widget is missing or not placed, separated by `\n`.
///
/// The lines are chosen to keep the text within 127 UTF-16 units; the title is
/// expected to be short and is never cut. A line that does not fit is left out
/// as a whole: the battery level is at its end, so a cut line would lose it.
/// Shorter lines after it are still shown, and the last line then says how
/// many are left out, taken from `more` (see [`ShellState::tray_more`]).
#[must_use]
pub fn tray_tooltip(
    title: &str,
    lines: &[TrayLine],
    more: &[String],
    placed: &[WidgetId],
) -> String {
    // Every line starts with a `\n`.
    let units = |line: &str| 1 + line.encode_utf16().count();
    let waiting: Vec<&str> = lines
        .iter()
        .filter(|line| line.widget.is_none_or(|id| !placed.contains(&id)))
        .map(|line| line.text.as_str())
        .collect();
    let mut room = TOOLTIP_MAX_UTF16.saturating_sub(title.encode_utf16().count());
    if waiting.iter().map(|line| units(line)).sum::<usize>() > room {
        // How many are left out is not known yet: keep room for any count.
        let longest = more.iter().map(|line| units(line)).max().unwrap_or(0);
        room = room.saturating_sub(longest);
    }

    let mut text = title.to_owned();
    let mut left_out = 0_usize;
    for line in waiting {
        if units(line) <= room {
            room -= units(line);
            text.push('\n');
            text.push_str(line);
        } else {
            left_out += 1;
        }
    }
    if let Some(line) = left_out.checked_sub(1).and_then(|index| more.get(index)) {
        text.push('\n');
        text.push_str(line);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_widgets_keeps_order_and_stops_when_full() {
        assert_eq!(fit_widgets(160.0, 72.0, 4.0, &[1, 2, 3]), vec![1, 2]);
        assert_eq!(fit_widgets(10.0, 72.0, 4.0, &[1]), Vec::<WidgetId>::new());
    }

    #[test]
    fn fit_widgets_counts_the_exact_boundary_as_fitting() {
        assert_eq!(fit_widgets(148.0, 72.0, 4.0, &[1, 2, 3]), vec![1, 2]);
        assert_eq!(fit_widgets(147.9, 72.0, 4.0, &[1, 2, 3]), vec![1]);
    }

    #[test]
    fn tray_needed_when_nothing_requested_or_something_left_out() {
        assert!(tray_needed(&[], &[]));
        assert!(tray_needed(&[1, 2], &[1]));
        assert!(!tray_needed(&[1], &[1]));
    }

    #[test]
    fn tray_tooltip_lists_only_devices_without_placed_widget() {
        let lines = [
            TrayLine {
                widget: Some(1),
                text: "Mouse 88%".into(),
            },
            TrayLine {
                widget: None,
                text: "Headset 40%".into(),
            },
        ];

        let one_placed = tray_tooltip("MyGearPanel", &lines, &more(), &[1]);
        let none_placed = tray_tooltip("MyGearPanel", &lines, &more(), &[]);

        assert_eq!(one_placed, "MyGearPanel\nHeadset 40%");
        assert_eq!(none_placed, "MyGearPanel\nMouse 88%\nHeadset 40%");
    }

    #[test]
    fn tray_tooltip_keeps_lines_that_fill_the_limit_exactly() {
        // "Title" + "\n" + 60 + "\n" + 60 = 127 units.
        let lines = [tray_line("a", 60), tray_line("b", 60)];

        let tip = tray_tooltip("Title", &lines, &more(), &[]);

        assert_eq!(tip, format!("Title\n{}\n{}", lines[0].text, lines[1].text));
        assert_eq!(tip.encode_utf16().count(), TOOLTIP_MAX_UTF16);
    }

    #[test]
    fn tray_tooltip_counts_a_last_line_that_does_not_fit() {
        let lines = [tray_line("a", 60), tray_line("b", 61)];

        let tip = tray_tooltip("Title", &lines, &more(), &[]);

        assert_eq!(tip, format!("Title\n{}\n+1 more", lines[0].text));
    }

    #[test]
    fn tray_tooltip_keeps_room_for_the_count() {
        // "b" fits next to "a" (122 units), but not with "+1 more" after it.
        let lines = [tray_line("a", 60), tray_line("b", 55), tray_line("c", 55)];

        let tip = tray_tooltip("Title", &lines, &more(), &[]);

        assert_eq!(tip, format!("Title\n{}\n+2 more", lines[0].text));
    }

    #[test]
    fn tray_tooltip_leaves_out_a_line_that_is_too_long_alone() {
        let lines = [tray_line("a", 200), tray_line("b", 10)];

        let alone = tray_tooltip("Title", &lines[..1], &more(), &[]);
        let with_short = tray_tooltip("Title", &lines, &more(), &[]);

        assert_eq!(alone, "Title\n+1 more");
        assert_eq!(with_short, "Title\nbbbbbbbbbb\n+1 more");
    }

    #[test]
    fn tray_tooltip_does_not_count_devices_with_a_placed_widget() {
        let mut placed = tray_line("a", 200);
        placed.widget = Some(1);
        let lines = [placed, tray_line("b", 200)];

        let tip = tray_tooltip("Title", &lines, &more(), &[1]);

        assert_eq!(tip, "Title\n+1 more");
    }

    #[test]
    fn tray_tooltip_counts_utf16_units() {
        // Each battery emoji is one `char` but two UTF-16 units.
        let fits = [tray_line("\u{1F50B}", 60)];
        let too_long = [tray_line("\u{1F50B}", 61)];

        let whole = tray_tooltip("Title", &fits, &more(), &[]);
        let left_out = tray_tooltip("Title", &too_long, &more(), &[]);

        assert_eq!(whole, format!("Title\n{}", fits[0].text));
        assert_eq!(left_out, "Title\n+1 more");
    }

    /// A line of a device without a widget: `ch` repeated `count` times.
    fn tray_line(ch: &str, count: usize) -> TrayLine {
        TrayLine {
            widget: None,
            text: ch.repeat(count),
        }
    }

    /// The lines that say how many of up to three devices are left out.
    fn more() -> Vec<String> {
        (1..=3).map(|count| format!("+{count} more")).collect()
    }
}
