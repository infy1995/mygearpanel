//! Telling when Windows has another default output or ends a stream.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    AudioSessionDisconnectReason, AudioSessionState, DEVICE_STATE, EDataFlow, ERole,
    IAudioSessionEvents, IAudioSessionEvents_Impl, IMMNotificationClient,
    IMMNotificationClient_Impl, eConsole, eRender,
};
use windows::core::{BOOL, GUID, PCWSTR};
use windows_core::implement;

use crate::Error;
use crate::wake::WakeEvent;

/// Sets an event when Windows has another default output. Windows calls it on
/// threads of its own, where it must not wait.
#[implement(IMMNotificationClient)]
struct OutputWatcher {
    changed: Arc<WakeEvent>,
}

impl IMMNotificationClient_Impl for OutputWatcher_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && role == eConsole {
            self.changed.set();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        // Another format ends the streams of the output, see `SessionWatcher`.
        Ok(())
    }
}

/// What Windows tells about one open stream.
pub(super) struct StreamSignals {
    /// Set when something is played and when the stream has ended.
    pub(super) sound: WakeEvent,
    ended: AtomicBool,
}

impl StreamSignals {
    /// Creates the signals of a stream that runs.
    pub(super) fn new() -> Result<Self, Error> {
        Ok(Self {
            sound: WakeEvent::new()?,
            ended: AtomicBool::new(false),
        })
    }

    /// Returns whether Windows has ended the stream.
    pub(super) fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }
}

/// Notes the end of a stream: its output is gone, plays in another format or
/// belongs to one program now.
///
/// Microsoft's documentation does not say that the event of a stream is set
/// then, so a thread that waits in silence would not notice. It holds only the
/// signals and not the stream, which could never close otherwise.
#[implement(IAudioSessionEvents)]
struct SessionWatcher {
    signals: Arc<StreamSignals>,
}

impl IAudioSessionEvents_Impl for SessionWatcher_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnChannelVolumeChanged(
        &self,
        _: u32,
        _: *const f32,
        _: u32,
        _: *const GUID,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnStateChanged(&self, _: AudioSessionState) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> windows::core::Result<()> {
        self.signals.ended.store(true, Ordering::Release);
        self.signals.sound.set();
        Ok(())
    }
}

/// Creates the object to register for the changes; it sets `changed`.
pub(super) fn output_watcher(changed: Arc<WakeEvent>) -> IMMNotificationClient {
    OutputWatcher { changed }.into()
}

/// Creates the object to register for the end of a stream; it sets `signals`.
pub(super) fn session_watcher(signals: Arc<StreamSignals>) -> IAudioSessionEvents {
    SessionWatcher { signals }.into()
}

#[cfg(test)]
mod tests {
    use windows::Win32::Media::Audio::{DisconnectReasonFormatChanged, eCapture, eMultimedia};

    use super::*;
    use crate::wait_for_any;

    /// Tells a watcher of a change and returns whether it set the event.
    fn is_told(change: impl FnOnce(&IMMNotificationClient) -> windows::core::Result<()>) -> bool {
        let changed = Arc::new(WakeEvent::new().unwrap());
        let watcher = output_watcher(Arc::clone(&changed));
        change(&watcher).unwrap();
        let woke = wait_for_any(&[changed.handle()], Some(std::time::Duration::ZERO));
        woke.unwrap() == Some(0)
    }

    #[test]
    fn only_another_default_output_is_told() {
        for (flow, role, expected) in [
            (eRender, eConsole, true),
            (eRender, eMultimedia, false),
            (eCapture, eConsole, false),
        ] {
            let told = is_told(|watcher| {
                // SAFETY: plain call on our own live object; no name is a
                // valid argument.
                unsafe { watcher.OnDefaultDeviceChanged(flow, role, PCWSTR::null()) }
            });

            assert_eq!(told, expected);
        }
    }

    #[test]
    fn end_of_the_session_is_told() {
        let signals = Arc::new(StreamSignals::new().unwrap());
        let watcher = session_watcher(Arc::clone(&signals));
        assert!(!signals.has_ended());

        // SAFETY: plain call on our own live object.
        unsafe { watcher.OnSessionDisconnected(DisconnectReasonFormatChanged) }.unwrap();

        let woke = wait_for_any(&[signals.sound.handle()], Some(std::time::Duration::ZERO));
        assert_eq!(woke.unwrap(), Some(0));
        assert!(signals.has_ended());
    }
}
