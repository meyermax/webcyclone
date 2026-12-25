//! What the tab Log knows, without the screen (GIT-6, UI-26, docs/decisions/0059, 0151, 0167): the commits of the
//! filter, the selected one with its details, and the files of it in sight.
//!
//! - **Reading.** The parts come from the thread of the plugin and are taken on the main thread in the frame after the
//!   alarm rang. A new filter empties the list at once. The same log read again — a commit, a fetch, Refresh — comes
//!   aside and replaces the shown rows only when it has the selected commit and the one at the top of the list, or every
//!   commit: nothing flickers, the selection and the scroll stay.
//! - **The repository changed.** The references are compared first: when the log starts where it did, only the labels are
//!   taken and nothing is read.
//! - **Show Commit** (an annotation, a hash of a text) selects a commit once it is read; when the filter leaves it out,
//!   the filters go.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use webcyclone_plugin_api::BoxFuture;

use super::{
    super::{alarm::Alarm, rows::Place},
    COMMIT_ROW, FILE_ROW,
    tree::{TreeRow, tree_of, visible_rows},
};
use crate::{
    log::{
        ChangeKind, ChangedFile, Commit, Details, Fed, Filter, Label, LogSource, News, ObjectId,
        Part, Reading, References, Zone, graph::Graph,
    },
    signatures::{AT_ONCE, Signature, Signatures},
};

/// How many parts are taken in a frame: the rest rings again, so a long log does not hold the window.
const PARTS: usize = 4;
/// How many signs of an id the words about a commit that is not there have.
const SHORT_ID: usize = 8;

/// What the list shows.
#[derive(Default)]
pub(super) struct Rows {
    pub(super) commits: Vec<Commit>,
    /// None for a filter that leaves commits out: a flat list.
    pub(super) graph: Option<Graph>,
    pub(super) authors: Vec<String>,
    refs: Arc<References>,
    /// Where the reading of these rows started.
    tips: Vec<ObjectId>,
    pub(super) filter: Filter,
    /// Every commit came.
    done: bool,
}

impl Rows {
    fn new(filter: Filter) -> Self {
        Self {
            filter,
            graph: Some(Graph::default()),
            ..Self::default()
        }
    }

    fn append(&mut self, part: Part) {
        self.commits.extend(part.commits);
        self.authors.extend(part.authors);
        match (&mut self.graph, part.graph) {
            (Some(graph), Some(part)) => graph.append(part),
            (graph, None) => *graph = None,
            (None, Some(_)) => {}
        }
    }

    fn find(&self, id: &ObjectId) -> Option<usize> {
        self.commits.iter().position(|commit| commit.id == *id)
    }

    pub(super) fn labels(&self, id: &ObjectId) -> &[Label] {
        self.refs.labels.get(id).map_or(&[], Vec::as_slice)
    }

    pub(super) fn author(&self, commit: &Commit) -> &str {
        let name = self.authors.get(commit.author as usize);
        name.map_or("", String::as_str)
    }
}

/// What the view shows instead of rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    NoRepository,
    Failed(String),
    /// The query of the field "Text or hash" is not a regular expression (UI-26).
    WrongPattern(String),
}

/// The line under the filters, before its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Problem(Problem),
    /// The commit that was asked for is in the log of no branch.
    NotFound(String),
    Done(usize),
    Loading(usize),
    /// A filter that leaves commits out: it searches.
    Searching(usize),
}

/// The panel of the selected commit.
pub(super) enum Panel {
    Empty,
    Loading(ObjectId),
    Loaded(Box<Shown>),
    Failed(String),
}

/// The details of a commit and the tree of its files as rows.
pub(super) struct Shown {
    pub(super) details: Details,
    pub(super) tree: Vec<TreeRow>,
    /// The rows in sight, by their index in `tree`: what is in a folder that is closed is not.
    pub(super) visible: Vec<usize>,
}

impl Shown {
    fn new(details: Details) -> Self {
        let tree = tree_of(&details.files);
        let visible = (0..tree.len()).collect();
        Self {
            details,
            tree,
            visible,
        }
    }

    /// The row in sight at `row`.
    pub(super) fn row(&self, row: usize) -> Option<&TreeRow> {
        self.tree.get(*self.visible.get(row)?)
    }
}

/// The signatures of the commits (G56).
#[derive(Default)]
struct Signed {
    /// `None`: git says nothing of it.
    known: HashMap<ObjectId, Option<Signature>>,
    /// The commits that were drawn and are not known.
    asked: RefCell<Vec<ObjectId>>,
    checking: Option<(Vec<ObjectId>, BoxFuture<'static, Signatures>)>,
}

pub(super) struct Model {
    source: Arc<dyn LogSource>,
    alarm: Arc<Alarm>,
    pub(super) rows: Rows,
    /// The same log read again, until it has the place of the person.
    incoming: Option<Rows>,
    reading: Option<Reading>,
    looking: Option<BoxFuture<'static, Option<Arc<References>>>>,
    loading: Option<(ObjectId, BoxFuture<'static, Result<Details, String>>)>,
    signatures: Signed,
    pub(super) zone: Option<Zone>,
    pub(super) selected: Option<usize>,
    /// The commit that was selected under another filter: selected again if the new list has it.
    before: Option<ObjectId>,
    /// The commit Show Commit asked for, until it is read.
    wanted: Option<ObjectId>,
    not_found: Option<String>,
    problem: Option<Problem>,
    pub(super) panel: Panel,
    /// The selected row of the files, among the ones in sight.
    pub(super) file: usize,
    pub(super) collapsed: HashSet<String>,
    /// Where the two lists are scrolled to.
    pub(super) list: Rc<Place>,
    pub(super) files: Rc<Place>,
    /// Grow with every change of what the rows of the commits and of the files show.
    pub(super) version: u64,
    pub(super) files_version: u64,
}

impl Model {
    /// A model that reads the log of the filter of the plugin at once.
    pub(super) fn new(source: Arc<dyn LogSource>, alarm: Arc<Alarm>) -> Self {
        let mut model = Self {
            rows: Rows::new(source.state().filter()),
            source,
            alarm,
            incoming: None,
            reading: None,
            looking: None,
            loading: None,
            signatures: Signed::default(),
            zone: None,
            selected: None,
            before: None,
            wanted: None,
            not_found: None,
            problem: None,
            panel: Panel::Empty,
            file: 0,
            collapsed: HashSet::new(),
            list: Rc::new(Place::of_rows(COMMIT_ROW)),
            files: Rc::new(Place::of_rows(FILE_ROW)),
            version: 0,
            files_version: 0,
        };
        model.read(false);
        model
    }

    pub(super) fn selected_commit(&self) -> Option<ObjectId> {
        let commit = self.rows.commits.get(self.selected?)?;
        Some(commit.id)
    }

    /// Every commit of the filter is shown.
    pub(super) fn is_done(&self) -> bool {
        self.rows.done && self.incoming.is_none()
    }

    /// Whether something is still read, for the tests that wait.
    pub(super) fn is_busy(&self) -> bool {
        self.reading.is_some() || self.looking.is_some() || self.loading.is_some()
    }

    pub(super) fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    pub(super) fn status(&self) -> Status {
        if let Some(problem) = &self.problem {
            return Status::Problem(problem.clone());
        }
        if let Some(id) = &self.not_found {
            return Status::NotFound(id.clone());
        }
        let count = self.rows.commits.len();
        match (self.is_done(), self.rows.filter.has_graph()) {
            (true, _) => Status::Done(count),
            (false, true) => Status::Loading(count),
            (false, false) => Status::Searching(count),
        }
    }

    // Reading.

    /// Reads the log of the filter the commands chose; `keep` keeps the shown rows until the new ones have the place of
    /// the person. A reading that is replaced stops.
    fn read(&mut self, keep: bool) {
        let filter = self.source.state().filter();
        self.reading = Some(self.source.read(&filter));
        // It wakes the view only once it was asked: a reading that starts after the look of a frame is asked in the next.
        self.alarm.ring();
        self.problem = None;
        self.version += 1;
        if keep && filter == self.rows.filter && !self.rows.commits.is_empty() {
            self.incoming = Some(Rows::new(filter));
            return;
        }
        self.before = self.before.or_else(|| self.selected_commit());
        self.incoming = None;
        self.rows = Rows::new(filter);
        self.selected = None;
    }

    /// Takes what came since the last look; `true` when something the window shows changed.
    pub(super) fn look(&mut self) -> bool {
        let read = self.look_at_the_reading();
        let refs = self.look_at_the_references();
        let details = self.look_at_the_details();
        let signatures = self.look_at_the_signatures();
        read || refs || details || signatures
    }

    fn look_at_the_reading(&mut self) -> bool {
        let mut changed = false;
        for _ in 0..PARTS {
            let Some(reading) = &self.reading else {
                return changed;
            };
            let Some(next) = self.alarm.look(std::pin::pin!(reading.next())) else {
                return changed;
            };
            changed = true;
            match next {
                Some(fed) => self.take(fed),
                // A reading that ended without a start: the repository was not looked for yet; the news of the plugin
                // come when it is.
                None => {
                    self.reading = None;
                    self.version += 1;
                }
            }
        }
        // More may be there: the next frame takes it.
        self.alarm.ring();
        changed
    }

    fn take(&mut self, fed: Fed) {
        self.version += 1;
        let rows = self.incoming.as_mut().unwrap_or(&mut self.rows);
        match fed {
            Fed::Start { refs, tips, zone } => {
                rows.refs = refs;
                rows.tips = tips;
                self.zone = Some(zone);
            }
            Fed::Part(part) => rows.append(part),
            Fed::Done { .. } => {
                rows.done = true;
                // No commit has the filter: the panel does not go on showing the one before.
                if rows.commits.is_empty() {
                    self.forget_the_commit();
                }
            }
            Fed::NoRepository => {
                self.rows = Rows::default();
                self.stop_at(Problem::NoRepository);
                self.forget_the_commit();
            }
            // The rows that were read stay under the words.
            Fed::Failed(reason) => self.stop_at(Problem::Failed(reason)),
            Fed::WrongPattern(reason) => {
                self.rows = Rows::new(self.source.state().filter());
                self.rows.done = true;
                self.stop_at(Problem::WrongPattern(reason));
                self.forget_the_commit();
            }
        }
        self.swap_if_ready();
        self.restore_selection();
        self.select_wanted();
    }

    fn stop_at(&mut self, problem: Problem) {
        self.incoming = None;
        self.problem = Some(problem);
    }

    fn forget_the_commit(&mut self) {
        self.before = self.before.or_else(|| self.selected_commit());
        self.selected = None;
        self.loading = None;
        self.panel = Panel::Empty;
        self.files_version += 1;
    }

    /// The incoming rows replace the shown ones once they have the selected commit and the one at the top, or every
    /// commit. The place of the person is asked for now: they may have scrolled while the log was read.
    fn swap_if_ready(&mut self) {
        let Some(incoming) = &self.incoming else {
            return;
        };
        let (top, within) = self.list.top();
        let top = self.rows.commits.get(top).map(|commit| commit.id);
        let selected = self.before.or_else(|| self.selected_commit());
        let has = |id: Option<ObjectId>| id.is_none_or(|id| incoming.find(&id).is_some());
        if !(incoming.done || has(selected) && has(top)) {
            return;
        }
        let Some(incoming) = self.incoming.take() else {
            return;
        };
        self.rows = incoming;
        self.before = selected;
        self.selected = None;
        if let Some(row) = top.and_then(|id| self.rows.find(&id)) {
            self.list.scroll_to(row, within);
        }
    }

    /// After the rows were replaced: the commit that was selected, once it is read, or the first row.
    fn restore_selection(&mut self) {
        if self.incoming.is_some() || self.rows.commits.is_empty() {
            return;
        }
        if let Some(id) = self.before {
            if let Some(row) = self.rows.find(&id) {
                self.before = None;
                self.select(row);
                return;
            }
            if self.rows.done {
                self.before = None;
            }
        }
        if self.selected.is_none() {
            // The first row while the rest is read; the one before keeps its chance.
            self.select(0);
        }
    }

    /// The commit Show Commit asked for, once it is read; without the filters when they leave it out.
    fn select_wanted(&mut self) {
        let Some(id) = self.wanted else {
            return;
        };
        if self.incoming.is_some() {
            return;
        }
        if let Some(row) = self.rows.find(&id) {
            self.wanted = None;
            self.not_found = None;
            self.before = None;
            self.select(row);
            self.list.center(row);
            return;
        }
        if !self.rows.done {
            return;
        }
        if !self.rows.filter.is_empty() {
            self.source.state().clear_filters();
            return;
        }
        self.wanted = None;
        self.not_found = Some(id.to_hex_with_len(SHORT_ID).to_string());
    }

    /// What the commands of the plugin tell the log.
    pub(super) fn take_news(&mut self, news: &News) {
        self.version += 1;
        if let Some(id) = &news.select {
            match ObjectId::from_hex(id.as_bytes()) {
                Ok(id) => {
                    self.wanted = Some(id);
                    self.not_found = None;
                }
                Err(_) => self.not_found = Some(id.clone()),
            }
        }
        if news.reload {
            self.read(true);
        } else if news.repository {
            self.looking = Some(self.source.refs());
            // Asked at once: the first look says when it is there.
            self.alarm.ring();
        }
        self.select_wanted();
    }

    /// After a change of the repository: the log is read again when it starts elsewhere now; when only the labels moved,
    /// they are taken without reading it again.
    fn look_at_the_references(&mut self) -> bool {
        let Some(looking) = &mut self.looking else {
            return false;
        };
        let Some(refs) = self.alarm.look(looking.as_mut()) else {
            return false;
        };
        self.looking = None;
        let started = !self.rows.tips.is_empty() || self.rows.done;
        let same = |refs: &References| {
            refs.tips(self.rows.filter.branch.as_deref()) == self.rows.tips
                && self.incoming.is_none()
        };
        match refs {
            Some(refs) if started && self.problem.is_none() && same(&refs) => {
                if *refs == *self.rows.refs {
                    return false;
                }
                self.rows.refs = refs;
                self.version += 1;
            }
            _ => self.read(true),
        }
        true
    }

    // The selection and the panel.

    /// The person moves the selection: what the view meant to select itself is forgotten.
    pub(super) fn choose(&mut self, row: usize) {
        let Some(last) = self.rows.commits.len().checked_sub(1) else {
            return;
        };
        let row = row.min(last);
        self.before = None;
        self.wanted = None;
        self.select(row);
        self.list.show(row);
    }

    pub(super) fn move_by(&mut self, delta: isize) {
        self.choose(self.selected.unwrap_or(0).saturating_add_signed(delta));
    }

    fn select(&mut self, row: usize) {
        let Some(commit) = self.rows.commits.get(row) else {
            return;
        };
        let id = commit.id;
        if self.selected != Some(row) {
            self.selected = Some(row);
            self.version += 1;
        }
        let already = match &self.panel {
            Panel::Loaded(shown) => shown.details.id == id,
            Panel::Loading(loading) => *loading == id && self.loading.is_some(),
            Panel::Empty | Panel::Failed(_) => false,
        };
        if already {
            return;
        }
        self.panel = Panel::Loading(id);
        self.file = 0;
        self.files_version += 1;
        // The details of the commit before are dropped with what waited for them.
        self.loading = Some((id, self.source.details(id)));
        self.alarm.ring();
    }

    /// What the signature of a commit is worth, once git said it. The commits that are drawn ask for it (G56).
    pub(super) fn signature(&self, commit: &Commit) -> Option<&Signature> {
        if !commit.signed {
            return None;
        }
        if let Some(known) = self.signatures.known.get(&commit.id) {
            return known.as_ref();
        }
        let mut asked = self.signatures.asked.borrow_mut();
        if !asked.contains(&commit.id) {
            asked.push(commit.id);
            self.alarm.ring();
        }
        None
    }

    /// Asks for the signatures of the rows drawn last, some at a time. The ones that git says nothing of are not asked
    /// for again.
    fn look_at_the_signatures(&mut self) -> bool {
        let mut changed = false;
        if let Some((commits, checking)) = &mut self.signatures.checking {
            let Some(mut found) = self.alarm.look(checking.as_mut()) else {
                return false;
            };
            for commit in std::mem::take(commits) {
                let signature = found.remove(&commit);
                self.signatures.known.insert(commit, signature);
            }
            self.signatures.checking = None;
            self.version += 1;
            self.files_version += 1;
            changed = true;
        }
        let asked = self.signatures.asked.get_mut();
        asked.retain(|commit| !self.signatures.known.contains_key(commit));
        if !asked.is_empty() {
            // The rows drawn last are the ones in sight.
            let first = asked.len().saturating_sub(AT_ONCE);
            let commits = asked.split_off(first);
            asked.clear();
            let checking = self.source.signatures(commits.clone());
            self.signatures.checking = Some((commits, checking));
            self.alarm.ring();
        }
        changed
    }

    fn look_at_the_details(&mut self) -> bool {
        let Some((id, loading)) = &mut self.loading else {
            return false;
        };
        let id = *id;
        let Some(details) = self.alarm.look(loading.as_mut()) else {
            return false;
        };
        self.loading = None;
        if self.selected_commit() != Some(id) {
            return false;
        }
        self.panel = match details {
            Ok(details) => {
                // Every folder open for a new commit, the first file selected, not a folder above it.
                self.collapsed.clear();
                let shown = Shown::new(details);
                let mut rows = shown.tree.iter();
                self.file = rows.position(|row| row.file.is_some()).unwrap_or(0);
                self.files.scroll_to(0, 0.);
                Panel::Loaded(Box::new(shown))
            }
            Err(reason) => Panel::Failed(reason),
        };
        self.files_version += 1;
        true
    }

    // The files of the commit.

    pub(super) fn shown(&self) -> Option<&Shown> {
        match &self.panel {
            Panel::Loaded(shown) => Some(shown),
            _ => None,
        }
    }

    /// The selected row of the files, when it is a file: the file of the commit.
    pub(super) fn selected_file(&self) -> Option<&ChangedFile> {
        let shown = self.shown()?;
        shown.details.files.get(shown.row(self.file)?.file?)
    }

    /// The folder of the selected row, and whether it is open.
    fn selected_folder(&self) -> Option<(&str, bool)> {
        let (path, _) = self.shown()?.row(self.file)?.folder.as_ref()?;
        Some((path, !self.collapsed.contains(path)))
    }

    /// Moves in the rows of the files in sight, folders too.
    pub(super) fn move_file(&mut self, delta: isize) {
        self.select_file(self.file.saturating_add_signed(delta));
    }

    pub(super) fn select_file(&mut self, row: usize) {
        let count = self.shown().map_or(0, |shown| shown.visible.len());
        let Some(last) = count.checked_sub(1) else {
            return;
        };
        self.file = row.min(last);
        self.files.show(self.file);
        self.files_version += 1;
    }

    /// Enter and a double click: the difference of a file against the first parent of the commit; a folder opens or
    /// closes.
    pub(super) fn open_file(&mut self) {
        match self.selected_file() {
            Some(_) => self.show_diff(),
            None => self.toggle_folder(self.file),
        }
    }

    pub(super) fn show_diff(&self) {
        if let (Some(shown), Some(file)) = (self.shown(), self.selected_file()) {
            self.source.open_diff(shown.details.id, file);
        }
    }

    /// Jump to Source: the file of the working tree in the editor; a deleted one is not there.
    pub(super) fn jump_to_source(&self) {
        let file = self.selected_file();
        if let Some(file) = file.filter(|file| file.kind != ChangeKind::Deleted) {
            self.source.jump_to_source(&file.path);
        }
    }

    /// The absolute path of the selected file in the working tree, for Copy Path.
    pub(super) fn path_to_copy(&self) -> Option<String> {
        self.source.absolute_path(&self.selected_file()?.path)
    }

    /// Opens or closes the folder of a row in sight; the selection comes to it.
    pub(super) fn toggle_folder(&mut self, row: usize) {
        let folder = self.shown().and_then(|shown| shown.row(row));
        let Some((path, _)) = folder.and_then(|row| row.folder.clone()) else {
            return;
        };
        self.file = row;
        if !self.collapsed.remove(&path) {
            self.collapsed.insert(path);
        }
        self.show_folders();
    }

    /// Right on a closed folder opens it; `false` elsewhere.
    pub(super) fn expand_selected(&mut self) -> bool {
        let closed = matches!(self.selected_folder(), Some((_, false)));
        if closed {
            self.toggle_folder(self.file);
        }
        closed
    }

    /// Left on an open folder closes it; `false` elsewhere, and on the root: Left goes back to the log then.
    pub(super) fn collapse_selected(&mut self) -> bool {
        let open = matches!(self.selected_folder(), Some((path, true)) if !path.is_empty());
        if open {
            self.toggle_folder(self.file);
        }
        open
    }

    pub(super) fn expand_all(&mut self) {
        self.collapsed.clear();
        self.show_folders();
    }

    /// Collapse All: every folder closed but the root, so that the first ones are in sight.
    pub(super) fn collapse_all(&mut self) {
        let Some(shown) = self.shown() else {
            return;
        };
        let folders = shown.tree.iter().filter_map(|row| row.folder.as_ref());
        let folders = folders.map(|(path, _)| path.clone());
        self.collapsed = folders.filter(|path| !path.is_empty()).collect();
        self.show_folders();
    }

    /// The rows in sight again; the selection on the row it was, or on the folder it went into.
    fn show_folders(&mut self) {
        let Panel::Loaded(shown) = &mut self.panel else {
            return;
        };
        let was = shown.visible.get(self.file).copied().unwrap_or(0);
        shown.visible = visible_rows(&shown.tree, &self.collapsed);
        let mut rows = shown.visible.iter();
        self.file = rows.rposition(|&index| index <= was).unwrap_or(0);
        self.files.show(self.file);
        self.files_version += 1;
    }
}
