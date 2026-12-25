//! Only some files in the next commit (GT-32, docs/decisions/0196): what Commit File… and Commit Directory… choose.

use super::{Change, Commit, Kind, tree};
use crate::files::is_about;

/// The files to choose once their changes are read.
pub(crate) struct Wish {
    paths: Vec<String>,
    /// How many readings may miss them: the first one may have begun before the files were written.
    readings: u8,
}

/// The reading that was going on and the one after it.
const READINGS: u8 = 2;

impl Commit {
    /// The changes of these paths of the project: of the files, and of what is in the directories.
    pub(crate) fn changes_of(&self, paths: &[String]) -> Vec<Change> {
        let tree = self.lock().tree.clone().unwrap_or_default();
        let is_asked =
            |change: &&Change| paths.iter().any(|path| is_about(&change.in_project, path));
        tree.changes().iter().filter(is_asked).cloned().collect()
    }

    /// The changes of these paths are in the commit, whole, and no others; the cursor is at the first of them. `false`:
    /// they have none, and nothing is done. While an operation such as a merge waits, git commits every tracked change,
    /// and only the unversioned files are chosen.
    pub(crate) fn choose_only(&self, paths: &[String]) -> bool {
        let chosen = self.changes_of(paths);
        let mut state = self.lock();
        // The files of another repository are chosen as well (G51).
        let elsewhere = state.first_elsewhere(paths);
        let Some(first) = chosen.first().cloned().or(elsewhere) else {
            return false;
        };
        state.choose_elsewhere(paths);
        let tree = state.tree.clone().unwrap_or_default();
        let locked = state.is_locked();
        for change in tree.changes() {
            if !locked || change.kind == Kind::Untracked {
                state.choice.set(change, chosen.contains(change));
            }
        }
        let repository = state.repository_of(&first.in_project);
        let parents = tree.parents_of(&first.in_project).into_iter();
        for parent in parents.chain(repository) {
            state.collapsed.remove(&parent);
        }
        state.cursor = Some(tree::file_id(&first.in_project));
        state.reveal += 1;
        state.wish = None;
        self.changed(state);
        true
    }

    /// The same when the changes of the files are read: they were written just now.
    pub(crate) fn choose_only_when_read(&self, paths: Vec<String>) {
        self.lock().wish = Some(Wish {
            paths,
            readings: READINGS,
        });
    }

    /// The statuses were read again: what waited for them is chosen. The paths that turned out to have no changes.
    pub(crate) fn wish_come_true(&self) -> Option<Vec<String>> {
        let mut wish = self.lock().wish.take()?;
        if self.choose_only(&wish.paths) {
            return None;
        }
        wish.readings -= 1;
        if wish.readings == 0 {
            return Some(wish.paths);
        }
        self.lock().wish = Some(wish);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str) -> Change {
        Change {
            path: path.into(),
            in_project: path.into(),
            kind: Kind::Modified,
        }
    }

    fn chosen(commit: &Commit) -> Vec<String> {
        let changes = commit.lock().chosen_changes().into_iter();
        changes.map(|change| change.in_project).collect()
    }

    /// GT-32: what was typed is a change only when the statuses are read again. The reading that was going on may miss it;
    /// the one after it decides, and what the person chooses meanwhile stays then.
    #[test]
    fn g4_gt32_the_files_are_chosen_when_their_changes_are_read() {
        let commit = Commit::new();
        let wanted = || vec!["b.ts".to_owned()];
        commit.set_changes(vec![change("a.ts")]);
        assert_eq!(commit.wish_come_true(), None, "nothing is waited for");
        assert!(!commit.choose_only(&wanted()));

        commit.choose_only_when_read(wanted());
        commit.set_changes(vec![change("a.ts")]);
        assert_eq!(commit.wish_come_true(), None, "the next one may have it");
        assert_eq!(chosen(&commit), ["a.ts"]);
        commit.set_changes(vec![change("a.ts"), change("b.ts")]);
        assert_eq!(commit.wish_come_true(), None);
        assert_eq!(chosen(&commit), ["b.ts"]);
        commit.set_all(true);
        assert_eq!(commit.wish_come_true(), None);
        assert_eq!(chosen(&commit).len(), 2, "only once");

        commit.choose_only_when_read(vec!["c.ts".into()]);
        assert_eq!(commit.wish_come_true(), None);
        assert_eq!(commit.wish_come_true(), Some(vec!["c.ts".to_owned()]));
        assert_eq!(commit.wish_come_true(), None, "said once");
    }
}
