//! Built-in plugin: the project tree.
//!
//! Of our crates it depends only on `webcyclone-plugin-api` (AR-3): the tool window is the same
//! declarative tree a third-party plugin gets, the files come from the service `project`, and what changes
//! on the disk comes as events of the project (ED-5).

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    keymap::{KeyBinding, Platform},
    listeners::ProjectListener,
    manifest::{Contribution, Manifest, StringResource},
    project::{ChangeKind, DirectoryEntry, EntryKind, ProjectEvent},
    project_handler::ProjectHandler,
    tool_window_handler::ToolWindowHandler,
    tool_windows::{ContentKind, Dock, ListItem, ToolWindow, ToolWindowEvent, TreeNode},
};

const TOGGLE: &str = "project-tree.toggle";
const WINDOW: &str = "project-tree.project";

/// A command of the core.
const OPEN_FILE: &str = "editor.open-file";

pub fn plugin(host: Host) -> Plugin {
    let tree = Arc::new(ProjectTree {
        host,
        not_files: Mutex::default(),
    });
    Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(tree.clone()),
            tool_window_handler: Some(tree.clone()),
            project_handler: Some(tree),
            ..Handlers::default()
        },
    }
}

fn manifest() -> Manifest {
    Manifest {
        id: "project-tree".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: "0.4.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../locales/en.toml").into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

fn contributions() -> Vec<Contribution> {
    vec![
        ToolWindow {
            id: WINDOW.into(),
            title_key: "tool_windows.project".into(),
            location: Dock::Left,
            icon: Some(Icon::Action(ActionIcon::Project)),
            toggle_command: TOGGLE.into(),
            content: ContentKind::Tree,
            open_at_start: true,
            actions: Vec::new(),
        }
        .into(),
        Command {
            id: TOGGLE.into(),
            title_key: "commands.toggle".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
        KeyBinding {
            command: TOGGLE.into(),
            keys: "cmd-1".into(),
            platforms: vec![Platform::Macos],
            context: None,
        }
        .into(),
        KeyBinding {
            command: TOGGLE.into(),
            keys: "alt-1".into(),
            platforms: vec![Platform::Windows, Platform::Linux],
            context: None,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
    ]
}

struct ProjectTree {
    host: Host,
    /// What cannot be opened in an editor, by the directory it is in: an event names only the node.
    /// Directories are fewer than files, so this is the shorter of the two lists.
    not_files: Mutex<BTreeMap<String, BTreeSet<String>>>,
}

impl ProjectTree {
    async fn children(&self, directory: String) -> Result<Vec<TreeNode>, ApiError> {
        let mut entries = self.host.project.read_directory(directory.clone()).await?;
        entries.sort_by_cached_key(|entry| {
            let is_directory = entry.kind == EntryKind::Directory;
            // The exact name orders names that differ only in case.
            (!is_directory, entry.name.to_lowercase(), entry.name.clone())
        });

        let not_files = entries.iter().filter(|entry| entry.kind != EntryKind::File);
        let not_files = not_files.map(|entry| entry.name.clone()).collect();
        let nodes = entries
            .into_iter()
            .map(|entry| node(&directory, entry))
            .collect();
        let previous = self.not_files().insert(directory, not_files);
        drop(previous); // may be big: not under the lock
        Ok(nodes)
    }

    /// Whether the node may be opened. A node that is gone since it was shown may: the editor says
    /// what is wrong with it.
    fn is_file(&self, id: &str) -> bool {
        let (directory, name) = id.rsplit_once('/').unwrap_or(("", id));
        let not_files = self.not_files();
        let siblings = not_files.get(directory);
        !siblings.is_some_and(|siblings| siblings.contains(name))
    }

    fn not_files(&self) -> MutexGuard<'_, BTreeMap<String, BTreeSet<String>>> {
        self.not_files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// The directory a file is in: the parent node, `None` for the root.
fn parent(path: &str) -> Option<String> {
    path.rsplit_once('/')
        .map(|(directory, _)| directory.to_owned())
}

/// The id of a node is its path in the project.
fn node(directory: &str, entry: DirectoryEntry) -> TreeNode {
    let id = match directory {
        "" => entry.name.clone(),
        directory => format!("{directory}/{}", entry.name),
    };
    let is_directory = entry.kind == EntryKind::Directory;
    // What the core draws for the type of the file (UI-5).
    let icon = match is_directory {
        true => Icon::Directory,
        false => Icon::File(entry.name.clone()),
    };
    TreeNode {
        expandable: is_directory,
        icon: Some(icon),
        // The core shows the status of the file in the version control system (GIT-1).
        path: Some(id.clone()),
        ..TreeNode::new(id, entry.name)
    }
}

impl CommandHandler for ProjectTree {
    fn run(&self, command: String, _args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE => self.host.tool_windows.toggle(WINDOW.into()),
                _ => Err(unexpected("command", &command)),
            }
        })
    }
}

impl ToolWindowHandler for ProjectTree {
    fn tree_children(
        &self,
        _window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(self.children(parent.unwrap_or_default()))
    }

    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ToolWindowEvent::Activated(path) if self.is_file(&path) => {
                    let args = vec![Argument::new("path", path)];
                    self.host.commands.execute(OPEN_FILE.into(), args)
                }
                _ => Ok(()),
            }
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<webcyclone_plugin_api::tool_windows::TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<webcyclone_plugin_api::tool_windows::TablePage, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }

    fn form(
        &self,
        window: String,
    ) -> BoxFuture<'_, Result<webcyclone_plugin_api::tool_windows::FormContent, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }
}

impl ProjectHandler for ProjectTree {
    /// The directories whose entries came or went are read again; the others are not shown or did not
    /// change.
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let directories: BTreeSet<Option<String>> = match event {
                ProjectEvent::FilesChanged(files) => files
                    .into_iter()
                    .filter(|file| file.kind != ChangeKind::Changed)
                    .map(|file| parent(&file.path))
                    .collect(),
                ProjectEvent::Rescan(places) if places.is_empty() => BTreeSet::from([None]),
                // A place may itself have come or gone.
                ProjectEvent::Rescan(places) => places
                    .iter()
                    .flat_map(|place| [Some(place.clone()), parent(place)])
                    .collect(),
                ProjectEvent::TrustChanged(_) => BTreeSet::new(),
            };
            if directories.contains(&None) {
                return self.host.tool_windows.refresh(WINDOW.into(), None);
            }
            for directory in directories {
                self.host.tool_windows.refresh(WINDOW.into(), directory)?;
            }
            Ok(())
        })
    }
}

/// The core calls only what the manifest contributes, so this is a defect of the plugin.
fn unexpected(what: &str, id: &str) -> ApiError {
    ApiError {
        code: "project-tree.unexpected-call".into(),
        place: format!("plugin project-tree, {what} {id}"),
        message: "the plugin has nothing for this call".into(),
        expected: "a call for a contribution of the manifest".into(),
        fix: "make the manifest and the handlers of the plugin agree".into(),
        source: None,
    }
}
