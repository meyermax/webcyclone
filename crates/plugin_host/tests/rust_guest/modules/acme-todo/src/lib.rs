//! Example 2 ported to Rust by hand (`plugins/examples/acme.todo/src/main.ts`): a tool window with a list — the TODO
//! and FIXME marks of the files of the project (PL-6, PL-9, PL-10). The list follows the documents and the files of
//! the project; Enter on a row opens its file at the mark; the button of the window looks at the project again; the
//! status bar counts the marks; Search Everywhere finds them.
//!
//! The module of the tests of the host (`scripts/build-rust-modules.sh`), and two broken versions of it built with a
//! `cfg`: `webcyclone_panics_at_third_command` — the third command of an instance panics —, `webcyclone_counts_one_more`
//! — the status bar counts a mark more, a mistake of behaviour a replay of a recording must find.
//!
//! The calls of services are made in the order the TypeScript makes them: a recording of the TypeScript compares
//! them in that order (docs/decisions/0098). The state is in thread locals — an instance runs on one thread — and no
//! borrow of it is held across an `.await`: another call of the plugin may run there.

mod lines;
mod marks;
mod scan;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use webcyclone_plugin_sdk::{
    Handlers, Plugin,
    api::{
        commands::{self, Argument},
        documents::{self, DocumentEvent},
        errors::ApiError,
        icons::Icon,
        languages::Location,
        notifications,
        project::{ChangeKind, ProjectEvent},
        search::{self, SearchQuery, SearchResult, SearchTarget},
        settings,
        status_bar::{self, Status, StatusLevel},
        text::{Position, Range},
        texts::{Label, Message, MessageArgument},
        tool_windows::{self, ListItem, ToolWindowEvent},
        values::Value,
    },
};

use crate::{
    lines::{Changed, follow, forget, merge, read_whole, to_read, with_lines},
    marks::{Finder, Mark, finder, marks_in_lines, marks_of, matches},
    scan::{Found, MOST_FILES, is_code, look_at_files, look_at_project},
};

const LIST: &str = "acme.todo.list";
const TOGGLE: &str = "acme.todo.toggle";
const REFRESH: &str = "acme.todo.refresh";
/// Looks again at the files that the events collected (`LOOK_AGAIN_LATER`): the work of events, which have 50 ms each.
const LOOK_AGAIN: &str = "acme.todo.look-again";
/// Reads open documents whole, as they are now (`READING`): when they open and when the plugin missed a change.
const READ: &str = "acme.todo.read";
const COUNT: &str = "acme.todo.count";
const UNREADABLE: &str = "acme.todo.unreadable";
const PARTIAL: &str = "acme.todo.partial";
const WORDS: &str = "acme.todo.words";

/// Work that events leave to a command: they collect the paths here and one command takes all of them.
struct Later {
    command: &'static str,
    /// In the order they came (a `Set` of JavaScript).
    paths: Vec<String>,
    /// When the command was started, in ms; it has not taken the paths yet.
    started: Option<f64>,
}

/// `Date.now()`.
fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_millis() as f64)
}

impl Later {
    const fn new(command: &'static str) -> Self {
        Self {
            command,
            paths: Vec::new(),
            started: None,
        }
    }

    /// Adds paths and starts the command, unless one is started already: the paths added meanwhile go with it.
    fn add(&mut self, paths: impl IntoIterator<Item = String>) -> Result<(), ApiError> {
        for path in paths {
            if !self.paths.contains(&path) {
                self.paths.push(path);
            }
        }
        // A command that did not begin within the time a command waits for its turn is started again.
        let waits = self
            .started
            .is_some_and(|started| now() - started < 10_000.0);
        if waits || self.paths.is_empty() {
            return Ok(());
        }
        commands::execute(
            self.command,
            &[Argument {
                name: "paths".into(),
                value: Value::Texts(Vec::new()),
            }],
        )?;
        self.started = Some(now());
        Ok(())
    }

    /// The paths for the command that runs now; the ones that come later start it again.
    fn take(&mut self) -> Vec<String> {
        self.started = None;
        std::mem::take(&mut self.paths)
    }
}

thread_local! {
    /// The marks of each file that has any, by its path.
    static FOUND: RefCell<BTreeMap<String, Vec<Mark>>> = RefCell::default();
    /// The whole project was looked at since the plugin woke.
    static LOOKED: Cell<bool> = const { Cell::new(false) };
    /// A look at the whole project is started and has not ended.
    static LOOKING: Cell<bool> = const { Cell::new(false) };
    static LOOK_AGAIN_LATER: RefCell<Later> = const { RefCell::new(Later::new(LOOK_AGAIN)) };
    static READING: RefCell<Later> = const { RefCell::new(Later::new(READ)) };
}

/// What finds the words of the setting.
fn words() -> Result<Option<Finder>, ApiError> {
    let value = settings::get(WORDS)?;
    Ok(finder(match &value {
        Value::Texts(words) => words,
        _ => &[],
    }))
}

/// The marks of one file from its text.
fn mark(path: &str, text: &str, pattern: Option<&Finder>) {
    let marks = pattern.map_or_else(Vec::new, |pattern| marks_of(path, text, pattern));
    FOUND.with_borrow_mut(|found| match marks.is_empty() {
        true => found.remove(path),
        false => found.insert(path.to_owned(), marks),
    });
}

/// The marks of the lines of an open document that a change touched; the list shows them when they are not the ones
/// it shows. The rest of the file is not looked at again: an event has 50 ms whatever its size.
fn mark_lines(
    path: &str,
    lines: &[String],
    changed: Changed,
    pattern: Option<&Finder>,
) -> Result<(), ApiError> {
    let fresh = fresh_marks(path, lines, changed, pattern);
    mark_fresh(path, changed, fresh)
}

/// The marks of the lines a change touched.
fn fresh_marks(
    path: &str,
    lines: &[String],
    changed: Changed,
    pattern: Option<&Finder>,
) -> Vec<Mark> {
    pattern.map_or_else(Vec::new, |pattern| {
        marks_in_lines(path, lines, changed.first, changed.last, pattern)
    })
}

/// [`mark_lines`] with the marks of the lines the change touched found already.
fn mark_fresh(path: &str, changed: Changed, fresh: Vec<Mark>) -> Result<(), ApiError> {
    if !changed.whole && changed.last < changed.first {
        return Ok(());
    }
    let before = FOUND.with_borrow(|found| found.get(path).cloned().unwrap_or_default());
    let marks = merge(
        &before,
        changed,
        &fresh,
        |mark| i64::from(mark.line),
        |mark, line| Mark {
            line: line as u32,
            ..mark.clone()
        },
    );
    let same = marks.len() == before.len()
        && marks
            .iter()
            .zip(&before)
            .all(|(mark, before)| mark.line == before.line && mark.text == before.text);
    FOUND.with_borrow_mut(|found| match marks.is_empty() {
        true => found.remove(path),
        false => found.insert(path.to_owned(), marks),
    });
    if !same {
        show()?;
    }
    Ok(())
}

/// The text of the document is read whole by the command `READ`, which has the time a long file takes.
fn read_later(path: &str) -> Result<(), ApiError> {
    if to_read(path) {
        READING.with_borrow_mut(|reading| reading.add([path.to_owned()]))?;
    }
    Ok(())
}

/// Every mark, by path and line.
fn all() -> Vec<Mark> {
    FOUND.with_borrow(|found| found.values().flatten().cloned().collect())
}

/// The list and the status bar show what is found now.
fn show() -> Result<(), ApiError> {
    tool_windows::refresh(LIST, None)?;
    let message = |key: &str, arguments: Vec<MessageArgument>| Message {
        key: key.to_owned(),
        arguments,
    };
    #[cfg(not(webcyclone_counts_one_more))]
    let count = all().len();
    #[cfg(webcyclone_counts_one_more)]
    let count = all().len() + 1;
    let count = MessageArgument {
        name: "count".into(),
        value: count.to_string(),
    };
    status_bar::update(
        COUNT,
        Some(&Status {
            text: message("status.count", vec![count]),
            tooltip: Some(message("status.tooltip", Vec::new())),
            level: StatusLevel::Normal,
            command: Some(TOGGLE.to_owned()),
            icon: None,
        }),
    )
}

/// Takes the texts that a look read; an open document may have changed meanwhile, so its text now wins.
fn keep(look: Found) -> Result<(), ApiError> {
    let pattern = words()?;
    for (path, text) in &look.texts {
        mark(path, text, pattern.as_ref());
    }
    for document in documents::open_documents() {
        let text = documents::text(&document.path);
        if let Some(text) = text
            && is_code(&document.path)
        {
            mark(&document.path, &text.text, pattern.as_ref());
        }
    }
    if let Some((_, error)) = &look.problem {
        let reason = MessageArgument {
            name: "reason".into(),
            value: format!("{} ({})", error.message, error.code),
        };
        notifications::show(UNREADABLE, &[reason])?;
    }
    if look.partial {
        notifications::show(
            PARTIAL,
            &[MessageArgument {
                name: "count".into(),
                value: MOST_FILES.to_string(),
            }],
        )?;
    }
    show()
}

/// `looking` is false again however the look ends: `finally` of TypeScript.
struct Looking;

impl Drop for Looking {
    fn drop(&mut self) {
        LOOKING.set(false);
    }
}

async fn look_at_everything() -> Result<(), ApiError> {
    LOOKING.set(true);
    let _looking = Looking;
    let look = look_at_project().await;
    FOUND.with_borrow_mut(BTreeMap::clear);
    keep(look)?;
    LOOKED.set(true);
    Ok(())
}

/// Starts a look at the whole project, once: the answer that needs it does not wait.
fn start_looking() -> Result<(), ApiError> {
    if !LOOKED.get() && !LOOKING.get() {
        LOOKING.set(true);
        commands::execute(REFRESH, &[])?;
    }
    Ok(())
}

/// The paths of the argument `paths` of a command.
fn paths_of(args: &[Argument]) -> Vec<String> {
    match args
        .iter()
        .find(|arg| arg.name == "paths")
        .map(|arg| &arg.value)
    {
        Some(Value::Texts(paths)) => paths.clone(),
        _ => Vec::new(),
    }
}

/// `Number(text)` of JavaScript for what a row id has before its colon.
fn number(text: &str) -> f64 {
    let text = text.trim();
    if text.is_empty() {
        return 0.0;
    }
    text.parse().unwrap_or(f64::NAN)
}

/// Opens the file of a row with the word of its mark selected.
fn open(id: &str) -> Result<(), ApiError> {
    // `indexOf` gives -1 without a colon: `slice(0, -1)` and `slice(0)`.
    let (line, path) = match id.find(':') {
        Some(colon) => (&id[..colon], &id[colon + 1..]),
        None => (
            id.char_indices().last().map_or("", |(last, _)| &id[..last]),
            id,
        ),
    };
    let line = number(line);
    let marked = FOUND.with_borrow(|found| {
        found.get(path).and_then(|marks| {
            marks
                .iter()
                .find(|mark| f64::from(mark.line) == line)
                .cloned()
        })
    });
    let Some(marked) = marked else {
        return Ok(());
    };
    let integer = |value: u32| Value::Integer(i64::from(value));
    let argument = |name: &str, value: Value| Argument {
        name: name.to_owned(),
        value,
    };
    let end = marked.character + marked.word.encode_utf16().count() as u32;
    commands::execute(
        "editor.open-file",
        &[
            argument("path", Value::Text(marked.path.clone())),
            argument("line", integer(marked.line)),
            argument("character", integer(marked.character)),
            argument("end-line", integer(marked.line)),
            argument("end-character", integer(end)),
        ],
    )
}

fn result(mark: &Mark, query: &SearchQuery) -> Option<SearchResult> {
    let parts = matches(&mark.text, &query.text);
    if parts.is_empty() {
        return None;
    }
    let start = Position {
        line: mark.line,
        character: mark.character,
    };
    let end = Position {
        line: mark.line,
        character: mark.character + mark.word.encode_utf16().count() as u32,
    };
    Some(SearchResult {
        label: mark.text.clone(),
        matches: parts,
        detail: Some(format!("{}:{}", mark.path, mark.line + 1)),
        icon: Some(Icon::File(mark.path.clone())),
        rank: 0,
        target: SearchTarget::Location(Location {
            path: mark.path.clone(),
            range: Range { start, end },
        }),
    })
}

/// The commands this instance ran, for the version that fails on purpose.
#[cfg(webcyclone_panics_at_third_command)]
static COMMANDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

async fn run(command: String, args: Vec<Argument>) -> Result<(), ApiError> {
    #[cfg(webcyclone_panics_at_third_command)]
    if COMMANDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 2 {
        panic!("acme.todo: a panic on purpose at the third command, {command}");
    }
    match command.as_str() {
        TOGGLE => tool_windows::toggle(LIST),
        REFRESH => look_at_everything().await,
        READ => {
            let mut paths = READING.with_borrow_mut(Later::take);
            paths.extend(paths_of(&args));
            for path in paths {
                if let Some(lines) = read_whole(&path) {
                    let last = lines.lines.len() as i64 - 1;
                    let whole = Changed {
                        first: 0,
                        last,
                        moved: 0,
                        whole: true,
                    };
                    mark_lines(&path, &lines.lines, whole, words()?.as_ref())?;
                }
            }
            Ok(())
        }
        LOOK_AGAIN => {
            let mut paths = LOOK_AGAIN_LATER.with_borrow_mut(Later::take);
            paths.extend(paths_of(&args));
            let look = look_at_files(&paths).await;
            FOUND.with_borrow_mut(|found| {
                for path in &paths {
                    found.remove(path);
                }
            });
            keep(look)
        }
        _ => Err(webcyclone_plugin_sdk::error(
            "acme.todo.unknown-command",
            format!("the plugin has no code for the command {command}"),
            "handle the command in src/lib.rs",
        )),
    }
}

async fn list_items(_window: String) -> Result<Vec<ListItem>, ApiError> {
    start_looking()?;
    Ok(all()
        .into_iter()
        .map(|mark| ListItem {
            id: format!("{}:{}", mark.line, mark.path),
            label: Label::Data(mark.text),
            matches: Vec::new(),
            detail: Some(format!("{}:{}", mark.path, mark.line + 1)),
            icon: Some(Icon::File(mark.path)),
            check: None,
        })
        .collect())
}

async fn window_event(_window: String, event: ToolWindowEvent) -> Result<(), ApiError> {
    match event {
        ToolWindowEvent::Activated(id) => open(&id),
        _ => Ok(()),
    }
}

async fn document_event(event: DocumentEvent) -> Result<(), ApiError> {
    start_looking()?;
    match event {
        DocumentEvent::Opened(document) => {
            if is_code(&document.path) {
                read_later(&document.path)?;
            }
            Ok(())
        }
        DocumentEvent::Changed(change) => {
            // The lines the edits touched, not the whole text (README, "An edit looks at its lines").
            if !is_code(&change.path) {
                return Ok(());
            }
            match follow(&change) {
                None => read_later(&change.path),
                Some(changed) => {
                    let pattern = words()?;
                    let fresh = with_lines(&change.path, |lines| {
                        fresh_marks(&change.path, lines, changed, pattern.as_ref())
                    });
                    mark_fresh(&change.path, changed, fresh.unwrap_or_default())
                }
            }
        }
        DocumentEvent::Closed(path) => {
            forget(&path);
            // The edits that were not saved are gone: the file on the disk is what counts.
            LOOK_AGAIN_LATER.with_borrow_mut(|later| later.add([path]))
        }
        // The text is the one the plugin follows.
        DocumentEvent::Saved(_) => Ok(()),
        DocumentEvent::Lost => keep(Found::default()),
        DocumentEvent::IndentationChanged(_) | DocumentEvent::SelectionChanged(_) => Ok(()),
    }
}

async fn project_event(event: ProjectEvent) -> Result<(), ApiError> {
    match event {
        ProjectEvent::FilesChanged(changes) => {
            let mut changed = Vec::new();
            for change in changes {
                if change.kind == ChangeKind::Deleted {
                    let inside = format!("{}/", change.path);
                    FOUND.with_borrow_mut(|found| {
                        found.retain(|path, _| !(path == &change.path || path.starts_with(&inside)))
                    });
                } else {
                    changed.push(change.path);
                }
            }
            show()?;
            LOOK_AGAIN_LATER.with_borrow_mut(|later| later.add(changed))
        }
        ProjectEvent::Rescan(_) => commands::execute(REFRESH, &[]),
        ProjectEvent::TrustChanged(_) | ProjectEvent::ProgramEnded(_) => Ok(()),
    }
}

async fn setting_changed(key: String, _value: Value) -> Result<(), ApiError> {
    if key == WORDS {
        commands::execute(REFRESH, &[])?;
    }
    Ok(())
}

async fn search_marks(_source: String, query: SearchQuery) -> Result<(), ApiError> {
    if !LOOKED.get() {
        look_at_everything().await?;
    }
    let results: Vec<SearchResult> = all()
        .iter()
        .filter_map(|mark| result(mark, &query))
        .collect();
    let mut first = 0;
    while first < results.len().min(query.limit as usize) {
        let part = &results[first..(first + 1000).min(results.len())];
        if !search::add(query.run, part)? {
            return Ok(()); // cancelled, or there are enough
        }
        first += 1000;
    }
    Ok(())
}

struct Todo;

impl Plugin for Todo {
    /// Woken, it looks at the project and its open documents: the event that woke it may have come before it was
    /// loaded, and then it hears only that events were lost (README, "Woken, it reads the state").
    async fn activate() -> Result<Handlers, ApiError> {
        start_looking()?;
        Ok(Handlers::new()
            .command_run(run)
            .tool_window_list_items(list_items)
            .tool_window_event(window_event)
            .document_event(document_event)
            .project_event(project_event)
            .settings_changed(setting_changed)
            .search(search_marks))
    }
}

webcyclone_plugin_sdk::export!(Todo);
