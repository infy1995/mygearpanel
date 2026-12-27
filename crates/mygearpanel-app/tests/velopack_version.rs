//! The parts of Velopack that MyGearPanel ships must have the same version.
//!
//! The `velopack` crate is built into the app; the `vpk` tool of the release
//! workflow brings the installer and the updater. Dependabot updates only the
//! crate, so this test fails until the other two follow
//! (`docs/RELEASING.md`, "Updating Velopack").

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

/// Reads a file of the repository; one that cannot be read is empty.
fn read(path: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read_to_string(root.join(path)).unwrap_or_default()
}

/// Returns the version of the `velopack` crate in Cargo.lock.
fn crate_version() -> Option<String> {
    read("Cargo.lock")
        .lines()
        .skip_while(|line| *line != r#"name = "velopack""#)
        .find_map(|line| line.strip_prefix("version = "))
        .map(|version| version.trim_matches('"').to_owned())
}

#[test]
fn vpk_has_the_version_of_the_crate() {
    let workflow = read(".github/workflows/release.yml");
    let vpk = workflow
        .lines()
        .find_map(|line| line.trim().strip_prefix("VPK_VERSION: "))
        .expect("release.yml sets VPK_VERSION");
    let expected = crate_version().expect("Cargo.lock names the velopack crate");
    assert_eq!(vpk, expected, "VPK_VERSION in release.yml");
}

#[test]
fn notices_have_the_version_of_the_crate() {
    let notices = read("assets/licenses/velopack-programs.txt");
    let first = notices.lines().next().unwrap_or_default();
    let version = crate_version().expect("Cargo.lock names the velopack crate");
    assert_eq!(
        first,
        format!("Velopack {version}"),
        "run scripts/velopack-licenses.ps1"
    );
}
