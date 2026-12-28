//! The wireless keyboard with a backup of its settings, in every state that the page tells
//! about, and the headset with what only a headset has to tell.

use mygearpanel_core::{Equalizer, HeadsetSettingKind, HubLight, KeyLayer, SettingKind};

use super::{headset_with_settings, keyboard_with_pairs};
use crate::app::{HelpTopic, Msg};
use crate::devices::{
    BackupState, Comparison, DeviceView, FailureReason, LightNote, RestoreFailure, RestorePart,
    RestoreProblem, RestoreState, RestoreView,
};

const KEYS: RestorePart = RestorePart::Keys(KeyLayer::Plain);
const FN_KEYS: RestorePart = RestorePart::Keys(KeyLayer::WithFn);
const SLEEP: RestorePart = RestorePart::Setting(SettingKind::Sleep);
const DEBOUNCE: RestorePart = RestorePart::Setting(SettingKind::Debounce);
const LIGHT: RestorePart = RestorePart::Setting(SettingKind::StoredLight);

/// 2 December 2026, in seconds since 1970.
const SAVED_AT: u64 = 1_796_169_600;

/// What there is to say about the backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupSample {
    /// There is none yet.
    None,
    /// The file is damaged.
    Damaged,
    /// There is one.
    Saved,
    /// Its explanation is open.
    Help,
    /// It is being compared.
    Comparing,
    /// Some of it differs, and there is everything to tell about it.
    Differs,
    /// All that differs stays as it is, and it is the second backup.
    LeftOut,
    /// Nothing differs.
    Same,
    /// It could not be compared.
    NotCompared,
    /// It is being put back.
    Restoring,
    /// It is back.
    Restored,
    /// Putting it back broke off.
    Failed,
}

impl BackupSample {
    /// Returns its name on the command line.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::None => "keyboard-backup-none",
            Self::Damaged => "keyboard-backup-damaged",
            Self::Saved => "keyboard-backup",
            Self::Help => "keyboard-backup-help",
            Self::Comparing => "keyboard-backup-comparing",
            Self::Differs => "keyboard-backup-differs",
            Self::LeftOut => "keyboard-backup-left-out",
            Self::Same => "keyboard-backup-same",
            Self::NotCompared => "keyboard-backup-not-compared",
            Self::Restoring => "keyboard-backup-restoring",
            Self::Restored => "keyboard-backup-restored",
            Self::Failed => "keyboard-backup-failed",
        }
    }
}

/// Returns the keyboard as it is found.
pub(super) fn keyboard(sample: BackupSample) -> DeviceView {
    let backup = match sample {
        BackupSample::None => BackupState::Missing,
        BackupSample::Damaged => BackupState::Unreadable,
        _ => BackupState::Saved {
            at: Some(SAVED_AT),
            parts: vec![
                KEYS,
                FN_KEYS,
                RestorePart::KeyColors,
                SLEEP,
                DEBOUNCE,
                LIGHT,
            ],
            follows_damaged: sample == BackupSample::LeftOut,
        },
    };
    let failed = |restored, missing| {
        RestoreState::Failed(RestoreFailure {
            restored,
            missing,
            problem: RestoreProblem::Device(FailureReason::TimedOut),
        })
    };
    let state = match sample {
        BackupSample::None | BackupSample::Damaged | BackupSample::Saved | BackupSample::Help => {
            RestoreState::Idle
        }
        BackupSample::Comparing => RestoreState::Comparing,
        BackupSample::Differs | BackupSample::LeftOut | BackupSample::Same => {
            RestoreState::Compared
        }
        BackupSample::NotCompared => failed(Vec::new(), Vec::new()),
        BackupSample::Restoring => RestoreState::Restoring {
            restored: vec![KEYS],
            current: RestorePart::KeyColors,
            waiting: vec![LIGHT],
        },
        BackupSample::Restored => RestoreState::Restored(vec![KEYS, RestorePart::KeyColors, LIGHT]),
        BackupSample::Failed => failed(vec![KEYS], vec![RestorePart::KeyColors, LIGHT]),
    };
    let found = match sample {
        BackupSample::Differs
        | BackupSample::Restoring
        | BackupSample::Restored
        | BackupSample::Failed => Comparison {
            parts: vec![KEYS, RestorePart::KeyColors, LIGHT],
            kept_macros: 2,
            lost_macros: 1,
            leaves_out_reset: true,
            left_out: vec![FN_KEYS],
            light: Some(LightNote::GetsLastColor),
            ..Comparison::default()
        },
        BackupSample::LeftOut => Comparison {
            left_out: vec![KEYS, SLEEP, LIGHT],
            kept_macros: 1,
            lost_pairs: 1,
            light: Some(LightNote::LacksColor),
            ..Comparison::default()
        },
        _ => Comparison::default(),
    };
    DeviceView {
        restore: Some(RestoreView {
            backup,
            state,
            found,
        }),
        ..keyboard_with_pairs(None)
    }
}

/// Returns the headset with a backup that differs, or after a restore that failed in part.
pub(super) fn headset(sample: BackupSample) -> DeviceView {
    let part = |kind| RestorePart::Setting(SettingKind::Headset(kind));
    let preset = part(HeadsetSettingKind::MicPreset);
    let wheel = part(HeadsetSettingKind::Wheel);
    let light = part(HeadsetSettingKind::HubLight(HubLight::First));
    let curve = RestorePart::Curve(Equalizer::Game);
    let parts = vec![preset, wheel, light, curve];
    let state = if sample == BackupSample::Failed {
        RestoreState::Failed(RestoreFailure {
            restored: vec![preset, curve],
            missing: vec![wheel],
            problem: RestoreProblem::NotKept,
        })
    } else {
        RestoreState::Compared
    };
    DeviceView {
        restore: Some(RestoreView {
            backup: BackupState::Saved {
                at: Some(SAVED_AT),
                parts,
                follows_damaged: false,
            },
            state,
            found: Comparison {
                parts: vec![preset, wheel, curve],
                left_out: vec![light],
                is_hub_missing: true,
                lost_curves: vec![Equalizer::Game],
                ..Comparison::default()
            },
        }),
        ..headset_with_settings()
    }
}

/// Returns what the user does to see the card.
pub(super) fn steps(sample: BackupSample) -> Vec<Msg> {
    /// The place of the tab "Device", for the keyboard and the headset.
    const DEVICE_TAB: usize = 4;

    let help = (sample == BackupSample::Help).then_some(Msg::ToggleHelp(HelpTopic::Backup));
    [Msg::SelectTab(DEVICE_TAB)]
        .into_iter()
        .chain(help)
        .collect()
}
