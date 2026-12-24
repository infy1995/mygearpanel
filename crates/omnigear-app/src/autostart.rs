//! Where the app lives, to decide whether it may register itself at sign-in.
//!
//! Velopack installs the app as `<install folder>\current\omnigear-app.exe`
//! next to `<install folder>\Update.exe`. A build started with `cargo run`
//! lives elsewhere and must never be written to the registry: the entry
//! would point at a file the next build replaces.

use std::path::Path;

/// Name of the registration (the value in the `Run` key).
pub const AUTOSTART_NAME: &str = "MyGearPanel";

/// The argument Windows passes at sign-in, so the app starts without a
/// window.
pub const AUTOSTART_ARGUMENT: &str = "--hidden";

/// Tells whether `exe` is the app installed by Velopack: its folder is named
/// `current` and `Update.exe` sits one level above.
///
/// # Examples
///
/// ```
/// use std::path::Path;
///
/// use omnigear_app::autostart::is_installed;
///
/// assert!(!is_installed(Path::new("target/debug/omnigear-app.exe")));
/// ```
#[must_use]
pub fn is_installed(exe: &Path) -> bool {
    let Some(folder) = exe.parent() else {
        return false;
    };
    folder
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("current"))
        && folder
            .parent()
            .is_some_and(|install| install.join("Update.exe").is_file())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn is_installed_true_for_current_folder_next_to_update_exe() {
        let root = tempdir("installed");
        fs::create_dir_all(root.join("current")).unwrap();
        fs::write(root.join("Update.exe"), b"").unwrap();

        let installed = is_installed(&root.join("current").join("omnigear-app.exe"));

        assert!(installed);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn is_installed_ignores_case_of_current_folder() {
        let root = tempdir("case");
        fs::create_dir_all(root.join("Current")).unwrap();
        fs::write(root.join("Update.exe"), b"").unwrap();

        let installed = is_installed(&root.join("Current").join("omnigear-app.exe"));

        assert!(installed);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn is_installed_false_without_update_exe() {
        let root = tempdir("no-update");
        fs::create_dir_all(root.join("current")).unwrap();

        let installed = is_installed(&root.join("current").join("omnigear-app.exe"));

        assert!(!installed);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn is_installed_false_outside_current_folder() {
        let root = tempdir("not-current");
        fs::write(root.join("Update.exe"), b"").unwrap();

        let installed = is_installed(&root.join("omnigear-app.exe"));

        assert!(!installed);
        let _ = fs::remove_dir_all(&root);
    }

    /// A new empty folder under the system temp folder.
    fn tempdir(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("omnigear-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }
}
