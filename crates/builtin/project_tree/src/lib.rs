//! Built-in plugin: the project tree.
//!
//! Of our crates it depends only on `webcyclone-plugin-api` (AR-3): the tool window is the same
//! declarative tree a third-party plugin gets, the files come from the service `project`, and what changes
//! on the disk comes as events of the project (ED-5).

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

mod menu;
mod nesting;
mod new;
mod order;

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    document_handler::DocumentHandler,
    documents::DocumentEvent,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    keymap::{KeyBinding, Platform},
    listeners::{DocumentListener, ProjectListener},
    manifest::{Contribution, Manifest, StringResource},
    menus::{Menu, MenuItem, TitleItem},
    notifications::Notification,
    project::{ChangeKind, DirectoryEntry, EntryKind, ProjectEvent},
    project_handler::ProjectHandler,
    settings::Setting,
    settings_handler::SettingsHandler,
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        ContentKind, Dock, ListItem, ToolWindow, ToolWindowEvent, TreeNode, WindowAction,
    },
    values::{Value, ValueKind},
};

use nesting::{DEFAULT_RULES, NESTING, Nested, RULES, Rules};

const TOGGLE: &str = "project-tree.toggle";
const WINDOW: &str = "project-tree.project";
/// New File or Directory… (UI-13): asks for the name, in the selected directory or the one of the selected file, else in
/// the root.
const NEW: &str = "project-tree.new";
/// The list of the kinds of files over the selected row: a command of the core (U9, docs/decisions/0189).
const NEW_IN_PROJECT: &str = "editor.new-in-project";
/// Select Opened File (UI-13): the file of the editor that has the focus, or had it last, selected in the tree with
/// the directories above it expanded.
const SELECT_OPENED_FILE: &str = "project-tree.select-opened-file";
/// Selects a file or a directory of the project by its path, with the focus in the tree: what a directory that Search
/// Everywhere found does (NV-63, N34).
const SELECT_PATH: &str = "project-tree.select-path";
const PATH: &str = "path";
const NO_OPENED_FILE: &str = "project-tree.no-opened-file";
const OUTSIDE: &str = "project-tree.outside";

/// Commands of the core.
const OPEN_FILE: &str = "editor.open-file";
/// Shows a file in the tab of the preview (ED-07, docs/decisions/0176), when the setting of the person says so.
const PREVIEW_FILE: &str = "editor.preview-file";
const PREVIEW: &str = "editor.tabs-preview";
const TOGGLE_PREVIEW: &str = "editor.toggle-tabs-preview";
/// What a person chooses in the menu "⋮" (U7, docs/decisions/0189): the commands of the core that turn the settings, the
/// settings, and the texts of the ones that are of this plugin. The core looks at the ones of a press on a row.
const FOLDERS_FIRST: &str = "project-tree.folders-first";
const SORT_BY_TYPE: &str = "project-tree.sort-by-type";
const EXCLUDED: &str = "project-tree.excluded-files";
const FOLLOW_EDITOR: &str = "project-tree.follow-editor";
/// Opens the settings at the rules of [`nesting`]: a command of the core.
const FILE_NESTING: &str = "editor.file-nesting";
const OPTIONS: [(i32, &str, &str); 8] = [
    (10, "editor.toggle-tree-folders-first", FOLDERS_FIRST),
    (10, "editor.toggle-tree-sort-by-type", SORT_BY_TYPE),
    (15, "editor.toggle-tree-excluded", EXCLUDED),
    (20, "editor.toggle-tree-guides", "editor.tree-guides"),
    (20, "editor.toggle-tree-compact", "editor.tree-compact"),
    (
        30,
        "editor.toggle-tree-files-on-click",
        "project-tree.open-files-on-click",
    ),
    (
        30,
        "editor.toggle-tree-directories-on-click",
        "project-tree.open-directories-on-click",
    ),
    (40, "editor.toggle-tree-follows-editor", FOLLOW_EDITOR),
];
const SETTINGS: [(&str, bool, &str); 7] = [
    (FOLDERS_FIRST, true, "settings.folders-first"),
    (SORT_BY_TYPE, false, "settings.sort-by-type"),
    (EXCLUDED, true, "settings.excluded-files"),
    (
        "project-tree.open-files-on-click",
        false,
        "settings.open-files-on-click",
    ),
    (
        "project-tree.open-directories-on-click",
        false,
        "settings.open-directories-on-click",
    ),
    (FOLLOW_EDITOR, false, "settings.follow-editor"),
    (NESTING, true, "settings.file-nesting"),
];
/// Of a tree in the tool window with the focus: the buttons give it the focus first.
const EXPAND_SELECTED: &str = "ui.expand-selected";
const COLLAPSE_ALL: &str = "ui.collapse-all";

/// The node of the root of the project: its id and its path are the empty path of the root (`documents`).
const ROOT: &str = "";

/// What the tree does not show, the search does not find and the way to a file does not list (L14, UI-170,
/// docs/decisions/0143, 0207): names of files and directories, wherever they are.
pub const IGNORED: &str = "project-tree.ignored";
/// The directories where version control keeps its own data, and `.DS_Store`, which only the Finder writes, as the
/// reference does not show them.
const USUALLY_IGNORED: [&str; 4] = [".git", ".hg", ".svn", ".DS_Store"];

/// The patterns of [`IGNORED`].
struct Ignored(Vec<String>);

impl Ignored {
    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|pattern| fits(pattern.trim(), name))
    }

    /// Whether a path of the project is ignored or in a directory that is.
    fn has_in(&self, path: &str) -> bool {
        path.split('/').any(|name| self.has(name))
    }
}

/// Whether a name is of a pattern: `*` is any letters.
fn fits(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((start, rest)) => name.strip_prefix(start).is_some_and(|left| {
            let mut ends = left.char_indices().map(|(at, _)| at).chain([left.len()]);
            ends.any(|at| fits(rest, &left[at..]))
        }),
    }
}

/// Arguments: the selected node of the context, what the person typed, the directory to make it in.
const ELEMENT: &str = "element";
/// The parameter that gets all the selected rows when there are several (U10, docs/decisions/0189).
const ELEMENTS: &str = "elements";
const TEXT: &str = "text";
const DIRECTORY: &str = "directory";

pub fn plugin(host: Host) -> Plugin {
    let tree = Arc::new(ProjectTree {
        host,
        not_files: Mutex::default(),
        nested: Mutex::default(),
        revealing: Mutex::default(),
        copied: Mutex::default(),
        renaming: Mutex::default(),
        unnamed: Mutex::default(),
        editor: Mutex::default(),
    });
    Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(tree.clone()),
            document_handler: Some(tree.clone()),
            settings_handler: Some(tree.clone()),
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
        author: None,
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
            // UI-13; the plus and the target of the reference (UI-18, contract 0.4.2).
            actions: vec![
                WindowAction {
                    command: NEW_IN_PROJECT.into(),
                    icon: Icon::Action(ActionIcon::Add),
                },
                WindowAction {
                    command: SELECT_OPENED_FILE.into(),
                    icon: Icon::Action(ActionIcon::Locate),
                },
                WindowAction {
                    command: EXPAND_SELECTED.into(),
                    icon: Icon::Action(ActionIcon::ExpandAll),
                },
                WindowAction {
                    command: COLLAPSE_ALL.into(),
                    icon: Icon::Action(ActionIcon::CollapseAll),
                },
            ],
        }
        .into(),
        // The menu "⋮" of the title: Behavior | Enable Preview Tab of the reference (docs/decisions/0194).
        MenuItem {
            command: TOGGLE_PREVIEW.into(),
            menu: Menu::ToolWindowTitle(TitleItem {
                window: WINDOW.into(),
                setting: Some(PREVIEW.into()),
                value: None,
            }),
            group: 30,
            order: 0,
        }
        .into(),
        Command {
            id: TOGGLE.into(),
            title_key: "commands.toggle".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
        Command {
            id: SELECT_OPENED_FILE.into(),
            title_key: "commands.select_opened_file".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
        // The required parameter keeps it out of Find Action.
        Command {
            id: SELECT_PATH.into(),
            title_key: "commands.select_path".into(),
            condition: None,
            parameters: vec![parameter(PATH, true)],
        }
        .into(),
        Notification {
            id: NO_OPENED_FILE.into(),
            severity: Severity::Information,
            text_key: "notifications.no-opened-file".into(),
            actions: Vec::new(),
        }
        .into(),
        Notification {
            id: OUTSIDE.into(),
            severity: Severity::Information,
            text_key: "notifications.outside".into(),
            actions: Vec::new(),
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
        // Which file is in front (U7).
        DocumentListener {
            languages: Vec::new(),
            selections: true,
        }
        .into(),
    ]
    .into_iter()
    .chain(options())
    // New ▸ and what it asks (U9).
    .chain(new::contributions())
    // The menu of the right button and the keys of its items (UI-23).
    .chain(menu::contributions())
    .collect()
}

/// The items of the menu "⋮" and their settings (U7).
fn options() -> impl Iterator<Item = Contribution> {
    let items = (1..)
        .zip(OPTIONS)
        .map(|(order, (group, command, setting))| {
            MenuItem {
                command: command.into(),
                menu: Menu::ToolWindowTitle(TitleItem {
                    window: WINDOW.into(),
                    setting: Some(setting.into()),
                    value: None,
                }),
                group,
                order,
            }
            .into()
        });
    let settings = SETTINGS.map(|(key, is_on, description_key)| {
        Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(is_on),
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    });
    let rules = Setting {
        key: RULES.into(),
        kind: ValueKind::Texts,
        default: Value::Texts(DEFAULT_RULES.map(str::to_owned).to_vec()),
        description_key: "settings.nesting-rules".into(),
        choices: Vec::new(),
        program: false,
    };
    let ignored = Setting {
        key: IGNORED.into(),
        kind: ValueKind::Texts,
        default: Value::Texts(USUALLY_IGNORED.map(str::to_owned).to_vec()),
        description_key: "settings.ignored".into(),
        choices: Vec::new(),
        program: false,
    };
    let nesting = MenuItem {
        command: FILE_NESTING.into(),
        menu: Menu::ToolWindowTitle(TitleItem {
            window: WINDOW.into(),
            setting: None,
            value: None,
        }),
        group: 50,
        order: 1,
    };
    items
        .chain(settings)
        .chain([rules.into(), ignored.into(), nesting.into()])
}

fn parameter(name: &str, required: bool) -> Parameter {
    Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    }
}

struct ProjectTree {
    host: Host,
    /// What cannot be opened in an editor, by the directory it is in: an event names only the node.
    /// Directories are fewer than files, so this is the shorter of the two lists.
    not_files: Mutex<BTreeMap<String, BTreeSet<String>>>,
    /// The files that stand under others, by the directory they are in (U31).
    nested: Mutex<BTreeMap<String, Nested>>,
    /// The node that Select Opened File or a new file selects, and the directories above it: shown expanded as they
    /// come, until the core asks for the directory of the node.
    revealing: Mutex<Option<Revealing>>,
    /// What Cut or Copy took, until Paste moves what was cut (UI-23).
    copied: Mutex<Option<menu::Copied>>,
    /// The row that Rename… or Move… was asked about last: it is selected under its new path.
    renaming: Mutex<Option<String>>,
    /// What Paste of several could not put under its own name yet: the person is asked about one after another (U10).
    unnamed: Mutex<Vec<String>>,
    /// The file of the editor in front, for the tree that follows it (U7).
    editor: Mutex<Followed>,
}

/// Which file is in front of the editors, and which ones the person opened from the tree.
#[derive(Default)]
struct Followed {
    /// A path of the project or an absolute one.
    front: Option<String>,
    /// The files the tree opens or shows now, in their order: when they come to the front, the person may be at another row
    /// already, and the tree does not take them back.
    opened_here: Vec<String>,
}

impl Followed {
    /// The person chose a file in the tree.
    fn opens(&mut self, path: &str) {
        if self.front.as_deref() != Some(path) {
            self.opened_here.push(path.to_owned());
        }
    }

    /// Another file is in front: whether the tree has to go to it.
    fn came(&mut self, path: &str) -> bool {
        if self.front.as_deref() == Some(path) {
            return false;
        }
        self.front = Some(path.to_owned());
        let here = self.opened_here.iter().position(|opened| opened == path);
        if let Some(at) = here {
            // The ones before it were passed by.
            self.opened_here.drain(..=at);
        }
        here.is_none()
    }
}

struct Revealing {
    node: String,
    above: BTreeSet<String>,
    /// The file that the node stands under, once its directory is read (U31).
    holder: Option<String>,
}

impl ProjectTree {
    /// The top of the tree (UI-13): the node of the project, with its name and where it is, expanded until the person
    /// collapses it.
    async fn root(&self) -> TreeNode {
        let path = self.host.project.root().await;
        let name = path.rsplit(['/', '\\']).find(|name| !name.is_empty());
        let name = name.unwrap_or(&path).to_owned();
        TreeNode {
            detail: Some(shown_path(&path, std::env::var("HOME").ok().as_deref())),
            icon: Some(Icon::Directory),
            expandable: true,
            expanded: true,
            path: Some(ROOT.into()),
            ..TreeNode::new(ROOT, name)
        }
    }

    async fn children(&self, directory: String) -> Result<Vec<TreeNode>, ApiError> {
        let mut entries = self.host.project.read_directory(directory.clone()).await?;
        let ignored = self.ignored();
        entries.retain(|entry| !ignored.has(&entry.name));
        let mut nested = match self.is_on(NESTING) {
            true => self.rules().nest(&mut entries),
            false => Nested::new(),
        };
        let order = self.order();
        order.sort(&mut entries);
        nested.values_mut().for_each(|files| order.sort(files));

        let not_files = entries.iter().filter(|entry| entry.kind != EntryKind::File);
        let not_files = not_files.map(|entry| entry.name.clone()).collect();
        let above = self.on_the_way(&directory, |node| {
            let mut files = nested.iter();
            let holder = files.find(|(_, files)| files.iter().any(|file| file.name == node));
            holder.map(|(name, _)| join(&directory, name))
        })?;
        let nodes = entries
            .into_iter()
            .map(|entry| {
                let has_files = nested.contains_key(&entry.name);
                (has_files, node(&directory, entry))
            })
            .map(|(has_files, node)| TreeNode {
                expandable: node.expandable || has_files,
                expanded: above.contains(&node.id),
                ..node
            })
            .collect();
        let previous = self.not_files().insert(directory.clone(), not_files);
        drop(previous); // may be big: not under the lock
        let previous = self.nested().insert(directory.clone(), nested.clone());
        // The core asks by itself for the files under a file only when it did not have them.
        let changed = nested.iter().filter(|(name, files)| {
            let is_changed = |before: &Nested| before.get(*name) != Some(*files);
            above.contains(&join(&directory, name)) || previous.as_ref().is_some_and(is_changed)
        });
        for (name, _) in changed {
            let file = Some(join(&directory, name));
            self.host.tool_windows.refresh(WINDOW.into(), file)?;
        }
        Ok(nodes)
    }

    /// The files under a file (U31); `None`: the node is no file.
    fn files_under(&self, file: &str) -> Result<Option<Vec<TreeNode>>, ApiError> {
        let (directory, name) = file.rsplit_once('/').unwrap_or((ROOT, file));
        let nested = self.nested();
        let files = nested.get(directory).and_then(|files| files.get(name));
        let files = files.cloned();
        drop(nested);
        let Some(files) = files else {
            // Nothing is under it any more, and the core has not heard of it yet.
            let not_files = self.not_files();
            let siblings = not_files.get(directory);
            let is_file = siblings.is_some_and(|siblings| !siblings.contains(name));
            return Ok((file != ROOT && is_file).then(Vec::new));
        };
        self.on_the_way(file, |_| None)?;
        let nodes = files.into_iter().map(|entry| node(directory, entry));
        Ok(Some(nodes.collect()))
    }

    /// The nodes above the one to select, when one is: they are expanded. `level` is the node whose children the core asks
    /// for; `holder` says which of them a file of it stands under. Each level on the way selects the node again: the core
    /// expands what it knows above it, also what the person collapsed. In the level of the node it is the last time.
    fn on_the_way(
        &self,
        level: &str,
        holder: impl FnOnce(&str) -> Option<String>,
    ) -> Result<BTreeSet<String>, ApiError> {
        let mut revealing = self.revealing();
        let Some(way) = revealing.as_mut() else {
            return Ok(BTreeSet::new());
        };
        let is_on_it = level == ROOT || way.above.contains(level);
        if parent(&way.node) == level {
            let name = way.node.rsplit('/').next().unwrap_or_default();
            way.holder = holder(name);
            way.above.extend(way.holder.clone());
        }
        let (node, above) = (way.node.clone(), way.above.clone());
        let is_last = match &way.holder {
            Some(holder) => holder == level,
            None => parent(&way.node) == level,
        };
        if is_last {
            *revealing = None;
        }
        drop(revealing);
        if is_on_it {
            self.host.tool_windows.select(WINDOW.into(), node)?;
        }
        Ok(above)
    }

    fn order(&self) -> order::Order {
        order::Order {
            folders_first: self.is_on(FOLDERS_FIRST),
            by_type: self.is_on(SORT_BY_TYPE),
        }
    }

    fn rules(&self) -> Rules {
        match self.host.settings.get(RULES.into()) {
            Ok(Value::Texts(lines)) => Rules::read(&lines),
            _ => Rules::default(),
        }
    }

    fn ignored(&self) -> Ignored {
        match self.host.settings.get(IGNORED.into()) {
            Ok(Value::Texts(names)) => Ignored(names),
            _ => Ignored(Vec::new()),
        }
    }

    /// Whether a setting that is on or off is on.
    fn is_on(&self, setting: &str) -> bool {
        let value = self.host.settings.get(setting.into());
        matches!(value, Ok(Value::Boolean(true)))
    }

    /// Whether the person wants to see the file they choose at once, in the tab of the preview.
    fn shows_previews(&self) -> bool {
        self.is_on(PREVIEW)
    }

    /// Always Select Opened File (U7): the tree goes to the file that came to the front, whether it is shown or not. A file
    /// outside of the project is not in the tree.
    fn follow(&self, path: &str) -> Result<(), ApiError> {
        let is_new = self.editor().came(path);
        match is_new && self.is_on(FOLLOW_EDITOR) && !path.starts_with('/') {
            true => self.reveal(path),
            false => Ok(()),
        }
    }

    /// Whether the node may be opened. A node that is gone since it was shown may: the editor says
    /// what is wrong with it.
    fn is_file(&self, id: &str) -> bool {
        if id == ROOT {
            return false;
        }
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

    fn nested(&self) -> MutexGuard<'_, BTreeMap<String, Nested>> {
        self.nested.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn copied(&self) -> MutexGuard<'_, Option<menu::Copied>> {
        self.copied.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn renaming(&self) -> MutexGuard<'_, Option<String>> {
        self.renaming.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn unnamed(&self) -> MutexGuard<'_, Vec<String>> {
        self.unnamed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn editor(&self) -> MutexGuard<'_, Followed> {
        self.editor.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn revealing(&self) -> MutexGuard<'_, Option<Revealing>> {
        self.revealing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The person selected a row: the tree does not go on to what was made or moved before, which comes a moment later. The
    /// row that a command was about may be told of after the command: the one of Rename… and Move…, the directory of New….
    fn stays_at(&self, path: &str) {
        let mut renaming = self.renaming();
        renaming.take_if(|row| row != path);
        drop(renaming);
        let mut revealing = self.revealing();
        revealing.take_if(|way| way.node != path && !way.above.contains(path));
    }

    /// Select Opened File: the file of the editor in front, the directories above it expanded, the window shown.
    fn select_opened_file(&self) -> Result<(), ApiError> {
        // Nothing to select: said, not an error of the command.
        let Some(active) = self.host.documents.active() else {
            return self
                .host
                .notifications
                .show(NO_OPENED_FILE.into(), Vec::new());
        };
        // A file outside of the project is not in the tree.
        if active.path.starts_with('/') {
            return self.host.notifications.show(OUTSIDE.into(), Vec::new());
        }
        self.host.tool_windows.show(WINDOW.into(), false)?;
        self.reveal(&active.path)
    }

    fn select_path(&self, args: &[Argument]) -> Result<(), ApiError> {
        let path = text(args, PATH).unwrap_or_default();
        // A file outside of the project is not in the tree.
        if path.starts_with('/') {
            return self.host.notifications.show(OUTSIDE.into(), Vec::new());
        }
        self.host.tool_windows.show(WINDOW.into(), true)?;
        self.reveal(&path)
    }

    /// Selects a node of the tree with the directories above it expanded, also ones the core has not got: the tree says
    /// they are expanded when it gives them, and selects the node again with each level on the way. The core takes
    /// the last selection of a moment, so the first one is of the directory at the top on the way: the core knows it and
    /// expands the root for it, also when the person collapsed the root.
    fn reveal(&self, path: &str) -> Result<(), ApiError> {
        let mut above = Vec::new();
        let mut directory = parent(path);
        while directory != ROOT {
            above.push(directory.clone());
            directory = parent(&directory);
        }
        above.reverse();
        let first = above.first().cloned().unwrap_or_else(|| path.to_owned());
        *self.revealing() = Some(Revealing {
            node: path.to_owned(),
            above: above.iter().cloned().collect(),
            holder: None,
        });
        self.host.tool_windows.select(WINDOW.into(), first)?;
        // The levels the core has are asked again, to say that they are expanded.
        for directory in std::iter::once(ROOT.to_owned()).chain(above) {
            self.host
                .tool_windows
                .refresh(WINDOW.into(), Some(directory))?;
        }
        Ok(())
    }
}

/// The directory a file is in: the parent node; the root for a file at the top.
fn parent(path: &str) -> String {
    path.rsplit_once('/')
        .map_or(ROOT, |(directory, _)| directory)
        .to_owned()
}

/// A path of the project from a directory and a name.
fn join(directory: &str, name: &str) -> String {
    match directory {
        ROOT => name.to_owned(),
        directory => format!("{directory}/{name}"),
    }
}

/// The text of an argument.
fn text(args: &[Argument], name: &str) -> Option<String> {
    args.iter().find_map(|argument| match &argument.value {
        Value::Text(text) if argument.name == name => Some(text.clone()),
        _ => None,
    })
}

/// The rows that a command is for (U10): all the selected ones when there are several, else the one of [`ELEMENT`]. The root
/// of the project is not among them, and what is in a directory that is one of them goes with it.
fn rows_of(args: &[Argument]) -> Vec<String> {
    let several = args.iter().find_map(|argument| match &argument.value {
        Value::Texts(rows) if argument.name == ELEMENTS => Some(rows.clone()),
        _ => None,
    });
    let mut rows = several.unwrap_or_else(|| text(args, ELEMENT).into_iter().collect());
    rows.retain(|row| row != ROOT);
    let all = rows.clone();
    let is_above = |above: &String, row: &str| {
        row.strip_prefix(above.as_str())
            .is_some_and(|rest| rest.starts_with('/'))
    };
    rows.retain(|row| !all.iter().any(|above| is_above(above, row)));
    rows
}

/// Where the project is, with `~` for the home of the person.
fn shown_path(path: &str, home: Option<&str>) -> String {
    let home = home
        .map(|home| home.trim_end_matches('/'))
        .filter(|home| !home.is_empty());
    match home.and_then(|home| path.strip_prefix(home)) {
        Some("") => "~".to_owned(),
        Some(rest) if rest.starts_with('/') => format!("~{rest}"),
        _ => path.to_owned(),
    }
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
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE => self.host.tool_windows.toggle(WINDOW.into()),
                new::CREATE => self.create(args).await,
                SELECT_OPENED_FILE => self.select_opened_file(),
                SELECT_PATH => self.select_path(&args),
                _ => {
                    if let Some(done) = self.new_of(&command, &args).await {
                        return done;
                    }
                    let done = self.run_menu_command(&command, args).await;
                    done.unwrap_or_else(|| Err(unexpected("command", &command)))
                }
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
        Box::pin(async move {
            match parent {
                // A project that cannot be read is told by the whole tree, not under its root.
                None => {
                    self.host.project.read_directory(ROOT.into()).await?;
                    Ok(vec![self.root().await])
                }
                Some(node) => match self.files_under(&node)? {
                    Some(files) => Ok(files),
                    None => self.children(node).await,
                },
            }
        })
    }

    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if let ToolWindowEvent::Selected(path) = &event {
                self.stays_at(path);
            }
            match event {
                ToolWindowEvent::Activated(path) if self.is_file(&path) => {
                    self.editor().opens(&path);
                    let args = vec![Argument::new("path", path)];
                    self.host.commands.execute(OPEN_FILE.into(), args)
                }
                ToolWindowEvent::Selected(path) if self.shows_previews() && self.is_file(&path) => {
                    self.editor().opens(&path);
                    let args = vec![Argument::new("path", path)];
                    self.host.commands.execute(PREVIEW_FILE.into(), args)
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
            let renamed = match &event {
                ProjectEvent::FilesChanged(files) => self.renamed(files),
                _ => None,
            };
            let ignored = self.ignored();
            let directories: BTreeSet<Option<String>> = match event {
                ProjectEvent::FilesChanged(files) => files
                    .into_iter()
                    .filter(|file| file.kind != ChangeKind::Changed && !ignored.has_in(&file.path))
                    .map(|file| Some(parent(&file.path)))
                    .collect(),
                ProjectEvent::Rescan(places) if places.is_empty() => BTreeSet::from([None]),
                // A place may itself have come or gone.
                ProjectEvent::Rescan(places) => places
                    .iter()
                    .flat_map(|place| [Some(place.clone()), Some(parent(place))])
                    .collect(),
                ProjectEvent::TrustChanged(_) | ProjectEvent::ProgramEnded(_) => BTreeSet::new(),
            };
            if directories.contains(&None) {
                return self.host.tool_windows.refresh(WINDOW.into(), None);
            }
            for directory in directories {
                self.host.tool_windows.refresh(WINDOW.into(), directory)?;
            }
            renamed.map_or(Ok(()), |path| self.reveal(&path))
        })
    }
}

impl DocumentHandler for ProjectTree {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                DocumentEvent::SelectionChanged(active) => self.follow(&active.path),
                _ => Ok(()),
            }
        })
    }
}

impl SettingsHandler for ProjectTree {
    /// The order of the rows is another one, or the tree follows the editor from now on.
    fn changed(&self, key: String, value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match key.as_str() {
                FOLDERS_FIRST | SORT_BY_TYPE | NESTING | RULES | IGNORED => {
                    self.host.tool_windows.refresh(WINDOW.into(), None)
                }
                FOLLOW_EDITOR if value == Value::Boolean(true) => {
                    let active = self.host.documents.active();
                    let active = active.filter(|active| !active.path.starts_with('/'));
                    active.map_or(Ok(()), |active| self.reveal(&active.path))
                }
                _ => Ok(()),
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-13: where the project is, with `~` for the home of the person.
    #[test]
    fn ui13_the_path_of_the_root_has_a_tilde_for_the_home() {
        let home = Some("/Users/ann");
        assert_eq!(shown_path("/Users/ann/work/shop", home), "~/work/shop");
        assert_eq!(shown_path("/Users/ann", Some("/Users/ann/")), "~");
        assert_eq!(shown_path("/Users/anna/shop", home), "/Users/anna/shop");
        assert_eq!(shown_path("/work/shop", home), "/work/shop");
        assert_eq!(shown_path("/work/shop", None), "/work/shop");
        assert_eq!(shown_path("/work/shop", Some("")), "/work/shop");
    }

    /// U7: the tree goes to a file that came to the front, and not to one that was opened from it: the person may be at
    /// another row by then.
    #[test]
    fn u7_the_tree_follows_what_was_not_opened_from_it() {
        let mut editor = Followed::default();
        assert!(editor.came("a.ts"));
        assert!(!editor.came("a.ts"), "the caret moved");
        editor.opens("a.ts");
        assert!(editor.opened_here.is_empty(), "it is in front already");
        // The arrows went over three files, and the editor showed the second and the last one.
        for path in ["b.ts", "c.ts", "d.ts"] {
            editor.opens(path);
        }
        assert!(!editor.came("c.ts"));
        assert!(!editor.came("d.ts"));
        assert!(editor.opened_here.is_empty());
        assert!(editor.came("b.ts"), "from a tab");
        assert!(editor.came("c.ts"));
    }

    /// U10: a command is for all the selected rows; the root is not a file, and what is in a selected directory goes with it.
    #[test]
    fn u10_a_command_is_for_all_the_selected_rows() {
        let one = Argument::new(ELEMENT, "b.ts");
        let several = |rows: &[&str]| {
            let rows: Vec<String> = rows.iter().map(ToString::to_string).collect();
            rows_of(&[one.clone(), Argument::new(ELEMENTS, rows)])
        };
        assert_eq!(rows_of(std::slice::from_ref(&one)), ["b.ts"]);
        assert_eq!(rows_of(&[]), Vec::<String>::new());
        assert_eq!(
            rows_of(&[Argument::new(ELEMENT, ROOT)]),
            Vec::<String>::new()
        );
        assert_eq!(several(&["a.ts", "b.ts"]), ["a.ts", "b.ts"]);
        assert_eq!(several(&[ROOT, "b.ts"]), ["b.ts"]);
        assert_eq!(
            several(&["src", "src/a.ts", "src/deep", "src2/a.ts"]),
            ["src", "src2/a.ts"]
        );
    }

    #[test]
    fn ui13_a_path_is_a_directory_and_a_name() {
        assert_eq!(parent("src/a/b.ts"), "src/a");
        assert_eq!(parent("b.ts"), ROOT);
        assert_eq!(join(ROOT, "b.ts"), "b.ts");
        assert_eq!(join("src", "a/b.ts"), "src/a/b.ts");
    }
}
