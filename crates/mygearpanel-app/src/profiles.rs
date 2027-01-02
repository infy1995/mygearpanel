//! The profiles of a keyboard that MyGearPanel controls: several sets of the
//! user's choices, of which one is in force.

use crate::control::{ControlConfig, Source};

/// Most profiles of one keyboard.
pub const MAX_PROFILES: usize = 5;

/// Something the user did with the profiles of a keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileMsg {
    /// Chose the profile at this index, from 0.
    Choose(usize),
    /// Pressed the key for the next profile.
    Next,
    /// Added a copy of the profile in force.
    Add,
    /// Opened the menu of the profiles (`true`) or closed it, whatever it shows.
    Open(bool),
    /// Wants to delete the profile in force (`true`) and is asked first in the
    /// menu, or thought better of it, which closes the menu.
    AskDelete(bool),
    /// Answered the question by deleting the profile at this index, from 0.
    Delete(usize),
}

/// The user's choices for one keyboard, in profiles.
///
/// # Examples
///
/// ```
/// use mygearpanel_app::profiles::ControlProfiles;
///
/// let mut profiles = ControlProfiles::default();
/// assert!(!profiles.go_to_next(), "there is only one");
///
/// profiles.add();
///
/// assert_eq!((profiles.all().len(), profiles.active()), (2, 1));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlProfiles {
    /// Who controls the keyboard, whatever the profile.
    source: Source,
    /// Index of the profile in force.
    active: usize,
    /// At least one and at most [`MAX_PROFILES`]. Their own `source` is not
    /// used and stays unchosen.
    profiles: Vec<ControlConfig>,
}

impl ControlProfiles {
    /// Creates the `profiles` with the one at index `active` in force; the
    /// last one if there are not so many. Without any there is one with the
    /// defaults, and those past [`MAX_PROFILES`] are left out.
    #[must_use]
    pub fn new(source: Source, active: usize, mut profiles: Vec<ControlConfig>) -> Self {
        profiles.truncate(MAX_PROFILES);
        if profiles.is_empty() {
            profiles.push(ControlConfig::default());
        }
        for profile in &mut profiles {
            profile.source = Source::Unchosen;
        }
        Self {
            source,
            active: active.min(profiles.len() - 1),
            profiles,
        }
    }

    /// Returns who controls the keyboard.
    #[must_use]
    pub const fn source(&self) -> Source {
        self.source
    }

    /// Returns the profiles of a keyboard that `source` controls.
    #[must_use]
    pub const fn with_source(mut self, source: Source) -> Self {
        self.source = source;
        self
    }

    /// Returns the index of the profile in force.
    #[must_use]
    pub const fn active(&self) -> usize {
        self.active
    }

    /// Returns every profile. Who controls the keyboard is not
    /// theirs to say: [`source`](Self::source).
    #[must_use]
    pub fn all(&self) -> &[ControlConfig] {
        &self.profiles
    }

    /// Returns the choices in force.
    #[must_use]
    pub fn current(&self) -> ControlConfig {
        ControlConfig {
            source: self.source,
            ..self.profiles[self.active].clone()
        }
    }

    /// Changes the choices in force to `config`.
    pub fn set_current(&mut self, config: ControlConfig) {
        self.source = config.source;
        self.profiles[self.active] = ControlConfig {
            source: Source::Unchosen,
            ..config
        };
    }

    /// Returns whether there is room for one more.
    #[must_use]
    pub const fn can_add(&self) -> bool {
        self.profiles.len() < MAX_PROFILES
    }

    /// Returns whether one can be deleted: the last one stays.
    #[must_use]
    pub const fn can_delete(&self) -> bool {
        self.profiles.len() > 1
    }

    /// Puts the profile at `index` in force. Returns `false` if it was or if
    /// there is none.
    pub const fn choose(&mut self, index: usize) -> bool {
        let is_new = index != self.active && index < self.profiles.len();
        if is_new {
            self.active = index;
        }
        is_new
    }

    /// Puts the next profile in force, after the last one the first. Returns
    /// `false` if there is only one.
    pub const fn go_to_next(&mut self) -> bool {
        self.choose((self.active + 1) % self.profiles.len())
    }

    /// Adds a copy of the profile in force at the end and puts it in force.
    /// Returns `false` if there is no room.
    pub fn add(&mut self) -> bool {
        if !self.can_add() {
            return false;
        }
        self.profiles.push(self.profiles[self.active].clone());
        self.active = self.profiles.len() - 1;
        true
    }

    /// Deletes the profile in force. The one after it takes its number and is
    /// in force then, or the one before it. Returns `false` if it is the only
    /// one.
    pub fn delete(&mut self) -> bool {
        if !self.can_delete() {
            return false;
        }
        self.profiles.remove(self.active);
        self.active = self.active.min(self.profiles.len() - 1);
        true
    }
}

impl Default for ControlProfiles {
    fn default() -> Self {
        Self::new(Source::default(), 0, Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::RgbColor;

    use super::*;

    /// Returns the red part of the color of each profile.
    fn reds(profiles: &ControlProfiles) -> Vec<u8> {
        profiles.all().iter().map(|one| one.color.r).collect()
    }

    /// Returns `count` profiles that differ in their color: 0, 1, 2, ...
    fn numbered(count: u8, active: usize) -> ControlProfiles {
        let profiles = (0..count).map(|r| ControlConfig {
            color: RgbColor::new(r, 0, 0),
            ..ControlConfig::default()
        });
        ControlProfiles::new(Source::App, active, profiles.collect())
    }

    #[test]
    fn profiles_next_goes_round() {
        let mut profiles = numbered(3, 0);

        let active: Vec<usize> = (0..4)
            .map(|_| {
                assert!(profiles.go_to_next());
                profiles.active()
            })
            .collect();

        assert_eq!(active, [1, 2, 0, 1]);
        let mut one = numbered(1, 0);
        assert!(!one.go_to_next());
        assert_eq!(one, numbered(1, 0));
    }

    #[test]
    fn profiles_add_copies_the_one_in_force_up_to_the_limit() {
        let mut profiles = numbered(3, 1);

        assert!(profiles.add());
        assert_eq!((reds(&profiles), profiles.active()), (vec![0, 1, 2, 1], 3));
        assert!(profiles.add());

        assert!(!profiles.can_add());
        assert!(!profiles.add());
        assert_eq!(profiles.all().len(), MAX_PROFILES);
    }

    #[test]
    fn profiles_delete_closes_up_and_keeps_the_last_one() {
        let mut profiles = numbered(3, 1);

        assert!(profiles.delete());
        assert_eq!((reds(&profiles), profiles.active()), (vec![0, 2], 1));
        assert!(profiles.delete());
        assert_eq!((reds(&profiles), profiles.active()), (vec![0], 0));

        assert!(!profiles.can_delete());
        assert!(!profiles.delete());
        assert_eq!(profiles.source(), Source::App);
    }

    #[test]
    fn profiles_share_the_source_and_nothing_else() {
        let mut profiles = numbered(2, 0);
        let config = ControlConfig {
            source: Source::Device,
            color: RgbColor::new(9, 0, 0),
            ..ControlConfig::default()
        };

        profiles.set_current(config.clone());
        assert_eq!(profiles.current(), config);
        assert!(profiles.choose(1));

        assert_eq!(profiles.current().source, Source::Device);
        assert_eq!(reds(&profiles), [9, 1]);
        assert!(!profiles.choose(1), "it is in force already");
        assert!(!profiles.choose(2), "there is none");
    }

    #[test]
    fn profiles_new_mends_what_does_not_fit() {
        assert_eq!(numbered(7, 9), numbered(5, 4));
        assert_eq!(ControlProfiles::default().all().len(), 1);
    }
}
