//! The backup of what a device has stored, saved before the first change.
//!
//! Such a device keeps its settings itself, so a change overwrites what was
//! there. Everything it has stored therefore goes into a file first
//! ([`Device::backup`]); without the file nothing is changed. One whole backup
//! per model is enough: a later one would hold what the app has changed already.
//! A file that is there is never written over. If it is not a whole backup, the
//! new one gets the next free name.

use std::collections::BTreeSet;
use std::fmt;
use std::io;
use std::path::PathBuf;

use mygearpanel_core::{Device, DeviceInfo, Error, is_whole_backup};

use super::{Environment, FailureReason, Msg, Worker};
use crate::data_file::{DataFile, read_patiently, sweep_temp_files};
use crate::settings_store::DeviceKey;

/// What is known of the file for the backup of a device.
enum Place {
    /// A whole backup is there.
    Taken,
    /// There is none; a new one goes here.
    Free(PathBuf),
}

/// Where the backups are, and which devices need none any more.
#[derive(Debug, Default)]
pub(super) struct Backups {
    /// `None` if there is nowhere to save them.
    folder: Option<PathBuf>,
    /// The devices that have a backup, or none to make, as found in this run.
    settled: BTreeSet<DeviceKey>,
}

impl Backups {
    /// Saves a backup of `device`, unless there is one already or none to make.
    /// Returns whether it saved one.
    fn save(&mut self, key: DeviceKey, device: &mut dyn Device) -> Result<bool, ChangeError> {
        if self.settled.contains(&key) {
            return Ok(false);
        }
        let place = self.place(key, device.info());
        let is_saved = if matches!(place, Ok(Place::Taken)) {
            false
        } else if let Some(text) = device.backup()? {
            // That it is not known matters only to a device that has a backup to
            // make.
            if let Place::Free(path) = place.map_err(ChangeError::NoBackup)? {
                sweep_temp_files(&path);
                DataFile::new(path)
                    .write(&text)
                    .map_err(ChangeError::NoBackup)?;
            }
            true
        } else {
            false
        };
        self.settled.insert(key);
        Ok(is_saved)
    }

    /// Tells whether a change of `device` would have to wait for a backup, or
    /// would be refused without one. It asks the device nothing.
    fn is_missing(&self, key: DeviceKey, device: &dyn Device) -> bool {
        device.has_backup()
            && !self.settled.contains(&key)
            && !matches!(self.place(key, device.info()), Ok(Place::Taken))
    }

    /// Returns where the backup of the device `key` with this number is, counted from 1.
    pub(super) fn file(&self, key: DeviceKey, info: &DeviceInfo, number: u32) -> Option<PathBuf> {
        let name = key.file_stem(info.kind);
        let name = match number {
            1 => format!("{name}.bak"),
            _ => format!("{name}-{number}.bak"),
        };
        self.folder.as_ref().map(|folder| folder.join(name))
    }

    /// Looks through the files for backups of the device `key` until one is whole
    /// or a name is free.
    fn place(&self, key: DeviceKey, info: &DeviceInfo) -> io::Result<Place> {
        let mut number = 1;
        loop {
            let path = self.file(key, info, number);
            let path = path.ok_or_else(|| io::Error::other("there is no folder for it"))?;
            match read_patiently(&path) {
                Ok(content) if is_whole_backup(&content, info) => return Ok(Place::Taken),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Ok(Place::Free(path));
                }
                Err(error) => return Err(error),
            }
            number += 1;
        }
    }
}

/// Why a change the user asked for was not made.
#[derive(Debug)]
pub(super) enum ChangeError {
    /// The device did not take it.
    Device(Error),
    /// The backup before it could not be saved; no change was sent.
    NoBackup(io::Error),
    /// The device does not store this, or cannot be changed on its connection; nothing
    /// was sent.
    Unsupported,
    /// The device answered that it is not any more what the change was meant for.
    ChangedMeanwhile,
}

impl ChangeError {
    /// Returns the reason for the UI to word.
    pub(super) const fn reason(&self) -> FailureReason {
        match self {
            Self::Device(error) => FailureReason::from_error(error),
            Self::NoBackup(_) => FailureReason::NoBackup,
            Self::Unsupported => FailureReason::Unsupported,
            Self::ChangedMeanwhile => FailureReason::ChangedMeanwhile,
        }
    }
}

impl fmt::Display for ChangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Device(error) => error.fmt(f),
            Self::NoBackup(error) => write!(f, "cannot save the backup: {error}"),
            Self::Unsupported => f.write_str("the device cannot change this now"),
            Self::ChangedMeanwhile => f.write_str("it was changed meanwhile"),
        }
    }
}

impl From<Error> for ChangeError {
    fn from(error: Error) -> Self {
        Self::Device(error)
    }
}

impl<E: Environment, S: FnMut(Msg) -> bool> Worker<E, S> {
    /// Sets the folder for the backups. Without one, a device that
    /// has a backup to make is not changed.
    pub fn set_backup_folder(&mut self, folder: PathBuf) {
        self.backups.folder = Some(folder);
    }

    /// Tells whether the device in slot `index` cannot be changed before a backup
    /// of it is saved.
    pub(super) fn lacks_backup(&self, index: usize) -> bool {
        let slot = &self.slots[index];
        let device = slot.device.as_deref();
        device.is_some_and(|device| self.backups.is_missing(slot.key, device))
    }

    /// Saves a backup of the device in slot `index` before its first change, if
    /// it keeps its settings and has a backup to make.
    pub(super) fn save_backup(&mut self, index: usize) -> Result<(), ChangeError> {
        let slot = &mut self.slots[index];
        if slot.kept.is_none() {
            return Ok(());
        }
        let is_asked_twice = slot.must_be_asked();
        let device = slot.device.as_mut().ok_or(Error::Disconnected)?;
        let result = match self.backups.save(slot.key, device.as_mut()) {
            Err(ChangeError::Device(Error::Timeout)) if is_asked_twice => {
                self.backups.save(slot.key, device.as_mut())
            }
            result => result,
        };
        if result? {
            let name = &slot.info.name;
            self.log.note(|| format!("backup of {name}: saved"));
            self.look_for_backup(index);
        }
        Ok(())
    }
}
