//! What a keyboard looks like: where its keys and lights are.

use crate::control::PartId;

mod full_size;

pub use full_size::FullSizeKeys;

/// A place on a drawing of a keyboard, in hundredths of the width of a letter
/// key, from the top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Distance from the left.
    pub x: u16,
    /// Distance from the top.
    pub y: u16,
    /// Width.
    pub width: u16,
    /// Height.
    pub height: u16,
}

impl Place {
    /// Tells whether `other` has a point in common with this place; places
    /// side by side have none.
    #[must_use]
    pub const fn overlaps(self, other: Self) -> bool {
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }
}

/// What kind of part a [`KeyboardPart`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    /// A key or a button.
    Key,
    /// A key that works inside the keyboard only, such as Fn.
    Fixed,
    /// A light that is no key, such as a logo.
    Light,
    /// A piece of the light around the keyboard.
    Edge,
    /// A roller that is turned, without a light: that for the volume.
    Roller,
}

/// What a part is called when nothing that everybody knows is printed on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartName {
    /// The button that changes the profile.
    Profile,
    /// The control wheel.
    Wheel,
    /// The light around the control wheel.
    WheelRing,
    /// The button that locks shortcuts of Windows.
    Lock,
    /// The logo.
    Logo,
    /// The key that opens the calculator.
    Calculator,
    /// The button that mutes the sound.
    Mute,
    /// The key that makes the sound quieter.
    VolumeDown,
    /// The key that makes the sound louder.
    VolumeUp,
    /// The button that stops the music.
    Stop,
    /// The button for the previous track.
    Previous,
    /// The button that starts and pauses the music.
    Play,
    /// The button for the next track.
    Next,
    /// The roller that changes the volume.
    VolumeRoller,
}

/// The text on a part of a drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartLabel {
    /// What is printed on it, the same in every language; empty for a part
    /// without a label.
    Printed(&'static str),
    /// What it is; the app has the word for it.
    Named(PartName),
}

/// One part of a keyboard that can have a color of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyboardPart {
    /// Which part it is.
    pub id: PartId,
    /// How many lights it has, numbered from `id` on.
    pub lights: u8,
    /// Whether it is a key.
    pub kind: PartKind,
    /// The text on it.
    pub label: PartLabel,
    /// Where it is.
    pub place: Place,
    /// Shorter forms of a printed label, the longest first, for a drawing too narrow for
    /// the label.
    pub short: &'static [&'static str],
}

impl KeyboardPart {
    /// Creates a key with one light and `label` printed on it.
    #[must_use]
    pub const fn key(id: u8, label: &'static str, x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            id: PartId(id),
            lights: 1,
            kind: PartKind::Key,
            label: PartLabel::Printed(label),
            place: Place {
                x,
                y,
                width,
                height,
            },
            short: &[],
        }
    }

    /// Returns the key with shorter forms of its label, the longest first.
    #[must_use]
    pub const fn shorter(mut self, short: &'static [&'static str]) -> Self {
        self.short = short;
        self
    }

    /// Creates a part without a light that is called `name`.
    #[must_use]
    pub const fn unlit(id: u8, kind: PartKind, name: PartName, place: Place) -> Self {
        Self {
            id: PartId(id),
            lights: 0,
            kind,
            label: PartLabel::Named(name),
            place,
            short: &[],
        }
    }
}

/// What a keyboard looks like, for the drawing on its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyboardLayout {
    /// Width and height of the drawing, in the unit of [`Place`].
    pub size: (u16, u16),
    /// Every part, row by row. The rows are kept apart so a driver can put a
    /// keyboard together from rows that others share.
    pub rows: &'static [&'static [KeyboardPart]],
    /// The keys and rollers without a light, each with `lights: 0`. They are on the
    /// drawing of the keys and not among [`parts`](Self::parts), so whatever colors
    /// lights does not see them.
    pub unlit: &'static [KeyboardPart],
    /// Whether what the `unlit` parts send was seen on a real keyboard.
    pub is_unlit_tried: bool,
    /// The small screen on it, if it has one.
    pub screen: Option<Place>,
    /// The keys without a meaning of their own (G keys), in their order.
    pub macro_keys: &'static [PartId],
    /// The button in the middle of the control wheel.
    pub wheel_button: Option<PartId>,
    /// The button that locks shortcuts of Windows.
    pub lock_button: Option<PartId>,
    /// The button that changes the profile.
    pub profile_button: Option<PartId>,
    /// Whether it has a control wheel.
    pub has_wheel: bool,
}

impl KeyboardLayout {
    /// Returns every part, row by row.
    pub fn parts(&self) -> impl Iterator<Item = &'static KeyboardPart> + use<> {
        self.rows.iter().copied().flatten()
    }

    /// Tells whether `part` types nothing by itself.
    #[must_use]
    pub fn is_silent(&self, part: PartId) -> bool {
        let buttons = [self.wheel_button, self.lock_button, self.profile_button];
        self.macro_keys.contains(&part) || buttons.contains(&Some(part))
    }
}
