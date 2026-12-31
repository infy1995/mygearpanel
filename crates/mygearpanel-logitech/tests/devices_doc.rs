//! `docs/DEVICES.md` must list exactly the models of `MODELS`.
//!
//! The table between the two marker comments is generated from `MODELS`.
//! After changing `MODELS`, regenerate it with
//! `MYGEARPANEL_BLESS=1 cargo test -p mygearpanel-logitech --test devices_doc`
//! and commit the file.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use mygearpanel_core::DeviceKind;
use mygearpanel_logitech::{MODELS, Model};

const START: &str = "<!-- devices:logitech:start -->";
const END: &str = "<!-- devices:logitech:end -->";
/// What every Logitech mouse of this driver can do (the same for all rows).
const SETTINGS: &str = "DPI (X and Y), polling rate, lift-off distance, surface mode, switch mode (LIGHTFORCE), single scroll step filter (BHOP), battery";

fn devices_md() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/DEVICES.md"
    ))
}

/// Renders the table of the tested models.
fn render(models: &[Model]) -> String {
    let mut rows = vec![
        "| Model | Kind | Connections | Settings |".to_owned(),
        "| ----- | ---- | ----------- | -------- |".to_owned(),
    ];
    for model in models.iter().filter(|model| model.tested) {
        let kind = match model.kind {
            DeviceKind::Mouse => "mouse",
            DeviceKind::Keyboard => "keyboard",
            DeviceKind::Headset => "headset",
        };
        let mut connections = Vec::new();
        if let Some(pid) = model.wireless_pid {
            connections.push(format!(
                "wireless through a receiver (wireless PID `{pid:#06X}`)"
            ));
        }
        if let Some(pid) = model.wired_pid {
            connections.push(format!("cable (USB `046D:{pid:04X}`)"));
        }
        let name = model.name;
        let connections = connections.join("; ");
        rows.push(format!("| {name} | {kind} | {connections} | {SETTINGS} |"));
    }
    rows.join("\n") + "\n"
}

/// Returns `text` with the part between the markers replaced by `table`,
/// or `None` when `text` lacks either marker (blessing then must not write:
/// it would drop the rest of the file).
fn with_table(text: &str, table: &str) -> Option<String> {
    let (before, rest) = text.split_once(START)?;
    let (_, after) = rest.split_once(END)?;
    Some(format!("{before}{START}\n{table}{END}{after}"))
}

#[test]
fn devices_md_lists_exactly_the_tested_models() {
    let path = devices_md();
    let text = fs::read_to_string(path).unwrap();
    let expected = with_table(&text, &render(MODELS));
    assert!(
        expected.is_some(),
        "docs/DEVICES.md lacks the {START} or {END} marker"
    );
    let expected = expected.unwrap();

    if std::env::var_os("MYGEARPANEL_BLESS").is_some() {
        fs::write(path, &expected).unwrap();
        return;
    }

    assert_eq!(
        text, expected,
        "docs/DEVICES.md differs from MODELS; regenerate it with\n\
         MYGEARPANEL_BLESS=1 cargo test -p mygearpanel-logitech --test devices_doc"
    );
}

#[test]
fn render_lists_only_tested_models() {
    let untested = Model {
        short_name: None,
        tested: false,
        ..MODELS[0]
    };

    let table = render(&[MODELS[0], untested]);

    assert_eq!(table.lines().count(), 3);
    assert!(table.contains("PRO X SUPERLIGHT 2"));
}

#[test]
fn with_table_without_a_marker_is_none() {
    let no_end = with_table(
        "intro\n<!-- devices:logitech:start -->\nold rows\n",
        "table\n",
    );
    let no_start = with_table("intro\n<!-- devices:logitech:end -->\n", "table\n");

    assert_eq!(no_end, None);
    assert_eq!(no_start, None);
}

#[test]
fn with_table_keeps_the_text_around_the_markers() {
    let text =
        "intro\n<!-- devices:logitech:start -->\nold\n<!-- devices:logitech:end -->\noutro\n";

    let result = with_table(text, "new\n");

    assert_eq!(
        result.as_deref(),
        Some("intro\n<!-- devices:logitech:start -->\nnew\n<!-- devices:logitech:end -->\noutro\n")
    );
}
