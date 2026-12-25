//! What the tab Log knows, without the screen (GIT-6, UI-26, docs/decisions/0059, 0151, 0167): the commits of the
//! filter, the selected one with its details, and the files of it in sight.
//!
//! - **Reading.** The parts come from the thread of the plugin and are taken on the main thread in the frame after the
//!   alarm rang. A new filter empties the list at once. The same log read again — a commit, a fetch, Refresh — comes
//!   aside and replaces the shown rows only when it has the selected commit and the one at the top of the list, or every
//!   commit: nothing flickers, the selection and the scroll stay.
//! - **The repository changed.** The references are compared first: when the log starts where it did, only the labels are
//!   taken and nothing is read.
//! - **Several commits** (G10, docs/decisions/0197): one of them leads, the others are selected with it. The panel has the
//!   files of all of them as one list; the details that were read for the selection are not read again when it grows.
//! - **Show Commit** (an annotation, a hash of a text) selects a commit once it is read; when the filter leaves it out,
//!   the filters go.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use webcyclone_plugin_api::BoxFuture;

use super::{
    super::{alarm::Alarm, rows::Place},
    COMMIT_ROW, FILE_ROW,
    about::About,
    tree::{TreeRow, flat_of, tree_of, trees_of, visible_rows},
};
use crate::{
    log::{
        ChangeKind, ChangedFile, Combined, Commit, Details, Fed, Filter, Label, LogSource, News,
        ObjectId, Part, Reading, References, RootOf, Zone, graph::Graph, look::Part as LookPart,
        select::leaves_out, several::combined,
    },
    signatures::{AT_ONCE, Signature, Signatures},
};

/// How many parts are taken in a frame: the rest rings again, so a long log does not hold the window.
const PARTS: usize = 4;
/// The key of the store of the plugin: there when the files of a merge are against each of its parents.
const TO_PARENTS_KEY: &str = "log.changes-to-parents";
/// How many signs of an id the words about a commit that is not there have.
const SHORT_ID: usize = 8;
/// How many of the selected commits the panel shows at most, the newest ones: each is read and compared with its parent.
const SHOWN: usize = 50;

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
    pub(super) fn is_head(&self, id: &ObjectId) -> bool {
        self.refs.is_head(id)
    }

    /// The repository of a commit when the project has several.
    pub(super) fn root_of(&self, commit: &Commit) -> Option<&RootOf> {
        self.refs.roots.get(usize::from(commit.root))
    }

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

/// The panel of the selected commits.
pub(super) enum Panel {
    Empty,
    Loading(Vec<ObjectId>),
    Loaded(Box<Shown>),
    Failed(String),
}

/// The details of the selected commits and the tree of their files as rows.
pub(super) struct Shown {
    /// The newest first.
    pub(super) commits: Vec<Details>,
    pub(super) files: Vec<Combined>,
    pub(super) tree: Vec<TreeRow>,
    /// The rows in sight, by their index in `tree`: what is in a folder that is closed is not.
    pub(super) visible: Vec<usize>,
}

impl Shown {
    /// The files of the commits as one list. Of a merge alone what it has of its own, or with `to_parents` its files
    /// against each parent, one tree under the other (G43).
    fn new(commits: Vec<Details>, to_parents: bool, by_directories: bool) -> Self {
        let merge = match commits.as_slice() {
            [merge] if !merge.against_parents.is_empty() => Some(merge),
            _ => None,
        };
        let (files, tree) = match merge {
            Some(merge) if to_parents => {
                let lists = merge.parents.iter().zip(&merge.against_parents);
                let paths = lists.clone().map(|(parent, files)| {
                    let paths = files.iter().map(|file| file.path.as_str());
                    (parent.to_string(), paths.collect::<Vec<_>>())
                });
                let tree = trees_of(&paths.collect::<Vec<_>>(), by_directories);
                let files = lists.flat_map(|(parent, files)| {
                    let files = files.iter().cloned();
                    files.map(move |file| Combined::of_one(merge.id, file, Some(*parent)))
                });
                (files.collect(), tree)
            }
            _ => {
                let files: Vec<Combined> = match merge {
                    Some(merge) => {
                        let own = merge.own_of_the_merge().into_iter();
                        own.map(|file| Combined::of_one(merge.id, file, None))
                            .collect()
                    }
                    None => combined(&commits),
                };
                let paths: Vec<String> = files.iter().map(|it| it.file.path.clone()).collect();
                let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
                let tree = match by_directories {
                    true => tree_of(&paths),
                    false => flat_of(&paths),
                };
                (files, tree)
            }
        };
        let visible = (0..tree.len()).collect();
        Self {
            commits,
            files,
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

/// The details of the selected commits that are read.
type Loading = BoxFuture<'static, Result<Vec<Details>, String>>;

pub(super) struct Model {
    source: Arc<dyn LogSource>,
    alarm: Arc<Alarm>,
    pub(super) rows: Rows,
    /// The same log read again, until it has the place of the person.
    incoming: Option<Rows>,
    reading: Option<Reading>,
    looking: Option<BoxFuture<'static, Option<Arc<References>>>>,
    loading: Option<(Vec<ObjectId>, Loading)>,
    /// What was read of the commits that are still selected while the panel waits for the others.
    known: HashMap<ObjectId, Details>,
    signatures: Signed,
    /// The repositories of the project by their numbers, also while the log is read anew; empty when there is only one
    /// (G51).
    pub(super) roots: Vec<RootOf>,
    pub(super) zone: Option<Zone>,
    /// The name of the person in the configuration of git (G45), and the question about it.
    pub(super) me: Option<String>,
    asking_me: Option<BoxFuture<'static, Option<String>>>,
    /// The selected row; the one that leads when they are several (G10).
    pub(super) selected: Option<usize>,
    /// The other selected rows.
    others: BTreeSet<usize>,
    /// The row that Shift selects from.
    anchor: Option<usize>,
    /// The others of the rows that were replaced, until they are selected again.
    others_before: HashSet<ObjectId>,
    /// The commit that was selected under another filter: selected again if the new list has it.
    before: Option<ObjectId>,
    /// The commit Show Commit asked for, until it is read.
    wanted: Option<ObjectId>,
    not_found: Option<String>,
    problem: Option<Problem>,
    pub(super) panel: Panel,
    /// The files of a merge are against each of its parents (G43): kept for the next start.
    pub(super) to_parents: bool,
    /// What is looked up of the only commit of the panel (G13).
    pub(super) about: About,
    /// What the plugin does for the person: an address on its way to the browser, a command of a file.
    running: Vec<BoxFuture<'static, ()>>,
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
            to_parents: source.remembered(TO_PARENTS_KEY).is_some(),
            source,
            alarm,
            incoming: None,
            reading: None,
            looking: None,
            loading: None,
            known: HashMap::new(),
            signatures: Signed::default(),
            roots: Vec::new(),
            zone: None,
            me: None,
            asking_me: None,
            selected: None,
            others: BTreeSet::new(),
            anchor: None,
            others_before: HashSet::new(),
            before: None,
            wanted: None,
            not_found: None,
            problem: None,
            panel: Panel::Empty,
            about: About::default(),
            running: Vec::new(),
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

    /// The subject of a commit that was read.
    pub(super) fn subject_of(&self, id: &ObjectId) -> Option<&str> {
        let row = self.rows.find(id)?;
        Some(&self.rows.commits[row].subject)
    }

    /// The commit of a branch, a tag or HEAD by its full name.
    pub(super) fn commit_of(&self, name: &str) -> Option<ObjectId> {
        self.rows.refs.commits_of(name).first().copied()
    }

    /// The rows of the selected commits from the top down.
    fn selected_rows(&self) -> BTreeSet<usize> {
        let mut rows = self.others.clone();
        rows.extend(self.selected);
        rows
    }

    /// The selected commits from the top down: the newest first.
    pub(super) fn selected_commits(&self) -> Vec<ObjectId> {
        let rows = self.selected_rows().into_iter();
        rows.filter_map(|row| Some(self.rows.commits.get(row)?.id))
            .collect()
    }

    pub(super) fn count_selected(&self) -> usize {
        usize::from(self.selected.is_some()) + self.others.len()
    }

    pub(super) fn is_selected(&self, row: usize) -> bool {
        self.selected == Some(row) || self.others.contains(&row)
    }

    /// A selected commit has more than one parent.
    pub(super) fn has_merge(&self) -> bool {
        let mut rows = self.others.iter().copied().chain(self.selected);
        rows.any(|row| {
            self.rows
                .commits
                .get(row)
                .is_some_and(|commit| commit.merge)
        })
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
        self.select_nothing();
    }

    /// Takes what came since the last look; `true` when something the window shows changed.
    pub(super) fn look(&mut self) -> bool {
        let asked = self.asking_me.as_mut();
        let me = asked.and_then(|asked| self.alarm.look(asked.as_mut()));
        let knows_me = me.is_some();
        if let Some(me) = me {
            self.asking_me = None;
            self.me = me;
            self.version += 1;
        }
        let read = self.look_at_the_reading();
        let refs = self.look_at_the_references();
        let details = self.look_at_the_details();
        if refs {
            self.about.ask_again(&*self.source);
        }
        let about = self.about.look(&self.alarm);
        let alarm = &self.alarm;
        self.running
            .retain_mut(|running| alarm.look(running.as_mut()).is_none());
        let signatures = self.look_at_the_signatures();
        read || refs || details || about || knows_me || signatures
    }

    /// Opens an address of a message in the browser (G13).
    pub(super) fn open_url(&mut self, url: &str) {
        self.running.push(self.source.open_url(url));
        self.alarm.ring();
    }

    /// A command of the selected files (G43).
    pub(super) fn change_files(&mut self, command: &str) {
        let files = self.selected_files();
        self.running.push(self.source.change_files(command, &files));
        self.alarm.ring();
    }

    /// A command of the selected file (G14); nothing when a folder is selected.
    pub(super) fn run_on_file(&mut self, command: &str) {
        let combined = self.selected_combined();
        let running = combined.map(|combined| self.source.run_on_file(command, combined));
        if let Some(running) = running {
            self.running.push(running);
            self.alarm.ring();
        }
    }

    /// Every name of the branches and the tags of the commit (G13).
    pub(super) fn show_all_names(&mut self) {
        self.about.has_all_names = true;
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
                self.roots.clone_from(&refs.roots);
                rows.refs = refs;
                rows.tips = tips;
                self.zone = Some(zone);
                if self.me.is_none() && self.asking_me.is_none() {
                    self.asking_me = Some(self.source.me());
                    self.alarm.ring();
                }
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
        self.select_nothing();
        self.loading = None;
        self.panel = Panel::Empty;
        self.about = About::default();
        self.files_version += 1;
    }

    fn select_nothing(&mut self) {
        self.selected = None;
        self.others.clear();
        self.others_before.clear();
        self.anchor = None;
    }

    /// The incoming rows replace the shown ones once they have the selected commits and the one at the top, or every
    /// commit. The place of the person is asked for now: they may have scrolled while the log was read.
    fn swap_if_ready(&mut self) {
        let Some(incoming) = &self.incoming else {
            return;
        };
        let (top, within) = self.list.top();
        let top = self.rows.commits.get(top).map(|commit| commit.id);
        let selected = self.before.or_else(|| self.selected_commit());
        let has = |id: Option<ObjectId>| id.is_none_or(|id| incoming.find(&id).is_some());
        let others = self.others.iter();
        let others = others.filter_map(|row| Some(self.rows.commits.get(*row)?.id));
        let others: HashSet<ObjectId> = others.collect();
        let has_others = || {
            let commits = incoming.commits.iter();
            others.is_empty()
                || commits.filter(|it| others.contains(&it.id)).count() == others.len()
        };
        if !(incoming.done || has(selected) && has(top) && has_others()) {
            return;
        }
        let Some(incoming) = self.incoming.take() else {
            return;
        };
        self.rows = incoming;
        self.before = selected;
        self.select_nothing();
        self.others_before = others;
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
                let before = std::mem::take(&mut self.others_before);
                let commits = self.rows.commits.iter().enumerate();
                let others = commits.filter(|(_, commit)| before.contains(&commit.id));
                let others = others.map(|(row, _)| row).collect();
                self.anchor = Some(row);
                self.select_rows(row, others);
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
        // What a branch that is left out reaches is not among the tips (G44): with one the log is read again.
        let branch = self.rows.filter.branch.as_deref();
        let leaves_out = branch.is_some_and(leaves_out);
        // The commits of the current branch are marked while they are read (G45).
        let marks = self.source.state().look().has(LookPart::CurrentBranch);
        let same = |refs: &References| {
            refs.tips(branch) == self.rows.tips
                && (!marks
                    || (refs.head, &refs.roots) == (self.rows.refs.head, &self.rows.refs.roots))
                && self.incoming.is_none()
                && (!leaves_out || *refs == *self.rows.refs)
        };
        match refs {
            Some(refs) if started && self.problem.is_none() && same(&refs) => {
                if *refs == *self.rows.refs {
                    return false;
                }
                self.roots.clone_from(&refs.roots);
                self.rows.refs = refs;
                self.version += 1;
            }
            _ => self.read(true),
        }
        true
    }

    // The selection and the panel.

    /// The parent of the selected commit is selected, or a child of it (G45); nothing where the graph ends.
    pub(super) fn go_along_the_graph(&mut self, down: bool) {
        let graph = self.rows.graph.as_ref();
        let row = self
            .selected
            .zip(graph)
            .and_then(|(row, graph)| match down {
                true => graph.parent_of(row),
                false => graph.child_of(row),
            });
        if let Some(row) = row {
            self.choose(row);
        }
    }

    /// The person moves the selection: what the view meant to select itself is forgotten. The row that is there.
    fn moved_to(&mut self, row: usize) -> Option<usize> {
        let last = self.rows.commits.len().checked_sub(1)?;
        self.before = None;
        self.wanted = None;
        let row = row.min(last);
        self.list.show(row);
        Some(row)
    }

    pub(super) fn choose(&mut self, row: usize) {
        if let Some(row) = self.moved_to(row) {
            self.select(row);
        }
    }

    /// Everything from the row that was chosen last without Shift to this one (G10).
    pub(super) fn choose_up_to(&mut self, row: usize) {
        let Some(row) = self.moved_to(row) else {
            return;
        };
        let from = self.anchor.or(self.selected).unwrap_or(row);
        let rows = from.min(row)..=from.max(row);
        self.anchor = Some(from);
        self.select_rows(row, rows.collect());
    }

    /// One more commit is selected, or a selected one is not any more (G10); the only one stays.
    pub(super) fn choose_also(&mut self, row: usize) {
        let Some(row) = self.moved_to(row) else {
            return;
        };
        let mut rows = self.selected_rows();
        let leads = match rows.remove(&row) {
            // The one that led goes on when another one left.
            true => {
                let lead = self.selected.filter(|selected| *selected != row);
                lead.or_else(|| rows.first().copied()).unwrap_or(row)
            }
            false => row,
        };
        self.anchor = Some(row);
        self.select_rows(leads, rows);
    }

    fn select(&mut self, row: usize) {
        self.anchor = Some(row);
        self.select_rows(row, BTreeSet::new());
    }

    /// Selects `row`, which leads, and `others`, which may have it too.
    fn select_rows(&mut self, row: usize, mut others: BTreeSet<usize>) {
        if self.rows.commits.get(row).is_none() {
            return;
        }
        others.remove(&row);
        if self.selected != Some(row) || self.others != others {
            self.selected = Some(row);
            self.others = others;
            self.version += 1;
            // The panel says how many there are.
            self.files_version += 1;
        }
        self.show_the_selected();
    }

    /// The commits the panel is to show.
    fn commits_to_show(&self) -> Vec<ObjectId> {
        let mut commits = self.selected_commits();
        commits.truncate(SHOWN);
        commits
    }

    fn show_the_selected(&mut self) {
        let ids = self.commits_to_show();
        let already = match &self.panel {
            Panel::Loaded(shown) => shown.commits.iter().map(|it| it.id).eq(ids.iter().copied()),
            Panel::Loading(loading) => *loading == ids && self.loading.is_some(),
            Panel::Empty | Panel::Failed(_) => false,
        };
        if already {
            return;
        }
        self.about = About::default();
        let before = std::mem::replace(&mut self.panel, Panel::Loading(ids.clone()));
        if let Panel::Loaded(shown) = before {
            let commits = shown.commits.into_iter();
            self.known
                .extend(commits.map(|details| (details.id, details)));
        }
        self.known.retain(|id, _| ids.contains(id));
        self.file = 0;
        self.files_version += 1;
        // The details that were read before are dropped with what waited for them. Each commit is asked for when the one
        // before it is there: a selection that goes on changing leaves nothing behind.
        let commit = |id: &ObjectId| -> BoxFuture<'static, Result<Details, String>> {
            match self.known.get(id) {
                Some(details) => Box::pin(std::future::ready(Ok(details.clone()))),
                None => self.source.details(*id),
            }
        };
        let commits: Vec<_> = ids.iter().map(commit).collect();
        let loading = async move {
            let mut read = Vec::with_capacity(commits.len());
            for details in commits {
                read.push(details.await?);
            }
            Ok(read)
        };
        self.loading = Some((ids, Box::pin(loading)));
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
        let Some((_, loading)) = &mut self.loading else {
            return false;
        };
        let Some(details) = self.alarm.look(loading.as_mut()) else {
            return false;
        };
        let ids = self.loading.take().map(|(ids, _)| ids);
        if ids != Some(self.commits_to_show()) {
            return false;
        }
        self.known.clear();
        self.panel = match details {
            Ok(details) => {
                // Every folder open for a new commit, the first file selected, not a folder above it.
                self.collapsed.clear();
                let by_directories = self.source.state().look().has(LookPart::Directories);
                let shown = Shown::new(details, self.to_parents, by_directories);
                let mut rows = shown.tree.iter();
                self.file = rows.position(|row| row.file.is_some()).unwrap_or(0);
                self.files.scroll_to(0, 0.);
                self.about.show(&shown.commits, &*self.source);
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
        Some(&self.selected_combined()?.file)
    }

    pub(super) fn selected_combined(&self) -> Option<&Combined> {
        let shown = self.shown()?;
        shown.files.get(shown.row(self.file)?.file?)
    }

    /// The selected file, or every file in the selected folder (G43).
    pub(super) fn selected_files(&self) -> Vec<Combined> {
        let Some((shown, &at)) = self
            .shown()
            .and_then(|shown| Some((shown, shown.visible.get(self.file)?)))
        else {
            return Vec::new();
        };
        let depth = shown.tree[at].depth;
        let below = shown.tree[at + 1..].iter();
        let rows = shown.tree[at..=at]
            .iter()
            .chain(below.take_while(|row| row.depth > depth));
        rows.filter_map(|row| shown.files.get(row.file?).cloned())
            .collect()
    }

    /// The panel has a merge and no other commit.
    pub(super) fn is_a_merge(&self) -> bool {
        let commits = self.shown().map(|shown| shown.commits.as_slice());
        matches!(commits, Some([merge]) if !merge.against_parents.is_empty())
    }

    /// The files of a merge against each of its parents, or what it has of its own (G43).
    pub(super) fn toggle_parents(&mut self) {
        self.to_parents = !self.to_parents;
        let kept = self.to_parents.then(|| "true".to_owned());
        self.source.remember(TO_PARENTS_KEY, kept);
        if self.is_a_merge() {
            self.lay_out_the_files();
        }
    }

    /// The tree of the files again: another one of the same commits.
    pub(super) fn lay_out_the_files(&mut self) {
        let by_directories = self.source.state().look().has(LookPart::Directories);
        if let Panel::Loaded(shown) = &mut self.panel {
            let commits = std::mem::take(&mut shown.commits);
            **shown = Shown::new(commits, self.to_parents, by_directories);
            let mut rows = shown.tree.iter();
            self.file = rows.position(|row| row.file.is_some()).unwrap_or(0);
            self.collapsed.clear();
            self.files.scroll_to(0, 0.);
            self.files_version += 1;
        }
    }

    /// The folder of the selected row, whether it is open, and whether it is a root.
    fn selected_folder(&self) -> Option<(bool, bool)> {
        let row = self.shown()?.row(self.file)?;
        let (path, _) = row.folder.as_ref()?;
        Some((!self.collapsed.contains(path), row.depth == 0))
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
        let selected = self
            .shown()
            .and_then(|shown| Some((shown, shown.row(self.file)?.file?)));
        if let Some((shown, file)) = selected {
            self.source.open_diff(&shown.files, file);
        }
    }

    /// Jump to Source: the file of the working tree in the editor; a deleted one is not there.
    pub(super) fn jump_to_source(&self) {
        let file = self.selected_file();
        if let Some(file) = file.filter(|file| file.kind != ChangeKind::Deleted) {
            self.source.jump_to_source(self.root(), &file.path);
        }
    }

    /// The absolute path of the selected file in the working tree, for Copy Path.
    pub(super) fn path_to_copy(&self) -> Option<String> {
        let path = &self.selected_file()?.path;
        self.source.absolute_path(self.root(), path)
    }

    /// The number of the repository of the selected commit (G51).
    pub(super) fn root(&self) -> u8 {
        let commit = self.selected.and_then(|row| self.rows.commits.get(row));
        commit.map_or(0, |commit| commit.root)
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
        let closed = matches!(self.selected_folder(), Some((false, _)));
        if closed {
            self.toggle_folder(self.file);
        }
        closed
    }

    /// Left on an open folder closes it; `false` elsewhere, and on the root: Left goes back to the log then.
    pub(super) fn collapse_selected(&mut self) -> bool {
        let open = self.selected_folder() == Some((true, false));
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
        let folders = shown.tree.iter().filter(|row| row.depth > 0);
        let folders = folders.filter_map(|row| row.folder.as_ref());
        self.collapsed = folders.map(|(path, _)| path.clone()).collect();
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
