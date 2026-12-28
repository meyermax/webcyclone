//! The plugin `todo` (N40, docs/decisions/0185): the settings with the patterns, the tool window TODO — a tree of the files
//! with notes, with a tab for the project, the file in front, a scope and the changed files — and its commands.
//!
//! The lines are found by the sources of the search, so what git ignores is left out and what is not saved is in it; then
//! each of these files is read, and the notes in its comments stay ([`notes_of`]). That is done when the window is seen
//! the first time, and for the files that change while it is seen.

use std::{
    collections::BTreeSet,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    CoreServices, Runtime, SearchResults, SearchUpdate, VcsStore,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        document_handler::DocumentHandler,
        documents::DocumentEvent,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        listeners::{DocumentListener, ProjectListener},
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem},
        pick_list_handler::PickListHandler,
        pick_lists::{PickAnchor, PickItem, PickList},
        project::ProjectEvent,
        project_handler::ProjectHandler,
        search::{CommandTarget, SearchKind, SearchOptions, SearchTarget},
        settings::Setting,
        storage::Store,
        texts::Label,
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
            ToolWindowEvent, TreeNode, WindowAction,
        },
        values::{Value, ValueKind},
    },
};
use webcyclone_view_api::{ContentTab, ContentTabs, MainThreadCommands};

use super::{
    kept,
    notes::{Node, Notes, Scope, Tab, Wanted, notes_of},
    patterns::{CONTINUED, FILTERS, PATTERNS, Patterns, STANDARD},
};
use crate::{
    editor::{bookmarks::plugin::text_of, language::windows::open_arguments, plugin::OPEN_FILE},
    tool_windows::TabsOfTree,
};

pub const PLUGIN: &str = "todo";
/// The tool window.
pub const WINDOW: &str = "todo.window";
pub const TOGGLE_WINDOW: &str = "todo.toggle-window";
pub const GROUP_BY_FOLDER: &str = "todo.group-by-folder";
pub const AUTOSCROLL: &str = "todo.autoscroll-to-source";
pub const FILTER: &str = "todo.filter";
pub const CHOOSE_SCOPE: &str = "todo.choose-scope";
pub const REFRESH: &str = "todo.refresh";
/// What the lists run.
const SET_FILTER: &str = "todo.set-filter";
const SET_SCOPE: &str = "todo.set-scope";
/// Before the name of a scope of the person or of the project (U50), in what [`SET_SCOPE`] is told.
const NAMED: &str = "named:";
/// The window does it on its main thread: the note of a row in the editors, the focus stays in the tree.
pub const SHOW_IN_EDITOR: &str = "todo.show-in-editor";
/// The lists.
const FILTERS_LIST: &str = "todo.filters-list";
const SCOPES_LIST: &str = "todo.scopes-list";

/// Arguments: the row of the tool window, what was chosen in a list.
pub const ELEMENT: &str = "element";
const TEXT: &str = "text";

const IN_WINDOW: &str = "tool-window == todo.window";

/// So many lines are looked at in the project.
const LIMIT: u32 = 10_000;
/// After so many files the window shows what was found until then.
const AT_ONCE: usize = 100;
/// So soon the search has heard of a file that is new.
const SEARCH_HEARS: Duration = Duration::from_millis(300);

/// The commands of the window, with the keys of their titles and their group in its menu.
const OF_THE_WINDOW: [(&str, &str, i32); 5] = [
    (FILTER, "editor.todo.commands.filter", 10),
    (CHOOSE_SCOPE, "editor.todo.commands.choose_scope", 10),
    (GROUP_BY_FOLDER, "editor.todo.commands.group_by_folder", 20),
    (AUTOSCROLL, "editor.todo.commands.autoscroll", 20),
    (REFRESH, "editor.todo.commands.refresh", 30),
];

/// What the plugin and the window of its project share.
#[derive(Clone)]
pub struct Parts {
    pub notes: Arc<Mutex<Notes>>,
    /// The services of the plugin.
    pub host: Host,
    pub runtime: Arc<dyn Runtime>,
    pub search: SearchResults,
    pub vcs: VcsStore,
    /// The name of the project: the files that are in no folder are under it.
    pub project: Arc<str>,
}

impl Parts {
    pub fn lock(&self) -> MutexGuard<'_, Notes> {
        self.notes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window asks for its rows again. Without the window there is nothing to show anew.
    pub fn refresh(&self) {
        let _ = self.host.tool_windows.refresh(WINDOW.into(), None);
    }

    /// A thread looks at what changed, if none does.
    pub fn look(&self) {
        if self.lock().begins() {
            self.runtime.spawn(Box::pin(look(self.clone())));
        }
    }

    /// Something of the project changed. The files are looked at now when the window is seen, or when it is seen again.
    fn heard(&self, tell: impl FnOnce(&mut Notes)) {
        let mut notes = self.lock();
        tell(&mut notes);
        let is_seen = notes.is_seen;
        drop(notes);
        if is_seen {
            self.look();
        }
    }

    fn keep(&self) {
        let text = kept::written(&self.lock().shown);
        // How the window looks is no reason for a message.
        let _ = self
            .host
            .storage
            .set(Store::Project, kept::KEY.into(), Some(text));
    }
}

impl TabsOfTree for Parts {
    fn tabs(&self) -> ContentTabs {
        let tabs = Tab::ALL.map(|tab| {
            let label = match tab {
                Tab::Project => t!("editor.todo.tabs.project"),
                Tab::File => t!("editor.todo.tabs.file"),
                Tab::Scope => t!("editor.todo.tabs.scope"),
                Tab::Changes => t!("editor.todo.tabs.changes"),
            };
            ContentTab {
                id: tab.id().to_owned(),
                label: label.into_owned(),
            }
        });
        ContentTabs {
            tabs: tabs.into(),
            selected: self.lock().shown.tab.id().to_owned(),
        }
    }

    fn select(&self, id: &str) {
        if let Some(tab) = Tab::of(id) {
            self.lock().shown.tab = tab;
            self.refresh();
        }
    }
}

/// The files with lines that a pattern finds, of the project or of these masks, and whether there are more. The search
/// knows which files are left out; it would look into a directory by its name even when git ignores it.
async fn find(parts: &Parts, patterns: &Patterns, files: Vec<String>) -> (BTreeSet<String>, bool) {
    let mut paths = BTreeSet::new();
    let Some(query) = patterns.as_one() else {
        return (paths, false);
    };
    let options = SearchOptions {
        directory: None,
        match_case: true,
        whole_word: false,
        regular_expression: true,
        files,
    };
    let started = parts
        .search
        .start(SearchKind::Text, &query, LIMIT, &options);
    let Ok(mut run) = started else {
        return (paths, false);
    };
    let mut count = 0;
    while let Some(update) = run.next().await {
        let SearchUpdate::Results { results, .. } = update else {
            continue;
        };
        count += results.len();
        paths.extend(results.into_iter().filter_map(|line| match line.target {
            SearchTarget::Location(place) => Some(place.path),
            SearchTarget::File(_) | SearchTarget::Command(_) => None,
        }));
    }
    (paths, count >= LIMIT as usize)
}

/// Reads a file and keeps its notes. Whether they are other ones than before; an error when it cannot be read.
async fn read(parts: &Parts, patterns: &Patterns, path: &str) -> Result<bool, ApiError> {
    let documents = &parts.host.documents;
    let text = documents.read(path.to_owned()).await?;
    let notes = notes_of(&documents.language_of(path.to_owned()), &text, patterns);
    Ok(parts.lock().put(path, notes))
}

/// Looks at all that changed until there is nothing left.
async fn look(parts: Parts) {
    loop {
        let (wanted, patterns) = {
            let mut notes = parts.lock();
            (notes.take_wanted(), notes.patterns.clone())
        };
        let is_new = match wanted {
            None => return,
            Some(Wanted::All) => {
                let (paths, is_cut) = find(&parts, &patterns, Vec::new()).await;
                for (index, path) in paths.iter().enumerate() {
                    if read(&parts, &patterns, path).await.is_err() {
                        parts.lock().gone(path);
                    }
                    if index % AT_ONCE == AT_ONCE - 1 {
                        parts.refresh();
                    }
                }
                parts.lock().whole(&paths, is_cut);
                true
            }
            Some(Wanted::Files(paths)) => look_at(&parts, &patterns, &paths).await,
        };
        if is_new {
            parts.refresh();
        }
    }
}

/// Looks at the files and the directories that changed. Whether the notes are other ones.
async fn look_at(parts: &Parts, patterns: &Patterns, paths: &BTreeSet<String>) -> bool {
    let documents = &parts.host.documents;
    let mut is_new = false;
    // What may have its first notes: one search tells which of them are not left out.
    let mut first = Vec::new();
    for path in paths {
        if parts.lock().knows(path) {
            let read = read(parts, patterns, path).await;
            is_new |= read.unwrap_or_else(|_| parts.lock().gone(path));
            continue;
        }
        match documents.read(path.clone()).await {
            Ok(text) => {
                // Most of the files that had no notes have none now either.
                let language = documents.language_of(path.clone());
                if !notes_of(&language, &text, patterns).is_empty() {
                    first.push(path);
                }
            }
            Err(_) => {
                let there = parts.host.project.read_directory(path.clone()).await;
                match there {
                    Ok(_) => first.push(path),
                    Err(_) => is_new |= parts.lock().gone(path),
                }
            }
        }
    }
    if first.is_empty() {
        return is_new;
    }
    let masks: Vec<String> = first.iter().map(|path| as_a_mask(path)).collect();
    let (mut found, _) = find(parts, patterns, masks.clone()).await;
    let is_found = |path: &str| {
        let inside = format!("{path}/");
        let mut found = found.iter();
        found.any(|file| file == path || file.starts_with(&inside))
    };
    if !first.iter().all(|path| is_found(path)) {
        // Left out, or so new that the search has not heard of it yet.
        parts.runtime.timer(SEARCH_HEARS).await;
        found = find(parts, patterns, masks).await.0;
    }
    for path in found {
        is_new |= read(parts, patterns, &path).await.unwrap_or_default();
    }
    is_new
}

/// The mask that only this file fits, or what is in this directory.
pub(in crate::editor) fn as_a_mask(path: &str) -> String {
    let mut mask = String::with_capacity(path.len() + 1);
    // From the root of the project.
    mask.push('/');
    for character in path.chars() {
        if "*?[]{}\\ ".contains(character) {
            mask.push('\\');
        }
        mask.push(character);
    }
    mask
}

struct Handler {
    parts: Parts,
    main_thread: MainThreadCommands,
    /// What the last run kept was read.
    is_restored: AtomicBool,
}

/// The plugin of a project, with its services; `main_thread` asks the window of the project for the command it does.
pub fn plugin(
    host: Host,
    main_thread: MainThreadCommands,
    runtime: &Arc<dyn Runtime>,
    services: &CoreServices,
    project: &str,
) -> (Plugin, Parts) {
    let parts = Parts {
        notes: Arc::default(),
        host,
        runtime: runtime.clone(),
        search: services.search.clone(),
        vcs: services.vcs.clone(),
        project: project.into(),
    };
    let handler = Arc::new(Handler {
        parts: parts.clone(),
        main_thread,
        is_restored: AtomicBool::new(false),
    });
    let plugin = Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "editor.todo.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/editor/todo.en.toml").into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            tool_window_handler: Some(handler.clone()),
            pick_list_handler: Some(handler.clone()),
            document_handler: Some(handler.clone()),
            project_handler: Some(handler),
            ..Handlers::default()
        },
    };
    (plugin, parts)
}

fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>, parameter: Option<&str>| {
        let parameters = parameter.into_iter().map(|name| Parameter {
            name: name.into(),
            kind: ValueKind::Text,
            required: true,
        });
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters: parameters.collect(),
        })
    };
    let setting = |key: &str, kind: ValueKind, default: Value, description: &str| {
        Contribution::from(Setting {
            key: key.into(),
            kind,
            default,
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        })
    };
    let list = |id: &str, title: &str| {
        Contribution::from(PickList {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: Some(title.into()),
        })
    };
    let standard = Value::Texts(STANDARD.map(str::to_owned).into());
    let mut all = vec![
        setting(
            PATTERNS,
            ValueKind::Texts,
            standard,
            "editor.todo.settings.patterns",
        ),
        setting(
            CONTINUED,
            ValueKind::Boolean,
            true.into(),
            "editor.todo.settings.continued",
        ),
        setting(
            FILTERS,
            ValueKind::Texts,
            Value::Texts(Vec::new()),
            "editor.todo.settings.filters",
        ),
        command(
            TOGGLE_WINDOW,
            "editor.todo.commands.toggle_window",
            None,
            None,
        ),
        // Only the lists and the tree run them: a required parameter keeps them out of Find Action.
        command(SET_FILTER, "editor.todo.commands.filter", None, Some(TEXT)),
        command(
            SET_SCOPE,
            "editor.todo.commands.choose_scope",
            None,
            Some(TEXT),
        ),
        command(
            SHOW_IN_EDITOR,
            "editor.todo.commands.autoscroll",
            None,
            Some(ELEMENT),
        ),
        list(FILTERS_LIST, "editor.todo.lists.filters"),
        list(SCOPES_LIST, "editor.todo.lists.scopes"),
        DocumentListener {
            languages: Vec::new(),
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
    ];
    for (order, (id, title, group)) in (0..).zip(OF_THE_WINDOW) {
        all.push(command(id, title, Some(IN_WINDOW), None));
        all.push(
            MenuItem {
                command: id.into(),
                menu: Menu::ToolWindow(WINDOW.into()),
                group,
                order,
            }
            .into(),
        );
    }
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon,
    };
    all.push(
        ToolWindow {
            id: WINDOW.into(),
            title_key: "editor.todo.title".into(),
            location: Dock::Bottom,
            icon: Some(Icon::Action(ActionIcon::Script)),
            toggle_command: TOGGLE_WINDOW.into(),
            content: ContentKind::Tree,
            open_at_start: false,
            actions: vec![
                action(FILTER, Icon::Action(ActionIcon::Settings)),
                action(GROUP_BY_FOLDER, Icon::Directory),
                action(AUTOSCROLL, Icon::Action(ActionIcon::Locate)),
                action(REFRESH, Icon::Action(ActionIcon::Refresh)),
            ],
        }
        .into(),
    );
    all
}

impl Handler {
    /// The first level of the tree. The first time the files are looked at, as the person left the window.
    async fn first_level(&self) -> Vec<TreeNode> {
        let parts = &self.parts;
        if !self.is_restored.swap(true, Ordering::Relaxed) {
            let storage = &parts.host.storage;
            // The store answers from memory once it was read: a flush waits for it.
            let read = storage.flush(Store::Project).await;
            let read = read.and_then(|()| storage.get(Store::Project, kept::KEY.into()));
            let mut notes = parts.lock();
            let shown = read.ok().flatten();
            if let Some(shown) = shown.and_then(|text| kept::read(&text, &notes.shown)) {
                notes.shown = shown;
            }
        }
        let (front, patterns) = {
            let mut notes = parts.lock();
            notes.asked();
            let front = notes.front().filter(|_| notes.shown.tab == Tab::File);
            (front.map(str::to_owned), notes.patterns.clone())
        };
        parts.look();
        if let Some(path) = front {
            let documents = &parts.host.documents;
            let text = documents.read(path.clone()).await.unwrap_or_default();
            let found = notes_of(&documents.language_of(path.clone()), &text, &patterns);
            parts.lock().put_front(&path, found);
        }
        parts
            .lock()
            .nodes(&parts.vcs.statuses(), None, &parts.project)
    }

    fn filters(&self) -> Vec<PickItem> {
        let notes = self.parts.lock();
        let all = t!("editor.todo.show_all").into_owned();
        let filters = notes.patterns.filters().into_iter();
        let filters = filters.map(|filter| (filter.to_owned(), filter));
        let chosen = notes.shown.filter.as_deref().unwrap_or_default();
        let all = std::iter::once((all, "")).chain(filters);
        all.map(|(label, filter)| item(label, filter == chosen, SET_FILTER, filter))
            .collect()
    }

    fn scopes(&self) -> Vec<PickItem> {
        let notes = self.parts.lock();
        let chosen = notes.shown.scope;
        let scopes = Scope::ALL.into_iter();
        let scopes = scopes.map(|it| item(it.name(), it == chosen, SET_SCOPE, it.id()));
        // The ones of the person and of the project (U50).
        let named = notes.scopes.iter().map(|scope| {
            let is_chosen =
                chosen == Scope::Named && notes.shown.named.as_ref() == Some(&scope.name);
            let id = format!("{NAMED}{}", scope.name);
            item(scope.name.clone(), is_chosen, SET_SCOPE, &id)
        });
        scopes.chain(named).collect()
    }
}

/// A row of a list that runs a command with what it stands for.
fn item(label: String, is_chosen: bool, command: &str, text: &str) -> PickItem {
    PickItem {
        label: Label::Data(label),
        detail: is_chosen.then(|| t!("editor.todo.chosen").into_owned()),
        icon: None,
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments: vec![Argument::new(TEXT, text)],
        },
    }
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let host = &self.parts.host;
            let text = text_of(&args, TEXT).unwrap_or_default();
            let lists = &host.pick_lists;
            match command.as_str() {
                TOGGLE_WINDOW => return host.tool_windows.toggle(WINDOW.into()),
                SHOW_IN_EDITOR => return self.main_thread.run(command, args).await,
                FILTER => return lists.show(FILTERS_LIST.into(), None, PickAnchor::Center),
                CHOOSE_SCOPE => return lists.show(SCOPES_LIST.into(), None, PickAnchor::Center),
                REFRESH => {
                    self.parts.lock().all_changed();
                    self.parts.look();
                    return Ok(());
                }
                _ => {}
            }
            let mut notes = self.parts.lock();
            let shown = &mut notes.shown;
            match command.as_str() {
                GROUP_BY_FOLDER => shown.by_folder = !shown.by_folder,
                AUTOSCROLL => shown.scrolls = !shown.scrolls,
                SET_FILTER => shown.filter = (!text.is_empty()).then(|| text.to_owned()),
                SET_SCOPE => {
                    let named = text.strip_prefix(NAMED);
                    let scope = named.map(|_| Scope::Named).or_else(|| Scope::of(text));
                    if let Some(scope) = scope {
                        shown.scope = scope;
                        shown.named = named.map(str::to_owned);
                        shown.tab = Tab::Scope;
                    }
                }
                _ => return Err(unexpected(&command, "the plugin has no such command")),
            }
            drop(notes);
            self.parts.keep();
            self.parts.refresh();
            Ok(())
        })
    }
}

impl PickListHandler for Handler {
    fn items(
        &self,
        list: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        let items = match list.as_str() {
            FILTERS_LIST => Ok(self.filters()),
            SCOPES_LIST => Ok(self.scopes()),
            _ => Err(unexpected(&list, "the plugin has no such list")),
        };
        Box::pin(std::future::ready(items))
    }
}

impl DocumentHandler for Handler {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let path = match event {
            DocumentEvent::Changed(change) => Some(change.path),
            // What was not saved is gone.
            DocumentEvent::Closed(path) => Some(path),
            DocumentEvent::Lost => {
                self.parts.heard(Notes::all_changed);
                None
            }
            _ => None,
        };
        if let Some(path) = path {
            self.parts.heard(|notes| notes.changed(&path));
            let notes = self.parts.lock();
            let is_its = notes.shown.tab == Tab::File && notes.front() == Some(&*path);
            let is_shown = notes.is_seen && is_its;
            drop(notes);
            if is_shown {
                self.parts.refresh();
            }
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl ProjectHandler for Handler {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match event {
            ProjectEvent::FilesChanged(files) => self.parts.heard(|notes| {
                for file in &files {
                    notes.changed(&file.path);
                }
            }),
            ProjectEvent::Rescan(_) => self.parts.heard(Notes::all_changed),
            ProjectEvent::TrustChanged(_) | ProjectEvent::ProgramEnded(_) => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl ToolWindowHandler for Handler {
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            if window != WINDOW {
                return Err(unexpected(&window, "the plugin has no such window"));
            }
            let Some(parent) = parent else {
                return Ok(self.first_level().await);
            };
            let parts = &self.parts;
            let nodes = Node::of(&parent).map(|parent| {
                let statuses = parts.vcs.statuses();
                parts.lock().nodes(&statuses, Some(&parent), &parts.project)
            });
            Ok(nodes.unwrap_or_default())
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree(&window))))
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree(&window))))
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree(&window))))
    }

    fn form(&self, window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree(&window))))
    }

    /// Enter and a double click go to the note. With Autoscroll to Source the editors show the one that is selected.
    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let mut notes = self.parts.lock();
        let commands = &self.parts.host.commands;
        let done = match event {
            ToolWindowEvent::Activated(id) => {
                let place = Node::of(&id).and_then(|node| notes.place_of(&node));
                drop(notes);
                place.map_or(Ok(()), |place| {
                    commands.execute(OPEN_FILE.into(), open_arguments(&place))
                })
            }
            ToolWindowEvent::Selected(id) if notes.shown.scrolls => {
                notes.selected = Some(id.clone());
                drop(notes);
                let args = vec![Argument::new(ELEMENT, id)];
                commands.execute(SHOW_IN_EDITOR.into(), args)
            }
            _ => Ok(()),
        };
        Box::pin(std::future::ready(done))
    }
}

fn not_a_tree(window: &str) -> ApiError {
    unexpected(window, "the window is a tree")
}

fn unexpected(what: &str, message: &str) -> ApiError {
    ApiError {
        code: "todo.unexpected-call".into(),
        place: what.into(),
        message: message.into(),
        expected: "a command, a list or a window of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N40: the mask of a name fits the name and nothing that looks like it: the pages of a site are `[id].tsx`.
    #[test]
    fn n40_a_mask_is_the_path() {
        assert_eq!(as_a_mask("a.ts"), "/a.ts");
        assert_eq!(as_a_mask("src/[id].tsx"), "/src/\\[id\\].tsx");
        assert_eq!(as_a_mask("!a*? {b}\\.ts"), "/!a\\*\\?\\ \\{b\\}\\\\.ts");
    }
}
