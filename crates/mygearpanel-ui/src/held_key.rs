//! The keys that the user holds down on a keyboard, for a drawing that shows them.
//!
//! A key is its place on the keyboard ([`ScanCode`]), not what it types. Which keys are
//! down stays in [`Program`](crate::Program): the model never hears of it, and no
//! `Debug` output shows it. A page can only ask to be told when two keys that it names were
//! down together (`Element::on_held_together`), or take every key for a while
//! (`Element::on_raw_key`).

use std::fmt;
use std::time::Duration;

/// How long a part of a drawing stays down at least once it went down, for a click or a
/// short tap. Under 150 ms also when the timer of the window is a little late.
pub(crate) const CLICK_TIME: Duration = Duration::from_millis(120);

/// How far a key or another part of a drawing sinks while it is down, in DIPs.
pub(crate) const SINK: f32 = 2.0;

/// The place of a key on a keyboard, the same in every language: the scan code that
/// Windows gives with a key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ScanCode(u16);

impl ScanCode {
    /// Creates the scan code `code` without a prefix.
    #[must_use]
    pub const fn new(code: u8) -> Self {
        Self(code as u16)
    }

    /// Creates the scan code `code` with the prefix 0xE0, e.g. of the right Ctrl key,
    /// whose code is that of the left one otherwise.
    #[must_use]
    pub const fn extended(code: u8) -> Self {
        Self(0xE000 | code as u16)
    }
}

/// Without the code: it may be of a key that the user types.
impl fmt::Debug for ScanCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ScanCode")
    }
}

/// What happened to a key of the keyboard.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HeldKey {
    /// It went down.
    Down(ScanCode),
    /// It came up.
    Up {
        /// Which key.
        key: ScanCode,
        /// How long it was down.
        after: Duration,
    },
    /// It was reported as down, but nobody pressed it.
    NeverDown(ScanCode),
    /// It was reported as up, but nobody let it go.
    NeverUp(ScanCode),
    /// These two were down together for a while, not only for a moment as when one is
    /// pressed just before the other is let go. It comes when one of them is let go.
    Together([ScanCode; 2]),
    /// Nobody tells any more when the keys that are down come up.
    AllLost,
}

/// Without the key: the user may be typing.
impl fmt::Debug for HeldKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HeldKey")
    }
}

/// Two keys of which a page asks to be told when they were down together.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct AskedKeys {
    keys: [ScanCode; 2],
    /// With another one it counts anew.
    pub number: u64,
}

impl AskedKeys {
    /// Creates the question about `keys`.
    pub const fn new(keys: [ScanCode; 2]) -> Self {
        Self { keys, number: 0 }
    }

    /// Tells whether it is about `key` and another one.
    pub fn has(&self, key: ScanCode) -> bool {
        self.keys.contains(&key)
    }

    /// Tells whether it is about `keys`, in either order.
    pub fn are(&self, [first, second]: [ScanCode; 2]) -> bool {
        self.keys == [first, second] || self.keys == [second, first]
    }
}

/// The keys that went down while a page asked for them, each with the question. One that is
/// let go stays until it goes down again: that it was held together is told after that.
#[derive(Default)]
pub(crate) struct CountedKeys(Vec<(ScanCode, AskedKeys)>);

impl CountedKeys {
    /// Takes `change` in; `asked` returns what the page asks about a key.
    pub fn apply(&mut self, change: HeldKey, asked: impl Fn(ScanCode) -> Option<AskedKeys>) {
        match change {
            HeldKey::Down(key) => {
                self.remove(key);
                self.0.extend(asked(key).map(|asked| (key, asked)));
            }
            HeldKey::NeverDown(key) => self.remove(key),
            HeldKey::AllLost => self.0.clear(),
            // One that comes up still counts.
            HeldKey::Up { .. } | HeldKey::NeverUp(_) | HeldKey::Together(_) => {}
        }
    }

    /// Forgets the keys that the page does not ask for any more as it did.
    pub fn retain(&mut self, is_asked: impl Fn(&AskedKeys) -> bool) {
        self.0.retain(|(_, asked)| is_asked(asked));
    }

    /// Tells whether both keys of `asked` count for it.
    pub fn has(&self, asked: &AskedKeys) -> bool {
        asked
            .keys
            .iter()
            .all(|key| self.0.contains(&(*key, *asked)))
    }

    fn remove(&mut self, key: ScanCode) {
        self.0.retain(|(counted, _)| *counted != key);
    }
}

/// The keys that a drawing shows as down.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct HeldKeys(Vec<Shown>);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Shown {
    key: ScanCode,
    /// When it comes up on the drawing, in the time of the program; `None` while the
    /// user holds it.
    until: Option<Duration>,
}

impl HeldKeys {
    /// Takes `change` in at the time `now`.
    pub fn apply(&mut self, change: HeldKey, now: Duration) {
        match change {
            HeldKey::Down(key) | HeldKey::NeverUp(key) => {
                self.remove(key);
                self.0.push(Shown { key, until: None });
            }
            HeldKey::Up { key, after } => {
                let left = CLICK_TIME.saturating_sub(after);
                let mut held = self.0.iter_mut();
                if left.is_zero() {
                    self.remove(key);
                } else if let Some(shown) =
                    held.find(|shown| shown.key == key && shown.until.is_none())
                {
                    shown.until = Some(now.saturating_add(left));
                }
            }
            HeldKey::NeverDown(key) => self.remove(key),
            // Both were told already.
            HeldKey::Together(_) => {}
            HeldKey::AllLost => self.0.clear(),
        }
    }

    /// Lets the keys come up that stay down only to be seen after a short tap: no timer
    /// brings them up.
    pub fn end_taps(&mut self) {
        self.0.retain(|shown| shown.until.is_none());
    }

    fn remove(&mut self, key: ScanCode) {
        self.0.retain(|shown| shown.key != key);
    }

    /// Lets the keys come up whose time is over at `now`, and those that came up on the
    /// keyboard and are not `in_view` any more. Returns when the next one is due.
    pub fn move_on(
        &mut self,
        now: Duration,
        in_view: impl Fn(ScanCode) -> bool,
    ) -> Option<Duration> {
        self.0.retain(|shown| {
            let is_due = |until| until <= now || !in_view(shown.key);
            !shown.until.is_some_and(is_due)
        });
        let ends = self.0.iter().filter_map(|shown| shown.until);
        ends.min().map(|until| until.saturating_sub(now))
    }

    /// Returns the keys that are down.
    pub fn keys(&self) -> Vec<ScanCode> {
        self.0.iter().map(|shown| shown.key).collect()
    }

    /// Returns the keys that are different in `other`.
    pub fn changed_in<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = ScanCode> {
        let gone = self.0.iter().filter(|shown| !other.0.contains(shown));
        let new = other.0.iter().filter(|shown| !self.0.contains(shown));
        gone.chain(new).map(|shown| shown.key)
    }

    /// Returns the key that the user pressed last, of those still held. The repeats of a
    /// key come from this one.
    pub fn last(&self) -> Option<ScanCode> {
        let mut held = self.0.iter().filter(|shown| shown.until.is_none());
        held.next_back().map(|shown| shown.key)
    }

    /// Tells whether `key` is down.
    pub fn has(&self, key: ScanCode) -> bool {
        self.0.iter().any(|shown| shown.key == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: ScanCode = ScanCode::new(0x1D);

    #[test]
    fn scan_code_tells_the_keys_with_a_prefix_from_the_others() {
        assert_ne!(KEY, ScanCode::extended(0x1D));
        assert_eq!(ScanCode::extended(0x1D), ScanCode::extended(0x1D));
    }

    #[test]
    fn held_keys_know_no_release_of_a_key_that_is_up() {
        let mut held = HeldKeys::default();
        let up = HeldKey::Up {
            key: KEY,
            after: Duration::ZERO,
        };

        held.apply(up, Duration::ZERO);
        assert_eq!(held.keys(), []);

        // The second release does not hold it down for longer.
        held.apply(HeldKey::Down(KEY), Duration::ZERO);
        held.apply(up, Duration::ZERO);
        held.apply(up, CLICK_TIME / 2);
        assert_eq!(held.move_on(CLICK_TIME, |_| true), None);
        assert_eq!(held.keys(), []);
    }
}
