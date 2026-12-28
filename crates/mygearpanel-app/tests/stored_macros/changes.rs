//! Whole changes of the macros, what the page is told of them, and what is refused.

use std::collections::BTreeSet;
use std::fs;
use std::time::Duration;

use mygearpanel_app::app::Msg;
use mygearpanel_app::devices::{
    Command, FailureReason, MacroFailure, MacroFailureReason, MacroTask, MacrosState, PairChange,
    UnfinishedChange,
};
use mygearpanel_app::keyboard_macros::KeyboardMacros;
use mygearpanel_app::macros::NotStorable;
use mygearpanel_core::{
    Device, KeyChange, KeyLayer, KeyPair, MacroId, PairRule, PartId, PollingRate, Setting,
    StoredWork,
};

use super::setup::{
    Board, G, G_POSITION, H, H_POSITION, J, KEY, Keyboard, LONG, LONGER, MOUSE, MUTE, Meddling,
    ONE, OTHER_DEVICE, PLAIN, Players, READ_FN_KEYS, READ_KEYS, READ_MACROS, Run, THREE, TO_WRITE,
    TWO, TempDir, WITH_FN, change_g, change_key, check_holds, clear_macros, macros,
    places_to_break, plays, put_foreign, replace, reset_keys, save,
};

/// A keyboard with a folder for the app.
fn desk() -> (TempDir, Keyboard) {
    let keyboard = Keyboard::over(Board::new(true));
    (TempDir::new(), keyboard)
}

/// Tells whether `msg` says that what the page asked of the macros is over.
fn is_task_over(msg: &Msg) -> bool {
    matches!(msg, Msg::MacroTaskOver(KEY))
}

fn writes_in(requests: &[(u8, usize)]) -> BTreeSet<u8> {
    let commands = requests.iter().map(|&(command, _)| command);
    commands.filter(|&command| command >= 0x20).collect()
}

#[test]
fn another_way_to_play_writes_only_the_key() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, G, ONE));
    let times = ONE.replace("once", "times:3");
    let task = save(&keyboard, PLAIN, G, &times);
    keyboard.take_requests();

    run.change(task);

    assert_eq!(run.failure(), None);
    let requests = keyboard.take_requests();
    assert_eq!(writes_in(&requests), [READ_KEYS + TO_WRITE].into());
    check_holds(&dir, &keyboard, &[(PLAIN, G, &times)]);

    // Broken off, the key plays its macro in one of both ways, and nothing is unfinished.
    let writes = (0..requests.len()).filter(|&place| requests[place].0 >= 0x20);
    for place in writes {
        let task = save(&keyboard, PLAIN, G, ONE);
        keyboard.take_requests();
        keyboard.board().breaks_at = Some(place);
        run.change(task);
        assert!(run.failure().is_some());
        keyboard.board().restart();

        run = Run::start(&dir, &keyboard);
        let MacrosState::Ours { played, bytes, .. } = &run.macros().state else {
            panic!("{:?}", run.macros());
        };
        let played = played[&(PLAIN, G)].to_string();
        assert!([ONE, &times].contains(&&*played), "{played}");
        assert_eq!(*bytes, 12);
        run.change(save(&keyboard, PLAIN, G, &times));
        check_holds(&dir, &keyboard, &[(PLAIN, G, &times)]);
    }
}

#[test]
fn macros_are_not_known_while_the_keyboard_is_gone_after_a_change_of_the_way_to_play() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, G, ONE));
    let task = save(&keyboard, PLAIN, G, &ONE.replace("once", "until_pressed"));
    keyboard.take_requests();
    run.change(task);
    let requests = keyboard.take_requests();
    let write = requests.iter().position(|request| request.0 >= 0x20);
    let task = save(&keyboard, PLAIN, G, ONE);
    keyboard.take_requests();
    keyboard.board().breaks_at = write;

    run.change(task);

    // The page tells both apart by the connection, and shows why it failed.
    assert_eq!(run.view().connection, None);
    assert_eq!(run.macros().state, MacrosState::Unknown);
    assert_eq!(run.macros().unfinished, None);
    let not_connected = MacroFailureReason::Device(FailureReason::NotConnected);
    assert_eq!(run.failure(), Some(not_connected));
}

#[test]
fn page_is_told_whose_macros_there_are() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    assert_eq!(run.macros().state, MacrosState::None);
    run.send(macros(save(&keyboard, PLAIN, G, ONE)));
    assert!(run.macros().is_changing);
    run.settle();
    run.change(save(&keyboard, WITH_FN, H, TWO));

    let ours = |keys: &[(KeyLayer, PartId, &str)], bytes| {
        let keys = keys.iter();
        let played = keys.map(|&(layer, part, text)| ((layer, part), text.parse().unwrap()));
        MacrosState::Ours {
            played: played.collect(),
            shared: BTreeSet::new(),
            bytes,
        }
    };
    let both = ours(&[(PLAIN, G, ONE), (WITH_FN, H, TWO)], 32);
    assert_eq!(run.macros().state, both);
    // Also after a restart, when only the keys without Fn were read.
    let mut run = Run::start(&dir, &keyboard);
    assert_eq!(run.macros().state, both);

    // The user resets the keys, then somebody clears the macros.
    keyboard.board().meddle(reset_keys);
    let look_again = |run: &mut Run| {
        run.send(Command::SetStoredKeysInView(None));
        run.send(Command::SetStoredKeysInView(Some((KEY, PLAIN))));
    };
    look_again(&mut run);
    assert_eq!(run.macros().state, ours(&[(WITH_FN, H, TWO)], 20));
    run.send(Command::SetStoredKeysInView(Some((KEY, WITH_FN))));
    assert_eq!(run.macros().state, ours(&[], 0));
    keyboard.board().meddle(clear_macros);
    look_again(&mut run);
    assert_eq!(run.macros().state, MacrosState::None);
    // They may be in another keyboard of the same model, so they go with the next change.
    assert_ne!(dir.text(), "");
    run.change(save(&keyboard, PLAIN, J, THREE));
    check_holds(&dir, &keyboard, &[(PLAIN, J, THREE)]);
}

#[test]
fn page_is_told_which_keys_play_the_same_macro() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, G, ONE));
    run.change(save(&keyboard, PLAIN, J, TWO));
    // Another program lets H do what G does.
    keyboard.board().meddle(|blocks| {
        let table = blocks.get_mut(&READ_KEYS).unwrap();
        table.copy_within(G_POSITION * 4..G_POSITION * 4 + 4, H_POSITION * 4);
    });

    let run = Run::start(&dir, &keyboard);

    let MacrosState::Ours { shared, bytes, .. } = &run.macros().state else {
        panic!("{:?}", run.macros());
    };
    assert_eq!(*shared, [(PLAIN, G), (PLAIN, H)].into());
    // It is there once.
    assert_eq!(*bytes, 32);
}

#[test]
fn page_shows_the_macros_from_before_until_a_change_is_over() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, G, ONE));
    let before = run.macros().state.clone();
    run.answers.clear();

    run.send(macros(save(&keyboard, PLAIN, G, TWO)));
    while run.macros().is_changing {
        assert_eq!(run.macros().state, before);
        assert!(!run.answers.iter().any(is_task_over));
        run.turn();
    }

    assert_ne!(run.macros().state, before);
    let ends = run.answers.iter().filter(|it| is_task_over(it));
    assert_eq!(ends.count(), 1);
}

#[test]
fn every_task_of_the_page_ends_with_one_answer() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    for (task, failure) in [
        (save(&keyboard, PLAIN, G, ONE), None),
        // The key was changed since it was seen.
        (
            save(&keyboard, PLAIN, G, TWO),
            Some(MacroFailureReason::ChangedMeanwhile),
        ),
        // There is nothing to finish.
        (MacroTask::Finish, None),
        (MacroTask::RemoveAll, None),
    ] {
        run.answers.clear();

        run.change(task.clone());

        assert_eq!(run.failure(), failure, "{task:?}");
        let ends = run.answers.iter().filter(|it| is_task_over(it));
        assert_eq!(ends.count(), 1, "{task:?}");
    }

    // The change of a key is answered on its own.
    run.change(save(&keyboard, PLAIN, G, ONE));
    run.answers.clear();
    run.send(replace(&keyboard, G, MUTE));
    run.settle();
    assert_eq!(keyboard.work(PLAIN, G), StoredWork::Set(MUTE.unwrap()));
    assert!(!run.answers.iter().any(is_task_over));
}

#[test]
fn macros_that_could_not_be_read_are_read_again_when_the_page_asks() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, G, ONE));
    drop(run);
    let text = dir.text();
    // A folder cannot be read like a file.
    fs::remove_file(dir.file()).unwrap();
    fs::create_dir(dir.file()).unwrap();
    let mut run = Run::start(&dir, &keyboard);
    assert_eq!(run.macros().state, MacrosState::Unreadable);
    fs::remove_dir(dir.file()).unwrap();
    dir.set_text(&text);
    keyboard.take_requests();

    run.send(Command::SetStoredKeysInView(Some((KEY, PLAIN))));

    assert!(matches!(run.macros().state, MacrosState::Ours { .. }));
    let requests = keyboard.take_requests();
    assert!(writes_in(&requests).is_empty());
    assert!(requests.iter().any(|it| it.0 == READ_MACROS));

    // Once they are read, nothing asks for them again: that would stop one that plays.
    run.send(Command::SetStoredKeysInView(Some((KEY, WITH_FN))));
    let requests = keyboard.take_requests();
    assert!(!requests.iter().any(|it| it.0 == READ_MACROS));
}

#[test]
fn look_at_a_second_keyboard_of_the_model_forgets_nothing_of_the_first() {
    let (dir, first) = desk();
    let mut run = Run::start(&dir, &first);
    run.change(save(&first, PLAIN, G, ONE));
    drop(run);

    let (_, second) = desk();
    let run = Run::start(&dir, &second);
    assert_eq!(run.macros().state, MacrosState::None);
    drop(run);

    let run = Run::start(&dir, &first);
    assert!(matches!(run.macros().state, MacrosState::Ours { .. }));
    check_holds(&dir, &first, &[(PLAIN, G, ONE)]);
}

#[test]
fn macros_whose_file_is_held_at_the_start_are_not_those_of_another_program() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, G, ONE));
    drop(run);
    let text = dir.text();
    // A folder cannot be read like a file.
    fs::remove_file(dir.file()).unwrap();
    fs::create_dir(dir.file()).unwrap();
    let mut run = Run::start(&dir, &keyboard);
    assert_eq!(run.macros().state, MacrosState::Unreadable);
    let task = save(&keyboard, PLAIN, G, TWO);
    keyboard.take_requests();

    run.change(task.clone());
    assert_eq!(run.failure(), Some(MacroFailureReason::NotSaved));
    run.send(change_key(KeyChange {
        layer: PLAIN,
        part: H,
        seen: StoredWork::Default,
        wanted: MUTE,
    }));
    assert_eq!(keyboard.work(PLAIN, H), StoredWork::Default);
    assert!(writes_in(&keyboard.take_requests()).is_empty());

    fs::remove_dir(dir.file()).unwrap();
    dir.set_text(&text);
    run.change(task);
    check_holds(&dir, &keyboard, &[(PLAIN, G, TWO)]);
}

#[test]
fn keys_are_not_read_for_the_page_while_the_macros_are_changed() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.send(macros(save(&keyboard, PLAIN, G, ONE)));
    // Both layers and whose the macros are.
    run.turn();
    run.turn();
    keyboard.take_requests();

    run.send(Command::SetStoredKeysInView(Some((KEY, WITH_FN))));
    assert!(run.macros().is_changing);
    let is_read = |keyboard: &Keyboard| {
        let requests = keyboard.take_requests();
        requests.iter().any(|&(command, _)| command == READ_FN_KEYS)
    };
    assert!(!is_read(&keyboard));
    run.settle();
    run.turn();

    assert!(is_read(&keyboard));
    assert!(matches!(run.macros().state, MacrosState::Ours { .. }));
}

#[test]
fn key_that_plays_a_macro_in_an_unknown_way_is_changed_with_the_same_care() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, G, ONE));
    drop(run);
    keyboard.board().meddle(|blocks| {
        let table = blocks.get_mut(&READ_KEYS).unwrap();
        table[G_POSITION * 4 + 2] = 9;
    });
    assert!(matches!(keyboard.work(PLAIN, G), StoredWork::Other(_)));
    let (board, text) = (keyboard.board().clone(), dir.text());

    let command = replace(&keyboard, G, MUTE);
    let mut run = Run::start(&dir, &keyboard);
    keyboard.take_requests();
    run.send(command);
    run.settle();
    let requests = keyboard.take_requests();

    let mut unfinished = 0;
    for place in places_to_break(&requests) {
        for was_off in [false, true] {
            let dir = TempDir::new();
            dir.set_text(&text);
            let keyboard = Keyboard::over(board.clone());
            let mut run = Run::start(&dir, &keyboard);
            let command = replace(&keyboard, G, MUTE);
            keyboard.take_requests();
            keyboard.board().breaks_at = Some(place);
            run.send(command);
            run.settle();
            keyboard.board().come_back(was_off);

            let mut run = Run::start(&dir, &keyboard);
            if run.macros().state == MacrosState::Unfinished {
                unfinished += 1;
                run.change(MacroTask::Finish);
            } else if keyboard.work(PLAIN, G) != StoredWork::Set(MUTE.unwrap()) {
                run.send(replace(&keyboard, G, MUTE));
                run.settle();
            }
            assert_eq!(run.failure(), None);
            assert_eq!(keyboard.work(PLAIN, G), StoredWork::Set(MUTE.unwrap()));
            // Now that no key names it, it goes with the next one.
            run.change(save(&keyboard, PLAIN, J, TWO));
            check_holds(&dir, &keyboard, &[(PLAIN, J, TWO)]);
        }
    }
    assert!(unfinished > 0);
}

#[test]
fn key_whose_macro_was_cleared_tells_what_it_played() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, G, ONE));
    run.change(save(&keyboard, PLAIN, H, TWO));
    keyboard.board().meddle(clear_macros);

    let mut run = Run::start(&dir, &keyboard);

    let macros = run.macros();
    assert_eq!(macros.state, MacrosState::None);
    let known = |text: &str| Some(text.parse().unwrap());
    let missing = [((PLAIN, G), known(ONE)), ((PLAIN, H), known(TWO))];
    assert_eq!(macros.missing, missing.into());

    // The default of one key takes its macro along and brings the other one back.
    run.send(replace(&keyboard, G, None));
    run.settle();
    assert!(run.macros().missing.is_empty());
    check_holds(&dir, &keyboard, &[(PLAIN, H, TWO)]);
}

#[test]
fn macros_of_another_program_are_never_read_and_go_only_with_all() {
    let (dir, keyboard) = desk();
    keyboard.board().meddle(put_foreign);
    assert_eq!(keyboard.work(PLAIN, H), plays(MacroId(7), ONE));
    keyboard.take_requests();
    let mut run = Run::start(&dir, &keyboard);

    assert_eq!(run.macros().state, MacrosState::OtherProgram);
    run.change(save(&keyboard, PLAIN, G, ONE));
    let failure = MacroFailure {
        key: Some((PLAIN, G)),
        reason: MacroFailureReason::OtherProgram,
    };
    assert_eq!(run.macros().failure, Some(failure));
    // Other work changes only the key that plays one.
    let before = keyboard.board().blocks[&READ_MACROS].clone();
    run.send(replace(&keyboard, H, MUTE));
    run.settle();
    let mut answers = run.answers.iter();
    assert!(answers.any(|it| matches!(it, Msg::StoredKeyTaken(KEY, _))));
    assert_eq!(keyboard.work(PLAIN, H), StoredWork::Set(MUTE.unwrap()));
    assert_eq!(keyboard.board().blocks[&READ_MACROS], before);
    assert!(!dir.file().exists());
    let requests = keyboard.take_requests();
    let mut of_macros = requests
        .iter()
        .filter(|(command, _)| *command == READ_MACROS);
    assert!(of_macros.all(|&(_, offset)| offset < 400));

    run.change(MacroTask::RemoveAll);
    assert_eq!(run.macros().state, MacrosState::None);
    assert_eq!(run.failure(), None);
    check_holds(&dir, &keyboard, &[]);
}

#[test]
fn removing_all_that_breaks_off_is_finished_by_either_way_out() {
    // Macros of another program, ours, and ours after a change that broke off.
    let starts: [(Meddling, Option<usize>); 3] =
        [(put_foreign, None), (|_| {}, None), (|_| {}, Some(75))];
    for (meddling, breaks_at) in starts {
        let (dir, keyboard) = desk();
        let mut run = Run::start(&dir, &keyboard);
        run.change(save(&keyboard, PLAIN, G, ONE));
        run.change(save(&keyboard, WITH_FN, H, TWO));
        keyboard.board().meddle(meddling);
        if breaks_at.is_some() {
            let task = save(&keyboard, PLAIN, G, THREE);
            keyboard.take_requests();
            keyboard.board().breaks_at = breaks_at;
            run.change(task);
            keyboard.board().restart();
            run = Run::start(&dir, &keyboard);
            assert_eq!(run.macros().state, MacrosState::Unfinished);
        }
        let (board, text) = (keyboard.board().clone(), dir.text());
        keyboard.take_requests();
        run.change(MacroTask::RemoveAll);
        for place in places_to_break(&keyboard.take_requests()) {
            for next in [Next::Finish, Next::RemoveAll, Next::Foreign] {
                go_on_after_a_removal(&board, &text, place, next);
            }
        }
    }
}

/// What happens after a removal that broke off.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Next {
    Finish,
    RemoveAll,
    /// Another program stores macros, and then the user finishes.
    Foreign,
}

/// Breaks the removal of all macros off at the request `place`, on a copy of `board` with
/// `text` in the file.
fn go_on_after_a_removal(board: &Board, text: &str, place: usize, next: Next) {
    let dir = TempDir::new();
    dir.set_text(text);
    let keyboard = Keyboard::over(board.clone());
    let mut run = Run::start(&dir, &keyboard);
    let before = run.macros().state.clone();
    keyboard.take_requests();
    keyboard.board().breaks_at = Some(place);
    run.change(MacroTask::RemoveAll);
    let is_removed = run.failure().is_none();
    let was_written = !writes_in(&keyboard.take_requests()).is_empty();
    drop(run);
    keyboard.board().restart();
    if next == Next::Foreign {
        keyboard.board().meddle(put_foreign);
    }

    let blocks = keyboard.board().blocks.clone();
    let mut run = Run::start(&dir, &keyboard);
    let state = run.macros().state.clone();
    let is_begun = dir.text().contains("removing");
    if is_removed {
        assert!(matches!(
            state,
            MacrosState::None | MacrosState::OtherProgram
        ));
        return;
    }
    assert!(!was_written || state == MacrosState::Unfinished);
    if place == 0 && next != Next::Foreign {
        // Nothing was begun.
        assert_eq!(state, before);
    }
    if is_begun {
        let unfinished = run.macros().unfinished;
        assert_eq!(unfinished, Some(UnfinishedChange::Removing));
    }
    if state == MacrosState::Unfinished && next != Next::RemoveAll {
        run.change(MacroTask::Finish);
        if run.failure().is_some() {
            // Not ours, or not to be told apart from it: nothing goes without a question.
            assert_eq!(run.failure(), Some(MacroFailureReason::ChangedMeanwhile));
            assert_eq!(run.macros().state, MacrosState::OtherProgram);
            assert_eq!(keyboard.board().blocks, blocks);
        } else {
            assert_ne!(next, Next::Foreign);
            // If the removal was not begun, this has finished the change before it.
            assert_eq!(run.macros().state == MacrosState::None, is_begun);
        }
    }
    if run.macros().state != MacrosState::None {
        run.change(MacroTask::RemoveAll);
    }
    assert_eq!(run.failure(), None);
    check_holds(&dir, &keyboard, &[]);
    assert_eq!(dir.text(), "");
}

#[test]
fn macro_without_room_or_a_way_to_be_stored_writes_nothing() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, H, LONG));
    run.change(save(&keyboard, PLAIN, J, LONG));
    let text = dir.text();
    keyboard.take_requests();

    for (played, reason) in [
        (LONGER, MacroFailureReason::Full),
        (
            "while_held quick 7c+0 7c-0",
            MacroFailureReason::NotStorable(NotStorable::Mode),
        ),
        (
            "once quick",
            MacroFailureReason::NotStorable(NotStorable::Empty),
        ),
    ] {
        run.change(save(&keyboard, PLAIN, G, played));
        assert_eq!(run.failure(), Some(reason));
    }

    // F1 cannot be changed with Fn.
    run.change(save(&keyboard, WITH_FN, PartId(0x3A), ONE));
    assert_eq!(run.failure(), Some(MacroFailureReason::Unsupported));
    assert!(writes_in(&keyboard.take_requests()).is_empty());
    assert_eq!(dir.text(), text);
}

#[test]
fn nothing_is_written_if_the_file_cannot_be() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    // Nothing can be renamed over a folder.
    fs::create_dir_all(dir.file().join("in the way")).unwrap();
    keyboard.take_requests();

    run.change(save(&keyboard, PLAIN, G, ONE));

    assert_eq!(run.failure(), Some(MacroFailureReason::NotSaved));
    assert!(writes_in(&keyboard.take_requests()).is_empty());
    assert_eq!(run.macros().state, MacrosState::None);
    fs::remove_dir_all(dir.file()).unwrap();
    run.change(save(&keyboard, PLAIN, G, ONE));
    check_holds(&dir, &keyboard, &[(PLAIN, G, ONE)]);
}

#[test]
fn changes_of_keys_wait_for_the_macros_and_other_devices_do_not() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    keyboard.take_requests();
    let pair = KeyPair {
        first: PartId(0x04),
        second: PartId(0x07),
        rule: PairRule::Latest,
    };

    for command in [
        macros(save(&keyboard, PLAIN, G, ONE)),
        macros(save(&keyboard, PLAIN, H, TWO)),
        replace(&keyboard, J, MUTE),
        Command::ChangeKeyPair {
            device: KEY,
            change: PairChange::Set(pair),
        },
    ] {
        run.commands.send(command).unwrap();
    }
    keyboard.take_requests();
    let mut turns = Vec::new();
    for turn in 0..30 {
        let rate = [PollingRate::Hz500, PollingRate::Hz1000][turn % 2];
        run.send(Command::Apply(MOUSE, Setting::PollingRate(rate)));
        turns.push(keyboard.take_requests());
    }

    // The mouse was served in every turn, and each turn made one call for the keyboard.
    let is_served = |turn: &Vec<(u8, usize)>| turn.iter().any(|it| it.0 == OTHER_DEVICE);
    assert!(turns.iter().all(is_served));
    let write_of = |command: u8| {
        let mut turns = turns.iter();
        turns.position(|turn| turn.iter().any(|it| it.0 == command))
    };
    let macros = write_of(READ_MACROS + TO_WRITE).unwrap();
    assert!(macros < write_of(READ_KEYS + TO_WRITE).unwrap());
    let busy = turns.iter().filter(|turn| turn.len() > 1).count();
    assert!(busy >= 11, "{busy}");
    check_holds(&dir, &keyboard, &[(PLAIN, G, ONE), (PLAIN, H, TWO)]);
    assert_eq!(keyboard.work(PLAIN, J), StoredWork::Set(MUTE.unwrap()));
    assert_eq!(keyboard.driver().key_pairs().unwrap().pairs, [pair]);
    assert!(
        !run.answers
            .iter()
            .any(|it| matches!(it, Msg::ApplyFailed(_)))
    );
}

#[test]
fn no_key_is_changed_while_a_change_of_the_macros_is_unfinished() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    let task = save(&keyboard, PLAIN, G, ONE);
    keyboard.take_requests();
    // In the middle of the macros.
    keyboard.board().breaks_at = Some(70);
    run.change(task);
    let failure = run.macros().failure.unwrap();
    assert_eq!(
        failure.reason,
        MacroFailureReason::Device(FailureReason::NotConnected)
    );
    keyboard.board().restart();
    let mut run = Run::start(&dir, &keyboard);
    assert_eq!(run.macros().state, MacrosState::Unfinished);
    assert_eq!(run.macros().unfinished, Some(UnfinishedChange::Saving));
    let commands = [
        replace(&keyboard, H, MUTE),
        Command::ChangeKeyPair {
            device: KEY,
            change: PairChange::Set(KeyPair {
                first: G,
                second: H,
                rule: PairRule::Latest,
            }),
        },
        macros(save(&keyboard, PLAIN, H, TWO)),
    ];
    keyboard.take_requests();

    for command in commands {
        run.answers.clear();
        run.send(command.clone());
        run.settle();
        let is_refused = match command {
            Command::ChangeMacros { .. } => run.failure() == Some(MacroFailureReason::Unfinished),
            _ => run.answers.iter().any(|it| {
                matches!(it, Msg::ApplyFailed(failure)
                    if failure.reason == FailureReason::ChangedMeanwhile)
            }),
        };
        assert!(is_refused, "{command:?}");
    }

    assert!(writes_in(&keyboard.take_requests()).is_empty());
    run.change(MacroTask::Finish);
    check_holds(&dir, &keyboard, &[(PLAIN, G, ONE)]);
}

#[test]
fn keys_that_play_a_macro_are_changed_only_by_the_planner() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, G, ONE));
    let seen = keyboard.work(PLAIN, G);
    keyboard.take_requests();

    // A pair does not take it, and no other change gives a key a macro.
    run.send(Command::ChangeKeyPair {
        device: KEY,
        change: PairChange::Set(KeyPair {
            first: G,
            second: H,
            rule: PairRule::Latest,
        }),
    });
    for (part, was, wanted) in [
        (H, StoredWork::Default, seen),
        (G, seen, plays(MacroId(5), ONE)),
        // The page saw something else.
        (G, StoredWork::Default, StoredWork::Set(MUTE.unwrap())),
    ] {
        let StoredWork::Set(wanted) = wanted else {
            continue;
        };
        run.send(change_key(KeyChange {
            layer: PLAIN,
            part,
            seen: was,
            wanted: Some(wanted),
        }));
        run.settle();
    }

    assert!(writes_in(&keyboard.take_requests()).is_empty());
    check_holds(&dir, &keyboard, &[(PLAIN, G, ONE)]);
    let refused = run.answers.iter();
    let refused = refused.filter(|it| matches!(it, Msg::StoredKeyRefused(..)));
    assert_eq!(refused.count(), 3);
}

/// What plays after a change of G, and the change.
type ChangeOfG = (Players, fn(&Keyboard) -> Command);

#[test]
fn no_step_starts_once_the_app_exits() {
    let changes: [ChangeOfG; 2] = [
        (&[(PLAIN, G, TWO)], |keyboard| {
            macros(save(keyboard, PLAIN, G, TWO))
        }),
        (&[], |keyboard| replace(keyboard, G, None)),
    ];
    let turns = (1..12).flat_map(|turns| changes.map(|change| (turns, change)));
    for (turns, (after, command)) in turns {
        let (dir, keyboard) = desk();
        let mut run = Run::start(&dir, &keyboard);
        run.change(save(&keyboard, PLAIN, G, ONE));
        let was = keyboard.work(PLAIN, G);
        run.commands.send(command(&keyboard)).unwrap();
        run.commands.send(replace(&keyboard, H, MUTE)).unwrap();
        for _ in 0..turns {
            run.turn();
        }
        keyboard.take_requests();

        let end = run.now + Duration::from_secs(2);
        run.commands.send(Command::ExitBy(end)).unwrap();
        assert!(!run.worker.turn(&run.receiver, run.now));
        assert!(keyboard.take_requests().is_empty(), "{turns}");
        run.worker.finish();
        drop(run);

        let requests = keyboard.take_requests();
        assert!(!requests.iter().any(|it| it.0 == READ_MACROS + TO_WRITE));
        let mut run = Run::start(&dir, &keyboard);
        let is_begun = keyboard.work(PLAIN, G) != was;
        run.change(MacroTask::Finish);
        assert_eq!(run.failure(), None);
        let expected = if is_begun { after } else { &[(PLAIN, G, ONE)] };
        check_holds(&dir, &keyboard, expected);
    }
}

#[test]
fn keyboard_that_is_gone_between_two_steps_keeps_the_change_for_later() {
    for turns in 1..=6 {
        let (dir, keyboard) = desk();
        let mut run = Run::start(&dir, &keyboard);
        run.change(save(&keyboard, PLAIN, G, ONE));
        run.commands
            .send(macros(save(&keyboard, PLAIN, G, TWO)))
            .unwrap();
        for _ in 0..turns {
            run.turn();
        }
        assert_eq!(run.macros().is_changing, turns < 6, "{turns}");
        keyboard.take_requests();
        keyboard.board().breaks_at = Some(0);
        run.settle();

        // Two reads and the check come before the key, and then nobody knows whether it was
        // written.
        let is_unfinished = run.macros().state == MacrosState::Unfinished;
        assert_eq!(is_unfinished, (3..=5).contains(&turns), "{turns}");
        keyboard.board().restart();
        drop(run);
        let mut run = Run::start(&dir, &keyboard);
        if is_unfinished {
            run.change(MacroTask::Finish);
        } else if turns < 5 {
            run.change(save(&keyboard, PLAIN, G, TWO));
        }
        check_holds(&dir, &keyboard, &[(PLAIN, G, TWO)]);
    }
}

#[test]
fn damaged_file_makes_our_macros_those_of_another_program() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    run.change(save(&keyboard, PLAIN, G, ONE));
    drop(run);
    dir.set_text(&format!("{}x", dir.text()));

    let run = Run::start(&dir, &keyboard);

    assert_eq!(run.macros().state, MacrosState::OtherProgram);
    let left = fs::read_dir(dir.macros()).unwrap().count();
    assert_eq!(left, 0);
}

#[test]
fn finish_never_removes_what_nobody_asked_to_remove() {
    let clear_index: Meddling = |blocks| {
        blocks.get_mut(&READ_MACROS).unwrap()[..400].fill(0);
        reset_keys(blocks);
    };
    let clear_all: Meddling = |blocks| {
        clear_macros(blocks);
        reset_keys(blocks);
    };
    for clear in [clear_index, clear_all] {
        let (dir, keyboard) = desk();
        let mut run = Run::start(&dir, &keyboard);
        run.change(save(&keyboard, PLAIN, G, ONE));
        run.change(save(&keyboard, PLAIN, H, TWO));
        let task = save(&keyboard, PLAIN, G, THREE);
        keyboard.take_requests();
        // In the middle of the macros.
        keyboard.board().breaks_at = Some(75);
        run.change(task);
        drop(run);
        keyboard.board().restart();
        keyboard.board().meddle(clear);
        keyboard.board().meddle(change_g);
        let blocks = keyboard.board().blocks.clone();

        let mut run = Run::start(&dir, &keyboard);
        for _ in 0..2 {
            run.change(MacroTask::Finish);
            assert_eq!(keyboard.board().blocks, blocks);
            let own = KeyboardMacros::load(&dir.macros());
            let slots = own.get(KEY).unwrap().slots.iter();
            let kept: Vec<String> = slots.map(|slot| slot.played.to_string()).collect();
            assert!(kept.iter().any(|played| played == TWO));
            // Also what the page is told after a restart.
            let failure = run.failure();
            assert_eq!(failure, Some(MacroFailureReason::ChangedMeanwhile));
            run = Run::start(&dir, &keyboard);
            assert_eq!(run.macros().state, MacrosState::Unfinished);
            assert_eq!(run.macros().unfinished, Some(UnfinishedChange::Unclear));
        }

        // The user asks for it.
        run.change(MacroTask::RemoveAll);
        assert_eq!(run.failure(), None);
        assert_eq!(run.macros().unfinished, None);
        check_holds(&dir, &keyboard, &[]);
    }
}
