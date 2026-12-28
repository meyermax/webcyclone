//! The plugin `endpoints` (R29, docs/decisions/0205): it looks for the files that say something of a route with the sources
//! of the search, reads each of them, and follows the ones that change. The tool window is there once somebody asks for
//! it: most projects have no server.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    CoreServices, Registry, Runtime, SearchResults, SearchUpdate,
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
        texts::Label,
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
            ToolWindowEvent, TreeNode, WindowAction,
        },
        values::ValueKind,
    },
    routes::{FILES, Framework, LINES, of_file, request_of},
};
use webcyclone_view_api::MainThreadCommands;

use super::index::{Index, Wanted};
use crate::editor::{
    bookmarks::plugin::text_of, language::windows::open_arguments, plugin::OPEN_FILE,
    todo::plugin::as_a_mask,
};

pub const PLUGIN: &str = "endpoints";
/// The tool window.
pub const WINDOW: &str = "endpoints.window";
pub const TOGGLE_WINDOW: &str = "endpoints.toggle-window";
pub const FILTER: &str = "endpoints.filter";
pub const REFRESH: &str = "endpoints.refresh";
/// The menu of a row: a file with a request to the route, and the path of it.
pub const NEW_REQUEST: &str = "endpoints.new-request";
pub const COPY_PATH: &str = "endpoints.copy-path";
/// The window does it on its main thread.
pub const OPEN_REQUEST: &str = "endpoints.open-request";
/// What the list of the servers runs.
const SET_FILTER: &str = "endpoints.set-filter";
const FILTERS_LIST: &str = "endpoints.filters-list";

/// Arguments: the row of the tool window, a text.
const ELEMENT: &str = "element";
pub const TEXT: &str = "text";

const IN_WINDOW: &str = "tool-window == endpoints.window";
/// So many lines are looked at in the project.
const LIMIT: u32 = 10_000;
/// After so many files the window shows what was found until then.
const AT_ONCE: usize = 100;
/// So soon the search has heard of a file that is new.
const SEARCH_HEARS: Duration = Duration::from_millis(300);

/// The commands of the menu of a row: with the keys of their titles, their group, and whether they are about the row.
const MENU: [(&str, &str, i32, bool); 4] = [
    (
        NEW_REQUEST,
        "editor.endpoints.commands.new_request",
        10,
        true,
    ),
    (COPY_PATH, "editor.endpoints.commands.copy_path", 10, true),
    (FILTER, "editor.endpoints.commands.filter", 20, false),
    (REFRESH, "editor.endpoints.commands.refresh", 20, false),
];

#[derive(Clone)]
struct Parts {
    index: Arc<Mutex<Index>>,
    host: Host,
    registry: Registry,
    runtime: Arc<dyn Runtime>,
    search: SearchResults,
}

impl Parts {
    fn lock(&self) -> MutexGuard<'_, Index> {
        self.index.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window asks for its rows again, if it is seen.
    fn refresh(&self) {
        let _ = self.host.tool_windows.refresh(WINDOW.into(), None);
    }

    /// A thread looks at what changed, if none does.
    fn look(&self) {
        if self.lock().begins() {
            self.runtime.spawn(Box::pin(look(self.clone())));
        }
    }

    /// Something of the project changed: a thread looks at it, once somebody saw the window.
    fn heard(&self, tell: impl FnOnce(&mut Index)) {
        tell(&mut self.lock());
        self.look();
    }
}

/// The files of the project, or of these masks, that say something of a route.
async fn find(parts: &Parts, masks: Option<Vec<String>>) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    let options = SearchOptions {
        directory: None,
        match_case: true,
        whole_word: false,
        regular_expression: true,
        files: masks.unwrap_or_else(|| FILES.map(str::to_owned).into()),
    };
    let started = parts.search.start(SearchKind::Text, LINES, LIMIT, &options);
    let Ok(mut run) = started else {
        return paths;
    };
    while let Some(update) = run.next().await {
        let SearchUpdate::Results { results, .. } = update else {
            continue;
        };
        paths.extend(results.into_iter().filter_map(|line| match line.target {
            SearchTarget::Location(place) => Some(place.path),
            SearchTarget::File(_) | SearchTarget::Command(_) => None,
        }));
    }
    paths
}

/// Reads a file, as it is in the editor, and keeps its routes. Whether they are other ones than before.
async fn read(parts: &Parts, path: &str) -> Result<bool, ApiError> {
    let text = parts.host.documents.read(path.to_owned()).await?;
    let routes = of_file(path, &text);
    Ok(parts.lock().put(path, routes))
}

/// Looks at all that changed until there is nothing left.
async fn look(parts: Parts) {
    loop {
        let wanted = parts.lock().take_wanted();
        let is_new = match wanted {
            None => return,
            Some(Wanted::All) => {
                let paths = find(&parts, None).await;
                for (index, path) in paths.iter().enumerate() {
                    if read(&parts, path).await.is_err() {
                        parts.lock().gone(path);
                    }
                    if index % AT_ONCE == AT_ONCE - 1 {
                        parts.refresh();
                    }
                }
                parts.lock().is_whole_with(&paths);
                true
            }
            Some(Wanted::Files(paths)) => look_at(&parts, &paths).await,
        };
        if is_new {
            parts.refresh();
        }
    }
}

/// Looks at the files and the directories that changed. Whether the routes are other ones.
async fn look_at(parts: &Parts, paths: &BTreeSet<String>) -> bool {
    let is_code = |path: &str| FILES.iter().any(|mask| path.ends_with(&mask[1..]));
    let mut is_new = false;
    // What may have its first routes: one search tells which of them are not left out.
    let mut first = Vec::new();
    for path in paths {
        if parts.lock().knows(path) {
            let read = read(parts, path).await;
            is_new |= read.unwrap_or_else(|_| parts.lock().gone(path));
        } else if is_code(path) {
            let text = parts.host.documents.read(path.clone()).await;
            if text.is_ok_and(|text| !of_file(path, &text).is_empty()) {
                first.push(path);
            }
        } else if parts
            .host
            .project
            .read_directory(path.clone())
            .await
            .is_ok()
        {
            first.push(path);
        } else {
            is_new |= parts.lock().gone(path);
        }
    }
    if first.is_empty() {
        return is_new;
    }
    let masks: Vec<String> = first.iter().map(|path| as_a_mask(path)).collect();
    let mut found = find(parts, Some(masks.clone())).await;
    if found.is_empty() {
        // Left out, or so new that the search has not heard of it yet.
        parts.runtime.timer(SEARCH_HEARS).await;
        found = find(parts, Some(masks)).await;
    }
    for path in found.iter().filter(|path| is_code(path)) {
        is_new |= read(parts, path).await.unwrap_or_default();
    }
    is_new
}

struct Handler {
    parts: Parts,
    main_thread: MainThreadCommands,
}

/// The plugin of a project, with its services; `main_thread` asks the window of the project for the command it does.
pub fn plugin(
    host: Host,
    registry: Registry,
    main_thread: MainThreadCommands,
    runtime: &Arc<dyn Runtime>,
    services: &CoreServices,
) -> Plugin {
    let parts = Parts {
        index: Arc::default(),
        host,
        registry,
        runtime: runtime.clone(),
        search: services.search.clone(),
    };
    let handler = Arc::new(Handler { parts, main_thread });
    Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "editor.endpoints.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/editor/endpoints.en.toml").into(),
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
    }
}

fn contributions() -> Vec<Contribution> {
    let command =
        |id: &str, title: &str, condition: Option<&str>, parameter: Option<(&str, bool)>| {
            let parameters = parameter.into_iter().map(|(name, required)| Parameter {
                name: name.into(),
                kind: ValueKind::Text,
                required,
            });
            Contribution::from(Command {
                id: id.into(),
                title_key: title.into(),
                condition: condition.map(str::to_owned),
                parameters: parameters.collect(),
            })
        };
    let mut all = vec![
        command(
            TOGGLE_WINDOW,
            "editor.endpoints.commands.toggle_window",
            None,
            None,
        ),
        // Only the list and the plugin run them: a required parameter keeps them out of Find Action.
        command(
            SET_FILTER,
            "editor.endpoints.commands.filter",
            None,
            Some((TEXT, true)),
        ),
        command(
            OPEN_REQUEST,
            "editor.endpoints.commands.new_request",
            None,
            Some((TEXT, true)),
        ),
        PickList {
            id: FILTERS_LIST.into(),
            title_key: "editor.endpoints.commands.filter".into(),
            placeholder_key: Some("editor.endpoints.commands.filter".into()),
        }
        .into(),
        DocumentListener {
            languages: Vec::new(),
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
    ];
    for (id, title, _, is_of_a_row) in MENU {
        let parameter = is_of_a_row.then_some((ELEMENT, false));
        all.push(command(id, title, Some(IN_WINDOW), parameter));
    }
    all
}

/// The tool window and its menu: they come when a person asks for the window the first time.
fn window() -> Vec<Contribution> {
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let window = ToolWindow {
        id: WINDOW.into(),
        title_key: "editor.endpoints.title".into(),
        location: Dock::Bottom,
        icon: Some(Icon::Action(ActionIcon::Branch)),
        toggle_command: TOGGLE_WINDOW.into(),
        content: ContentKind::Tree,
        open_at_start: false,
        actions: vec![
            action(FILTER, ActionIcon::Settings),
            action(REFRESH, ActionIcon::Refresh),
        ],
    };
    let items = (0..).zip(MENU).map(|(order, (id, _, group, _))| {
        Contribution::from(MenuItem {
            command: id.into(),
            menu: Menu::ToolWindow(WINDOW.into()),
            group,
            order,
        })
    });
    std::iter::once(window.into()).chain(items).collect()
}

impl Handler {
    fn filters(&self) -> Vec<PickItem> {
        let mut index = self.parts.lock();
        let chosen = index.filter;
        let all = t!("editor.endpoints.every_server").into_owned();
        let servers = index.frameworks().into_iter();
        let servers = servers.map(|server| (server.name().to_owned(), Some(server)));
        let items = std::iter::once((all, None)).chain(servers);
        let items = items.map(|(label, server)| PickItem {
            label: Label::Data(label),
            detail: (server == chosen).then(|| t!("editor.endpoints.chosen").into_owned()),
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: SET_FILTER.into(),
                arguments: vec![Argument::new(TEXT, server.map_or("", Framework::name))],
            },
        });
        items.collect()
    }

    /// Shows the window or hides it. The first time it is made.
    fn toggle(&self) -> Result<(), ApiError> {
        let windows = &self.parts.host.tool_windows;
        if windows.toggle(WINDOW.into()).is_ok() {
            return Ok(());
        }
        for contribution in window() {
            self.parts.registry.contribute(PLUGIN, contribution)?;
        }
        windows.toggle(WINDOW.into())
    }
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let parts = &self.parts;
            let row = text_of(&args, ELEMENT);
            let endpoint = row.and_then(|row| parts.lock().endpoint(row));
            match command.as_str() {
                TOGGLE_WINDOW => self.toggle(),
                OPEN_REQUEST => self.main_thread.run(command, args).await,
                FILTER => {
                    let lists = &parts.host.pick_lists;
                    lists.show(FILTERS_LIST.into(), None, PickAnchor::Center)
                }
                SET_FILTER => {
                    let name = text_of(&args, TEXT).unwrap_or_default();
                    let mut servers = Framework::ALL.into_iter();
                    parts.lock().filter = servers.find(|server| server.name() == name);
                    parts.refresh();
                    Ok(())
                }
                REFRESH => {
                    parts.heard(Index::all_changed);
                    Ok(())
                }
                COPY_PATH => match endpoint {
                    Some(endpoint) => parts.host.clipboard.write_text(endpoint.path).await,
                    None => Ok(()),
                },
                NEW_REQUEST => match endpoint {
                    Some(endpoint) => {
                        let args = vec![Argument::new(TEXT, request_of(&endpoint))];
                        parts.host.commands.execute(OPEN_REQUEST.into(), args)
                    }
                    None => Ok(()),
                },
                _ => Err(unexpected(&command, "the plugin has no such command")),
            }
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
            _ => Err(unexpected(&list, "the plugin has no such list")),
        };
        Box::pin(std::future::ready(items))
    }
}

impl DocumentHandler for Handler {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match event {
            DocumentEvent::Changed(change) => {
                self.parts.heard(|index| index.changed(&change.path));
            }
            // What was not saved is gone.
            DocumentEvent::Closed(path) => self.parts.heard(|index| index.changed(&path)),
            DocumentEvent::Lost => self.parts.heard(Index::all_changed),
            _ => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl ProjectHandler for Handler {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match event {
            ProjectEvent::FilesChanged(files) => self.parts.heard(|index| {
                for file in &files {
                    index.changed(&file.path);
                }
            }),
            ProjectEvent::Rescan(_) => self.parts.heard(Index::all_changed),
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
        if window != WINDOW {
            let refused = unexpected(&window, "the plugin has no such window");
            return Box::pin(std::future::ready(Err(refused)));
        }
        if parent.is_none() {
            self.parts.lock().asked();
            self.parts.look();
        }
        let nodes = self.parts.lock().nodes(parent.as_deref());
        Box::pin(std::future::ready(Ok(nodes)))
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

    /// Enter and a double click go to the code of the route.
    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let place = match event {
            ToolWindowEvent::Activated(id) => self.parts.lock().place_of(&id),
            _ => None,
        };
        let commands = &self.parts.host.commands;
        let done = place.map_or(Ok(()), |place| {
            commands.execute(OPEN_FILE.into(), open_arguments(&place))
        });
        Box::pin(std::future::ready(done))
    }
}

fn not_a_tree(window: &str) -> ApiError {
    unexpected(window, "the window is a tree")
}

fn unexpected(what: &str, message: &str) -> ApiError {
    ApiError {
        code: "endpoints.unexpected-call".into(),
        place: what.into(),
        message: message.into(),
        expected: "a command, a list or a window of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}
