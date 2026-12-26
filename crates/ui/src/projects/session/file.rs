//! The file of the set of projects (REL-3, docs/decisions/0041): what it says and how it is read and
//! written. One TOML file in the directory of the data of the user, outside of every project.
//!
//! ```toml
//! version = 1
//! open = ["/work/a", "/work/b"]
//! active = "/work/b"
//! actions = ["editor.reload-from-disk"]
//! mark = [{ root = "/work/a", color = "teal", picture = "/pictures/a.svg" }]
//!
//! [[project]]
//! root = "/work/a"
//! active-tab = "src/main.ts"
//! window = { x = 240.0, y = 90.0, width = 1440.0, height = 900.0, display = "…" }
//! tab = [{ path = "src/main.ts", line = 3, character = 4, scroll-x = 0.0, scroll-y = -120.0 }]
//! splits = { axis = "row", share = 0.5, first = { tab = [{ … }], front = 0, current = true }, second = { … } }
//! place = [{ location = "left", open = true, size = 280.0, front = "project-tree.tree" }]
//! tool-windows = ["project-tree.tree", "acme.todo.list"]
//! layout = { version = 1, … }  # where the person moved the tool windows: `shell::places::kept`
//! documentation = { width = 640.0, height = 320.0 }  # the size the person gave the popup
//! tree = [{ window = "project-tree.project", expanded = ["", "src"], collapsed = [], selected = "src/main.ts" }]
//! content-tab = [{ window = "git.log", tab = "console" }]
//! file-type = [{ path = "src/a.foo", language = "typescript" }]
//! recent-file = [{ path = "src/main.ts", line = 3, character = 4, edited = true }]
//! back = [{ path = "src/a.ts", line = 40, character = 0 }]
//! forward = []
//! spot = [{ path = "src/a.ts", line = 40, character = 0 }]
//! here = { path = "src/main.ts", line = 3, character = 4 }
//! ```
//!
//! Reading forgives what it can: an entry of a wrong kind is left out, and only a file that is not TOML, too
//! big, empty or without the version gives nothing at all. The names are whatever the file says; whether a
//! project is still there and a tab is a file of its project is looked at when they are opened.
//!
//! The file, its limits and its lock are the ones of `main` (`crates/app/src/session/file.rs` there): both builds keep
//! the same set.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use toml::{Table, Value};
use webcyclone_core::{
    api::text::Position,
    writes::{self, Kind, Patience, Place, Written},
};

use crate::{
    editor::{
        history::{
            KeptHistory, is_of_the_project,
            places::{self, BACK_LIMIT},
            recent::{RECENT_LIMIT, RecentFile},
            spots::{SPOTS_LIMIT, Spot},
        },
        splits::layout::{Axis, Kept},
    },
    palettes::actions::KEPT,
    shell::places::{Arrangement, KNOWN_WINDOWS, PlaceState, kept},
    switcher::mark::Mark,
    tool_windows::{KEPT_NODES, KeptTree},
};

/// The name of the file in the directory of the data of the user.
pub(crate) const FILE: &str = "session.toml";

/// The version of the format this build writes and reads.
pub(crate) const VERSION: i64 = 1;

/// A bigger file is not read: it is not ours or it is broken. Nor is one written (`text`): when the set
/// gets close to it, the projects closed longest ago are forgotten first (docs/decisions/0044).
pub(crate) const LARGEST: u64 = 1 << 20;

/// The name of the lock of the file next to it: the process that holds it keeps the set.
pub(crate) const LOCK: &str = "session.lock";

/// How many projects are remembered, the open ones and the closed ones, the most recent first.
pub(crate) const REMEMBERED: usize = 50;

/// How many tabs of a project are remembered.
pub(crate) const TABS: usize = 200;

/// How many files of a project are remembered with the type the person chose.
pub(crate) const FILE_TYPES: usize = 200;

/// How deep the splits in splits are that are remembered: deeper ones are read and written as if there were none.
pub(crate) const DEPTH: usize = 16;

/// A longer one is no id of a command.
const LONGEST_COMMAND: usize = 200;

const HEADER: &str = "# The projects WebCyclone had open and how each one was left (REL-3). WebCyclone writes this file \
itself; it holds no text of the documents.\n";

/// What the file says.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Saved {
    /// The real roots of the projects that were open, in their order.
    pub open: Vec<PathBuf>,
    /// The one in front.
    pub active: Option<PathBuf>,
    /// How the projects were left, the open ones and the closed ones, the most recent first; one for a root.
    pub projects: Vec<ProjectState>,
    /// The commands the person ran from the lists of actions, the last one first (U16, docs/decisions/0191).
    pub actions: Vec<String>,
    /// How the person marked the projects, open or not, the last marked first (U24).
    pub marks: Vec<(PathBuf, Mark)>,
}

/// How a project was left.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProjectState {
    /// The real path of its root.
    pub root: PathBuf,
    pub tabs: TabPlaces,
    pub places: Vec<PlaceState>,
    /// Where the person moved the tool windows (U1, docs/decisions/0188).
    pub arrangement: Arrangement,
    /// The width and the height the person gave the popup of the documentation (N29, docs/decisions/0186).
    pub documentation: Option<[f32; 2]>,
    /// The ids of the tool windows the project has had, the one seen last at the end: their `open-at-start` does
    /// not count any more (docs/decisions/0090).
    pub windows: Vec<String>,
    /// Unknown for a project whose window was never seen.
    pub window: Option<WindowPlace>,
    /// How the trees of the tool windows of the built-in plugins were expanded and what was selected in them
    /// (docs/decisions/0140).
    pub trees: Vec<TreeState>,
    /// The tabs of the content that the tool windows with tabs in their titles showed, when not the first one
    /// (docs/decisions/0150).
    pub content_tabs: Vec<ContentTabState>,
    /// The files whose type the person chose (Override File Type, E52, docs/decisions/0177), open or not.
    pub file_types: Vec<FileTypeState>,
    /// Recent Files and the places of Back and Forward (N3, docs/decisions/0185).
    pub history: KeptHistory,
}

impl ProjectState {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self {
            root,
            tabs: TabPlaces::default(),
            places: Vec::new(),
            arrangement: Arrangement::default(),
            documentation: None,
            windows: Vec::new(),
            window: None,
            trees: Vec::new(),
            content_tabs: Vec::new(),
            file_types: Vec::new(),
            history: KeptHistory::default(),
        }
    }
}

/// A tab of a project: its file, by its path from the root, with the caret and the scroll.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TabPlace {
    pub path: String,
    pub caret: Position,
    /// How far its text is scrolled, 0 or more each way.
    pub scroll: (f32, f32),
    /// Pinned in its bar (ED-08).
    pub is_pinned: bool,
}

/// The tabs of a project in their order, and the one in front by its path.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TabPlaces {
    pub tabs: Vec<TabPlace>,
    pub active: Option<String>,
    /// Which of them were in which split, each with a caret and a scroll of its own there (E26, docs/decisions/0177);
    /// `None` without splits. The files of the tabs are in `tabs` all the same: a build that does not know the splits
    /// opens them.
    pub splits: Option<Kept<TabPlace>>,
}

/// How the tree of a tool window was left, by the id of the window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TreeState {
    pub window: String,
    pub tree: KeptTree,
}

/// The tab of the content a tool window showed, by the ids of the window and of the tab.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ContentTabState {
    pub window: String,
    pub tab: String,
}

/// The language the person chose for a file, by its name among the documents.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FileTypeState {
    pub path: String,
    pub language: String,
}

/// Where a window was: its top left corner from the top left one of its display, and the size of what it
/// shows, in points.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WindowPlace {
    pub bounds: Rect,
    /// The id of the display the system keeps between its starts.
    pub display: Option<String>,
}

/// A rectangle in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub(crate) const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// What reading found.
#[derive(Debug, Default, PartialEq)]
pub(crate) enum Read {
    /// There is no file.
    #[default]
    Nothing,
    Saved(Saved),
    /// A newer WebCyclone wrote it: it is not read, and this build does not write over it.
    Newer(i64),
    /// It cannot be read, and why; the next write replaces it.
    Unreadable(String),
}

/// Reads the file. Reads the disk: not for the thread that draws (AR-4).
pub(crate) fn read(file: &Path) -> Read {
    let metadata = match fs::metadata(file) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Read::Nothing,
        Err(error) => return Read::Unreadable(error.to_string()),
    };
    if !metadata.is_file() {
        return Read::Unreadable("it is not a file".into());
    }
    if metadata.len() > LARGEST {
        let size = metadata.len();
        return Read::Unreadable(format!("it has {size} bytes, more than {LARGEST}"));
    }
    match fs::read_to_string(file) {
        Ok(text) => parse(&text),
        Err(error) => Read::Unreadable(error.to_string()),
    }
}

/// What a text of the file says.
pub(crate) fn parse(text: &str) -> Read {
    if text.trim().is_empty() {
        return Read::Unreadable("it is empty".into());
    }
    let table: Table = match text.parse() {
        Ok(table) => table,
        Err(error) => {
            let error: toml::de::Error = error;
            return Read::Unreadable(format!("it is not TOML: {}", error.message()));
        }
    };
    match table.get("version").and_then(Value::as_integer) {
        Some(VERSION) => {}
        Some(newer) if newer > VERSION => return Read::Newer(newer),
        Some(other) => return Read::Unreadable(format!("its version {other} is not known")),
        None => return Read::Unreadable("it has no version".into()),
    }
    let roots = |value: Option<&Value>| -> Vec<PathBuf> {
        let list = value.and_then(Value::as_array).map(Vec::as_slice);
        let roots = list.unwrap_or_default().iter().filter_map(absolute);
        roots.take(REMEMBERED).collect()
    };
    let mut projects: Vec<ProjectState> = Vec::new();
    let tables = table.get("project").and_then(Value::as_array);
    for state in tables.map(Vec::as_slice).unwrap_or_default() {
        let Some(state) = state.as_table().and_then(project) else {
            continue;
        };
        if projects.len() < REMEMBERED && !projects.iter().any(|known| known.root == state.root) {
            projects.push(state);
        }
    }
    let mut open = Vec::new();
    for root in roots(table.get("open")) {
        if !open.contains(&root) {
            open.push(root);
        }
    }
    Read::Saved(Saved {
        open,
        active: table.get("active").and_then(absolute),
        projects,
        actions: actions(table.get("actions")),
        marks: marks(table.get("mark")),
    })
}

/// The marks of the projects, one for a root.
fn marks(value: Option<&Value>) -> Vec<(PathBuf, Mark)> {
    let list = value.and_then(Value::as_array).map(Vec::as_slice);
    let mut marks: Vec<(PathBuf, Mark)> = Vec::new();
    for table in list.unwrap_or_default().iter().filter_map(Value::as_table) {
        let Some(root) = table.get("root").and_then(absolute) else {
            continue;
        };
        let color = table.get("color").and_then(Value::as_str);
        let mark = Mark {
            color: color.and_then(Mark::color_named),
            picture: table.get("picture").and_then(absolute),
            name: table
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned),
        };
        let is_known = marks.iter().any(|(known, _)| *known == root);
        if marks.len() < REMEMBERED && !is_known && !mark.is_empty() {
            marks.push((root, mark));
        }
    }
    marks
}

/// The commands of a list, each of them once.
fn actions(value: Option<&Value>) -> Vec<String> {
    let list = value.and_then(Value::as_array).map(Vec::as_slice);
    let mut actions: Vec<String> = Vec::new();
    for command in list.unwrap_or_default().iter().filter_map(Value::as_str) {
        let is_known = actions.iter().any(|known| known == command);
        if actions.len() < KEPT && !is_known && command.len() <= LONGEST_COMMAND {
            actions.push(command.to_owned());
        }
    }
    actions
}

/// Whether this process keeps the set (docs/decisions/0044).
#[derive(Debug)]
pub(crate) enum Owner {
    /// It does, while it holds the lock; `None` when the system cannot lock there: a directory that cannot be
    /// written to (then nothing is written either), or a file system without locks, as some network volumes
    /// — there every WebCyclone keeps the set as before the lock, the last write wins (docs/decisions/0044).
    Mine(Option<fs::File>),
    /// Another WebCyclone that runs holds the lock, the one at this path. A process that ended holds none.
    Other(PathBuf),
}

/// Takes the lock of the set next to `file`, without waiting for another process. Reads the disk: not
/// for the thread that draws (AR-4). Tried once, also when the system refused it: without the lock the set is kept as
/// before the lock (docs/decisions/0044, finding 13; 0114).
pub(crate) fn own(file: &Path) -> Owner {
    let lock = file.with_file_name(LOCK);
    if let Some(parent) = lock.parent() {
        let _ = writes::create_dir_all(parent, None);
    }
    let mut options = fs::OpenOptions::new();
    let opened = writes::open(options.create(true).truncate(false).write(true), &lock);
    let Ok(handle) = opened else {
        return Owner::Mine(None);
    };
    match handle.try_lock() {
        Ok(()) => Owner::Mine(Some(handle)),
        Err(fs::TryLockError::WouldBlock) => Owner::Other(lock),
        Err(fs::TryLockError::Error(_)) => Owner::Mine(None),
    }
}

/// The text of the file, [`LARGEST`] at most: when the set is bigger, the places of Back and Forward of the projects
/// that are not open are left out, then these projects, the ones closed longest ago first, then the places of the open
/// ones, and their tabs, types of files and recent files from the end of each.
pub(crate) fn text(saved: &Saved) -> String {
    let text = whole_text(saved);
    if (text.len() as u64) <= LARGEST {
        return text;
    }
    let mut smaller = saved.clone();
    let is_open = |state: &ProjectState| saved.open.contains(&state.root);
    let mut has_places = false;
    for state in smaller.projects.iter_mut().filter(|state| !is_open(state)) {
        let history = &mut state.history;
        let is_empty = history.back.is_empty() && history.forward.is_empty();
        has_places |= !(is_empty && history.spots.is_empty());
        history.back.clear();
        history.forward.clear();
        history.spots.clear();
    }
    if has_places {
        let text = whole_text(&smaller);
        if (text.len() as u64) <= LARGEST {
            return text;
        }
    }
    // The closed projects come after the open ones, the one closed longest ago last.
    while smaller.projects.len() > smaller.open.len()
        && smaller
            .projects
            .last()
            .is_some_and(|state| !smaller.open.contains(&state.root))
    {
        smaller.projects.pop();
        let text = whole_text(&smaller);
        if (text.len() as u64) <= LARGEST {
            return text;
        }
    }
    loop {
        for state in &mut smaller.projects {
            let kept = state.tabs.tabs.len() * 3 / 4;
            state.tabs.tabs.truncate(kept);
            state.tabs.splits = None;
            state.file_types.truncate(state.file_types.len() * 3 / 4);
            state.history.back.clear();
            state.history.forward.clear();
            state.history.spots.clear();
            let kept = state.history.recent.len() * 3 / 4;
            state.history.recent.truncate(kept);
        }
        let text = whole_text(&smaller);
        let has_more = smaller.projects.iter().any(|state| {
            let recent = &state.history.recent;
            !(state.tabs.tabs.is_empty() && state.file_types.is_empty() && recent.is_empty())
        });
        if (text.len() as u64) <= LARGEST || !has_more {
            return text;
        }
    }
}

fn whole_text(saved: &Saved) -> String {
    let mut table = Table::new();
    table.insert("version".into(), Value::Integer(VERSION));
    let open = saved.open.iter().filter_map(|root| path_value(root));
    table.insert("open".into(), Value::Array(open.collect()));
    if let Some(active) = saved.active.as_deref().and_then(path_value) {
        table.insert("active".into(), active);
    }
    if !saved.actions.is_empty() {
        let actions = saved.actions.iter().cloned().map(Value::String);
        table.insert("actions".into(), Value::Array(actions.collect()));
    }
    let marks = saved
        .marks
        .iter()
        .take(REMEMBERED)
        .filter_map(|(root, mark)| {
            let mut table = Table::new();
            table.insert("root".into(), path_value(root)?);
            if let Some(color) = mark.color {
                table.insert("color".into(), Value::String(color.into()));
            }
            if let Some(picture) = mark.picture.as_deref().and_then(path_value) {
                table.insert("picture".into(), picture);
            }
            if let Some(name) = &mark.name {
                table.insert("name".into(), Value::String(name.clone()));
            }
            Some(Value::Table(table))
        });
    let marks: Vec<Value> = marks.collect();
    if !marks.is_empty() {
        table.insert("mark".into(), Value::Array(marks));
    }
    let projects = saved.projects.iter().take(REMEMBERED);
    let projects = projects.filter_map(|state| project_table(state).map(Value::Table));
    table.insert("project".into(), Value::Array(projects.collect()));
    // A table of TOML always has a text.
    let body = toml::to_string(&table).unwrap_or_default();
    format!("{HEADER}{body}")
}

/// Writes the file whole: the text goes into a file of this process next to it, written through to the
/// disk, which then takes its name, so a crash, a full disk, a loss of power or another WebCyclone that
/// writes at the same time leaves either the old file or a new one, never a part of one. The first try is made now
/// (it waits for the disk: not on the thread that draws); a write the system refused this process is done again with
/// `patience`, and a newer write of the set takes its place (docs/decisions/0114).
///
/// `order` has the number of the newest write that is on the disk: the writes go on threads of their own, and the last
/// one of the run may overtake one that is still on its way, which then writes nothing.
pub(crate) fn write(
    file: &Path,
    text: &str,
    number: u64,
    order: &Arc<Mutex<u64>>,
    patience: Patience,
) -> Written<()> {
    // Of this process and of this write: two applications of one process, as in the tests, never share it.
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let own = WRITES.fetch_add(1, Ordering::Relaxed);
    let partial = file.with_extension(format!("toml.{}.{own}.partial", std::process::id()));
    let (target, bytes) = (file.to_owned(), text.as_bytes().to_owned());
    let order = order.clone();
    writes::write(file, Place::Data, Kind::Whole, patience, None, move || {
        let mut newest = order.lock().unwrap_or_else(PoisonError::into_inner);
        if number < *newest {
            return Ok(());
        }
        webcyclone_core::write_whole(&target, &partial, &bytes)?;
        *newest = number;
        Ok(())
    })
}

fn project(table: &Table) -> Option<ProjectState> {
    let root = absolute(table.get("root")?)?;
    let list = |key: &str| {
        let list = table.get(key).and_then(Value::as_array).map(Vec::as_slice);
        list.unwrap_or_default().iter().filter_map(Value::as_table)
    };
    let places = list("place").filter_map(kept::place).collect();
    let windows = table.get("tool-windows").and_then(Value::as_array);
    let windows = windows.map(Vec::as_slice).unwrap_or_default().iter();
    let windows: Vec<String> = windows
        .filter_map(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect();
    let over = windows.len().saturating_sub(KNOWN_WINDOWS);
    let windows = windows[over..].to_vec();
    let window = table
        .get("window")
        .and_then(Value::as_table)
        .and_then(window);
    let trees = list("tree").filter_map(tree);
    let trees = trees.take(KNOWN_WINDOWS).collect();
    let content_tabs = list("content-tab").filter_map(content_tab);
    let content_tabs = content_tabs.take(KNOWN_WINDOWS).collect();
    let file_types = list("file-type").filter_map(file_type);
    let file_types = file_types.take(FILE_TYPES).collect();
    let is_edited = |table: &Table| table.get("edited").and_then(Value::as_bool) == Some(true);
    let recent = list("recent-file").filter_map(|table| {
        let place = place_in_file(table)?;
        Some(RecentFile {
            path: place.path,
            caret: place.position,
            is_edited: is_edited(table),
        })
    });
    let spots = list("spot").filter_map(|table| {
        Some(Spot {
            place: place_in_file(table)?,
            is_edited: is_edited(table),
        })
    });
    let mut spots: Vec<_> = spots.collect();
    spots.drain(..spots.len().saturating_sub(SPOTS_LIMIT));
    let ways = |key: &str| {
        let mut places: Vec<_> = list(key).filter_map(place_in_file).collect();
        // The next place is the last one.
        places.drain(..places.len().saturating_sub(BACK_LIMIT));
        places
    };
    let history = KeptHistory {
        recent: recent.take(RECENT_LIMIT).collect(),
        back: ways("back"),
        forward: ways("forward"),
        spots,
        here: table
            .get("here")
            .and_then(Value::as_table)
            .and_then(place_in_file),
    };
    Some(ProjectState {
        root,
        tabs: tabs_of(table),
        places,
        arrangement: kept::read(table.get("layout")),
        documentation: table.get("documentation").and_then(size),
        windows,
        window,
        trees,
        content_tabs,
        file_types,
        history,
    })
}

fn project_table(state: &ProjectState) -> Option<Table> {
    let mut table = Table::new();
    table.insert("root".into(), path_value(&state.root)?);
    table.extend(tabs_table(&state.tabs));
    if let Some(window) = &state.window {
        table.insert("window".into(), Value::Table(window_table(window)));
    }
    let places = state.places.iter().map(kept::place_table);
    table.insert(
        "place".into(),
        Value::Array(places.map(Value::Table).collect()),
    );
    if let Some(layout) = kept::written(&state.arrangement) {
        table.insert("layout".into(), layout);
    }
    if let Some([width, height]) = state.documentation {
        let size = [("width", width), ("height", height)];
        let size = size.map(|(side, size)| (side.to_owned(), Value::Float(size.into())));
        table.insert("documentation".into(), Value::Table(Table::from_iter(size)));
    }
    let windows = state.windows.iter().map(|id| Value::String(id.clone()));
    table.insert("tool-windows".into(), Value::Array(windows.collect()));
    let trees = state.trees.iter().take(KNOWN_WINDOWS).map(tree_table);
    table.insert(
        "tree".into(),
        Value::Array(trees.map(Value::Table).collect()),
    );
    let content_tabs = state.content_tabs.iter().take(KNOWN_WINDOWS);
    let content_tabs = content_tabs.map(content_tab_table).map(Value::Table);
    table.insert("content-tab".into(), Value::Array(content_tabs.collect()));
    if !state.file_types.is_empty() {
        let types = state.file_types.iter().take(FILE_TYPES);
        let types = types.map(file_type_table).map(Value::Table);
        table.insert("file-type".into(), Value::Array(types.collect()));
    }
    let history = &state.history;
    let place = |path: &str, position, is_edited| {
        let mut table = place_in_file_table(path, position);
        if is_edited {
            table.insert("edited".into(), Value::Boolean(true));
        }
        Value::Table(table)
    };
    let recent = history.recent.iter();
    let recent = recent.map(|file| place(&file.path, file.caret, file.is_edited));
    let spots = history.spots.iter();
    let spots = spots.map(|spot| place(&spot.place.path, spot.place.position, spot.is_edited));
    let way = |places: &[places::Place]| -> Vec<Value> {
        let places = places.iter();
        places
            .map(|at| place(&at.path, at.position, false))
            .collect()
    };
    for (key, places) in [
        ("recent-file", recent.collect()),
        ("back", way(&history.back)),
        ("forward", way(&history.forward)),
        ("spot", spots.collect()),
    ] {
        if !places.is_empty() {
            table.insert(key.into(), Value::Array(places));
        }
    }
    if let Some(here) = &history.here {
        let here = place_in_file_table(&here.path, here.position);
        table.insert("here".into(), Value::Table(here));
    }
    Some(table)
}

/// A place in a file of the project: a name that is none of the project is left out.
fn place_in_file(table: &Table) -> Option<places::Place> {
    let path = table.get("path")?.as_str()?;
    is_of_the_project(path).then(|| places::Place::new(path, position(table)))
}

fn place_in_file_table(path: &str, position: Position) -> Table {
    let mut table = Table::new();
    table.insert("path".into(), Value::String(path.to_owned()));
    insert_position(&mut table, position);
    table
}

/// The line and the column of an entry, 0 for one that is not there.
fn position(table: &Table) -> Position {
    let number = |key| {
        let number = table.get(key).and_then(Value::as_integer).unwrap_or(0);
        u32::try_from(number).unwrap_or(0)
    };
    Position::new(number("line"), number("character"))
}

fn insert_position(table: &mut Table, position: Position) {
    for (key, number) in [("line", position.line), ("character", position.character)] {
        table.insert(key.into(), Value::Integer(number.into()));
    }
}

/// The tab of the content a tool window showed: a window or a tab without an id is left out.
fn content_tab(table: &Table) -> Option<ContentTabState> {
    let text = |key: &str| table.get(key)?.as_str().filter(|text| !text.is_empty());
    Some(ContentTabState {
        window: text("window")?.to_owned(),
        tab: text("tab")?.to_owned(),
    })
}

fn content_tab_table(state: &ContentTabState) -> Table {
    let mut table = Table::new();
    table.insert("window".into(), Value::String(state.window.clone()));
    table.insert("tab".into(), Value::String(state.tab.clone()));
    table
}

/// The type of a file: one without a name or a language is left out. A language that is not there any more colors nothing.
fn file_type(table: &Table) -> Option<FileTypeState> {
    let text = |key: &str| table.get(key)?.as_str().filter(|text| !text.is_empty());
    Some(FileTypeState {
        path: text("path")?.to_owned(),
        language: text("language")?.to_owned(),
    })
}

fn file_type_table(state: &FileTypeState) -> Table {
    let mut table = Table::new();
    table.insert("path".into(), Value::String(state.path.clone()));
    table.insert("language".into(), Value::String(state.language.clone()));
    table
}

/// A tree of a tool window: ids that are not texts are left out, and more of them than are kept.
fn tree(table: &Table) -> Option<TreeState> {
    let window = table.get("window")?.as_str()?;
    if window.is_empty() {
        return None;
    }
    let ids = |key: &str| -> Vec<String> {
        let ids = table.get(key).and_then(Value::as_array).map(Vec::as_slice);
        let ids = ids.unwrap_or_default().iter().filter_map(Value::as_str);
        ids.take(KEPT_NODES).map(str::to_owned).collect()
    };
    let selected = table.get("selected").and_then(Value::as_str);
    Some(TreeState {
        window: window.to_owned(),
        tree: KeptTree {
            expanded: ids("expanded"),
            collapsed: ids("collapsed"),
            selected: selected.map(str::to_owned),
        },
    })
}

fn tree_table(state: &TreeState) -> Table {
    let ids = |ids: &[String]| {
        let ids = ids.iter().take(KEPT_NODES);
        Value::Array(ids.map(|id| Value::String(id.clone())).collect())
    };
    let mut table = Table::new();
    table.insert("window".into(), Value::String(state.window.clone()));
    table.insert("expanded".into(), ids(&state.tree.expanded));
    table.insert("collapsed".into(), ids(&state.tree.collapsed));
    if let Some(selected) = &state.tree.selected {
        table.insert("selected".into(), Value::String(selected.clone()));
    }
    table
}

/// The tabs that a table has under `tab`, `active-tab` and `splits`, and the other way round.
pub(crate) fn tabs_of(table: &Table) -> TabPlaces {
    let tabs = table.get("tab").and_then(Value::as_array);
    let tabs = tabs.map(Vec::as_slice).unwrap_or_default().iter();
    let tabs = tabs.filter_map(Value::as_table).filter_map(tab);
    let active = table.get("active-tab").and_then(Value::as_str);
    TabPlaces {
        tabs: tabs.take(TABS).collect(),
        active: active.map(str::to_owned),
        splits: splits(table.get("splits")),
    }
}

pub(crate) fn tabs_table(places: &TabPlaces) -> Table {
    let mut table = Table::new();
    if let Some(active) = &places.active {
        table.insert("active-tab".into(), Value::String(active.clone()));
    }
    let tabs = places.tabs.iter().take(TABS).map(tab_table);
    table.insert("tab".into(), Value::Array(tabs.map(Value::Table).collect()));
    let splits = places.splits.as_ref();
    if let Some(splits) = splits.and_then(|splits| splits_table(splits, 0)) {
        table.insert("splits".into(), Value::Table(splits));
    }
    table
}

fn tab(table: &Table) -> Option<TabPlace> {
    let path = table.get("path")?.as_str()?;
    // Whether it is a file of the project is decided when it is opened; an absolute name never is.
    if path.is_empty() || Path::new(path).is_absolute() {
        return None;
    }
    Some(TabPlace {
        path: path.to_owned(),
        caret: position(table),
        scroll: (scroll(table.get("scroll-x")), scroll(table.get("scroll-y"))),
        is_pinned: table.get("pinned").and_then(Value::as_bool) == Some(true),
    })
}

fn tab_table(tab: &TabPlace) -> Table {
    let mut table = Table::new();
    table.insert("path".into(), Value::String(tab.path.clone()));
    insert_position(&mut table, tab.caret);
    table.insert(
        "scroll-x".into(),
        Value::Float(0. - f64::from(tab.scroll.0)),
    );
    table.insert(
        "scroll-y".into(),
        Value::Float(0. - f64::from(tab.scroll.1)),
    );
    if tab.is_pinned {
        table.insert("pinned".into(), Value::Boolean(true));
    }
    table
}

/// The splits, when all of them can be read: a part of them would put the tabs together in another way.
fn splits(value: Option<&Value>) -> Option<Kept<TabPlace>> {
    let mut left = TABS;
    let splits = split(value?.as_table()?, 0, &mut left)?;
    matches!(splits, Kept::Division { .. }).then_some(splits)
}

/// A group of tabs or a room divided in two. `left`: how many tabs there may be more.
fn split(table: &Table, depth: usize, left: &mut usize) -> Option<Kept<TabPlace>> {
    if depth > DEPTH {
        return None;
    }
    let Some(axis) = table.get("axis") else {
        let mut tabs: Vec<TabPlace> = Vec::new();
        let list = table.get("tab").and_then(Value::as_array)?;
        for place in list.iter().filter_map(Value::as_table).filter_map(tab) {
            // A group has one tab of a file.
            if *left > 0 && !tabs.iter().any(|known| known.path == place.path) {
                *left -= 1;
                tabs.push(place);
            }
        }
        let front = table.get("front").and_then(Value::as_integer);
        let current = table.get("current").and_then(Value::as_bool);
        return Some(Kept::Group {
            tabs,
            front: front.and_then(|at| usize::try_from(at).ok()).unwrap_or(0),
            is_current: current.unwrap_or(false),
        });
    };
    let axis = match axis.as_str()? {
        "row" => Axis::Row,
        "column" => Axis::Column,
        _ => return None,
    };
    let mut half = |key: &str| {
        let half = table.get(key)?.as_table()?;
        split(half, depth + 1, left).map(Box::new)
    };
    Some(Kept::Division {
        axis,
        first: half("first")?,
        second: half("second")?,
        share: table.get("share").and_then(number).unwrap_or(0.5),
    })
}

/// `None`: deeper than what is read.
fn splits_table(splits: &Kept<TabPlace>, depth: usize) -> Option<Table> {
    if depth > DEPTH {
        return None;
    }
    let mut table = Table::new();
    match splits {
        Kept::Group {
            tabs,
            front,
            is_current,
        } => {
            let tabs = tabs.iter().map(tab_table).map(Value::Table);
            table.insert("tab".into(), Value::Array(tabs.collect()));
            let front = i64::try_from(*front).unwrap_or(0);
            table.insert("front".into(), Value::Integer(front));
            table.insert("current".into(), Value::Boolean(*is_current));
        }
        Kept::Division {
            axis,
            share,
            first,
            second,
        } => {
            let axis = match axis {
                Axis::Row => "row",
                Axis::Column => "column",
            };
            table.insert("axis".into(), Value::String(axis.into()));
            table.insert("share".into(), Value::Float(f64::from(*share)));
            for (key, half) in [("first", first), ("second", second)] {
                let half = splits_table(half, depth + 1)?;
                table.insert(key.into(), Value::Table(half));
            }
        }
    }
    Some(table)
}

/// A scroll is 0 or less in the file, as the release on GPUI writes it; anything else is no scroll.
fn scroll(value: Option<&Value>) -> f32 {
    let number = value.and_then(number).unwrap_or(0.);
    if number <= 0. { 0. - number } else { 0. }
}

fn window(table: &Table) -> Option<WindowPlace> {
    let number = |key| table.get(key).and_then(number);
    let (width, height) = (number("width")?, number("height")?);
    if width <= 0. || height <= 0. {
        return None;
    }
    Some(WindowPlace {
        bounds: Rect::new(number("x")?, number("y")?, width, height),
        display: table
            .get("display")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

fn window_table(window: &WindowPlace) -> Table {
    let bounds = window.bounds;
    let mut table = Table::new();
    for (key, number) in [
        ("x", bounds.x),
        ("y", bounds.y),
        ("width", bounds.width),
        ("height", bounds.height),
    ] {
        table.insert(key.into(), Value::Float(number.into()));
    }
    if let Some(display) = &window.display {
        table.insert("display".into(), Value::String(display.clone()));
    }
    table
}

/// A finite number, written as an integer or not; not beyond what a window could measure.
fn size(value: &Value) -> Option<[f32; 2]> {
    let table = value.as_table()?;
    let side = |side| table.get(side).and_then(number);
    Some([side("width")?, side("height")?])
}

fn number(value: &Value) -> Option<f32> {
    let number = match value {
        Value::Float(number) => *number,
        Value::Integer(number) => *number as f64,
        _ => return None,
    };
    (number.is_finite() && number.abs() <= 1e6).then_some(number as f32)
}

fn absolute(value: &Value) -> Option<PathBuf> {
    let path = Path::new(value.as_str()?);
    path.is_absolute().then(|| path.to_owned())
}

/// A path that TOML can hold: of a name that is not UTF-8 there is no text, and the project is not
/// remembered.
fn path_value(path: &Path) -> Option<Value> {
    path.to_str().map(|path| Value::String(path.to_owned()))
}

#[cfg(test)]
mod tests {
    /// docs/decisions/0073: the set moves from the directory of the settings by this name.
    #[test]
    fn rs3_sec2_the_set_is_among_the_files_that_move() {
        assert!(webcyclone_core::MOVED_DATA.contains(&super::FILE));
    }

    use webcyclone_core::api::tool_windows::Dock;

    use super::*;
    use crate::shell::places::{HalfState, Shown, Slot, ViewMode};

    fn state(root: &str) -> ProjectState {
        ProjectState {
            root: root.into(),
            tabs: TabPlaces {
                tabs: vec![TabPlace {
                    path: "src/main.ts".into(),
                    caret: Position::new(3, 4),
                    scroll: (2., 120.5),
                    is_pinned: true,
                }],
                active: Some("src/main.ts".into()),
                splits: None,
            },
            places: vec![PlaceState {
                location: Dock::Bottom,
                is_open: true,
                size: 210.,
                front: Some("lsp.problems".into()),
            }],
            arrangement: Arrangement {
                orders: vec![(Slot::second(Dock::Left), vec!["acme.todo.list".into()])],
                seconds: vec![HalfState {
                    slot: Slot::second(Dock::Left),
                    is_open: true,
                    front: Some("acme.todo.list".into()),
                }],
                shares: vec![(Dock::Left, 0.625)],
                modes: vec![Shown {
                    id: "terminal.terminal".into(),
                    mode: ViewMode::Window,
                    is_open: true,
                    bounds: Some([100., 80., 700., 400.]),
                }],
                sizes: vec![("git.log".into(), 320.5)],
                names_width: Some(72.),
            },
            documentation: Some([640., 320.5]),
            windows: vec!["project-tree.tree".into(), "acme.todo.list".into()],
            window: Some(WindowPlace {
                bounds: Rect::new(10., 20., 1200., 800.),
                display: Some("display".into()),
            }),
            // The root of the project is the element "" (docs/decisions/0140).
            trees: vec![TreeState {
                window: "project-tree.project".into(),
                tree: KeptTree {
                    expanded: vec!["".into(), "src".into()],
                    collapsed: vec!["dist".into()],
                    selected: Some("src/main.ts".into()),
                },
            }],
            // The window Git showed its console (docs/decisions/0150).
            content_tabs: vec![ContentTabState {
                window: "git.log".into(),
                tab: "console".into(),
            }],
            file_types: vec![FileTypeState {
                path: "src/a.foo".into(),
                language: "typescript".into(),
            }],
            history: KeptHistory {
                recent: vec![
                    recent_at("src/main.ts", 3, 4, true),
                    recent_at("src/a.ts", 41, 0, false),
                ],
                back: vec![at("src/b.ts", 7, 1), at("src/a.ts", 41, 0)],
                forward: vec![at("src/c.ts", 0, 9)],
                spots: vec![
                    spot_at("src/c.ts", 0, false),
                    spot_at("src/main.ts", 3, true),
                ],
                here: Some(at("src/main.ts", 3, 4)),
            },
        }
    }

    fn at(path: &str, line: u32, character: u32) -> places::Place {
        places::Place::new(path, Position::new(line, character))
    }

    fn recent_at(path: &str, line: u32, character: u32, is_edited: bool) -> RecentFile {
        RecentFile {
            path: path.to_owned(),
            caret: Position::new(line, character),
            is_edited,
        }
    }

    fn spot_at(path: &str, line: u32, is_edited: bool) -> Spot {
        Spot {
            place: at(path, line, 0),
            is_edited,
        }
    }

    /// N3, REL-3: the history is read as it was written, an entry that is no place of a file of the project is left out,
    /// and there is no more of it than its limits: the last places, the first files.
    #[test]
    fn n3_rel3_the_history_is_kept() {
        let left = state("/work/a");
        let read = project(&text_of_project(&left).parse().unwrap());
        assert_eq!(read.map(|read| read.history), Some(left.history));
        let nothing = text_of_project(&ProjectState::new("/work/a".into()));
        for key in ["recent-file", "back", "spot"] {
            assert!(!nothing.contains(key), "{key}");
        }

        let broken = "root = \"/work/a\"\nhere = { path = \"../out.ts\" }\nforward = 3\n\
             recent-file = [{ path = \"/etc/hosts\" }, { line = 1 }, 3, { path = \"\" }, { path = \"a/../../b\" }, \
             { path = \"b.ts\", line = -1, character = \"x\" }]\n\
             back = [{ path = \"a.ts\", line = 2 }, { path = 7 }]\n\
             spot = [{ path = \"/a.ts\" }, { path = \"a.ts\", line = 3, edited = 1 }]\n";
        let read = project(&broken.parse().unwrap()).unwrap().history;
        let expected = KeptHistory {
            recent: vec![recent_at("b.ts", 0, 0, false)],
            back: vec![at("a.ts", 2, 0)],
            spots: vec![spot_at("a.ts", 3, false)],
            ..KeptHistory::default()
        };
        assert_eq!(read, expected);

        let many = |count: usize| (0..count as u32).map(|n| at("a.ts", n, 0)).collect();
        let mut left = left_with(many(RECENT_LIMIT + 5), many(BACK_LIMIT + 5));
        left.history.forward = many(BACK_LIMIT + 7);
        let read = project(&text_of_project(&left).parse().unwrap());
        let read = read.unwrap().history;
        assert_eq!(read.recent, left.history.recent[..RECENT_LIMIT]);
        assert_eq!(read.back, left.history.back[5..], "the next ones");
        assert_eq!(read.forward, left.history.forward[7..]);
        assert_eq!(read.spots, left.history.spots[5..], "the last ones");
    }

    /// N29, REL-3: the size of the documentation is read as it was written; something that is no size is left out.
    #[test]
    fn n29_rel3_the_size_of_the_documentation_is_kept() {
        let left = state("/work/a");
        let text = text_of_project(&left);
        let read = project(&text.parse().unwrap()).unwrap();
        assert_eq!(read.documentation, Some([640., 320.5]));
        let nothing = text_of_project(&ProjectState::new("/work/a".into()));
        assert!(!nothing.contains("documentation"));
        for wrong in [
            "3",
            "{ width = 640 }",
            "{ width = nan, height = 2 }",
            "[640, 320]",
        ] {
            let text = format!("root = \"/work/a\"\ndocumentation = {wrong}\n");
            let read = project(&text.parse().unwrap()).unwrap();
            assert_eq!(read.documentation, None, "{wrong}");
        }
    }

    fn left_with(recent: Vec<places::Place>, back: Vec<places::Place>) -> ProjectState {
        let recent = recent.into_iter().map(|place| RecentFile {
            path: place.path,
            caret: place.position,
            is_edited: true,
        });
        let spots = back.iter().map(|place| Spot {
            place: place.clone(),
            is_edited: true,
        });
        let history = KeptHistory {
            recent: recent.collect(),
            spots: spots.collect(),
            back,
            ..KeptHistory::default()
        };
        ProjectState {
            history,
            ..ProjectState::new("/work/a".into())
        }
    }

    /// N3, REL-3: a set that is too big loses the places of the closed projects before any project, and then the ones of
    /// the open projects before the file is given up.
    #[test]
    fn n3_rel3_the_places_go_first_when_the_set_is_too_big() {
        let long = |n: usize| {
            at(
                &format!("packages/web-client/src/features/checkout/components/step-{n:03}.tsx"),
                1234,
                56,
            )
        };
        let with = |n: usize| ProjectState {
            root: format!("/work/{n:02}").into(),
            ..left_with(
                (0..RECENT_LIMIT).map(long).collect(),
                (0..3 * BACK_LIMIT).map(long).collect(),
            )
        };
        let mut saved = Saved {
            open: vec![with(0).root, with(1).root],
            active: None,
            projects: (0..REMEMBERED).map(with).collect(),
            ..Saved::default()
        };
        assert!(whole_text(&saved).len() as u64 > LARGEST, "it is too big");
        let Read::Saved(read) = parse(&text(&saved)) else {
            panic!("the file is read");
        };
        assert_eq!(read.projects.len(), REMEMBERED, "no project is forgotten");
        for (at, state) in read.projects.iter().enumerate() {
            let back = if at < 2 { BACK_LIMIT } else { 0 };
            let history = &state.history;
            assert_eq!((history.recent.len(), history.back.len()), (50, back));
            assert_eq!(history.spots.len(), back);
        }

        saved.open = saved.projects.iter().map(|one| one.root.clone()).collect();
        let written = text(&saved);
        assert!(written.len() as u64 <= LARGEST, "{} bytes", written.len());
        let Read::Saved(read) = parse(&written) else {
            panic!("the file is read");
        };
        assert_eq!(read.projects.len(), REMEMBERED);
        assert!(!read.projects[0].history.recent.is_empty());
    }

    /// E52, REL-3: the types of the files are read as they were written, an entry without a name or a language is left out,
    /// and there are no more of them than the limit, in the file and in the text of a set that is too big.
    #[test]
    fn e52_rel3_the_types_of_the_files_are_kept() {
        let left = state("/work/a");
        let read = project(&text_of_project(&left).parse().unwrap());
        assert_eq!(read.map(|read| read.file_types), Some(left.file_types));
        let nothing = ProjectState::new("/work/a".into());
        assert!(!text_of_project(&nothing).contains("file-type"));
        let broken = "root = \"/work/a\"\nfile-type = [{ path = \"a\" }, { language = \"css\" }, 3, \
             { path = \"\", language = \"css\" }, { path = \"b\", language = \"css\" }]\n";
        let read = project(&broken.parse().unwrap()).unwrap().file_types;
        let paths: Vec<_> = read.iter().map(|one| one.path.as_str()).collect();
        assert_eq!(paths, ["b"]);

        let many = (0..FILE_TYPES + 50).map(|n| FileTypeState {
            path: format!("packages/web-client/src/features/checkout/components/step-{n:03}.foo"),
            language: "typescriptreact".into(),
        });
        let many: Vec<_> = many.collect();
        let with = |root: String| ProjectState {
            file_types: many.clone(),
            ..ProjectState::new(root.into())
        };
        let read = project(&text_of_project(&with("/work/a".into())).parse().unwrap());
        assert_eq!(read.map(|read| read.file_types.len()), Some(FILE_TYPES));
        let projects: Vec<_> = (0..REMEMBERED)
            .map(|n| with(format!("/work/{n}")))
            .collect();
        let saved = Saved {
            open: projects.iter().map(|state| state.root.clone()).collect(),
            active: None,
            projects,
            ..Saved::default()
        };
        assert!(whole_text(&saved).len() as u64 > LARGEST, "it is too big");
        assert!(text(&saved).len() as u64 <= LARGEST);
    }

    /// UI-25, REL-3 (docs/decisions/0150): the tab of the content a window showed is kept by the ids of the window and
    /// of the tab; an entry without one of them, or with one that is not a text, is left out.
    #[test]
    fn rs3_ui25_rel3_a_tab_of_the_content_is_kept_by_its_ids() {
        let text = "version = 1\n[[project]]\nroot = \"/work/a\"\ncontent-tab = [\
             { window = \"git.log\", tab = \"console\" }, { window = \"git.log\" }, { tab = \"console\" }, \
             { window = \"\", tab = \"console\" }, { window = \"git.log\", tab = 3 }]\n";
        let Read::Saved(saved) = parse(text) else {
            panic!("{text}");
        };
        let kept = [ContentTabState {
            window: "git.log".into(),
            tab: "console".into(),
        }];
        assert_eq!(saved.projects[0].content_tabs, kept);
        let written = text_of_project(&saved.projects[0]);
        assert!(
            written.contains("[[content-tab]]") || written.contains("content-tab = ["),
            "{written}"
        );
        assert_eq!(written.matches("console").count(), 1, "{written}");
    }

    /// REL-3, UI-13 (docs/decisions/0140): a tree keeps no more than its limit of expanded elements and collapsed
    /// ones; one without the id of its window, or with ids that are not texts, loses what is not right.
    #[test]
    fn rs3_ui13_rel3_a_tree_of_the_set_has_a_limit() {
        let ids: Vec<String> = (0..KEPT_NODES + 50).map(|n| format!("\"d{n}\"")).collect();
        let ids = ids.join(", ");
        let text = format!(
            "version = 1\n[[project]]\nroot = \"/work/a\"\ntree = [\
             {{ window = \"project-tree.project\", expanded = [{ids}], collapsed = [{ids}, 3] }}, \
             {{ expanded = [\"src\"] }}, {{ window = \"\", selected = \"a\" }}]\n"
        );
        let Read::Saved(saved) = parse(&text) else {
            panic!("{text}");
        };
        let trees = &saved.projects[0].trees;
        assert_eq!(trees.len(), 1, "{trees:?}");
        assert_eq!(trees[0].tree.expanded.len(), KEPT_NODES);
        assert_eq!(trees[0].tree.expanded[0], "d0");
        assert_eq!(trees[0].tree.collapsed.len(), KEPT_NODES);
        assert_eq!(trees[0].tree.selected, None);
        let mut many = saved.projects[0].clone();
        many.trees[0]
            .tree
            .expanded
            .extend((0..10).map(|n| format!("more{n}")));
        let written = text_of_project(&many);
        assert_eq!(written.matches("\"d").count(), 2 * KEPT_NODES, "{written}");
    }

    fn text_of_project(state: &ProjectState) -> String {
        let table = project_table(state).unwrap();
        toml::to_string(&table).unwrap()
    }

    fn group(paths: &[&str], front: usize, is_current: bool) -> Kept<TabPlace> {
        let tab = |(at, path): (usize, &&str)| TabPlace {
            path: (*path).into(),
            caret: Position::new(at as u32 + 1, 2),
            scroll: (0., 18.5),
            is_pinned: at == 0,
        };
        Kept::Group {
            tabs: paths.iter().enumerate().map(tab).collect(),
            front,
            is_current,
        }
    }

    fn division(axis: Axis, share: f32, halves: [Kept<TabPlace>; 2]) -> Kept<TabPlace> {
        let [first, second] = halves.map(Box::new);
        Kept::Division {
            axis,
            share,
            first,
            second,
        }
    }

    /// E26, REL-3: the splits are read as they were written, with a caret and a scroll for each tab; without them the file
    /// says nothing of them.
    #[test]
    fn e26_rel3_the_splits_are_read_back_as_they_were_written() {
        let below = division(
            Axis::Column,
            0.25,
            [
                group(&["b.ts"], 0, true),
                group(&["a.ts", "c.ts"], 1, false),
            ],
        );
        let splits = division(Axis::Row, 0.5, [group(&["a.ts"], 0, false), below]);
        let mut left = state("/work/a");
        assert!(!text_of_project(&left).contains("splits"));
        left.tabs.splits = Some(splits);
        let read = project(&text_of_project(&left).parse().unwrap());
        assert_eq!(read, Some(left));
    }

    /// E26: splits that somebody broke by hand are none, and the tabs open without them; what can be a mistake of one tab
    /// is left out.
    #[test]
    fn e26_rel3_broken_splits_are_none() {
        let read = |splits: &str| {
            let text =
                format!("root = \"/work/a\"\ntab = [{{ path = \"a.ts\" }}]\nsplits = {splits}\n");
            let read = project(&text.parse().unwrap()).expect("the project is read");
            assert_eq!(read.tabs.tabs.len(), 1);
            read.tabs.splits
        };
        let half = "{ tab = [{ path = \"a.ts\" }, { path = \"a.ts\" }, { path = \"/etc/x\" }, 3], front = -1 }";
        let whole = format!("{{ axis = \"row\", first = {half}, second = {half} }}");
        let Some(Kept::Division { share, first, .. }) = read(&whole) else {
            panic!("the splits are read");
        };
        assert_eq!(share, 0.5);
        let Kept::Group { tabs, front, .. } = *first else {
            panic!("a group");
        };
        let paths: Vec<_> = tabs.iter().map(|tab| tab.path.as_str()).collect();
        assert_eq!((paths, front), (vec!["a.ts"], 0));
        for broken in [
            "3".to_owned(),
            half.to_owned(),
            format!("{{ axis = \"row\", first = {half} }}"),
            format!("{{ axis = \"depth\", first = {half}, second = {half} }}"),
            format!("{{ axis = \"row\", first = {{}}, second = {half} }}"),
        ] {
            assert_eq!(read(&broken), None, "{broken}");
        }
    }

    /// E26: splits deeper than what is read are not written, and a file with them does not make the reading go deep.
    #[test]
    fn e26_rel3_the_depth_of_the_splits_has_a_limit() {
        let nested = |depth: usize| {
            (0..depth).fold(group(&["a.ts"], 0, true), |inner, _| {
                division(Axis::Row, 0.5, [group(&["b.ts"], 0, false), inner])
            })
        };
        assert!(splits_table(&nested(DEPTH), 0).is_some());
        assert_eq!(splits_table(&nested(DEPTH + 1), 0), None);
        let leaf = "{ tab = [{ path = \"a.ts\" }] }";
        let written = |depth: usize| {
            let text = (0..depth).fold(leaf.to_owned(), |inner, _| {
                format!("{{ axis = \"row\", first = {leaf}, second = {inner} }}")
            });
            let table: Table = format!("splits = {text}").parse().unwrap();
            splits(table.get("splits")).is_some()
        };
        assert!(written(DEPTH));
        assert!(!written(DEPTH + 1));
    }

    /// REL-3: what is written is read back the same.
    #[test]
    fn rs3_rel3_the_file_of_the_set_is_read_back_as_it_was_written() {
        let saved = Saved {
            open: vec!["/work/a".into(), "/work/b".into()],
            active: Some("/work/b".into()),
            projects: vec![state("/work/a"), ProjectState::new("/work/b".into())],
            ..Saved::default()
        };
        let text = text(&saved);
        assert_eq!(parse(&text), Read::Saved(saved), "{text}");
        assert!(!text.contains("let "), "no text of a document");
    }

    /// REL-3: a broken file, an empty one, one without a version, of another version or of a newer one is
    /// not taken; entries of a wrong kind and names outside of the projects are left out.
    #[test]
    fn rs3_rel3_a_file_that_is_not_the_set_gives_nothing_of_it() {
        let unreadable = |text: &str| matches!(parse(text), Read::Unreadable(_));
        assert!(unreadable(""), "empty");
        assert!(unreadable("  \n"), "only spaces");
        assert!(unreadable("version = 1\nopen = ["), "not TOML");
        assert!(unreadable("open = []"), "no version");
        assert!(unreadable("version = 0"), "a version before the first");
        assert!(
            unreadable("version = \"1\""),
            "a version that is not a number"
        );
        assert_eq!(parse("version = 2\nwhatever = 1"), Read::Newer(2));

        let text = r#"
            version = 1
            open = ["/work/a", "relative", 5, "/work/a", "/work/b"]
            active = "relative"
            [[project]]
            root = "/work/a"
            tab = [
                { path = "../outside.ts" },
                { path = "/etc/passwd" },
                { path = "" },
                { path = "src/a.ts", line = -4, character = 1e30, scroll-y = inf, scroll-x = 5 },
                { path = 3 },
            ]
            place = [{ location = "top", open = true }, { location = "left", open = "yes" }]
            window = { x = 0, y = 0, width = -1, height = 10 }
            [[project]]
            root = "relative"
            [[project]]
            whatever = 1
        "#;
        let Read::Saved(saved) = parse(text) else {
            panic!("a file with entries of wrong kinds is read");
        };
        assert_eq!(saved.open, [PathBuf::from("/work/a"), "/work/b".into()]);
        assert_eq!(saved.active, None);
        assert_eq!(saved.projects.len(), 1);
        let project = &saved.projects[0];
        let paths: Vec<_> = project.tabs.tabs.iter().map(|tab| &tab.path).collect();
        // `..` is refused when the tab is opened: its name is a name of the project only then.
        assert_eq!(paths, ["../outside.ts", "src/a.ts"]);
        let tab = &project.tabs.tabs[1];
        assert_eq!(tab.caret, Position::new(0, 0));
        assert_eq!(tab.scroll, (0., 0.));
        assert!(project.places.is_empty());
        assert_eq!(project.window, None);
    }

    /// REL-3: two writers at the same time, as two processes of WebCyclone, never leave a part of a file:
    /// whoever reads finds the whole text of one of them, and the file is the one of the last writer.
    #[test]
    fn rs3_rel3_two_writers_never_leave_a_part_of_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join(FILE);
        let texts: Vec<String> = ["a", "b"]
            .iter()
            .map(|name| {
                let projects = (0..REMEMBERED).map(|index| state(&format!("/{name}/{index}")));
                text(&Saved {
                    open: Vec::new(),
                    active: None,
                    projects: projects.collect(),
                    ..Saved::default()
                })
            })
            .collect();
        let order = Arc::default();
        std::thread::scope(|scope| {
            for text in &texts {
                let file = &file;
                let order = &order;
                scope.spawn(move || {
                    for _ in 0..200 {
                        let write = write(file, text, 1, order, Patience::Again);
                        futures_lite::future::block_on(write).unwrap();
                    }
                });
            }
            scope.spawn(|| {
                for _ in 0..400 {
                    if let Ok(read) = fs::read_to_string(&file) {
                        assert!(
                            texts.contains(&read),
                            "a part of a file: {} bytes",
                            read.len()
                        );
                    }
                }
            });
        });
        let write = |text: &str, number| {
            let write = write(&file, text, number, &order, Patience::Again);
            futures_lite::future::block_on(write).unwrap();
        };
        write(&texts[1], 3);
        // A write that was on its way for longer than a newer one writes nothing.
        write(&texts[0], 2);
        assert_eq!(fs::read_to_string(&file).unwrap(), texts[1]);
        let left: Vec<_> = fs::read_dir(directory.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "no file of a write is left: {left:?}");
    }

    /// REL-3: the file has at most so many projects and tabs.
    #[test]
    fn rs3_rel3_the_file_of_the_set_has_a_limit() {
        let many: Vec<_> = (0..REMEMBERED + 10)
            .map(|index| state(&format!("/work/{index}")))
            .collect();
        let saved = Saved {
            open: many.iter().map(|state| state.root.clone()).collect(),
            active: None,
            projects: many,
            ..Saved::default()
        };
        let Read::Saved(read) = parse(&text(&saved)) else {
            panic!("read");
        };
        assert_eq!(read.projects.len(), REMEMBERED);
        assert_eq!(read.open.len(), REMEMBERED);
    }

    /// REL-3: the application never writes a set it would not read: the projects closed longest ago are
    /// forgotten first, the open ones and their tabs stay as long as they fit (docs/decisions/0044).
    #[test]
    fn rs3_rel3_the_file_written_is_never_bigger_than_the_one_read() {
        let tab = |n: usize| TabPlace {
            path: format!(
                "packages/web-client/src/features/checkout/components/step-{n:03}/index.tsx"
            ),
            caret: Position::new(1234, 56),
            scroll: (0., 45678.5),
            is_pinned: true,
        };
        let project = |n: usize| ProjectState {
            root: format!("/Users/someone/work/clients/project-number-{n:02}").into(),
            tabs: TabPlaces {
                tabs: (0..TABS).map(tab).collect(),
                active: Some(tab(7).path),
                splits: None,
            },
            ..state("/work/x")
        };
        let saved = Saved {
            open: (0..3).map(|n| project(n).root).collect(),
            active: Some(project(0).root),
            projects: (0..REMEMBERED).map(project).collect(),
            ..Saved::default()
        };
        let text = text(&saved);
        assert!(text.len() as u64 <= LARGEST, "{} bytes", text.len());
        let Read::Saved(read) = parse(&text) else {
            panic!("the file is read");
        };
        assert_eq!(read.open, saved.open);
        assert_eq!(
            read.projects[..3],
            saved.projects[..3],
            "the open ones are whole"
        );
        let kept: Vec<_> = read
            .projects
            .iter()
            .map(|state| state.root.clone())
            .collect();
        let expected: Vec<_> = saved.projects[..kept.len()]
            .iter()
            .map(|state| state.root.clone())
            .collect();
        assert_eq!(kept, expected, "the ones closed longest ago are forgotten");
        assert!(kept.len() < REMEMBERED && kept.len() > 3, "{}", kept.len());

        // Open projects alone too big: their tabs are cut from the end, the file is still read.
        let open = Saved {
            open: (0..REMEMBERED).map(|n| project(n).root).collect(),
            active: Some(project(0).root),
            projects: (0..REMEMBERED).map(project).collect(),
            ..Saved::default()
        };
        let text = super::text(&open);
        assert!(text.len() as u64 <= LARGEST, "{} bytes", text.len());
        let Read::Saved(read) = parse(&text) else {
            panic!("the file is read");
        };
        assert_eq!(read.projects.len(), REMEMBERED, "every open project");
        assert_eq!(
            read.projects[0].tabs.tabs[..10],
            open.projects[0].tabs.tabs[..10]
        );
    }

    /// UI-8: one process keeps the set: a second one that runs finds the lock held; when the first one
    /// lets it go — it quits, or it ends any other way — the next one keeps it (docs/decisions/0044).
    #[test]
    fn rs3_ui8_one_process_keeps_the_set() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join(FILE);
        let Owner::Mine(Some(first)) = own(&file) else {
            panic!("the first one keeps it");
        };
        assert!(matches!(own(&file), Owner::Other(lock) if lock == directory.path().join(LOCK)));
        drop(first);
        assert!(
            matches!(own(&file), Owner::Mine(Some(_))),
            "a lock that is let go does not count"
        );
    }

    /// U24: the marks of the projects are read as they were written, one for a root; a color nobody knows and a mark
    /// that says nothing are left out.
    #[test]
    fn u24_rel3_the_marks_of_the_projects_are_read() {
        let mark = |color: Option<&str>, picture: Option<&str>| Mark {
            color: color.and_then(Mark::color_named),
            picture: picture.map(PathBuf::from),
            name: None,
        };
        let marks = vec![
            (
                "/work/a".into(),
                mark(Some("teal"), Some("/pictures/a.svg")),
            ),
            ("/work/b".into(), mark(None, Some("/pictures/b.png"))),
        ];
        let named = Mark {
            name: Some("The Shop".into()),
            ..Mark::default()
        };
        let with_a_name = Saved {
            marks: vec![("/work/c".into(), named)],
            ..Saved::default()
        };
        assert_eq!(parse(&text(&with_a_name)), Read::Saved(with_a_name));
        let saved = Saved {
            marks: marks.clone(),
            ..Saved::default()
        };
        assert_eq!(parse(&text(&saved)), Read::Saved(saved));
        let of = |marks: &str| match parse(&format!("version = 1\nmark = {marks}")) {
            Read::Saved(saved) => saved.marks,
            other => panic!("{other:?}"),
        };
        let forgiven = r#"[
            { root = "/work/a", color = "teal", picture = "/pictures/a.svg" },
            { root = "/work/a", color = "red" },
            { root = "/work/b", color = "beige", picture = "/pictures/b.png" },
            { root = "/work/c", color = "beige", picture = "c.png" },
            { root = "work/d", color = "red" },
            { color = "red" },
            "red",
        ]"#;
        assert_eq!(of(forgiven), marks);
        assert!(of("3").is_empty());
    }

    /// U16: the last actions are read as they were written, without the same one twice, and not more than are kept.
    #[test]
    fn u16_rel3_the_last_actions_are_read() {
        let saved = Saved {
            actions: vec!["editor.reload-from-disk".into(), "git.commit".into()],
            ..Saved::default()
        };
        assert_eq!(parse(&text(&saved)), Read::Saved(saved));
        let of = |actions: &str| match parse(&format!("version = 1\nactions = {actions}")) {
            Read::Saved(saved) => saved.actions,
            other => panic!("{other:?}"),
        };
        assert_eq!(of("[\"a.b\", 3, \"a.b\", \"c.d\"]"), ["a.b", "c.d"]);
        assert!(of("\"a.b\"").is_empty());
        assert!(of(&format!("[\"{}\"]", "a".repeat(LONGEST_COMMAND + 1))).is_empty());
        let many: Vec<String> = (0..KEPT + 5).map(|at| format!("\"a.b{at}\"")).collect();
        assert_eq!(of(&format!("[{}]", many.join(", "))).len(), KEPT);
    }
}
