//! Changes of the macros that break off at every place, and every way to go on.

use std::collections::BTreeSet;
use std::fs;

use mygearpanel_app::devices::{
    Command, MacroFailureReason, MacroTask, MacrosState, UnfinishedChange,
};

use super::setup::{
    Board, G, H, H_POSITION, J, Keyboard, LONG, LONGER, MUTE, Meddling, ONE, PLAIN, Players,
    READ_KEYS, READ_MACROS, Run, THREE, TWO, TYPED, TempDir, WITH_FN, change_g, check_holds,
    clear_macros, macros, places_to_break, put_foreign, replace, reset_keys, save,
};

/// A change that is broken off at every place.
struct Scenario {
    /// What was saved before it.
    before: Players,
    /// What somebody else did then.
    meddling: Option<Meddling>,
    /// The change.
    command: fn(&Keyboard) -> Command,
    /// What plays then.
    after: Players,
    /// Whether the change is about G.
    is_about_g: bool,
}

/// How a change breaks off.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Break {
    /// The keyboard was switched off, and forgets what it had not stored. The app notices it.
    Keyboard,
    /// The connection was lost. The app notices it, and the keyboard forgets nothing yet.
    Connection,
    /// The app was ended. The keyboard forgets nothing yet.
    App,
    /// Both were switched off.
    Both,
}

/// What the user does after the restart.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Next {
    Finish,
    RemoveAll,
    /// Another program was there first, and stored macros of its own.
    Foreign,
    /// Another program was there first, and changed G.
    KeyChanged,
}

impl Scenario {
    /// Returns the keyboard and the text of the file right before the change.
    fn prepare(&self, keeps_only_whole_blocks: bool) -> (Board, String) {
        let dir = TempDir::new();
        let keyboard = Keyboard::over(Board::new(keeps_only_whole_blocks));
        let mut run = Run::start(&dir, &keyboard);
        for (layer, part, text) in self.before {
            run.change(save(&keyboard, *layer, *part, text));
            assert_eq!(run.failure(), None);
        }
        if let Some(meddling) = self.meddling {
            keyboard.board().meddle(meddling);
        }
        let board = keyboard.board().clone();
        (board, dir.text())
    }

    /// Makes the change on a copy of `board`, which breaks off at the request `breaks_at`.
    /// Returns whether it was made all the same.
    fn run(
        &self,
        board: &Board,
        text: &str,
        breaks_at: Option<usize>,
    ) -> (TempDir, Keyboard, bool) {
        let dir = TempDir::new();
        dir.set_text(text);
        let keyboard = Keyboard::over(Board {
            file: dir.file(),
            ..board.clone()
        });
        let mut run = Run::start(&dir, &keyboard);
        let command = (self.command)(&keyboard);
        keyboard.take_requests();
        keyboard.board().breaks_at = breaks_at;
        run.send(command);
        run.settle();
        let is_made = run.failure().is_none();
        assert!(is_made || breaks_at.is_some());
        drop(run);
        let log = fs::read_to_string(dir.log()).unwrap();
        assert!(log.contains("macros"), "{log}");
        assert!(!TYPED.iter().any(|typed| log.contains(typed)), "{log}");
        (dir, keyboard, is_made)
    }

    /// Breaks the change off at every call and every packet of its writes, restarts everything
    /// and lets the user go on in every way.
    fn check(&self) {
        for keeps_only_whole_blocks in [false, true] {
            let (board, text) = self.prepare(keeps_only_whole_blocks);
            let (dir, keyboard, _) = self.run(&board, &text, None);
            let requests = keyboard.take_requests();
            check_holds(&dir, &keyboard, self.after);
            let mut unfinished = 0;
            // What the app and the keyboard are left with. Many breaks leave the same.
            let mut left = BTreeSet::new();
            for place in places_to_break(&requests) {
                let (dir, keyboard, is_made) = self.run(&board, &text, Some(place));
                for how in [Break::Keyboard, Break::Connection, Break::App, Break::Both] {
                    let mut board = keyboard.board().clone();
                    let text = if matches!(how, Break::App | Break::Both) {
                        board.file_then.clone().unwrap_or_default()
                    } else {
                        dir.text()
                    };
                    board.come_back(matches!(how, Break::Keyboard | Break::Both));
                    let state = (board.blocks.clone(), board.kept.clone(), text.clone());
                    if !left.insert((is_made, state)) {
                        continue;
                    }
                    for next in [
                        Next::Finish,
                        Next::RemoveAll,
                        Next::Foreign,
                        Next::KeyChanged,
                    ] {
                        let dir = TempDir::new();
                        dir.set_text(&text);
                        let keyboard = Keyboard::over(board.clone());
                        let went_on = self.go_on(&dir, &keyboard, is_made, next);
                        unfinished += usize::from(went_on);
                    }
                }
            }
            assert!(unfinished > 0);
        }
    }

    /// Starts the app again after a change that broke off, or
    /// [was made](Self::run) all the same, and checks what `next` leads to. Returns whether the
    /// change was unfinished.
    fn go_on(&self, dir: &TempDir, keyboard: &Keyboard, is_made: bool, next: Next) -> bool {
        match next {
            Next::Foreign => keyboard.board().meddle(put_foreign),
            Next::KeyChanged => keyboard.board().meddle(change_g),
            Next::Finish | Next::RemoveAll => {}
        }
        let blocks = keyboard.board().blocks.clone();
        let mut run = Run::start(dir, keyboard);
        let is_unfinished = run.macros().state == MacrosState::Unfinished;
        assert!(!is_made || !is_unfinished);
        if next == Next::RemoveAll {
            run.change(MacroTask::RemoveAll);
            assert_eq!(run.failure(), None);
            assert_eq!(run.macros().state, MacrosState::None);
            assert!(run.macros().missing.is_empty());
            check_holds(dir, keyboard, &[]);
            assert_eq!(dir.text(), "");
            return is_unfinished;
        }
        run.change(MacroTask::Finish);
        let is_lost = match next {
            Next::Foreign => is_unfinished,
            Next::KeyChanged => is_unfinished && self.is_about_g,
            Next::Finish | Next::RemoveAll => false,
        };
        let reason = is_lost.then_some(MacroFailureReason::ChangedMeanwhile);
        assert_eq!(run.failure(), reason, "{next:?}");
        if is_lost {
            assert_eq!(keyboard.board().blocks, blocks);
        }
        // Without an index our macro can still lie behind it, so there is a way to remove it.
        let is_index_empty = blocks[&READ_MACROS][..400].iter().all(|&byte| byte == 0);
        if is_lost && is_index_empty {
            assert_eq!(run.macros().unfinished, Some(UnfinishedChange::Unclear));
            assert_eq!(run.macros().state, MacrosState::Unfinished);
            run.change(MacroTask::RemoveAll);
            assert_eq!(run.macros().state, MacrosState::None);
            check_holds(dir, keyboard, &[]);
        } else if is_lost {
            assert_eq!(run.macros().state, MacrosState::OtherProgram);
        } else {
            assert_ne!(run.macros().state, MacrosState::Unfinished);
        }
        if is_lost {
            assert_eq!(dir.text(), "");
        }
        if next == Next::Foreign {
            assert_eq!(run.macros().state, MacrosState::OtherProgram);
            run.change(save(keyboard, PLAIN, J, ONE));
            assert_eq!(run.failure(), Some(MacroFailureReason::OtherProgram));
            assert_eq!(keyboard.board().blocks, blocks);
        }
        if next == Next::Finish {
            if !is_unfinished && !is_made {
                // Nothing was written, so the user simply does it again.
                run.send((self.command)(keyboard));
                run.settle();
                assert_eq!(run.failure(), None);
            }
            check_holds(dir, keyboard, self.after);
        }
        is_unfinished
    }
}

#[test]
fn first_macro_that_breaks_off_leaves_no_key_without_its_macro() {
    Scenario {
        before: &[],
        meddling: None,
        command: |keyboard| macros(save(keyboard, PLAIN, G, ONE)),
        after: &[(PLAIN, G, ONE)],
        is_about_g: true,
    }
    .check();
}

#[test]
fn replaced_macro_that_breaks_off_leaves_no_key_without_its_macro() {
    Scenario {
        before: &[(PLAIN, G, ONE), (WITH_FN, H, TWO)],
        meddling: None,
        command: |keyboard| macros(save(keyboard, PLAIN, G, THREE)),
        after: &[(PLAIN, G, THREE), (WITH_FN, H, TWO)],
        is_about_g: true,
    }
    .check();
}

#[test]
fn removed_macro_that_breaks_off_leaves_no_key_without_its_macro() {
    Scenario {
        before: &[(PLAIN, G, ONE), (WITH_FN, H, TWO)],
        meddling: None,
        command: |keyboard| replace(keyboard, G, MUTE),
        after: &[(WITH_FN, H, TWO)],
        is_about_g: true,
    }
    .check();
}

#[test]
fn last_macro_that_breaks_off_while_it_goes_leaves_no_key_without_its_macro() {
    Scenario {
        before: &[(PLAIN, G, ONE)],
        meddling: None,
        command: |keyboard| replace(keyboard, G, None),
        after: &[],
        is_about_g: true,
    }
    .check();
}

#[test]
fn macro_that_no_key_plays_goes_with_the_next_one() {
    Scenario {
        before: &[(PLAIN, G, ONE), (WITH_FN, H, TWO)],
        meddling: Some(reset_keys),
        command: |keyboard| macros(save(keyboard, WITH_FN, J, THREE)),
        after: &[(WITH_FN, J, THREE)],
        is_about_g: false,
    }
    .check();
}

#[test]
fn cleared_macros_come_back_with_the_next_one() {
    Scenario {
        before: &[(PLAIN, G, ONE), (WITH_FN, H, TWO)],
        meddling: Some(clear_macros),
        command: |keyboard| macros(save(keyboard, PLAIN, J, THREE)),
        after: &[(PLAIN, G, ONE), (WITH_FN, H, TWO), (PLAIN, J, THREE)],
        is_about_g: false,
    }
    .check();
}

#[test]
fn macro_beside_a_key_that_misses_its_own_breaks_off_like_any_other() {
    Scenario {
        before: &[],
        meddling: Some(|blocks| {
            // H plays the macro 0, which is not there.
            let table = blocks.get_mut(&READ_KEYS).unwrap();
            table[H_POSITION * 4..][..4].copy_from_slice(&[6, 0, 0, 0]);
        }),
        command: |keyboard| macros(save(keyboard, PLAIN, G, ONE)),
        after: &[(PLAIN, G, ONE)],
        is_about_g: true,
    }
    .check();
}

#[test]
fn macros_that_are_moved_together_break_off_like_any_other() {
    Scenario {
        before: &[(PLAIN, G, ONE), (PLAIN, H, LONG), (WITH_FN, H, TWO)],
        meddling: None,
        // The gap that G leaves is too short, and so is the rest.
        command: |keyboard| macros(save(keyboard, PLAIN, G, LONGER)),
        after: &[(PLAIN, G, LONGER), (PLAIN, H, LONG), (WITH_FN, H, TWO)],
        is_about_g: true,
    }
    .check();
}
