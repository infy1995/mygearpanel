//! Putting the backup of the keys back while the macros are changed or are not known.

use std::fs;

use mygearpanel_app::devices::{
    Command, MacrosState, RestoreProblem, RestoreState, RestoreTask, RestoreView,
};

use super::setup::{
    Board, G, KEY, Keyboard, ONE, PLAIN, Run, TempDir, macros, places_to_break, save,
};

const COMPARE: Command = Command::Restore {
    device: KEY,
    task: RestoreTask::Compare,
};

impl Run {
    fn restore(&self) -> &RestoreView {
        self.view().restore.as_ref().unwrap()
    }

    /// Compares the backup and returns why that failed.
    fn problem(&mut self) -> RestoreProblem {
        self.send(COMPARE);
        for _ in 0..10 {
            self.turn();
        }
        match &self.restore().state {
            RestoreState::Failed(failure) => failure.problem,
            state => panic!("{state:?}"),
        }
    }
}

/// A keyboard with its backup and a folder for the app.
fn desk() -> (TempDir, Keyboard) {
    let keyboard = Keyboard::over(Board::new(true));
    let dir = TempDir::new();
    dir.save_backup(&keyboard);
    (dir, keyboard)
}

#[test]
fn comparison_waits_until_the_macros_are_changed() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);

    run.commands
        .send(macros(save(&keyboard, PLAIN, G, ONE)))
        .unwrap();
    run.send(COMPARE);
    assert!(run.macros().is_changing);
    while run.macros().is_changing {
        assert_eq!(run.restore().state, RestoreState::Comparing);
        run.turn();
    }
    for _ in 0..10 {
        run.turn();
    }

    assert_eq!(run.failure(), None);
    assert_eq!(run.restore().state, RestoreState::Compared);
    // It has seen the macro.
    assert_eq!(run.restore().found.kept_macros, 1);
}

#[test]
fn unfinished_change_of_the_macros_has_to_be_finished_first() {
    let (dir, keyboard) = desk();
    let mut run = Run::start(&dir, &keyboard);
    keyboard.take_requests();
    run.change(save(&keyboard, PLAIN, G, ONE));
    let places = places_to_break(&keyboard.take_requests());

    let mut unfinished = 0;
    for place in places {
        let (dir, keyboard) = desk();
        let mut run = Run::start(&dir, &keyboard);
        let task = save(&keyboard, PLAIN, G, ONE);
        keyboard.take_requests();
        keyboard.board().breaks_at = Some(place);
        run.change(task);
        drop(run);
        keyboard.board().come_back(false);

        let mut run = Run::start(&dir, &keyboard);
        if run.macros().state == MacrosState::Unfinished {
            unfinished += 1;
            keyboard.take_requests();
            assert_eq!(run.problem(), RestoreProblem::UnfinishedMacros);
            assert_eq!(keyboard.take_requests(), []);
        }
    }
    assert!(unfinished > 0);
}

#[test]
fn keys_are_not_compared_while_our_copy_of_the_macros_cannot_be_read() {
    let (dir, keyboard) = desk();
    // A folder in its place cannot be read as a file.
    fs::create_dir_all(dir.file()).unwrap();
    let mut run = Run::start(&dir, &keyboard);

    assert_eq!(run.problem(), RestoreProblem::MacrosNotKnown);
}
