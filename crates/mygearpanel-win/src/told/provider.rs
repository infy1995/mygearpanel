//! The objects that Windows asks: one for the window and one for each node of its page.
//!
//! They hold no more than numbers and read the page anew for each question.

use std::ffi::c_void;

use mygearpanel_ui::Point;
use mygearpanel_ui::tell::{Act, Kind, Node, NodeId, Range, Telling};
use windows::Win32::Foundation::{E_INVALIDARG, HWND, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARENUM, VARIANT, VT_I4, VT_UNKNOWN};
use windows::Win32::UI::Accessibility::{
    HeadingLevel1, IInvokeProvider, IInvokeProvider_Impl, IRangeValueProvider,
    IRangeValueProvider_Impl, IRawElementProviderFragment, IRawElementProviderFragment_Impl,
    IRawElementProviderFragmentRoot, IRawElementProviderFragmentRoot_Impl,
    IRawElementProviderSimple, IRawElementProviderSimple_Impl, IScrollItemProvider,
    IScrollItemProvider_Impl, ISelectionItemProvider, ISelectionItemProvider_Impl,
    ISelectionProvider, ISelectionProvider_Impl, IToggleProvider, IToggleProvider_Impl,
    IValueProvider, IValueProvider_Impl, NavigateDirection, NavigateDirection_FirstChild,
    NavigateDirection_LastChild, NavigateDirection_NextSibling, NavigateDirection_Parent,
    NavigateDirection_PreviousSibling, ProviderOptions, ProviderOptions_ServerSideProvider,
    ProviderOptions_UseComThreading, ToggleState, ToggleState_Indeterminate, ToggleState_Off,
    ToggleState_On, UIA_ButtonControlTypeId, UIA_CONTROLTYPE_ID, UIA_ControlTypePropertyId,
    UIA_E_INVALIDOPERATION, UIA_EditControlTypeId, UIA_FrameworkIdPropertyId,
    UIA_GroupControlTypeId, UIA_HasKeyboardFocusPropertyId, UIA_HeadingLevelPropertyId,
    UIA_HelpTextPropertyId, UIA_ImageControlTypeId, UIA_InvokePatternId,
    UIA_IsContentElementPropertyId, UIA_IsControlElementPropertyId, UIA_IsEnabledPropertyId,
    UIA_IsKeyboardFocusablePropertyId, UIA_IsOffscreenPropertyId, UIA_ListControlTypeId,
    UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId, UIA_NamePropertyId, UIA_PATTERN_ID,
    UIA_PROPERTY_ID, UIA_RadioButtonControlTypeId, UIA_RangeValuePatternId,
    UIA_RangeValueValuePropertyId, UIA_ScrollItemPatternId, UIA_SelectionItemIsSelectedPropertyId,
    UIA_SelectionItemPatternId, UIA_SelectionPatternId, UIA_SliderControlTypeId,
    UIA_TabControlTypeId, UIA_TabItemControlTypeId, UIA_TextControlTypeId, UIA_TogglePatternId,
    UIA_ToggleToggleStatePropertyId, UIA_ValuePatternId, UIA_ValueValuePropertyId,
    UiaAppendRuntimeId, UiaHostProviderFromHwnd, UiaRect,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::IsIconic;
use windows::core::{BOOL, BSTR, Error, IUnknown, Interface, PCWSTR, Result};
use windows_core::{IUnknownImpl, implement};

use super::shown::{Link, Page};
use super::{ask, error, gone, page};
use crate::paint::dpi_scale;

/// The program that made the page, for the programs that ask.
const FRAMEWORK: &str = "MyGearPanel";
const OPTIONS: ProviderOptions =
    ProviderOptions(ProviderOptions_ServerSideProvider.0 | ProviderOptions_UseComThreading.0);

/// The window itself. What it does not say, Windows tells from the window: its title, where
/// it is, and that it is a window.
///
/// `Agile = false` keeps COM from calling it on another thread.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    Agile = false
)]
pub(super) struct RootProvider {
    pub(super) link: Link,
}

impl RootProvider {
    fn node(&self, node: NodeId) -> IRawElementProviderFragment {
        let link = self.link.again();
        NodeProvider { link, node }.into()
    }
}

impl IRawElementProviderSimple_Impl for RootProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(OPTIONS)
    }

    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(nothing())
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        #[cfg(test)]
        super::tests::note_question();
        Ok(match property {
            UIA_FrameworkIdPropertyId => FRAMEWORK.into(),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        let hwnd = self.link.hwnd().ok_or_else(gone)?;
        // SAFETY: an invalid handle only makes the call fail.
        unsafe { UiaHostProviderFromHwnd(hwnd) }
    }
}

impl IRawElementProviderFragment_Impl for RootProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        // Windows knows what is around and beside the window. A page that was never described,
        // as the window is busy since, has nothing in it yet.
        let page = page(&self.link)?.ok_or_else(nothing)?;
        let nodes = &page.told.nodes;
        let child = match direction {
            NavigateDirection_FirstChild | NavigateDirection_LastChild => {
                beside(nodes, None, direction)
            }
            _ => None,
        };
        let child = child.ok_or_else(nothing)?;
        Ok(self.node(nodes[child].id))
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        // Windows makes it from the window.
        Ok(std::ptr::null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        // As above.
        Ok(UiaRect::default())
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        // Windows gives it to the window.
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_object().to_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for RootProvider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let page = page(&self.link)?.ok_or_else(nothing)?;
        let origin = origin(self.link.hwnd().ok_or_else(gone)?)?;
        let scale = f64::from(dpi_scale(page.dpi));
        let [x, y] = [x - f64::from(origin.x), y - f64::from(origin.y)].map(|at| at / scale);
        #[expect(clippy::cast_possible_truncation, reason = "a place on the screen")]
        let point = Point::new(x as f32, y as f32);
        Ok(self.node(page.told.at(point).ok_or_else(nothing)?.id))
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let page = page(&self.link)?.ok_or_else(nothing)?;
        Ok(self.node(page.told.focus.ok_or_else(nothing)?))
    }
}

/// One node of the page.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    IToggleProvider,
    ISelectionItemProvider,
    ISelectionProvider,
    IRangeValueProvider,
    IValueProvider,
    IScrollItemProvider,
    Agile = false
)]
pub(super) struct NodeProvider {
    pub(super) link: Link,
    pub(super) node: NodeId,
}

impl NodeProvider {
    /// Returns the page and where the node is in it.
    fn find(&self) -> Result<(Page, usize)> {
        let page = page(&self.link)?.ok_or_else(gone)?;
        let mut nodes = page.told.nodes.iter();
        let index = nodes.position(|node| node.id == self.node);
        let index = index.ok_or_else(gone)?;
        Ok((page, index))
    }

    /// Returns what `read` finds in the node.
    fn read<T>(&self, read: impl FnOnce(&Node) -> T) -> Result<T> {
        let (page, index) = self.find()?;
        Ok(read(&page.told.nodes[index]))
    }

    fn range(&self) -> Result<Range> {
        self.read(|node| node.telling.range)?.ok_or_else(nothing)
    }

    fn ask(&self, act: Act) -> Result<()> {
        ask(&self.link, self.node, act)
    }

    /// Asks for `act` if the container of the node lets several be chosen.
    fn ask_of_several(&self, act: Act) -> Result<()> {
        let (page, index) = self.find()?;
        let nodes = &page.told.nodes;
        let around = nodes[index].parent.map(|parent| &nodes[parent]);
        if !around.is_some_and(|node| node.telling.several) {
            return Err(error(UIA_E_INVALIDOPERATION));
        }
        self.ask(act)
    }

    fn other(&self, node: &Node) -> Self {
        Self {
            link: self.link.again(),
            node: node.id,
        }
    }

    fn root(&self) -> RootProvider {
        RootProvider {
            link: self.link.again(),
        }
    }
}

impl IRawElementProviderSimple_Impl for NodeProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(OPTIONS)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        let has = self.read(|node| properties(node).patterns.contains(&pattern))?;
        // Windows asks it for the interface of the pattern.
        has.then(|| self.to_object().to_interface())
            .ok_or_else(nothing)
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        #[cfg(test)]
        super::tests::note_question();
        let (page, index) = self.find()?;
        let node = &page.told.nodes[index];
        let Properties {
            kind, name, level, ..
        } = properties(node);
        let is_told = node.telling.kind != Kind::Nothing;
        Ok(match property {
            UIA_NamePropertyId => name.as_str().into(),
            UIA_ControlTypePropertyId => kind.0.into(),
            UIA_HelpTextPropertyId => node.help.as_str().into(),
            UIA_HeadingLevelPropertyId if level > 0 => {
                (HeadingLevel1.0 + i32::from(level) - 1).into()
            }
            UIA_IsEnabledPropertyId => node.telling.enabled.into(),
            UIA_IsKeyboardFocusablePropertyId => node.can.focus.into(),
            UIA_HasKeyboardFocusPropertyId => {
                // SAFETY: plain query without arguments.
                let focus = unsafe { GetFocus() };
                let is_here = page.told.focus == Some(node.id);
                (is_here && self.link.hwnd() == Some(focus)).into()
            }
            UIA_IsOffscreenPropertyId => {
                // Windows does not always tell the window of it.
                // SAFETY: plain query of a handle.
                let is_minimized = |hwnd| unsafe { IsIconic(hwnd) }.as_bool();
                (node.seen.is_none() || self.link.hwnd().is_some_and(is_minimized)).into()
            }
            // It only holds news or what is in it.
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => is_told.into(),
            UIA_FrameworkIdPropertyId => FRAMEWORK.into(),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(nothing())
    }
}

impl IRawElementProviderFragment_Impl for NodeProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let (page, index) = self.find()?;
        let nodes = &page.told.nodes;
        if direction == NavigateDirection_Parent {
            let parent = nodes[index].parent;
            return Ok(match parent {
                Some(parent) => self.other(&nodes[parent]).into(),
                None => self.root().into(),
            });
        }
        let found = beside(nodes, Some(index), direction).ok_or_else(nothing)?;
        Ok(self.other(&nodes[found]).into())
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let [low, high] = self.node.halves();
        let id = [UiaAppendRuntimeId.cast_signed(), low, high];
        array(
            VT_I4,
            &id.each_ref().map(|it| std::ptr::from_ref(it).cast()),
        )
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let (page, index) = self.find()?;
        let origin = origin(self.link.hwnd().ok_or_else(gone)?)?;
        let rect = page.told.nodes[index].rect;
        let scale = f64::from(dpi_scale(page.dpi));
        let pixels = |dips: f32| f64::from(dips) * scale;
        Ok(UiaRect {
            left: f64::from(origin.x) + pixels(rect.x),
            top: f64::from(origin.y) + pixels(rect.y),
            width: pixels(rect.width),
            height: pixels(rect.height),
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        self.ask(Act::Focus)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.root().into())
    }
}

impl IInvokeProvider_Impl for NodeProvider_Impl {
    fn Invoke(&self) -> Result<()> {
        self.ask(Act::Click)
    }
}

impl IToggleProvider_Impl for NodeProvider_Impl {
    fn Toggle(&self) -> Result<()> {
        self.ask(Act::Click)
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        self.read(|node| toggle_state(node.telling.is_on))
    }
}

impl ISelectionItemProvider_Impl for NodeProvider_Impl {
    fn Select(&self) -> Result<()> {
        self.ask(Act::Select)
    }

    fn AddToSelection(&self) -> Result<()> {
        let (page, index) = self.find()?;
        if !may_add(&page.told.nodes, index) {
            return Err(error(UIA_E_INVALIDOPERATION));
        }
        self.ask(Act::Select)
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        self.ask_of_several(Act::Unselect)
    }

    fn IsSelected(&self) -> Result<BOOL> {
        self.read(|node| (node.telling.is_on == Some(true)).into())
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        let (page, index) = self.find()?;
        let nodes = &page.told.nodes;
        let around = nodes[index].parent.map(|parent| &nodes[parent]);
        let holds = |node: &&Node| matches!(node.telling.kind, Kind::Tabs | Kind::List);
        Ok(self.other(around.filter(holds).ok_or_else(nothing)?).into())
    }
}

impl ISelectionProvider_Impl for NodeProvider_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let (page, index) = self.find()?;
        let nodes = page.told.nodes.iter();
        let chosen = nodes
            .filter(|node| node.parent == Some(index) && node.telling.is_on == Some(true))
            .map(|node| IRawElementProviderSimple::from(self.other(node)));
        let chosen: Vec<_> = chosen.collect();
        let pointers: Vec<_> = chosen.iter().map(|it| it.as_raw().cast_const()).collect();
        array(VT_UNKNOWN, &pointers)
    }

    fn CanSelectMultiple(&self) -> Result<BOOL> {
        self.read(|node| node.telling.several.into())
    }

    fn IsSelectionRequired(&self) -> Result<BOOL> {
        // One tab is always open; of the parts of a drawing none may be picked.
        self.read(|node| (node.telling.kind == Kind::Tabs).into())
    }
}

impl IRangeValueProvider_Impl for NodeProvider_Impl {
    fn SetValue(&self, value: f64) -> Result<()> {
        let range = self.range()?;
        if !(range.min..=range.max).contains(&value) {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        self.ask(Act::Number(value))
    }

    fn Value(&self) -> Result<f64> {
        Ok(self.range()?.value)
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.read(|node| (!takes(node, &Act::Number(0.0))).into())
    }

    fn Maximum(&self) -> Result<f64> {
        Ok(self.range()?.max)
    }

    fn Minimum(&self) -> Result<f64> {
        Ok(self.range()?.min)
    }

    fn LargeChange(&self) -> Result<f64> {
        Ok(self.range()?.step)
    }

    fn SmallChange(&self) -> Result<f64> {
        Ok(self.range()?.step)
    }
}

impl IValueProvider_Impl for NodeProvider_Impl {
    fn SetValue(&self, value: &PCWSTR) -> Result<()> {
        // SAFETY: Windows passes a text that ends with a zero and lives during the call.
        let mut text =
            unsafe { value.to_string() }.map_err(|_| Error::from_hresult(E_INVALIDARG))?;
        let (page, index) = self.find()?;
        let node = &page.told.nodes[index];
        if takes(node, &Act::Text(String::new()))
            && let Some(draft) = node.draft
        {
            if text == node.telling.value {
                // It can show a unit that nobody types.
                draft.as_str().clone_into(&mut text);
            } else if draft.value_of(&text).is_none() {
                return Err(Error::from_hresult(E_INVALIDARG));
            }
        }
        self.ask(Act::Text(text))
    }

    fn Value(&self) -> Result<BSTR> {
        self.read(|node| BSTR::from(&*node.telling.value))
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.read(|node| (!takes(node, &Act::Text(String::new()))).into())
    }
}

impl IScrollItemProvider_Impl for NodeProvider_Impl {
    fn ScrollIntoView(&self) -> Result<()> {
        self.ask(Act::Reveal)
    }
}

/// What a node is for Windows.
pub(super) struct Properties {
    pub(super) kind: UIA_CONTROLTYPE_ID,
    pub(super) name: String,
    /// The level of a heading; 0 for all else.
    pub(super) level: u8,
    /// What can be asked of it: its state, also while it is disabled, and what the page
    /// takes now.
    pub(super) patterns: Vec<UIA_PATTERN_ID>,
}

/// Returns what `node` is for Windows.
pub(super) fn properties(node: &Node) -> Properties {
    let telling = &node.telling;
    let can_click = takes(node, &Act::Click);
    let (kind, state) = match telling.kind {
        Kind::Nothing => (UIA_GroupControlTypeId, None),
        Kind::Text | Kind::Heading(_) => (UIA_TextControlTypeId, None),
        // Windows knows no picture to click.
        Kind::Picture if !can_click => (UIA_ImageControlTypeId, None),
        // A part that can be chosen is an item; one that is only clicked is a button, as below.
        Kind::Part if telling.is_on.is_some() => {
            (UIA_ListItemControlTypeId, Some(UIA_SelectionItemPatternId))
        }
        Kind::Picture | Kind::Button | Kind::Part => (UIA_ButtonControlTypeId, None),
        Kind::Switch => (UIA_ButtonControlTypeId, Some(UIA_TogglePatternId)),
        Kind::Choice => (
            UIA_RadioButtonControlTypeId,
            Some(UIA_SelectionItemPatternId),
        ),
        Kind::Tabs => (UIA_TabControlTypeId, Some(UIA_SelectionPatternId)),
        Kind::Tab => (UIA_TabItemControlTypeId, Some(UIA_SelectionItemPatternId)),
        Kind::MenuItem => (
            UIA_MenuItemControlTypeId,
            telling.is_on.map(|_| UIA_SelectionItemPatternId),
        ),
        Kind::Slider => (UIA_SliderControlTypeId, None),
        Kind::Number | Kind::Field => (UIA_EditControlTypeId, None),
        Kind::List => (UIA_ListControlTypeId, Some(UIA_SelectionPatternId)),
    };
    let has_value = has_value(telling.kind);
    let name = if has_value || telling.value.is_empty() {
        telling.name.clone()
    } else if telling.name.is_empty() {
        telling.value.clone()
    } else {
        format!("{}, {}", telling.name, telling.value)
    };
    let patterns = [
        state,
        (can_click && (state.is_none() || matches!(telling.kind, Kind::MenuItem | Kind::Part)))
            .then_some(UIA_InvokePatternId),
        telling.range.map(|_| UIA_RangeValuePatternId),
        has_value.then_some(UIA_ValuePatternId),
        takes(node, &Act::Reveal).then_some(UIA_ScrollItemPatternId),
    ];
    Properties {
        kind,
        name,
        level: match telling.kind {
            Kind::Heading(level) => level,
            _ => 0,
        },
        patterns: patterns.into_iter().flatten().collect(),
    }
}

/// Returns whether something of this `kind` has a value for Windows. That of the others is a part
/// of their name: nobody would read it elsewhere.
pub(super) const fn has_value(kind: Kind) -> bool {
    matches!(kind, Kind::Slider | Kind::Number | Kind::Field)
}

/// Returns the value and the state of `node` as its patterns tell them.
pub(super) fn state_of(node: &Node) -> Vec<(UIA_PROPERTY_ID, VARIANT)> {
    let Telling {
        is_on,
        range,
        value,
        ..
    } = &node.telling;
    let patterns = properties(node).patterns.into_iter();
    let state = patterns.filter_map(|pattern| match pattern {
        UIA_TogglePatternId => {
            let value = toggle_state(*is_on).0.into();
            Some((UIA_ToggleToggleStatePropertyId, value))
        }
        UIA_SelectionItemPatternId => {
            let value = (*is_on == Some(true)).into();
            Some((UIA_SelectionItemIsSelectedPropertyId, value))
        }
        UIA_RangeValuePatternId => {
            let value = range.as_ref()?.value.into();
            Some((UIA_RangeValueValuePropertyId, value))
        }
        UIA_ValuePatternId => Some((UIA_ValueValuePropertyId, value.as_str().into())),
        _ => None,
    });
    state.collect()
}

const fn toggle_state(is_on: Option<bool>) -> ToggleState {
    match is_on {
        Some(true) => ToggleState_On,
        Some(false) => ToggleState_Off,
        None => ToggleState_Indeterminate,
    }
}

/// Returns whether the node at `index` can be chosen beside what is chosen in its container: in
/// a list that takes several, or in one that takes one while no other is chosen.
fn may_add(nodes: &[Node], index: usize) -> bool {
    let Some(around) = nodes[index].parent else {
        return false;
    };
    let is_other_chosen = || {
        let mut others = nodes.iter().enumerate();
        others.any(|(other, node)| {
            other != index && node.parent == Some(around) && node.telling.is_on == Some(true)
        })
    };
    let telling = &nodes[around].telling;
    telling.several || telling.kind == Kind::List && !is_other_chosen()
}

/// Returns whether the page takes `act` for `node`.
pub(super) fn takes(node: &Node, act: &Act) -> bool {
    let can = node.can;
    let is_used = can.click || can.focus || can.number || can.text;
    // The chosen one may take no click, and to choose it is no failure; nor is to drop what is
    // not chosen.
    let chosen = node.telling.is_on == Some(true);
    if (*act == Act::Select && chosen) || (*act == Act::Unselect && !chosen) {
        return true;
    }
    node.telling.enabled
        && match act {
            Act::Click | Act::Select | Act::Unselect => can.click,
            Act::Focus => can.focus,
            Act::Number(_) => can.number,
            Act::Text(_) => can.text,
            Act::Reveal => is_used,
        }
}

/// Returns the node that is in `direction` of the node `from`, or the first or the last one
/// of the whole page.
fn beside(nodes: &[Node], from: Option<usize>, direction: NavigateDirection) -> Option<usize> {
    let around = |index: usize| nodes[index].parent;
    match direction {
        NavigateDirection_FirstChild => (0..nodes.len()).find(|&it| around(it) == from),
        NavigateDirection_LastChild => (0..nodes.len()).rfind(|&it| around(it) == from),
        NavigateDirection_NextSibling => {
            let from = from?;
            (from + 1..nodes.len()).find(|&it| around(it) == around(from))
        }
        NavigateDirection_PreviousSibling => {
            let from = from?;
            (0..from).rfind(|&it| around(it) == around(from))
        }
        _ => None,
    }
}

/// Returns where the content of `hwnd` begins on the screen, in pixels.
fn origin(hwnd: HWND) -> Result<POINT> {
    let mut origin = POINT::default();
    // SAFETY: `origin` is a valid place for the result.
    unsafe { ClientToScreen(hwnd, &raw mut origin) }
        .ok()
        .map(|()| origin)
}

/// Returns an array of `kind` with what `items` point to, which belongs to the caller of the
/// provider then. It counts an interface itself, for which the item is its pointer.
fn array(kind: VARENUM, items: &[*const c_void]) -> Result<*mut SAFEARRAY> {
    let length = u32::try_from(items.len()).unwrap_or(u32::MAX);
    // SAFETY: plain call; the result is checked below.
    let array = unsafe { SafeArrayCreateVector(kind, 0, length) };
    if array.is_null() {
        return Err(Error::from_thread());
    }
    for (index, item) in (0..).zip(items) {
        // SAFETY: the array has this place, and every item is valid for its kind.
        let put = unsafe { SafeArrayPutElement(array, &raw const index, *item) };
        if let Err(err) = put {
            // SAFETY: nobody else knows the array yet.
            let _ = unsafe { SafeArrayDestroy(array) };
            return Err(err);
        }
    }
    Ok(array)
}

/// Returns what makes a question succeed with nothing: there is none.
fn nothing() -> Error {
    Error::empty()
}

#[cfg(test)]
mod tests {
    use mygearpanel_ui::widget::{Button, Switch};
    use mygearpanel_ui::{Element, Program, RecordingCanvas, Size, Theme};

    use super::*;

    /// Returns what the page says that shows only `view`.
    fn node(view: impl Fn() -> Element<u8> + 'static) -> Node {
        let mut program = Program::new(
            (),
            |(): &mut (), _| (),
            move |(): &()| view(),
            Theme::dark(),
        );
        program.resize(Size::new(400.0, 300.0), &mut RecordingCanvas::new());
        program.describe().nodes.remove(0)
    }

    #[test]
    fn switch_is_a_button_with_toggle() {
        let node = node(|| Element::from(Switch::new("", true).on_toggle(1)).told("Sidetone"));

        let it = properties(&node);

        assert_eq!(it.kind, UIA_ButtonControlTypeId);
        assert_eq!(it.name, "Sidetone");
        assert_eq!(it.patterns, [UIA_TogglePatternId, UIA_ScrollItemPatternId]);
    }

    #[test]
    fn key_of_a_drawing_is_an_item_that_can_be_chosen_and_clicked() {
        let mut node = node(|| Element::from(Button::primary("W").on_click(1)).key("w"));
        node.telling.kind = Kind::Part;
        node.telling.is_on = Some(false);

        let it = properties(&node);

        assert_eq!(it.kind, UIA_ListItemControlTypeId);
        assert_eq!(
            it.patterns[..2],
            [UIA_SelectionItemPatternId, UIA_InvokePatternId]
        );
    }

    #[test]
    fn list_has_a_selection_and_to_drop_what_is_not_chosen_is_no_failure() {
        let mut node = node(|| Element::from(Button::primary("W").on_click(1)).key("w"));
        node.telling.kind = Kind::List;

        assert!(properties(&node).patterns.contains(&UIA_SelectionPatternId));

        node.telling.is_on = Some(false);
        node.can.click = false;
        assert!(takes(&node, &Act::Unselect));
        node.telling.is_on = Some(true);
        assert!(!takes(&node, &Act::Unselect));
    }

    #[test]
    fn part_can_be_added_to_a_list_that_takes_one_while_nothing_else_is_chosen() {
        let part = |kind, is_on| {
            let mut node = node(|| Element::from(Button::primary("W").on_click(1)).key("w"));
            node.telling.kind = kind;
            node.telling.is_on = is_on;
            node
        };
        let page = |kind, several, chosen: [bool; 2]| {
            let mut around = part(kind, None);
            around.telling.several = several;
            let parts = chosen.map(|is_on| Node {
                parent: Some(0),
                ..part(Kind::Part, Some(is_on))
            });
            [around].into_iter().chain(parts).collect::<Vec<_>>()
        };

        assert!(may_add(&page(Kind::List, false, [false, false]), 1));
        assert!(may_add(&page(Kind::List, false, [true, false]), 1));
        assert!(!may_add(&page(Kind::List, false, [false, true]), 1));
        assert!(may_add(&page(Kind::List, true, [false, true]), 1));
        assert!(!may_add(&page(Kind::Tabs, false, [false, false]), 1));
    }

    #[test]
    fn chosen_menu_item_tells_its_state_and_can_be_invoked() {
        let item = |is_on| {
            let mut node = node(|| Element::from(Button::primary("Work").on_click(1)));
            node.telling.kind = Kind::MenuItem;
            node.telling.is_on = is_on;
            properties(&node).patterns
        };

        let chosen = [
            UIA_SelectionItemPatternId,
            UIA_InvokePatternId,
            UIA_ScrollItemPatternId,
        ];
        assert_eq!(item(Some(true)), chosen);
        assert_eq!(item(None), [UIA_InvokePatternId, UIA_ScrollItemPatternId]);
    }

    #[test]
    fn disabled_control_offers_no_invoke() {
        let patterns = |button: Button<u8>| {
            let node = node(move || button.clone().into());
            properties(&node).patterns
        };

        let enabled = patterns(Button::primary("Open").on_click(1));
        assert_eq!(enabled, [UIA_InvokePatternId, UIA_ScrollItemPatternId]);
        assert_eq!(patterns(Button::primary("Open")), []);
    }

    #[test]
    fn disabled_switch_still_tells_its_state_and_takes_nothing() {
        let node = node(|| Element::from(Switch::new("", true)).told("Sidetone"));

        assert_eq!(properties(&node).patterns, [UIA_TogglePatternId]);
        assert!(!takes(&node, &Act::Click));
    }

    #[test]
    fn value_that_windows_has_no_place_for_is_told_with_the_name() {
        let node = node(|| {
            let button = Element::from(Button::primary("K100").on_click(1));
            button.told_value("Battery 80%")
        });

        let it = properties(&node);

        assert_eq!(it.name, "K100, Battery 80%");
        assert!(!it.patterns.contains(&UIA_ValuePatternId));
    }
}
