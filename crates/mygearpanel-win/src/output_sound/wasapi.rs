//! The default output of Windows, read back through WASAPI ("loopback").

use std::ptr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::E_POINTER;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_BUFDURATION_PERIOD_NOT_EQUAL,
    AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_UNSUPPORTED_FORMAT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient,
    IAudioClient, IAudioSessionControl, IAudioSessionEvents, IMMDevice, IMMDeviceEnumerator,
    IMMNotificationClient, MMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eConsole,
    eRender,
};
use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};

use super::watcher::{StreamSignals, output_watcher, session_watcher};
use super::{Format, Output, Stream, Woke};
use crate::Error;
use crate::screenshot::ComApartment;
use crate::wake::{WakeEvent, wait_for_any};

/// The buffer asked for, in units of 100 ns: half a second, twice the longest
/// time that sound gathers.
///
/// Microsoft's documentation of `IAudioClient::Initialize` asks for 0 with
/// events in shared mode. That gives the smallest buffer the engine needs
/// (22 ms on a test computer), for a reader that comes with every event, while
/// the same page makes the reader responsible for a buffer that lasts from one
/// of its turns to the next. This one comes every fifth event or later, so it
/// asks for more and falls back to 0 where Windows insists.
const BUFFER: i64 = 5_000_000;

/// The default output and the events that a wait on it ends with.
pub(super) struct DefaultOutput {
    closed: Arc<WakeEvent>,
    changed: Arc<WakeEvent>,
    devices: IMMDeviceEnumerator,
    watcher: IMMNotificationClient,
    /// Last, so it drops after the COM objects.
    _com: ComApartment,
}

impl DefaultOutput {
    /// Connects this thread to the list of outputs; `closed` ends its waits.
    pub(super) fn new(closed: Arc<WakeEvent>) -> Result<Self, Error> {
        let com = ComApartment::enter_multithreaded()?;
        let changed = Arc::new(WakeEvent::new()?);
        // SAFETY: COM is initialised on this thread; plain creation of an
        // in-process object.
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?;
        let watcher = output_watcher(Arc::clone(&changed));
        // SAFETY: both are live COM objects; `drop` unregisters the watcher.
        unsafe { devices.RegisterEndpointNotificationCallback(&watcher) }?;
        Ok(Self {
            closed,
            changed,
            devices,
            watcher,
            _com: com,
        })
    }

    /// Opens the default output with the buffer that suits it.
    fn open_stream(&self) -> Result<LoopbackStream, Error> {
        // `eRender`: an output. A microphone would be `eCapture`.
        // SAFETY: plain call on a live COM object.
        let device = unsafe { self.devices.GetDefaultAudioEndpoint(eRender, eConsole) }?;
        match LoopbackStream::open(&device, BUFFER) {
            Err(Error::Windows(err)) if err.code() == AUDCLNT_E_BUFDURATION_PERIOD_NOT_EQUAL => {
                LoopbackStream::open(&device, 0)
            }
            result => result,
        }
    }
}

impl Output for DefaultOutput {
    type Stream = LoopbackStream;

    fn open(&mut self) -> Option<LoopbackStream> {
        self.open_stream().ok()
    }

    fn wait(&mut self, stream: Option<&LoopbackStream>, limit: Option<Duration>) -> Woke {
        let mut handles = vec![self.closed.handle(), self.changed.handle()];
        handles.extend(stream.map(|stream| stream.signals.sound.handle()));
        match wait_for_any(&handles, limit) {
            Ok(None) => Woke::TimedOut,
            Ok(Some(1)) => Woke::OutputChanged,
            Ok(Some(2)) => Woke::Sound,
            // A wait that fails would fail again at once, so it is the end.
            Ok(Some(_)) | Err(_) => Woke::Closed,
        }
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

impl Drop for DefaultOutput {
    fn drop(&mut self) {
        // SAFETY: registered in `new` with the same objects. If it fails,
        // Windows keeps its own reference to the watcher.
        let _ = unsafe {
            self.devices
                .UnregisterEndpointNotificationCallback(&self.watcher)
        };
    }
}

/// The running copy of what one output plays.
pub(super) struct LoopbackStream {
    _session: SessionWatch,
    client: IAudioClient,
    capture: IAudioCaptureClient,
    /// After `client`, for which Windows sets the event in it.
    signals: Arc<StreamSignals>,
    format: Format,
}

impl LoopbackStream {
    /// Starts to copy what `device` plays into a buffer of `buffer` × 100 ns.
    fn open(device: &IMMDevice, buffer: i64) -> Result<Self, Error> {
        let signals = Arc::new(StreamSignals::new()?);
        // SAFETY: plain call on a live COM object; the result is typed.
        let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }?;
        let mix = MixFormat::of(&client)?;
        let format = mix.format()?;
        // SAFETY: `mix` holds a valid format of this client during the call.
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                buffer,
                0,
                mix.0,
                None,
            )
        }?;
        // SAFETY: the event stays open longer than `client`: it is declared
        // after it in the struct, and before it in this function.
        unsafe { client.SetEventHandle(signals.sound.raw()) }?;
        // SAFETY: plain call on the initialised client; the result is typed.
        let capture: IAudioCaptureClient = unsafe { client.GetService() }?;
        let session = SessionWatch::start(&client, Arc::clone(&signals))?;
        // SAFETY: plain call; the client is initialised and has its event.
        unsafe { client.Start() }?;
        Ok(Self {
            _session: session,
            client,
            capture,
            signals,
            format,
        })
    }
}

impl Stream for LoopbackStream {
    fn format(&self) -> Format {
        self.format
    }

    fn take(&mut self, samples: &mut Vec<f32>) -> Result<(), Error> {
        if self.signals.has_ended() {
            return Err(windows::core::Error::from(AUDCLNT_E_DEVICE_INVALIDATED).into());
        }
        loop {
            // SAFETY: plain call on a live COM object.
            if unsafe { self.capture.GetNextPacketSize() }? == 0 {
                return Ok(());
            }
            let (mut data, mut frames, mut flags) = (ptr::null_mut(), 0, 0);
            // SAFETY: the three places are live locals; ReleaseBuffer below
            // gives the packet back.
            unsafe {
                self.capture
                    .GetBuffer(&raw mut data, &raw mut frames, &raw mut flags, None, None)
            }?;
            if frames == 0 {
                return Ok(());
            }
            let count = frames as usize * usize::from(self.format.channels);
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0.cast_unsigned() != 0 || data.is_null() {
                samples.resize(samples.len() + count, 0.0);
            } else {
                // SAFETY: until ReleaseBuffer `data` points to `frames` frames
                // of the mix format, which `MixFormat::format` found to be one
                // f32 for each channel.
                let bytes = unsafe { std::slice::from_raw_parts(data, count * size_of::<f32>()) };
                let (values, _) = bytes.as_chunks();
                samples.extend(values.iter().copied().map(f32::from_ne_bytes));
            }
            // SAFETY: gives back the whole packet; `data` is not used after it.
            unsafe { self.capture.ReleaseBuffer(frames) }?;
        }
    }
}

impl Drop for LoopbackStream {
    fn drop(&mut self) {
        // SAFETY: plain call on the initialised client. It fails when the
        // output is gone, and then there is nothing to stop.
        let _ = unsafe { self.client.Stop() };
    }
}

/// The registration for the end of a stream, cancelled when it drops.
struct SessionWatch {
    control: IAudioSessionControl,
    watcher: IAudioSessionEvents,
}

impl SessionWatch {
    /// Starts to note in `signals` when Windows ends the stream of `client`.
    fn start(client: &IAudioClient, signals: Arc<StreamSignals>) -> Result<Self, Error> {
        // SAFETY: plain call on the initialised client; the result is typed.
        let control: IAudioSessionControl = unsafe { client.GetService() }?;
        let watcher = session_watcher(signals);
        // SAFETY: both are live COM objects; `drop` unregisters the watcher
        // while it still holds both, as Windows asks for.
        unsafe { control.RegisterAudioSessionNotification(&watcher) }?;
        Ok(Self { control, watcher })
    }
}

impl Drop for SessionWatch {
    fn drop(&mut self) {
        // SAFETY: registered in `start` with the same objects, on this thread.
        // A call that still runs has its own reference to the watcher.
        let _ = unsafe {
            self.control
                .UnregisterAudioSessionNotification(&self.watcher)
        };
    }
}

/// The format in which Windows mixes the sound of an output; never null.
struct MixFormat(*mut WAVEFORMATEX);

impl MixFormat {
    fn of(client: &IAudioClient) -> Result<Self, Error> {
        // SAFETY: plain call; the result is freed in `drop`.
        let format = unsafe { client.GetMixFormat() }?;
        if format.is_null() {
            return Err(windows::core::Error::from(E_POINTER).into());
        }
        Ok(Self(format))
    }

    /// Returns channels and sample rate, or an error if the samples are not
    /// `f32`. Windows has mixed in `f32` since it has this interface.
    fn format(&self) -> Result<Format, Error> {
        // SAFETY: Windows returned a valid format; reading needs no alignment.
        let format = unsafe { self.0.read_unaligned() };
        let tag = u32::from(format.wFormatTag);
        let extra = usize::from(format.cbSize);
        let is_float = if tag == WAVE_FORMAT_EXTENSIBLE
            && extra >= size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>()
        {
            // SAFETY: tag and size say that the longer struct is there.
            let extended = unsafe { self.0.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned() };
            // Copied out, because a packed field cannot be borrowed.
            let kind = extended.SubFormat;
            kind == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
        } else {
            tag == WAVE_FORMAT_IEEE_FLOAT
        };
        let frame = usize::from(format.nChannels) * size_of::<f32>();
        if !is_float || format.nChannels == 0 || usize::from(format.nBlockAlign) != frame {
            return Err(windows::core::Error::from(AUDCLNT_E_UNSUPPORTED_FORMAT).into());
        }
        Ok(Format {
            channels: format.nChannels,
            sample_rate: format.nSamplesPerSec,
        })
    }
}

impl Drop for MixFormat {
    fn drop(&mut self) {
        // SAFETY: from GetMixFormat, which leaves freeing to the caller; not
        // used after this.
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "opens the real default output of the computer"]
    fn real_output_opens_and_closes_twice() {
        let mut output = DefaultOutput::new(Arc::new(WakeEvent::new().unwrap())).unwrap();

        for _ in 0..2 {
            let mut stream = output.open_stream().unwrap();

            assert!(stream.take(&mut Vec::new()).is_ok());
        }

        assert_eq!(output.wait(None, Some(Duration::ZERO)), Woke::TimedOut);
    }
}
