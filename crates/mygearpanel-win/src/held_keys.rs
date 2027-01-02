//! Which keys are down, from the key messages of our own window.
//!
//! Windows does not tell everything: some releases never come, with `AltGr` comes a left
//! Ctrl that nobody pressed, and with Num Lock on Shift comes up for a key of the number
//! pad. [`KeyReader`] makes up for that, so that no key stays down on a drawing. What is
//! held stays here and in the program: it is never logged. Only a page that asks for every
//! key gets them ([`raw_key`]).

use std::mem;
use std::time::{Duration, Instant};

use mygearpanel_ui::{HeldKey, RawKey, RawKeyChange, ScanCode};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CLEAR, VK_DELETE, VK_DOWN, VK_END, VK_F4, VK_HOME, VK_INSERT, VK_LEFT,
    VK_LSHIFT, VK_NEXT, VK_NUMLOCK, VK_PACKET, VK_PRIOR, VK_PROCESSKEY, VK_RIGHT, VK_RSHIFT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    WM_CHAR, WM_DEADCHAR, WM_KEYDOWN, WM_KEYUP, WM_SYSCHAR, WM_SYSDEADCHAR, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

use crate::user_input::{is_extended, scan_code};

const LEFT_SHIFT: ScanCode = ScanCode::new(0x2A);
const RIGHT_SHIFT: ScanCode = ScanCode::new(0x36);
const LEFT_CTRL: ScanCode = ScanCode::new(0x1D);
const RIGHT_CTRL: ScanCode = ScanCode::extended(0x1D);
const LEFT_ALT: ScanCode = ScanCode::new(0x38);
const RIGHT_ALT: ScanCode = ScanCode::extended(0x38);
const LEFT_WINDOWS: ScanCode = ScanCode::extended(0x5B);
const RIGHT_WINDOWS: ScanCode = ScanCode::extended(0x5C);
const PRINT_SCREEN: ScanCode = ScanCode::extended(0x37);
const PAUSE: ScanCode = ScanCode::new(0x45);
const NUM_LOCK: ScanCode = ScanCode::extended(0x45);

/// How long two keys must be down together before it is told, in milliseconds. A
/// keyboard that lets one key go for the other does that in much less.
const TOGETHER_TIME: u32 = 100;

/// What a key message says.
#[derive(Clone, Copy)]
pub(crate) struct KeyStroke {
    key: ScanCode,
    /// What Windows makes of the key now.
    code: u16,
    is_down: bool,
    /// Whether Windows took it for down before.
    was_down: bool,
    /// The time of the message, in milliseconds.
    time: u32,
    /// Whether Num Lock was on then.
    is_num_lock_on: bool,
}

impl KeyStroke {
    /// Reads the message `msg` with its `time`; `None` if it is about no key.
    /// `is_num_lock_on` tells how Num Lock is at this message.
    // Bits of `lparam`: 16 to 23 the scan code, 24 its prefix, 30 the state before.
    pub fn read(
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        time: u32,
        is_num_lock_on: bool,
    ) -> Option<Self> {
        let is_down = match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN => true,
            WM_KEYUP | WM_SYSKEYUP => false,
            _ => return None,
        };
        let code = u16::try_from(wparam.0).ok()?;
        // Text that a program typed, without a key.
        if code == VK_PACKET.0 {
            return None;
        }
        let (scan, flags) = scan_of(lparam);
        let has_prefix = flags & 1 != 0;
        let (scan, has_prefix) = if scan == 0 {
            // From a program, or a media key that is no key of the keyboard for Windows.
            let scan = u8::try_from(scan_code(code)).ok()?;
            (scan, has_prefix || is_extended(code))
        } else {
            (scan, has_prefix)
        };
        Some(Self {
            key: place_of(code, scan, has_prefix)?,
            code,
            is_down,
            was_down: flags & (1 << 6) != 0,
            time,
            is_num_lock_on,
        })
    }

    /// Returns which key it is.
    pub const fn key(self) -> ScanCode {
        self.key
    }

    /// Tells whether it is a press of a Windows key, also one repeated while it is held.
    pub fn is_windows_press(self) -> bool {
        self.is_down && matches!(self.key, LEFT_WINDOWS | RIGHT_WINDOWS)
    }

    /// Tells whether it is a press on the number pad that does what the key does without Num
    /// Lock although that is on: Shift is held with it.
    fn is_pad_with_hidden_shift(self) -> bool {
        let codes = [
            VK_HOME, VK_UP, VK_PRIOR, VK_LEFT, VK_CLEAR, VK_RIGHT, VK_END, VK_DOWN, VK_NEXT,
            VK_INSERT, VK_DELETE,
        ];
        // The other keys that do the same have the prefix.
        let is_on_pad = (0x47..=0x53).any(|scan| self.key == ScanCode::new(scan));
        self.is_down
            && self.is_num_lock_on
            && is_on_pad
            && codes.iter().any(|code| code.0 == self.code)
    }

    /// Returns the time of the message, in milliseconds.
    pub const fn time(self) -> u32 {
        self.time
    }
}

/// Returns the scan code in the `lparam` of a message about a key, and its flags.
fn scan_of(lparam: LPARAM) -> (u8, u8) {
    let [_, _, scan, flags, ..] = lparam.0.to_le_bytes();
    (scan, flags)
}

/// Returns the key of which a message with this `lparam` is a character; `None` if it does
/// not say that.
pub(crate) fn key_of_character(lparam: LPARAM) -> Option<ScanCode> {
    let (scan, flags) = scan_of(lparam);
    place_of(0, scan, flags & 1 != 0)
}

/// Tells whether `msg` is a character that Windows made of a key.
pub(crate) const fn is_character(msg: u32) -> bool {
    matches!(msg, WM_CHAR | WM_DEADCHAR | WM_SYSCHAR | WM_SYSDEADCHAR)
}

/// Tells whether the key message is Alt+F4.
pub(crate) const fn is_alt_f4(msg: u32, wparam: WPARAM) -> bool {
    msg == WM_SYSKEYDOWN && wparam.0 == VK_F4.0 as usize
}

/// Turns the times of key messages into ours. The window may be busy when a key is
/// pressed, so the time at which it reads the message says less.
#[derive(Default)]
pub(crate) struct MessageClock(Option<(u32, Instant)>);

impl MessageClock {
    /// Returns when a message with the time `time` was sent, if the first one asked about
    /// was sent when it was read. `now` is when this one is read.
    pub fn at(&mut self, time: u32, now: Instant) -> Instant {
        let (first, start) = *self.0.get_or_insert((time, now));
        // It starts again from 0 after 49 days.
        let since = time.wrapping_sub(first).cast_signed();
        start + Duration::from_millis(u64::try_from(since).unwrap_or(0))
    }
}

/// Returns `change`, which was `at` this time, for a page that takes every key; `None` for
/// what says nothing new about one.
pub(crate) const fn raw_key(change: HeldKey, at: Instant) -> Option<RawKey> {
    let (key, change) = match change {
        HeldKey::Down(key) => (key, RawKeyChange::Down),
        HeldKey::Up { key, .. } => (key, RawKeyChange::Up),
        HeldKey::NeverDown(key) => (key, RawKeyChange::NeverDown),
        HeldKey::NeverUp(key) => (key, RawKeyChange::NeverUp),
        HeldKey::Together(_) | HeldKey::AllLost => return None,
    };
    Some(RawKey { key, change, at })
}

/// Returns the key with this virtual-key `code` and this scan code: always the same for
/// one key, whatever is held with it.
fn place_of(code: u16, scan: u8, has_prefix: bool) -> Option<ScanCode> {
    Some(match (scan, has_prefix) {
        (0, _) => return None,
        // Pause has the same one without the prefix.
        _ if code == VK_NUMLOCK.0 => NUM_LOCK,
        // With Ctrl.
        (0x46, true) => PAUSE,
        // With Alt.
        (0x54, false) => PRINT_SCREEN,
        (0x36, _) => RIGHT_SHIFT,
        (scan, true) => ScanCode::extended(scan),
        (scan, false) => ScanCode::new(scan),
    })
}

fn is_shift(key: ScanCode) -> bool {
    matches!(key, LEFT_SHIFT | RIGHT_SHIFT)
}

/// Returns the same modifier on the other side of the keyboard.
fn twin_of(key: ScanCode) -> Option<ScanCode> {
    let twins = [
        (LEFT_SHIFT, RIGHT_SHIFT),
        (LEFT_CTRL, RIGHT_CTRL),
        (LEFT_ALT, RIGHT_ALT),
    ];
    twins.into_iter().find_map(|(left, right)| match key {
        _ if key == left => Some(right),
        _ if key == right => Some(left),
        _ => None,
    })
}

/// A key that is down.
#[derive(Clone)]
struct Held {
    key: ScanCode,
    /// The virtual-key code to ask Windows about it.
    code: u16,
    /// The time of its message.
    time: u32,
    since: Instant,
    /// Whether a page took it that took every key. Until it comes up it does nothing.
    is_taken: bool,
    /// The key of the number pad for which Windows says that this Shift is up.
    hidden_for: Option<ScanCode>,
}

impl Held {
    /// Tells whether Windows says that the key is up. `is_down` tells about a virtual-key
    /// code.
    fn is_up(&self, is_down: impl Fn(u16) -> bool) -> bool {
        // An input method hides which key it took.
        self.code != VK_PROCESSKEY.0 && self.hidden_for.is_none() && !is_down(self.code)
    }
}

/// The keys that are down in our window.
#[derive(Default)]
pub(crate) struct KeyReader {
    held: Vec<Held>,
    /// The Shift keys that the last message let go, with its time.
    released_shifts: Option<(u32, Vec<Held>)>,
}

impl KeyReader {
    /// Returns what `stroke` changes `now`, with what [`KeyReader::check`] finds.
    pub fn read(
        &mut self,
        stroke: KeyStroke,
        now: Instant,
        is_down: impl Fn(u16) -> bool,
    ) -> Vec<HeldKey> {
        let released = self.released_shifts.take();
        // Windows presses a hidden Shift again right after the key of the number pad.
        if !is_shift(stroke.key) {
            self.show_shifts();
        }
        // The key of the stroke itself is told by the stroke.
        if stroke.is_down {
            // They came up before it went down.
            let key = stroke.key;
            let mut changes =
                self.release_where(now, |held| held.key != key && held.is_up(&is_down));
            if let Some((_, shifts)) = released.filter(|&(time, _)| time == stroke.time)
                && stroke.is_pad_with_hidden_shift()
            {
                changes.extend(self.hold_again(shifts, stroke.key));
            }
            changes.extend(self.press(stroke, now));
            changes
        } else {
            if is_shift(stroke.key) {
                self.note_released_shifts(released, stroke.time);
            }
            let together = self.together_with(stroke, &is_down);
            let mut changes = self.release(stroke.key, now);
            changes.extend(together);
            changes.extend(self.release_where(now, |held| held.is_up(&is_down)));
            changes
        }
    }

    /// Notes which Shift keys a message with this `time` lets go. `before` is what the one
    /// before it did: with both held there are two.
    fn note_released_shifts(&mut self, before: Option<(u32, Vec<Held>)>, time: u32) {
        let mut shifts = match before {
            Some((at, shifts)) if at == time => shifts,
            _ => Vec::new(),
        };
        let held = self.held.iter().filter(|held| is_shift(held.key));
        shifts.extend(held.cloned());
        self.released_shifts = Some((time, shifts));
    }

    /// Holds `shifts` again, which nobody let go: with Num Lock on, Windows lets Shift go
    /// right before the key `pad` of the number pad and presses it again after it.
    fn hold_again(&mut self, shifts: Vec<Held>, pad: ScanCode) -> Vec<HeldKey> {
        let changes = shifts.iter().map(|held| HeldKey::NeverUp(held.key));
        let changes = changes.collect();
        self.held.extend(shifts.into_iter().map(|held| Held {
            hidden_for: Some(pad),
            ..held
        }));
        changes
    }

    /// Believes Windows again about each Shift whose key of the number pad has come up.
    fn show_shifts(&mut self) {
        let keys: Vec<ScanCode> = self.held.iter().map(|held| held.key).collect();
        for held in &mut self.held {
            held.hidden_for = held.hidden_for.filter(|pad| keys.contains(pad));
        }
    }

    /// Tells whether the key of `stroke`, a press, was down before this reader heard of it.
    pub fn is_old_press(&self, stroke: KeyStroke) -> bool {
        // For Windows the left and the right one are one key, so with one of them down the
        // press of the other looks like a repeat.
        let twin = twin_of(stroke.key);
        let is_new = self.has(stroke.key) || twin.is_some_and(|twin| self.has(twin));
        stroke.is_down && stroke.was_down && !is_new
    }

    /// Returns the keys that were down for a while together with that of `stroke`, which is
    /// let go. It counts the times of the messages: the window may have been busy.
    fn together_with(&self, stroke: KeyStroke, is_down: impl Fn(u16) -> bool) -> Vec<HeldKey> {
        let key = stroke.key;
        let Some(at) = self.position(key) else {
            return Vec::new();
        };
        let since = |held: &Held| stroke.time.wrapping_sub(held.time);
        let released = since(&self.held[at]);
        let others = self.held.iter().filter(|held| {
            // Which of two held Shift keys is let go is not told.
            held.key != key && !(is_shift(held.key) && is_shift(key))
        });
        let others = others
            .filter(|held| !held.is_up(&is_down) && released.min(since(held)) >= TOGETHER_TIME);
        others
            .map(|held| HeldKey::Together([held.key, key]))
            .collect()
    }

    fn press(&mut self, stroke: KeyStroke, now: Instant) -> Vec<HeldKey> {
        let KeyStroke { key, time, .. } = stroke;
        // Windows repeats the Ctrl of a held AltGr too.
        let is_repeated_alt_gr = key == LEFT_CTRL && stroke.was_down && self.has(RIGHT_ALT);
        if self.has(key) || is_repeated_alt_gr {
            return Vec::new();
        }
        let mut changes = Vec::new();
        if key == RIGHT_ALT
            && let Some(at) = self.position(LEFT_CTRL)
            && self.held[at].time == time
        {
            // AltGr: Windows sent both at once.
            self.held.remove(at);
            changes.push(HeldKey::NeverDown(LEFT_CTRL));
        }
        changes.push(HeldKey::Down(key));
        self.held.push(Held {
            key,
            code: match key {
                LEFT_SHIFT => VK_LSHIFT.0,
                RIGHT_SHIFT => VK_RSHIFT.0,
                _ => stroke.code,
            },
            time,
            since: now,
            is_taken: false,
            hidden_for: None,
        });
        changes
    }

    fn release(&mut self, key: ScanCode, now: Instant) -> Vec<HeldKey> {
        let is_known = self.has(key);
        // Windows tells only its release.
        if key == PRINT_SCREEN && !is_known {
            let after = Duration::ZERO;
            return vec![HeldKey::Down(key), HeldKey::Up { key, after }];
        }
        self.release_where(now, |held| match key {
            // With both held, the release of the first one never comes.
            LEFT_SHIFT | RIGHT_SHIFT => matches!(held.key, LEFT_SHIFT | RIGHT_SHIFT),
            // Windows took the press for a shortcut of its own, e.g. Windows+V. Then the
            // release of the Windows key may not come.
            _ if !is_known => matches!(held.key, LEFT_WINDOWS | RIGHT_WINDOWS),
            _ => held.key == key,
        })
    }

    /// Lets the keys go of which Windows says by now that they are up: their release went
    /// elsewhere, e.g. to a menu. `is_down` tells about a virtual-key code.
    pub fn check(&mut self, now: Instant, is_down: impl Fn(u16) -> bool) -> Vec<HeldKey> {
        self.show_shifts();
        self.release_where(now, |held| held.is_up(&is_down))
    }

    /// Notes that a page took every key that is down.
    pub fn take_all(&mut self) {
        for held in &mut self.held {
            held.is_taken = true;
        }
    }

    /// Tells whether `key` is down since a page took it.
    pub fn is_taken(&self, key: ScanCode) -> bool {
        self.held
            .iter()
            .any(|held| held.key == key && held.is_taken)
    }

    /// Lets all keys go.
    pub fn release_all(&mut self, now: Instant) -> Vec<HeldKey> {
        self.release_where(now, |_| true)
    }

    /// Forgets all keys.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Tells whether no key is down.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    fn release_where(&mut self, now: Instant, is_up: impl Fn(&Held) -> bool) -> Vec<HeldKey> {
        let (up, down) = mem::take(&mut self.held)
            .into_iter()
            .partition(|held| is_up(held));
        self.held = down;
        let up: Vec<Held> = up;
        let changes = up.into_iter().map(|held| HeldKey::Up {
            key: held.key,
            after: now.saturating_duration_since(held.since),
        });
        changes.collect()
    }

    fn position(&self, key: ScanCode) -> Option<usize> {
        self.held.iter().position(|held| held.key == key)
    }

    fn has(&self, key: ScanCode) -> bool {
        self.position(key).is_some()
    }
}

/// Tells whether the key with this virtual-key code is down, as far as this thread has
/// read its messages.
pub(crate) fn is_key_down(code: u16) -> bool {
    // SAFETY: plain query of the keyboard state of this thread.
    unsafe { GetKeyState(i32::from(code)) < 0 }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VIRTUAL_KEY, VK_CANCEL, VK_CONTROL, VK_LWIN, VK_MENU, VK_NUMPAD7, VK_PAUSE, VK_RETURN,
        VK_SHIFT, VK_SNAPSHOT, VK_V, VK_VOLUME_UP, VK_W,
    };

    use super::*;

    const W: ScanCode = ScanCode::new(0x11);
    const V: ScanCode = ScanCode::new(0x2F);

    /// What Windows makes of a key, its scan code, and whether it goes down.
    type Press = (VIRTUAL_KEY, isize, bool);

    /// Returns the message of a key: what Windows makes of it, its scan code with 0x100
    /// for the prefix, and whether it goes down. Num Lock is on.
    fn stroke(code: VIRTUAL_KEY, scan: isize, is_down: bool, time: u32) -> KeyStroke {
        let msg = if is_down { WM_KEYDOWN } else { WM_KEYUP };
        let before = if is_down { 0 } else { 0xC000_0000 };
        let lparam = LPARAM(before | (scan << 16) | 1);
        KeyStroke::read(msg, WPARAM(usize::from(code.0)), lparam, time, true).unwrap()
    }

    /// Reads presses (`true`) and releases, 10 ms apart, of which Windows says that all
    /// keys are down, and returns the keys that are down in the end.
    fn held_after(strokes: &[Press]) -> Vec<ScanCode> {
        let mut reader = KeyReader::default();
        for (time, &(code, scan, is_down)) in (0..).step_by(10).zip(strokes) {
            reader.read(stroke(code, scan, is_down, time), Instant::now(), |_| true);
        }
        reader.held.iter().map(|held| held.key).collect()
    }

    #[test]
    fn keys_are_held_together_when_both_were_down_for_a_while() {
        let with_v_up = |code: u16| code != VK_V.0;
        let all_down = |_: u16| true;
        let together = |v_at: u32, w_up: u32, is_down: &dyn Fn(u16) -> bool| {
            let mut reader = KeyReader::default();
            let now = Instant::now();
            // The clock of Windows starts again from 0 meanwhile.
            let start = u32::MAX - 40;
            for (code, scan, time) in [(VK_W, 0x11, 0), (VK_V, 0x2F, v_at)] {
                let press = stroke(code, scan, true, start.wrapping_add(time));
                reader.read(press, now, all_down);
            }
            let release = stroke(VK_W, 0x11, false, start.wrapping_add(w_up));
            let changes = reader.read(release, now, is_down);
            changes.contains(&HeldKey::Together([V, W]))
        };

        assert!(together(50, 150, &all_down));
        assert!(!together(50, 149, &all_down), "one just before the other");
        assert!(!together(50, 1000, &with_v_up), "its release was lost");
    }

    #[test]
    fn keys_are_not_held_together_when_nobody_let_one_go() {
        let now = Instant::now();
        let held = |strokes: &[(VIRTUAL_KEY, isize)]| {
            let mut reader = KeyReader::default();
            for &(code, scan) in strokes {
                reader.read(stroke(code, scan, true, 0), now, |_| true);
            }
            reader
        };
        let is_together = |change: &HeldKey| matches!(change, HeldKey::Together(_));

        let mut reader = held(&[(VK_W, 0x11), (VK_V, 0x2F)]);
        assert!(!reader.release_all(now).iter().any(is_together));
        let mut reader = held(&[(VK_W, 0x11), (VK_V, 0x2F)]);
        assert!(!reader.check(now, |_| false).iter().any(is_together));
        // Windows does not tell which of two Shift keys it is.
        let mut reader = held(&[(VK_SHIFT, 0x2A), (VK_SHIFT, 0x36)]);
        let changes = reader.read(stroke(VK_SHIFT, 0x36, false, 500), now, |_| true);
        assert!(!changes.iter().any(is_together));
        // The release of a key that was never seen going down.
        let mut reader = held(&[(VK_W, 0x11)]);
        let changes = reader.read(stroke(VK_V, 0x2F, false, 500), now, |_| true);
        assert!(!changes.iter().any(is_together));
    }

    #[test]
    fn stroke_names_the_place_of_a_key_and_not_its_letter() {
        let key = |code, scan| stroke(code, scan, true, 0).key;

        // The same place with another language of Windows.
        assert_eq!(key(VK_W, 0x11), key(VK_V, 0x11));
        for (one, other) in [
            (key(VK_SHIFT, 0x2A), key(VK_SHIFT, 0x36)),
            (key(VK_CONTROL, 0x1D), key(VK_CONTROL, 0x11D)),
            (key(VK_MENU, 0x38), key(VK_MENU, 0x138)),
            (key(VK_RETURN, 0x1C), key(VK_RETURN, 0x11C)),
            // The number pad without Num Lock.
            (key(VK_HOME, 0x47), key(VK_HOME, 0x147)),
            (key(VK_PAUSE, 0x45), key(VK_NUMLOCK, 0x145)),
        ] {
            assert_ne!(one, other);
        }
        assert_eq!(key(VK_HOME, 0x47), key(VK_NUMPAD7, 0x47));
        assert_eq!(key(VK_PAUSE, 0x45), PAUSE);
        // Num Lock and Pause with Ctrl, Print Screen with Alt.
        assert_eq!(key(VK_PAUSE, 0x145), NUM_LOCK);
        assert_eq!(key(VK_CANCEL, 0x146), PAUSE);
        assert_eq!(key(VK_SNAPSHOT, 0x54), PRINT_SCREEN);
        // Sent by a program without a scan code.
        assert_eq!(key(VK_VOLUME_UP, 0), ScanCode::extended(0x30));
        assert_eq!(key(VK_RETURN, 0), ScanCode::new(0x1C));
        assert_eq!(key(VK_RETURN, 0x100), ScanCode::extended(0x1C));
    }

    #[test]
    fn stroke_is_read_from_key_messages_only() {
        let read = |msg, code: VIRTUAL_KEY| {
            let wparam = WPARAM(usize::from(code.0));
            KeyStroke::read(msg, wparam, LPARAM(0x0011_0001), 0, false).map(|stroke| stroke.is_down)
        };

        assert_eq!(read(WM_KEYDOWN, VK_W), Some(true));
        assert_eq!(read(WM_SYSKEYDOWN, VK_W), Some(true));
        assert_eq!(read(WM_KEYUP, VK_W), Some(false));
        assert_eq!(read(WM_SYSKEYUP, VK_W), Some(false));
        assert_eq!(read(WM_KEYDOWN, VK_PACKET), None);
        assert_eq!(read(WM_KEYDOWN + 2, VK_W), None);
    }

    #[test]
    fn reader_tells_a_press_once_and_how_long_it_lasted() {
        let mut reader = KeyReader::default();
        let start = Instant::now();
        let held_for = Duration::from_millis(70);
        let down = stroke(VK_W, 0x11, true, 0);

        assert_eq!(reader.read(down, start, |_| true), [HeldKey::Down(W)]);
        assert!(reader.read(down, start, |_| true).is_empty(), "a repeat");
        let up = reader.read(stroke(VK_W, 0x11, false, 70), start + held_for, |_| false);
        let expected = HeldKey::Up {
            key: W,
            after: held_for,
        };
        assert_eq!(up, [expected]);
        let again = reader.read(stroke(VK_W, 0x11, false, 80), start, |_| false);
        assert_eq!(again, []);
    }

    #[test]
    fn lost_release_is_told_before_the_next_press() {
        let mut reader = KeyReader::default();
        let now = Instant::now();
        reader.read(stroke(VK_CONTROL, 0x1D, true, 0), now, |_| true);

        let changes = reader.read(stroke(VK_W, 0x11, true, 50), now, |_| false);

        let up = HeldKey::Up {
            key: LEFT_CTRL,
            after: Duration::ZERO,
        };
        assert_eq!(changes, [up, HeldKey::Down(W)]);
    }

    #[test]
    fn alt_gr_is_right_alt_alone_also_while_it_repeats() {
        let mut reader = KeyReader::default();
        let mut read = |code, scan, is_down, was_down, time| {
            let stroke = KeyStroke {
                was_down,
                ..stroke(code, scan, is_down, time)
            };
            reader.read(stroke, Instant::now(), |_| true)
        };

        let ctrl = read(VK_CONTROL, 0x1D, true, false, 5);
        let alt = read(VK_MENU, 0x138, true, false, 5);
        assert_eq!(ctrl, [HeldKey::Down(LEFT_CTRL)]);
        assert_eq!(
            alt,
            [HeldKey::NeverDown(LEFT_CTRL), HeldKey::Down(RIGHT_ALT)]
        );

        assert_eq!(read(VK_CONTROL, 0x1D, true, true, 500), []);
        assert_eq!(read(VK_MENU, 0x138, true, true, 500), []);
        assert_eq!(read(VK_CONTROL, 0x1D, false, true, 600), []);
        assert_eq!(read(VK_MENU, 0x138, false, true, 600).len(), 1);
    }

    #[test]
    fn shift_stays_down_for_a_key_of_the_number_pad_with_num_lock() {
        let now = Instant::now();
        let shift = |is_down, time| stroke(VK_SHIFT, 0x2A, is_down, time);
        let home = |is_down, time| stroke(VK_HOME, 0x47, is_down, time);
        let up = |key| HeldKey::Up {
            key,
            after: Duration::ZERO,
        };
        let pad = ScanCode::new(0x47);
        let only_home = |code| code == VK_HOME.0;

        // Windows presses it again after the key came up, or right after its press.
        for is_early in [false, true] {
            let mut reader = KeyReader::default();
            reader.read(shift(true, 0), now, |_| true);
            assert_eq!(
                reader.read(shift(false, 90), now, |_| false),
                [up(LEFT_SHIFT)]
            );
            assert_eq!(
                reader.read(home(true, 90), now, only_home),
                [HeldKey::NeverUp(LEFT_SHIFT), HeldKey::Down(pad)]
            );
            if is_early {
                assert_eq!(reader.read(shift(true, 90), now, |_| true), []);
            } else {
                // The mouse moves, and the key repeats.
                assert_eq!(reader.check(now, only_home), []);
                assert_eq!(reader.read(home(true, 600), now, only_home), []);
            }
            let changes = reader.read(home(false, 700), now, |_| is_early);
            assert!(changes.contains(&up(pad)) && !changes.contains(&up(LEFT_SHIFT)));
            if !is_early {
                assert_eq!(reader.read(shift(true, 700), now, |_| true), []);
            }
            assert_eq!(reader.check(now, |_| true), []);
            assert_eq!(
                reader.read(shift(false, 800), now, |_| false),
                [up(LEFT_SHIFT)]
            );
            assert!(reader.is_empty());
        }
    }

    #[test]
    fn both_shifts_stay_down_for_a_key_of_the_number_pad() {
        let now = Instant::now();
        let mut reader = KeyReader::default();
        let shifts = [0x2A, 0x36];
        for scan in shifts {
            reader.read(stroke(VK_SHIFT, scan, true, 0), now, |_| true);
        }
        for scan in shifts {
            reader.read(stroke(VK_SHIFT, scan, false, 90), now, |_| false);
        }

        reader.read(stroke(VK_HOME, 0x47, true, 90), now, |_| false);
        reader.read(stroke(VK_HOME, 0x47, false, 150), now, |_| false);
        for scan in shifts {
            assert_eq!(
                reader.read(stroke(VK_SHIFT, scan, true, 150), now, |_| true),
                []
            );
        }

        assert!(reader.has(LEFT_SHIFT) && reader.has(RIGHT_SHIFT));
    }

    #[test]
    fn shift_that_was_let_go_before_another_key_is_up() {
        // Later, the key that has the prefix, with Num Lock, and another one meanwhile.
        let cases: [&[(VIRTUAL_KEY, isize, u32)]; 4] = [
            &[(VK_HOME, 0x47, 91)],
            &[(VK_HOME, 0x147, 90)],
            &[(VK_NUMPAD7, 0x47, 90)],
            &[(VK_W, 0x11, 90), (VK_HOME, 0x47, 90)],
        ];
        for keys in cases {
            let now = Instant::now();
            let mut reader = KeyReader::default();
            reader.read(stroke(VK_SHIFT, 0x2A, true, 0), now, |_| true);
            reader.read(stroke(VK_SHIFT, 0x2A, false, 90), now, |_| true);
            for &(code, scan, time) in keys {
                reader.read(stroke(code, scan, true, time), now, |_| true);
            }
            assert!(!reader.has(LEFT_SHIFT), "{}", keys.len());
        }
    }

    #[test]
    fn shift_is_up_for_a_key_of_the_number_pad_without_num_lock() {
        let now = Instant::now();
        let mut reader = KeyReader::default();
        reader.read(stroke(VK_SHIFT, 0x2A, true, 0), now, |_| true);
        reader.read(stroke(VK_SHIFT, 0x2A, false, 90), now, |_| false);
        let home = KeyStroke {
            is_num_lock_on: false,
            ..stroke(VK_HOME, 0x47, true, 90)
        };

        let changes = reader.read(home, now, |_| true);

        assert_eq!(changes, [HeldKey::Down(ScanCode::new(0x47))]);
        assert!(!reader.has(LEFT_SHIFT));
    }

    #[test]
    fn hidden_shift_comes_up_with_the_next_key_if_windows_does_not_press_it_again() {
        let now = Instant::now();
        let mut reader = KeyReader::default();
        for (code, scan, is_down, time) in [
            (VK_SHIFT, 0x2A, true, 0),
            (VK_SHIFT, 0x2A, false, 90),
            (VK_HOME, 0x47, true, 90),
            (VK_HOME, 0x47, false, 150),
        ] {
            reader.read(stroke(code, scan, is_down, time), now, |_| false);
        }
        assert!(reader.has(LEFT_SHIFT));

        reader.read(stroke(VK_W, 0x11, true, 200), now, |_| false);

        assert!(!reader.has(LEFT_SHIFT));
    }

    #[test]
    fn left_ctrl_and_right_alt_pressed_one_after_the_other_are_both_held() {
        let held = held_after(&[(VK_CONTROL, 0x1D, true), (VK_MENU, 0x138, true)]);

        assert_eq!(held, [LEFT_CTRL, RIGHT_ALT]);
    }

    #[test]
    fn no_key_stays_down_whose_release_windows_does_not_tell() {
        let (left, right) = (0x2A, 0x36);
        let cases: [(&str, &[Press]); 4] = [
            (
                "both Shifts",
                &[
                    (VK_SHIFT, left, true),
                    (VK_SHIFT, right, true),
                    (VK_SHIFT, right, false),
                ],
            ),
            ("Windows+V", &[(VK_LWIN, 0x15B, true), (VK_V, 0x2F, false)]),
            ("Print Screen", &[(VK_SNAPSHOT, 0x137, false)]),
            (
                "Num Lock with Ctrl let go first",
                &[(VK_PAUSE, 0x145, true), (VK_NUMLOCK, 0x145, false)],
            ),
        ];
        for (name, strokes) in cases {
            assert!(held_after(strokes).is_empty(), "{name}");
        }
    }

    #[test]
    fn windows_key_stays_down_with_a_key_that_the_window_gets() {
        let down = [(VK_LWIN, 0x15B, true), (VK_V, 0x2F, true)];
        assert_eq!(held_after(&down), [LEFT_WINDOWS, V]);

        let up = [down[0], down[1], (VK_V, 0x2F, false)];
        assert_eq!(held_after(&up), [LEFT_WINDOWS]);
    }

    #[test]
    fn message_clock_counts_from_the_first_message() {
        let mut clock = MessageClock::default();
        let start = Instant::now();
        let late = start + Duration::from_secs(5);
        // The clock of Windows starts again from 0 meanwhile.
        let first = u32::MAX - 40;

        assert_eq!(clock.at(first, start), start);
        let at = clock.at(first.wrapping_add(100), late);
        assert_eq!(at, start + Duration::from_millis(100));
        assert_eq!(clock.at(first - 10, late), start, "before the first one");
    }

    #[test]
    fn print_screen_is_a_short_tap() {
        let mut reader = KeyReader::default();

        let changes = reader.read(stroke(VK_SNAPSHOT, 0x137, false, 0), Instant::now(), |_| {
            false
        });

        let up = HeldKey::Up {
            key: PRINT_SCREEN,
            after: Duration::ZERO,
        };
        assert_eq!(changes, [HeldKey::Down(PRINT_SCREEN), up]);
    }

    #[test]
    fn check_lets_go_what_windows_says_is_up() {
        let mut reader = KeyReader::default();
        let now = Instant::now();
        for (code, scan) in [(VK_SHIFT, 0x2A), (VK_W, 0x11), (VK_PROCESSKEY, 0x2F)] {
            reader.read(stroke(code, scan, true, 0), now, |_| true);
        }

        // Left Shift is asked for by itself, not as any Shift.
        let is_down = |code| code == VK_SHIFT.0 || code == VK_W.0;
        let changes = reader.check(now, is_down);

        assert_eq!(changes.len(), 1);
        assert!(matches!(
            changes[0],
            HeldKey::Up {
                key: LEFT_SHIFT,
                ..
            }
        ));
        assert!(!reader.has(LEFT_SHIFT) && reader.has(W) && reader.has(V));
        assert_eq!(reader.release_all(now).len(), 2);
        assert!(reader.held.is_empty());
    }
}
