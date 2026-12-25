//! Rollback Changes (G38, GT-33, docs/decisions/0196): the files the person asked to roll back, with a flag each, in the
//! place of the changes in the window Commit until they press Rollback or Cancel. It is asked so when there is something to
//! choose: several files, or one that git would leave on the disk. One changed file is a question with two buttons.

use std::collections::BTreeSet;

use webcyclone_plugin_api::{commands::Argument, errors::ApiError, values::Value};

use super::{Change, Commit, Kind, WINDOW, WindowTab};
use crate::{Git, operations::Operation};

pub const ROLL_BACK_CHOSEN: &str = "git.rollback-chosen";
pub const CANCEL_ROLLBACK: &str = "git.cancel-rollback";
/// The command of the core that moves files to the Trash, after a question of its own; Undo in the window Project brings
/// them back.
const DELETE_FILE: &str = "editor.delete-file";

/// What the person chooses among, and what they chose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choosing {
    changes: Vec<Change>,
    /// The paths of the project without a flag.
    left_out: BTreeSet<String>,
    cursor: usize,
    /// Delete Local Copies of Added Files.
    deletes_added: bool,
}

/// Whether git leaves the file of a change on the disk: HEAD has none of this name.
fn stays_on_the_disk(change: &Change) -> bool {
    matches!(change.kind, Kind::Added | Kind::Renamed { .. })
}

impl Choosing {
    pub(crate) fn of(changes: Vec<Change>) -> Self {
        Self {
            changes,
            ..Self::default()
        }
    }

    /// Whether a question with two buttons is enough.
    pub(crate) fn is_simple(changes: &[Change]) -> bool {
        changes.len() == 1 && !stays_on_the_disk(&changes[0])
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_chosen(&self, change: &Change) -> bool {
        !self.left_out.contains(&change.in_project)
    }

    pub fn chosen(&self) -> impl Iterator<Item = &Change> {
        self.changes.iter().filter(|change| self.is_chosen(change))
    }

    /// Whether the flag Delete Local Copies is there; what it says.
    pub fn has_added(&self) -> bool {
        self.changes.iter().any(stays_on_the_disk)
    }

    pub fn deletes_added(&self) -> bool {
        self.deletes_added
    }

    pub fn toggle(&mut self, index: usize) {
        let Some(change) = self.changes.get(index) else {
            return;
        };
        if !self.left_out.remove(&change.in_project) {
            self.left_out.insert(change.in_project.clone());
        }
    }

    /// All of them, or none when all are chosen.
    pub fn toggle_all(&mut self) {
        self.left_out = match self.left_out.is_empty() {
            true => self
                .changes
                .iter()
                .map(|change| change.in_project.clone())
                .collect(),
            false => BTreeSet::new(),
        };
    }

    pub fn go_to(&mut self, index: usize) {
        self.cursor = index.min(self.changes.len().saturating_sub(1));
    }

    pub fn toggle_deletes_added(&mut self) {
        self.deletes_added = !self.deletes_added;
    }

    /// The changes there are now: the ones that went need no rollback.
    fn follow(&mut self, now: &dyn Fn(&str) -> Option<Change>) {
        let still = self.changes.iter();
        let still = still.filter_map(|change| now(&change.in_project));
        self.changes = still.filter(|now| now.kind != Kind::Untracked).collect();
        self.go_to(self.cursor);
    }
}

impl Commit {
    /// The files are to be chosen in the window; `None` ends it.
    pub fn choose_for_rollback(&self, choosing: Option<Choosing>) {
        let mut state = self.lock();
        if state.rollback != choosing {
            // One choice at a time.
            state.patch = None;
            state.rollback = choosing;
            self.changed(state);
        }
    }

    /// Changes what is chosen, while it is chosen.
    pub fn change_the_rollback(&self, change: impl FnOnce(&mut Choosing)) {
        let mut state = self.lock();
        if let Some(choosing) = &mut state.rollback {
            change(choosing);
            self.changed(state);
        }
    }
}

impl super::State {
    /// The changes of a new status: what went is not rolled back, and with nothing left the choice is over.
    pub(super) fn follow_the_rollback(&mut self) {
        let tree = self.tree.clone().unwrap_or_default();
        let Some(choosing) = &mut self.rollback else {
            return;
        };
        choosing.follow(&|path| tree.change(path).cloned());
        if choosing.changes.is_empty() {
            self.rollback = None;
        }
    }
}

impl Git {
    /// The window Commit with the files to choose among.
    pub(super) fn choose_what_to_roll_back(&self, changes: Vec<Change>) -> Result<(), ApiError> {
        self.commit.choose_for_rollback(Some(Choosing::of(changes)));
        self.commit.ask_to_show(WindowTab::Commit);
        self.host.tool_windows.show(WINDOW.into(), true)
    }

    /// Does a command of the choice; `None` for another command.
    pub(super) fn choosing_command(&self, command: &str) -> Option<Result<(), ApiError>> {
        match command {
            CANCEL_ROLLBACK => {
                self.commit.choose_for_rollback(None);
                Some(Ok(()))
            }
            ROLL_BACK_CHOSEN => {
                let choosing = self.commit.lock().rollback.clone();
                let choosing = choosing.unwrap_or_default();
                let paths: Vec<String> = choosing
                    .chosen()
                    .map(|change| change.in_project.clone())
                    .collect();
                if paths.is_empty() {
                    return Some(self.say("git.nothing-to-roll-back"));
                }
                self.commit.choose_for_rollback(None);
                Some(self.enqueue(Operation::Rollback {
                    paths,
                    deletes_added: choosing.deletes_added,
                }))
            }
            _ => None,
        }
    }

    /// The files that git left on the disk go to the Trash: the core asks, as for any file.
    pub(super) fn delete_the_added(&self, changes: &[Change]) -> Result<(), ApiError> {
        let mut added = changes.iter().filter(|change| stays_on_the_disk(change));
        let Some(first) = added.next() else {
            return Ok(());
        };
        let others: Vec<String> = added.map(|change| change.in_project.clone()).collect();
        let mut args = vec![Argument::new("path", first.in_project.clone())];
        if !others.is_empty() {
            args.push(Argument::new("others", Value::Texts(others)));
        }
        self.host.commands.execute(DELETE_FILE.into(), args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commit::tests::change;

    fn chosen(commit: &Commit) -> Vec<String> {
        let state = commit.lock();
        let choosing = state.rollback.as_ref();
        let chosen = choosing.into_iter().flat_map(Choosing::chosen);
        chosen.map(|change| change.in_project.clone()).collect()
    }

    /// G38, GT-33: every file is chosen until the person takes its flag away; the files that are as in HEAD again go, and
    /// with the last of them the choice.
    #[test]
    fn g38_gt33_the_files_of_a_rollback_are_chosen() {
        let renamed = || Kind::Renamed {
            from: "old.ts".into(),
        };
        let all = || {
            vec![
                change("a.ts", Kind::Modified),
                change("b.ts", Kind::Deleted),
                change("c.ts", renamed()),
            ]
        };
        let commit = Commit::new();
        commit.set_changes(all());
        commit.choose_for_rollback(Some(Choosing::of(all())));
        assert_eq!(chosen(&commit), ["a.ts", "b.ts", "c.ts"]);
        commit.change_the_rollback(|choosing| choosing.toggle(1));
        assert_eq!(chosen(&commit), ["a.ts", "c.ts"]);
        commit.change_the_rollback(Choosing::toggle_all);
        assert_eq!(chosen(&commit).len(), 3, "some were left out");
        commit.change_the_rollback(Choosing::toggle_all);
        assert!(chosen(&commit).is_empty());
        commit.change_the_rollback(|choosing| {
            choosing.toggle(0);
            choosing.go_to(9);
        });
        assert_eq!(commit.lock().rollback.as_ref().unwrap().cursor(), 2);

        commit.set_changes(all()[..2].to_vec());
        assert_eq!(chosen(&commit), ["a.ts"]);
        let state = commit.lock().rollback.clone().unwrap();
        assert_eq!((state.changes().len(), state.cursor()), (2, 1));
        assert!(!state.has_added(), "the renamed one went");
        commit.set_changes(vec![change("b.ts", Kind::Untracked)]);
        assert!(commit.lock().rollback.is_none());
    }

    /// G38: one changed file is a simple question; one that stays on the disk is not, nor are several.
    #[test]
    fn g38_when_the_files_are_chosen() {
        let simple = |changes: &[Change]| Choosing::is_simple(changes);
        assert!(simple(&[change("a.ts", Kind::Modified)]));
        assert!(!simple(&[change("a.ts", Kind::Added)]));
        let two = [
            change("a.ts", Kind::Modified),
            change("b.ts", Kind::Modified),
        ];
        assert!(!simple(&two));
    }
}
