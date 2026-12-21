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
    /// Requested widgets, in sidebar order.
    pub widgets: Vec<TaskbarWidget<Msg>>,
    /// First line of the tray tooltip.
    pub tray_title: String,
    /// One line per device with a battery.
    pub tray_lines: Vec<TrayLine>,
    /// Sent when the tray icon is clicked.
    pub on_tray_click: Msg,
    /// Sent when a second copy of the app brought the window to the front.
    pub on_shown_by_another_copy: Msg,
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
/// widget is missing or not placed, separated by `\n`. It is cut at a
/// character boundary to at most 127 UTF-16 units.
#[must_use]
pub fn tray_tooltip(title: &str, lines: &[TrayLine], placed: &[WidgetId]) -> String {
    let mut text = title.to_owned();
    for line in lines {
        if line.widget.is_none_or(|id| !placed.contains(&id)) {
            text.push('\n');
            text.push_str(&line.text);
        }
    }
    let mut units = 0;
    for (index, ch) in text.char_indices() {
        units += ch.len_utf16();
        if units > TOOLTIP_MAX_UTF16 {
            text.truncate(index);
            break;
        }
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
        assert_eq!(
            tray_tooltip("OmniGear", &lines, &[1]),
            "OmniGear\nHeadset 40%"
        );
        assert_eq!(
            tray_tooltip("OmniGear", &lines, &[]),
            "OmniGear\nMouse 88%\nHeadset 40%"
        );
    }

    #[test]
    fn tray_tooltip_is_cut_to_127_utf16_units() {
        let long = |text: &str| TrayLine {
            widget: None,
            text: text.repeat(40),
        };
        let tip = tray_tooltip("OmniGear", &[long("abc"), long("def")], &[]);
        assert_eq!(tip.encode_utf16().count(), 127);

        // A surrogate pair must not be split: 126 units + a 2-unit char.
        let emoji = TrayLine {
            widget: None,
            text: "\u{1F50B}".repeat(100),
        };
        let tip = tray_tooltip("OmniGear", &[emoji], &[]);
        assert!(tip.encode_utf16().count() <= 127);
        assert!(tip.ends_with('\u{1F50B}'));
    }
}
