//! Waking the device worker when the UI sends a command.
//!
//! The worker sleeps until a device report, a command or its next
//! deadline. A [`CommandSender`] sends a [`Command`] and then sets the
//! [`Wake`] the worker sleeps on; dropping it sets the wake too, so a
//! worker with nothing due notices that its last sender is gone (the app
//! closes, or the UI thread stopped early) and stops.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SendError, Sender};
use std::time::Duration;

use mygearpanel_core::WaitHandle;

use crate::devices::{Command, WaitOutcome};

/// What the device worker sleeps on besides its devices; set by a
/// [`CommandSender`].
#[derive(Debug)]
pub struct Wake {
    #[cfg(windows)]
    event: mygearpanel_win::WakeEvent,
    /// Whether a refused wait was reported; it is reported once.
    #[cfg(windows)]
    refused: std::sync::atomic::AtomicBool,
    /// Set and not seen yet.
    #[cfg(not(windows))]
    set: std::sync::Mutex<bool>,
    #[cfg(not(windows))]
    changed: std::sync::Condvar,
}

impl Wake {
    /// Creates a wake that is not set.
    ///
    /// # Errors
    ///
    /// Returns the error if Windows cannot create the event.
    #[cfg(windows)]
    pub fn new() -> io::Result<Self> {
        let event = mygearpanel_win::WakeEvent::new().map_err(io::Error::other)?;
        Ok(Self {
            event,
            refused: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Creates a wake that is not set.
    ///
    /// # Errors
    ///
    /// Never; Windows can fail to create its event.
    #[cfg(not(windows))]
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            set: std::sync::Mutex::new(false),
            changed: std::sync::Condvar::new(),
        })
    }

    /// Wakes the thread sleeping in [`Wake::wait`], or makes its next wait
    /// return at once.
    pub fn set(&self) {
        #[cfg(windows)]
        self.event.set();
        #[cfg(not(windows))]
        {
            *self
                .set
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
            self.changed.notify_all();
        }
    }

    /// Sleeps until one of `handles` is signalled, the wake is set or
    /// `timeout` has passed (`None`: no limit).
    ///
    /// A wait Windows refuses (more than 64 handles with the wake: 63
    /// device handles, 62 while G HUB is watched) sleeps a short
    /// while and reports a timeout, so the worker still turns; the first
    /// refusal is written to stderr.
    #[cfg(windows)]
    #[must_use]
    pub fn wait(&self, handles: &[WaitHandle], timeout: Option<Duration>) -> WaitOutcome {
        /// How long a refused wait sleeps instead.
        const FALLBACK: Duration = Duration::from_millis(100);

        let mut all = handles.to_vec();
        all.push(self.event.handle());
        match mygearpanel_win::wait_for_any(&all, timeout) {
            Ok(Some(index)) if index < handles.len() => WaitOutcome::Handle(index),
            Ok(Some(_)) => WaitOutcome::Command,
            Ok(None) => WaitOutcome::Timeout,
            Err(error) => {
                if !self
                    .refused
                    .swap(true, std::sync::atomic::Ordering::Relaxed)
                {
                    eprintln!("mygearpanel: cannot wait for the devices: {error}");
                }
                std::thread::sleep(timeout.map_or(FALLBACK, |timeout| timeout.min(FALLBACK)));
                WaitOutcome::Timeout
            }
        }
    }

    /// Sleeps until the wake is set or `timeout` has passed (`None`: no
    /// limit). There are no device handles outside Windows.
    #[cfg(not(windows))]
    #[must_use]
    pub fn wait(&self, _handles: &[WaitHandle], timeout: Option<Duration>) -> WaitOutcome {
        use std::sync::PoisonError;

        let set = self.set.lock().unwrap_or_else(PoisonError::into_inner);
        let mut set = match timeout {
            Some(timeout) => {
                self.changed
                    .wait_timeout_while(set, timeout, |set| !*set)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
            None => self
                .changed
                .wait_while(set, |set| !*set)
                .unwrap_or_else(PoisonError::into_inner),
        };
        if std::mem::take(&mut *set) {
            WaitOutcome::Command
        } else {
            WaitOutcome::Timeout
        }
    }
}

/// The UI's end of the command channel: sends a [`Command`] and wakes the
/// device worker.
#[derive(Debug)]
pub struct CommandSender {
    /// `None` only while dropping: the channel closes before the wake is
    /// set, so the woken worker sees it closed.
    sender: Option<Sender<Command>>,
    wake: Arc<Wake>,
}

impl CommandSender {
    /// Sends `command` and wakes the worker.
    ///
    /// # Errors
    ///
    /// Returns the command if the worker is gone.
    #[expect(
        clippy::result_large_err,
        reason = "the caller gets its command back, only once the worker is gone"
    )]
    pub fn send(&self, command: Command) -> Result<(), SendError<Command>> {
        let result = match self.sender.as_ref() {
            Some(sender) => sender.send(command),
            None => Err(SendError(command)),
        };
        self.wake.set();
        result
    }
}

impl Drop for CommandSender {
    fn drop(&mut self) {
        drop(self.sender.take());
        self.wake.set();
    }
}

/// The device worker's end of the command channel.
#[derive(Debug)]
pub struct CommandInbox {
    /// The commands.
    pub receiver: Receiver<Command>,
    /// Set after every command and when the last sender is gone.
    pub wake: Arc<Wake>,
}

/// Creates the command channel: the UI's sender and the worker's end.
///
/// # Errors
///
/// Returns the error if Windows cannot create the wake event.
pub fn channel() -> io::Result<(CommandSender, CommandInbox)> {
    let wake = Arc::new(Wake::new()?);
    let (sender, receiver) = mpsc::channel();
    let sender = CommandSender {
        sender: Some(sender),
        wake: Arc::clone(&wake),
    };
    Ok((sender, CommandInbox { receiver, wake }))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::TryRecvError;

    use mygearpanel_core::{Dpi, Setting};

    use super::*;
    use crate::settings_store::DeviceKey;

    fn command() -> Command {
        Command::Apply(
            DeviceKey::new(0x046D, 0x40A9),
            Setting::Dpi(Dpi::new(1600).unwrap()),
        )
    }

    #[test]
    fn send_wakes_the_worker_once() {
        let (sender, CommandInbox { receiver, wake }) = channel().unwrap();

        sender.send(command()).unwrap();

        assert_eq!(wake.wait(&[], None), WaitOutcome::Command);
        assert_eq!(receiver.try_recv(), Ok(command()));
        assert_eq!(wake.wait(&[], Some(Duration::ZERO)), WaitOutcome::Timeout);
    }

    #[test]
    fn dropped_sender_wakes_the_worker_with_the_channel_closed() {
        let (sender, CommandInbox { receiver, wake }) = channel().unwrap();
        let worker = std::thread::spawn(move || {
            let outcome = wake.wait(&[], None);
            (outcome, receiver.try_recv())
        });

        drop(sender);

        let (outcome, closed) = worker.join().unwrap();
        assert_eq!(outcome, WaitOutcome::Command);
        assert_eq!(closed, Err(TryRecvError::Disconnected));
    }

    #[test]
    fn send_after_the_worker_stopped_fails() {
        let (sender, inbox) = channel().unwrap();
        drop(inbox);

        assert!(sender.send(command()).is_err());
    }
}
