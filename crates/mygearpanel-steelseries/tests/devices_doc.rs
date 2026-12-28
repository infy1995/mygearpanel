//! `docs/DEVICES.md` must list exactly the tested SteelSeries models of `MODELS`.
//!
//! After changing `MODELS`, regenerate it with
//! `MYGEARPANEL_BLESS=1 cargo test -p mygearpanel-steelseries --test devices_doc`
//! and commit the file.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use mygearpanel_core::{Connection, DeviceKind};
use mygearpanel_steelseries::{MODELS, Model};

const START: &str = "<!-- devices:steelseries:start -->";
const END: &str = "<!-- devices:steelseries:end -->";
const KEYBOARD_SETTINGS: &str =
    "RGB lighting (per-key, effects, profiles, static), brightness, OLED live stats (128x40)";
const HEADSET_SETTINGS: &str =
    "volume limiter, microphone, equalizers, auto shut-off, mute light, Bluetooth, battery";

fn devices_md() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/DEVICES.md"
    ))
}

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
        let name = model.name;
        let pid = model.product_id;
        let connection = match model.connection {
            Connection::Wired => format!("cable (USB `1038:{pid:04X}`)"),
            Connection::Wireless | Connection::Bluetooth => {
                format!("USB transmitter (USB `1038:{pid:04X}`)")
            }
        };
        let settings = match model.kind {
            DeviceKind::Keyboard => KEYBOARD_SETTINGS,
            DeviceKind::Headset if model.battery => HEADSET_SETTINGS,
            DeviceKind::Mouse | DeviceKind::Headset => "",
        };
        rows.push(format!("| {name} | {kind} | {connection} | {settings} |"));
    }
    rows.join("\n") + "\n"
}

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
         MYGEARPANEL_BLESS=1 cargo test -p mygearpanel-steelseries --test devices_doc"
    );
}
