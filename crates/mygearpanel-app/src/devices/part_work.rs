//! What the parts of a device do for the user while they are held: the keys and mouse buttons
//! of Windows that they hold down, the macros they play and what they do again.

use std::mem;
use std::time::{Duration, Instant};

use mygearpanel_core::{KeyboardLayout, PartId, PointerButton, Shortcut};

use crate::control::{ControlConfig, Output};
use crate::key_actions::{KeyAction, is_locked};
use crate::macros::{PlayMode, Player};

/// Something that stays down in Windows until somebody lets go of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Held {
    /// The key with this virtual-key code.
    Key(u16),
    /// A button of the mouse.
    Button(PointerButton),
}

impl Held {
    /// Returns what `output` presses, if it does.
    const fn pressed_by(output: Output) -> Option<Self> {
        match output {
            Output::KeyDown(code) => Some(Self::Key(code)),
            Output::ButtonDown(button) => Some(Self::Button(button)),
            _ => None,
        }
    }

    /// Returns what `output` lets go of, if it does.
    pub(super) const fn released_by(output: Output) -> Option<Self> {
        match output {
            Output::KeyUp(code) => Some(Self::Key(code)),
            Output::ButtonUp(button) => Some(Self::Button(button)),
            _ => None,
        }
    }

    /// Returns what presses it.
    const fn down(self) -> Output {
        match self {
            Self::Key(code) => Output::KeyDown(code),
            Self::Button(button) => Output::ButtonDown(button),
        }
    }

    /// Returns what lets go of it.
    pub(super) const fn up(self) -> Output {
        match self {
            Self::Key(code) => Output::KeyUp(code),
            Self::Button(button) => Output::ButtonUp(button),
        }
    }
}

/// An action that repeats while a part is held.
pub(super) struct Repeat {
    pub(super) part: PartId,
    pub(super) action: KeyAction,
    pub(super) at: Instant,
    pub(super) every: Duration,
}

/// What the parts of one device do now.
#[derive(Default)]
pub(super) struct PartWork {
    /// The parts that hold something down, themselves or with their macro, in the order
    /// it went down, with the action that did it.
    held: Vec<(PartId, KeyAction, Vec<Held>)>,
    /// What the part pressed last does again while it is held.
    pub(super) repeat: Option<Repeat>,
    /// The macros being played, with their parts.
    players: Vec<(PartId, Player)>,
}

impl PartWork {
    /// Returns when something is due.
    pub(super) fn wakes_at(&self) -> Option<Instant> {
        let repeat = self.repeat.as_ref().map(|repeat| repeat.at);
        let players = self.players.iter().filter_map(|(_, player)| player.due());
        repeat.into_iter().chain(players).min()
    }

    /// Tells whether `codes` make one of the `locked` shortcuts, together with the keys that
    /// are held.
    pub(super) fn is_locked(&self, codes: &[u16], locked: &[Shortcut]) -> bool {
        let held = self.held.iter().flat_map(|(.., held)| held);
        let held = held.filter_map(|held| match held {
            Held::Key(code) => Some(*code),
            Held::Button(_) => None,
        });
        is_locked(codes, &held.collect::<Vec<_>>(), locked)
    }

    /// Tells whether a part or a macro holds `wanted`.
    pub(super) fn holds(&self, wanted: Held) -> bool {
        self.held.iter().any(|(.., held)| held.contains(&wanted))
    }

    /// Lets `part` hold `held` down for its `action`. Returns what presses it, also when
    /// another part holds it: the worker leaves out a button that is down.
    pub(super) fn press(
        &mut self,
        part: PartId,
        action: KeyAction,
        held: Vec<Held>,
    ) -> Vec<Output> {
        let downs = held.iter().map(|held| held.down()).collect();
        self.held.push((part, action, held));
        downs
    }

    /// Stops the macro of `part` and returns what lets go of what `part` holds, last one
    /// first. What another part holds too stays down.
    pub(super) fn release(&mut self, part: PartId) -> Vec<Output> {
        self.players.retain(|(playing, _)| *playing != part);
        let mut released: Vec<Held> = Vec::new();
        for (.., held) in self.held.extract_if(.., |(held, ..)| *held == part) {
            for one in held {
                if !released.contains(&one) {
                    released.push(one);
                }
            }
        }
        released
            .into_iter()
            .rev()
            .filter(|&held| !self.holds(held))
            .map(Held::up)
            .collect()
    }

    /// Ends everything and returns what lets go of all that is held.
    pub(super) fn release_all(&mut self) -> Vec<Output> {
        self.repeat = None;
        self.players.clear();
        let mut ups = Vec::new();
        while let Some(part) = self.held.last().map(|(part, ..)| *part) {
            ups.extend(self.release(part));
        }
        ups
    }

    /// Returns how the macro of `part` plays, if it does.
    pub(super) fn plays(&self, part: PartId) -> Option<PlayMode> {
        let mut players = self.players.iter();
        let (_, player) = players.find(|(playing, _)| *playing == part)?;
        Some(player.played().mode)
    }

    /// Starts to play the macro of `part`.
    pub(super) fn start_macro(&mut self, part: PartId, player: Player) {
        self.players.push((part, player));
    }

    /// Returns what the macros send now, without the `locked` shortcuts.
    pub(super) fn play(&mut self, now: Instant, locked: &[Shortcut]) -> Vec<Output> {
        let mut players = mem::take(&mut self.players);
        let mut outputs = Vec::new();
        for (part, player) in &mut players {
            for step in player.play(now) {
                outputs.extend(self.play_step(*part, step, locked));
            }
        }
        players.retain(|(_, player)| !player.is_over());
        self.players = players;
        outputs
    }

    /// Returns `step` of the macro of `part` if Windows shall get it: no key that makes a
    /// locked shortcut, and no release of what another part still holds.
    fn play_step(&mut self, part: PartId, step: Output, locked: &[Shortcut]) -> Option<Output> {
        if let Some(pressed) = Held::pressed_by(step) {
            if let Held::Key(code) = pressed
                && self.is_locked(&[code], locked)
            {
                return None;
            }
            match self.held.iter_mut().find(|(held, ..)| *held == part) {
                Some((.., held)) => held.push(pressed),
                None => self.held.push((part, KeyAction::Macro(()), vec![pressed])),
            }
        } else if let Some(released) = Held::released_by(step) {
            let at = self.held.iter().position(|(held, ..)| *held == part)?;
            let held = &mut self.held[at].2;
            let held_at = held.iter().position(|&held| held == released)?;
            held.remove(held_at);
            if held.is_empty() {
                self.held.swap_remove(at);
            }
            if self.holds(released) {
                return None;
            }
        }
        Some(step)
    }

    /// Stops what the parts do that have other work in `config` now. Returns what lets go of
    /// what they hold.
    pub(super) fn stop_changed(
        &mut self,
        layout: &KeyboardLayout,
        config: &ControlConfig,
    ) -> Vec<Output> {
        let has_other_work = |part: PartId, action| config.action_of(layout, part) != Some(action);
        self.repeat
            .take_if(|repeat| has_other_work(repeat.part, repeat.action));
        let held = self.held.iter();
        let held = held.filter(|(part, action, _)| has_other_work(*part, *action));
        let players = self.players.iter().filter(|(part, player)| {
            has_other_work(*part, KeyAction::Macro(()))
                || config.macros.get(part) != Some(player.played())
        });
        let changed: Vec<PartId> = held
            .map(|(part, ..)| *part)
            .chain(players.map(|(part, _)| *part))
            .collect();
        changed
            .into_iter()
            .flat_map(|part| self.release(part))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::MouseAction;

    use super::*;

    #[test]
    fn button_held_by_two_parts_stays_down() {
        let left = Held::Button(PointerButton::Left);
        let (first, second) = (PartId(1), PartId(2));
        let mut work = PartWork::default();
        let action = KeyAction::Mouse(MouseAction::Left);
        let down = work.press(first, action, vec![left]);
        assert_eq!(work.press(second, action, vec![left]), down);

        assert_eq!(down, [Output::ButtonDown(PointerButton::Left)]);
        assert_eq!(work.release(first), []);
        assert_eq!(
            work.release(second),
            [Output::ButtonUp(PointerButton::Left)]
        );
        assert_eq!(work.release_all(), []);
    }
}
