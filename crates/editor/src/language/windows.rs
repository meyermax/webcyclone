//! The tool windows Find (the usages of Find Usages, NAV-3, and the lines of Find in Files, UI-21) and Problems
//! (NAV-5), contributed by the plugin `editor` of the core: the core asks the providers (`Calls::locate`) and keeps
//! the diagnostics (`DiagnosticsStore`), so the windows are its own, for every language (docs/decisions/0021, 0033).
//! The plugin `lsp` only answers. Find in Files hands its lines over through [`FindWindowOfText`]
//! (docs/decisions/0145).

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, PoisonError},
};

use gpui_kit::{App, Context, EntityId, Global, WindowId};
use rust_i18n::t;
use webcyclone_core::{
    Calls, DiagnosticsStore, Runtime,
    api::{
        BoxFuture,
        commands::{Argument, Command},
        diagnostics::{Diagnostic, Severity},
        document_handler::DocumentHandler,
        documents::{DocumentEvent, Documents as _},
        errors::ApiError,
        icons::{ActionIcon, Icon},
        languages::{LanguageProvider, Location},
        listeners::{DocumentListener, ProjectListener},
        manifest::Contribution,
        positions::{self, Lines},
        project::ProjectEvent,
        project_handler::ProjectHandler,
        text::{Position, Span},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            ContentKind, Dock as Place, ListItem, ToolWindow, ToolWindowEvent, ToolWindows,
            TreeNode,
        },
        values::Value,
    },
    documents::DocumentService,
};
use webcyclone_ui::{
    commands,
    search::{FindWindow, FoundLines, FoundState},
};

use crate::plugin::{EditorPlugin, OPEN_FILE};

/// The window of what Find Usages found. Not `editor.find`: that is the command that finds in the document.
pub const FIND_WINDOW: &str = "editor.find-results";
/// The window of the problems of the open documents.
pub const PROBLEMS_WINDOW: &str = "editor.problems";
/// Shows and hides the windows.
pub const TOGGLE_FIND: &str = "editor.toggle-find";
pub const TOGGLE_PROBLEMS: &str = "editor.toggle-problems";

/// The ids of the nodes: what is shown and what an Enter opens.
const SUMMARY: &str = "summary";
const FILE: &str = "file:";
const USAGE: &str = "usage:";
const PROBLEM: &str = "problem:";

/// What Find Usages found last, or the lines Find in Files gave the window (UI-21).
#[derive(Clone, Debug, Default)]
pub(crate) struct Usages {
    /// The name that was looked for, or the text.
    pub name: String,
    pub locations: Vec<Location>,
    /// A file with usages changed since: the places and the lines are the ones of the search.
    pub outdated: bool,
    /// The lines of Find in Files, one for each location: the window shows them as they were found.
    pub text: Option<TextFound>,
}

/// What Find in Files found, as the window keeps it.
#[derive(Clone, Debug)]
pub(crate) struct TextFound {
    /// The line of each location, and the matches in it.
    pub lines: Vec<(String, Vec<Span>)>,
    pub state: FoundState,
    /// The search stopped at its limit of lines.
    pub more: bool,
}

impl Usages {
    /// The lines of Find in Files.
    fn of_text(found: FoundLines) -> Self {
        let mut locations = Vec::with_capacity(found.lines.len());
        let mut lines = Vec::with_capacity(found.lines.len());
        for line in found.lines {
            if let webcyclone_core::api::search::SearchTarget::Location(location) = line.target {
                locations.push(location);
                lines.push((line.label, line.matches));
            }
        }
        Self {
            name: found.query,
            locations,
            outdated: false,
            text: Some(TextFound {
                lines,
                state: found.state,
                more: found.more,
            }),
        }
    }
}

/// What the windows and the assistants share.
pub(crate) struct Shared {
    pub calls: Calls,
    pub documents: DocumentService,
    pub diagnostics: DiagnosticsStore,
    pub tool_windows: Arc<dyn ToolWindows>,
    pub runtime: Arc<dyn Runtime>,
    usages: Mutex<Usages>,
    /// The lines of the usages of each file as the window showed them: once the usages are outdated, the
    /// texts of the files are not the ones the places are in.
    shown_lines: Mutex<HashMap<String, Vec<TreeNode>>>,
}

impl Shared {
    /// Shows what Find Usages found with the first usage selected: Enter opens it (NAV-3).
    pub(crate) fn set_usages(&self, usages: Usages) {
        let first = first_usage(&usages, None);
        *self.usages.lock().unwrap_or_else(PoisonError::into_inner) = usages;
        lock(&self.shown_lines).clear();
        let _ = self.tool_windows.refresh(FIND_WINDOW.into(), None);
        let _ = self.tool_windows.show(FIND_WINDOW.into(), true);
        if let Some(first) = first {
            let _ = self
                .tool_windows
                .select(FIND_WINDOW.into(), usage_id(first));
        }
    }

    /// More lines of Find in Files: the window shows them and keeps what is selected (UI-21).
    fn update_usages(&self, usages: Usages) {
        *self.usages.lock().unwrap_or_else(PoisonError::into_inner) = usages;
        lock(&self.shown_lines).clear();
        let _ = self.tool_windows.refresh(FIND_WINDOW.into(), None);
    }

    pub(crate) fn usages(&self) -> Usages {
        self.usages
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// A file changed, in the editor or on the disk: if it has usages, the window says that they are
    /// outdated and keeps the lines it showed (NAV-3; finding 7 of the review of stage 2).
    fn changed<'a>(&self, mut paths: impl Iterator<Item = &'a str>) {
        let became_outdated = {
            let mut usages = self.usages.lock().unwrap_or_else(PoisonError::into_inner);
            let has_usages = |path: &str| usages.locations.iter().any(|usage| usage.path == path);
            let outdated = !usages.outdated && paths.any(has_usages);
            usages.outdated |= outdated;
            outdated
        };
        if became_outdated {
            let _ = self.tool_windows.refresh(FIND_WINDOW.into(), None);
        }
    }

    /// Opens a place in the editor: the command of the core, on the thread that draws.
    pub(crate) fn open(&self, location: &Location) {
        let call = self.calls.run_command(OPEN_FILE, open_arguments(location));
        if let Ok(call) = call {
            self.runtime.spawn(Box::pin(async move {
                let _ = call.await;
            }));
        }
    }
}

/// The services of the language of the project of each assistant (UI-8): an assistant finds the ones of
/// its own project, whatever project was connected last. Given when the assistant is made, gone with it.
#[derive(Default)]
pub(crate) struct Connected(HashMap<EntityId, Arc<Shared>>);

impl Global for Connected {}

/// The services of the language of the project of the assistant that is being updated.
pub(crate) fn connected<T: 'static>(cx: &Context<T>) -> Option<Arc<Shared>> {
    cx.try_global::<Connected>()?
        .0
        .get(&cx.entity_id())
        .cloned()
}

/// The assistant `assist` works with the services of the language of its project from now on.
pub(crate) fn connect_assist(assist: EntityId, shared: Arc<Shared>, cx: &mut App) {
    cx.default_global::<Connected>().0.insert(assist, shared);
}

pub(crate) fn disconnect_assist(assist: EntityId, cx: &mut App) {
    let gone = cx.default_global::<Connected>().0.remove(&assist);
    drop(gone);
}

/// What the application gives the editor for the language: the diagnostics of the core and the tool
/// windows. Before the plugins are registered, so that the windows have their handler. The window of the
/// project gets them with the parts of the editor ([`EditorPlugin::window`]).
pub fn connect_language(
    editor: &mut EditorPlugin,
    diagnostics: DiagnosticsStore,
    tool_windows: Arc<dyn ToolWindows>,
    runtime: Arc<dyn Runtime>,
) {
    let shared = Arc::new(Shared {
        calls: editor.window.calls.clone(),
        documents: editor.documents.clone(),
        diagnostics: diagnostics.clone(),
        tool_windows: tool_windows.clone(),
        runtime: runtime.clone(),
        usages: Mutex::default(),
        shown_lines: Mutex::default(),
    });
    // The windows come with their handler, so a plugin `editor` without them stays whole. The window Find
    // hears what changes in the files of the usages.
    editor.plugin.manifest.contributions.extend(contributions());
    let windows = Arc::new(Windows(shared.clone()));
    let handlers = &mut editor.plugin.handlers;
    handlers.tool_window_handler = Some(windows.clone());
    handlers.document_handler = Some(windows.clone());
    handlers.project_handler = Some(windows);
    editor.window.language = Some(shared);
    // Problems follows the store; the core joins the refreshes and asks while the window is shown.
    let mut updates = diagnostics.subscribe();
    runtime.spawn(Box::pin(async move {
        while updates.next().await.is_some() {
            let _ = tool_windows.refresh(PROBLEMS_WINDOW.into(), None);
        }
    }));
}

/// The window Find as Find in Files hands its lines to it (UI-21, docs/decisions/0145): after
/// [`connect_language`], none before.
pub fn find_window_of(editor: &EditorPlugin) -> Option<Arc<dyn FindWindow>> {
    let shared = editor.window.language.clone()?;
    Some(Arc::new(FindWindowOfText(shared)))
}

/// The window Find for the lines of Find in Files: by files, the first selected, Enter opens one.
pub(crate) struct FindWindowOfText(Arc<Shared>);

impl FindWindow for FindWindowOfText {
    fn show(&self, found: FoundLines) -> Result<(), ApiError> {
        self.0.set_usages(Usages::of_text(found));
        Ok(())
    }

    fn update(&self, found: FoundLines) {
        self.0.update_usages(Usages::of_text(found));
    }
}

/// The commands that show and hide the windows, in the window of their project.
pub(crate) fn add_commands(here: WindowId, shared: &Arc<Shared>, cx: &mut App) {
    for (id, window) in [
        (TOGGLE_FIND, FIND_WINDOW),
        (TOGGLE_PROBLEMS, PROBLEMS_WINDOW),
    ] {
        let shared = shared.clone();
        let command = move |_, _: &mut gpui_kit::Window, _: &mut App| {
            shared.tool_windows.toggle(window.into())
        };
        commands::add_window_command(here, id, command, cx);
    }
}

/// The windows and their commands, in the manifest of the editor once the language is connected.
fn contributions() -> Vec<Contribution> {
    let window = |id: &str, title_key: &str, icon, toggle: &str| {
        ToolWindow {
            id: id.into(),
            title_key: title_key.into(),
            location: Place::Bottom,
            icon: Some(Icon::Action(icon)),
            toggle_command: toggle.into(),
            content: ContentKind::Tree,
            open_at_start: false,
            actions: Vec::new(),
        }
        .into()
    };
    let command = |id: &str, title_key: &str| {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    vec![
        window(FIND_WINDOW, "windows.find", ActionIcon::Find, TOGGLE_FIND),
        window(
            PROBLEMS_WINDOW,
            "windows.problems",
            ActionIcon::Problems,
            TOGGLE_PROBLEMS,
        ),
        command(TOGGLE_FIND, "windows.toggle_find"),
        command(TOGGLE_PROBLEMS, "windows.problems"),
        DocumentListener {
            languages: Vec::new(),
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
    ]
}

pub(crate) fn is_command(id: &str) -> bool {
    [TOGGLE_FIND, TOGGLE_PROBLEMS].contains(&id)
}

/// The arguments of `editor.open-file` that select a place.
pub(crate) fn open_arguments(location: &Location) -> Vec<Argument> {
    let number = |value: u32| Value::Integer(i64::from(value));
    vec![
        Argument::new("path", location.path.as_str()),
        Argument::new("line", number(location.range.start.line)),
        Argument::new("character", number(location.range.start.character)),
        Argument::new("end-line", number(location.range.end.line)),
        Argument::new("end-character", number(location.range.end.character)),
    ]
}

struct Windows(Arc<Shared>);

impl ToolWindowHandler for Windows {
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            match (window.as_str(), parent) {
                (FIND_WINDOW, None) => Ok(found_files(&self.0.usages())),
                (FIND_WINDOW, Some(parent)) => {
                    let Some(path) = parent.strip_prefix(FILE) else {
                        return Ok(Vec::new());
                    };
                    let usages = self.0.usages();
                    // The lines of Find in Files are the ones it found.
                    if usages.text.is_some() {
                        return Ok(lines_in(&usages, path));
                    }
                    let shown = lock(&self.0.shown_lines).get(path).cloned();
                    if let Some(shown) = shown.filter(|_| usages.outdated) {
                        return Ok(shown);
                    }
                    let text = self
                        .0
                        .documents
                        .read(path.to_owned())
                        .await
                        .unwrap_or_default();
                    let nodes = usages_in(&usages, path, &text);
                    if !usages.outdated {
                        lock(&self.0.shown_lines).insert(path.to_owned(), nodes.clone());
                    }
                    Ok(nodes)
                }
                (PROBLEMS_WINDOW, None) => Ok(problem_files(&problems(&self.0))),
                (PROBLEMS_WINDOW, Some(parent)) => {
                    let all = problems(&self.0);
                    let path = parent.strip_prefix(FILE).unwrap_or_default();
                    Ok(problems_in(&all, path))
                }
                _ => Err(unexpected(&window)),
            }
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<webcyclone_core::api::tool_windows::TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::TablePage, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
    }

    fn form(
        &self,
        window: String,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::FormContent, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
    }

    fn event(&self, window: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let ToolWindowEvent::Activated(node) = event else {
                return Ok(());
            };
            let usages = self.0.usages();
            let location = match window.as_str() {
                FIND_WINDOW => match node.strip_prefix(FILE) {
                    // Enter on a file opens its first usage, which is selected: the file stays open
                    // in the tree, though the tree collapsed it.
                    Some(path) => first_usage(&usages, Some(path)).map(|number| {
                        let _ = self.0.tool_windows.select(window.clone(), usage_id(number));
                        usages.locations[number].clone()
                    }),
                    None => node
                        .strip_prefix(USAGE)
                        .and_then(|number| number.parse::<usize>().ok())
                        .and_then(|number| usages.locations.get(number).cloned()),
                },
                PROBLEMS_WINDOW => node.strip_prefix(PROBLEM).and_then(problem_place),
                _ => None,
            };
            if let Some(location) = location {
                self.0.open(&location);
            }
            Ok(())
        })
    }
}

impl DocumentHandler for Windows {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        if let DocumentEvent::Changed(change) = &event {
            self.0.changed(std::iter::once(change.path.as_str()));
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl ProjectHandler for Windows {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        if let ProjectEvent::FilesChanged(files) = &event {
            self.0.changed(files.iter().map(|file| file.path.as_str()));
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn unexpected(window: &str) -> ApiError {
    ApiError {
        code: "editor.unexpected-call".into(),
        place: format!("plugin editor, window {window}"),
        message: "the window has no such content".into(),
        expected: "a tree of the window Find or Problems".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

// Find.

fn usage_id(number: usize) -> String {
    format!("{USAGE}{number}")
}

/// The number of the usage that the window shows first: of its first file, or of the file `path`.
fn first_usage(usages: &Usages, path: Option<&str>) -> Option<usize> {
    let first_path = usages
        .locations
        .iter()
        .map(|usage| usage.path.as_str())
        .min();
    let path = path.or(first_path)?;
    let numbered = usages.locations.iter().enumerate();
    numbered
        .filter(|(_, usage)| usage.path == path)
        .map(|(number, _)| number)
        .next()
}

fn found_files(usages: &Usages) -> Vec<TreeNode> {
    if usages.locations.is_empty() {
        // Find in Files says what it looks for while nothing came, and that nothing did.
        let Some(text) = &usages.text else {
            return Vec::new();
        };
        let summary = match text.state {
            FoundState::Searching => t!("windows.text_looking", text = usages.name),
            FoundState::Ended | FoundState::Stopped => {
                t!("windows.text_nothing", text = usages.name)
            }
        };
        return vec![TreeNode::new(SUMMARY, summary.as_ref())];
    }
    let mut counts = BTreeMap::<&str, usize>::new();
    for usage in &usages.locations {
        *counts.entry(&usage.path).or_default() += 1;
    }
    let summary = match &usages.text {
        None => t!(
            "windows.usages_summary",
            name = usages.name,
            usages = counted(Counted::Usages, usages.locations.len()),
            files = counted(Counted::Files, counts.len())
        ),
        Some(text) => text_summary(usages, text, counts.len()).into(),
    };
    let summary = match (usages.outdated, &usages.text) {
        (true, None) => t!("windows.usages_outdated", summary = summary),
        (true, Some(_)) => t!("windows.text_outdated", summary = summary),
        (false, _) => summary,
    };
    let mut nodes = vec![TreeNode::new(SUMMARY, summary.as_ref())];
    nodes.extend(counts.into_iter().map(|(path, count)| TreeNode {
        detail: Some(count.to_string()),
        icon: Some(Icon::File(path.into())),
        expandable: true,
        expanded: true,
        ..TreeNode::new(format!("{FILE}{path}"), path)
    }));
    nodes
}

/// The lines of a file with what was found, the match marked.
fn usages_in(usages: &Usages, path: &str, text: &str) -> Vec<TreeNode> {
    let lines = Lines::new(text);
    let numbered = usages.locations.iter().enumerate();
    let in_file = numbered.filter(|(_, usage)| usage.path == path);
    let nodes = in_file.map(|(number, usage)| {
        let start = usage.range.start;
        let line = lines.line(text, start.line as usize).unwrap_or_default();
        let (label, shift) = trimmed(&text[line]);
        let end = match usage.range.end.line == start.line {
            true => usage.range.end.character,
            false => positions::utf16_len(
                &text[lines.line(text, start.line as usize).unwrap_or_default()],
            ),
        };
        TreeNode {
            matches: vec![Span {
                start: start.character.saturating_sub(shift),
                end: end.saturating_sub(shift),
            }],
            detail: Some(format!("{}:{}", start.line + 1, start.character + 1)),
            ..TreeNode::new(usage_id(number), label)
        }
    });
    nodes.collect()
}

/// What Find in Files found: the matches, and whether the search goes on or stopped (UI-21).
fn text_summary(usages: &Usages, text: &TextFound, files: usize) -> String {
    // A line counts its matches, at least one, as Find in Files counts them.
    let matches: usize = text
        .lines
        .iter()
        .map(|(_, matches)| matches.len().max(1))
        .sum();
    let matches = match (matches, text.more) {
        (1, false) => t!("windows.matches_one"),
        (matches, more) => t!(
            "windows.matches_other",
            count = matches,
            more = if more { "+" } else { "" }
        ),
    };
    let summary = t!(
        "windows.text_summary",
        matches = matches,
        text = usages.name,
        files = counted(Counted::Files, files)
    );
    let summary = match text.state {
        FoundState::Ended => summary,
        FoundState::Searching => t!("windows.text_searching", summary = summary),
        FoundState::Stopped => t!("windows.text_stopped", summary = summary),
    };
    summary.into_owned()
}

/// The lines Find in Files found in a file, the matches marked.
fn lines_in(usages: &Usages, path: &str) -> Vec<TreeNode> {
    let Some(text) = &usages.text else {
        return Vec::new();
    };
    let numbered = usages.locations.iter().zip(&text.lines).enumerate();
    let in_file = numbered.filter(|(_, (location, _))| location.path == path);
    let nodes = in_file.map(|(number, (location, (line, matches)))| {
        let (label, shift) = trimmed(line);
        let start = location.range.start;
        TreeNode {
            matches: matches
                .iter()
                .map(|span| Span {
                    start: span.start.saturating_sub(shift),
                    end: span.end.saturating_sub(shift),
                })
                .collect(),
            detail: Some(format!("{}:{}", start.line + 1, start.character + 1)),
            ..TreeNode::new(usage_id(number), label)
        }
    });
    nodes.collect()
}

/// A line without the indentation before it and the line break after it, and how many UTF-16 units went.
fn trimmed(line: &str) -> (&str, u32) {
    let line = line.trim_end_matches(['\n', '\r']);
    let label = line.trim_start();
    (
        label,
        positions::utf16_len(&line[..line.len() - label.len()]),
    )
}

/// What the summaries of the windows count (QA-4: the English text of one is not the one of many).
#[derive(Clone, Copy)]
enum Counted {
    Usages,
    Files,
    Errors,
    Warnings,
    Notes,
}

fn counted(what: Counted, count: usize) -> String {
    let text = match (what, count) {
        (Counted::Usages, 1) => t!("windows.usages_one"),
        (Counted::Usages, _) => t!("windows.usages_other", count = count),
        (Counted::Files, 1) => t!("windows.files_one"),
        (Counted::Files, _) => t!("windows.files_other", count = count),
        (Counted::Errors, 1) => t!("windows.errors_one"),
        (Counted::Errors, _) => t!("windows.errors_other", count = count),
        (Counted::Warnings, 1) => t!("windows.warnings_one"),
        (Counted::Warnings, _) => t!("windows.warnings_other", count = count),
        (Counted::Notes, 1) => t!("windows.notes_one"),
        (Counted::Notes, _) => t!("windows.notes_other", count = count),
    };
    text.into_owned()
}

// Problems.

/// What the window shows: no hints, by file, in the order of the text. A diagnostic that does not say who
/// found it is said to be of the plugin of its provider, in the language of the user: the one of a
/// third-party plugin too (PL-8).
fn problems(shared: &Shared) -> BTreeMap<String, Vec<Diagnostic>> {
    let registry = shared.calls.registry();
    let locale = rust_i18n::locale().to_string();
    let source_of = |provider: &str| {
        let found = registry.find::<LanguageProvider>(provider)?;
        registry.plugin_name(found.plugin.as_str(), &locale)
    };
    let mut problems = BTreeMap::new();
    for (path, published) in shared.diagnostics.files() {
        let mut found: Vec<Diagnostic> = published
            .iter()
            .flat_map(|published| {
                let source = source_of(&published.provider);
                let diagnostics = published.diagnostics.iter().cloned();
                diagnostics.map(move |mut diagnostic| {
                    diagnostic.source = diagnostic.source.or_else(|| source.clone());
                    diagnostic
                })
            })
            .filter(|diagnostic| diagnostic.severity != Severity::Hint)
            .collect();
        if found.is_empty() {
            continue;
        }
        found.sort_by_key(|diagnostic| {
            (diagnostic.range.start, severity_order(diagnostic.severity))
        });
        problems.insert(path, found);
    }
    problems
}

fn severity_order(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Information => 2,
        Severity::Hint => 3,
    }
}

fn problem_files(problems: &BTreeMap<String, Vec<Diagnostic>>) -> Vec<TreeNode> {
    if problems.is_empty() {
        return Vec::new();
    }
    let count = |severity| {
        let all = problems.values().flatten();
        all.filter(|diagnostic| diagnostic.severity == severity)
            .count()
    };
    let parts = [
        (Counted::Errors, count(Severity::Error)),
        (Counted::Warnings, count(Severity::Warning)),
        (Counted::Notes, count(Severity::Information)),
    ];
    let parts = parts.into_iter().filter(|(_, count)| *count > 0);
    let parts: Vec<_> = parts.map(|(what, count)| counted(what, count)).collect();
    let summary = parts.join(&t!("windows.separator"));
    let mut nodes = vec![TreeNode::new(SUMMARY, summary.as_str())];
    nodes.extend(problems.iter().map(|(path, found)| TreeNode {
        detail: Some(found.len().to_string()),
        icon: Some(Icon::File(path.clone())),
        expandable: true,
        expanded: true,
        ..TreeNode::new(format!("{FILE}{path}"), path.as_str())
    }));
    nodes
}

fn problems_in(problems: &BTreeMap<String, Vec<Diagnostic>>, path: &str) -> Vec<TreeNode> {
    let found = problems.get(path).map(Vec::as_slice).unwrap_or_default();
    let nodes = found.iter().map(|diagnostic| {
        let start = diagnostic.range.start;
        let message = diagnostic.message.lines().next().unwrap_or_default();
        // Who found it (PL-8), and its code.
        let source = match (&diagnostic.source, &diagnostic.code) {
            (Some(source), Some(code)) => format!(" {source}({code})"),
            (Some(source), None) => format!(" {source}"),
            (None, _) => String::new(),
        };
        // Stable while the window is refreshed: the place and the text, not an index.
        let id = format!(
            "{PROBLEM}{path}|{}|{}|{}",
            start.line,
            start.character,
            stable_hash(&diagnostic.message)
        );
        TreeNode {
            detail: Some(format!(
                "{}:{}{source}",
                start.line + 1,
                start.character + 1
            )),
            icon: Some(Icon::Severity(diagnostic.severity)),
            ..TreeNode::new(id, message)
        }
    });
    nodes.collect()
}

/// The place of a problem from the id of its node.
fn problem_place(id: &str) -> Option<Location> {
    let mut parts = id.rsplitn(4, '|');
    let _hash = parts.next()?;
    let character = parts.next()?.parse().ok()?;
    let line = parts.next()?.parse().ok()?;
    let path = parts.next()?;
    let at = Position::new(line, character);
    Some(Location {
        path: path.to_owned(),
        range: webcyclone_core::api::text::Range::new(at, at),
    })
}

/// FNV-1a: the same in every run, unlike the hasher of the standard library.
fn stable_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::texts::Label;

    use super::*;
    use webcyclone_core::api::text::Range;

    fn at(line: u32, start: u32, end: u32, path: &str) -> Location {
        Location {
            path: path.into(),
            range: Range::new(Position::new(line, start), Position::new(line, end)),
        }
    }

    #[test]
    fn nav3_a_usage_is_its_line_with_the_match_marked_in_utf16() {
        let text = "const 😀 = 1;\n    приветствовать(😀);\n";
        let usages = Usages {
            name: "приветствовать".into(),
            locations: vec![at(1, 4, 18, "a.ts"), at(0, 0, 5, "b.ts")],
            outdated: false,
            text: None,
        };
        let nodes = usages_in(&usages, "a.ts", text);
        let [node] = &nodes[..] else {
            panic!("{nodes:?}");
        };
        assert_eq!(node.label, Label::from("приветствовать(😀);"));
        assert_eq!(
            node.matches,
            [Span { start: 0, end: 14 }],
            "after the indentation"
        );
        assert_eq!(node.detail.as_deref(), Some("2:5"));
        assert_eq!(node.id, "usage:0");
        let files = found_files(&usages);
        let ids: Vec<&str> = files.iter().map(|node| node.id.as_str()).collect();
        assert_eq!(ids, ["summary", "file:a.ts", "file:b.ts"]);
        assert!(found_files(&Usages::default()).is_empty());
    }

    /// QA-4 (finding 8 of the review of stage 2): the English text of one is not the one of many, and the
    /// summary of Problems names what there is, without zeros.
    #[test]
    fn qa4_the_summaries_say_one_and_many_in_english() {
        let usages = |count: usize, files: usize| {
            let locations =
                (0..count).map(|line| at(line as u32, 0, 1, &format!("{}.ts", line % files)));
            let usages = Usages {
                name: "x".into(),
                locations: locations.collect(),
                outdated: false,
                text: None,
            };
            found_files(&usages)[0].label.clone()
        };
        assert_eq!(usages(1, 1), Label::from("1 usage of x in 1 file"));
        assert_eq!(usages(3, 2), Label::from("3 usages of x in 2 files"));
        let problem = |severity| Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            severity,
            message: "x".into(),
            code: None,
            source: None,
            tags: Vec::new(),
            related: Vec::new(),
        };
        let problems = BTreeMap::from([(
            "a.ts".to_owned(),
            vec![
                problem(Severity::Error),
                problem(Severity::Warning),
                problem(Severity::Warning),
            ],
        )]);
        assert_eq!(
            problem_files(&problems)[0].label,
            Label::from("1 error, 2 warnings")
        );
        let notes = BTreeMap::from([("a.ts".to_owned(), vec![problem(Severity::Information)])]);
        assert_eq!(problem_files(&notes)[0].label, Label::from("1 note"));
    }

    #[test]
    fn nav5_the_place_of_a_problem_is_in_its_id() {
        let id = format!("{PROBLEM}src/a|b.ts|3|7|{}", stable_hash("x"));
        let place = problem_place(id.strip_prefix(PROBLEM).unwrap()).unwrap();
        assert_eq!(place.path, "src/a|b.ts");
        assert_eq!(place.range.start, Position::new(3, 7));
    }
}
