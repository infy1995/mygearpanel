//! What of a backup can go back into the keyboard.
//!
//! Pure functions, no I/O. The rules and the reasons for them are in
//! `docs/protocols/sonix.md`, "Decisions".

use std::collections::BTreeSet;

use mygearpanel_core::{
    Backup, BackupContents, Error, KeyLayer, KeyTable, KeyTableChanges, PartId, Result, Setting,
    SettingKind,
};

use crate::key_colors::decode_key_colors;
use crate::lighting::decode_light;
use crate::protocol::{Block, check_len, debounce_level, sleep_minutes};
use crate::records::{EMPTY, MACRO, PAIR, RESET, Record, records, set_record};
use crate::stored_keys::{block_of, default_record, is_factory_reset, is_fixed};

/// The blocks in a backup and their names there, in this order. The device info
/// is not one of them: nothing in it can be changed.
pub(crate) const BACKUP_BLOCKS: [(&str, Block); 5] = [
    ("settings", Block::Settings),
    ("lighting", Block::Lighting),
    ("keys", Block::Keys),
    ("fn-keys", Block::FnKeys),
    ("key-colors", Block::KeyColors),
];

/// Returns what `backup` holds.
///
/// The settings and the light are taken apart, because their blocks cannot be written as
/// they were read. A sleep time or a debounce level that is not known is only named.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if a block is missing or has another length, or if there is
/// one that is not known.
pub(crate) fn decode_backup(backup: &Backup) -> Result<BackupContents> {
    let is_known = |name| BACKUP_BLOCKS.iter().any(|(known, _)| *known == name);
    if !backup.names().all(is_known) {
        return Err(damaged("a block is not known"));
    }
    let [settings, lighting, keys, fn_keys, key_colors] = BACKUP_BLOCKS;
    let contents_of = |(name, block): (&str, Block)| {
        let contents = backup
            .block(name)
            .ok_or_else(|| damaged("a block is missing"))?;
        check_len(block, contents)?;
        Ok(contents)
    };
    let stored = contents_of(settings)?;
    let sleep = sleep_minutes(stored).ok().map(Setting::Sleep);
    let debounce = debounce_level(stored)?.map(Setting::Debounce);
    let light = Setting::StoredLight(decode_light(contents_of(lighting)?)?);
    let known = [
        (SettingKind::Sleep, sleep.is_some()),
        (SettingKind::Debounce, debounce.is_some()),
    ];
    let unknown = known.into_iter().filter(|(_, is_known)| !is_known);
    Ok(BackupContents {
        unknown: unknown.map(|(kind, _)| kind).collect(),
        settings: sleep.into_iter().chain(debounce).chain([light]).collect(),
        keys: vec![
            (KeyLayer::Plain, KeyTable(contents_of(keys)?.to_vec())),
            (KeyLayer::WithFn, KeyTable(contents_of(fn_keys)?.to_vec())),
        ],
        key_colors: Some(decode_key_colors(contents_of(key_colors)?)?),
        curves: Vec::new(),
    })
}

/// Returns the contents to write to the block of `layer` to put `table` back, when the
/// keyboard has given `current`, and what that changes.
///
/// - A key that plays a macro keeps it. A pair with it would be only a half, so its other
///   key gets its default.
/// - A macro of the table is not there any more, so its key gets its default.
/// - The factory reset is never written. Where the table has it on the key that has it from
///   the factory, that key stays as it is.
/// - A position without a key and a key that [is fixed](is_fixed) stay as they are.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if one of the two is not the whole block.
pub(crate) fn with_table(
    layer: KeyLayer,
    current: &[u8],
    table: &KeyTable,
) -> Result<(Vec<u8>, KeyTableChanges)> {
    let block = block_of(layer);
    check_len(block, current)?;
    check_len(block, &table.0)?;
    let plays_macro = |(key, record): (PartId, Record)| (record[0] == MACRO).then_some(key);
    let playing: BTreeSet<PartId> = records(current).filter_map(plays_macro).collect();

    let mut wanted = current.to_vec();
    let mut changes = KeyTableChanges::default();
    for ((key, now), (_, saved)) in records(current).zip(records(&table.0)) {
        let default = default_record(layer, key);
        // An empty record stands for the default.
        let meaning = |record| if record == EMPTY { default } else { record };
        let has_reset = |record| is_factory_reset(layer, key, record);
        if is_fixed(layer, key) || saved == now {
            continue;
        }
        if now[0] == MACRO {
            changes.kept_macros += 1;
            continue;
        }
        if has_reset(saved) {
            changes.leaves_out_reset |= !has_reset(now);
            continue;
        }
        let record = match saved {
            [MACRO, ..] => {
                changes.lost_macros += 1;
                default
            }
            // On any other key the reset is a mistake.
            RESET => default,
            [PAIR, _, first, second]
                if [first, second]
                    .iter()
                    .any(|&it| playing.contains(&PartId(it))) =>
            {
                changes.lost_pairs += 1;
                default
            }
            _ => meaning(saved),
        };
        if has_reset(now) || record != meaning(now) {
            changes.changed += 1;
            set_record(&mut wanted, key, record);
        }
    }
    Ok((wanted, changes))
}

/// Returns the error for a backup that cannot be used because of `reason`.
fn damaged(reason: &str) -> Error {
    Error::Protocol {
        message: format!("the backup cannot be used: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{DebounceLevel, SleepTime, backup_text};

    use super::*;
    use crate::captured;
    use crate::driver::info_of;
    use crate::models::MODELS;
    use crate::records::check_no_new_reset;

    const A: PartId = PartId(0x04);
    const D: PartId = PartId(0x07);
    const J: PartId = PartId(0x0D);
    const DELETE: PartId = PartId(0x4C);
    const F1: PartId = PartId(0x3A);
    const LAYERS: [KeyLayer; 2] = [KeyLayer::Plain, KeyLayer::WithFn];
    const TYPES_B: Record = [0x02, 0x00, 0x05, 0x00];
    const PLAYS: Record = [MACRO, 0x01, 0x00, 0x01];

    /// Returns the captured table of `layer` with other records for some keys.
    fn table(layer: KeyLayer, records: &[(PartId, Record)]) -> Vec<u8> {
        let mut table = match layer {
            KeyLayer::Plain => captured::keys(),
            KeyLayer::WithFn => captured::fn_keys(),
        };
        for &(key, record) in records {
            set_record(&mut table, key, record);
        }
        table
    }

    /// Puts the table with `saved` back into a keyboard with `now` and checks what is true
    /// of every such change. Returns the record of `key` then, and what changed.
    fn restored(
        layer: KeyLayer,
        now: &[(PartId, Record)],
        saved: &[(PartId, Record)],
        key: PartId,
    ) -> (Record, KeyTableChanges) {
        let current = table(layer, now);
        let saved = KeyTable(table(layer, saved));
        let (wanted, changes) = with_table(layer, &current, &saved).unwrap();
        assert!(check_no_new_reset(&current, &wanted).is_ok());
        assert_eq!(changes.changed > 0, wanted != current);
        // What was put back needs no second change.
        let (again, second) = with_table(layer, &wanted, &saved).unwrap();
        assert_eq!((again, second.changed), (wanted.clone(), 0));
        let record = records(&wanted).find(|(it, _)| *it == key).unwrap().1;
        (record, changes)
    }

    fn changed(count: usize) -> KeyTableChanges {
        KeyTableChanges {
            changed: count,
            ..KeyTableChanges::default()
        }
    }

    /// Returns the text of a backup with a settings block that has these values.
    fn text(minutes: u8, level: u8, blocks: usize) -> String {
        let mut settings = vec![0; Block::Settings.len()];
        settings[3] = minutes;
        settings[4] = level;
        let contents = [
            settings,
            vec![0; Block::Lighting.len()],
            captured::keys(),
            captured::fn_keys(),
            vec![0; Block::KeyColors.len()],
        ];
        let names = BACKUP_BLOCKS.map(|(name, _)| name);
        let blocks: Vec<_> = names.into_iter().zip(contents).take(blocks).collect();
        backup_text(&info_of(MODELS[0]), &blocks)
    }

    fn parse(text: &str) -> Backup {
        Backup::parse(text.as_bytes(), &info_of(MODELS[0])).unwrap()
    }

    #[test]
    fn backup_is_taken_apart_into_what_can_be_changed() {
        let contents = decode_backup(&parse(&text(3, 2, 5))).unwrap();

        assert_eq!(
            contents.settings[..2],
            [
                Setting::Sleep(SleepTime::after_minutes(3).unwrap()),
                Setting::Debounce(DebounceLevel::new(2).unwrap()),
            ]
        );
        assert!(matches!(contents.settings[2], Setting::StoredLight(_)));
        assert_eq!(
            contents.keys,
            [
                (KeyLayer::Plain, KeyTable(captured::keys())),
                (KeyLayer::WithFn, KeyTable(captured::fn_keys())),
            ]
        );
        assert!(contents.key_colors.is_some());
    }

    #[test]
    fn light_has_its_color_only_if_the_keyboard_told_it() {
        // The first bytes of the block: the effect fountain, and the color.
        for (told, color) in [("09ff8000", "ff8000"), ("09fdfdfd", "unknown")] {
            let zeros = format!("lighting {}", "0".repeat(32));
            let light = format!("lighting {told}000000000005030000000000");
            let text = text(3, 2, 5).replace(&zeros, &light);

            let contents = decode_backup(&parse(&text)).unwrap();

            let expected = format!("on fountain 100 3 - {color}");
            let expected = Setting::StoredLight(expected.parse().unwrap());
            assert_eq!(contents.settings[2], expected);
        }
    }

    #[test]
    fn values_that_are_not_known_are_only_named() {
        let contents = decode_backup(&parse(&text(31, 9, 5))).unwrap();

        assert_eq!(contents.settings.len(), 1);
        assert_eq!(
            contents.unknown,
            [SettingKind::Sleep, SettingKind::Debounce]
        );
    }

    #[test]
    fn backup_with_a_block_missing_too_many_or_of_another_length_is_refused() {
        let whole = text(3, 2, 5);
        for damaged in [
            text(3, 2, 4),
            whole.replace("end\n", "macros 00\nend\n"),
            whole.replace("\nkeys ", "\nkeys 00"),
        ] {
            let result = decode_backup(&parse(&damaged));

            assert!(matches!(result, Err(Error::Protocol { .. })));
        }
    }

    #[test]
    fn the_same_table_changes_nothing() {
        for layer in LAYERS {
            assert_eq!(restored(layer, &[], &[], A).1, changed(0));
        }
    }

    #[test]
    fn keys_get_the_work_of_the_table_back() {
        for layer in LAYERS {
            let default = default_record(layer, J);

            let back = restored(layer, &[(J, TYPES_B)], &[], J);
            let away = restored(layer, &[], &[(J, TYPES_B)], J);

            assert_eq!(back, (default, changed(1)));
            assert_eq!(away, (TYPES_B, changed(1)));
        }
    }

    #[test]
    fn a_pair_comes_back_on_both_keys() {
        let plain = |key: PartId| (key, [0x02, 0x00, key.0, 0x00]);

        let (record, changes) = restored(KeyLayer::Plain, &[plain(A), plain(D)], &[], A);

        assert_eq!(record[0], PAIR);
        assert_eq!(changes, changed(2));
    }

    #[test]
    fn an_empty_record_is_the_default_and_never_written() {
        for layer in LAYERS {
            let default = default_record(layer, J);

            assert_eq!(
                restored(layer, &[], &[(J, EMPTY)], J),
                (default, changed(0))
            );
            assert_eq!(
                restored(layer, &[(J, EMPTY)], &[(J, default)], J),
                (EMPTY, changed(0))
            );
            assert_eq!(
                restored(layer, &[(J, TYPES_B)], &[(J, EMPTY)], J),
                (default, changed(1))
            );
        }
    }

    #[test]
    fn a_key_that_plays_a_macro_keeps_it() {
        for layer in LAYERS {
            let (record, changes) = restored(layer, &[(J, PLAYS)], &[], J);

            assert_eq!(record, PLAYS);
            assert_eq!((changes.changed, changes.kept_macros), (0, 1));
        }
    }

    #[test]
    fn a_macro_of_the_table_becomes_the_default() {
        for layer in LAYERS {
            let default = default_record(layer, J);

            let (record, changes) = restored(layer, &[(J, TYPES_B)], &[(J, PLAYS)], J);

            assert_eq!(record, default);
            assert_eq!((changes.changed, changes.lost_macros), (1, 1));
        }
    }

    #[test]
    fn a_pair_with_a_key_that_plays_a_macro_does_not_come_back_as_a_half() {
        let now = [(A, PLAYS), (D, [0x02, 0x00, D.0, 0x00])];

        let (record, changes) = restored(KeyLayer::Plain, &now, &[], D);

        assert_eq!(record, [0x02, 0x00, D.0, 0x00]);
        assert_eq!((changes.changed, changes.kept_macros), (0, 1));
        assert_eq!(changes.lost_pairs, 1);
    }

    #[test]
    fn the_factory_reset_is_left_out() {
        let layer = KeyLayer::WithFn;
        let plain = default_record(layer, DELETE);
        for reset in [RESET, EMPTY] {
            let (record, changes) = restored(layer, &[(DELETE, plain)], &[(DELETE, reset)], DELETE);

            assert_eq!(record, plain);
            assert_eq!(changes.changed, 0);
            assert!(changes.leaves_out_reset);
        }
        // The same reset in another form is not left out: it is there.
        let same = restored(layer, &[(DELETE, EMPTY)], &[(DELETE, RESET)], DELETE);
        assert_eq!(same, (EMPTY, changed(0)));
        // On another key it is a mistake.
        for layer in LAYERS {
            let (record, _) = restored(layer, &[(J, TYPES_B)], &[(J, RESET)], J);
            assert_eq!(record, default_record(layer, J));
        }
    }

    #[test]
    fn a_reset_that_the_user_had_switched_off_goes_away_again() {
        let layer = KeyLayer::WithFn;
        let plain = default_record(layer, DELETE);
        for reset in [RESET, EMPTY] {
            let now = [(DELETE, reset)];

            let (record, changes) = restored(layer, &now, &[(DELETE, plain)], DELETE);

            assert_eq!((record, changes), (plain, changed(1)));
        }
    }

    #[test]
    fn fixed_keys_and_positions_without_a_key_stay() {
        let layer = KeyLayer::WithFn;
        assert_eq!(restored(layer, &[], &[(F1, TYPES_B)], F1).1, changed(0));
        for layer in LAYERS {
            let current = table(layer, &[]);
            // Position 97 has no key.
            let mut saved = current.clone();
            saved[97 * 4..][..4].copy_from_slice(&TYPES_B);

            let (wanted, changes) = with_table(layer, &current, &KeyTable(saved)).unwrap();

            assert_eq!((wanted, changes), (current, changed(0)));
        }
    }

    #[test]
    fn table_of_another_length_is_refused() {
        let whole = captured::keys();
        let short = whole[1..].to_vec();

        let saved = with_table(KeyLayer::Plain, &whole, &KeyTable(short.clone()));
        let current = with_table(KeyLayer::Plain, &short, &KeyTable(whole.clone()));

        assert!(matches!(saved, Err(Error::Protocol { .. })));
        assert!(matches!(current, Err(Error::Protocol { .. })));
    }
}
