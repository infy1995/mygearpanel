//! Where the parts of the page of a device stand: its head, the drawing of the device, its
//! tabs and its options.
//!
//! [`arrange`] holds every rule for it and knows only the room and the shape of the drawing,
//! never what the device is. [`Element::workbench`](crate::Element::workbench) puts its
//! children there. [`desk`] does the same for the page that shows several devices at once.

use crate::geometry::{Point, Rect, Size};
use crate::theme::Theme;

/// A drawing at least this high for each DIP of its width is a tall one, which never stands
/// above the options.
const TALL: f32 = 0.5;

/// The widest place of a tall drawing.
const TALL_PLACE: f32 = 760.0;

/// How much of the height below the head a tall drawing takes at most.
const TALL_SHARE: f32 = 0.64;

/// The same in a window lower than [`TALL_LOW_WINDOW`], where it would get too small.
const TALL_SHARE_LOW: f32 = 0.78;

/// See [`TALL_SHARE_LOW`].
const TALL_LOW_WINDOW: f32 = 600.0;

/// The largest height of a tall drawing.
const TALL_MAX_HEIGHT: f32 = 520.0;

/// The largest width of one, without what it keeps free beside it.
const TALL_MAX_WIDTH: f32 = 479.0;

/// Which part of the free height is above a drawing that stands beside the options.
const FREE_ABOVE: f32 = 0.3;

/// The largest height of the drawings of several devices, in DIPs.
const DESK_HIGHEST: u16 = 330;

/// The smallest one. Where even that does not fit, the page scrolls.
const DESK_LOWEST: u16 = 72;

/// Which part of the free height is above the drawings of several devices.
const DESK_FREE_ABOVE: f32 = 0.35;

/// The height of the line with the name and the state of a device below its drawing.
pub(crate) const NAME_LINE: f32 = 20.0;

/// What a drawing needs of its page (see [`Element::workbench`](crate::Element::workbench)). A
/// number is the height alone, for a drawing without texts beside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawingRoom {
    /// Its height for each DIP of its width.
    pub proportion: f32,
    /// The width that a tall one needs for texts beside it, in DIPs. It is always kept, so the
    /// drawing has one size with and without them.
    pub beside: f32,
}

impl From<f32> for DrawingRoom {
    fn from(proportion: f32) -> Self {
        Self {
            proportion,
            beside: 0.0,
        }
    }
}

/// Where the four parts of the page of a device stand, from the top left corner of its room.
/// What is not there has no size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Arrangement {
    /// The line with the name of the device.
    pub head: Rect,
    /// The drawing: a wide one with the proportion it has, a tall one with its height and all of
    /// its place, in which it puts itself and the texts beside it in the middle.
    pub drawing: Rect,
    /// The row of the tabs. Without tabs the options begin where it would.
    pub tabs: Rect,
    /// The part of the panel with the options that is in view, down to the end of the room.
    pub options: Rect,
}

/// What the drawing of one of several devices needs (see [`Element::desk`](crate::Element::desk)).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeskItem {
    /// Its height for each DIP of its width, above 0.
    pub proportion: f32,
    /// The width that what stands below it needs, in DIPs.
    pub least_width: f32,
    /// Whether it is as wide as the others like it, in rows of their own, such as a keyboard.
    pub is_wide: bool,
}

/// Where the drawings of several devices stand, from the top left corner of their room.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Desk {
    /// The drawing of each device and the place for its name and its control below it.
    pub places: Vec<[Rect; 2]>,
    /// The height of all of it. Only with the lowest drawings it can be above that of the room.
    pub height: f32,
}

/// Returns where the parts stand in `room`, which is the window without the bar with the
/// devices. Without a drawing `drawing` is `None` or its proportion not above 0.
pub(crate) fn arrange(
    room: Size,
    drawing: Option<DrawingRoom>,
    has_tabs: bool,
    theme: &Theme,
) -> Arrangement {
    let drawing = drawing.filter(|drawing| drawing.proportion > 0.0);
    let metrics = &theme.metrics;
    let Some(drawing) = drawing else {
        let width = room.width.min(metrics.options_max_width);
        let column = Rect::new(middle(room.width, width), 0.0, width, room.height);
        return Arrangement {
            head: head_in(column, theme),
            ..with_options(column, metrics.head_height, has_tabs, theme)
        };
    };
    let options_width = options_width(room, theme);
    let is_tall = drawing.proportion >= TALL;
    let left = room.width - options_width;
    let is_beside = is_tall
        || left >= metrics.drawing_width_beside
        || (left >= metrics.drawing_width_beside_low && room.height < metrics.drawing_low_window);
    if is_beside {
        beside(room, options_width, drawing, has_tabs, theme)
    } else {
        above(room, drawing.proportion, has_tabs, theme)
    }
}

/// Returns where the drawings of `items` stand in `room`, in this order, with the wide ones
/// first. All have one height, the largest with which they fit in one row, or in rows of wide
/// and of other ones. The rows begin in one line, and the widest is in the middle.
pub(crate) fn desk(room: Size, items: &[DeskItem], theme: &Theme) -> Desk {
    let (gap, row_gap) = (theme.spacing.xxl, theme.spacing.xl);
    let caption = NAME_LINE + theme.spacing.xs + theme.metrics.control_height;
    let below = theme.spacing.s + caption;
    let wide = items.iter().filter(|item| item.is_wide);
    let highest_wide = wide.map(|item| item.proportion).fold(0.0, f32::max);
    let drawing = |item: &DeskItem, height: f32| {
        if item.is_wide {
            // The highest one is exactly as high as it should be.
            let share = item.proportion / highest_wide;
            Size::new(height / highest_wide, height * share)
        } else {
            Size::new(height / item.proportion, height)
        }
    };
    let cell = |item: &DeskItem, height| drawing(item, height).width.max(item.least_width);
    let row_width = |row: &[DeskItem], height| {
        let cells: f32 = row.iter().map(|item| cell(item, height)).sum();
        cells + row.iter().skip(1).map(|_| gap).sum::<f32>()
    };
    let rows_with = |height| {
        let fits = |row: &[DeskItem]| row_width(row, height) <= room.width;
        if fits(items) {
            return vec![items];
        }
        let mut rows = Vec::new();
        for mut rest in items.chunk_by(|one, other| one.is_wide == other.is_wide) {
            while !rest.is_empty() {
                let mut counts = (1..=rest.len()).rev();
                let count = counts.find(|&count| fits(&rest[..count])).unwrap_or(1);
                let (row, others) = rest.split_at(count);
                rows.push(row);
                rest = others;
            }
        }
        rows
    };
    let width_of = |rows: &[&[DeskItem]], height| {
        let widths = rows.iter().map(|row| row_width(row, height));
        widths.fold(0.0, f32::max)
    };
    let height_of = |rows: &[&[DeskItem]], height: f32| {
        let heights: f32 = rows.iter().map(|_| height + below + row_gap).sum();
        heights - row_gap
    };
    let mut heights = (DESK_LOWEST..=DESK_HIGHEST).rev().map(f32::from);
    let height = heights.find(|&height| {
        let rows = rows_with(height);
        width_of(&rows, height) <= room.width && height_of(&rows, height) <= room.height
    });
    let height = height.unwrap_or_else(|| f32::from(DESK_LOWEST));
    let rows = rows_with(height);
    let all = height_of(&rows, height);

    let left = middle(room.width, width_of(&rows, height));
    let mut y = ((room.height - all) * DESK_FREE_ABOVE).max(0.0).round();
    let mut places = Vec::new();
    for row in rows {
        let mut x = left;
        for item in row {
            let (size, width) = (drawing(item, height), cell(item, height));
            let top = y + (height - size.height) / 2.0;
            places.push([
                Rect::new(x, top, size.width, size.height),
                Rect::new(x, y + height + theme.spacing.s, width, caption),
            ]);
            x += width + gap;
        }
        y += height + below + row_gap;
    }
    Desk {
        places,
        height: all,
    }
}

/// Returns how wide the options are beside a drawing.
fn options_width(room: Size, theme: &Theme) -> f32 {
    let metrics = &theme.metrics;
    let window = room.width + metrics.sidebar_width;
    let wide = metrics.options_width_wide;
    let width = if window < metrics.options_narrow_below {
        metrics.options_width_narrow
    } else if window >= metrics.options_wide_from
        && room.width - wide >= metrics.drawing_width_beside
    {
        wide
    } else {
        metrics.options_width
    };
    width.min(room.width)
}

/// Places the drawing on the left of the tabs and options.
fn beside(
    room: Size,
    options_width: f32,
    drawing: DrawingRoom,
    has_tabs: bool,
    theme: &Theme,
) -> Arrangement {
    let metrics = &theme.metrics;
    let DrawingRoom { proportion, beside } = drawing;
    let (start, end) = (theme.spacing.m, metrics.drawing_gap_beside);
    let free = (room.height - metrics.head_height).max(0.0);
    let least_above = theme.spacing.s;
    // It always ends inside the window.
    let fitting = (free - 2.0 * least_above).max(0.0);
    let is_tall = proportion >= TALL;
    let (widest, highest) = if is_tall {
        let share = if room.height < TALL_LOW_WINDOW {
            TALL_SHARE_LOW
        } else {
            TALL_SHARE
        };
        let highest = (free * share).min(TALL_MAX_HEIGHT);
        (TALL_PLACE - start - end, highest)
    } else {
        (metrics.drawing_max_width, fitting)
    };
    let place = (room.width - options_width).min(widest + start + end);
    let left = middle(room.width, place + options_width);
    let own_place = (place - start - end).max(0.0);
    let widest = if is_tall {
        (own_place - beside).clamp(0.0, TALL_MAX_WIDTH)
    } else {
        own_place
    };
    let width = widest.min(highest.min(fitting) / proportion);
    let height = width * proportion;
    let top = ((free - height) * FREE_ABOVE).max(least_above).round();
    let group = Rect::new(left, 0.0, place + options_width, room.height);
    let column = Rect::new(left + place, 0.0, options_width, room.height);
    Arrangement {
        head: head_in(group, theme),
        drawing: Rect::new(
            left + start,
            metrics.head_height + top,
            if is_tall { own_place } else { width },
            height,
        ),
        ..with_options(column, metrics.head_height, has_tabs, theme)
    }
}

/// Places the drawing above the tabs and options, which are as wide as the room.
fn above(room: Size, proportion: f32, has_tabs: bool, theme: &Theme) -> Arrangement {
    let metrics = &theme.metrics;
    let group = Rect::from_origin_size(Point::default(), room);
    let head = head_in(group, theme);
    let width = (room.height * metrics.drawing_height_share / proportion)
        .clamp(metrics.drawing_min_width, metrics.drawing_max_width)
        .min(head.width);
    let drawing = Rect::new(head.x, head.bottom(), width, width * proportion);
    // On a whole DIP, or the edge of the panel would be blurred.
    let below = (drawing.bottom() + metrics.drawing_gap_below).round();
    Arrangement {
        head,
        drawing,
        ..with_options(group, below, has_tabs, theme)
    }
}

/// Returns the head above `group`: it begins in line with the drawing and the tabs.
fn head_in(group: Rect, theme: &Theme) -> Rect {
    let (start, end) = (theme.spacing.m, theme.metrics.head_end);
    Rect::new(
        group.x + start,
        group.y,
        (group.width - start - end).max(0.0),
        theme.metrics.head_height,
    )
}

/// Returns the tabs, if there are any, at `top` of `column` and the options below them, down
/// to its end.
fn with_options(column: Rect, top: f32, has_tabs: bool, theme: &Theme) -> Arrangement {
    let start = theme.spacing.m;
    let tabs = if has_tabs {
        Rect::new(
            column.x + start,
            top,
            (column.width - start).max(0.0),
            theme.metrics.tab_height,
        )
    } else {
        Rect::default()
    };
    let below = top + tabs.height;
    Arrangement {
        tabs,
        options: Rect::new(
            column.x,
            below,
            column.width,
            (column.height - below).max(0.0),
        ),
        ..Arrangement::default()
    }
}

/// Returns where something `width` wide begins in the middle of `room`, on a whole DIP, or
/// the edges of the panel would be blurred.
fn middle(room: f32, width: f32) -> f32 {
    ((room - width) / 2.0).max(0.0).floor()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::growth::growth;

    /// The drawings of the K100, the Onionite and the Apex Pro with their bodies.
    const K100: f32 = 840.0 / 2505.0;
    const ONIONITE: f32 = 715.0 / 2390.0;
    const APEX: f32 = 735.0 / 2340.0;
    const KEYBOARDS: [f32; 3] = [K100, ONIONITE, APEX];

    /// Returns the arrangement in a window with this client area.
    fn in_window(width: f32, height: f32, drawing: Option<impl Into<DrawingRoom>>) -> Arrangement {
        let theme = Theme::dark();
        let room = Size::new(width - theme.metrics.sidebar_width, height);
        arrange(room, drawing.map(Into::into), true, &theme)
    }

    fn is_beside(arrangement: &Arrangement) -> bool {
        arrangement.options.x >= arrangement.drawing.right()
    }

    /// Returns the sizes of the drawing and of the options in whole DIPs.
    fn sizes(arrangement: &Arrangement) -> [f32; 4] {
        let (drawing, options) = (arrangement.drawing, arrangement.options);
        [drawing.width, drawing.height, options.width, options.height].map(f32::round)
    }

    #[test]
    fn drawing_and_options_have_the_sizes_of_the_design_in_each_of_its_windows() {
        for (width, height, beside, k100, onionite) in [
            (
                880.0,
                520.0,
                false,
                [602.0, 202.0, 792.0, 214.0],
                [626.0, 187.0, 792.0, 229.0],
            ),
            (
                1092.0,
                580.0,
                false,
                [623.0, 209.0, 1004.0, 267.0],
                [698.0, 209.0, 1004.0, 267.0],
            ),
            (
                1000.0,
                860.0,
                false,
                [880.0, 295.0, 912.0, 461.0],
                [880.0, 263.0, 912.0, 493.0],
            ),
            (
                1280.0,
                680.0,
                true,
                [652.0, 219.0, 500.0, 586.0],
                [652.0, 195.0, 500.0, 586.0],
            ),
            (
                1280.0,
                759.0,
                true,
                [652.0, 219.0, 500.0, 665.0],
                [652.0, 195.0, 500.0, 665.0],
            ),
            (
                1280.0,
                760.0,
                false,
                [816.0, 274.0, 1192.0, 382.0],
                [915.0, 274.0, 1192.0, 382.0],
            ),
            (
                1536.0,
                784.0,
                true,
                [908.0, 304.0, 500.0, 690.0],
                [908.0, 272.0, 500.0, 690.0],
            ),
            (
                1720.0,
                960.0,
                true,
                [1032.0, 346.0, 560.0, 866.0],
                [1032.0, 309.0, 560.0, 866.0],
            ),
            // What the three large windows are laid out for.
            (
                2234.0,
                1222.0,
                true,
                [1160.0, 389.0, 560.0, 1128.0],
                [1160.0, 347.0, 560.0, 1128.0],
            ),
            (
                3002.0,
                1222.0,
                true,
                [1160.0, 389.0, 560.0, 1128.0],
                [1160.0, 347.0, 560.0, 1128.0],
            ),
            (
                2997.0,
                1639.0,
                true,
                [1160.0, 389.0, 560.0, 1545.0],
                [1160.0, 347.0, 560.0, 1545.0],
            ),
            (
                1100.0,
                760.0,
                false,
                [816.0, 274.0, 1012.0, 382.0],
                [915.0, 274.0, 1012.0, 382.0],
            ),
        ] {
            for (proportion, expected) in [(K100, k100), (ONIONITE, onionite)] {
                let found = in_window(width, height, Some(proportion));

                let window = format!("{width}x{height}, {proportion}");
                assert_eq!(sizes(&found), expected, "{window}");
                assert_eq!(is_beside(&found), beside, "{window}");
            }
        }

        let apex = in_window(880.0, 520.0, Some(APEX));
        assert_eq!(sizes(&apex), [602.0, 189.0, 792.0, 227.0]);
    }

    #[test]
    fn group_stands_in_the_middle_of_a_wide_room() {
        for (width, height, free) in [(2234.0, 1222.0, 193.0), (3002.0, 1222.0, 577.0)] {
            let found = in_window(width, height, Some(K100));

            let left = found.drawing.x - 12.0;
            let right = width - 88.0 - found.options.right();
            assert_eq!((left, right), (free, free));
            assert_eq!(found.options.x - found.drawing.right(), 28.0);
        }
    }

    #[test]
    fn drawing_beside_the_options_has_most_of_the_free_height_below_it() {
        for (width, height, proportion, top) in [
            // 624 below the head, 218.6 of it for the drawing: 0.3 of the rest is above it.
            (1280.0, 680.0, K100, 122.0),
            // Below a head of 56 a drawing of 448 leaves 16: half of it, not 0.3.
            (2234.0, 520.0, 0.49, 8.0),
        ] {
            let found = in_window(width, height, Some(proportion));

            assert!(is_beside(&found));
            assert_eq!(found.drawing.y, 56.0 + top, "{width}x{height}");
        }
    }

    #[test]
    fn group_in_the_middle_begins_on_a_whole_dip() {
        // 387 and 105 are free beside the group.
        let beside = in_window(2235.0, 1222.0, Some(K100));
        let alone = in_window(1001.0, 860.0, None::<f32>);

        assert_eq!(beside.head.x, 193.0 + 12.0);
        assert_eq!(alone.options.x, 52.0);
    }

    #[test]
    fn sides_and_widths_change_exactly_where_the_design_says() {
        let look = |width, height| {
            let found = in_window(width, height, Some(K100));
            (is_beside(&found), found.options.width, found.drawing.width)
        };

        // Beside begins at 1230 in a low window and at 1488 in another one.
        assert!(!look(1229.0, 759.0).0);
        assert_eq!(look(1230.0, 759.0), (true, 500.0, 602.0));
        assert!(!look(1487.0, 760.0).0);
        assert_eq!(look(1488.0, 760.0), (true, 500.0, 860.0));
        // Between the two it follows from the height.
        assert_eq!(
            [759.0, 760.0].map(|height| look(1300.0, height).0),
            [true, false]
        );
        // The options get wider where 900 stay left: the drawing gets narrower once.
        assert_eq!(look(1547.0, 760.0), (true, 500.0, 919.0));
        assert_eq!(look(1548.0, 760.0), (true, 560.0, 860.0));
        // The step at 1000 is for a tall drawing alone: above the options are as wide as the room.
        assert_eq!(look(999.0, 760.0).1, 911.0);
        assert_eq!(look(1000.0, 760.0).1, 912.0);
        let tall = |width| in_window(width, 760.0, Some(1.4)).options.width;
        assert_eq!(
            [999.0, 1000.0, 1547.0, 1548.0].map(tall),
            [444.0, 500.0, 500.0, 560.0]
        );
    }

    #[test]
    fn arrangement_changes_at_most_once_over_the_width_and_nothing_overlaps() {
        for proportion in KEYBOARDS {
            for height in 520..=1640_u16 {
                let mut changes = 0;
                let mut before = false;
                for width in 880..=3100_u16 {
                    let (width, height) = (f32::from(width), f32::from(height));
                    let found = in_window(width, height, Some(proportion));
                    let now = is_beside(&found);
                    changes += u32::from(now != before);
                    before = now;
                    assert_sound(&found, Size::new(width - 88.0, height), proportion);
                }
                assert_eq!(
                    changes, 1,
                    "{height}: above in the narrowest, beside in the widest"
                );
            }
        }
    }

    /// Checks what holds in every window.
    fn assert_sound(found: &Arrangement, room: Size, proportion: f32) {
        let Arrangement {
            head,
            drawing,
            tabs,
            options,
        } = *found;
        let is_beside = is_beside(found);
        assert!(
            (drawing.height - drawing.width * proportion).abs() < 0.01,
            "{room:?}"
        );
        assert!(drawing.width >= 602.0, "{room:?}: {drawing:?}");
        assert!(options.height >= 200.0, "{room:?}: {options:?}");
        // One line at the left.
        assert_eq!(head.x, drawing.x, "{room:?}");
        assert_eq!(tabs.x, options.x + 12.0, "{room:?}");
        assert!(is_beside || (tabs.x - head.x).abs() < 0.01, "{room:?}");
        // One below the other or side by side.
        assert_eq!((head.y, head.height), (0.0, 56.0));
        assert!(
            drawing.y >= head.bottom() && drawing.bottom() <= room.height,
            "{room:?}"
        );
        assert!(is_beside || tabs.y >= drawing.bottom() + 9.5, "{room:?}");
        assert!(tabs.y >= head.bottom(), "{room:?}");
        assert_eq!(options.y, tabs.bottom(), "{room:?}");
        assert_eq!(options.bottom(), room.height, "{room:?}");
        for part in [head, drawing, tabs, options] {
            assert!(
                part.x >= 0.0 && part.right() <= room.width,
                "{room:?}: {part:?}"
            );
        }
    }

    #[test]
    fn page_without_a_drawing_is_the_panel_alone_in_the_middle() {
        for proportion in [None, Some(0.0), Some(f32::NAN)] {
            for (width, height, panel) in [
                (880.0, 520.0, Rect::new(0.0, 94.0, 792.0, 426.0)),
                (1000.0, 860.0, Rect::new(52.0, 94.0, 808.0, 766.0)),
                (1720.0, 960.0, Rect::new(412.0, 94.0, 808.0, 866.0)),
            ] {
                let found = in_window(width, height, proportion);

                assert_eq!(found.options, panel);
                assert_eq!(found.drawing.size(), Size::ZERO);
                assert_eq!(found.head.x, panel.x + 12.0);
                assert_eq!(found.head.right(), panel.right() - 20.0);
                assert_eq!((found.tabs.x, found.tabs.y), (panel.x + 12.0, 56.0));
            }
        }
    }

    #[test]
    fn page_without_tabs_has_its_panel_where_they_would_begin() {
        let theme = Theme::dark();
        for proportion in [None, Some(K100), Some(1.25)] {
            // Above the options and beside them.
            for room in [Size::new(792.0, 520.0), Size::new(1192.0, 680.0)] {
                let with_tabs = arrange(room, proportion.map(DrawingRoom::from), true, &theme);

                let found = arrange(room, proportion.map(DrawingRoom::from), false, &theme);

                let panel = Rect {
                    y: with_tabs.tabs.y,
                    height: with_tabs.options.height + 38.0,
                    ..with_tabs.options
                };
                let expected = Arrangement {
                    tabs: Rect::default(),
                    options: panel,
                    ..with_tabs
                };
                assert_eq!(found, expected, "{proportion:?} in {room:?}");
            }
        }
    }

    #[test]
    fn tall_drawing_is_always_beside_the_options() {
        for (width, height, drawing_height) in [
            // 78 % of the height below the head, 64 % of it, and never above 520.
            (1280.0, 520.0, 361.92),
            (1280.0, 599.0, 423.54),
            (1280.0, 600.0, 348.16),
            (1280.0, 680.0, 399.36),
            (1720.0, 960.0, 520.0),
            (2997.0, 1639.0, 520.0),
        ] {
            let found = in_window(width, height, Some(1.25));

            assert!(is_beside(&found), "{width}x{height}");
            assert!(
                (found.drawing.height - drawing_height).abs() < 0.01,
                "{found:?}"
            );
            // It gets its whole place, 28 wide of the options, and stands in the middle by itself.
            assert_eq!(found.drawing.x, found.head.x);
            assert_eq!(found.options.x - found.drawing.right(), 28.0);
        }
        // Its place is at most 760 wide, so the group stays together.
        let wide = in_window(2234.0, 1222.0, Some(1.25));
        assert_eq!(wide.options.x + 12.0 - wide.head.x, 760.0);
        // In the smallest window its width is what counts.
        let small = in_window(880.0, 520.0, Some(0.5));
        assert_eq!((small.drawing.width, small.options.width), (308.0, 444.0));
        assert_eq!(small.drawing.height, 154.0);
    }

    /// The windows that the heights of a mouse and of a headset are planned for.
    const WINDOWS: [(f32, f32); 4] = [
        (880.0, 520.0),
        (1000.0, 860.0),
        (1280.0, 680.0),
        (1720.0, 960.0),
    ];

    #[track_caller]
    fn assert_heights(drawing: DrawingRoom, heights: [f32; 4]) {
        for ((width, height), expected) in WINDOWS.into_iter().zip(heights) {
            let found = in_window(width, height, Some(drawing)).drawing.height;

            assert!((found - expected).abs() <= 1.0, "{width}x{height}: {found}");
        }
    }

    #[test]
    fn mouse_with_callouts_has_the_planned_heights() {
        let mouse = DrawingRoom {
            proportion: 484.0 / 256.0,
            beside: 120.0,
        };

        assert_heights(mouse, [355.0, 476.0, 399.0, 520.0]);
    }

    #[test]
    fn headset_has_the_planned_heights() {
        assert_heights((456.0_f32 / 496.0).into(), [283.0, 342.0, 399.0, 440.0]);
    }

    #[test]
    fn tiny_room_gives_no_negative_sizes() {
        for proportion in [None, Some(K100), Some(1.25)] {
            for room in [Size::ZERO, Size::new(100.0, 40.0), Size::new(500.0, 90.0)] {
                for has_tabs in [true, false] {
                    let found = arrange(
                        room,
                        proportion.map(DrawingRoom::from),
                        has_tabs,
                        &Theme::dark(),
                    );

                    for part in [found.head, found.drawing, found.tabs, found.options] {
                        assert!(
                            part.width >= 0.0 && part.height >= 0.0,
                            "{room:?}: {part:?}"
                        );
                    }
                }
            }
        }
    }

    const KEYBOARD: DeskItem = DeskItem {
        proportion: K100,
        least_width: 216.0,
        is_wide: true,
    };
    const MOUSE: DeskItem = DeskItem {
        proportion: 484.0 / 256.0,
        least_width: 228.0,
        is_wide: false,
    };
    const HEADSET: DeskItem = DeskItem {
        proportion: 456.0 / 496.0,
        least_width: 216.0,
        is_wide: false,
    };
    const SIX: [DeskItem; 6] = [KEYBOARD, KEYBOARD, KEYBOARD, MOUSE, MOUSE, HEADSET];

    /// Returns the room for the drawings of several devices in a window with this client area.
    fn desk_room(width: f32, height: f32) -> Size {
        let theme = Theme::dark();
        let scale = growth(Size::new(width, height));
        Size::new(
            width / scale - theme.metrics.sidebar_width - 32.0,
            height / scale - theme.metrics.head_height - 24.0,
        )
    }

    #[test]
    fn drawings_of_several_devices_have_the_heights_of_the_design() {
        for (width, height, two, three, six) in [
            (880.0, 520.0, 167.0, 144.0, 77.0),
            (1000.0, 860.0, 294.0, 294.0, 142.0),
            (1280.0, 680.0, 301.0, 224.0, 122.0),
            (1720.0, 960.0, 330.0, 330.0, 212.0),
            (2560.0, 1400.0, 330.0, 330.0, 300.0),
            (3840.0, 2100.0, 330.0, 330.0, 330.0),
        ] {
            let room = desk_room(width, height);
            for (items, expected) in [
                (&[KEYBOARD, MOUSE][..], two),
                (&[KEYBOARD, MOUSE, HEADSET], three),
                (&SIX, six),
            ] {
                let found = desk(room, items, &Theme::dark()).places[0][0].height;
                let what = format!("{width} x {height}, {} devices", items.len());
                assert!((found - expected).abs() <= 1.0, "{what}: {found}");
            }
        }
        let one = desk(desk_room(880.0, 520.0), &[KEYBOARD], &Theme::dark());
        assert_eq!(one.places[0][0].height, 254.0);
    }

    #[test]
    fn drawings_of_several_devices_never_overlap_and_stay_in_their_room() {
        let ten = [
            KEYBOARD, KEYBOARD, KEYBOARD, KEYBOARD, MOUSE, MOUSE, MOUSE, HEADSET, HEADSET, HEADSET,
        ];
        let sets: [&[DeskItem]; 7] = [
            &[KEYBOARD],
            &[MOUSE],
            &[MOUSE, MOUSE],
            &[KEYBOARD, MOUSE],
            &[KEYBOARD, MOUSE, HEADSET],
            &SIX,
            &ten,
        ];
        for (width, height) in [
            (880.0, 520.0),
            (1092.0, 580.0),
            (1280.0, 680.0),
            (1000.0, 860.0),
            (1720.0, 960.0),
            (2560.0, 1400.0),
            (3440.0, 1400.0),
            (3840.0, 2100.0),
            (1100.0, 760.0),
            (1536.0, 784.0),
        ] {
            let room = desk_room(width, height);
            for items in sets {
                let what = format!("{width} x {height}, {} devices", items.len());
                let found = desk(room, items, &Theme::dark());
                let places = &found.places;
                assert_eq!(places.len(), items.len(), "{what}");
                let rects: Vec<Rect> = places.iter().flatten().copied().collect();
                let end = room.height.max(found.height);
                for (index, rect) in rects.iter().enumerate() {
                    let is_inside = rect.x >= 0.0
                        && rect.y >= 0.0
                        && rect.right() <= room.width
                        && rect.bottom() <= end;
                    assert!(is_inside, "{what}: {rect:?}");
                    let covers = |other: &&Rect| rect.intersection(**other).is_some();
                    assert_eq!(rects[index + 1..].iter().find(covers), None, "{what}");
                }
                for (item, [drawing, caption]) in items.iter().zip(places) {
                    assert_eq!(drawing.height, places[0][0].height, "{what}");
                    assert!(caption.width >= item.least_width, "{what}");
                }
                if found.height > room.height {
                    assert_eq!(places[0][0].height, 72.0, "{what}");
                }
            }
        }
    }

    #[test]
    fn keyboards_of_every_shape_are_equally_wide_and_centred_in_one_height() {
        let flat = DeskItem {
            proportion: ONIONITE,
            ..KEYBOARD
        };
        // Too low for two rows.
        let room = Size::new(1600.0, 300.0);

        let found = desk(room, &[flat, KEYBOARD], &Theme::dark());

        let [[first, name], [second, other_name]] = found.places[..] else {
            panic!("{found:?}");
        };
        assert_eq!(first.width, second.width);
        assert!(first.height < second.height);
        assert_eq!(first.center().y, second.center().y);
        assert_eq!(name.y, other_name.y);
        assert_eq!(name.y, second.bottom() + 8.0);
    }

    #[test]
    fn rows_of_drawings_begin_in_one_line_with_most_of_the_free_height_below() {
        let room = desk_room(1000.0, 860.0);

        let found = desk(room, &[KEYBOARD, MOUSE, HEADSET], &Theme::dark());

        let [keyboard, mouse, headset] = [0, 1, 2].map(|index| found.places[index][0]);
        assert_eq!(keyboard.x, mouse.x);
        assert_eq!(mouse.y, headset.y);
        assert!(mouse.y > keyboard.bottom());
        assert_eq!(keyboard.y, ((room.height - found.height) * 0.35).round());
        let sides = [keyboard.x, room.width - keyboard.right()];
        assert!((sides[0] - sides[1]).abs() <= 1.0, "{sides:?}");
    }

    #[test]
    fn room_too_low_for_the_drawings_keeps_them_at_their_lowest() {
        let found = desk(Size::new(760.0, 0.0), &SIX, &Theme::dark());

        assert_eq!(found.places[0][0].height, 72.0);
        // Two rows with what stands below them, and the gap between.
        assert_eq!(found.height, 2.0 * (72.0 + 64.0) + 24.0);
    }
}
