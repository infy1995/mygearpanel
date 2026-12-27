//! The pairs of keys that cancel each other, in the keyboard's block of keys.
//!
//! Pure functions, no I/O. The byte layout and its sources are in
//! `docs/protocols/sonix.md`, "Keys" and "Key positions".

use mygearpanel_core::{Error, HalfPair, KeyPair, KeyPairs, PairRule, PartId, Result};

use crate::layout::has_usage;
use crate::protocol::{Block, check_len};
use crate::records::{EMPTY, PAIR, PLAIN, Record, plain_record, records, set_record};

/// How many pairs are stored at most, the limit of the maker's configurator.
pub(crate) const MAX_PAIRS: u8 = 40;

/// What the record of a key says, as far as pairs go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    /// It types its own usage.
    Plain,
    /// It is one of this pair.
    Pair(KeyPair),
    /// Anything else.
    Other,
}

/// Returns the pairs in the contents of [`Block::Keys`], and the parts that cannot
/// be in one.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `contents` is not the whole block.
pub(crate) fn decode_key_pairs(contents: &[u8]) -> Result<KeyPairs> {
    check_len(Block::Keys, contents)?;
    let works: Vec<_> = records(contents)
        .map(|(key, record)| (key, decode_work(record, key)))
        .collect();

    let mut pairs = KeyPairs::default();
    for &(key, work) in &works {
        match work {
            Work::Plain => {}
            Work::Other => {
                pairs.taken.insert(key);
            }
            Work::Pair(pair) => {
                let partner = if pair.first == key {
                    pair.second
                } else {
                    pair.first
                };
                if !works.contains(&(partner, work)) {
                    pairs.halves.push(HalfPair { key, partner });
                } else if !pairs.pairs.contains(&pair) {
                    pairs.pairs.push(pair);
                }
            }
        }
    }
    Ok(pairs)
}

/// Returns the contents to write to [`Block::Keys`] for `pair`, when the keyboard has
/// given `current`; they are the same if it holds the pair already, in either order.
/// Every other key stays. Returns `None` if one of the two keys is not free any more, or if there is
/// no room for one more pair.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `current` is not the whole block.
// the record of both keys: [0] 0x0b  [1] mode  [2] usage 1  [3] usage 2
pub(crate) fn with_key_pair(current: &[u8], pair: KeyPair) -> Result<Option<Vec<u8>>> {
    let pairs = decode_key_pairs(current)?;
    let KeyPair {
        first,
        second,
        rule,
    } = pair;
    if [pair, mirrored(pair)]
        .iter()
        .any(|it| pairs.pairs.contains(it))
    {
        return Ok(Some(current.to_vec()));
    }
    let couple = [first, second];
    let is_whole = |it: &KeyPair| couple.contains(&it.first) && couple.contains(&it.second);
    let has_room = pairs.pairs.iter().any(is_whole) || pairs.pairs.len() < usize::from(MAX_PAIRS);
    if !has_room || !can_join(&pairs, first, second) || !can_join(&pairs, second, first) {
        return Ok(None);
    }
    let record = [PAIR, mode_of(rule), first.0, second.0];
    let mut changed = current.to_vec();
    set_record(&mut changed, first, record);
    set_record(&mut changed, second, record);
    Ok(Some(changed))
}

/// Returns the contents to write to [`Block::Keys`] to make `first` and `second`
/// plain keys, when the keyboard has given `current`. Only a key that holds a pair
/// with the other one is changed; if none does and both are plain, the contents are
/// the same. Otherwise returns `None`: the keys do something else by now.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if `current` is not the whole block.
// the record of a plain key: [0] 0x02  [1] 0x00  [2] usage  [3] 0x00
pub(crate) fn without_key_pair(
    current: &[u8],
    first: PartId,
    second: PartId,
) -> Result<Option<Vec<u8>>> {
    let pairs = decode_key_pairs(current)?;
    let mut changed = current.to_vec();
    let mut is_held = false;
    for (key, partner) in [(first, second), (second, first)] {
        if holds(&pairs, key, partner) {
            is_held = true;
            set_record(&mut changed, key, plain_record(key));
        }
    }
    let are_plain = is_plain(&pairs, first) && is_plain(&pairs, second);
    Ok((is_held || are_plain).then_some(changed))
}

/// Checks that `first` and `second` are two keys that can be a pair.
///
/// # Errors
///
/// Returns [`Error::Protocol`] if they are the same one, or if one of them has no
/// usage or is not on the keyboard.
pub(crate) fn check_keys(first: PartId, second: PartId) -> Result<()> {
    if first == second {
        return Err(Error::Protocol {
            message: format!("part 0x{:02x} cannot be a pair with itself", first.0),
        });
    }
    match [first, second].into_iter().find(|&key| !has_usage(key)) {
        Some(key) => Err(Error::Protocol {
            message: format!("part 0x{:02x} cannot be in a pair", key.0),
        }),
        None => Ok(()),
    }
}

/// Returns what `record`, at the position of `key`, says.
// a plain key: [0] 0x02  [1] 0x00  [2] usage  [3] 0x00, or only zeros
// a pair: [0] 0x0b  [1] mode  [2] usage 1  [3] usage 2
fn decode_work(record: Record, key: PartId) -> Work {
    if !has_usage(key) {
        return Work::Other;
    }
    match record {
        EMPTY => Work::Plain,
        [PLAIN, 0x00, usage, 0x00] if usage == key.0 => Work::Plain,
        [PAIR, mode, first, second] => {
            let (first, second) = (PartId(first), PartId(second));
            let names_key = first == key || second == key;
            match rule_of(mode) {
                Some(rule) if names_key && check_keys(first, second).is_ok() => {
                    Work::Pair(KeyPair {
                        first,
                        second,
                        rule,
                    })
                }
                _ => Work::Other,
            }
        }
        _ => Work::Other,
    }
}

/// Returns the rule that `mode` stands for, or `None` if it is not known.
const fn rule_of(mode: u8) -> Option<PairRule> {
    match mode {
        1 => Some(PairRule::First),
        2 => Some(PairRule::Second),
        3 => Some(PairRule::Latest),
        4 => Some(PairRule::Neither),
        _ => None,
    }
}

/// Returns the mode of a pair with `rule`.
const fn mode_of(rule: PairRule) -> u8 {
    match rule {
        PairRule::First => 1,
        PairRule::Second => 2,
        PairRule::Latest => 3,
        PairRule::Neither => 4,
    }
}

/// Returns the pair that names its keys in the other order and means the same.
const fn mirrored(pair: KeyPair) -> KeyPair {
    let rule = match pair.rule {
        PairRule::First => PairRule::Second,
        PairRule::Second => PairRule::First,
        PairRule::Latest | PairRule::Neither => pair.rule,
    };
    KeyPair {
        first: pair.second,
        second: pair.first,
        rule,
    }
}

/// Tells whether `key` holds a pair with `partner`, whole or half.
fn holds(pairs: &KeyPairs, key: PartId, partner: PartId) -> bool {
    let couple = [key, partner];
    pairs.halves.contains(&HalfPair { key, partner })
        || pairs
            .pairs
            .iter()
            .any(|pair| couple.contains(&pair.first) && couple.contains(&pair.second))
}

/// Tells whether `key` is a plain one.
fn is_plain(pairs: &KeyPairs, key: PartId) -> bool {
    let is_paired = pairs
        .pairs
        .iter()
        .any(|it| [it.first, it.second].contains(&key));
    let is_half = pairs.halves.iter().any(|half| half.key == key);
    !is_paired && !is_half && !pairs.taken.contains(&key)
}

/// Tells whether `key` can get a pair with `partner`: it holds one already, or it is
/// plain and no half pair of a third key names it.
fn can_join(pairs: &KeyPairs, key: PartId, partner: PartId) -> bool {
    let mut halves = pairs.halves.iter();
    let is_wanted = halves.any(|half| half.partner == key && half.key != partner);
    holds(pairs, key, partner) || (is_plain(pairs, key) && !is_wanted)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use mygearpanel_core::HalfPair;

    use super::*;
    use crate::captured;
    use crate::layout::{ALU104_LAYOUT, part_at};

    const A: PartId = PartId(0x04);
    const D: PartId = PartId(0x07);
    const F: PartId = PartId(0x09);
    const S: PartId = PartId(0x16);
    const X: PartId = PartId(0x1B);
    const FN: PartId = PartId(0xF0);

    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing tables,
    // receiver: A and D with the modes 1, 2, 3 and 4
    const FIRST: [u8; 4] = [0x0B, 0x01, 0x04, 0x07];
    const SECOND: [u8; 4] = [0x0B, 0x02, 0x04, 0x07];
    const LATEST: [u8; 4] = [0x0B, 0x03, 0x04, 0x07];
    const NEITHER: [u8; 4] = [0x0B, 0x04, 0x04, 0x07];

    /// Returns the captured table with other records for some keys.
    fn table(records: &[(PartId, [u8; 4])]) -> Vec<u8> {
        let mut table = captured::keys();
        for &(key, record) in records {
            table[start_of(key)..][..4].copy_from_slice(&record);
        }
        table
    }

    /// Returns the captured table without a pair.
    fn plain_table(records: &[(PartId, [u8; 4])]) -> Vec<u8> {
        table(&[&[(A, plain(A)), (D, plain(D))], records].concat())
    }

    /// Returns where the record of `key` starts.
    fn start_of(key: PartId) -> usize {
        let position = (0..=u8::MAX).find(|&position| part_at(position) == Some(key));
        usize::from(position.unwrap()) * 4
    }

    fn plain(key: PartId) -> [u8; 4] {
        [0x02, 0x00, key.0, 0x00]
    }

    fn pair(first: PartId, second: PartId, rule: PairRule) -> KeyPair {
        KeyPair {
            first,
            second,
            rule,
        }
    }

    fn half(key: PartId, partner: PartId) -> HalfPair {
        HalfPair { key, partner }
    }

    /// The parts that no table lets into a pair: Fn and those above the number pad.
    fn never_paired() -> BTreeSet<PartId> {
        (0xF0..=0xF4).map(PartId).collect()
    }

    /// Returns the parts that are taken besides [`never_paired`].
    fn taken_keys(pairs: &KeyPairs) -> Vec<PartId> {
        pairs.taken.difference(&never_paired()).copied().collect()
    }

    #[test]
    fn key_pairs_of_the_capture_are_a_and_d() {
        let pairs = decode_key_pairs(&captured::keys()).unwrap();

        assert_eq!(pairs.pairs, [pair(A, D, PairRule::Latest)]);
        assert_eq!(pairs.halves, []);
        assert_eq!(pairs.taken, never_paired());
    }

    #[test]
    fn keys_with_a_usage_are_plain_in_the_capture_under_their_part_number() {
        let table = captured::keys();
        let keys = ALU104_LAYOUT.parts().map(|part| part.id);
        let keys: Vec<_> = keys.filter(|&key| has_usage(key)).collect();

        assert_eq!(keys.len(), 103);
        for key in keys.into_iter().filter(|key| ![A, D].contains(key)) {
            assert_eq!(table[start_of(key)..][..4], plain(key), "{key:?}");
        }
    }

    #[test]
    fn every_mode_of_the_capture_has_its_rule() {
        for (record, rule) in [
            (FIRST, PairRule::First),
            (SECOND, PairRule::Second),
            (LATEST, PairRule::Latest),
            (NEITHER, PairRule::Neither),
        ] {
            let stored = table(&[(A, record), (D, record)]);

            let pairs = decode_key_pairs(&stored).unwrap();
            let changed = with_key_pair(&captured::keys(), pair(A, D, rule)).unwrap();

            assert_eq!(pairs.pairs, [pair(A, D, rule)]);
            assert_eq!(changed, Some(stored));
        }
    }

    #[test]
    fn two_pairs_of_the_capture_are_read_in_the_order_of_their_records() {
        // capture: docs/protocols/captures/sonix-alu104-onionite.md, Writing tables,
        // receiver
        let record = [0x0B, 0x03, 0x1B, 0x16];

        let pairs = decode_key_pairs(&table(&[(S, record), (X, record)])).unwrap();

        let latest = PairRule::Latest;
        assert_eq!(pairs.pairs, [pair(A, D, latest), pair(X, S, latest)]);
        assert_eq!(pairs.halves, []);
    }

    #[test]
    fn a_new_pair_changes_two_records_only() {
        let record = [0x0B, 0x04, 0x1B, 0x16];

        let changed = with_key_pair(&captured::keys(), pair(X, S, PairRule::Neither)).unwrap();

        assert_eq!(changed, Some(table(&[(X, record), (S, record)])));
    }

    #[test]
    fn a_pair_in_the_other_order_that_means_the_same_is_not_changed() {
        for (record, same) in [
            (LATEST, PairRule::Latest),
            (NEITHER, PairRule::Neither),
            (FIRST, PairRule::Second),
            (SECOND, PairRule::First),
        ] {
            let stored = table(&[(A, record), (D, record)]);
            for rule in [
                PairRule::Latest,
                PairRule::Neither,
                PairRule::First,
                PairRule::Second,
            ] {
                let changed = with_key_pair(&stored, pair(D, A, rule)).unwrap();

                let new = [0x0B, mode_of(rule), 0x07, 0x04];
                let expected = if rule == same {
                    stored.clone()
                } else {
                    table(&[(A, new), (D, new)])
                };
                assert_eq!(changed, Some(expected), "{record:02x?} {rule:?}");
            }
        }
    }

    #[test]
    fn separating_two_different_halves_gives_plain_keys_back() {
        for d in [FIRST, [0x0B, 0x03, 0x07, 0x04]] {
            let stored = table(&[(A, LATEST), (D, d)]);
            for (first, second) in [(A, D), (D, A)] {
                let changed = without_key_pair(&stored, first, second).unwrap();

                assert_eq!(changed, Some(plain_table(&[])), "{d:02x?}");
            }
        }
    }

    #[test]
    fn separating_gives_plain_keys_back() {
        // In both orders, whatever the pair has.
        for (first, second) in [(A, D), (D, A)] {
            let changed = without_key_pair(&captured::keys(), first, second).unwrap();

            assert_eq!(changed, Some(plain_table(&[])));
        }
    }

    #[test]
    fn a_pair_record_on_one_key_is_a_half() {
        for (stored, halves) in [
            (plain_table(&[(A, LATEST)]), vec![half(A, D)]),
            (plain_table(&[(D, LATEST)]), vec![half(D, A)]),
            // Both name each other, but not with the same record.
            (table(&[(D, FIRST)]), vec![half(A, D), half(D, A)]),
            // The other key is in a pair of its own.
            (
                table(&[(D, [0x0B, 3, 7, 9]), (F, [0x0B, 3, 7, 9])]),
                vec![half(A, D)],
            ),
        ] {
            let pairs = decode_key_pairs(&stored).unwrap();

            assert_eq!(pairs.halves, halves);
            assert!(!pairs.pairs.contains(&pair(A, D, PairRule::Latest)));
            assert_eq!(taken_keys(&pairs), []);
        }
    }

    #[test]
    fn separating_a_half_changes_only_the_key_that_holds_it() {
        let used = [0x03, 0xE2, 0x00, 0x00];
        for other in [[0; 4], used, [0x0B, 3, 7, 9]] {
            let stored = table(&[(D, other)]);

            let changed = without_key_pair(&stored, A, D).unwrap();

            assert_eq!(changed, Some(table(&[(A, plain(A)), (D, other)])));
        }
    }

    #[test]
    fn a_half_can_be_made_whole_but_its_other_key_is_not_free_for_another_pair() {
        let stored = plain_table(&[(A, LATEST)]);

        let whole = with_key_pair(&stored, pair(A, D, PairRule::Latest)).unwrap();
        let other = with_key_pair(&stored, pair(D, F, PairRule::Latest)).unwrap();

        assert_eq!(whole, Some(captured::keys()));
        assert_eq!(other, None);
    }

    #[test]
    fn a_pair_record_that_does_not_name_its_key_is_taken() {
        let pairs = decode_key_pairs(&table(&[(S, LATEST)])).unwrap();

        assert_eq!(taken_keys(&pairs), [S]);
        assert_eq!(pairs.halves, []);
        assert_eq!(pairs.pairs.len(), 1);
    }

    #[test]
    fn a_pair_record_with_a_partner_that_is_no_key_is_taken() {
        // Itself, a key that this keyboard does not have, and the number of Fn.
        for partner in [S.0, 0xE7, FN.0] {
            let record = [0x0B, 0x03, S.0, partner];

            let pairs = decode_key_pairs(&table(&[(S, record)])).unwrap();

            assert_eq!(taken_keys(&pairs), [S], "{partner:02x}");
            assert_eq!(pairs.halves, []);
        }
    }

    #[test]
    fn an_empty_record_is_a_plain_key() {
        let stored = table(&[(S, [0; 4]), (X, [0; 4])]);

        let pairs = decode_key_pairs(&stored).unwrap();
        let separated = without_key_pair(&stored, S, X).unwrap();
        let paired = with_key_pair(&stored, pair(S, X, PairRule::First)).unwrap();

        assert_eq!(taken_keys(&pairs), []);
        assert_eq!(separated, Some(stored));
        let record = [0x0B, 0x01, 0x16, 0x1B];
        assert_eq!(paired, Some(table(&[(S, record), (X, record)])));
    }

    #[test]
    fn a_key_with_other_work_is_taken() {
        // Another key, a media key, a function of the keyboard, and records that only
        // begin or end like a plain one.
        for record in [
            [0x02, 0x00, 0x04, 0x00],
            [0x03, 0xE2, 0x00, 0x00],
            [0x0D, 0x00, 0x00, 0x66],
            [0x02, 0x01, 0x16, 0x00],
            [0x02, 0x00, 0x16, 0x01],
            [0x00, 0x00, 0x16, 0x00],
        ] {
            let stored = table(&[(S, record)]);

            let pairs = decode_key_pairs(&stored).unwrap();

            assert_eq!(taken_keys(&pairs), [S], "{record:02x?}");
            for (first, second) in [(S, X), (X, S)] {
                let new = pair(first, second, PairRule::Latest);
                assert_eq!(with_key_pair(&stored, new).unwrap(), None);
                assert_eq!(without_key_pair(&stored, first, second).unwrap(), None);
            }
        }
    }

    #[test]
    fn an_unknown_mode_is_taken() {
        for mode in [0x00, 0x05, 0xFF] {
            let record = [0x0B, mode, 0x04, 0x07];

            let pairs = decode_key_pairs(&table(&[(A, record), (D, record)])).unwrap();

            assert_eq!(taken_keys(&pairs), [A, D], "{mode}");
            assert_eq!(pairs.pairs, []);
        }
    }

    #[test]
    fn a_key_of_another_pair_is_left_alone() {
        for (first, second) in [(A, S), (S, D)] {
            let new = pair(first, second, PairRule::Latest);

            let paired = with_key_pair(&captured::keys(), new).unwrap();
            let separated = without_key_pair(&captured::keys(), first, second).unwrap();

            assert_eq!(paired, None);
            assert_eq!(separated, None);
        }
    }

    #[test]
    fn no_more_than_40_pairs_are_stored() {
        let keys = ALU104_LAYOUT.parts().map(|part| part.id);
        let keys: Vec<_> = keys.filter(|&key| has_usage(key)).collect();
        let (couples, _) = keys.as_chunks::<2>();
        let mut stored = plain_table(&[]);
        for &[first, second] in &couples[..40] {
            let new = pair(first, second, PairRule::Latest);
            stored = with_key_pair(&stored, new).unwrap().unwrap();
        }

        let [first, second] = couples[40];
        let one_more = with_key_pair(&stored, pair(first, second, PairRule::Latest));
        // Two halves that name each other are no pair yet.
        let mut with_halves = stored.clone();
        set_record(&mut with_halves, first, [PAIR, 1, first.0, second.0]);
        set_record(&mut with_halves, second, [PAIR, 3, first.0, second.0]);
        let whole = with_key_pair(&with_halves, pair(first, second, PairRule::Latest));
        let [first, second] = couples[0];
        let another_rule = with_key_pair(&stored, pair(first, second, PairRule::First));

        assert_eq!(decode_key_pairs(&stored).unwrap().pairs.len(), 40);
        assert_eq!(one_more.unwrap(), None);
        assert_eq!(decode_key_pairs(&with_halves).unwrap().halves.len(), 2);
        assert_eq!(whole.unwrap(), None);
        assert!(another_rule.unwrap().is_some_and(|table| table != stored));
    }

    #[test]
    fn keys_that_can_never_be_a_pair_are_an_error() {
        assert!(check_keys(A, D).is_ok());
        // The same one twice, no usage, Fn, the calculator and a key that only the
        // table names.
        for other in [A, PartId(0x00), FN, PartId(0xF1), PartId(0xE7)] {
            for (first, second) in [(A, other), (other, A)] {
                let result = check_keys(first, second);

                assert!(matches!(result, Err(Error::Protocol { .. })), "{other:?}");
            }
        }
    }

    #[test]
    fn table_with_wrong_length_is_rejected() {
        for contents in [&[][..], &captured::keys()[..508]] {
            let results = [
                decode_key_pairs(contents).map(|_| ()),
                with_key_pair(contents, pair(A, D, PairRule::Latest)).map(|_| ()),
                without_key_pair(contents, A, D).map(|_| ()),
            ];

            for result in results {
                assert!(matches!(result, Err(Error::Protocol { .. })));
            }
        }
    }
}
