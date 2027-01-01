//! What the providers of the window find: the page as it was described last, and the place for
//! what they ask the window to do.
//!
//! A provider can be called while another one is at work, so nothing may be borrowed while
//! Windows or a provider runs. That is why `SHOWN` is seen in this file only, where nothing
//! calls Windows, and why every function gives out a copy.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use mygearpanel_ui::tell::{Act, Description, NodeId};
use windows::Win32::Foundation::HWND;

thread_local! {
    /// Of the window of this thread, from the first question until the window is gone.
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
}

/// The number of the next window that is asked about. None comes twice, unlike a handle.
static NEXT_WINDOW: AtomicU64 = AtomicU64::new(0);

struct Shown {
    window: u64,
    hwnd: HWND,
    /// Kept while a provider is there to ask for it.
    page: Option<Page>,
    /// How many [`Link`]s there are.
    alive: usize,
    asks: VecDeque<(NodeId, Act)>,
}

/// The page at one moment.
#[derive(Clone)]
pub(super) struct Page {
    /// See [`mygearpanel_ui::Program::revision`].
    pub(super) revision: u64,
    /// The scale of the content.
    pub(super) dpi: u32,
    pub(super) told: Rc<Description>,
}

/// What a provider knows of its window: the number, which finds nothing once the window is
/// gone. The page stays as long as there is one.
pub(super) struct Link {
    window: u64,
    #[cfg(test)]
    _counted: super::tests::Counted,
}

impl Link {
    /// Returns one to `hwnd`; `None` before [`start`] and after [`end`].
    pub(super) fn new(hwnd: HWND) -> Option<Self> {
        with_shown(|shown| (shown.hwnd == hwnd).then_some(shown.window))?.map(Self::to_window)
    }

    /// Returns another one to the same window.
    pub(super) fn again(&self) -> Self {
        Self::to_window(self.window)
    }

    fn to_window(window: u64) -> Self {
        let link = Self {
            window,
            #[cfg(test)]
            _counted: super::tests::Counted::new(),
        };
        link.with(|shown| shown.alive += 1);
        link
    }

    /// Returns the window, unless it is gone.
    pub(super) fn hwnd(&self) -> Option<HWND> {
        self.with(|shown| shown.hwnd)
    }

    /// Returns the page as it was described last, if it ever was.
    pub(super) fn page(&self) -> Option<Page> {
        self.with(|shown| shown.page.clone())?
    }

    /// Keeps what is to be done with `node` for [`take_asks`]. Returns whether it is the first
    /// since then.
    pub(super) fn keep_ask(&self, node: NodeId, act: Act) -> bool {
        let is_first = self.with(|shown| {
            shown.asks.push_back((node, act));
            shown.asks.len() == 1
        });
        is_first.unwrap_or(false)
    }

    fn with<T>(&self, work: impl FnOnce(&mut Shown) -> T) -> Option<T> {
        with_shown(|shown| (shown.window == self.window).then(|| work(shown)))?
    }
}

impl Drop for Link {
    /// Forgets the page with the last one. On another thread it finds nothing, and the page
    /// stays until the window is gone.
    fn drop(&mut self) {
        self.with(|shown| {
            shown.alive -= 1;
            if shown.alive == 0 {
                shown.page = None;
            }
        });
    }
}

/// Makes the place for `hwnd`, which was asked about for the first time.
pub(super) fn start(hwnd: HWND) {
    let shown = Shown {
        window: NEXT_WINDOW.fetch_add(1, Ordering::Relaxed),
        hwnd,
        page: None,
        alive: 0,
        asks: VecDeque::new(),
    };
    SHOWN.set(Some(shown));
}

/// Forgets everything of `hwnd`. It frees only our own memory, so it may stand anywhere.
pub(super) fn end(hwnd: HWND) {
    SHOWN.with_borrow_mut(|shown| shown.take_if(|shown| shown.hwnd == hwnd));
}

/// Returns whether a provider waits for a page that is not the one of `revision` at `dpi`.
pub(super) fn needs_page(revision: u64, dpi: u32) -> bool {
    let needs = with_shown(|shown| {
        let has = |page: &Page| page.revision == revision && page.dpi == dpi;
        shown.alive > 0 && !shown.page.as_ref().is_some_and(has)
    });
    needs.unwrap_or(false)
}

/// Keeps `page` for the providers.
pub(super) fn keep_page(page: Page) {
    with_shown(|shown| shown.page = Some(page));
}

/// Returns what the providers asked for since the last time.
pub(super) fn take_asks() -> VecDeque<(NodeId, Act)> {
    with_shown(|shown| std::mem::take(&mut shown.asks)).unwrap_or_default()
}

/// The one place that borrows; `work` must stay within this file.
fn with_shown<T>(work: impl FnOnce(&mut Shown) -> T) -> Option<T> {
    let shown = SHOWN.try_with(|shown| shown.borrow_mut().as_mut().map(work));
    shown.ok().flatten()
}

/// Returns whether a page is kept.
#[cfg(test)]
pub(super) fn has_page() -> bool {
    with_shown(|shown| shown.page.is_some()).unwrap_or(false)
}
