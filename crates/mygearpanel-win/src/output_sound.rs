//! The sound that the computer plays, for lights that follow the music.
//!
//! [`OutputSound`] passes on what the default output plays, never the sound of
//! a microphone. It costs next to nothing in silence: Windows reports new
//! sound, so no timer runs then.
//!
//! The sound of a user is private. It stays in memory, is overwritten by the
//! next block and never gets into a log or an error text; a [`SoundBlock`]
//! cannot be printed.

use std::slice;
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::E_FAIL;

use crate::Error;
use crate::output_sound::wasapi::DefaultOutput;
use crate::wake::WakeEvent;

mod wasapi;
#[expect(
    clippy::inline_always,
    reason = "`#[implement]` generates such functions"
)]
mod watcher;

/// How long sound gathers before the listener gets it: 20 blocks a second
/// instead of the 100 that Windows reports.
const GATHER: Duration = Duration::from_millis(50);

/// How long it gathers once the listener has been at rest for
/// [`SLOW_AFTER`]. Some programs keep playing silence, which Windows reports
/// like any other sound.
const GATHER_SLOWLY: Duration = Duration::from_millis(250);
const SLOW_AFTER: Duration = Duration::from_secs(2);

/// When an output that could not be opened, or was lost, is opened again, each
/// time after the one before. Tries that end by themselves: another program may
/// hold the output for hours.
const TRY_AGAIN_AFTER: [Duration; 3] = [
    Duration::from_millis(250),
    Duration::from_secs(1),
    Duration::from_secs(3),
];

/// How long a stream must have been open to get all tries back when it is lost.
/// One that keeps ending soon uses them up, also if it delivered sound.
const TRUSTED_AFTER: Duration = Duration::from_secs(5);

/// A short piece of the sound that the computer plays.
pub struct SoundBlock<'a> {
    /// One value per channel, then the next ones; full volume is -1.0 to 1.0.
    /// Empty when nothing has been played since the last block.
    pub samples: &'a [f32],
    /// Number of channels.
    pub channels: u16,
    /// Samples per second of each channel.
    pub sample_rate: u32,
}

/// What a listener needs after a [`SoundBlock`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// Something still moves: the next block comes soon, also without sound.
    Moving,
    /// Nothing moves: the next block comes when something is played.
    Resting,
}

/// Passes the sound of the default output to a listener until it drops.
///
/// It follows the user to another default output. An output that is lost or not
/// ready is tried again for a few seconds; then it waits for the next one, also
/// when a program has taken the output for itself.
///
/// Windows cannot tell when its audio service crashes. If that happens in
/// silence, no more sound comes until there is another default output or the
/// listening is started again.
pub struct OutputSound {
    closed: Arc<WakeEvent>,
    thread: Option<JoinHandle<()>>,
}

impl OutputSound {
    /// Starts to listen on a thread of its own, which calls `listener` with
    /// every block.
    ///
    /// Dropping the value waits until a running call of `listener` has
    /// returned, so `listener` must not wait for the thread that drops it.
    ///
    /// # Errors
    ///
    /// Returns the Windows error if the thread, its events or the list of
    /// outputs cannot be created. A missing output is no error.
    pub fn start(
        listener: impl FnMut(&SoundBlock<'_>) -> Activity + Send + 'static,
    ) -> Result<Self, Error> {
        Self::start_with(DefaultOutput::new, listener)
    }

    /// Starts to listen to the output that `connect` makes on the new thread.
    fn start_with<O: Output>(
        connect: impl FnOnce(Arc<WakeEvent>) -> Result<O, Error> + Send + 'static,
        listener: impl FnMut(&SoundBlock<'_>) -> Activity + Send + 'static,
    ) -> Result<Self, Error> {
        let closed = Arc::new(WakeEvent::new()?);
        let thread_closed = Arc::clone(&closed);
        let (started, result) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("output-sound".to_owned())
            .spawn(move || {
                let output = match connect(thread_closed) {
                    Ok(output) => output,
                    Err(err) => {
                        let _ = started.send(Err(err));
                        return;
                    }
                };
                let _ = started.send(Ok(()));
                pass_on(output, listener);
            })
            .map_err(thread_error)?;
        result.recv().map_err(thread_error)??;
        Ok(Self {
            closed,
            thread: Some(thread),
        })
    }
}

impl std::fmt::Debug for OutputSound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputSound").finish_non_exhaustive()
    }
}

impl Drop for OutputSound {
    fn drop(&mut self) {
        self.closed.set();
        if let Some(thread) = self.thread.take() {
            // Fails only if the listener panicked; there is nothing to undo.
            let _ = thread.join();
        }
    }
}

/// Why a wait of an [`Output`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Woke {
    /// The [`OutputSound`] drops.
    Closed,
    /// There is another default output.
    OutputChanged,
    /// Something is played, or the stream has ended.
    Sound,
    /// The time is over.
    TimedOut,
}

/// Number of channels and sample rate of a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Format {
    channels: u16,
    sample_rate: u32,
}

/// The default output; tests use one without a device.
trait Output {
    type Stream: Stream;

    /// Opens the default output, or returns `None` if there is none or it
    /// cannot be used now.
    fn open(&mut self) -> Option<Self::Stream>;

    /// Sleeps until something happens or `limit` is over (`None`: no limit).
    /// Only with `stream` new sound ends the wait.
    fn wait(&mut self, stream: Option<&Self::Stream>, limit: Option<Duration>) -> Woke;

    /// Returns the time now.
    fn now(&self) -> Instant;
}

/// The sound of an open output.
trait Stream {
    fn format(&self) -> Format;

    /// Adds everything played since the last call to `samples`.
    ///
    /// # Errors
    ///
    /// Fails when the stream has ended for good, as after unplugging the
    /// output.
    fn take(&mut self, samples: &mut Vec<f32>) -> Result<(), Error>;
}

/// The default output with its stream, which comes back after a loss.
///
/// While Windows switches the output, opening can fail for a moment. A few
/// tries follow then, [`TRY_AGAIN_AFTER`]. When they are used up, no timer runs
/// until Windows reports another output.
struct Connection<O: Output> {
    /// Before `output`, so it closes first.
    stream: Option<O::Stream>,
    /// When `stream` was opened.
    opened: Instant,
    output: O,
    /// The tries that are left, and how long it is until the next one.
    tries: slice::Iter<'static, Duration>,
    next_try: Option<Duration>,
}

impl<O: Output> Connection<O> {
    /// Opens `output`.
    fn new(output: O) -> Self {
        let mut connection = Self {
            stream: None,
            opened: output.now(),
            output,
            tries: TRY_AGAIN_AFTER.iter(),
            next_try: None,
        };
        connection.open();
        connection
    }

    /// Opens the output there is now, with all tries.
    fn follow(&mut self) {
        self.tries = TRY_AGAIN_AFTER.iter();
        self.open();
    }

    /// Opens the output and plans the next try if that fails.
    fn open(&mut self) {
        // Closed first, so there are never two streams.
        self.stream = None;
        self.next_try = None;
        self.stream = self.output.open();
        self.opened = self.output.now();
        if self.stream.is_none() {
            self.plan_try();
        }
    }

    fn plan_try(&mut self) {
        self.next_try = self.tries.next().copied();
    }

    /// Opens the output if a try is due.
    fn try_if_due(&mut self) {
        if self.next_try == Some(Duration::ZERO) {
            self.open();
        }
    }

    /// Sleeps until something is played or the next try is due.
    fn rest(&mut self) -> Woke {
        let woke = self.output.wait(self.stream.as_ref(), self.next_try);
        if woke == Woke::TimedOut {
            self.next_try = Some(Duration::ZERO);
        }
        woke
    }

    /// Sleeps for `time` while sound gathers.
    fn gather(&mut self, time: Duration) -> Woke {
        let woke = self.output.wait(None, Some(time));
        self.next_try = self.next_try.map(|left| left.saturating_sub(time));
        woke
    }

    /// Adds what has been played to `samples`. A lost stream is closed, and
    /// the next try is planned.
    fn take(&mut self, samples: &mut Vec<f32>) {
        let Some(stream) = &mut self.stream else {
            return;
        };
        if stream.take(samples).is_err() {
            self.stream = None;
            if self.output.now().duration_since(self.opened) >= TRUSTED_AFTER {
                self.tries = TRY_AGAIN_AFTER.iter();
            }
            self.plan_try();
        }
    }
}

/// Passes the sound of `output` to `listener` until it is closed.
fn pass_on<O: Output>(output: O, mut listener: impl FnMut(&SoundBlock<'_>) -> Activity) {
    let mut connection = Connection::new(output);
    let mut format = Format {
        channels: 1,
        sample_rate: 48_000,
    };
    let mut samples = Vec::new();
    let mut activity = Activity::Resting;
    let mut rested = Duration::ZERO;
    loop {
        // The sound may have ended while something still moves, so only a
        // listener at rest waits for new sound.
        if activity == Activity::Resting {
            match connection.rest() {
                Woke::Closed => return,
                Woke::OutputChanged => {
                    connection.follow();
                    continue;
                }
                Woke::TimedOut => {
                    connection.try_if_due();
                    continue;
                }
                Woke::Sound => {}
            }
        }
        let gather = if rested < SLOW_AFTER {
            GATHER
        } else {
            GATHER_SLOWLY
        };
        match connection.gather(gather) {
            Woke::Closed => return,
            Woke::OutputChanged => {
                connection.follow();
                continue;
            }
            Woke::Sound | Woke::TimedOut => {}
        }

        connection.try_if_due();
        if let Some(stream) = &connection.stream {
            format = stream.format();
        }
        samples.clear();
        connection.take(&mut samples);
        activity = listener(&SoundBlock {
            samples: &samples,
            channels: format.channels,
            sample_rate: format.sample_rate,
        });
        rested = match activity {
            Activity::Moving => Duration::ZERO,
            Activity::Resting => rested.saturating_add(gather),
        };
    }
}

/// Returns the error for a thread that could not be started.
fn thread_error(err: impl std::fmt::Display) -> Error {
    windows::core::Error::new(E_FAIL, format!("cannot start the sound thread: {err}")).into()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::wait_for_any;

    /// What the loop asked of a [`FakeOutput`].
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Call {
        Open,
        /// A wait without a limit that new sound can end.
        WaitForSound,
        /// A wait without a limit while no stream is open.
        WaitForOutput,
        /// A wait with a limit in milliseconds: sound gathers, or the next try
        /// is due.
        WaitUpTo(u64),
    }

    /// An output without a device. It answers the waits with `wakes` in turn
    /// and closes when none is left.
    struct FakeOutput {
        /// The streams that `open` finds: how often each can be read until it
        /// is lost.
        streams: VecDeque<Option<usize>>,
        wakes: VecDeque<Woke>,
        calls: Rc<RefCell<Vec<Call>>>,
        now: Instant,
        /// How long each wait for sound lasts.
        silence: Duration,
    }

    struct FakeStream {
        reads_left: usize,
    }

    impl Output for FakeOutput {
        type Stream = FakeStream;

        fn open(&mut self) -> Option<FakeStream> {
            self.calls.borrow_mut().push(Call::Open);
            let reads_left = self.streams.pop_front()??;
            Some(FakeStream { reads_left })
        }

        fn wait(&mut self, stream: Option<&FakeStream>, limit: Option<Duration>) -> Woke {
            let call = match (stream, limit) {
                (_, Some(limit)) => {
                    Call::WaitUpTo(limit.as_secs() * 1000 + u64::from(limit.subsec_millis()))
                }
                (Some(_), None) => Call::WaitForSound,
                (None, None) => Call::WaitForOutput,
            };
            self.calls.borrow_mut().push(call);
            self.now += limit.unwrap_or(self.silence);
            self.wakes.pop_front().unwrap_or(Woke::Closed)
        }

        fn now(&self) -> Instant {
            self.now
        }
    }

    impl Stream for FakeStream {
        fn format(&self) -> Format {
            Format {
                channels: 2,
                sample_rate: 44_100,
            }
        }

        fn take(&mut self, samples: &mut Vec<f32>) -> Result<(), Error> {
            if self.reads_left == 0 {
                return Err(windows::core::Error::from(E_FAIL).into());
            }
            self.reads_left -= 1;
            samples.extend([0.5, 0.5]);
            Ok(())
        }
    }

    /// Like [`run_with_silence`], with sound that never pauses.
    fn run(
        streams: &[Option<usize>],
        wakes: &[Woke],
        activities: &[Activity],
    ) -> (Vec<Call>, Vec<usize>) {
        run_with_silence(Duration::ZERO, streams, wakes, activities)
    }

    /// Runs the loop until `wakes` are used up. The listener answers with
    /// `activities` in turn, then it rests. Returns what the loop did and how
    /// many samples each block had.
    fn run_with_silence(
        silence: Duration,
        streams: &[Option<usize>],
        wakes: &[Woke],
        activities: &[Activity],
    ) -> (Vec<Call>, Vec<usize>) {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let output = FakeOutput {
            streams: streams.iter().copied().collect(),
            wakes: wakes.iter().copied().collect(),
            calls: Rc::clone(&calls),
            now: Instant::now(),
            silence,
        };
        let mut activities = activities.iter().copied();
        let mut blocks = Vec::new();

        pass_on(output, |block| {
            blocks.push(block.samples.len());
            activities.next().unwrap_or(Activity::Resting)
        });

        (calls.take(), blocks)
    }

    #[test]
    fn silence_waits_without_a_limit() {
        let (calls, blocks) = run(&[Some(9)], &[], &[]);

        assert_eq!(calls, [Call::Open, Call::WaitForSound]);
        assert_eq!(blocks, [] as [usize; 0]);
    }

    #[test]
    fn sound_gathers_before_the_listener_gets_it() {
        let (calls, blocks) = run(&[Some(9)], &[Woke::Sound, Woke::TimedOut], &[]);

        assert_eq!(
            calls,
            [
                Call::Open,
                Call::WaitForSound,
                Call::WaitUpTo(50),
                Call::WaitForSound
            ]
        );
        assert_eq!(blocks, [2]);
    }

    #[test]
    fn moving_listener_gets_blocks_when_the_sound_reports_nothing() {
        let (calls, blocks) = run(
            &[Some(9)],
            &[Woke::Sound, Woke::TimedOut, Woke::TimedOut, Woke::TimedOut],
            &[Activity::Moving, Activity::Moving, Activity::Resting],
        );

        assert_eq!(
            calls,
            [
                Call::Open,
                Call::WaitForSound,
                Call::WaitUpTo(50),
                Call::WaitUpTo(50),
                Call::WaitUpTo(50),
                Call::WaitForSound,
            ]
        );
        assert_eq!(blocks.len(), 3);
    }

    #[test]
    fn played_silence_is_taken_slowly_after_two_seconds() {
        let wakes = [Woke::Sound, Woke::TimedOut].repeat(43);
        let mut activities = [Activity::Resting; 42];
        activities[41] = Activity::Moving;

        let (calls, _) = run(&[Some(99)], &wakes, &activities);

        let gathered: Vec<u64> = calls
            .iter()
            .filter_map(|call| match call {
                Call::WaitUpTo(millis) => Some(*millis),
                _ => None,
            })
            .collect();
        assert_eq!(gathered[..40], [50; 40]);
        assert_eq!(gathered[40..43], [250, 250, 50]);
    }

    #[test]
    fn output_that_is_not_ready_is_tried_again() {
        let (calls, blocks) = run(
            &[None, None, Some(9)],
            &[Woke::TimedOut, Woke::TimedOut, Woke::Sound, Woke::TimedOut],
            &[],
        );

        assert_eq!(
            calls,
            [
                Call::Open,
                Call::WaitUpTo(250),
                Call::Open,
                Call::WaitUpTo(1000),
                Call::Open,
                Call::WaitForSound,
                Call::WaitUpTo(50),
                Call::WaitForSound,
            ]
        );
        assert_eq!(blocks, [2]);
    }

    #[test]
    fn tries_end_until_the_output_changes() {
        let mut wakes = [Woke::TimedOut; 4];
        wakes[3] = Woke::OutputChanged;

        let (calls, blocks) = run(&[], &wakes, &[]);

        assert_eq!(
            calls,
            [
                Call::Open,
                Call::WaitUpTo(250),
                Call::Open,
                Call::WaitUpTo(1000),
                Call::Open,
                Call::WaitUpTo(3000),
                Call::Open,
                Call::WaitForOutput,
                Call::Open,
                Call::WaitUpTo(250),
            ]
        );
        assert_eq!(blocks, [] as [usize; 0]);
    }

    #[test]
    fn every_loss_of_a_good_stream_is_recovered() {
        // A block, the loss and the next try, more often than there are tries.
        let turn = [
            Woke::Sound,
            Woke::TimedOut,
            Woke::Sound,
            Woke::TimedOut,
            Woke::TimedOut,
        ];

        let silence = Duration::from_secs(3);
        let (calls, blocks) = run_with_silence(silence, &[Some(1); 7], &turn.repeat(6), &[]);

        let opened = calls.iter().filter(|&&call| call == Call::Open).count();
        assert_eq!(opened, 7);
        assert_eq!(blocks, [2, 0].repeat(6));
        assert!(!calls.contains(&Call::WaitUpTo(1000)));
    }

    #[test]
    fn every_loss_in_silence_is_recovered() {
        let turn = [Woke::Sound, Woke::TimedOut, Woke::TimedOut];

        let (calls, _) = run_with_silence(TRUSTED_AFTER, &[Some(0); 7], &turn.repeat(6), &[]);

        let opened = calls.iter().filter(|&&call| call == Call::Open).count();
        assert_eq!(opened, 7);
        assert!(!calls.contains(&Call::WaitUpTo(1000)));
    }

    #[test]
    fn stream_that_dies_after_one_block_uses_up_the_tries() {
        let turn = [
            Woke::Sound,
            Woke::TimedOut,
            Woke::Sound,
            Woke::TimedOut,
            Woke::TimedOut,
        ];

        let (calls, _) = run(&[Some(1); 9], &turn.repeat(4)[..19], &[]);

        let opened = calls.iter().filter(|&&call| call == Call::Open).count();
        assert_eq!(opened, 4);
        assert_eq!(calls.last(), Some(&Call::WaitForOutput));
    }

    #[test]
    fn stream_that_is_always_lost_uses_up_the_tries() {
        let turn = [Woke::Sound, Woke::TimedOut, Woke::TimedOut];

        let (calls, _) = run(&[Some(0); 9], &turn.repeat(4)[..11], &[]);

        let opened = calls.iter().filter(|&&call| call == Call::Open).count();
        assert_eq!(opened, 4);
        assert_eq!(calls.last(), Some(&Call::WaitForOutput));
    }

    #[test]
    fn levels_fall_while_the_next_try_is_waited_for() {
        let mut wakes = [Woke::TimedOut; 8];
        wakes[0] = Woke::Sound;

        let (calls, blocks) = run(&[Some(1), Some(9)], &wakes, &[Activity::Moving; 7]);

        // Lost in the second turn; five turns of 50 ms later it is open again.
        assert_eq!(blocks, [2, 0, 0, 0, 0, 0, 2]);
        assert!(!calls.contains(&Call::WaitUpTo(250)));
    }

    #[test]
    fn close_while_waiting_for_a_try_ends_at_once() {
        let (calls, blocks) = run(&[None, Some(9)], &[Woke::Closed], &[]);

        assert_eq!(calls, [Call::Open, Call::WaitUpTo(250)]);
        assert_eq!(blocks, [] as [usize; 0]);
    }

    #[test]
    fn close_while_sound_gathers_ends_without_a_block() {
        let (_, blocks) = run(&[Some(9)], &[Woke::Sound, Woke::Closed], &[]);

        assert_eq!(blocks, [] as [usize; 0]);
    }

    /// An output that is silent until the real event closes it.
    struct SilentOutput {
        closed: Arc<WakeEvent>,
        ended: Arc<AtomicBool>,
    }

    impl Output for SilentOutput {
        type Stream = FakeStream;

        fn open(&mut self) -> Option<FakeStream> {
            None
        }

        fn wait(&mut self, _: Option<&FakeStream>, limit: Option<Duration>) -> Woke {
            match wait_for_any(&[self.closed.handle()], limit).unwrap() {
                Some(_) => Woke::Closed,
                None => Woke::TimedOut,
            }
        }

        fn now(&self) -> Instant {
            Instant::now()
        }
    }

    impl Drop for SilentOutput {
        fn drop(&mut self) {
            self.ended.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn drop_ends_the_waiting_thread() {
        let ended = Arc::new(AtomicBool::new(false));
        let thread_ended = Arc::clone(&ended);
        let sound = OutputSound::start_with(
            |closed| {
                Ok(SilentOutput {
                    closed,
                    ended: thread_ended,
                })
            },
            |_| Activity::Resting,
        )
        .unwrap();
        assert!(!ended.load(Ordering::SeqCst));

        drop(sound);

        assert!(ended.load(Ordering::SeqCst));
    }

    #[test]
    fn start_reports_what_the_thread_could_not_create() {
        let result = OutputSound::start_with(
            |_| Err::<SilentOutput, _>(windows::core::Error::from(E_FAIL).into()),
            |_| Activity::Resting,
        );

        assert!(matches!(result, Err(Error::Windows(err)) if err.code() == E_FAIL));
    }
}
