//! Checking GitHub Releases for a newer version of MyGearPanel and installing
//! it.
//!
//! Releases are built and uploaded by `.github/workflows/release.yml` with
//! Velopack (see `docs/ARCHITECTURE.md`, "Updates"). The check and the
//! download are blocking network I/O, so call [`check_for_updates`] and
//! [`install_update`] off the UI thread.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mygearpanel_i18n::Strings;
use velopack::sources::GithubSource;
use velopack::{UpdateCheck, UpdateManager};

use crate::app::VERSION;
use crate::watched_source::WatchedSource;

/// Address of the GitHub repository whose Releases hold the installers and
/// updates.
///
/// The release workflow checks that it matches the repository it runs in.
pub const REPOSITORY_URL: &str = "https://github.com/infy1995/mygearpanel";

/// Longest wait for GitHub before a check or a download fails.
///
/// A check has to finish within it, with all its requests. For a download it
/// is the time without new data: a slow one that still moves goes on, however
/// long it takes.
pub const ANSWER_LIMIT: Duration = Duration::from_secs(30);

/// The argument, followed by a version, that the updater starts MyGearPanel
/// with after it tried to install that version.
///
/// The version before the update passes it to the version after it, so every
/// later version must keep understanding it.
pub const UPDATED_TO_ARGUMENT: &str = "--updated-to";

/// Outcome of an update check: the status, or why the check failed.
///
/// The reason is technical text from Velopack or the OS (in English); the
/// sentence around it is translated when it is shown, so a finished check
/// follows a later change of the language.
pub type UpdateResult = Result<UpdateStatus, String>;

/// Outcome of a successful update check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    /// The repository has no releases yet.
    NoReleases,
    /// The running version is the newest one.
    UpToDate,
    /// A newer version can be downloaded.
    Available {
        /// The newer version, e.g. "0.2.0".
        version: String,
    },
}

impl UpdateStatus {
    /// Converts the answer of Velopack into a status.
    #[must_use]
    pub fn from_check(check: &UpdateCheck) -> Self {
        match check {
            UpdateCheck::RemoteIsEmpty => Self::NoReleases,
            UpdateCheck::NoUpdateAvailable => Self::UpToDate,
            UpdateCheck::UpdateAvailable(info) => Self::Available {
                version: info.TargetFullRelease.Version.clone(),
            },
        }
    }

    /// Returns the sentence shown to the user, in the language of `strings`.
    #[must_use]
    pub fn message(&self, strings: &Strings) -> String {
        match self {
            Self::NoReleases => strings.update_no_releases.to_owned(),
            Self::UpToDate => strings.update_up_to_date.to_owned(),
            Self::Available { version } => (strings.update_available)(version),
        }
    }
}

/// Outcome of [`install_update`] when nothing failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallOutcome {
    /// The update is downloaded and the updater waits for this process to
    /// exit.
    Waiting,
    /// There is no newer version any more, e.g. the release was withdrawn
    /// after the check that found it.
    NothingToInstall(UpdateStatus),
}

/// Asks GitHub Releases whether a newer version of MyGearPanel exists.
///
/// Blocks until GitHub answers, at most for [`ANSWER_LIMIT`].
///
/// # Errors
///
/// Returns a [`velopack::Error`] if the app was not installed with the
/// Velopack installer (e.g. a build started with `cargo run`), or if the
/// releases cannot be downloaded or read, also when GitHub does not answer in
/// time.
pub fn check_for_updates() -> Result<UpdateStatus, velopack::Error> {
    let check = update_manager()?.check_for_updates()?;
    Ok(UpdateStatus::from_check(&check))
}

/// Downloads the newest version of MyGearPanel and starts the updater, which
/// waits until this process exits, installs the version and starts it with
/// [`UPDATED_TO_ARGUMENT`].
///
/// Asks GitHub again first, so a release withdrawn since the last check is
/// not installed. Calls `on_progress` with the version and the percent
/// downloaded; the percent may go back when Velopack falls back from a delta
/// to the full package. Blocks until the download ends or stays silent for
/// [`ANSWER_LIMIT`]. The updater waits 60 seconds, so exit soon after
/// [`InstallOutcome::Waiting`].
///
/// # Errors
///
/// Returns a [`velopack::Error`] if the app was not installed with the
/// Velopack installer, if the release cannot be downloaded or is damaged, or
/// if the updater cannot be started.
pub fn install_update(
    mut on_progress: impl FnMut(&str, u8) + Send,
) -> Result<InstallOutcome, velopack::Error> {
    let manager = update_manager()?;
    let check = manager.check_for_updates()?;
    let UpdateCheck::UpdateAvailable(info) = &check else {
        let status = UpdateStatus::from_check(&check);
        return Ok(InstallOutcome::NothingToInstall(status));
    };
    let release = &info.TargetFullRelease;
    let version = release.Version.as_str();
    on_progress(version, 0);

    let (sender, receiver) = mpsc::channel();
    thread::scope(|scope| {
        // Ends when the download drops the sender.
        thread::Builder::new()
            .name("update-progress".to_owned())
            .spawn_scoped(scope, move || {
                for progress in receiver {
                    on_progress(version, percent(progress));
                }
            })?;
        manager.download_updates(info, Some(sender))
    })?;

    manager.wait_exit_then_apply_updates(release, false, true, [UPDATED_TO_ARGUMENT, version])?;
    Ok(InstallOutcome::Waiting)
}

/// Converts the progress Velopack reports into a percent, 0 to 100.
#[must_use]
pub fn percent(progress: i16) -> u8 {
    u8::try_from(progress.clamp(0, 100)).unwrap_or_default()
}

/// Returns the sentence shown to the user for `result`, in the language of
/// `strings`.
#[must_use]
pub fn status_text(result: &UpdateResult, strings: &Strings) -> String {
    match result {
        Ok(status) => status.message(strings),
        Err(reason) => (strings.update_failed)(reason),
    }
}

/// Returns whether `version` is a test version, such as "0.1.0-rc.1".
///
/// A hyphen marks it, but only before a `+`: the build metadata after the
/// `+` may have hyphens of its own. The release workflow uses the same rule
/// to mark a release as a pre-release.
#[must_use]
pub fn is_prerelease(version: &str) -> bool {
    version
        .split('+')
        .next()
        .is_some_and(|before_build| before_build.contains('-'))
}

/// Creates the Velopack manager that reads the releases of
/// [`REPOSITORY_URL`] and gives up on GitHub after [`ANSWER_LIMIT`].
///
/// Only a test version is offered pre-releases, so it updates to the next
/// test version and then to the final one. A normal version never sees them.
fn update_manager() -> Result<UpdateManager, velopack::Error> {
    let source = GithubSource::new(REPOSITORY_URL, None, is_prerelease(VERSION));
    UpdateManager::new(WatchedSource::new(source, ANSWER_LIMIT), None, None)
}

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;

    use super::*;

    #[test]
    fn update_status_from_empty_remote_is_no_releases() {
        let status = UpdateStatus::from_check(&UpdateCheck::RemoteIsEmpty);

        assert_eq!(status, UpdateStatus::NoReleases);
    }

    #[test]
    fn update_status_from_no_update_is_up_to_date() {
        let status = UpdateStatus::from_check(&UpdateCheck::NoUpdateAvailable);

        assert_eq!(status, UpdateStatus::UpToDate);
    }

    #[test]
    fn update_status_available_message_names_version() {
        let status = UpdateStatus::Available {
            version: "0.2.0".to_owned(),
        };

        let message = status.message(Language::English.strings());

        assert_eq!(message, "MyGearPanel 0.2.0 is available.");
    }

    #[test]
    fn status_text_with_error_explains_failure() {
        let error = velopack::Error::NotInstalled("no manifest".to_owned());
        let result = Err(error.to_string());

        let text = status_text(&result, Language::English.strings());

        assert!(
            text.starts_with("Could not check for updates: "),
            "text: {text}"
        );
        assert!(text.contains("no manifest"), "text: {text}");
    }

    #[test]
    fn status_text_follows_language() {
        let result = Ok(UpdateStatus::UpToDate);

        let text = status_text(&result, Language::Polish.strings());

        assert_eq!(text, Language::Polish.strings().update_up_to_date);
    }

    #[test]
    fn percent_outside_range_is_clamped() {
        let percents = [-5, 45, 130].map(percent);

        assert_eq!(percents, [0, 45, 100]);
    }

    #[test]
    fn version_with_hyphen_is_prerelease() {
        assert!(is_prerelease("0.1.0-rc.1"));
    }

    #[test]
    fn version_without_hyphen_is_not_prerelease() {
        assert!(!is_prerelease("0.1.0"));
    }

    #[test]
    fn version_with_hyphen_only_in_build_metadata_is_not_prerelease() {
        assert!(!is_prerelease("1.0.0+a-b"));
    }

    #[test]
    fn prerelease_version_with_build_metadata_is_prerelease() {
        assert!(is_prerelease("1.0.0-rc.1+a"));
    }

    #[test]
    fn repository_url_points_to_github() {
        assert!(REPOSITORY_URL.starts_with("https://github.com/"));
    }
}
