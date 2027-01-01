//! Embeds the Windows resources (the app icon, the manifest and the version
//! information) into `mygearpanel.exe`.
//!
//! Explorer, the taskbar and Alt+Tab show this icon, and the window loads
//! it from here (`ICON_RESOURCE_ID`). It also lets the executable load the library of UI
//! Automation only when a program first asks what the window shows. On other systems nothing
//! happens.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    println!("cargo::rerun-if-changed=mygearpanel-app.rc");
    println!("cargo::rerun-if-changed=mygearpanel-app.manifest");
    println!("cargo::rerun-if-changed=../../assets/icon/mygearpanel.ico");
    // Loaded with the program, it costs 0.6 to 0.8 MiB and a thread once the window was open.
    // Link arguments of a library crate do not reach the executable, so they stand here.
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        println!("cargo::rustc-link-arg-bins=/DELAYLOAD:uiautomationcore.dll");
        println!("cargo::rustc-link-arg-bins=delayimp.lib");
    }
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
