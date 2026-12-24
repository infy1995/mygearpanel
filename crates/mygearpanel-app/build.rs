//! Embeds the Windows resources (the app icon, the manifest and the version
//! information) into `mygearpanel.exe`.
//!
//! Explorer, the taskbar and Alt+Tab show this icon, and the window loads
//! it from here (`ICON_RESOURCE_ID`). On other systems nothing happens.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    println!("cargo::rerun-if-changed=mygearpanel-app.rc");
    println!("cargo::rerun-if-changed=mygearpanel-app.manifest");
    println!("cargo::rerun-if-changed=../../assets/icon/mygearpanel.ico");
    let version = [
        format!(
            "VERSION_NUMBERS={},{},{},0",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH")
        ),
        format!("VERSION_TEXT=\"{}\"", env!("CARGO_PKG_VERSION")),
    ];
    // Required, not optional: a Windows build without the icon is a bug
    // (e.g. no resource compiler), so it must fail instead of going unseen.
    match embed_resource::compile("mygearpanel-app.rc", &version).manifest_required() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: cannot embed the Windows resources: {err}");
            ExitCode::FAILURE
        }
    }
}
