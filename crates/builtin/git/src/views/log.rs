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
//!
//! Above the log (UI-26, docs/decisions/0151) is the bar of the filters of the reference: the field "Text or hash"
//! with its buttons `.*` and `Cc`, the filters Branch, User, Date and Paths — a list of the core each, a "×" while one
//! is chosen —, Refresh and the count. What is typed is the filter at once: the plugin reads the log again in the
//! background and the rows come as they are found; typing never waits for it. The rows have the subject, then the
//! labels of the references, which are cut before the subject is; a merge is muted; the dates of today and yesterday
//! are words. The panel of the commit has a bar (Show Diff, Expand All, Collapse All) and the files by folders with
//! their counts; the right button on a file opens Show Diff, Jump to Source and Copy Path. Every button and item is a
//! command of the registry (UI-4), run with the focus in the log.

use std::{
    collections::HashSet,
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    App, AppContext as _, Bounds, ClickEvent, ClipboardItem, Context, Entity, FocusHandle,
    Focusable, Hsla, InteractiveElement as _, IntoElement, KeyContext, MouseButton, MouseUpEvent,
    ParentElement as _, PathBuilder, Pixels, Point, Render, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TestSupportExt as _,
    UniformListScrollHandle, Window, anchored,
    base::actions::{
        Confirm, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectPageDown, SelectPageUp,
        SelectRight, SelectUp,
    },
    canvas,
    component::{
        ActiveTheme as _, Disableable as _, IconName, Sizable as _,
        button::{Button, ButtonVariants as _, Toggle},
        h_flex,
        input::{Input, InputEvent, InputState, MoveDown},
        menu::PopupMenu,
        scroll::ScrollableElement as _,
        v_flex,
    },
    deferred, div, fill, point,
    prelude::FluentBuilder as _,
    px, size, uniform_list,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
};
use webcyclone_view_api::{
    ThemeRoles, ViewHost,
    elements::{self, MenuLine},
    guarded, guarded_listener, guarded_subscribe,
};

use crate::log::{
    ChangeKind, ChangedFile, Commit, DateFilter, Details, Fed, Filter, Label, LabelKind, LogSource,
    News, ObjectId, Part, References,
    commands::{
        BRANCH_CHOSEN, CHOOSE_BRANCH, CHOOSE_DATE, CHOOSE_PATHS, CHOOSE_USER, COLLAPSE_ALL,
        COPY_PATH, COPY_REVISION, DATE_CHOSEN, EXPAND_ALL, FILE_SELECTED, FILES_KEY,
        JUMP_TO_SOURCE, KEY, PATHS_CHOSEN, REFRESH, RESET_BRANCH, RESET_DATE, RESET_PATHS,
        RESET_USER, SHOW_DIFF, TOGGLE_MATCH_CASE, TOGGLE_REGEX, USER_CHOSEN,
    },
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
/// The bar of the filters (UI-26), and the row of the field of the branches at its left, which is as high.
pub const BAR_HEIGHT: Pixels = px(32.);
const SEARCH_WIDTH: Pixels = px(240.);
/// The width of an indent of the files of a commit and of the icons of its rows.
const FILE_INDENT: Pixels = px(14.);
const FILE_ICON: Pixels = px(14.);

/// Element ids for the tests and the pictures (UI-26).
pub const SEARCH_ID: &str = "log-search";
pub const REGEX_ID: &str = "log-regex";
pub const MATCH_CASE_ID: &str = "log-match-case";
pub const BRANCH_ID: &str = "log-branch";
pub const USER_ID: &str = "log-author";
pub const DATE_ID: &str = "log-date";
pub const PATHS_ID: &str = "log-paths";
pub const REFRESH_ID: &str = "log-refresh";
pub const FILES_ID: &str = "commit-files";
pub const PANEL_BAR_ID: &str = "commit-bar";

/// The id of the "×" of a filter button.
pub fn reset_id(filter: &str) -> SharedString {
    SharedString::from(format!("{filter}-reset"))
}

/// The id of a button of the bar of the panel of the commit, by its command.
pub fn panel_button_id(command: &str) -> SharedString {
    SharedString::from(format!("commit-bar:{command}"))
}

/// The id of a row of the log.
pub fn log_row_id(row: usize) -> SharedString {
    SharedString::from(format!("log-row:{row}"))
}

/// The id of a row of the files of the commit, by its place among the rows in sight.
pub fn file_row_id(row: usize) -> SharedString {
    SharedString::from(format!("commit-file:{row}"))
}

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
    /// The query of the field "Text or hash" is not a regular expression (UI-26).
    WrongPattern(String),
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
    /// The rows in sight, by their index in `tree`: what is in a folder that is closed is not.
    visible: Vec<usize>,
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

    /// The rows in sight again after a folder was opened or closed.
    fn show(&mut self, collapsed: &HashSet<String>) {
        self.visible = visible_rows(&self.tree, collapsed);
    }
}

/// A row of the tree of the changed files (decision 50 of docs/plans/stage-6b.md): the root, a folder (several names
/// joined when each has one folder and no file in it, as `src/components`) or a file, with how deep it is.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeRow {
    depth: usize,
    name: String,
    /// The file of the row; none for a folder.
    file: Option<usize>,
    /// A folder: its path from the root of the repository (empty for the root) and how many files are in it, deep.
    folder: Option<(String, usize)>,
}

/// The rows of the tree of `files`: the root with every file, then in each folder its folders first, then its files,
/// each by name; a folder that has one folder and no file in it is one row with it (`docs/a/b`).
fn tree_of(files: &[ChangedFile]) -> Vec<TreeRow> {
    #[derive(Default)]
    struct Node {
        directories: std::collections::BTreeMap<String, Node>,
        files: Vec<(String, usize)>,
    }
    fn count(node: &Node) -> usize {
        node.files.len() + node.directories.values().map(count).sum::<usize>()
    }
    fn put(rows: &mut Vec<TreeRow>, node: &Node, path: &str, depth: usize) {
        for (name, child) in &node.directories {
            let (mut name, mut child) = (name.clone(), child);
            while child.files.is_empty() && child.directories.len() == 1 {
                let Some((next, inner)) = child.directories.iter().next() else {
                    break;
                };
                name = format!("{name}/{next}");
                child = inner;
            }
            let full = match path.is_empty() {
                true => name.clone(),
                false => format!("{path}/{name}"),
            };
            rows.push(TreeRow {
                depth,
                name,
                file: None,
                folder: Some((full.clone(), count(child))),
            });
            put(rows, child, &full, depth + 1);
        }
        let mut files = node.files.clone();
        files.sort();
        for (name, file) in files {
            rows.push(TreeRow {
                depth,
                name,
                file: Some(file),
                folder: None,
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
    let mut rows = vec![TreeRow {
        depth: 0,
        name: String::new(),
        file: None,
        folder: Some((String::new(), files.len())),
    }];
    put(&mut rows, &root, "", 1);
    rows
}

/// The rows of `tree` in sight: the ones of no closed folder.
fn visible_rows(tree: &[TreeRow], collapsed: &HashSet<String>) -> Vec<usize> {
    let mut visible = Vec::with_capacity(tree.len());
    // The depth of the closed folder the rows are in, while they are deeper.
    let mut inside: Option<usize> = None;
    for (index, row) in tree.iter().enumerate() {
        if let Some(depth) = inside {
            if row.depth > depth {
                continue;
            }
            inside = None;
        }
        visible.push(index);
        if let Some((path, _)) = &row.folder
            && collapsed.contains(path)
        {
            inside = Some(row.depth);
        }
    }
    visible
}

/// Where the focus is in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Log,
    Files,
}

/// The open menu of the right button on a file of the commit.
struct OpenMenu {
    menu: Entity<PopupMenu>,
    position: Point<Pixels>,
    lines: Vec<MenuLine>,
    _dismissed: Subscription,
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
    /// The selected row of the files, by its place among the rows in sight.
    file: usize,
    files_scroll: UniformListScrollHandle,
    /// The folders of the files of the commit that are closed, by their paths; empty for every new commit.
    collapsed: HashSet<String>,
    /// The menu of the right button on a file.
    menu: Option<OpenMenu>,
    /// The branches at the left (UI-24).
    branches: gpui_kit::Entity<branches::BranchesPanel>,
    /// The field "Text or hash" (UI-26).
    search: Entity<InputState>,
    _typing: Subscription,
    /// The day the dates of the rows were written on: "Today" becomes "Yesterday" after midnight.
    day: Option<jiff::civil::Date>,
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
        let (query, _, _) = source.state().query();
        let placeholder = host.text("log.search");
        let search = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder(placeholder);
            field.set_value(query, window, cx);
            field
        });
        let typing = guarded_subscribe(
            cx,
            &search,
            "views/log.rs the search",
            |this, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = field.read(cx).value().to_string();
                    this.source.state().set_query(&query);
                }
            },
        );
        let branches = {
            let (source, host, focus) = (source.clone(), host.clone(), focus.clone());
            gpui_kit::AppContext::new(cx, |cx| {
                branches::BranchesPanel::new(source, host, focus, window, cx)
            })
        };
        let state = source.state().clone();
        let seen = state.seen();
        let news = cx.spawn_in(window, async move |this, cx| {
            let mut seen = seen;
            loop {
                let generation = state.after(seen).await;
                let news = state.news(seen);
                seen = generation.max(news.generation);
                if this
                    .update_in(cx, |this, window, cx| this.take_news(news, window, cx))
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
            collapsed: HashSet::new(),
            menu: None,
            branches,
            search,
            _typing: typing,
            day: None,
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

    /// A row as text in the order of the screen: `<graph> subject <labels> — author`, the graph as the columns of the
    /// commit and of what passes it, `*` the commit; for the tests.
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
        text.push_str(&commit.subject);
        if !labels.is_empty() {
            text.push(' ');
            text.push_str(&labels.join(""));
        }
        text.push_str(&format!(" — {author}"));
        text
    }

    /// The color of the subject of a row (UI-26): muted for a merge.
    pub fn row_subject_color(&self, row: usize, cx: &App) -> Option<Hsla> {
        let commit = self.rows.commits.get(row)?;
        Some(subject_color(commit, cx))
    }

    /// The date of a row as the list writes it: words for today and yesterday (UI-26).
    pub fn row_date(&mut self, row: usize) -> SharedString {
        self.date(row)
    }

    /// The field "Text or hash".
    pub fn search_field(&self) -> &Entity<InputState> {
        &self.search
    }

    /// The lines of the menu of the right button on a file while it is open.
    pub fn menu_lines(&self) -> Option<&[MenuLine]> {
        self.menu.as_ref().map(|open| open.lines.as_slice())
    }

    /// The focus of the files of the commit.
    pub fn files_focus(&self) -> &FocusHandle {
        &self.files_focus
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
                    .visible
                    .iter()
                    .map(|&index| {
                        let row = &shown.tree[index];
                        let indent = "  ".repeat(row.depth);
                        match (row.file, &row.folder) {
                            (Some(file), _) => {
                                let kind = match details.files[file].kind {
                                    ChangeKind::Added => "A",
                                    ChangeKind::Modified => "M",
                                    ChangeKind::Deleted => "D",
                                    ChangeKind::Renamed => "R",
                                    ChangeKind::Copied => "C",
                                };
                                format!("{indent}{kind} {}", row.name)
                            }
                            (None, Some((path, count))) => {
                                let arrow = match self.collapsed.contains(path) {
                                    true => ">",
                                    false => "v",
                                };
                                // The root has the name of the folder of the working tree, as on the screen.
                                let name = match path.is_empty() {
                                    true => self.source.root_name().unwrap_or_default(),
                                    false => row.name.clone(),
                                };
                                let name = match name.is_empty() {
                                    true => String::new(),
                                    false => format!("{name} "),
                                };
                                format!("{indent}{arrow} {name}{}", self.count_of_files(*count))
                            }
                            (None, None) => indent,
                        }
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
                Problem::WrongPattern(reason) => self
                    .host
                    .message(&Message::new("log.wrong-pattern").with("reason", reason.as_str())),
            };
        }
        if let Some(id) = &self.not_found {
            return self
                .host
                .message(&Message::new("log.not-found").with("commit", id.as_str()));
        }
        let count = self.rows.commits.len().to_string();
        let key = match (self.is_done(), self.rows.filter.has_graph()) {
            (true, _) => "log.count",
            (false, true) => "log.loading",
            // A filter that leaves commits out: it searches (UI-26).
            (false, false) => "log.searching",
        };
        self.host.message(&Message::new(key).with("count", count))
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
            Fed::WrongPattern(reason) => {
                self.incoming = None;
                self.rows = Rows::new(self.source.state().filter());
                self.rows.done = true;
                self.selected = None;
                self.panel = Panel::Empty;
                self.problem = Some(Problem::WrongPattern(reason));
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
        if !self.rows.filter.is_empty() {
            state.clear_filters();
            return;
        }
        self.wanted = None;
        self.not_found = Some(id.to_hex_with_len(8).to_string());
    }

    fn take_news(&mut self, news: News, window: &mut Window, cx: &mut Context<Self>) {
        // The field follows the state when a command changed it (Show Commit clears every filter).
        let (query, _, _) = self.source.state().query();
        if self.search.read(cx).value() != query {
            self.search
                .update(cx, |field, cx| field.set_value(query, window, cx));
        }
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
                        // Every folder open for a new commit, the first file selected, not a folder above it.
                        this.collapsed.clear();
                        let shown = Shown::new(details);
                        this.file = shown
                            .visible
                            .iter()
                            .position(|&index| shown.tree[index].file.is_some())
                            .unwrap_or(0);
                        Panel::Loaded(Box::new(shown))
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

    /// The rows of the files in sight.
    fn file_rows(&self) -> Vec<&TreeRow> {
        match &self.panel {
            Panel::Loaded(shown) => shown
                .visible
                .iter()
                .map(|&index| &shown.tree[index])
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The selected row of the files, when it is a file: the file of the commit.
    fn selected_file(&self) -> Option<&ChangedFile> {
        let Panel::Loaded(shown) = &self.panel else {
            return None;
        };
        let index = *shown.visible.get(self.file)?;
        let file = shown.tree[index].file?;
        shown.details.files.get(file)
    }

    /// Moves in the rows of the files in sight, folders too.
    pub fn move_file(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.file_rows().len();
        if count == 0 {
            return;
        }
        let row = self
            .file
            .min(count - 1)
            .saturating_add_signed(delta)
            .min(count - 1);
        self.select_file(row, cx);
    }

    fn select_file(&mut self, row: usize, cx: &mut Context<Self>) {
        self.file = row;
        self.files_scroll
            .scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Enter on a file: its difference against the first parent of the commit (Show Diff); on a folder: opens or
    /// closes it.
    pub fn open_file(&mut self, cx: &mut Context<Self>) {
        if self.selected_file().is_none() {
            self.toggle_folder(self.file, cx);
            return;
        }
        self.show_diff();
    }

    /// Show Diff: the difference of the selected file against the first parent of the commit, in the tab that goes
    /// through the files of the commit (docs/decisions/0154).
    pub fn show_diff(&mut self) {
        let Panel::Loaded(shown) = &self.panel else {
            return;
        };
        if let Some(file) = self.selected_file() {
            self.source.open_diff(shown.details.id, file);
        }
    }

    /// Opens or closes the folder of a row in sight; the selection stays on the row it was.
    fn toggle_folder(&mut self, row: usize, cx: &mut Context<Self>) {
        let Panel::Loaded(shown) = &mut self.panel else {
            return;
        };
        let Some(&index) = shown.visible.get(row) else {
            return;
        };
        let Some((path, _)) = shown.tree[index].folder.clone() else {
            return;
        };
        if !self.collapsed.remove(&path) {
            self.collapsed.insert(path);
        }
        shown.show(&self.collapsed);
        self.file = shown
            .visible
            .iter()
            .position(|&shown| shown == index)
            .unwrap_or(0);
        cx.notify();
    }

    /// Right on a closed folder opens it; else nothing.
    fn expand_selected(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self
            .file_rows()
            .get(self.file)
            .and_then(|row| row.folder.clone());
        match open {
            Some((path, _)) if self.collapsed.contains(&path) => {
                self.toggle_folder(self.file, cx);
                true
            }
            _ => false,
        }
    }

    /// Left on an open folder closes it; `false` elsewhere: Left goes back to the log then.
    fn collapse_selected(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self
            .file_rows()
            .get(self.file)
            .and_then(|row| row.folder.clone());
        match open {
            Some((path, _)) if !path.is_empty() && !self.collapsed.contains(&path) => {
                self.toggle_folder(self.file, cx);
                true
            }
            _ => false,
        }
    }

    /// Expand All: every folder of the files open.
    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        self.collapsed.clear();
        self.show_folders(cx);
    }

    /// Collapse All: every folder closed but the root, so that the first ones are in sight.
    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        let Panel::Loaded(shown) = &self.panel else {
            return;
        };
        self.collapsed = shown
            .tree
            .iter()
            .filter_map(|row| row.folder.as_ref().map(|(path, _)| path.clone()))
            .filter(|path| !path.is_empty())
            .collect();
        self.show_folders(cx);
    }

    /// The rows in sight again; the selection on the row it was, or on the folder it went into.
    fn show_folders(&mut self, cx: &mut Context<Self>) {
        let Panel::Loaded(shown) = &mut self.panel else {
            return;
        };
        let was = shown.visible.get(self.file).copied().unwrap_or(0);
        shown.show(&self.collapsed);
        self.file = shown
            .visible
            .iter()
            .rposition(|&index| index <= was)
            .unwrap_or(0);
        self.files_scroll
            .scroll_to_item(self.file, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Jump to Source: the file of the working tree in the editor; a deleted one is not there.
    pub fn jump_to_source(&mut self) {
        let Some(file) = self.selected_file() else {
            return;
        };
        if file.kind != ChangeKind::Deleted {
            self.source.jump_to_source(&file.path);
        }
    }

    /// Copy Path: the absolute path of the file in the working tree, as Copy Path of the window Project.
    pub fn copy_path(&self, cx: &mut App) {
        let Some(path) = self
            .selected_file()
            .and_then(|file| self.source.absolute_path(&file.path))
        else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(path));
    }

    /// Moves the focus between the log and the files of the commit.
    pub fn focus_place(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        match place {
            Place::Log => window.focus(&self.focus, cx),
            Place::Files => {
                if !self.file_rows().is_empty() {
                    window.focus(&self.files_focus, cx);
                }
            }
        }
        cx.notify();
    }

    /// The command of the registry that focuses the field "Text or hash", with what it has selected: typing replaces
    /// it (UI-26).
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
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

    /// Copy Revision Number: the whole id of the selected commit (`vcs.log.copyRevision`).
    pub fn copy_revision(&self, cx: &mut App) {
        if let Some(id) = self.selected_commit() {
            cx.write_to_clipboard(ClipboardItem::new_string(id.to_string()));
        }
    }

    /// Runs a command of a button or of the menu as the person does (UI-4), with the focus in the log: the condition
    /// of the commands of the bar is the window Git with the log in front.
    fn run(&self, command: &str, window: &mut Window, cx: &mut App) {
        let inside = self.focus.is_focused(window)
            || self.files_focus.is_focused(window)
            || self.search.read(cx).focus_handle(cx).is_focused(window)
            || self
                .branches
                .read(cx)
                .tree_focus()
                .contains_focused(window, cx);
        if !inside {
            window.focus(&self.focus, cx);
        }
        self.host.run(command, window, cx);
    }

    /// Runs a command of the panel of the commit with the focus in its files, where its condition holds.
    fn run_in_files(&self, command: &str, window: &mut Window, cx: &mut App) {
        window.focus(&self.files_focus, cx);
        self.host.run(command, window, cx);
    }

    /// The right button on a row of the files: it is selected, the focus comes into the files, and the menu opens at
    /// the pointer — Show Diff, Jump to Source, Copy Path for a file.
    fn open_menu(
        &mut self,
        row: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.files_focus, cx);
        self.select_file(row, cx);
        let Some(file) = self.selected_file() else {
            return;
        };
        let deleted = file.kind == ChangeKind::Deleted;
        let item = |command: &str, title: &str, available: bool| MenuLine::Item {
            command: command.to_owned().into(),
            title: self.host.text(title),
            available,
        };
        let lines = vec![
            item(SHOW_DIFF, "log.menu.show-diff", true),
            item(JUMP_TO_SOURCE, "log.menu.jump-to-source", !deleted),
            MenuLine::Separator,
            item(COPY_PATH, "log.menu.copy-path", true),
        ];
        let Some(menu) = elements::open_menu(lines.clone(), &self.files_focus, window, cx) else {
            return;
        };
        let dismissed = guarded_subscribe(
            cx,
            &menu,
            "views/log.rs the menu",
            |this, _, _: &gpui_kit::DismissEvent, cx| {
                this.menu = None;
                cx.notify();
            },
        );
        self.menu = Some(OpenMenu {
            menu,
            position,
            lines,
            _dismissed: dismissed,
        });
        cx.notify();
    }

    /// "8 files", "1 file".
    fn count_of_files(&self, count: usize) -> SharedString {
        let key = match count {
            1 => "log.files-one",
            _ => "log.files-many",
        };
        self.host
            .message(&Message::new(key).with("count", count.to_string()))
    }

    // Drawing.

    fn labels(&self, id: &ObjectId) -> &[Label] {
        self.rows.refs.labels.get(id).map_or(&[], Vec::as_slice)
    }

    fn date(&mut self, row: usize) -> SharedString {
        // After midnight the words of the rows written before are wrong.
        let today = self.zone.as_ref().map(|zone| {
            jiff::Timestamp::now()
                .to_zoned_datetime(zone.clone())
                .date()
        });
        if today != self.day {
            self.day = today;
            self.rows.dates.iter_mut().for_each(|date| *date = None);
        }
        if let Some(Some(date)) = self.rows.dates.get(row) {
            return date.clone();
        }
        let date = write_date(
            self.rows.commits[row].time,
            self.zone.as_ref(),
            &*self.host,
            today,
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
        let label_names: Vec<String> = self
            .labels(&commit.id)
            .iter()
            .map(|label| label.name.clone())
            .collect();
        let labels = self.labels(&commit.id).iter().map(|label| {
            let color = match label.kind {
                LabelKind::Current | LabelKind::Head => theme.primary,
                LabelKind::Local => theme.success,
                LabelKind::Remote => theme.muted_foreground,
                LabelKind::Tag => theme.warning,
            };
            // Muted plates (UI-26): the color of the kind on a faint ground, the name cut when the room is short.
            div()
                .flex_shrink_1()
                .min_w_0()
                .truncate()
                .px_1()
                .ml_1()
                .rounded_sm()
                .bg(color.opacity(0.12))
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
        let spoken = match label_names.is_empty() {
            true => self.host.message(
                &Message::new("log.row")
                    .with("subject", commit.subject.to_string())
                    .with("author", author.clone())
                    .with("date", date.to_string()),
            ),
            false => self.host.message(
                &Message::new("log.row-with-labels")
                    .with("subject", commit.subject.to_string())
                    .with("labels", label_names.join(", "))
                    .with("author", author.clone())
                    .with("date", date.to_string()),
            ),
        };
        let subject_color = subject_color(&commit, cx);
        // The labels give their room up first: they shrink a thousand times faster than the subject.
        let labels = h_flex()
            .id(SharedString::from(format!("log-labels:{row}")))
            .test_support()
            .min_w_0()
            .overflow_hidden()
            .flex_shrink(1000.)
            .children(labels);
        Some(
            h_flex()
                .id(log_row_id(row))
                .test_support()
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
                .child(
                    div()
                        .id(SharedString::from(format!("log-subject:{row}")))
                        .test_support()
                        .ml_1()
                        .flex_shrink_1()
                        .min_w_0()
                        .truncate()
                        .text_color(subject_color)
                        .child(SharedString::from(commit.subject.to_string())),
                )
                .child(labels)
                .child(
                    div()
                        .id(SharedString::from(format!("log-gap:{row}")))
                        .test_support()
                        .flex_1()
                        .min_w(px(8.)),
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
        let tree_row = shown.tree.get(*shown.visible.get(row)?)?.clone();
        let theme = cx.theme().clone();
        let roles = ThemeRoles::global(cx);
        let selected = self.file == row;
        let file = tree_row.file.map(|file| shown.details.files[file].clone());
        let (color, kind) = match file.as_ref().map(|file| file.kind) {
            Some(ChangeKind::Added) => (roles.vcs.added, "log.change.added"),
            Some(ChangeKind::Modified) => (roles.vcs.modified, "log.change.modified"),
            Some(ChangeKind::Deleted) => (roles.vcs.deleted, "log.change.deleted"),
            Some(ChangeKind::Renamed) => (roles.vcs.renamed, "log.change.renamed"),
            Some(ChangeKind::Copied) => (roles.vcs.added, "log.change.copied"),
            None => (theme.foreground, "log.change.folder"),
        };
        let root = self.source.root_name();
        let (name, count) = match &tree_row.folder {
            // The root: the folder of the working tree with every file (decision 50).
            Some((path, count)) if path.is_empty() => (root.unwrap_or_default(), Some(*count)),
            Some((_, count)) => (tree_row.name.clone(), Some(*count)),
            None => (tree_row.name.clone(), None),
        };
        let count = count.map(|count| self.count_of_files(count));
        let spoken = match &count {
            Some(count) => self.host.message(
                &Message::new("log.change.folder")
                    .with("name", name.as_str())
                    .with("count", count.to_string()),
            ),
            None => self
                .host
                .message(&Message::new(kind).with("name", tree_row.name.as_str())),
        };
        let renamed = file
            .as_ref()
            .and_then(|file| file.old_path.as_ref())
            .map(|old| {
                self.host
                    .message(&Message::new("log.renamed-from").with("path", old.as_str()))
            });
        let expanded = tree_row
            .folder
            .as_ref()
            .map(|(path, _)| !self.collapsed.contains(path));
        let icon = match &file {
            Some(file) => Icon::File(file.path.clone()),
            None => Icon::Directory,
        };
        let chevron = match expanded {
            Some(expanded) => div()
                .flex_none()
                .size(FILE_ICON)
                .child(elements::chevron(expanded, FILE_ICON, cx)),
            None => div().flex_none().size(FILE_ICON),
        };
        Some(
            h_flex()
                .id(file_row_id(row))
                .test_support()
                .h(FILE_HEIGHT)
                .w_full()
                .pl(px(4.) + FILE_INDENT * tree_row.depth as f32)
                .gap_1()
                .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                .role(Role::TreeItem)
                .aria_label(spoken)
                .aria_selected(selected)
                .when_some(expanded, |row, expanded| row.aria_expanded(expanded))
                .when(selected, |row| row.bg(theme.list_active))
                .child(chevron)
                .child(elements::icon(&icon, FILE_ICON, None, cx))
                .when(!name.is_empty(), |row| {
                    row.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(color)
                            .child(SharedString::from(name.clone())),
                    )
                })
                .children(count.map(|count| {
                    div()
                        .flex_none()
                        .text_color(theme.muted_foreground)
                        .child(count)
                }))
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
                        this.select_file(row, cx);
                        if event.click_count() == 2 {
                            this.open_file(cx);
                        }
                    },
                ))
                // The main window stops a right mouse down (docs/decisions/0147): the menu opens on the up.
                .on_mouse_up(
                    MouseButton::Right,
                    guarded_listener(
                        cx,
                        "views/log.rs the menu of a file",
                        move |this, event: &MouseUpEvent, window, cx| {
                            this.open_menu(row, event.position, window, cx);
                        },
                    ),
                )
                .into_any_element(),
        )
    }

    /// The bar of the panel of the commit (decision 50): Show Diff, Expand All, Collapse All, each a command run with
    /// the focus in the files; the tooltip has its keys.
    fn render_panel_bar(&self, window: &Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = cx.theme().clone();
        let has_file = self.selected_file().is_some();
        let has_rows = !self.file_rows().is_empty();
        let button = |command: &'static str,
                      title: &str,
                      icon: PanelIcon,
                      enabled: bool,
                      window: &Window,
                      cx: &mut Context<Self>| {
            let title = self.host.text(title);
            let tooltip = match elements::shortcut(command, window, cx) {
                Some(keys) => SharedString::from(format!("{title}  {keys}")),
                None => title.clone(),
            };
            let button = Button::new(panel_button_id(command))
                .ghost()
                .xsmall()
                .tooltip(tooltip)
                .disabled(!enabled);
            let button = match icon {
                PanelIcon::Contract(icon) => {
                    button.child(elements::icon(&icon, FILE_ICON, None, cx))
                }
                PanelIcon::Kit(name) => button.icon(name),
            };
            div()
                .id(SharedString::from(format!("{command}-place")))
                .test_support()
                .aria_label(title)
                .child(button.on_click(guarded_listener(
                    cx,
                    "views/log.rs a button of the panel",
                    move |this, _: &ClickEvent, window, cx| this.run_in_files(command, window, cx),
                )))
        };
        h_flex()
            .id(PANEL_BAR_ID)
            .test_support()
            .h(BAR_HEIGHT)
            .flex_none()
            .px_1()
            .gap_0p5()
            .border_b_1()
            .border_color(theme.border)
            .role(Role::Toolbar)
            .aria_label(self.host.text("log.panel-bar"))
            .child(button(
                SHOW_DIFF,
                "log.panel.show-diff",
                PanelIcon::Kit(IconName::Replace),
                has_file,
                window,
                cx,
            ))
            .child(button(
                EXPAND_ALL,
                "log.panel.expand-all",
                PanelIcon::Contract(Icon::Action(ActionIcon::ExpandAll)),
                has_rows,
                window,
                cx,
            ))
            .child(button(
                COLLAPSE_ALL,
                "log.panel.collapse-all",
                PanelIcon::Contract(Icon::Action(ActionIcon::CollapseAll)),
                has_rows,
                window,
                cx,
            ))
            .into_any_element()
    }

    fn render_panel(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let host = self.host.clone();
        let bar = self.render_panel_bar(window, cx);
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
                let date = write_date(details.time, self.zone.as_ref(), &*host, None);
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
                                    .tooltip(match elements::shortcut(COPY_REVISION, window, cx) {
                                        Some(keys) => SharedString::from(format!(
                                            "{}  {keys}",
                                            host.text("commands.log-copy-revision")
                                        )),
                                        None => host.text("commands.log-copy-revision"),
                                    })
                                    .ghost()
                                    .xsmall()
                                    .on_click(guarded_listener(
                                        cx,
                                        "views/log.rs listener",
                                        |this, _: &ClickEvent, window, cx| {
                                            this.run(COPY_REVISION, window, cx);
                                        },
                                    )),
                            ),
                    );
                let files = cx.processor(|this, rows: Range<usize>, _, cx| {
                    rows.filter_map(|row| this.render_file(row, cx))
                        .collect::<Vec<_>>()
                });
                let rows = shown.visible.len();
                // Not `KeyContext::add`: the policy of the disk reads that spelling as the one of `GitignoreBuilder`.
                let keys = match self.selected_file() {
                    Some(_) => format!("{FILES_KEY} {FILE_SELECTED}"),
                    None => FILES_KEY.to_owned(),
                };
                let context = KeyContext::parse(&keys).unwrap_or_default();
                v_flex()
                    .size_full()
                    .child(
                        div()
                            .id(FILES_ID)
                            .test_support()
                            .key_context(context)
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
                                    if !this.collapse_selected(cx) {
                                        this.focus_place(Place::Log, window, cx);
                                    }
                                },
                            ))
                            .on_action(guarded_listener(
                                cx,
                                "views/log.rs listener",
                                |this, _: &SelectRight, _, cx| {
                                    this.expand_selected(cx);
                                },
                            ))
                            .on_action(guarded_listener(
                                cx,
                                "views/log.rs listener",
                                |this, _: &Confirm, _, cx| this.open_file(cx),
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
            .child(bar)
            .child(v_flex().flex_1().min_h_0().child(body))
    }
}

/// The color of the subject of a row: a merge is muted (UI-26).
fn subject_color(commit: &Commit, cx: &App) -> Hsla {
    let theme = cx.theme();
    match commit.merge {
        true => theme.muted_foreground,
        false => theme.foreground,
    }
}

/// The icon of a button of the bar of the panel: of the contract (`0143`), or of gpui-kit where the set has none.
enum PanelIcon {
    Contract(Icon),
    Kit(IconName),
}

/// The date as the resources of the plugin write it, in the time zone of the user. In the list (`today` given) the
/// dates of today and of yesterday are words, "Today 14:30" (UI-26); in the panel the whole date.
fn write_date(
    seconds: i64,
    zone: Option<&jiff::tz::TimeZone>,
    host: &dyn ViewHost,
    today: Option<jiff::civil::Date>,
) -> SharedString {
    let Some(zone) = zone else {
        return SharedString::default();
    };
    let Ok(timestamp) = jiff::Timestamp::from_second(seconds) else {
        return SharedString::default();
    };
    let zoned = timestamp.to_zoned_datetime(zone.clone());
    let two = |value: i8| format!("{value:02}");
    let date = zoned.date();
    let key = match today {
        Some(today) if date == today => "log.date-today",
        Some(today) if today.yesterday().is_ok_and(|yesterday| yesterday == date) => {
            "log.date-yesterday"
        }
        Some(_) => "log.date",
        None => "log.date-long",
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

impl LogView {
    /// A filter of the bar: "Branch" while none is chosen, "Branch: main" and its "×" while one is (UI-26). The button
    /// shows the list of the core; the "×" resets the filter. Both are commands of the registry.
    #[allow(clippy::too_many_arguments)]
    fn filter_button(
        &self,
        id: &'static str,
        (title, with_value): (&str, &str),
        value: Option<String>,
        choose: &'static str,
        reset: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let title = self.host.text(title);
        let label = match &value {
            Some(value) => self
                .host
                .message(&Message::new(with_value).with("name", value.as_str())),
            None => title.clone(),
        };
        let tooltip = |command: &str, text: SharedString, window: &Window, cx: &App| {
            match elements::shortcut(command, window, cx) {
                Some(keys) => SharedString::from(format!("{text}  {keys}")),
                None => text,
            }
        };
        let reset_title = self
            .host
            .message(&Message::new("log.filter.reset").with("filter", title.to_string()));
        let theme = cx.theme().clone();
        h_flex()
            .flex_none()
            .rounded_md()
            .when(value.is_some(), |button| button.bg(theme.secondary))
            .child(
                Button::new(id)
                    .label(label.clone())
                    .ghost()
                    .small()
                    .tooltip(tooltip(choose, label, window, cx))
                    .when(value.is_none(), |button| button.dropdown_caret(true))
                    .on_click(guarded_listener(
                        cx,
                        "views/log.rs a filter",
                        move |this, _: &ClickEvent, window, cx| this.run(choose, window, cx),
                    )),
            )
            .when(value.is_some(), |button| {
                button.child(
                    div()
                        .id(SharedString::from(format!("{id}-reset-place")))
                        .test_support()
                        .aria_label(reset_title.clone())
                        .child(
                            Button::new(reset_id(id))
                                .icon(IconName::Close)
                                .ghost()
                                .xsmall()
                                .tooltip(tooltip(reset, reset_title, window, cx))
                                .on_click(guarded_listener(
                                    cx,
                                    "views/log.rs a reset",
                                    move |this, _: &ClickEvent, window, cx| {
                                        this.run(reset, window, cx);
                                    },
                                )),
                        ),
                )
            })
            .into_any_element()
    }

    /// The bar of the filters (UI-26, decision 49 of docs/plans/stage-6b.md).
    fn render_bar(&self, window: &Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = cx.theme().clone();
        let host = self.host.clone();
        let (_, regex, match_case) = self.source.state().query();
        let filter = self.source.state().filter();
        let toggle = |id: &'static str,
                      label: &'static str,
                      title: &str,
                      command: &'static str,
                      on: bool,
                      window: &Window,
                      cx: &mut Context<Self>| {
            let title = host.text(title);
            let tooltip = match elements::shortcut(command, window, cx) {
                Some(keys) => SharedString::from(format!("{title}  {keys}")),
                None => title,
            };
            Toggle::new(id)
                .label(label)
                .xsmall()
                .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                .checked(on)
                .tooltip(tooltip)
                .on_click(guarded_listener(
                    cx,
                    "views/log.rs a button of the field",
                    move |this, _: &bool, window, cx| this.run(command, window, cx),
                ))
        };
        let options = h_flex()
            .gap_0p5()
            // A press on a button leaves the focus in the field.
            .capture_any_mouse_down(guarded(
                "views/log.rs a press on a button of the field",
                |_: &gpui_kit::MouseDownEvent, window, _| window.prevent_default(),
            ))
            .child(toggle(
                REGEX_ID,
                ".*",
                "log.regex",
                TOGGLE_REGEX,
                regex,
                window,
                cx,
            ))
            .child(toggle(
                MATCH_CASE_ID,
                "Cc",
                "log.match-case",
                TOGGLE_MATCH_CASE,
                match_case,
                window,
                cx,
            ));
        let search = div()
            .id(SEARCH_ID)
            .test_support()
            .w(SEARCH_WIDTH)
            .flex_none()
            // Down from the field goes into the log.
            .capture_action(guarded_listener(
                cx,
                "views/log.rs down from the search",
                |this, _: &MoveDown, window, cx| {
                    window.focus(&this.focus, cx);
                    let row = this.selected.unwrap_or(0);
                    this.choose_row(row, ScrollStrategy::Nearest, cx);
                },
            ))
            .child(
                Input::new(&self.search)
                    .small()
                    .cleanable(true)
                    .aria_label(host.text("log.search"))
                    .prefix(elements::icon(
                        &Icon::Action(ActionIcon::Search),
                        px(14.),
                        None,
                        cx,
                    ))
                    .suffix(options),
            );
        let branch = filter
            .branch
            .as_deref()
            .map(|branch| crate::branch_tree::shown_filter(branch).to_string());
        let date = filter.date.map(|date| self.date_label(date));
        let refresh_title = host.text("log.refresh");
        let refresh_tooltip = match elements::shortcut(REFRESH, window, cx) {
            Some(keys) => SharedString::from(format!("{refresh_title}  {keys}")),
            None => refresh_title.clone(),
        };
        h_flex()
            .id("log-bar")
            .test_support()
            .h(BAR_HEIGHT)
            .flex_none()
            .px_2()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
            .role(Role::Toolbar)
            .aria_label(host.text("log.bar"))
            .child(search)
            .child(self.filter_button(
                BRANCH_ID,
                ("log.filter.branch-button", "log.filter.branch"),
                branch,
                CHOOSE_BRANCH,
                RESET_BRANCH,
                window,
                cx,
            ))
            .child(self.filter_button(
                USER_ID,
                ("log.filter.user-button", "log.filter.author"),
                filter.author.clone(),
                CHOOSE_USER,
                RESET_USER,
                window,
                cx,
            ))
            .child(self.filter_button(
                DATE_ID,
                ("log.filter.date-button", "log.filter.date"),
                date,
                CHOOSE_DATE,
                RESET_DATE,
                window,
                cx,
            ))
            .child(self.filter_button(
                PATHS_ID,
                ("log.filter.paths-button", "log.filter.paths"),
                filter.path.clone(),
                CHOOSE_PATHS,
                RESET_PATHS,
                window,
                cx,
            ))
            .child(div().flex_1().min_w(px(8.)))
            .child(
                div()
                    .id(SharedString::from(format!("{REFRESH_ID}-place")))
                    .test_support()
                    .aria_label(refresh_title)
                    .child(
                        Button::new(REFRESH_ID)
                            .child(elements::icon(
                                &Icon::Action(ActionIcon::Refresh),
                                px(14.),
                                None,
                                cx,
                            ))
                            .ghost()
                            .small()
                            .tooltip(refresh_tooltip)
                            .on_click(guarded_listener(
                                cx,
                                "views/log.rs refresh",
                                |this, _: &ClickEvent, window, cx| this.run(REFRESH, window, cx),
                            )),
                    ),
            )
            .child(
                div()
                    .id("log-status")
                    .test_support()
                    .flex_none()
                    .text_color(theme.muted_foreground)
                    .role(Role::Status)
                    .aria_label(self.status())
                    .child(self.status()),
            )
            .into_any_element()
    }

    /// What the button Date says of a filter: "Last 7 Days", "2026-12-01 – 2026-12-15", "since 2026-12-01".
    fn date_label(&self, date: DateFilter) -> String {
        let message = match date {
            DateFilter::Last24Hours => Message::new("log.filter.last-24-hours"),
            DateFilter::Last7Days => Message::new("log.filter.last-7-days"),
            DateFilter::Last30Days => Message::new("log.filter.last-30-days"),
            DateFilter::Between {
                since: Some(since),
                until: Some(until),
            } if since == until => Message::new("log.filter.on-day").with("day", since.to_string()),
            DateFilter::Between {
                since: Some(since),
                until: Some(until),
            } => Message::new("log.filter.between")
                .with("since", since.to_string())
                .with("until", until.to_string()),
            DateFilter::Between {
                since: Some(since),
                until: None,
            } => Message::new("log.filter.since").with("day", since.to_string()),
            DateFilter::Between {
                since: None,
                until: Some(until),
            } => Message::new("log.filter.until").with("day", until.to_string()),
            DateFilter::Between {
                since: None,
                until: None,
            } => Message::new("log.filter.all-dates"),
        };
        self.host.message(&message).to_string()
    }
}

impl Render for LogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let host = self.host.clone();
        let count = self.rows.commits.len();
        let toolbar = self.render_bar(window, cx);
        let rows = cx.processor(|this, rows: Range<usize>, _, cx| {
            rows.filter_map(|row| this.render_row(row, cx))
                .collect::<Vec<_>>()
        });
        let list = div()
            .id("log-list")
            .test_support()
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
        // The filters that are chosen: their "×" commands are there only then (UI-26).
        let filter = self.source.state().filter();
        let chosen = [
            (filter.branch.is_some(), BRANCH_CHOSEN),
            (filter.author.is_some(), USER_CHOSEN),
            (filter.date.is_some(), DATE_CHOSEN),
            (filter.path.is_some(), PATHS_CHOSEN),
        ];
        let keys: Vec<&str> = std::iter::once(KEY)
            .chain(chosen.iter().filter(|(on, _)| *on).map(|(_, key)| *key))
            .collect();
        let context = KeyContext::parse(&keys.join(" ")).unwrap_or_default();
        let menu = self.menu.as_ref().map(|open| {
            deferred(
                anchored()
                    .position(open.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(open.menu.clone()),
            )
            .with_priority(1)
        });
        let panel = self.render_panel(window, cx);
        // As the reference has it: the branches the whole height at the left, their field in a row with the bar of the
        // filters; the bar, the log and the panel of the commit at their right.
        h_flex()
            .id("git-log")
            .key_context(context)
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(branches)
            .child(
                v_flex()
                    .id("git-log-right")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(toolbar)
                    .child(
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(list)
                            .child(panel),
                    ),
            )
            .children(menu)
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

    fn shown(rows: &[TreeRow], visible: &[usize]) -> Vec<String> {
        visible
            .iter()
            .map(|&index| {
                let row = &rows[index];
                let mark = match &row.folder {
                    Some((_, count)) => format!("/ {count}"),
                    None => String::new(),
                };
                format!("{}{}{mark}", "  ".repeat(row.depth), row.name)
            })
            .collect()
    }

    /// GIT-6, UI-26: the files of a commit as a tree under its root: a folder with one folder and no file in it is one
    /// row with it, the folders before the files; the root and each folder with the count of the files in it.
    #[test]
    fn git6_ui26_the_files_of_a_commit_are_a_tree_with_counts() {
        let files = [
            file("src/views/log.rs"),
            file("README.md"),
            file("src/lib.rs"),
            file("src/views/mod.rs"),
            file("docs/a/b/c.md"),
        ];
        let rows = tree_of(&files);
        let all: Vec<usize> = (0..rows.len()).collect();
        assert_eq!(
            shown(&rows, &all),
            [
                "/ 5",
                "  docs/a/b/ 1",
                "    c.md",
                "  src/ 3",
                "    views/ 2",
                "      log.rs",
                "      mod.rs",
                "    lib.rs",
                "  README.md",
            ]
        );
        // A later sibling splits a folder that was alone.
        let files = [file("a/b/y.rs"), file("a/c/z.rs")];
        let rows = tree_of(&files);
        let all: Vec<usize> = (0..rows.len()).collect();
        assert_eq!(
            shown(&rows, &all),
            [
                "/ 2",
                "  a/ 2",
                "    b/ 1",
                "      y.rs",
                "    c/ 1",
                "      z.rs"
            ]
        );
        // A closed folder hides what is in it, deep; the ones after it stay.
        let collapsed: HashSet<String> = ["a/b".to_owned()].into();
        assert_eq!(
            shown(&rows, &visible_rows(&rows, &collapsed)),
            ["/ 2", "  a/ 2", "    b/ 1", "    c/ 1", "      z.rs"]
        );
        let collapsed: HashSet<String> = ["a".to_owned()].into();
        assert_eq!(
            shown(&rows, &visible_rows(&rows, &collapsed)),
            ["/ 2", "  a/ 2"]
        );
    }
}
