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

pub mod amended;
pub(crate) mod by_an_agent;
pub mod checks;
pub mod choice;
pub mod choosing;
pub(crate) mod commands;
pub mod elsewhere;
pub mod form;
pub(crate) mod ignored;
pub mod lists;
pub(crate) mod message;
mod only;
// Rollback of the window (UI-27, docs/decisions/0153).
pub(crate) mod rollback;
pub(crate) mod selected;
pub mod start;
pub mod tree;
pub(crate) mod write;

pub use choice::{Check, Choice, GroupKey, Resolved, group_keys, resolve};
pub use commands::{
    CHANGES_KEY, COLLAPSE_ALL, COMMIT, COMMIT_AND_PUSH, DROP_SHELVED, EXCLUDE_ALL, EXPAND_ALL,
    GROUP_BY_DIRECTORY, INCLUDE_ALL, JUMP_TO_SOURCE, REFRESH, ROLLBACK, ROLLBACK_CONFIRMED,
    SELECT_OPENED_FILE, SHELF_KEY, SHELVE, SHELVE_WITH_MESSAGE, SHOW_COMMIT_DIFF, SHOW_SHELF,
    SHOW_SHELVED_DIFF, TOGGLE_AMEND, TOGGLE_WINDOW, UNSHELVE, UNSHELVE_AND_DROP, WINDOW,
};
pub use ignored::{Outside, SHOW_IGNORED};
pub use tree::{Row, RowKind, Rows, Section, Tree};

use crate::{
    diff::{Group, Lines},
    failure::Failure,
    repository::Operation,
};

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

/// The tabs of the window Commit in its title (UI-27, decision 60 of docs/plans/stage-6b.md): the changes to commit and
/// the shelf, the entries of the stash.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowTab {
    #[default]
    Commit,
    Shelf,
}

impl WindowTab {
    pub const ALL: [Self; 2] = [Self::Commit, Self::Shelf];

    /// What the core keeps between runs and the conditions see as `tool-window-tab`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Commit => commands::COMMIT_TAB,
            Self::Shelf => commands::SHELF_TAB,
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.id() == id)
    }
}

/// What a command asks the tab of the shelf to do: its rows are the view's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShelfRequest {
    ExpandAll,
    CollapseAll,
}

/// The last commit of the current branch, which Amend takes the message of (UI-27, decision 59).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastCommit {
    /// The full id.
    pub id: String,
    pub message: String,
    /// Whether it has a parent: the reset of the index after an amend compares the commits.
    pub has_parent: bool,
}

/// The last commit, read with `gix` on a thread of the plugin.
pub(crate) fn last_commit(
    repository: &gix::Repository,
    id: &str,
) -> crate::repository::Read<LastCommit> {
    use crate::repository::ReadError;
    use gix::bstr::ByteSlice as _;

    let object = gix::ObjectId::from_hex(id.as_bytes()).map_err(ReadError::of)?;
    let commit = repository.find_commit(object).map_err(ReadError::of)?;
    let decoded = commit.decode().map_err(ReadError::of)?;
    let has_parent = commit.parent_ids().next().is_some();
    Ok(LastCommit {
        id: id.to_owned(),
        message: decoded.message.to_str_lossy().trim_end().to_owned(),
        has_parent,
    })
}

/// Why Amend cannot be turned on now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoAmend {
    /// The branch has no commit yet.
    NoCommit,
    /// A merge, a rebase, a cherry-pick or a revert waits: its commit is a new one.
    Operation,
}

/// What a commit takes, as it was when the user asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub message: String,
    /// The same with the hints of the template, as the field has it (G39).
    pub typed: String,
    /// Push after the commit (Commit and Push).
    pub push: bool,
    /// The commit replaces the last one (Amend, UI-27): `git commit --amend`, on this commit.
    pub amend: Option<String>,
    pub files: Vec<Planned>,
    /// What waits in the repository, such as a merge: then git commits all its changes, with its own index.
    pub operation: Option<Operation>,
    /// Every change there is, for a commit during an operation.
    pub changes: Vec<Change>,
    /// The earlier commit that git joins this one with (GT-47).
    pub joins: Option<amended::Earlier>,
    /// `--no-verify` (GT-50).
    pub without_hooks: bool,
    /// The paths of the last commit that its amend has as they were before it (GT-47).
    pub without: Vec<String>,
    /// What the core found in the files before the commit, and whether it is made whatever is found (G40).
    pub found: Vec<checks::Finding>,
    pub anyway: bool,
    /// What it takes of the other repositories of the project (G51).
    pub others: Vec<elsewhere::Taken>,
}

impl Plan {
    /// The files, by their paths of the project.
    fn paths(&self) -> Vec<String> {
        let files = self.files.iter();
        files
            .map(|planned| planned.change.in_project.clone())
            .collect()
    }

    /// The arguments of the commit, whose message is the input.
    pub(crate) fn arguments(&self) -> Vec<&'static str> {
        let mut arguments = vec!["commit", "-F", "-"];
        // UI-27: the last commit is replaced; the hooks run as for any commit.
        if self.amend.is_some() {
            arguments.push("--amend");
        }
        if self.without_hooks {
            arguments.push("--no-verify");
        }
        arguments
    }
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

impl Planned {
    /// All of the change.
    fn whole(change: Change) -> Self {
        Self {
            change,
            excluded_groups: BTreeSet::new(),
            before: Vec::new(),
        }
    }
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
    /// The changelists (G37).
    pub lists: lists::Lists,
    /// The sections and directories the user collapsed, by the ids of their rows.
    pub collapsed: BTreeSet<String>,
    /// The row the user is on.
    pub cursor: Option<String>,
    pub message: String,
    /// Grows when the plugin changes the message, such as after a commit: the view puts it into its field, with the caret
    /// at a place of it or at its end.
    pub message_version: u64,
    pub message_caret: Option<usize>,
    /// What the message begins with (G39).
    pub start: start::Start,
    pub said: Option<Said>,
    /// A commit runs.
    pub busy: bool,
    /// An agent writes the message (L36).
    pub writing: bool,
    /// The files of a section are under their directories; else in a list (UI-27, decision 58). The plugin reads it
    /// from its store at the start and keeps it there.
    pub grouped: bool,
    /// The changes of the other repositories, and the name of the one the window works with (G51).
    others: Vec<elsewhere::Elsewhere>,
    here: Option<String>,
    /// What git does not track beside the changes, and whether the ignored files are shown (G6).
    pub outside: Outside,
    pub show_ignored: bool,
    /// The tab the window shows, as its view says.
    pub tab: WindowTab,
    /// A tab a command asked for, such as Show Shelf, which the view takes when it is there.
    pub tab_request: Option<WindowTab>,
    /// Grows when the row of the cursor is to be brought into sight, such as by Select Opened File.
    pub reveal: u64,
    /// The next commit replaces the last one (UI-27, decision 59).
    pub amend: bool,
    /// What the message was before Amend put the message of the last commit into it, and what it put: turned off
    /// while the message is still what it put, Amend gives the one before back.
    pub before_amend: Option<String>,
    pub put_by_amend: Option<String>,
    /// The words of the task of the current branch, which the message begins with (R33).
    put_by_task: Option<String>,
    /// The last commit of the branch; `None` before the first one.
    pub last_commit: Option<LastCommit>,
    /// The tab of the shelf shows the entries that were dropped lately too (G41).
    pub shows_deleted: bool,
    /// Grows when the stash changed: the tab of the shelf reads it again.
    pub shelf_news: u64,
    /// A command asked for the field of the message (G7), and the message git wrote for what waits.
    message_request: bool,
    of_git: Option<message::OfGit>,
    /// The files of the last commit, and the ones that an amend leaves out (G38).
    pub last_files: Vec<Change>,
    amend_without: BTreeSet<String>,
    /// The earlier commit that the next one joins.
    pub amend_of: Option<amended::Earlier>,
    /// The files of a rollback, while the person chooses them (G38).
    pub rollback: Option<choosing::Choosing>,
    /// The files of a patch, while the person chooses them (G42).
    pub patch: Option<crate::patch::applying::Applying>,
    /// The difference of the selected file is shown as the person goes through them (GT-36).
    pub previews: bool,
    /// The amend is about the message alone, whatever is chosen (GT-57).
    pub only_message: bool,
    /// The next commits run no hook that could refuse them (GT-50).
    pub without_hooks: bool,
    /// What is done with the files before a commit, and whether its flags are shown (G40).
    pub steps: BTreeSet<checks::Step>,
    pub shows_steps: bool,
    /// What the core was asked last, and how many times it was.
    waiting: Option<checks::Waiting>,
    /// The file and the line that a press on what the checks found goes to.
    line_of_a_finding: Option<(String, usize)>,
    requests: u64,
    /// What a command asked the tab of the shelf to do.
    pub shelf_request: Option<ShelfRequest>,
    /// The files Commit File… is about, until their changes are read (GT-32).
    wish: Option<only::Wish>,
    rows: Option<Arc<Rows>>,
}

impl State {
    /// The person chooses files for something else: nobody means a commit then.
    pub fn is_choosing(&self) -> bool {
        self.rollback.is_some() || self.patch.is_some()
    }

    /// An operation waits: git commits every change of the repository, the flags of its changes are locked.
    pub fn is_locked(&self) -> bool {
        self.operation.is_some()
    }

    /// The rows as shown, made again when something they show changed.
    pub fn rows(&mut self) -> Arc<Rows> {
        if let Some(rows) = &self.rows {
            return rows.clone();
        }
        let mut rows = match &self.tree {
            Some(tree) => tree.rows(
                &self.choice,
                self.is_locked(),
                &self.collapsed,
                self.grouped,
            ),
            None => Rows::default(),
        };
        self.rows_elsewhere(&mut rows);
        rows.rows.extend(self.rows_of_the_last_commit());
        if self.show_ignored {
            let ignored = ignored::rows(&self.outside.ignored, &self.collapsed);
            rows.rows.extend(ignored);
        }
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
        let file = |row: &Row| match &row.what {
            RowKind::File { change } => tree.changes().get(*change).cloned(),
            RowKind::Elsewhere { change } => Some(change.clone()),
            _ => None,
        };
        match at {
            Some(at) => file(&rows.rows[at]),
            // The first file of the tree: the changes of the repository come first.
            None => rows.rows.iter().find_map(file),
        }
    }

    /// The changes under the row the user is on: a file, every file of a directory or of a section.
    pub fn changes_at_cursor(&mut self) -> Vec<Change> {
        let (Some(tree), Some(cursor)) = (self.tree.clone(), self.cursor.clone()) else {
            return Vec::new();
        };
        tree.changes_under(&cursor).into_iter().cloned().collect()
    }

    /// The changes whose flags are on, all of their groups or some.
    pub fn chosen_changes(&self) -> Vec<Change> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let locked = self.is_locked();
        let changes = tree.changes().iter();
        changes
            .filter(|change| self.choice.check(change, locked) != Check::Unchecked)
            .cloned()
            .collect()
    }

    /// The chosen changes, each with the groups that the person left out.
    pub fn planned(&self) -> Vec<Planned> {
        let locked = self.is_locked();
        let changes = self.chosen_changes().into_iter();
        let planned = changes.map(|change| Planned {
            excluded_groups: match locked {
                true => BTreeSet::new(),
                false => self.choice.excluded_groups(&change.in_project),
            },
            before: match locked {
                true => Vec::new(),
                false => self.choice.before(&change.in_project),
            },
            change,
        });
        planned.collect()
    }

    /// Why Amend cannot be turned on now; `None` when it can.
    pub fn no_amend(&self) -> Option<NoAmend> {
        if self.is_locked() {
            return Some(NoAmend::Operation);
        }
        match self.last_commit {
            None => Some(NoAmend::NoCommit),
            Some(_) => None,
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

    /// Groups the files by directory, or lists them (UI-27, decision 58).
    pub fn set_grouped(&self, grouped: bool) {
        let mut state = self.lock();
        if state.grouped == grouped {
            return;
        }
        state.grouped = grouped;
        self.changed(state);
    }

    /// The tab the view shows now.
    pub fn set_tab(&self, tab: WindowTab) {
        let mut state = self.lock();
        if state.tab == tab {
            return;
        }
        state.tab = tab;
        self.changed(state);
    }

    /// Asks the view to show a tab: now, or when it is made.
    pub fn ask_to_show(&self, tab: WindowTab) {
        let mut state = self.lock();
        state.tab_request = Some(tab);
        self.changed(state);
    }

    /// The tab a command asked for, once.
    pub fn take_tab_request(&self) -> Option<WindowTab> {
        self.lock().tab_request.take()
    }

    /// Puts the cursor on the file of a path of the project and brings it into sight, its section and directories
    /// expanded; `false` when the file is not a change.
    pub fn reveal(&self, in_project: &str) -> bool {
        let mut state = self.lock();
        let Some(tree) = state.tree.clone() else {
            return false;
        };
        let mut parents = tree.parents_of(in_project);
        parents.extend(state.repository_of(in_project));
        if parents.is_empty() {
            return false;
        }
        for parent in parents {
            state.collapsed.remove(&parent);
        }
        state.cursor = Some(tree::file_id(in_project));
        state.reveal += 1;
        self.changed(state);
        true
    }

    /// Expands every section and directory, or collapses them all (Expand All, Collapse All).
    pub fn set_all_expanded(&self, expanded: bool) {
        let mut state = self.lock();
        state.collapsed = match (expanded, &state.tree) {
            (false, Some(tree)) => {
                let own = [Section::Amended, Section::Ignored];
                let own = own.map(|section| section.id().to_owned());
                let own = own.into_iter().chain(state.repositories());
                tree.collapsible().into_iter().chain(own).collect()
            }
            _ => BTreeSet::new(),
        };
        self.changed(state);
    }

    /// Asks the tab of the shelf to do something with its rows.
    pub fn ask_the_shelf(&self, request: ShelfRequest) {
        let mut state = self.lock();
        state.shelf_request = Some(request);
        self.changed(state);
    }

    pub fn take_shelf_request(&self) -> Option<ShelfRequest> {
        self.lock().shelf_request.take()
    }

    /// The stash changed, or someone asked to read it again.
    pub fn shelf_changed(&self) {
        let mut state = self.lock();
        state.shelf_news += 1;
        self.changed(state);
    }

    /// The last commit of the branch now. Amend is turned off where it cannot be any more.
    pub fn set_last_commit(&self, last: Option<LastCommit>) {
        let mut state = self.lock();
        if state.last_commit == last {
            return;
        }
        state.last_commit = last;
        if state.amend && state.no_amend().is_some() {
            Self::amend_off(&mut state);
        }
        self.changed(state);
    }

    /// Turns Amend on or off (UI-27, decision 59). On, the message of the last commit goes into the field when the
    /// field is empty or still has what Amend put there before; what the person typed is not replaced. Off, while the
    /// field still has what Amend put there, the message before comes back. `false` when it cannot be turned on.
    pub fn set_amend(&self, amend: bool) -> bool {
        let mut state = self.lock();
        if state.amend == amend {
            return true;
        }
        if amend && state.no_amend().is_some() {
            return false;
        }
        match amend {
            true => {
                state.amend = true;
                let last = state.last_commit.as_ref().map(|last| last.message.clone());
                let message = state.message.clone();
                let replaceable =
                    state.is_blank() || state.put_by_amend.as_deref() == Some(&*message);
                if let (Some(last), true) = (last, replaceable) {
                    state.before_amend = Some(message);
                    state.put_by_amend = Some(last.clone());
                    state.message = last;
                    state.message_version += 1;
                }
            }
            false => Self::amend_off(&mut state),
        }
        self.changed(state);
        true
    }

    /// Edit Commit Message (GT-57): an amend of the message of the last commit alone. What was typed comes back when it is
    /// turned off. `false` when there is no commit to amend now.
    pub fn edit_the_last_message(&self) -> bool {
        let mut state = self.lock();
        let Some(last) = state
            .last_commit
            .clone()
            .filter(|_| state.no_amend().is_none())
        else {
            return false;
        };
        if !state.amend {
            state.before_amend = Some(state.message.clone());
        }
        state.amend = true;
        state.only_message = true;
        state.put_by_amend = Some(last.message.clone());
        state.message = last.message;
        state.message_caret = None;
        state.message_version += 1;
        self.changed(state);
        true
    }

    fn amend_off(state: &mut State) {
        state.amend = false;
        state.amend_of = None;
        state.amend_without.clear();
        state.only_message = false;
        let put = state.put_by_amend.take();
        let before = state.before_amend.take();
        if let (Some(put), Some(before)) = (put, before)
            && state.message == put
        {
            state.message = before;
            state.message_version += 1;
        }
    }

    /// The changes of a new status; whether the files of the lists are others than before (G37).
    pub fn set_changes(&self, changes: Vec<Change>) -> bool {
        let mut state = self.lock();
        let is_other = state.follow_the_lists(&changes);
        state.tree = Some(Arc::new(Tree::with_lists(changes, &state.lists)));
        state.repository = Some(true);
        state.follow_the_rollback();
        self.changed(state);
        is_other
    }

    /// The project has no repository (any more).
    pub fn no_repository(&self) {
        let mut state = self.lock();
        state.tree = None;
        state.others.clear();
        state.repository = Some(false);
        self.changed(state);
    }

    /// The window works with another repository: nothing of the one before is left but the message the person typed (G51).
    pub fn another_repository(&self) {
        let mut state = self.lock();
        if state.amend {
            Self::amend_off(&mut state);
        }
        state.tree = None;
        state.repository = None;
        state.operation = None;
        state.last_commit = None;
        state.last_files.clear();
        state.others.clear();
        state.choice = Choice::default();
        state.outside = Outside::default();
        state.of_git = None;
        state.rollback = None;
        state.patch = None;
        state.wish = None;
        state.cursor = None;
        state.said = None;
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
        if self.toggle_amended(id) || self.toggle_elsewhere(id) {
            return;
        }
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
        state.set_all_elsewhere(chosen);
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

    /// Puts lines of a group of a file in or leaves them out (G5).
    pub fn set_lines(
        &self,
        in_project: &str,
        keys: &[GroupKey],
        of: (GroupKey, &Group),
        lines: &Lines,
        chosen: bool,
    ) {
        let mut state = self.lock();
        let tree = state.tree.clone().unwrap_or_default();
        let change = tree.change(in_project);
        if let Some(change) = change.filter(|_| !state.is_locked()) {
            state.choice.set_lines(change, keys, of, lines, chosen);
            self.changed(state);
        }
    }

    /// What a group of a file is in the commit; `None` for a file that is not a change.
    pub fn group(&self, in_project: &str, key: GroupKey) -> Option<Resolved> {
        let state = self.lock();
        let change = state.tree.as_ref()?.change(in_project)?;
        Some(state.choice.group(change, key, state.is_locked()))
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
        let typed = state.message.clone();
        let message = state.message_to_commit();
        if state.has_no_message() {
            return Err(Failure::new(Reason::EmptyMessage, ""));
        }
        let tree = state.tree.clone().unwrap_or_default();
        let files = match state.only_message {
            true => Vec::new(),
            false => state.planned(),
        };
        let amend = match state.amend {
            true => match (&state.last_commit, state.no_amend()) {
                (Some(last), None) => Some(last.id.clone()),
                _ => return Err(Failure::new(Reason::NothingToAmend, "")),
            },
            false => None,
        };
        let others = state.taken_elsewhere();
        // An amend may change only the message of the last commit.
        if files.is_empty() && others.is_empty() && amend.is_none() {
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
            typed,
            push,
            amend,
            files,
            operation: state.operation,
            changes: tree.changes().to_vec(),
            without_hooks: state.without_hooks,
            without: state.left_out_of_the_amend(),
            joins: state.amend_of.clone(),
            found: Vec::new(),
            anyway: false,
            others,
        };
        state.said = None;
        self.changed(state);
        Ok(plan)
    }

    pub fn set_writing(&self, writing: bool) {
        let mut state = self.lock();
        state.writing = writing;
        self.changed(state);
    }

    /// The message that an agent wrote takes the place of the one it was asked with; under what the person typed meanwhile it
    /// stands apart.
    pub fn put_written(&self, before: &str, message: String) {
        let mut state = self.lock();
        state.message = match state.message == before {
            true => message,
            false => format!("{}\n\n{message}", state.message.trim_end()),
        };
        state.message_version += 1;
        self.changed(state);
    }

    pub fn set_busy(&self, busy: bool) {
        let mut state = self.lock();
        state.busy = busy;
        self.changed(state);
    }

    /// The message of a commit that was undone (G9), above what the person has typed; the one of Fixup… and Squash Into…
    /// (G11) in the place of another such one.
    pub fn put_message(&self, message: &str) {
        let mut state = self.lock();
        if state.amend {
            Self::amend_off(&mut state);
        }
        // What the field begins with is not typed: a template, the number of a task (G39).
        let typed = match state.is_blank() {
            true => "",
            false => state.message.trim(),
        };
        let is_a_mark = |text: &str| {
            let is_one_line = !text.contains('\n');
            is_one_line && (text.starts_with("fixup! ") || text.starts_with("squash! "))
        };
        let goes = typed.is_empty() || typed == message || is_a_mark(typed) && is_a_mark(message);
        state.message = match goes {
            true => message.to_owned(),
            false => format!("{message}\n\n{typed}"),
        };
        state.message_caret = None;
        state.message_version += 1;
        self.changed(state);
    }

    /// The commit is there again: its message goes, while it is still as it came.
    pub fn forget_message(&self, message: &str) {
        let mut state = self.lock();
        if state.message != message {
            return;
        }
        state.begin();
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
        let before = match state.only_message {
            true => state.before_amend.take(),
            false => None,
        };
        if state.message == plan.typed {
            state.begin();
            // What was typed before the message of the last commit was changed is of the next one (G38).
            if let Some(before) = before {
                state.message = before;
                state.message_caret = None;
                state.message_version += 1;
            }
        }
        // The reference turns Amend off after the commit: the next one is a new commit again.
        if plan.amend.is_some() || state.amend_of.is_some() {
            state.amend = false;
            state.amend_of = None;
            state.amend_without.clear();
            state.only_message = false;
            state.before_amend = None;
            state.put_by_amend = None;
        }
        match plan.operation {
            // Git took the files whole, so nothing of them is left out of the next commit.
            Some(_) => state.choice.committed_whole(&plan.paths()),
            None => state.choice.committed(&plan.paths(), left),
        }
        state.said = Some(Said::Committed { commit, subject });
        self.changed(state);
    }

    /// The commit is made in this repository, and others are to come: the choice of its files is forgotten, and the message
    /// is theirs still (G51).
    fn forget_the_choice(&self, plan: &Plan, left: &BTreeMap<String, Vec<GroupKey>>) {
        let mut state = self.lock();
        state.choice.committed(&plan.paths(), left);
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

    pub(super) fn change(path: &str, kind: Kind) -> Change {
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

    /// GIT-2: a commit that ends a merge takes the files whole, also the groups that were left out before the merge: nothing
    /// of that choice is left for the next change of the file.
    #[test]
    fn git2_a_commit_of_a_merge_forgets_what_was_left_out() {
        use crate::diff::{Difference, Side};
        use webcyclone_plugin_api::texts::Message;

        let keys = |old: &str, new: &str| {
            let side = |text: &str| Side::bytes("a.txt", Message::new("x"), text.as_bytes());
            choice::group_keys(&Difference::new(side(old), side(new)))
        };
        let commit = Commit::new();
        let files = || vec![change("a.txt", Kind::Modified)];
        commit.set_changes(files());
        let two = keys("a\nb\nc\nd\n", "A\nb\nc\nD\n");
        commit.set_group("a.txt", &two, two[0], false);
        assert_eq!(commit.lock().choice.excluded_groups("a.txt").len(), 1);
        commit.set_operation(Some(Operation::Merge));
        commit.set_message("Merge".into());
        let plan = commit.plan(false).unwrap();
        assert!(plan.files[0].excluded_groups.is_empty(), "git takes all");
        commit.committed(&plan, "abc".into(), "Merge".into(), &BTreeMap::new());
        commit.set_operation(None);

        commit.set_changes(files());
        let state = commit.lock();
        let now = state.choice.check(&files()[0], false);
        assert_eq!(now, Check::Checked, "a new change is in the next commit");
        drop(state);
        let next = keys("A\nb\nc\nD\n", "AA\nb\nc\nD\n");
        commit.seen_groups("a.txt", &next);
        assert!(commit.lock().choice.excluded_groups("a.txt").is_empty());
    }

    /// UI-27 (decision 59): Amend puts the message of the last commit into an empty field and takes it away again when
    /// turned off; what the person typed is never replaced, and comes back when Amend goes off. Without a commit, or
    /// while a merge waits, it cannot be turned on; a commit with it is an amend of the commit the window knew, also
    /// without a chosen file, and turns it off.
    #[test]
    fn ui27_amend_takes_the_last_message_and_keeps_what_was_typed() {
        use crate::failure::Reason;

        let commit = Commit::new();
        commit.set_changes(vec![change("a.txt", Kind::Modified)]);
        assert!(!commit.set_amend(true), "no commit yet");
        assert_eq!(commit.lock().no_amend(), Some(NoAmend::NoCommit));
        commit.set_last_commit(Some(LastCommit {
            id: "abc".into(),
            message: "Fix the parser\n\nwhy".into(),
            has_parent: true,
        }));
        assert!(commit.set_amend(true));
        assert_eq!(commit.lock().message, "Fix the parser\n\nwhy");
        let version = commit.lock().message_version;
        assert!(commit.set_amend(false));
        assert_eq!(commit.lock().message, "", "the empty field comes back");
        assert!(commit.lock().message_version > version);
        // What the person typed stays, with Amend on and after it.
        commit.set_message("Typed".into());
        commit.set_amend(true);
        assert_eq!(commit.lock().message, "Typed");
        commit.set_amend(false);
        assert_eq!(commit.lock().message, "Typed");
        // Typed over what Amend put: it stays when Amend goes off.
        commit.set_message(String::new());
        commit.set_amend(true);
        commit.set_message("Fix the parser, better".into());
        commit.set_amend(false);
        assert_eq!(commit.lock().message, "Fix the parser, better");
        // An amend of the message alone; the plan names the commit it replaces.
        commit.set_message(String::new());
        commit.set_amend(true);
        commit.set_all(false);
        let plan = commit.plan(false).unwrap();
        assert_eq!(plan.amend.as_deref(), Some("abc"));
        assert!(plan.files.is_empty());
        commit.committed(&plan, "def".into(), "Fix".into(), &BTreeMap::new());
        assert!(!commit.lock().amend, "a commit turns Amend off");
        // While a merge waits Amend is not possible, and a plan that has it is refused.
        commit.set_amend(true);
        commit.set_operation(Some(Operation::Merge));
        assert_eq!(commit.lock().no_amend(), Some(NoAmend::Operation));
        commit.set_message("x".into());
        assert_eq!(
            commit.plan(false).unwrap_err().reason,
            Reason::NothingToAmend
        );
        commit.set_last_commit(None);
        assert!(!commit.lock().amend, "no commit: Amend goes off");
    }

    /// LG-127 (L36): what an agent wrote stands in the field; what the person typed meanwhile is not lost.
    #[test]
    fn l36_lg127_the_written_message_goes_into_the_field() {
        let commit = Commit::new();
        commit.set_message("Fix".into());
        commit.put_written("Fix", "Fix the sum".into());
        assert_eq!(commit.lock().message, "Fix the sum");
        assert_eq!(commit.lock().message_version, 1);
        commit.set_message("Typed\n".into());
        commit.put_written("Fix the sum", "Fix the sum again".into());
        assert_eq!(commit.lock().message, "Typed\n\nFix the sum again");
    }

    /// GT-203 (R33): the words of the task of the branch are in the field when the person typed nothing, after a commit
    /// too, and go away with the task; Amend takes their place and gives them back.
    #[test]
    fn r33_gt203_the_message_begins_with_the_task() {
        let task = |words: &str| Some(words.to_owned());
        let commit = Commit::new();
        commit.begin_with(None);
        assert_eq!(commit.lock().message_version, 0, "nothing to say");
        commit.begin_with(task("SHOP-1 Pay"));
        assert_eq!(commit.lock().message, "SHOP-1 Pay");
        let version = commit.lock().message_version;
        assert_eq!(version, 1);
        commit.begin_with(task("SHOP-1 Pay"));
        assert_eq!(commit.lock().message_version, version, "the same task");
        // Emptied by the person, it is not filled again until another task comes.
        commit.set_message(String::new());
        commit.begin_with(task("SHOP-1 Pay"));
        assert_eq!(commit.lock().message, "");
        commit.begin_with(task("SHOP-2 Sum"));
        assert_eq!(commit.lock().message, "SHOP-2 Sum");
        // What the person typed stays with another task and without one.
        commit.set_message("SHOP-2 Sum of all".into());
        commit.begin_with(task("SHOP-1 Pay"));
        commit.begin_with(None);
        assert_eq!(commit.lock().message, "SHOP-2 Sum of all");
        commit.set_message(String::new());
        commit.begin_with(task("SHOP-1 Pay"));
        commit.begin_with(None);
        assert_eq!(commit.lock().message, "", "the task is over");

        // A commit is followed by another one of the same task.
        commit.begin_with(task("SHOP-1 Pay"));
        commit.set_changes(vec![change("a.txt", Kind::Modified)]);
        commit.set_message("SHOP-1 Pay by card".into());
        let plan = commit.plan(false).unwrap();
        commit.committed(&plan, "abc".into(), "SHOP-1".into(), &BTreeMap::new());
        assert_eq!(commit.lock().message, "SHOP-1 Pay");

        commit.set_last_commit(Some(LastCommit {
            id: "abc".into(),
            message: "The last one".into(),
            has_parent: true,
        }));
        commit.set_amend(true);
        assert_eq!(commit.lock().message, "The last one");
        // Another task meanwhile: its words are there when Amend goes off.
        commit.begin_with(task("SHOP-2 Sum"));
        assert_eq!(commit.lock().message, "The last one");
        commit.set_amend(false);
        assert_eq!(commit.lock().message, "SHOP-2 Sum");
    }

    /// GT-203 with GT-42, GT-44 (R33, G39): the words of the task stand in the place of the number of the branch, above the
    /// template; they are a message, the number alone is not.
    #[test]
    fn r33_g39_the_task_and_the_template() {
        let commit = Commit::new();
        commit.set_changes(vec![change("a.txt", Kind::Modified)]);
        let start = |text: &str, caret| start::Start {
            text: text.into(),
            caret,
        };
        commit.set_start(start("SHOP-1: \n# Why", 8));
        assert!(commit.plan(false).is_err(), "nothing is said yet");
        commit.begin_with(Some("SHOP-1 Pay".into()));
        assert_eq!(commit.lock().message, "SHOP-1 Pay\n# Why");
        assert!(commit.lock().is_blank(), "the person typed nothing");
        assert!(commit.plan(false).is_ok());
        commit.set_start(start("# How", 0));
        assert_eq!(commit.lock().message, "SHOP-1 Pay\n# How");
        commit.begin_with(None);
        assert_eq!(commit.lock().message, "# How");
    }

    /// UI-27: Select Opened File puts the cursor on the file and expands what it is under; Collapse All collapses every
    /// section and directory, Expand All none; a tab a command asks for is taken once.
    #[test]
    fn ui27_reveal_expand_collapse_and_the_tab_asked_for() {
        let commit = Commit::new();
        commit.set_changes(vec![
            change("src/a.ts", Kind::Modified),
            change("b.ts", Kind::Modified),
        ]);
        commit.set_grouped(true);
        commit.set_all_expanded(false);
        assert_eq!(commit.lock().rows().rows.len(), 1, "Changes only");
        let reveal = commit.lock().reveal;
        assert!(commit.reveal("src/a.ts"));
        assert_eq!(commit.lock().cursor.as_deref(), Some("file:src/a.ts"));
        assert_eq!(commit.lock().reveal, reveal + 1);
        assert_eq!(
            commit.lock().rows().rows.len(),
            4,
            "Changes, src/, a.ts, b.ts"
        );
        assert!(!commit.reveal("c.ts"), "not a change");
        commit.set_all_expanded(true);
        assert!(commit.lock().collapsed.is_empty());
        assert_eq!(commit.take_tab_request(), None);
        commit.ask_to_show(WindowTab::Shelf);
        assert_eq!(commit.take_tab_request(), Some(WindowTab::Shelf));
        assert_eq!(commit.take_tab_request(), None);
        commit.lock().cursor = Some("directory:section:changes:src".into());
        let under: Vec<String> = commit
            .lock()
            .changes_at_cursor()
            .into_iter()
            .map(|change| change.path)
            .collect();
        assert_eq!(under, ["src/a.ts"]);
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
