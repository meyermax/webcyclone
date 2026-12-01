//! The window Commit (GIT-2, step 6 of stage 3): the changes of the project in a tree with a flag for every
//! file, a flag for every group of a difference, the message, Commit and Commit and Push. Why so:
//! `docs/decisions/0058-commit.md`.
//!
//! What the user chose and typed is kept here, in the plugin, not in the view: the commands of the registry
//! (Commit, Commit and Push, Include and Exclude All, the difference of the change) work from Find Action and
//! by keys without the window, and the window and the tabs of the differences show what they did. No GPUI
//! here; the view is `crate::views::commit`.
//!
//! - [`Change`]: what a commit of a file would do against HEAD, from the walk of the statuses;
//! - [`choice`]: what is chosen, files and groups;
//! - [`tree`]: the tree by directories and its rows;
//! - `write`: the commit itself, through a temporary index (question 2 of docs/decisions/0050), one place;
//! - `commands`: the contributions and the commands.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll, Waker},
};

pub mod choice;
pub(crate) mod commands;
pub mod tree;
pub(crate) mod write;

pub use choice::{Check, Choice, GroupKey, Resolved, after_commit, group_keys, resolve};
pub use commands::{
    COMMIT, COMMIT_AND_PUSH, EXCLUDE_ALL, INCLUDE_ALL, SHOW_COMMIT_DIFF, TOGGLE_WINDOW, WINDOW,
};
pub use tree::{Row, RowKind, Rows, Section, Tree};

use crate::{failure::Failure, repository::Operation};

/// What a commit of a file would do against HEAD.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Added,
    Modified,
    Deleted,
    /// From another path of the repository, as the index says.
    Renamed {
        from: String,
    },
    /// Not in git: a file, or a directory of untracked files, whose path ends with `/`.
    Untracked,
    /// In a conflict that a merge, a rebase, a cherry-pick or a revert left.
    Conflicted,
}

/// A change of a file of the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Of the repository, from the root of its working tree: what `git` is told.
    pub path: String,
    /// Of the project, as the documents and the tabs name it.
    pub in_project: String,
    pub kind: Kind,
}

impl Change {
    /// The paths a commit of it touches in the repository: a rename takes the old one away.
    pub fn paths(&self) -> Vec<String> {
        match &self.kind {
            Kind::Renamed { from } => vec![from.clone(), self.path.clone()],
            _ => vec![self.path.clone()],
        }
    }

    /// Its groups can be chosen one by one: the file is there in HEAD and on the disk.
    pub fn has_groups(&self) -> bool {
        matches!(self.kind, Kind::Modified | Kind::Renamed { .. })
    }
}

/// What a commit takes, as it was when the user asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub message: String,
    /// Push after the commit (Commit and Push).
    pub push: bool,
    pub files: Vec<Planned>,
    /// What waits in the repository, such as a merge: then git commits all its changes, with its own index.
    pub operation: Option<Operation>,
    /// Every change there is, for a commit during an operation.
    pub changes: Vec<Change>,
}

/// A chosen change, whole, or without the groups the user left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub change: Change,
    pub excluded_groups: BTreeSet<GroupKey>,
    /// The groups of the file as the window knew them, and what each is in the commit: the commit reads the
    /// difference again and resolves its groups by them (`choice::resolve`).
    pub before: Vec<(GroupKey, Resolved)>,
}

/// What the window says next to its buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// Why the last commit did not happen, with the words of git or of a hook in full.
    Refused(Failure),
    /// The last commit, by its short id.
    Committed { commit: String, subject: String },
}

/// The state of the window and of the next commit. One for the plugin.
#[derive(Default)]
pub struct Commit {
    state: Mutex<State>,
    signal: Signal,
}

/// See [`Commit`]. The lock is never held across an `await`.
#[derive(Default)]
pub struct State {
    /// `None` until the first status: the window says that it reads.
    pub tree: Option<Arc<Tree>>,
    /// The project has a repository; `None` until the plugin has looked for one.
    pub repository: Option<bool>,
    /// What waits in the repository, such as a merge.
    pub operation: Option<Operation>,
    pub choice: Choice,
    /// The sections and directories the user collapsed, by the ids of their rows.
    pub collapsed: BTreeSet<String>,
    /// The row the user is on.
    pub cursor: Option<String>,
    pub message: String,
    /// Grows when the plugin changes the message, such as after a commit: the view puts it into its field.
    pub message_version: u64,
    pub said: Option<Said>,
    /// A commit runs.
    pub busy: bool,
    rows: Option<Arc<Rows>>,
}

impl State {
    /// An operation waits: git commits every change of the repository, the flags of its changes are locked.
    pub fn is_locked(&self) -> bool {
        self.operation.is_some()
    }

    /// The rows as shown, made again when something they show changed.
    pub fn rows(&mut self) -> Arc<Rows> {
        if let Some(rows) = &self.rows {
            return rows.clone();
        }
        let rows = match &self.tree {
            Some(tree) => tree.rows(&self.choice, self.is_locked(), &self.collapsed),
            None => Rows::default(),
        };
        let rows = Arc::new(rows);
        self.rows = Some(rows.clone());
        rows
    }

    /// The change of the row the user is on, or of the first file.
    pub fn change_at_cursor(&mut self) -> Option<Change> {
        let tree = self.tree.clone()?;
        let rows = self.rows();
        let at = self
            .cursor
            .as_ref()
            .and_then(|cursor| rows.position(cursor));
        let file = |row: &Row| match row.what {
            RowKind::File { change } => tree.changes().get(change).cloned(),
            _ => None,
        };
        match at {
            Some(at) => file(&rows.rows[at]),
            // The first file of the tree: the changes of the repository come first.
            None => rows.rows.iter().find_map(file),
        }
    }

    fn changed(&mut self) {
        self.rows = None;
    }
}

impl Commit {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// The state, to read and to change: [`Self::changed`] after a change.
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Something that is shown changed: the rows are made again, and the views are told.
    pub fn changed(&self, mut state: MutexGuard<'_, State>) {
        state.changed();
        drop(state);
        self.signal.raise();
    }

    /// What tells the views that the state changed.
    pub fn signal(&self) -> &Signal {
        &self.signal
    }

    /// The changes of a new status.
    pub fn set_changes(&self, changes: Vec<Change>) {
        let tree = Arc::new(Tree::new(changes));
        let mut state = self.lock();
        state.tree = Some(tree);
        state.repository = Some(true);
        self.changed(state);
    }

    /// The project has no repository (any more).
    pub fn no_repository(&self) {
        let mut state = self.lock();
        state.tree = None;
        state.repository = Some(false);
        self.changed(state);
    }

    pub fn set_operation(&self, operation: Option<Operation>) {
        let mut state = self.lock();
        if state.operation == operation {
            return;
        }
        state.operation = operation;
        self.changed(state);
    }

    /// The message the user typed.
    pub fn set_message(&self, message: String) {
        let mut state = self.lock();
        if state.message == message {
            return;
        }
        state.message = message;
        // The field has it already: no new version.
        drop(state);
        self.signal.raise();
    }

    /// Checks or unchecks a row: a file, or every file of a directory or a section — all of them when some are
    /// not chosen.
    pub fn toggle(&self, id: &str) {
        let mut state = self.lock();
        let Some(tree) = state.tree.clone() else {
            return;
        };
        let locked = state.is_locked();
        let changes = tree.changes_under(id);
        let all = changes
            .iter()
            .all(|change| state.choice.check(change, locked) == Check::Checked);
        for change in changes {
            // A change of the repository during an operation is committed anyway.
            if locked && change.kind != Kind::Untracked {
                continue;
            }
            state.choice.set(change, !all);
        }
        self.changed(state);
    }

    /// Every change in, or out (Include All, Exclude All).
    pub fn set_all(&self, chosen: bool) {
        let mut state = self.lock();
        let Some(tree) = state.tree.clone() else {
            return;
        };
        let locked = state.is_locked();
        for change in tree.changes() {
            if locked && change.kind != Kind::Untracked {
                continue;
            }
            state.choice.set(change, chosen);
        }
        self.changed(state);
    }

    /// The groups the difference of a file has now (a tab of the difference read it).
    pub fn seen_groups(&self, in_project: &str, keys: &[GroupKey]) {
        let mut state = self.lock();
        let before = state.choice.clone();
        state.choice.seen_groups(in_project, keys);
        if state.choice != before {
            self.changed(state);
        }
    }

    /// Puts a group of a file in or leaves it out.
    pub fn set_group(&self, in_project: &str, keys: &[GroupKey], key: GroupKey, chosen: bool) {
        let mut state = self.lock();
        if state.is_locked() {
            return;
        }
        let Some(change) = state
            .tree
            .as_ref()
            .and_then(|tree| tree.change(in_project).cloned())
        else {
            return;
        };
        state.choice.set_group(&change, keys, key, chosen);
        self.changed(state);
    }

    /// Whether a group of a file is in the commit; `None` for a file that is not a change.
    pub fn group_chosen(&self, in_project: &str, key: GroupKey) -> Option<bool> {
        let state = self.lock();
        let change = state.tree.as_ref()?.change(in_project)?;
        Some(state.choice.group_chosen(change, key, state.is_locked()))
    }

    /// Whether the groups can be chosen now: no operation waits.
    pub fn groups_can_be_chosen(&self) -> bool {
        !self.lock().is_locked()
    }

    /// Expands or collapses a section or a directory.
    pub fn set_expanded(&self, id: &str, expanded: bool) {
        let mut state = self.lock();
        let changed = match expanded {
            true => state.collapsed.remove(id),
            false => state.collapsed.insert(id.to_owned()),
        };
        if changed {
            self.changed(state);
        }
    }

    pub fn set_cursor(&self, id: Option<String>) {
        let mut state = self.lock();
        if state.cursor == id {
            return;
        }
        state.cursor = id;
        self.changed(state);
    }

    /// What a commit would take now; `Err` when it cannot be made, and why.
    pub fn plan(&self, push: bool) -> Result<Plan, Failure> {
        use crate::failure::Reason;

        let mut state = self.lock();
        let message = state.message.clone();
        if message.trim().is_empty() {
            return Err(Failure::new(Reason::EmptyMessage, ""));
        }
        let tree = state.tree.clone().unwrap_or_default();
        let locked = state.is_locked();
        let files: Vec<Planned> = tree
            .changes()
            .iter()
            .filter(|change| state.choice.check(change, locked) != Check::Unchecked)
            .map(|change| Planned {
                change: change.clone(),
                excluded_groups: match locked {
                    true => BTreeSet::new(),
                    false => state.choice.excluded_groups(&change.in_project),
                },
                before: match locked {
                    true => Vec::new(),
                    false => state.choice.before(&change.in_project),
                },
            })
            .collect();
        if files.is_empty() {
            return Err(Failure::new(Reason::NothingChosen, ""));
        }
        // The window does not decide for the user where a left-out group and a chosen one became one (review C,
        // finding 9): the commit waits until he chose its groups again.
        let undecided: Vec<String> = files
            .iter()
            .map(|planned| planned.change.in_project.clone())
            .filter(|path| !state.choice.undecided_groups(path).is_empty())
            .collect();
        if !undecided.is_empty() {
            return Err(Failure::new(Reason::GroupsChanged { files: undecided }, ""));
        }
        let plan = Plan {
            message,
            push,
            files,
            operation: state.operation,
            changes: tree.changes().to_vec(),
        };
        state.said = None;
        self.changed(state);
        Ok(plan)
    }

    pub fn set_busy(&self, busy: bool) {
        let mut state = self.lock();
        state.busy = busy;
        self.changed(state);
    }

    /// Why the commit did not happen; the message and the choice stay.
    pub fn refused(&self, failure: Failure) {
        let mut state = self.lock();
        state.said = Some(Said::Refused(failure));
        self.changed(state);
    }

    /// The commit happened: the message is cleared if the user did not change it meanwhile, and the choice of
    /// the committed files is forgotten.
    pub fn committed(
        &self,
        plan: &Plan,
        commit: String,
        subject: String,
        left: &BTreeMap<String, Vec<GroupKey>>,
    ) {
        let mut state = self.lock();
        if state.message == plan.message {
            state.message.clear();
            state.message_version += 1;
        }
        let paths: Vec<String> = plan
            .files
            .iter()
            .map(|planned| planned.change.in_project.clone())
            .collect();
        state.choice.committed(&paths, left);
        state.said = Some(Said::Committed { commit, subject });
        self.changed(state);
    }
}

/// A number that grows when the state changes, and who waits for it to grow.
#[derive(Default)]
pub struct Signal {
    generation: AtomicU64,
    wakers: Mutex<Vec<Waker>>,
}

impl Signal {
    pub fn seen(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    fn raise(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        let wakers =
            std::mem::take(&mut *self.wakers.lock().unwrap_or_else(PoisonError::into_inner));
        for waker in wakers {
            waker.wake();
        }
    }

    /// Ends when the number is past `seen`, with the number.
    pub fn after(&self, seen: u64) -> After<'_> {
        After { signal: self, seen }
    }
}

/// See [`Signal::after`].
pub struct After<'a> {
    signal: &'a Signal,
    seen: u64,
}

impl Future for After<'_> {
    type Output = u64;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u64> {
        let now = self.signal.seen();
        if now > self.seen {
            return Poll::Ready(now);
        }
        let mut wakers = self
            .signal
            .wakers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Looked at again under the lock: a raise between the two looks would be lost.
        let now = self.signal.seen();
        if now > self.seen {
            return Poll::Ready(now);
        }
        wakers.push(cx.waker().clone());
        Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, kind: Kind) -> Change {
        Change {
            path: path.into(),
            in_project: path.into(),
            kind,
        }
    }

    /// GIT-2: the plan of a commit takes what is chosen, and says why there is nothing to take.
    #[test]
    fn git2_a_commit_takes_what_is_chosen_with_the_message() {
        use crate::failure::Reason;

        let commit = Commit::new();
        commit.set_changes(vec![
            change("a.txt", Kind::Modified),
            change("b.txt", Kind::Modified),
            change("n.txt", Kind::Untracked),
        ]);
        assert_eq!(commit.plan(false).unwrap_err().reason, Reason::EmptyMessage);
        commit.set_message("  \n ".into());
        assert_eq!(commit.plan(false).unwrap_err().reason, Reason::EmptyMessage);
        commit.set_message("Fix".into());
        commit.toggle("file:b.txt");
        let plan = commit.plan(true).unwrap();
        let files: Vec<&str> = plan.files.iter().map(|p| p.change.path.as_str()).collect();
        assert_eq!(files, ["a.txt"]);
        assert!(plan.push);
        commit.set_all(false);
        assert_eq!(
            commit.plan(false).unwrap_err().reason,
            Reason::NothingChosen
        );
        commit.toggle("section:untracked");
        let plan = commit.plan(false).unwrap();
        assert_eq!(plan.files.len(), 1);
        assert_eq!(plan.files[0].change.path, "n.txt");
        // During a merge the changes of the repository are all in, and cannot be left out.
        commit.set_operation(Some(Operation::Merge));
        commit.toggle("file:a.txt");
        let plan = commit.plan(false).unwrap();
        assert_eq!(plan.files.len(), 3);
        // The message is cleared after the commit, unless the user typed another one meanwhile.
        commit.committed(&plan, "1234567".into(), "Fix".into(), &BTreeMap::new());
        assert_eq!(commit.lock().message, "");
        assert_eq!(commit.lock().message_version, 1);
    }

    /// AR-4: the view waits for a change at an `await`, and every change wakes it.
    #[test]
    fn ar4_a_change_of_the_state_wakes_who_waits() {
        let commit = Commit::new();
        let seen = commit.signal().seen();
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut after = Box::pin(commit.signal().after(seen));
        assert!(after.as_mut().poll(&mut context).is_pending());
        commit.set_message("x".into());
        assert!(after.as_mut().poll(&mut context).is_ready());
        let seen = commit.signal().seen();
        commit.set_message("x".into());
        assert_eq!(
            commit.signal().seen(),
            seen,
            "the same message changes nothing"
        );
    }
}
