//! End-to-end tests: run the real `mygearpanel-cli` binary and check its
//! output.

#![forbid(unsafe_code)]

use std::io;
use std::process::{Command, Output};

/// Runs the binary with `args`.
///
/// # Errors
///
/// Returns an error only if the binary cannot be started at all.
fn mygearpanel(args: &[&str]) -> io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_mygearpanel-cli"))
        .args(args)
        .output()
}

#[test]
fn binary_with_version_flag_prints_package_version() {
    let output = mygearpanel(&["--version"]).unwrap();

    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success());
    assert_eq!(
        stdout.trim(),
        format!("mygearpanel-cli {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn binary_with_help_flag_mentions_commands() {
    let output = mygearpanel(&["--help"]).unwrap();

    assert!(output.status.success());
    assert!(String::from_utf8(output.stdout).unwrap().contains("list"));
}

#[test]
fn binary_with_unknown_command_exits_with_code_2() {
    let output = mygearpanel(&["frobnicate"]).unwrap();

    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    assert!(
        stderr.contains("unknown command: frobnicate"),
        "stderr: {stderr}"
    );
}
