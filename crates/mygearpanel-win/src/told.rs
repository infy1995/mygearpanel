//! Answers a program that asks what the window shows, such as a screen reader: a small
//! provider of our own for UI Automation, the interface of Windows for that.
//!
//! Nothing of it exists before the first question. Windows calls a provider only on the
//! thread of the window ([`ProviderOptions_UseComThreading`]), which for that stays in an
//! apartment of COM from the first question until the window is gone.

use std::rc::Rc;

use mygearpanel_ui::Program;
use mygearpanel_ui::tell::{Act, NodeId};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, NotificationKind_Other,
    NotificationProcessing_CurrentThenMostRecent, NotificationProcessing_ImportantAll,
    UIA_AutomationFocusChangedEventId, UIA_E_ELEMENTNOTAVAILABLE, UIA_E_ELEMENTNOTENABLED,
    UIA_NamePropertyId, UIA_SelectionItem_ElementSelectedEventId,
    UIA_SelectionItemIsSelectedPropertyId, UiaClientsAreListening, UiaRaiseAutomationEvent,
    UiaRaiseAutomationPropertyChangedEvent, UiaRaiseNotificationEvent, UiaReturnRawElementProvider,
    UiaRootObjectId,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SendMessageW, WM_APP, WM_GETOBJECT};
use windows::core::{BSTR, HRESULT};

use self::heard::{Event, Heard};
use self::provider::{NodeProvider, RootProvider, properties, state_of, takes};
use self::shown::{Link, Page};
use crate::Error;
use crate::screenshot::ComApartment;

mod heard;
#[expect(
    non_upper_case_globals,
    reason = "the names of Windows stand in patterns"
)]
mod provider;
mod shown;

/// Sent by a provider before it reads the page: the window describes it ([`describe`]) if it
/// changed, and answers 1; a busy window answers 0.
pub(crate) const WM_APP_TELL: u32 = WM_APP + 8;
/// Posted by a provider when something waits in [`take_asks`].
pub(crate) const WM_APP_ACT: u32 = WM_APP + 9;
/// Posted by [`Told::follow`] when the page may have news for the programs that listen.
pub(crate) const WM_APP_TOLD: u32 = WM_APP + 10;

/// What the window holds from the first question on.
pub(crate) struct Told {
    hwnd: HWND,
    heard: Heard,
    /// The revision of the page that `heard` is about; `None` while the window is behind.
    seen: Option<u64>,
    /// Whether a [`WM_APP_TOLD`] is on its way.
    is_posted: bool,
    /// The apartment that Windows calls the providers in.
    _com: ComApartment,
}

impl Told {
    /// Prepares the thread of `hwnd` for the questions about it.
    pub(crate) fn new(hwnd: HWND) -> Result<Self, Error> {
        let com = ComApartment::enter()?;
        shown::start(hwnd);
        Ok(Self {
            hwnd,
            heard: Heard::default(),
            seen: None,
            is_posted: false,
            _com: com,
        })
    }

    /// Takes note, after each message, of whether the user works in the window and of the
    /// `revision` of the page. Posts one [`WM_APP_TOLD`] if that one was not looked at yet.
    pub(crate) fn follow(&mut self, is_in_front: bool, revision: u64) {
        if !is_in_front {
            self.seen = None;
            self.heard.forget_focus();
        } else if !self.is_posted && self.seen != Some(revision) {
            // SAFETY: posting a message never dereferences anything.
            let posted =
                unsafe { PostMessageW(Some(self.hwnd), WM_APP_TOLD, WPARAM(0), LPARAM(0)) };
            self.is_posted = posted.is_ok();
        }
    }

    /// Takes note that the [`WM_APP_TOLD`] has come.
    pub(crate) fn has_come(&mut self) {
        self.is_posted = false;
    }

    /// Returns what `program` has to tell now at the scale `dpi`, for [`raise`]. If nobody
    /// [listens](is_heard), the page is not described and what was heard is forgotten.
    pub(crate) fn changes<Model, Msg: Clone>(
        &mut self,
        program: &Program<Model, Msg>,
        dpi: u32,
        is_heard: bool,
    ) -> Option<Changes> {
        self.seen = Some(program.revision());
        if !is_heard {
            self.heard = Heard::default();
            return None;
        }
        // It keeps the page for the questions that the events bring.
        let link = Link::new(self.hwnd)?;
        describe(program, dpi);
        let page = link.page()?;
        let events = self.heard.events(&page.told);
        Some(Changes { link, page, events })
    }
}

impl Drop for Told {
    /// Tells Windows that the window is gone; the end of the apartment then cuts off the
    /// programs that still hold a provider. `UiaDisconnectAllProviders` would do that too, but
    /// it waits while a program goes on asking, which kept the app running for seconds. The
    /// providers hold only numbers, so nothing is lost without it.
    fn drop(&mut self) {
        // SAFETY: the handle is only compared; these arguments mean that its window is gone.
        unsafe { UiaReturnRawElementProvider(self.hwnd, WPARAM(0), LPARAM(0), None) };
    }
}

/// What [`raise`] tells.
pub(crate) struct Changes {
    link: Link,
    page: Page,
    events: Vec<Event>,
}

/// Tells whether a window message asks for the provider of the window.
pub(crate) fn is_question(msg: u32, lparam: LPARAM) -> bool {
    // Only the low half counts: the other one may or may not have the sign.
    let [a, b, c, d, ..] = lparam.0.to_le_bytes();
    msg == WM_GETOBJECT && i32::from_le_bytes([a, b, c, d]) == UiaRootObjectId
}

/// Answers the question ([`is_question`]) with these arguments; `None` before `hwnd` has its
/// [`Told`]. Windows may call the provider and the window before it returns.
pub(crate) fn answer(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let link = Link::new(hwnd)?;
    let root = IRawElementProviderSimple::from(RootProvider { link });
    // SAFETY: forwards the arguments that Windows gave us; `root` outlives the call.
    Some(unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, &root) })
}

/// Keeps what `program` shows at the scale `dpi` for the providers, unless they have it or
/// none is left.
pub(crate) fn describe<Model, Msg: Clone>(program: &Program<Model, Msg>, dpi: u32) {
    let revision = program.revision();
    if shown::needs_page(revision, dpi) {
        #[cfg(test)]
        tests::note_description();
        let told = Rc::new(program.describe());
        shown::keep_page(Page {
            revision,
            dpi,
            told,
        });
    }
}

/// Returns what the providers asked for since the last time.
pub(crate) fn take_asks() -> impl Iterator<Item = (NodeId, Act)> {
    shown::take_asks().into_iter()
}

/// Forgets the page of `hwnd`, which is gone: no provider finds anything from now on.
pub(crate) fn forget(hwnd: HWND) {
    shown::end(hwnd);
}

/// Returns whether any program listens to what windows tell by themselves.
pub(crate) fn is_heard() -> bool {
    // SAFETY: plain query without arguments.
    unsafe { UiaClientsAreListening() }.as_bool()
}

/// Tells `changes` to the programs that listen. Windows may call the window meanwhile.
pub(crate) fn raise(changes: &Changes) {
    for event in &changes.events {
        // A failure means that nobody hears it.
        let _ = raise_one(changes, event);
    }
}

fn raise_one(changes: &Changes, event: &Event) -> windows::core::Result<()> {
    let node_provider = |node| {
        let link = changes.link.again();
        IRawElementProviderSimple::from(NodeProvider { link, node })
    };
    match event {
        Event::Say { text, is_urgent } => {
            let link = changes.link.again();
            let root = IRawElementProviderSimple::from(RootProvider { link });
            let how = if *is_urgent {
                NotificationProcessing_ImportantAll
            } else {
                NotificationProcessing_CurrentThenMostRecent
            };
            let (text, activity) = (BSTR::from(text), BSTR::from("MyGearPanel.News"));
            // SAFETY: the provider and both texts outlive the call.
            unsafe {
                UiaRaiseNotificationEvent(&root, NotificationKind_Other, how, &text, &activity)
            }
        }
        Event::Focus(node) => {
            let id = UIA_AutomationFocusChangedEventId;
            // SAFETY: the provider outlives the call.
            unsafe { UiaRaiseAutomationEvent(&node_provider(*node), id) }
        }
        Event::Changed(node) => {
            let provider = node_provider(*node);
            let mut nodes = changes.page.told.nodes.iter();
            let now = nodes.find(|other| other.id == *node).map(state_of);
            for (property, value) in now.unwrap_or_default() {
                if property == UIA_SelectionItemIsSelectedPropertyId && value == true.into() {
                    let id = UIA_SelectionItem_ElementSelectedEventId;
                    // SAFETY: as above.
                    unsafe { UiaRaiseAutomationEvent(&provider, id) }?;
                }
                let before = VARIANT::default();
                // SAFETY: the provider and both values outlive the call.
                unsafe {
                    UiaRaiseAutomationPropertyChangedEvent(&provider, property, &before, &value)
                }?;
            }
            Ok(())
        }
        Event::Renamed(node) => {
            let mut nodes = changes.page.told.nodes.iter();
            let Some(now) = nodes.find(|other| other.id == *node) else {
                return Ok(());
            };
            let (before, name) = (VARIANT::default(), properties(now).name.as_str().into());
            let (provider, property) = (node_provider(*node), UIA_NamePropertyId);
            // SAFETY: the provider and both values outlive the call.
            unsafe { UiaRaiseAutomationPropertyChangedEvent(&provider, property, &before, &name) }
        }
    }
}

/// Returns the page as it is now, or the last one while the window is busy; `None` if it was
/// busy since the first question.
fn page(link: &Link) -> windows::core::Result<Option<Page>> {
    tell(link)?;
    Ok(link.page())
}

/// Lets the window describe its page; returns whether it was free to do so.
fn tell(link: &Link) -> windows::core::Result<bool> {
    let hwnd = link.hwnd().ok_or_else(gone)?;
    // SAFETY: a window of this thread; the message has no arguments.
    Ok(unsafe { SendMessageW(hwnd, WM_APP_TELL, None, None) } == LRESULT(1))
}

/// Lets the window do `act` with `node` once the program that asked has its answer.
fn ask(link: &Link, node: NodeId, act: Act) -> windows::core::Result<()> {
    let refused = || error(UIA_E_ELEMENTNOTENABLED);
    if !tell(link)? {
        return Err(refused());
    }
    let page = link.page().ok_or_else(gone)?;
    let mut nodes = page.told.nodes.iter();
    let found = nodes.find(|other| other.id == node).ok_or_else(gone)?;
    if !takes(found, &act) {
        return Err(refused());
    }
    if link.keep_ask(node, act) {
        // SAFETY: posting a message never dereferences anything.
        let posted = unsafe { PostMessageW(link.hwnd(), WM_APP_ACT, WPARAM(0), LPARAM(0)) };
        // Without the message it would be done with the next one, much later.
        posted.inspect_err(|_| drop(shown::take_asks()))?;
    }
    Ok(())
}

/// Returns the error for what is not there any more.
fn gone() -> windows::core::Error {
    error(UIA_E_ELEMENTNOTAVAILABLE)
}

/// Returns the error with one of the `UIA_E_` codes.
fn error(code: u32) -> windows::core::Error {
    windows::core::Error::from_hresult(HRESULT(code.cast_signed()))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Mutex, MutexGuard, PoisonError};
    use std::thread::{self, JoinHandle, ThreadId};
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{ERROR_ASSERTION_FAILURE, ERROR_TIMEOUT};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation8, IRawElementProviderFragment, IUIAutomation, IUIAutomation5,
        IUIAutomationElement, IUIAutomationFocusChangedEventHandler,
        IUIAutomationFocusChangedEventHandler_Impl, IUIAutomationNotificationEventHandler,
        IUIAutomationNotificationEventHandler_Impl, IUIAutomationPropertyChangedEventHandler,
        IUIAutomationPropertyChangedEventHandler_Impl, NotificationKind, NotificationProcessing,
        TreeScope_Subtree, UIA_CONTROLTYPE_ID, UIA_E_TIMEOUT, UIA_PROPERTY_ID,
        UIA_RangeValueValuePropertyId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    };
    use windows::core::BSTR;
    use windows::core::{ComObject, Interface, Ref};
    use windows_core::implement;

    use super::*;

    thread_local! {
        static MADE: Cell<usize> = const { Cell::new(0) };
        static ALIVE: Cell<usize> = const { Cell::new(0) };
        static DESCRIBED: Cell<usize> = const { Cell::new(0) };
    }

    /// The threads that providers were asked on.
    static ASKED_ON: Mutex<Vec<ThreadId>> = Mutex::new(Vec::new());
    /// One window at a time answers programs: `ASKED_ON` is the same for all tests.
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

    pub(super) fn note_description() {
        DESCRIBED.set(DESCRIBED.get() + 1);
    }

    /// Returns how often this thread described a page.
    pub(crate) fn descriptions() -> usize {
        DESCRIBED.get()
    }

    /// Returns how many providers this thread made, and how many of them are left.
    pub(crate) fn providers() -> (usize, usize) {
        (MADE.get(), ALIVE.get())
    }

    /// What a [`Client`] hears: the name, the kind and the framework of the window.
    pub(crate) type Heard = windows::core::Result<(String, UIA_CONTROLTYPE_ID, String)>;

    /// What a [`Client`] has: Windows' side of it, the window and one element in it.
    pub(crate) struct Found {
        pub(crate) automation: IUIAutomation,
        pub(crate) window: IUIAutomationElement,
        pub(crate) held: Option<IUIAutomationElement>,
    }

    type Question = Box<dyn FnOnce(&mut Found) + Send>;

    /// Another program, as far as Windows can tell: a thread with an apartment of its own
    /// that asks about a window.
    pub(crate) struct Client {
        ask: Sender<Question>,
        thread: JoinHandle<()>,
        alone: MutexGuard<'static, ()>,
    }

    impl Client {
        /// Starts one that looks for `hwnd` at its first question and keeps what it found.
        pub(crate) fn new(hwnd: HWND) -> Self {
            let alone = alone();
            ASKED_ON.lock().unwrap().clear();
            let window = hwnd.0.addr();
            let (ask, questions) = mpsc::channel::<Question>();
            let thread = thread::spawn(move || {
                let _com = ComApartment::enter_multithreaded().unwrap();
                let mut found = None;
                while let Ok(question) = questions.recv() {
                    question(found.get_or_insert_with(|| find(window)));
                }
            });
            Self { ask, thread, alone }
        }

        /// Asks for the name, the kind and the framework of the window.
        pub(crate) fn ask(&self) -> Heard {
            self.run(|found| hear(&found.window))
        }

        /// Lets it run `question` while this thread handles its messages.
        pub(crate) fn run<T: Send + 'static>(
            &self,
            question: impl FnOnce(&mut Found) -> T + Send + 'static,
        ) -> T {
            let (answers, heard) = mpsc::channel();
            let question: Question = Box::new(move |found| answers.send(question(found)).unwrap());
            self.ask.send(question).unwrap();
            let mut answer = None;
            pump_until(|| {
                assert!(
                    answer.is_some() || !self.thread.is_finished(),
                    "the client failed"
                );
                answer = heard.try_recv().ok();
                answer.is_some()
            });
            answer.unwrap()
        }

        /// Lets it listen to the window. What it hears comes as text: news, a focus, a number or
        /// a name.
        /// It hears some of it twice, as Windows tells it so.
        pub(crate) fn listen(&self) -> Receiver<String> {
            let (sender, hears) = mpsc::channel();
            self.run(move |found| {
                let listener = ComObject::new(Listener(sender));
                let news: IUIAutomationNotificationEventHandler = listener.to_interface();
                let focus: IUIAutomationFocusChangedEventHandler = listener.to_interface();
                let value: IUIAutomationPropertyChangedEventHandler = listener.to_interface();
                let automation: IUIAutomation5 = found.automation.cast().unwrap();
                let window = &found.window;
                // SAFETY: COM is initialised on the thread of the client.
                try_while_busy(|| unsafe {
                    automation.AddNotificationEventHandler(window, TreeScope_Subtree, None, &news)
                });
                // SAFETY: as above.
                try_while_busy(|| unsafe { automation.AddFocusChangedEventHandler(None, &focus) });
                // SAFETY: as above.
                try_while_busy(|| unsafe {
                    automation.AddPropertyChangedEventHandlerNativeArray(
                        window,
                        TreeScope_Subtree,
                        None,
                        &value,
                        &[UIA_RangeValueValuePropertyId, UIA_NamePropertyId],
                    )
                });
            });
            hears
        }

        /// Ends it, and returns once nothing of it is left. No other client starts until the
        /// result is dropped.
        pub(crate) fn leave(self) -> MutexGuard<'static, ()> {
            drop(self.ask);
            pump_until(|| self.thread.is_finished());
            self.thread.join().unwrap();
            self.alone
        }
    }

    /// Sends what Windows tells it.
    #[implement(
        IUIAutomationNotificationEventHandler,
        IUIAutomationFocusChangedEventHandler,
        IUIAutomationPropertyChangedEventHandler
    )]
    struct Listener(Sender<String>);

    impl Listener {
        fn hears(&self, text: String) {
            // The test may be over.
            let _ = self.0.send(text);
        }
    }

    impl IUIAutomationNotificationEventHandler_Impl for Listener_Impl {
        fn HandleNotificationEvent(
            &self,
            _: Ref<'_, IUIAutomationElement>,
            _: NotificationKind,
            how: NotificationProcessing,
            text: &BSTR,
            _: &BSTR,
        ) -> windows::core::Result<()> {
            self.hears(format!("{text:?} {}", how.0));
            Ok(())
        }
    }

    impl IUIAutomationFocusChangedEventHandler_Impl for Listener_Impl {
        fn HandleFocusChangedEvent(
            &self,
            sender: Ref<'_, IUIAutomationElement>,
        ) -> windows::core::Result<()> {
            let sender = sender.ok()?;
            // SAFETY: plain query of a live element.
            if unsafe { sender.CurrentFrameworkId() }? == "MyGearPanel" {
                // SAFETY: as above.
                let name = unsafe { sender.CurrentName() }?;
                self.hears(format!("focus {name:?}"));
            }
            Ok(())
        }
    }

    impl IUIAutomationPropertyChangedEventHandler_Impl for Listener_Impl {
        fn HandlePropertyChangedEvent(
            &self,
            _: Ref<'_, IUIAutomationElement>,
            property: UIA_PROPERTY_ID,
            value: &VARIANT,
        ) -> windows::core::Result<()> {
            self.hears(if property == UIA_NamePropertyId {
                format!("name {:?}", BSTR::try_from(value)?)
            } else {
                format!("value {:?}", f64::try_from(value)?)
            });
            Ok(())
        }
    }

    /// Waits until no other window of this process answers programs, and keeps it so.
    pub(crate) fn alone() -> MutexGuard<'static, ()> {
        let alone = ONE_AT_A_TIME.lock();
        alone.unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns what `call` gives. Tries again for a while if Windows did not manage it in time.
    fn try_while_busy<T>(call: impl Fn() -> windows::core::Result<T>) -> T {
        let busy = [
            error(UIA_E_TIMEOUT).code(),
            ERROR_ASSERTION_FAILURE.to_hresult(),
            ERROR_TIMEOUT.to_hresult(),
        ];
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            match call() {
                Err(err) if busy.contains(&err.code()) && Instant::now() < end => {}
                result => return result.unwrap(),
            }
        }
    }

    fn find(window: usize) -> Found {
        let hwnd = HWND(std::ptr::without_provenance_mut(window));
        // SAFETY: COM is initialised on this thread.
        let automation: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.unwrap();
        // SAFETY: an invalid handle only makes the call fail.
        let window = try_while_busy(|| unsafe { automation.ElementFromHandle(hwnd) });
        Found {
            automation,
            window,
            held: None,
        }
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

    /// Returns what [`answer`] gives to Windows.
    pub(crate) fn root_provider(hwnd: HWND) -> Option<IRawElementProviderFragment> {
        let link = Link::new(hwnd)?;
        Some(RootProvider { link }.into())
    }

    /// Returns whether a page is kept for the providers.
    pub(crate) fn has_page() -> bool {
        shown::has_page()
    }

    /// Handles the messages of this thread until `is_done`; fails after ten seconds.
    pub(crate) fn pump_until(mut is_done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !is_done() {
            assert!(Instant::now() < end, "it hangs");
            pump();
            // SAFETY: plain call without handles.
            unsafe { MsgWaitForMultipleObjects(None, false, 5, QS_ALLINPUT) };
        }
    }

    /// Handles the messages that wait for this thread.
    pub(crate) fn pump() {
        let mut msg = MSG::default();
        // SAFETY: `msg` is a valid place for the next message.
        while unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            // SAFETY: `msg` was filled in by PeekMessageW.
            unsafe { DispatchMessageW(&raw const msg) };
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
