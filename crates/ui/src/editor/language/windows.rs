//! The tool windows Find (the usages of Find Usages, NAV-3, and the lines of Find in Files, UI-21) and Problems (NAV-5,
//! `crate::editor::problems`), contributed by the plugin `editor` of the core: the core asks the providers
//! (`Calls::locate`) and keeps the diagnostics (`DiagnosticsStore`), so the windows are its own, for every language
//! (docs/decisions/0021, 0033, 0162). The plugin `lsp` only answers. The rules are the ones of `main`
//! (`crates/editor/src/language/windows.rs`). The nodes of the window Find are the ones of [`crate::find_window`]
//! (docs/decisions/0182).

use std::sync::{Arc, Mutex, OnceLock};

use super::hierarchy;
use crate::{
    editor::{
        plugin::{
            CHARACTER, END_CHARACTER, END_LINE, LINE, OPEN_FILE, OPEN_IN_RIGHT_SPLIT, PATH,
            language_command,
        },
        problems::{ProblemsWindow, inspection, options::VIEW_OPTIONS, tree},
        refactor::{asked, moving::Services},
    },
    find_window::{self, Found},
    plugin::{COLLAPSE_ALL, EXPAND_SELECTED},
};
use rust_i18n::t;
use webcyclone_core::{
    Calls, DiagnosticsStore, Runtime,
    api::{
        BoxFuture,
        commands::Argument,
        document_handler::DocumentHandler,
        documents::DocumentEvent,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        languages::Location,
        listeners::{DocumentListener, ProjectListener},
        manifest::Contribution,
        project::ProjectEvent,
        project_handler::ProjectHandler,
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            ContentKind, Dock as Place, ListItem, ToolWindow, ToolWindowEvent, ToolWindows,
            TreeNode, WindowAction,
        },
        values::Value,
    },
    documents::DocumentService,
};

/// The window of what Find Usages found. Not `editor.find`: that is the command that finds in the document.
pub const FIND_WINDOW: &str = "editor.find-results";
/// The window of the problems of the open documents.
pub const PROBLEMS_WINDOW: &str = "editor.problems";
/// Shows and hides the windows.
pub const TOGGLE_FIND: &str = "editor.toggle-find";
pub const TOGGLE_PROBLEMS: &str = "editor.toggle-problems";

/// The ids of the nodes of the window Problems: what is shown and what an Enter opens.
pub const SUMMARY: &str = "summary";
pub const FILE: &str = "file:";

/// What Find Usages found last.
#[derive(Clone, Debug, Default)]
pub struct Usages {
    /// The name that was looked for.
    pub name: String,
    /// Where the caret was when the person asked, to ask again (N6); `None`: it is about no name at the caret, but about a
    /// file or what Safe Delete found (N50).
    pub at: Option<Location>,
    pub locations: Vec<Location>,
}

/// What the windows and the questions of the editor share.
pub struct Shared {
    pub calls: Calls,
    pub documents: DocumentService,
    pub diagnostics: DiagnosticsStore,
    pub tool_windows: Arc<dyn ToolWindows>,
    pub runtime: Arc<dyn Runtime>,
    /// The searches of the window Find.
    pub find: find_window::Service,
    /// The trees of the window Hierarchy (N28, docs/decisions/0186).
    pub(super) hierarchies: Mutex<hierarchy::tree::Trees>,
    /// What its trees of files are read with, once the window is there.
    pub(super) files_of_the_project: OnceLock<Services>,
}

impl Shared {
    /// What Find Usages found: the window Find shows it with the first usage selected, and Enter opens it (NAV-3).
    pub fn set_usages(&self, usages: Usages) {
        let found = Found::of_usages(usages.name, usages.at, usages.locations);
        self.find.came(found);
    }

    /// Opens a place in the editor: the command of the core, on the thread that draws.
    pub fn open(&self, location: &Location) {
        self.open_by(OPEN_FILE, location);
    }

    /// The same in the split at the right (N33).
    pub fn open_at_right(&self, location: &Location) {
        self.open_by(OPEN_IN_RIGHT_SPLIT, location);
    }

    fn open_by(&self, command: &str, location: &Location) {
        let call = self.calls.run_command(command, open_arguments(location));
        if let Ok(call) = call {
            self.runtime.spawn(Box::pin(async move {
                let _ = call.await;
            }));
        }
    }
}

/// The windows of the plugin `editor`. The plugin is made before the services of its project, so they come later
/// ([`connect`](Self::connect)): until then the windows are empty.
#[derive(Clone, Default)]
pub struct LanguageWindows {
    shared: Arc<OnceLock<Arc<Shared>>>,
    /// Which problems the window Problems shows.
    pub problems: ProblemsWindow,
}

impl LanguageWindows {
    /// The services of the project are there: the windows show what they have from now on.
    pub fn connect(
        &self,
        calls: Calls,
        documents: DocumentService,
        diagnostics: DiagnosticsStore,
        tool_windows: Arc<dyn ToolWindows>,
        runtime: Arc<dyn Runtime>,
    ) {
        // Problems follows the store; the core joins the refreshes and asks while the window is shown.
        let mut updates = diagnostics.subscribe();
        let refreshed = tool_windows.clone();
        runtime.spawn(Box::pin(async move {
            while updates.next().await.is_some() {
                let _ = refreshed.refresh(PROBLEMS_WINDOW.into(), None);
            }
        }));
        let shared = Shared {
            find: find_window::Service::new(documents.clone(), tool_windows.clone()),
            calls,
            documents,
            diagnostics,
            tool_windows,
            runtime,
            hierarchies: Mutex::default(),
            files_of_the_project: OnceLock::new(),
        };
        let _ = self.shared.set(Arc::new(shared));
    }

    pub fn shared(&self) -> Option<Arc<Shared>> {
        self.shared.get().cloned()
    }

    /// [`TOGGLE_FIND`] and [`TOGGLE_PROBLEMS`].
    pub fn toggle(&self, command: &str) -> Result<(), ApiError> {
        let window = match command {
            TOGGLE_FIND => FIND_WINDOW,
            _ => PROBLEMS_WINDOW,
        };
        match self.shared.get() {
            Some(shared) => shared.tool_windows.toggle(window.into()),
            None => Ok(()),
        }
    }
}

/// The windows and their commands, in the manifest of the plugin.
pub fn contributions() -> Vec<Contribution> {
    let button = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let of_problems = vec![
        button(inspection::INSPECT, ActionIcon::Run),
        button(inspection::AGAIN, ActionIcon::Refresh),
        button(VIEW_OPTIONS, ActionIcon::Settings),
        button(EXPAND_SELECTED, ActionIcon::ExpandAll),
        button(COLLAPSE_ALL, ActionIcon::CollapseAll),
    ];
    let window = |id: &str, title_key: &str, icon, toggle: &str, actions| {
        ToolWindow {
            id: id.into(),
            title_key: title_key.into(),
            location: Place::Bottom,
            icon: Some(Icon::Action(icon)),
            toggle_command: toggle.into(),
            content: ContentKind::Tree,
            open_at_start: false,
            actions,
        }
        .into()
    };
    vec![
        window(
            FIND_WINDOW,
            "editor.windows.find",
            ActionIcon::Find,
            TOGGLE_FIND,
            // The ones of a refactoring that waits there come first (N17).
            [asked::preview_actions(), find_window::actions()].concat(),
        ),
        window(
            PROBLEMS_WINDOW,
            "editor.windows.problems",
            ActionIcon::Problems,
            TOGGLE_PROBLEMS,
            of_problems,
        ),
        language_command(TOGGLE_FIND, "editor.windows.toggle_find", None),
        language_command(TOGGLE_PROBLEMS, "editor.windows.problems", None),
        DocumentListener {
            languages: Vec::new(),
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
    ]
}

pub fn is_command(id: &str) -> bool {
    [TOGGLE_FIND, TOGGLE_PROBLEMS].contains(&id)
}

/// The arguments of `editor.open-file` that select a place.
pub fn open_arguments(location: &Location) -> Vec<Argument> {
    let number = |value: u32| Value::Integer(i64::from(value));
    vec![
        Argument::new(PATH, location.path.as_str()),
        Argument::new(LINE, number(location.range.start.line)),
        Argument::new(CHARACTER, number(location.range.start.character)),
        Argument::new(END_LINE, number(location.range.end.line)),
        Argument::new(END_CHARACTER, number(location.range.end.character)),
    ]
}

impl ToolWindowHandler for LanguageWindows {
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            let Some(shared) = self.shared.get() else {
                return Ok(Vec::new());
            };
            if window == hierarchy::WINDOW {
                return Ok(hierarchy::children(shared, parent.as_deref()).await);
            }
            if window == FIND_WINDOW
                && let Some(nodes) = shared.preview_children(parent.as_deref())
            {
                return Ok(nodes);
            }
            match (window.as_str(), parent) {
                (FIND_WINDOW, parent) => Ok(shared.find.children(parent).await),
                (PROBLEMS_WINDOW, None) => Ok(self.problems.rows(shared).await),
                (PROBLEMS_WINDOW, Some(parent)) => Ok(self.problems.below(shared, &parent)),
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
            if let (hierarchy::WINDOW, Some(shared)) = (window.as_str(), self.shared.get()) {
                hierarchy::event(shared, event);
                return Ok(());
            }
            if let (ToolWindowEvent::Selected(node), Some(shared)) = (&event, self.shared.get())
                && window == PROBLEMS_WINDOW
            {
                self.problems.selected(node, shared);
                return Ok(());
            }
            if let (ToolWindowEvent::Checked(change), Some(shared)) = (&event, self.shared.get()) {
                shared.check_preview(change);
            }
            let (ToolWindowEvent::Activated(node), Some(shared)) = (event, self.shared.get())
            else {
                return Ok(());
            };
            if window == FIND_WINDOW && shared.has_preview() {
                if let Some(place) = shared.preview_place(&node) {
                    shared.open(&place);
                }
                return Ok(());
            }
            let location = match window.as_str() {
                FIND_WINDOW => shared.find.opened(&node),
                PROBLEMS_WINDOW => node.strip_prefix(tree::PROBLEM).and_then(tree::place),
                _ => None,
            };
            if let Some(location) = location {
                shared.open(&location);
            }
            Ok(())
        })
    }
}

impl DocumentHandler for LanguageWindows {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if let (DocumentEvent::Changed(change), Some(shared)) = (event, self.shared.get()) {
                shared.find.changed(vec![change.path]).await;
            }
            Ok(())
        })
    }
}

impl ProjectHandler for LanguageWindows {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if let (ProjectEvent::FilesChanged(files), Some(shared)) = (event, self.shared.get()) {
                let paths = files.into_iter().map(|file| file.path);
                shared.find.changed(paths.collect()).await;
            }
            Ok(())
        })
    }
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

/// What the summary of Problems counts (QA-4: the English text of one is not the one of many).
#[derive(Clone, Copy)]
pub enum Counted {
    Errors,
    Warnings,
    Notes,
}

pub fn counted(what: Counted, count: usize) -> String {
    let text = match (what, count) {
        (Counted::Errors, 1) => t!("editor.windows.errors_one"),
        (Counted::Errors, _) => t!("editor.windows.errors_other", count = count),
        (Counted::Warnings, 1) => t!("editor.windows.warnings_one"),
        (Counted::Warnings, _) => t!("editor.windows.warnings_other", count = count),
        (Counted::Notes, 1) => t!("editor.windows.notes_one"),
        (Counted::Notes, _) => t!("editor.windows.notes_other", count = count),
    };
    text.into_owned()
}
