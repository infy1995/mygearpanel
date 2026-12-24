//! An update source that stops waiting when its connection goes silent.
//!
//! Velopack's own sources wait for the network without a limit. A
//! [`WatchedSource`] runs every call of another source on a thread of its
//! own and gives up when nothing has happened for a while. Nothing can end
//! the thread it leaves behind: that one sleeps until the connection breaks
//! or the app exits, so it holds nothing the caller waits for and writes to a
//! file nobody else uses.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use velopack::bundle::Manifest;
use velopack::sources::UpdateSource;
use velopack::{Error, VelopackAsset, VelopackAssetFeed};

/// Number of looks at a running download within the limit.
const LOOKS_PER_LIMIT: u32 = 100;

/// Number of looks that find nothing before a download can fail, however long
/// each of them took.
const MIN_SILENT_LOOKS: u32 = 10;

/// Number of downloads started by this process; it names their files.
///
/// Shared by all sources, because every try creates a new one.
static ATTEMPTS: AtomicU64 = AtomicU64::new(0);

/// Update source that fails when the source it wraps stays silent.
#[derive(Debug)]
pub struct WatchedSource<S> {
    source: Arc<S>,
    limit: Duration,
}

impl<S> WatchedSource<S> {
    /// Wraps `source`; a call fails after `limit` without a sign of life.
    #[must_use]
    pub fn new(source: S, limit: Duration) -> Self {
        Self {
            source: Arc::new(source),
            limit,
        }
    }
}

impl<S: UpdateSource + 'static> WatchedSource<S> {
    /// Downloads `asset` to `attempt_file` on a thread of its own and waits
    /// as long as it moves.
    fn watch_download(
        &self,
        asset: &VelopackAsset,
        attempt_file: &Path,
        progress: Option<&Sender<i16>>,
    ) -> Result<(), Error> {
        let (result_sender, result_receiver) = mpsc::channel();
        // The thread never gets the caller's sender: the caller may wait
        // until all of them are gone, and an abandoned thread keeps its own.
        let (progress_sender, progress_receiver) = mpsc::channel();
        let source = Arc::clone(&self.source);
        let thread_asset = asset.clone();
        let thread_file = attempt_file.to_owned();
        thread::Builder::new()
            .name("update-download".to_owned())
            .spawn(move || {
                let result = source.download_release_entry(
                    &thread_asset,
                    &thread_file,
                    Some(progress_sender),
                );
                // Nobody waits any more: the file is of no use.
                if result_sender.send(result).is_err() {
                    let _ = fs::remove_file(&thread_file);
                }
            })?;

        let mut length = file_length(attempt_file);
        let mut silence = Duration::ZERO;
        let mut last_look = Instant::now();
        loop {
            let outcome = result_receiver.recv_timeout(self.limit / LOOKS_PER_LIMIT);
            silence += counted_silence(last_look.elapsed(), self.limit);
            last_look = Instant::now();
            let mut moved = false;
            for percent in progress_receiver.try_iter() {
                moved = true;
                if let Some(progress) = progress {
                    // Fails only if the caller does not listen any more.
                    let _ = progress.send(percent);
                }
            }
            match outcome {
                Ok(result) => return result,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(Error::Other("the download stopped unexpectedly".to_owned()));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            // Any change counts, not only growth: a file left behind by an
            // earlier process is emptied first.
            let new_length = file_length(attempt_file);
            if new_length != length {
                length = new_length;
                moved = true;
            }
            if moved {
                silence = Duration::ZERO;
                last_look = Instant::now();
            }
            if silence >= self.limit {
                let seconds = self.limit.as_secs();
                return Err(Error::Other(format!("no data for {seconds} seconds")));
            }
        }
    }
}

impl<S: UpdateSource + 'static> UpdateSource for WatchedSource<S> {
    fn get_release_feed(
        &self,
        channel: &str,
        app: &Manifest,
        staged_user_id: &str,
    ) -> Result<VelopackAssetFeed, Error> {
        let (sender, receiver) = mpsc::channel();
        let source = Arc::clone(&self.source);
        let channel = channel.to_owned();
        let app = app.clone();
        let staged_user_id = staged_user_id.to_owned();
        thread::Builder::new()
            .name("update-feed".to_owned())
            .spawn(move || {
                // Fails only if the caller gave up meanwhile.
                let _ = sender.send(source.get_release_feed(&channel, &app, &staged_user_id));
            })?;

        receiver.recv_timeout(self.limit).unwrap_or_else(|error| {
            Err(Error::Other(match error {
                RecvTimeoutError::Timeout => {
                    format!("no answer for {} seconds", self.limit.as_secs())
                }
                RecvTimeoutError::Disconnected => "the check stopped unexpectedly".to_owned(),
            }))
        })
    }

    fn download_release_entry(
        &self,
        asset: &VelopackAsset,
        local_file: &Path,
        progress_sender: Option<Sender<i16>>,
    ) -> Result<(), Error> {
        let attempt_file = attempt_file(local_file);
        let result = self
            .watch_download(asset, &attempt_file, progress_sender.as_ref())
            .and_then(|()| Ok(fs::rename(&attempt_file, local_file)?));
        if result.is_err() {
            // Velopack removes what stays behind at the next download.
            let _ = fs::remove_file(&attempt_file);
        }
        result
    }
}

/// Returns a path next to `local_file` that no other download of this process
/// uses.
///
/// It ends in `.partial`, like the files Velopack cleans up.
fn attempt_file(local_file: &Path) -> PathBuf {
    let attempt = ATTEMPTS.fetch_add(1, Ordering::Relaxed);
    local_file.with_extension(format!("{attempt}.partial"))
}

/// Returns how much of the time since the last look counts as silence.
///
/// The computer may have slept in between. That time says nothing about the
/// connection, so one look adds only a part of `limit` and the download gets
/// the chance to go on.
fn counted_silence(since_last_look: Duration, limit: Duration) -> Duration {
    since_last_look.min(limit / MIN_SILENT_LOOKS)
}

/// Returns the length of the file at `path`, `None` if there is none yet.
fn file_length(path: &Path) -> Option<u64> {
    fs::metadata(path).ok().map(|metadata| metadata.len())
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::Mutex;
    use std::sync::mpsc::Receiver;

    use super::*;

    /// Limit of the tests that wait until it has passed.
    const SHORT_LIMIT: Duration = Duration::from_millis(50);

    /// Limit of the slow download, far above the pause between its bytes.
    const MOVING_LIMIT: Duration = Duration::from_millis(200);

    /// Limit of the tests that must not reach it, even on a busy computer.
    const UNREACHED_LIMIT: Duration = Duration::from_secs(10);

    /// Source whose release list comes from a closure.
    struct FakeFeed<F>(F);

    impl<F> UpdateSource for FakeFeed<F>
    where
        F: Fn() -> Result<VelopackAssetFeed, Error> + Send + Sync,
    {
        fn get_release_feed(
            &self,
            _channel: &str,
            _app: &Manifest,
            _staged_user_id: &str,
        ) -> Result<VelopackAssetFeed, Error> {
            (self.0)()
        }

        fn download_release_entry(
            &self,
            _asset: &VelopackAsset,
            _local_file: &Path,
            _progress_sender: Option<Sender<i16>>,
        ) -> Result<(), Error> {
            Err(Error::NotSupported("download".to_owned()))
        }
    }

    /// Source whose download is a closure that gets the file and the sender.
    struct FakeDownload<F>(F);

    impl<F> UpdateSource for FakeDownload<F>
    where
        F: Fn(&Path, Option<Sender<i16>>) -> Result<(), Error> + Send + Sync,
    {
        fn get_release_feed(
            &self,
            _channel: &str,
            _app: &Manifest,
            _staged_user_id: &str,
        ) -> Result<VelopackAssetFeed, Error> {
            Err(Error::NotSupported("feed".to_owned()))
        }

        fn download_release_entry(
            &self,
            _asset: &VelopackAsset,
            local_file: &Path,
            progress_sender: Option<Sender<i16>>,
        ) -> Result<(), Error> {
            (self.0)(local_file, progress_sender)
        }
    }

    /// A silent connection: blocks until the test drops the sender.
    struct Silence(Mutex<Receiver<()>>);

    impl Silence {
        fn new() -> (Sender<()>, Self) {
            let (release, receiver) = mpsc::channel();
            (release, Self(Mutex::new(receiver)))
        }

        fn wait(&self) {
            let _ = self.0.lock().unwrap().recv();
        }
    }

    /// A fresh folder under the system temp folder; removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("mygearpanel-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn package(&self) -> PathBuf {
            self.0.join("MyGearPanel-0.2.0-full.partial")
        }

        fn file_count(&self) -> usize {
            fs::read_dir(&self.0).unwrap().count()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn feed_of<S: UpdateSource + 'static>(
        source: &WatchedSource<S>,
    ) -> Result<VelopackAssetFeed, Error> {
        source.get_release_feed("win", &Manifest::default(), "")
    }

    fn download<S: UpdateSource + 'static>(
        source: &WatchedSource<S>,
        file: &Path,
        progress: Option<Sender<i16>>,
    ) -> Result<(), Error> {
        source.download_release_entry(&VelopackAsset::default(), file, progress)
    }

    /// Downloads byte by byte for twice [`MOVING_LIMIT`], without progress
    /// messages.
    ///
    /// Returns the result and the longest pause between two bytes.
    fn download_slowly(file: &Path) -> (Result<(), Error>, Duration) {
        let (pause_sender, pause) = mpsc::channel();
        let start = Instant::now();
        let source = WatchedSource::new(
            FakeDownload(move |path: &Path, _progress: Option<Sender<i16>>| {
                let mut file = fs::File::create(path)?;
                let mut longest_pause = Duration::ZERO;
                let mut last_write = start;
                while start.elapsed() < MOVING_LIMIT * 2 {
                    let before_write = Instant::now();
                    file.write_all(b"x")?;
                    longest_pause = longest_pause.max(last_write.elapsed());
                    last_write = before_write;
                    thread::sleep(Duration::from_millis(5));
                }
                pause_sender
                    .send(longest_pause.max(last_write.elapsed()))
                    .unwrap();
                Ok(())
            }),
            MOVING_LIMIT,
        );

        let result = download(&source, file, None);
        // Only the thread holds the sender now, so a thread that failed ends
        // the wait.
        drop(source);
        let longest_pause = pause.recv().expect("the slow source cannot write");
        (result, longest_pause)
    }

    #[test]
    fn watched_feed_returns_the_answer_of_the_source() {
        let source = WatchedSource::new(
            FakeFeed(|| {
                let asset = VelopackAsset {
                    Version: "0.2.0".to_owned(),
                    ..VelopackAsset::default()
                };
                Ok(VelopackAssetFeed {
                    Assets: vec![asset],
                })
            }),
            UNREACHED_LIMIT,
        );

        let feed = feed_of(&source).unwrap();

        assert_eq!(feed.Assets.len(), 1);
        assert_eq!(feed.Assets[0].Version, "0.2.0");
    }

    #[test]
    fn watched_feed_without_answer_fails_after_the_limit() {
        let (_release, silence) = Silence::new();
        let source = WatchedSource::new(
            FakeFeed(move || {
                silence.wait();
                Ok(VelopackAssetFeed::default())
            }),
            SHORT_LIMIT,
        );
        let start = Instant::now();

        let error = feed_of(&source).err().unwrap();

        assert_eq!(error.to_string(), "no answer for 0 seconds");
        assert!(start.elapsed() >= SHORT_LIMIT);
    }

    #[test]
    fn watched_download_writes_the_file_and_forwards_progress() {
        let folder = TempDir::new("watched-progress");
        let source = WatchedSource::new(
            FakeDownload(|file: &Path, progress: Option<Sender<i16>>| {
                let progress = progress.unwrap();
                progress.send(50).unwrap();
                fs::write(file, "package")?;
                progress.send(100).unwrap();
                Ok(())
            }),
            UNREACHED_LIMIT,
        );
        let (sender, receiver) = mpsc::channel();

        download(&source, &folder.package(), Some(sender)).unwrap();

        assert_eq!(fs::read_to_string(folder.package()).unwrap(), "package");
        assert_eq!(folder.file_count(), 1);
        assert_eq!(receiver.iter().collect::<Vec<_>>(), [50, 100]);
    }

    #[test]
    fn watched_download_without_data_fails_after_the_limit() {
        let folder = TempDir::new("watched-silent");
        let (release, silence) = Silence::new();
        let (written_sender, written) = mpsc::channel();
        let source = WatchedSource::new(
            FakeDownload(move |file: &Path, _progress: Option<Sender<i16>>| {
                fs::write(file, "half")?;
                written_sender.send(()).unwrap();
                silence.wait();
                Ok(())
            }),
            SHORT_LIMIT,
        );
        let start = Instant::now();

        let error = download(&source, &folder.package(), None).unwrap_err();
        let duration = start.elapsed();
        written.recv().unwrap();
        drop(release);
        drop(source);
        // The thread drops the last sender when it ends.
        written.recv().unwrap_err();

        assert_eq!(error.to_string(), "no data for 0 seconds");
        assert!(duration >= SHORT_LIMIT);
        assert_eq!(folder.file_count(), 0);
    }

    #[test]
    fn counted_silence_after_a_sleep_is_capped() {
        let limit = Duration::from_secs(30);

        let counted = [Duration::from_millis(300), Duration::from_secs(3600)]
            .map(|since_last_look| counted_silence(since_last_look, limit));

        assert_eq!(
            counted,
            [Duration::from_millis(300), Duration::from_secs(3)]
        );
    }

    #[test]
    fn watched_download_that_is_slow_but_moving_goes_on() {
        let folder = TempDir::new("watched-slow");

        // A busy computer can hold up the writing thread for longer than the
        // limit. That is real silence, so such a run proves nothing.
        let (result, duration) = loop {
            let start = Instant::now();
            let (result, longest_pause) = download_slowly(&folder.package());
            if result.is_ok() || longest_pause < MOVING_LIMIT {
                break (result, start.elapsed());
            }
        };

        result.unwrap();
        assert!(duration > MOVING_LIMIT);
        assert!(folder.package().exists());
    }

    #[test]
    fn watched_download_error_of_the_source_is_reported() {
        let folder = TempDir::new("watched-error");
        let source = WatchedSource::new(
            FakeDownload(|file: &Path, _progress: Option<Sender<i16>>| {
                fs::write(file, "half")?;
                Err(Error::Other("connection reset".to_owned()))
            }),
            UNREACHED_LIMIT,
        );

        let error = download(&source, &folder.package(), None).unwrap_err();

        assert_eq!(error.to_string(), "connection reset");
        assert_eq!(folder.file_count(), 0);
    }

    #[test]
    fn watched_download_after_giving_up_releases_the_progress_sender() {
        let folder = TempDir::new("watched-sender");
        let (release, silence) = Silence::new();
        let source = WatchedSource::new(
            FakeDownload(move |_file: &Path, progress: Option<Sender<i16>>| {
                silence.wait();
                drop(progress);
                Ok(())
            }),
            SHORT_LIMIT,
        );
        let (sender, receiver) = mpsc::channel();

        download(&source, &folder.package(), Some(sender)).unwrap_err();

        // The source still blocks; `release` is dropped after this check.
        assert_eq!(receiver.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        drop(release);
    }

    #[test]
    fn watched_download_can_be_tried_again_while_the_first_still_blocks() {
        let folder = TempDir::new("watched-again");
        let (release, silence) = Silence::new();
        let (written_sender, written) = mpsc::channel();
        let first = WatchedSource::new(
            FakeDownload(move |file: &Path, _progress: Option<Sender<i16>>| {
                silence.wait();
                let result = fs::write(file, "first");
                written_sender.send(()).unwrap();
                Ok(result?)
            }),
            SHORT_LIMIT,
        );
        // The first source wakes up and writes while the second one works.
        let written = Mutex::new(written);
        let second = WatchedSource::new(
            FakeDownload(move |file: &Path, _progress: Option<Sender<i16>>| {
                fs::write(file, "second")?;
                release.send(()).unwrap();
                written.lock().unwrap().recv().unwrap();
                Ok(())
            }),
            UNREACHED_LIMIT,
        );

        download(&first, &folder.package(), None).unwrap_err();
        download(&second, &folder.package(), None).unwrap();

        assert_eq!(fs::read_to_string(folder.package()).unwrap(), "second");
    }
}
