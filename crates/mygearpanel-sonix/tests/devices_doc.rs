//! `docs/DEVICES.md` must list exactly the Sonix models of `MODELS`.
//!
//! After changing `MODELS`, regenerate it with
//! `MYGEARPANEL_BLESS=1 cargo test -p mygearpanel-sonix --test devices_doc`
//! and commit the file.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use mygearpanel_core::DeviceKind;
use mygearpanel_sonix::{MODELS, Model, RECEIVER_PRODUCT_ID, VENDOR_ID};

const START: &str = "<!-- devices:sonix:start -->";
const END: &str = "<!-- devices:sonix:end -->";
const SETTINGS: &str = "battery, light, sleep time, debounce, key pairs";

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
    for model in models {
        let kind = match model.kind {
            DeviceKind::Mouse => "mouse",
            DeviceKind::Keyboard => "keyboard",
            DeviceKind::Headset => "headset",
        };
        let name = model.name;
        let pid = model.product_id;
        rows.push(format!(
            "| {name} | {kind} | wireless through its receiver (USB `{VENDOR_ID:04X}:{RECEIVER_PRODUCT_ID:04X}`); cable (USB `{VENDOR_ID:04X}:{pid:04X}`); Bluetooth (battery only) | {SETTINGS} |"
        ));
    }
    rows.join("\n") + "\n"
}

fn with_table(text: &str, table: &str) -> Option<String> {
    let (before, rest) = text.split_once(START)?;
    let (_, after) = rest.split_once(END)?;
    Some(format!("{before}{START}\n{table}{END}{after}"))
}

#[test]
fn devices_md_lists_exactly_the_models() {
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
         MYGEARPANEL_BLESS=1 cargo test -p mygearpanel-sonix --test devices_doc"
    );
}
