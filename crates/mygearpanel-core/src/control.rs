//! Control by the computer: a device whose lights a program runs, for as long
//! as the program does, and its keys and extra buttons where it hands them over.

use std::fmt;
use std::time::Duration;

use crate::{Error, Result, RgbColor};

/// How many parts a [`LightFrame`] has room for.
const PART_COUNT: usize = 256;

/// A key, button or light of a device.
///
/// Keys that type have the number of their HID usage on the keyboard page
/// (`4` is A). The driver chooses the numbers of all other parts and never
/// changes them, because they are saved with the user's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PartId(pub u8);

/// What the user did with a button or wheel of a device the computer
/// controls.
///
/// It must never reach a log or a file: together these events tell what the
/// user types. [`fmt::Debug`] therefore leaves the part out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// This button went down.
    Down(PartId),
    /// This button went up.
    Up(PartId),
    /// The wheel turned by this many steps; positive is clockwise.
    Wheel(i32),
    /// This key went down and types by itself. It is only told after
    /// [`ComputerControl::watch_typing`] and must cause nothing in Windows.
    Typed(PartId),
    /// This key, which types by itself, went up. It is only told after
    /// [`ComputerControl::watch_releases`] and must cause nothing in Windows.
    Released(PartId),
}

impl fmt::Debug for InputEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InputEvent")
    }
}

/// One color for each light of a device.
///
/// # Examples
///
/// ```
/// use mygearpanel_core::{LightFrame, PartId, RgbColor};
///
/// let blue = RgbColor::new(0, 0, 255);
/// let red = RgbColor::new(255, 0, 0);
/// let mut frame = LightFrame::filled(blue);
/// frame.set(PartId(4), red);
///
/// assert_eq!(frame.color(PartId(4)), red);
/// assert_eq!(frame.color(PartId(5)), blue);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightFrame([RgbColor; PART_COUNT]);

impl LightFrame {
    /// Returns a frame with `color` on every light.
    #[must_use]
    pub const fn filled(color: RgbColor) -> Self {
        Self([color; PART_COUNT])
    }

    /// Returns the color of `part`.
    #[must_use]
    pub fn color(&self, part: PartId) -> RgbColor {
        self.0[usize::from(part.0)]
    }

    /// Changes the color of `part`.
    pub fn set(&mut self, part: PartId, color: RgbColor) {
        self.0[usize::from(part.0)] = color;
    }
}

/// A shortcut of Windows that a keyboard can keep from working, so a slip in a
/// game does not leave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Shortcut {
    /// The Windows keys.
    WindowsKey,
    /// Alt+Tab.
    AltTab,
    /// Alt+F4.
    AltF4,
    /// Shift+Tab.
    ShiftTab,
}

impl Shortcut {
    /// Every shortcut in the order of the page.
    pub const ALL: [Self; 4] = [Self::WindowsKey, Self::AltTab, Self::AltF4, Self::ShiftTab];
}

/// What a program can run on a device besides its lights
/// ([`ComputerControl::control_capabilities`]).
///
/// The default is a device whose lights are all there is.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a fact of its own"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ControlCapabilities {
    /// It reports the keys that type ([`ComputerControl::watch_typing`],
    /// [`ComputerControl::watch_releases`]).
    pub typing: bool,
    /// It hands over its keys, extra buttons and wheel
    /// ([`ComputerControl::take_keys`]). Every key of its layout that Windows does not hear of
    /// ([`PartKind::Key`](crate::PartKind::Key), such as a G key) and the wheel are then
    /// reported as [`InputEvent`]s without being asked for, while the computer is in control.
    pub keys: bool,
    /// It reports also the keys that work only inside it
    /// ([`PartKind::Fixed`](crate::PartKind::Fixed), such as Fn), as the extra buttons. Needs
    /// `keys`. Say so only if a recording or a trial shows it: the test of the keys takes such a
    /// key that never arrives for a broken one.
    pub fixed_keys: bool,
    /// It can keep shortcuts of Windows from working
    /// ([`ComputerControl::lock_shortcuts`]). Needs `keys`: the lock is switched
    /// with one of them.
    pub shortcut_lock: bool,
}

/// The part of a driver that runs a device from the computer
/// ([`Device::computer_control`](crate::Device::computer_control)).
///
/// Every such device shows a [`LightFrame`]. What else it can do is told by
/// [`Self::control_capabilities`]; the methods for that have a default for
/// devices without it.
///
/// While the computer is in control, a device that hands over its keys does
/// nothing with its extra buttons itself. It reports them as
/// [`DeviceEvent::Input`](crate::DeviceEvent::Input).
pub trait ComputerControl {
    /// Returns what a program can run on the device besides its lights.
    ///
    /// A driver that reports one of them overrides its methods:
    /// [`Self::watch_typing`] and [`Self::watch_releases`] for `typing`,
    /// [`Self::take_keys`] and [`Self::may_have_silent_keys`] for `keys`, and
    /// [`Self::lock_shortcuts`] for `shortcut_lock`.
    fn control_capabilities(&self) -> ControlCapabilities;

    /// Returns how often [`Self::keep_alive`] must be called at least while
    /// the computer is in control, or `None` if the device needs no sign of
    /// life. A driver that returns `Some` overrides [`Self::keep_alive`].
    fn keep_alive_every(&self) -> Option<Duration>;

    /// Takes the control; does nothing if the computer has it already.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if the device did not hand it over.
    fn start(&mut self) -> Result<()>;

    /// Gives the control back to the device; does nothing if the device has
    /// it already. All keys type again, and the lock of
    /// [`Self::lock_shortcuts`] is off, unless the device does not answer. It
    /// takes only a moment also then, because the app waits for it at its end.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn stop(&mut self) -> Result<()>;

    /// Tells the device that the computer is still there. Returns whether the
    /// computer is still in control; if not, [`Self::start`] takes it again. The
    /// default is for a device that needs no sign of life.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn keep_alive(&mut self) -> Result<bool> {
        Ok(true)
    }

    /// Shows `frame` on the lights until the next one.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`](crate::Error::Protocol) if the computer is
    /// not in control, or a transport/protocol error if talking to the device
    /// fails.
    fn show(&mut self, frame: &LightFrame) -> Result<()>;

    /// Keeps `keys` from typing, until the next call or [`Self::stop`]. They
    /// are reported as [`InputEvent`]s instead, like the extra buttons. All
    /// other keys type and are not reported, except by [`Self::watch_typing`]. A
    /// key that is held during the call is reported from its next press on.
    ///
    /// Returns which of `keys` typed until now and are down, or may be down
    /// because the device has not told yet: Windows got their press and will
    /// not hear their release. After a call without an answer the next one
    /// returns them too.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`](crate::Error::Protocol) if the computer is
    /// not in control or the device refuses it; the same keys type as before
    /// then. Returns a transport error if talking to the device fails. The
    /// default always refuses.
    fn take_keys(&mut self, _keys: &[PartId]) -> Result<Vec<PartId>> {
        Err(Error::Protocol {
            message: "the device does not hand over its keys".to_owned(),
        })
    }

    /// Tells whether some keys may not type now, also after [`Self::stop`]: it took
    /// keys, or the reply to that was lost, and it did not take back all of them
    /// since. It knows only what was done through this handle. The default is
    /// `false`.
    fn may_have_silent_keys(&self) -> bool {
        false
    }

    /// Reports, while `is_on`, also the presses of the keys that type
    /// ([`InputEvent::Typed`]), until [`Self::stop`]. They still type, and
    /// [`Self::take_keys`] works as before. A key that is held during the call
    /// is reported from its next press on.
    ///
    /// It is off until this is called, because these presses tell what the
    /// user types. The default does nothing.
    fn watch_typing(&mut self, _is_on: bool) {}

    /// Reports from now on also when one of `keys` goes up that types
    /// ([`InputEvent::Released`]), and no others, until the next call or
    /// [`Self::stop`]. It is for the few keys that switch something in Windows;
    /// what the user types with the others stays unknown. The default does
    /// nothing.
    fn watch_releases(&mut self, _keys: &[PartId]) {}

    /// Keeps `shortcuts` from working, and no others, until the next call or
    /// [`Self::stop`]. That brings back the shortcuts the device had for its
    /// lock, but always leaves the lock off: after a crash our own lock would
    /// be taken for one of the user, and a dead Windows key is worse than a
    /// lock to press again.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`](crate::Error::Protocol) if the computer is
    /// not in control, or a transport/protocol error if talking to the device
    /// fails. The default always refuses.
    fn lock_shortcuts(&mut self, _shortcuts: &[Shortcut]) -> Result<()> {
        Err(Error::Protocol {
            message: "the device has no shortcut lock".to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_event_debug_does_not_name_the_part() {
        for event in [InputEvent::Down(PartId(4)), InputEvent::Typed(PartId(4))] {
            assert_eq!(format!("{event:?}"), "InputEvent");
        }
    }

    #[test]
    fn light_frame_set_changes_one_part_only() {
        let mut frame = LightFrame::filled(RgbColor::new(1, 2, 3));

        frame.set(PartId(255), RgbColor::new(9, 9, 9));

        assert_eq!(frame.color(PartId(255)), RgbColor::new(9, 9, 9));
        assert_eq!(frame.color(PartId(254)), RgbColor::new(1, 2, 3));
    }
}
