//! `docs/DEVICES.md` must list exactly the tested Turtle Beach models of `MODELS`.
//!
//! After changing `MODELS`, regenerate it with
//! `MYGEARPANEL_BLESS=1 cargo test -p mygearpanel-turtlebeach --test devices_doc`
//! and commit the file.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use mygearpanel_core::DeviceKind;
use mygearpanel_turtlebeach::{MODELS, Model};

const START: &str = "<!-- devices:turtle-beach:start -->";
const END: &str = "<!-- devices:turtle-beach:end -->";
const SETTINGS: &str = "microphone, noise gate, noise cancellation, Superhuman Hearing, equalizers, wheel, button, auto shut-off, charging hub lights, battery, spare battery";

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
        let ids = model
            .transmitters
            .iter()
            .map(|id| format!("`10F5:{id:04X}`"));
        let ids = ids.collect::<Vec<_>>().join(", ");
        rows.push(format!(
            "| {name} | {kind} | USB transmitter (USB {ids}) | {SETTINGS} |"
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
         MYGEARPANEL_BLESS=1 cargo test -p mygearpanel-turtlebeach --test devices_doc"
    );
}
