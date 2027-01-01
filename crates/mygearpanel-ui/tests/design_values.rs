//! The table "Values" in docs/DESIGN.md says what the code says, both ways.

#![forbid(unsafe_code)]
#![expect(clippy::expect_used, reason = "a test: what is not there fails it")]

use std::collections::BTreeMap;

use mygearpanel_ui::theme::{Colors, FontSizes, Metrics, Radii, Spacing};
use mygearpanel_ui::{Color, Theme};

const DESIGN: &str = include_str!("../../../docs/DESIGN.md");

/// Returns `color` as the table writes it: `RRGGBB`, with the opacity after it when it
/// is not opaque.
fn hex(color: Color) -> String {
    let Color { r, g, b, a } = color;
    let alpha = if a == 255 {
        String::new()
    } else {
        format!("{a:02X}")
    };
    format!("{r:02X}{g:02X}{b:02X}{alpha}")
}

/// Returns every token the table has to name, with its value in the code.
///
/// Nothing is left out with `..` here or below, so a new token does not compile until it has
/// a row, or is named as one that needs none.
fn code_values() -> BTreeMap<String, String> {
    let Theme {
        colors,
        spacing,
        radii,
        font_sizes,
        metrics,
        fonts: _,
    } = Theme::dark();
    let mut values = color_values(&colors);
    values.extend(size_values(spacing, radii, font_sizes, &metrics));
    values
}

/// Returns the colors by their names.
fn color_values(colors: &Colors) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();

    macro_rules! colors {
        ($($name:ident),* $(,)?) => {
            let &Colors { $($name),* } = colors;
            $(values.insert(stringify!($name).to_owned(), hex($name));)*
        };
    }
    colors!(
        background,
        surface,
        surface_hover,
        drawing_ground,
        drawing_shell,
        drawing_raised,
        control,
        control_hover,
        control_pressed,
        control_outline,
        line,
        text,
        text_muted,
        text_on_accent,
        accent,
        accent_hover,
        accent_pressed,
        selected_disabled,
        key_assigned,
        key_assigned_hover,
        success,
        warning,
        danger,
        failure_surface,
        track,
        scroll_bar,
        focus,
        mark_quiet,
        taskbar_level,
    );

    values
}

/// Returns the sizes of the look, each by its group and name.
#[expect(clippy::too_many_lines, reason = "a list of tokens")]
fn size_values(
    spacing: Spacing,
    radii: Radii,
    font_sizes: FontSizes,
    metrics: &Metrics,
) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    macro_rules! sizes {
        ($group:literal, $type:ident, $value:ident, [$($name:ident),* $(,)?]
            $(, without [$($layout:ident),* $(,)?])?) => {
            let $type { $($name,)* $($($layout: _,)*)? } = $value;
            $(values.insert(
                concat!($group, ".", stringify!($name)).to_owned(),
                $name.to_string(),
            );)*
        };
    }
    sizes!("spacing", Spacing, spacing, [xs, s, m, l, xl, xxl]);
    sizes!("radii", Radii, radii, [small, medium, large, drawing, full]);
    sizes!(
        "font_sizes",
        FontSizes,
        font_sizes,
        [caption, body, heading, page_title, display, drawing_number]
    );
    // A size that DESIGN.md names has a row; the rest belongs to one widget each.
    sizes!(
        "metrics",
        Metrics,
        metrics,
        [
            border_width,
            focus_width,
            trough_room,
            head_height,
            label_min_size,
            tab_height,
            tab_gap,
            tab_padding,
            panel_top,
            panel_end,
            group_gap,
            head_end,
            options_width,
            options_width_narrow,
            options_width_wide,
            options_narrow_below,
            options_wide_from,
            options_max_width,
            drawing_width_beside,
            drawing_width_beside_low,
            drawing_low_window,
            drawing_min_width,
            drawing_max_width,
            drawing_height_share,
            drawing_gap_beside,
            drawing_gap_below,
            menu_min_width,
            control_height,
            control_padding,
            sidebar_width,
            nav_margin_tight,
            nav_gap_tight,
            nav_padding_tight,
            nav_picture_height,
            nav_picture_width,
            nav_keyboard_width,
            picture_line,
            drawing_line,
            progress_height,
            slider_track,
            slider_thumb,
            slider_dot,
            slider_gap,
            slider_ring,
            ring_width,
            ring_diameter,
            icon_size_small,
            icon_size,
            icon_size_large,
            switch_width,
            switch_height,
            scroll_bar_width,
            scroll_bar_width_active,
            scroll_bar_area,
            scroll_thumb_min,
            settings_width,
            settings_start_up_to,
            row_label_width_narrow,
            head_slider_width,
            pick_button_width,
            kind_tile_width,
            wheel_tile_width,
            blend_tile_width,
            half_min_width,
            pair_tile_width,
            content_max_width,
            popup_max_width,
            row_label_width,
            key_sample_width,
            color_field_height,
            color_strip_width,
            color_numbers_width,
        ],
        without [
            equalizer_height,
            bar_name_width,
            bar_value_width,
            chart_height,
        ]
    );
    values
}

/// Returns the token and the value of a row, `` | `token` | `value` | ``.
fn row(line: &str) -> Option<(&str, &str)> {
    let cells = line.strip_prefix("| `")?.strip_suffix("` |")?;
    cells.split_once("` | `")
}

/// Returns every way in which the table "Values" of `document` differs from the code.
fn differences(document: &str) -> Vec<String> {
    let mut expected = code_values();
    let mut found = Vec::new();
    let section = document
        .lines()
        .skip_while(|line| *line != "## Values")
        .skip(1)
        .take_while(|line| !line.starts_with("## "));
    let mut named = Vec::new();
    for line in section.filter(|line| line.starts_with('|')) {
        if line == "| Token | Value |" || line == "| ----- | ----- |" {
            continue;
        }
        let Some((token, value)) = row(line) else {
            found.push(format!("not a row of the table: {line}"));
            continue;
        };
        if named.contains(&token) {
            found.push(format!("twice: {token}"));
            continue;
        }
        named.push(token);
        match expected.remove(token) {
            Some(code) if code == value => {}
            Some(code) => found.push(format!("{token}: {value} in the table, {code} in the code")),
            None => found.push(format!("no such token: {token}")),
        }
    }
    found.extend(expected.keys().map(|token| format!("no row: {token}")));
    found
}

/// Returns the document with LF line ends, however it was checked out.
fn design() -> String {
    DESIGN.replace("\r\n", "\n")
}

/// Returns the line of the table that names `token`.
fn row_of(document: &str, token: &str) -> String {
    let start = format!("| `{token}` | `");
    let line = document.lines().find(|line| line.starts_with(&start));
    line.expect("a row of the table").to_owned()
}

#[test]
fn design_values_are_those_of_the_code() {
    let found = differences(DESIGN);

    assert!(found.is_empty(), "docs/DESIGN.md:\n{}", found.join("\n"));
}

#[test]
fn design_values_are_read_with_both_line_ends() {
    let lf = design();

    for document in [lf.replace('\n', "\r\n"), lf] {
        assert_eq!(differences(&document), Vec::<String>::new());
    }
}

#[test]
fn design_values_notice_a_changed_value() {
    let document = design();
    let row = row_of(&document, "surface");

    let changed = document.replace(&row, "| `surface` | `000000` |");

    let found = differences(&changed);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("surface: 000000"), "{found:?}");
}

#[test]
fn design_values_notice_a_missing_row() {
    let document = design();
    let row = row_of(&document, "radii.large");

    let changed = document.replace(&format!("{row}\n"), "");

    assert_eq!(differences(&changed), ["no row: radii.large"]);
}

#[test]
fn design_values_notice_a_surplus_row() {
    let document = design();
    let row = row_of(&document, "surface");

    for (extra, problem) in [
        ("| `glow` | `FFFFFF` |", "no such token: glow"),
        (row.as_str(), "twice: surface"),
        (
            "| glow | FFFFFF |",
            "not a row of the table: | glow | FFFFFF |",
        ),
    ] {
        let changed = document.replace(&row, &format!("{row}\n{extra}"));

        assert_eq!(differences(&changed), [problem]);
    }
}
