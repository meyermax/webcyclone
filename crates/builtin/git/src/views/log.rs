//! The tool window Git (GIT-6): the log with the graph at the left, and the panel of the selected commit at the
//! right — its whole message, author, date, id and changed files.
//!
//! Nothing here waits (AR-4): the history is read by parts on a thread of the plugin ([`LogSource::read`]) and
//! each part is appended when it comes, so the first rows show at once and the list grows while the user
//! scrolls; the list is a `uniform_list` that makes only the rows in sight, each with its cell of the graph
//! painted on a canvas. When the references change (a commit, a fetch, a checkout) or the user asks to
//! Refresh, the log is read again into the side and replaces the shown one once it has the commit that was
//! selected and the one at the top: the place and the selection stay. A newer reading drops the older one,
//! which stops its reader. The details of a commit are read in the background as well.
//!
//! The keys of the lists are the ones of every tool window (`tool-window` of the core): the arrows, Page Up and
//! Down, Home and End move in the list that has the focus; Enter in the log moves to the files of the commit,
//! Enter on a file opens its difference against the first parent; Right and Left go between the two; Tab
//! reaches the buttons of the filters and the copy of the id.

use std::{
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    App, Bounds, ClickEvent, ClipboardItem, Context, FocusHandle, Focusable, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, PathBuilder, Pixels, Point, Render,
    Role, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    UniformListScrollHandle, Window,
    base::actions::{
        Confirm, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectPageDown, SelectPageUp,
        SelectRight, SelectUp,
    },
    canvas,
    component::{
        ActiveTheme as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        scroll::ScrollableElement as _,
        v_flex,
    },
    div, fill, point,
    prelude::FluentBuilder as _,
    px, size, uniform_list,
};
use webcyclone_plugin_api::texts::Message;
use webcyclone_view_api::{ThemeRoles, ViewHost, guarded, guarded_listener};

use crate::log::{
    ChangeKind, ChangedFile, Choice, Commit, Details, Fed, Filter, Label, LabelKind, LogSource,
    News, ObjectId, Part, References,
    graph::{EdgeKind, Graph, MAX_COLUMNS},
};

// The tree of the branches at the left of the log (UI-24, step 6b, docs/decisions/0149).
pub mod branches;

pub const ROW_HEIGHT: Pixels = px(22.);
/// The width of a column of the graph.
const COLUMN: Pixels = px(12.);
/// How many rows Page Up and Page Down go before the list is laid out.
const PAGE: usize = 20;
const PANEL_WIDTH: Pixels = px(360.);
const FILE_HEIGHT: Pixels = px(20.);

/// What the list shows.
#[derive(Default)]
struct Rows {
    commits: Vec<Commit>,
    /// None for the commits of one author: a flat list.
    graph: Option<Graph>,
    authors: Vec<String>,
    refs: Arc<References>,
    /// Where the reading of these rows started.
    tips: Vec<ObjectId>,
    filter: Filter,
    /// Every commit came.
    done: bool,
    /// The dates as the view wrote them, by row.
    dates: Vec<Option<SharedString>>,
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
        self.dates.resize(self.commits.len(), None);
    }

    fn find(&self, id: &ObjectId) -> Option<usize> {
        self.commits.iter().position(|commit| commit.id == *id)
    }
}

/// What the view shows instead of rows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Problem {
    NoRepository,
    Failed(String),
}

/// Where the user was before the log is read again: the selected commit and the one at the top of the list.
#[derive(Clone, Copy, Debug)]
struct Anchor {
    selected: Option<ObjectId>,
    top: Option<(ObjectId, Pixels)>,
}

/// The panel of the selected commit.
enum Panel {
    Empty,
    Loading(ObjectId),
    Loaded(Box<Shown>),
    Failed(ObjectId, String),
}

/// The details of a commit and the tree of its files as rows.
struct Shown {
    details: Details,
    tree: Vec<TreeRow>,
}

/// A row of the tree of the changed files: a directory (several names joined when each has one child) or a
/// file, with how deep it is.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeRow {
    depth: usize,
    name: String,
    /// The file of the row; none for a directory.
    file: Option<usize>,
}

/// The rows of the tree of `files`: the directories first, then the files, each by name; a directory that has
/// one directory and no file in it is one row with it (`docs/a/b`).
fn tree_of(files: &[ChangedFile]) -> Vec<TreeRow> {
    #[derive(Default)]
    struct Node {
        directories: std::collections::BTreeMap<String, Node>,
        files: Vec<(String, usize)>,
    }
    fn put(rows: &mut Vec<TreeRow>, node: &Node, depth: usize) {
        for (name, child) in &node.directories {
            let (mut name, mut child) = (name.clone(), child);
            while child.files.is_empty() && child.directories.len() == 1 {
                let Some((next, inner)) = child.directories.iter().next() else {
                    break;
                };
                name = format!("{name}/{next}");
                child = inner;
            }
            rows.push(TreeRow {
                depth,
                name,
                file: None,
            });
            put(rows, child, depth + 1);
        }
        let mut files = node.files.clone();
        files.sort();
        for (name, file) in files {
            rows.push(TreeRow {
                depth,
                name,
                file: Some(file),
            });
        }
    }
    let mut root = Node::default();
    for (index, file) in files.iter().enumerate() {
        let mut names: Vec<&str> = file.path.split('/').collect();
        let name = names.pop().unwrap_or_default();
        let mut node = &mut root;
        for directory in names {
            node = node.directories.entry(directory.to_owned()).or_default();
        }
        node.files.push((name.to_owned(), index));
    }
    let mut rows = Vec::new();
    put(&mut rows, &root, 0);
    rows
}

/// Where the focus is in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Log,
    Files,
}

pub struct LogView {
    source: Arc<dyn LogSource>,
    host: Rc<dyn ViewHost>,
    focus: FocusHandle,
    files_focus: FocusHandle,
    rows: Rows,
    /// A reading that replaces the shown rows once it has the anchor or ends.
    incoming: Option<Rows>,
    anchor: Option<Anchor>,
    problem: Option<Problem>,
    zone: Option<jiff::tz::TimeZone>,
    /// The reading that feeds the rows: dropping it stops the reader.
    reading: Option<Task<()>>,
    /// A look at the references after news of the repository.
    looking: Option<Task<()>>,
    _news: Task<()>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
    /// A commit to select once it is read: from an annotation of the editor.
    wanted: Option<ObjectId>,
    /// Nothing found for the commit wanted last: said in the status of the window.
    not_found: Option<String>,
    panel: Panel,
    _details: Option<Task<()>>,
    file: usize,
    files_scroll: UniformListScrollHandle,
    /// The branches at the left (UI-24).
    branches: gpui_kit::Entity<branches::BranchesPanel>,
    /// The measures: when the view was made, when the first rows came, when the last ones did.
    pub started: Instant,
    pub first_rows: Option<Duration>,
    pub all_rows: Option<Duration>,
}

impl LogView {
    pub fn new(
        source: Arc<dyn LogSource>,
        host: Rc<dyn ViewHost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let branches = {
            let (source, host, focus) = (source.clone(), host.clone(), focus.clone());
            gpui_kit::AppContext::new(cx, |cx| {
                branches::BranchesPanel::new(source, host, focus, window, cx)
            })
        };
        let state = source.state().clone();
        let seen = state.seen();
        let news = cx.spawn(async move |this, cx| {
            let mut seen = seen;
            loop {
                let generation = state.after(seen).await;
                let news = state.news(seen);
                seen = generation.max(news.generation);
                if this
                    .update(cx, |this, cx| this.take_news(news, cx))
                    .is_err()
                {
                    return;
                }
            }
        });
        // A commit asked for before the window was made.
        let wanted = source.state().news(0).select;
        let mut view = Self {
            source,
            host,
            focus,
            files_focus: cx.focus_handle().tab_stop(true),
            rows: Rows::default(),
            incoming: None,
            anchor: None,
            problem: None,
            zone: None,
            reading: None,
            looking: None,
            _news: news,
            selected: None,
            scroll: UniformListScrollHandle::new(),
            wanted: wanted.and_then(|id| ObjectId::from_hex(id.as_bytes()).ok()),
            not_found: None,
            panel: Panel::Empty,
            _details: None,
            file: 0,
            files_scroll: UniformListScrollHandle::new(),
            branches,
            started: Instant::now(),
            first_rows: None,
            all_rows: None,
        };
        view.read(false, cx);
        view
    }

    // What the tests and the measures look at.

    /// The tree of the branches at the left (UI-24).
    pub fn branches(&self) -> &gpui_kit::Entity<branches::BranchesPanel> {
        &self.branches
    }

    /// The rows shown.
    pub fn len(&self) -> usize {
        self.rows.commits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.commits.is_empty()
    }

    /// Whether something is read: the log, the references, the details of the selected commit.
    pub fn is_reading(&self) -> bool {
        self.reading.is_some() || self.looking.is_some() || matches!(self.panel, Panel::Loading(_))
    }

    /// What is read now, in words: for the messages of the tests that wait.
    pub fn busy(&self) -> Vec<&'static str> {
        let mut busy = Vec::new();
        if self.reading.is_some() {
            busy.push("the log");
        }
        if self.looking.is_some() {
            busy.push("the references");
        }
        if matches!(self.panel, Panel::Loading(_)) {
            busy.push("a commit");
        }
        busy
    }

    /// Every commit of the filter is shown.
    pub fn is_done(&self) -> bool {
        self.rows.done && self.incoming.is_none()
    }

    pub fn filter(&self) -> &Filter {
        &self.rows.filter
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_commit(&self) -> Option<ObjectId> {
        self.selected
            .and_then(|row| self.rows.commits.get(row))
            .map(|commit| commit.id)
    }

    /// A row as text: `<graph> <labels> subject — author`, the graph as the columns of the commit and of
    /// what passes it, `*` the commit; for the tests.
    pub fn row_text(&self, row: usize) -> String {
        let commit = &self.rows.commits[row];
        let graph = self.rows.graph.as_ref().map(|graph| {
            let node = graph.rows[row].column;
            let width = graph.width_of(row);
            let through: Vec<u16> = graph.through(row).map(|(column, _)| column).collect();
            let edges = graph.edges(row);
            (0..width)
                .map(|column| {
                    if column == node {
                        '*'
                    } else if through.contains(&column)
                        || edges.iter().any(|edge| {
                            edge.kind == EdgeKind::Into && edge.from == column && edge.to == column
                        })
                    {
                        '|'
                    } else if edges
                        .iter()
                        .any(|edge| edge.from == column || edge.to == column)
                    {
                        '/'
                    } else {
                        ' '
                    }
                })
                .collect::<String>()
        });
        let labels: Vec<String> = self
            .labels(&commit.id)
            .iter()
            .map(|label| format!("[{}]", label.name))
            .collect();
        let author = self
            .rows
            .authors
            .get(commit.author as usize)
            .map_or("", String::as_str);
        let mut text = graph.map_or(String::new(), |graph| format!("{} ", graph.trim_end()));
        if !labels.is_empty() {
            text.push_str(&labels.join(""));
            text.push(' ');
        }
        text.push_str(&format!("{} — {author}", commit.subject));
        text
    }

    /// The panel as text: the id, the author, the message, the files with their kinds; for the tests.
    pub fn panel_text(&self) -> String {
        match &self.panel {
            Panel::Empty => "empty".into(),
            Panel::Loading(id) => format!("loading {id}"),
            Panel::Failed(id, reason) => format!("{id} failed: {reason}"),
            Panel::Loaded(shown) => {
                let details = &shown.details;
                let files: Vec<String> = shown
                    .tree
                    .iter()
                    .map(|row| {
                        let kind = row.file.map(|file| match details.files[file].kind {
                            ChangeKind::Added => "A ",
                            ChangeKind::Modified => "M ",
                            ChangeKind::Deleted => "D ",
                            ChangeKind::Renamed => "R ",
                            ChangeKind::Copied => "C ",
                        });
                        format!(
                            "{}{}{}",
                            "  ".repeat(row.depth),
                            kind.unwrap_or(""),
                            row.name
                        )
                    })
                    .collect();
                format!(
                    "{} {} <{}>\n{}\n{}",
                    details.id,
                    details.author,
                    details.email,
                    details.message,
                    files.join("\n")
                )
            }
        }
    }

    /// The status of the window, as the user reads it.
    pub fn status(&self) -> SharedString {
        if let Some(problem) = &self.problem {
            return match problem {
                Problem::NoRepository => self.host.text("log.no-repository"),
                Problem::Failed(reason) => self
                    .host
                    .message(&Message::new("log.failed").with("reason", reason.as_str())),
            };
        }
        if let Some(id) = &self.not_found {
            return self
                .host
                .message(&Message::new("log.not-found").with("commit", id.as_str()));
        }
        let count = self.rows.commits.len().to_string();
        match self.is_done() {
            true => self
                .host
                .message(&Message::new("log.count").with("count", count)),
            false => self
                .host
                .message(&Message::new("log.loading").with("count", count)),
        }
    }

    // Reading.

    /// Reads the log of the filter the commands chose; `keep` keeps the shown rows until the new ones have
    /// the place of the user.
    fn read(&mut self, keep: bool, cx: &mut Context<Self>) {
        let filter = self.source.state().filter();
        let reading = self.source.read(&filter);
        self.anchor = None;
        let same_filter = filter == self.rows.filter;
        if keep && same_filter && !self.rows.commits.is_empty() {
            self.anchor = Some(Anchor {
                selected: self.selected_commit(),
                top: self.top(),
            });
            self.incoming = Some(Rows::new(filter));
        } else {
            // Another filter: the selected commit stays selected if the new list has it.
            let selected = self.selected_commit();
            self.incoming = None;
            self.rows = Rows::new(filter);
            self.selected = None;
            self.anchor = Some(Anchor {
                selected,
                top: None,
            });
        }
        self.problem = None;
        self.reading = Some(cx.spawn(async move |this, cx| {
            while let Some(fed) = reading.next().await {
                if this.update(cx, |this, cx| this.take(fed, cx)).is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                // A reading that ended without a start: the repository was not looked for yet; the news of
                // the plugin come when it is.
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn take(&mut self, fed: Fed, cx: &mut Context<Self>) {
        let rows = self.incoming.as_mut().unwrap_or(&mut self.rows);
        match fed {
            Fed::Start { refs, tips, zone } => {
                rows.refs = refs;
                rows.tips = tips;
                self.zone = Some(zone);
            }
            Fed::Part(part) => {
                rows.append(part);
                if self.first_rows.is_none() {
                    self.first_rows = Some(self.started.elapsed());
                }
            }
            Fed::Done { .. } => {
                rows.done = true;
                if self.all_rows.is_none() {
                    self.all_rows = Some(self.started.elapsed());
                }
            }
            Fed::NoRepository => {
                self.incoming = None;
                self.rows = Rows::default();
                self.selected = None;
                self.problem = Some(Problem::NoRepository);
                self.panel = Panel::Empty;
            }
            Fed::Failed(reason) => {
                self.incoming = None;
                self.problem = Some(Problem::Failed(reason));
            }
        }
        self.swap_if_ready(cx);
        self.restore_selection(cx);
        self.select_wanted(cx);
        cx.notify();
    }

    /// The incoming rows replace the shown ones once they have the anchor, or every commit.
    fn swap_if_ready(&mut self, cx: &mut Context<Self>) {
        let Some(incoming) = &self.incoming else {
            return;
        };
        let anchor = self.anchor;
        let has = |id: Option<ObjectId>| id.is_none_or(|id| incoming.find(&id).is_some());
        let ready = incoming.done
            || anchor
                .is_none_or(|anchor| has(anchor.selected) && has(anchor.top.map(|(id, _)| id)));
        if !ready {
            return;
        }
        let Some(incoming) = self.incoming.take() else {
            return;
        };
        self.rows = incoming;
        self.selected = None;
        if let Some(Anchor {
            top: Some((id, within)),
            ..
        }) = anchor
            && let Some(row) = self.rows.find(&id)
        {
            let offset = -(ROW_HEIGHT * row as f32 + within);
            let state = self.scroll.0.borrow_mut();
            let x = state.base_handle.offset().x;
            state.base_handle.set_offset(Point::new(x, offset));
        }
        cx.notify();
    }

    /// After a reading replaced the rows: the commit that was selected, once it is read, or the first row.
    fn restore_selection(&mut self, cx: &mut Context<Self>) {
        if self.incoming.is_some() || self.rows.commits.is_empty() {
            return;
        }
        if let Some(id) = self.anchor.and_then(|anchor| anchor.selected) {
            if let Some(row) = self.rows.find(&id) {
                self.anchor = None;
                self.select_row(row, None, cx);
                return;
            }
            if self.rows.done {
                self.anchor = None;
            }
        }
        if self.selected.is_none() {
            self.select_row(0, None, cx);
        }
    }

    /// The user moves the selection: what the view meant to select itself is forgotten.
    fn choose_row(&mut self, row: usize, strategy: ScrollStrategy, cx: &mut Context<Self>) {
        self.anchor = None;
        self.wanted = None;
        self.select_row(row, Some(strategy), cx);
    }

    /// The commit an annotation asked for, once it is read; every branch and author when the filter does not
    /// have it.
    fn select_wanted(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.wanted else {
            return;
        };
        if self.incoming.is_some() {
            return;
        }
        if let Some(row) = self.rows.find(&id) {
            self.wanted = None;
            self.not_found = None;
            self.anchor = None;
            self.select_row(row, Some(ScrollStrategy::Center), cx);
            return;
        }
        if !self.rows.done {
            return;
        }
        let state = self.source.state();
        if self.rows.filter != Filter::default() {
            state.set_branch(None);
            state.set_author(None);
            return;
        }
        self.wanted = None;
        self.not_found = Some(id.to_hex_with_len(8).to_string());
    }

    fn take_news(&mut self, news: News, cx: &mut Context<Self>) {
        if let Some(id) = news.select {
            match ObjectId::from_hex(id.as_bytes()) {
                Ok(id) => {
                    self.wanted = Some(id);
                    self.not_found = None;
                }
                Err(_) => self.not_found = Some(id),
            }
        }
        if news.reload {
            self.read(true, cx);
        } else if news.repository {
            self.look_at_the_references(cx);
        }
        self.select_wanted(cx);
        cx.notify();
    }

    /// After a change of the repository: the log is read again when it starts elsewhere now; when only the
    /// labels moved, they are taken without reading it again.
    fn look_at_the_references(&mut self, cx: &mut Context<Self>) {
        let refs = self.source.refs();
        self.looking = Some(cx.spawn(async move |this, cx| {
            let refs = refs.await;
            let _ = this.update(cx, |this, cx| {
                this.looking = None;
                let started = !this.rows.tips.is_empty() || this.rows.done;
                match refs {
                    Some(refs)
                        if started
                            && this.problem.is_none()
                            && refs.tips(this.rows.filter.branch.as_deref()) == this.rows.tips =>
                    {
                        if *refs != *this.rows.refs {
                            this.rows.refs = refs;
                        }
                    }
                    _ => this.read(true, cx),
                }
                cx.notify();
            });
        }));
    }

    // The selection and the panel.

    fn top(&self) -> Option<(ObjectId, Pixels)> {
        let offset = -self.scroll.0.borrow().base_handle.offset().y;
        let offset = offset.max(px(0.));
        let row = (offset / ROW_HEIGHT).floor() as usize;
        let commit = self.rows.commits.get(row)?;
        Some((commit.id, offset - ROW_HEIGHT * row as f32))
    }

    fn select_row(&mut self, row: usize, strategy: Option<ScrollStrategy>, cx: &mut Context<Self>) {
        let count = self.rows.commits.len();
        if count == 0 {
            return;
        }
        let row = row.min(count - 1);
        if let Some(strategy) = strategy {
            self.scroll.scroll_to_item(row, strategy);
        }
        if self.selected == Some(row) {
            return;
        }
        self.selected = Some(row);
        let id = self.rows.commits[row].id;
        if matches!(&self.panel, Panel::Loaded(shown) if shown.details.id == id) {
            return;
        }
        self.panel = Panel::Loading(id);
        self.file = 0;
        let details = self.source.details(id);
        self._details = Some(cx.spawn(async move |this, cx| {
            let details = details.await;
            let _ = this.update(cx, |this, cx| {
                if this.selected_commit() != Some(id) {
                    return;
                }
                this.panel = match details {
                    Ok(details) => {
                        let tree = tree_of(&details.files);
                        // The first file, not the directory above it.
                        this.file = tree.iter().position(|row| row.file.is_some()).unwrap_or(0);
                        Panel::Loaded(Box::new(Shown { details, tree }))
                    }
                    Err(reason) => Panel::Failed(id, reason),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn move_by(&mut self, delta: isize, cx: &mut Context<Self>) {
        let row = self.selected.unwrap_or(0).saturating_add_signed(delta);
        self.choose_row(row, ScrollStrategy::Nearest, cx);
    }

    /// Puts a row at the top of the list, as a scroll does: for the measures.
    pub fn scroll_to_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.scroll.scroll_to_item(row, ScrollStrategy::Top);
        cx.notify();
    }

    fn page(&self) -> usize {
        let rows = self.scroll.0.borrow().base_handle.bounds().size.height / ROW_HEIGHT;
        match rows.floor() as usize {
            0 => PAGE,
            rows => rows.saturating_sub(1).max(1),
        }
    }

    fn file_rows(&self) -> &[TreeRow] {
        match &self.panel {
            Panel::Loaded(shown) => &shown.tree,
            _ => &[],
        }
    }

    /// Moves in the files; directories are skipped.
    pub fn move_file(&mut self, delta: isize, cx: &mut Context<Self>) {
        let rows = self.file_rows();
        if rows.is_empty() {
            return;
        }
        let mut row = self.file.min(rows.len() - 1);
        let step = delta.signum();
        let mut left = delta.unsigned_abs();
        while left > 0 {
            let next = row.saturating_add_signed(step).min(rows.len() - 1);
            if next == row {
                break;
            }
            row = next;
            if rows[row].file.is_some() {
                left -= 1;
            }
        }
        if rows[row].file.is_none() {
            // Only directories that way: the first file the other way.
            let after = rows.iter().skip(row).position(|row| row.file.is_some());
            row = after.map_or(self.file, |after| row + after);
        }
        self.file = row;
        self.files_scroll
            .scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Enter on a file: its difference against the first parent of the commit.
    pub fn open_file(&mut self) {
        let Panel::Loaded(shown) = &self.panel else {
            return;
        };
        let Some(file) = shown.tree.get(self.file).and_then(|row| row.file) else {
            return;
        };
        self.source
            .open_diff(shown.details.id, &shown.details.files[file]);
    }

    /// Moves the focus between the log and the files of the commit.
    pub fn focus_place(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        match place {
            Place::Log => window.focus(&self.focus, cx),
            Place::Files => {
                if !self.file_rows().is_empty() {
                    if self
                        .file_rows()
                        .get(self.file)
                        .is_none_or(|row| row.file.is_none())
                    {
                        self.file = 0;
                        self.move_file(1, cx);
                        self.move_file(-1, cx);
                    }
                    window.focus(&self.files_focus, cx);
                }
            }
        }
        cx.notify();
    }

    pub fn place(&self, window: &Window) -> Option<Place> {
        if self.focus.is_focused(window) {
            Some(Place::Log)
        } else if self.files_focus.is_focused(window) {
            Some(Place::Files)
        } else {
            None
        }
    }

    fn copy_id(&self, cx: &mut App) {
        if let Panel::Loaded(shown) = &self.panel {
            cx.write_to_clipboard(ClipboardItem::new_string(shown.details.id.to_string()));
        }
    }

    // Drawing.

    fn labels(&self, id: &ObjectId) -> &[Label] {
        self.rows.refs.labels.get(id).map_or(&[], Vec::as_slice)
    }

    fn date(&mut self, row: usize) -> SharedString {
        if let Some(Some(date)) = self.rows.dates.get(row) {
            return date.clone();
        }
        let date = write_date(
            self.rows.commits[row].time,
            self.zone.as_ref(),
            &*self.host,
            true,
        );
        if let Some(slot) = self.rows.dates.get_mut(row) {
            *slot = Some(date.clone());
        }
        date
    }

    fn render_row(&mut self, row: usize, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let commit = self.rows.commits.get(row)?.clone();
        let date = self.date(row);
        let theme = cx.theme();
        let roles = ThemeRoles::global(cx);
        let selected = self.selected == Some(row);
        let graph_cell = self.rows.graph.as_ref().map(|graph| {
            let edges: Vec<_> = graph.edges(row).to_vec();
            let through: Vec<_> = graph.through(row).collect();
            let node = graph.rows[row];
            let width = graph.width_of(row).min(MAX_COLUMNS);
            let colors = roles.graph;
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    paint_row(
                        bounds,
                        node.column,
                        node.color,
                        &edges,
                        &through,
                        &colors,
                        window,
                    );
                },
            )
            .w(COLUMN * f32::from(width) + px(4.))
            .h_full()
            .flex_none()
        });
        let labels = self.labels(&commit.id).iter().map(|label| {
            let color = match label.kind {
                LabelKind::Current | LabelKind::Head => theme.primary,
                LabelKind::Local => theme.success,
                LabelKind::Remote => theme.muted_foreground,
                LabelKind::Tag => theme.warning,
            };
            div()
                .flex_none()
                .px_1()
                .mr_1()
                .rounded_sm()
                .border_1()
                .border_color(color)
                .text_color(color)
                .text_xs()
                .when(label.kind == LabelKind::Current, |label| {
                    label.font_weight(gpui_kit::FontWeight::BOLD)
                })
                .child(SharedString::from(label.name.clone()))
        });
        let labels: Vec<_> = labels.collect();
        let author = self
            .rows
            .authors
            .get(commit.author as usize)
            .cloned()
            .unwrap_or_default();
        let spoken = self.host.message(
            &Message::new("log.row")
                .with("subject", commit.subject.to_string())
                .with("author", author.clone())
                .with("date", date.to_string()),
        );
        Some(
            h_flex()
                .id(row)
                .h(ROW_HEIGHT)
                .w_full()
                .pr_2()
                .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                .role(Role::ListItem)
                .aria_label(spoken)
                .aria_selected(selected)
                .when(selected, |row| row.bg(theme.list_active))
                .when(!selected, |row| {
                    let hover = theme.list_hover;
                    row.hover(move |row| row.bg(hover))
                })
                .children(graph_cell)
                .children(labels)
                .child(
                    div()
                        .ml_1()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(commit.subject.to_string())),
                )
                .child(
                    div()
                        .w(px(150.))
                        .flex_none()
                        .truncate()
                        .text_color(theme.muted_foreground)
                        .child(SharedString::from(author)),
                )
                .child(
                    div()
                        .w(px(130.))
                        .flex_none()
                        .whitespace_nowrap()
                        .text_color(theme.muted_foreground)
                        .child(date),
                )
                .on_click(guarded_listener(
                    cx,
                    "views/log.rs listener",
                    move |this, event: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        this.choose_row(row, ScrollStrategy::Nearest, cx);
                        if event.click_count() == 2 {
                            this.focus_place(Place::Files, window, cx);
                        }
                    },
                ))
                .into_any_element(),
        )
    }

    fn render_file(&mut self, row: usize, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let Panel::Loaded(shown) = &self.panel else {
            return None;
        };
        let tree_row = shown.tree.get(row)?;
        let theme = cx.theme();
        let roles = ThemeRoles::global(cx);
        let selected = self.file == row;
        let file = tree_row.file.map(|file| &shown.details.files[file]);
        let (color, kind) = match file.map(|file| file.kind) {
            Some(ChangeKind::Added) => (roles.vcs.added, "log.change.added"),
            Some(ChangeKind::Modified) => (roles.vcs.modified, "log.change.modified"),
            Some(ChangeKind::Deleted) => (roles.vcs.deleted, "log.change.deleted"),
            Some(ChangeKind::Renamed) => (roles.vcs.renamed, "log.change.renamed"),
            Some(ChangeKind::Copied) => (roles.vcs.added, "log.change.copied"),
            None => (theme.muted_foreground, "log.change.directory"),
        };
        let spoken = self
            .host
            .message(&Message::new(kind).with("name", tree_row.name.as_str()));
        let renamed = file.and_then(|file| file.old_path.as_ref()).map(|old| {
            self.host
                .message(&Message::new("log.renamed-from").with("path", old.as_str()))
        });
        Some(
            h_flex()
                .id(("file", row))
                .h(FILE_HEIGHT)
                .w_full()
                .pl(px(8.) + px(14.) * tree_row.depth as f32)
                .gap_1()
                .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                .role(match tree_row.file {
                    Some(_) => Role::TreeItem,
                    None => Role::Group,
                })
                .aria_label(spoken)
                .aria_selected(selected)
                .when(selected, |row| row.bg(theme.list_active))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(color)
                        .child(SharedString::from(tree_row.name.clone())),
                )
                .children(renamed.map(|renamed| {
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(renamed)
                }))
                .on_click(guarded_listener(
                    cx,
                    "views/log.rs listener",
                    move |this, event: &ClickEvent, window, cx| {
                        window.focus(&this.files_focus, cx);
                        this.file = row;
                        cx.notify();
                        if event.click_count() == 2 {
                            this.open_file();
                        }
                    },
                ))
                .into_any_element(),
        )
    }

    fn render_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let host = self.host.clone();
        let body = match &self.panel {
            Panel::Empty => div()
                .p_2()
                .text_color(theme.muted_foreground)
                .child(host.text("log.no-selection"))
                .into_any_element(),
            Panel::Loading(_) => div()
                .p_2()
                .text_color(theme.muted_foreground)
                .child(host.text("log.loading-commit"))
                .into_any_element(),
            Panel::Failed(_, reason) => {
                div()
                    .id("commit-failed")
                    .p_2()
                    .role(Role::Alert)
                    .child(host.message(
                        &Message::new("log.commit-failed").with("reason", reason.as_str()),
                    ))
                    .into_any_element()
            }
            Panel::Loaded(shown) => {
                let details = &shown.details;
                let count = shown.details.files.len();
                let date = write_date(details.time, self.zone.as_ref(), &*host, false);
                let author = host.message(
                    &Message::new("log.author")
                        .with("author", details.author.as_str())
                        .with("email", details.email.as_str())
                        .with("date", date.to_string()),
                );
                let committer = details.committer.as_ref().map(|committer| {
                    host.message(
                        &Message::new("log.committer").with("committer", committer.as_str()),
                    )
                });
                let parents = (details.parents.len() > 1).then(|| {
                    host.message(
                        &Message::new("log.merge").with("count", details.parents.len().to_string()),
                    )
                });
                // Below the files, as the reference has it: the files are what the user goes through.
                let header = v_flex()
                    .id("commit-header")
                    .flex_none()
                    .max_h(gpui_kit::relative(0.45))
                    .overflow_y_scroll()
                    .border_t_1()
                    .border_color(theme.border)
                    .p_2()
                    .gap_1()
                    .child(
                        div()
                            .whitespace_normal()
                            .child(SharedString::from(details.message.clone())),
                    )
                    .child(
                        div()
                            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                            .text_color(theme.muted_foreground)
                            .child(author),
                    )
                    .children(committer.map(|text| {
                        div()
                            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                            .text_color(theme.muted_foreground)
                            .child(text)
                    }))
                    .children(parents.map(|text| {
                        div()
                            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                            .text_color(theme.muted_foreground)
                            .child(text)
                    }))
                    .child(
                        h_flex()
                            .gap_2()
                            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(theme.muted_foreground)
                                    .child(SharedString::from(details.id.to_string())),
                            )
                            .child(
                                Button::new("copy-id")
                                    .label(host.text("log.copy-id"))
                                    .ghost()
                                    .xsmall()
                                    .on_click(guarded_listener(
                                        cx,
                                        "views/log.rs listener",
                                        |this, _: &ClickEvent, _, cx| {
                                            this.copy_id(cx);
                                        },
                                    )),
                            ),
                    );
                let files = cx.processor(|this, rows: Range<usize>, _, cx| {
                    rows.filter_map(|row| this.render_file(row, cx))
                        .collect::<Vec<_>>()
                });
                let rows = shown.tree.len();
                v_flex()
                    .size_full()
                    .child(
                        div()
                            .px_2()
                            .h(px(24.))
                            .flex_none()
                            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                            .text_color(theme.muted_foreground)
                            .child(host.message(
                                &Message::new("log.files").with("count", count.to_string()),
                            )),
                    )
                    .child(
                        div()
                            .id("commit-files")
                            .flex_1()
                            .min_h(FILE_HEIGHT * 2.)
                            .track_focus(&self.files_focus)
                            .role(Role::Tree)
                            .aria_label(host.text("log.files-label"))
                            .on_action(guarded_listener(
                                cx,
                                "views/log.rs listener",
                                |this, _: &SelectUp, _, cx| this.move_file(-1, cx),
                            ))
                            .on_action(guarded_listener(
                                cx,
                                "views/log.rs listener",
                                |this, _: &SelectDown, _, cx| this.move_file(1, cx),
                            ))
                            .on_action(guarded_listener(
                                cx,
                                "views/log.rs listener",
                                |this, _: &SelectPageUp, _, cx| {
                                    this.move_file(-(PAGE as isize), cx);
                                },
                            ))
                            .on_action(guarded_listener(
                                cx,
                                "views/log.rs listener",
                                |this, _: &SelectPageDown, _, cx| {
                                    this.move_file(PAGE as isize, cx);
                                },
                            ))
                            .on_action(guarded_listener(
                                cx,
                                "views/log.rs listener",
                                |this, _: &SelectFirst, _, cx| {
                                    this.move_file(-(isize::MAX / 2), cx);
                                },
                            ))
                            .on_action(guarded_listener(
                                cx,
                                "views/log.rs listener",
                                |this, _: &SelectLast, _, cx| {
                                    this.move_file(isize::MAX / 2, cx);
                                },
                            ))
                            .on_action(guarded_listener(
                                cx,
                                "views/log.rs listener",
                                |this, _: &SelectLeft, window, cx| {
                                    this.focus_place(Place::Log, window, cx);
                                },
                            ))
                            .on_action(guarded_listener(
                                cx,
                                "views/log.rs listener",
                                |this, _: &Confirm, _, _| this.open_file(),
                            ))
                            .child(
                                uniform_list("commit-file-rows", rows, files)
                                    .track_scroll(&self.files_scroll)
                                    .size_full(),
                            )
                            .vertical_scrollbar(&self.files_scroll),
                    )
                    .child(header)
                    .into_any_element()
            }
        };
        v_flex()
            .id("commit-panel")
            .w(PANEL_WIDTH)
            .flex_none()
            .h_full()
            .border_l_1()
            .border_color(theme.border)
            .role(Role::Group)
            .aria_label(self.host.text("log.panel-label"))
            .child(body)
    }
}

/// The date as the resources of the plugin write it, in the time zone of the user; the time too in the
/// list.
fn write_date(
    seconds: i64,
    zone: Option<&jiff::tz::TimeZone>,
    host: &dyn ViewHost,
    short: bool,
) -> SharedString {
    let Some(zone) = zone else {
        return SharedString::default();
    };
    let Ok(timestamp) = jiff::Timestamp::from_second(seconds) else {
        return SharedString::default();
    };
    let zoned = timestamp.to_zoned_datetime(zone.clone());
    let two = |value: i8| format!("{value:02}");
    let key = match short {
        true => "log.date",
        false => "log.date-long",
    };
    host.message(
        &Message::new(key)
            .with("year", zoned.year().to_string())
            .with("month", two(zoned.month()))
            .with("day", two(zoned.day()))
            .with("hour", two(zoned.hour()))
            .with("minute", two(zoned.minute())),
    )
}

impl Focusable for LogView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for LogView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let host = self.host.clone();
        let count = self.rows.commits.len();
        let filter = self.rows.filter.clone();
        let branch = match &filter.branch {
            None => host.text("log.filter.branch-all"),
            Some(branch) => host.message(
                &Message::new("log.filter.branch")
                    .with("name", crate::branch_tree::shown_filter(branch)),
            ),
        };
        let author = match &filter.author {
            None => host.text("log.filter.author-all"),
            Some(author) => {
                host.message(&Message::new("log.filter.author").with("name", author.as_str()))
            }
        };
        let source = self.source.clone();
        let other = self.source.clone();
        let toolbar = h_flex()
            .h(px(30.))
            .px_2()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
            .child(
                Button::new("log-branch")
                    .label(branch)
                    .ghost()
                    .small()
                    .on_click(guarded(
                        "views/log.rs on_click",
                        move |_: &ClickEvent, _, _| source.choose(Choice::Branch),
                    )),
            )
            .child(
                Button::new("log-author")
                    .label(author)
                    .ghost()
                    .small()
                    .on_click(guarded(
                        "views/log.rs on_click",
                        move |_: &ClickEvent, _, _| other.choose(Choice::Author),
                    )),
            )
            .child(
                div()
                    .id("log-status")
                    .text_color(theme.muted_foreground)
                    .role(Role::Status)
                    .aria_label(self.status())
                    .child(self.status()),
            );
        let rows = cx.processor(|this, rows: Range<usize>, _, cx| {
            rows.filter_map(|row| this.render_row(row, cx))
                .collect::<Vec<_>>()
        });
        let list = div()
            .id("log-list")
            .flex_1()
            .min_w_0()
            .h_full()
            .track_focus(&self.focus)
            .role(Role::List)
            .aria_label(host.text("log.list-label"))
            .on_action(guarded_listener(
                cx,
                "views/log.rs listener",
                |this, _: &SelectUp, _, cx| this.move_by(-1, cx),
            ))
            .on_action(guarded_listener(
                cx,
                "views/log.rs listener",
                |this, _: &SelectDown, _, cx| this.move_by(1, cx),
            ))
            .on_action(guarded_listener(
                cx,
                "views/log.rs listener",
                |this, _: &SelectPageUp, _, cx| {
                    let page = this.page() as isize;
                    this.move_by(-page, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/log.rs listener",
                |this, _: &SelectPageDown, _, cx| {
                    let page = this.page() as isize;
                    this.move_by(page, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/log.rs listener",
                |this, _: &SelectFirst, _, cx| {
                    this.choose_row(0, ScrollStrategy::Top, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/log.rs listener",
                |this, _: &SelectLast, _, cx| {
                    this.choose_row(usize::MAX, ScrollStrategy::Bottom, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/log.rs listener",
                |this, _: &SelectRight, window, cx| {
                    this.focus_place(Place::Files, window, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/log.rs listener",
                |this, _: &Confirm, window, cx| {
                    this.focus_place(Place::Files, window, cx);
                },
            ))
            .map(|list| match &self.problem {
                Some(_) => list.child(
                    div()
                        .id("log-problem")
                        .p_2()
                        .role(Role::Alert)
                        .aria_label(self.status())
                        .child(self.status()),
                ),
                None if count == 0 && self.is_done() => {
                    list.child(div().p_2().child(host.text("log.empty")))
                }
                None => list
                    .child(
                        uniform_list("log-rows", count, rows)
                            .track_scroll(&self.scroll)
                            .size_full(),
                    )
                    .vertical_scrollbar(&self.scroll),
            });
        let branches = self.branches.clone();
        let panel = self.render_panel(cx);
        v_flex()
            .id("git-log")
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(toolbar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(branches)
                    .child(list)
                    .child(panel),
            )
    }
}

/// Paints the graph of one row: the lanes through it, the lines into and out of its commit, the commit. What is
/// right of [`MAX_COLUMNS`] is cut; a commit there is drawn at the edge.
fn paint_row(
    bounds: Bounds<Pixels>,
    column: u16,
    color: u16,
    edges: &[crate::log::graph::Edge],
    through: &[(u16, u16)],
    colors: &[Hsla; 8],
    window: &mut Window,
) {
    let x = |column: u16| bounds.left() + COLUMN * f32::from(column) + COLUMN / 2. + px(2.);
    let (top, bottom) = (bounds.top(), bounds.bottom());
    let middle = top + (bottom - top) / 2.;
    let width = px(1.5);
    let max = MAX_COLUMNS;
    let color_of = |color: u16| colors[usize::from(color) % colors.len()];
    let line = |from: Point<Pixels>, to: Point<Pixels>, color: Hsla, window: &mut Window| {
        if from.x == to.x {
            let rect = Bounds::new(
                point(from.x - width / 2., from.y),
                size(width, to.y - from.y),
            );
            window.paint_quad(fill(rect, color));
            return;
        }
        let mut path = PathBuilder::stroke(width);
        path.move_to(from);
        path.line_to(to);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    for &(lane, lane_color) in through {
        if lane < max {
            line(
                point(x(lane), top),
                point(x(lane), bottom),
                color_of(lane_color),
                window,
            );
        }
    }
    for edge in edges {
        if edge.from >= max || edge.to >= max {
            continue;
        }
        let (from, to) = match edge.kind {
            EdgeKind::Into => (point(x(edge.from), top), point(x(edge.to), middle)),
            EdgeKind::Out => (point(x(edge.from), middle), point(x(edge.to), bottom)),
        };
        line(from, to, color_of(edge.color), window);
    }
    let radius = px(3.5);
    let center = point(x(column.min(max - 1)), middle);
    let dot = Bounds::new(
        point(center.x - radius, center.y - radius),
        size(radius * 2., radius * 2.),
    );
    window.paint_quad(fill(dot, color_of(color)).corner_radii(radius));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> ChangedFile {
        ChangedFile {
            kind: ChangeKind::Modified,
            path: path.into(),
            old_path: None,
        }
    }

    /// GIT-6: the files of a commit as a tree: a directory with one directory and no file in it is one row
    /// with it, the directories before the files.
    #[test]
    fn git6_the_files_of_a_commit_are_a_tree() {
        let files = [
            file("src/views/log.rs"),
            file("README.md"),
            file("src/lib.rs"),
            file("src/views/mod.rs"),
            file("docs/a/b/c.md"),
        ];
        let rows: Vec<String> = tree_of(&files)
            .iter()
            .map(|row| {
                let mark = if row.file.is_some() { "" } else { "/" };
                format!("{}{}{mark}", "  ".repeat(row.depth), row.name)
            })
            .collect();
        assert_eq!(
            rows,
            [
                "docs/a/b/",
                "  c.md",
                "src/",
                "  views/",
                "    log.rs",
                "    mod.rs",
                "  lib.rs",
                "README.md",
            ]
        );
        // A later sibling splits a directory that was alone.
        let files = [file("a/b/y.rs"), file("a/c/z.rs")];
        let rows: Vec<String> = tree_of(&files)
            .iter()
            .map(|row| format!("{}{}", "  ".repeat(row.depth), row.name))
            .collect();
        assert_eq!(rows, ["a", "  b", "    y.rs", "  c", "    z.rs"]);
    }
}
