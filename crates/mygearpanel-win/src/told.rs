//! Answers a program that asks what the window shows, such as a screen reader: a small
//! provider of our own for UI Automation, the interface of Windows for that.
//!
//! Nothing of it exists before the first question. Windows calls a provider only on the
//! thread of the window ([`ProviderOptions_UseComThreading`]), which for that stays in an
//! apartment of COM from the first question until the window is gone.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, IRawElementProviderSimple_Impl, ProviderOptions,
    ProviderOptions_ServerSideProvider, ProviderOptions_UseComThreading, UIA_FrameworkIdPropertyId,
    UIA_PATTERN_ID, UIA_PROPERTY_ID, UiaDisconnectAllProviders, UiaHostProviderFromHwnd,
    UiaReturnRawElementProvider, UiaRootObjectId,
};
use windows::Win32::UI::WindowsAndMessaging::WM_GETOBJECT;
use windows::core::IUnknown;
use windows_core::implement;

use crate::Error;
use crate::screenshot::ComApartment;

/// What the window holds from the first question on.
pub(crate) struct Told {
    hwnd: HWND,
    /// The apartment that Windows calls the providers in.
    _com: ComApartment,
}

impl Told {
    /// Prepares the thread of `hwnd` for the questions about it.
    pub(crate) fn new(hwnd: HWND) -> Result<Self, Error> {
        let com = ComApartment::enter()?;
        Ok(Self { hwnd, _com: com })
    }
}

impl Drop for Told {
    /// Takes the providers back from the programs that still hold them: their next question
    /// fails at once. The window is gone by then, and no message is being handled, as
    /// letting go of a provider can call another program.
    fn drop(&mut self) {
        // SAFETY: the handle is only compared; these arguments mean that its window is gone.
        unsafe { UiaReturnRawElementProvider(self.hwnd, WPARAM(0), LPARAM(0), None) };
        // A failure leaves the rest to the end of the apartment.
        // SAFETY: plain call without arguments.
        let _ = unsafe { UiaDisconnectAllProviders() };
    }
}

/// The window itself. What it does not say, Windows tells from the window: its title, where
/// it is, and that it is a window.
///
/// `Agile = false` keeps COM from calling it on another thread. The address of the window
/// stands for its handle, as `implement` takes only what may go to another thread.
#[implement(IRawElementProviderSimple, Agile = false)]
struct RootProvider {
    hwnd: usize,
    #[cfg(test)]
    _counted: tests::Counted,
}

impl IRawElementProviderSimple_Impl for RootProvider_Impl {
    fn ProviderOptions(&self) -> windows::core::Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> windows::core::Result<IUnknown> {
        // It succeeds with nothing, which means that there is none.
        Err(windows::core::Error::empty())
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> windows::core::Result<VARIANT> {
        #[cfg(test)]
        tests::note_question();
        Ok(if property == UIA_FrameworkIdPropertyId {
            VARIANT::from("MyGearPanel")
        } else {
            VARIANT::default()
        })
    }

    fn HostRawElementProvider(&self) -> windows::core::Result<IRawElementProviderSimple> {
        let hwnd = HWND(std::ptr::without_provenance_mut(self.hwnd));
        // SAFETY: an invalid handle only makes the call fail.
        unsafe { UiaHostProviderFromHwnd(hwnd) }
    }
}

/// Tells whether a window message asks for the provider of the window.
pub(crate) fn is_question(msg: u32, lparam: LPARAM) -> bool {
    // Only the low half counts: the other one may or may not have the sign.
    let [a, b, c, d, ..] = lparam.0.to_le_bytes();
    msg == WM_GETOBJECT && i32::from_le_bytes([a, b, c, d]) == UiaRootObjectId
}

/// Answers the question ([`is_question`]) with these arguments, while `hwnd` has its
/// [`Told`]. Windows may call the provider and the window before it returns.
pub(crate) fn answer(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let root = IRawElementProviderSimple::from(RootProvider {
        hwnd: hwnd.0.addr(),
        #[cfg(test)]
        _counted: tests::Counted::new(),
    });
    // SAFETY: forwards the arguments that Windows gave us; `root` outlives the call.
    unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, &root) }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Mutex, MutexGuard, PoisonError};
    use std::thread::{self, JoinHandle, ThreadId};
    use std::time::{Duration, Instant};

    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, UIA_CONTROLTYPE_ID,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    };
    use windows::core::BSTR;

    use super::*;

    thread_local! {
        static MADE: Cell<usize> = const { Cell::new(0) };
        static ALIVE: Cell<usize> = const { Cell::new(0) };
    }

    /// The threads that providers were asked on.
    static ASKED_ON: Mutex<Vec<ThreadId>> = Mutex::new(Vec::new());
    /// The end of one window ends the providers of the whole process.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    /// Counts the providers of the thread that makes and drops them.
    pub(super) struct Counted;

    impl Counted {
        pub(super) fn new() -> Self {
            MADE.set(MADE.get() + 1);
            ALIVE.set(ALIVE.get() + 1);
            Self
        }
    }

    impl Drop for Counted {
        fn drop(&mut self) {
            ALIVE.set(ALIVE.get() - 1);
        }
    }

    pub(super) fn note_question() {
        let mut asked_on = ASKED_ON.lock().unwrap_or_else(PoisonError::into_inner);
        asked_on.push(thread::current().id());
    }

    /// Returns how many providers this thread made, and how many of them are left.
    pub(crate) fn providers() -> (usize, usize) {
        (MADE.get(), ALIVE.get())
    }

    /// What a [`Client`] hears: the name, the kind and the framework of the window.
    pub(crate) type Heard = windows::core::Result<(String, UIA_CONTROLTYPE_ID, String)>;

    /// Another program, as far as Windows can tell: a thread with an apartment of its own
    /// that asks about a window.
    pub(crate) struct Client {
        ask: Sender<()>,
        heard: Receiver<Heard>,
        thread: JoinHandle<()>,
        alone: MutexGuard<'static, ()>,
    }

    impl Client {
        /// Starts one that looks for `hwnd` at its first question and keeps what it found.
        pub(crate) fn new(hwnd: HWND) -> Self {
            let alone = ONE_AT_A_TIME.lock();
            let alone = alone.unwrap_or_else(PoisonError::into_inner);
            ASKED_ON.lock().unwrap().clear();
            let window = hwnd.0.addr();
            let (ask, questions) = mpsc::channel();
            let (answers, heard) = mpsc::channel();
            let thread = thread::spawn(move || {
                let _com = ComApartment::enter_multithreaded().unwrap();
                let mut found = None;
                while questions.recv().is_ok() {
                    let element = found.get_or_insert_with(|| find(window));
                    answers.send(hear(element)).unwrap();
                }
            });
            Self {
                ask,
                heard,
                thread,
                alone,
            }
        }

        /// Asks while this thread handles its messages.
        pub(crate) fn ask(&self) -> Heard {
            self.ask.send(()).unwrap();
            let mut heard = None;
            pump_until(|| {
                heard = self.heard.try_recv().ok();
                heard.is_some()
            });
            heard.unwrap()
        }

        /// Ends it, and returns once nothing of it is left. No other client starts until the
        /// result is dropped, which must be after the state of the window: its end waits for
        /// every provider of the process, also for one that another window is giving out.
        pub(crate) fn leave(self) -> MutexGuard<'static, ()> {
            drop(self.ask);
            pump_until(|| self.thread.is_finished());
            self.thread.join().unwrap();
            self.alone
        }
    }

    fn find(window: usize) -> IUIAutomationElement {
        let hwnd = HWND(std::ptr::without_provenance_mut(window));
        // SAFETY: COM is initialised on this thread.
        let automation: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.unwrap();
        // SAFETY: an invalid handle only makes the call fail.
        unsafe { automation.ElementFromHandle(hwnd) }.unwrap()
    }

    fn hear(element: &IUIAutomationElement) -> Heard {
        // SAFETY: plain query of a live element.
        let name = unsafe { element.CurrentName() }?;
        // SAFETY: as above.
        let kind = unsafe { element.CurrentControlType() }?;
        // SAFETY: as above.
        let framework = unsafe { element.CurrentFrameworkId() }?;
        let text = |text: &BSTR| String::from_utf16_lossy(text);
        Ok((text(&name), kind, text(&framework)))
    }

    /// Handles the messages of this thread until `is_done`; fails after ten seconds.
    pub(crate) fn pump_until(mut is_done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !is_done() {
            assert!(Instant::now() < end, "it hangs");
            let mut msg = MSG::default();
            // SAFETY: `msg` is a valid place for the next message.
            while unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                // SAFETY: `msg` was filled in by PeekMessageW.
                unsafe { DispatchMessageW(&raw const msg) };
            }
            // SAFETY: plain call without handles.
            unsafe { MsgWaitForMultipleObjects(None, false, 5, QS_ALLINPUT) };
        }
    }

    /// Checks that every provider was asked on this thread.
    pub(crate) fn assert_asked_here() {
        let asked_on = ASKED_ON.lock().unwrap();
        assert!(!asked_on.is_empty());
        assert!(asked_on.iter().all(|it| *it == thread::current().id()));
    }

    #[test]
    fn question_for_the_window_is_told_from_others_with_and_without_the_sign() {
        let root = isize::try_from(UiaRootObjectId).unwrap();

        assert!(is_question(WM_GETOBJECT, LPARAM(root)));
        assert!(is_question(WM_GETOBJECT, LPARAM(root & 0xffff_ffff)));
        // OBJID_CLIENT: a question of the older interface.
        assert!(!is_question(WM_GETOBJECT, LPARAM(-4)));
        assert!(!is_question(WM_GETOBJECT + 1, LPARAM(root)));
    }
}
