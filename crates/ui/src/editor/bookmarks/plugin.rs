//! The plugin `bookmarks` (N39, docs/decisions/0185): its commands, the tool window Bookmarks — a tree of the lists —, the
//! popup of all the bookmarks and the fields it asks with. What changes the bookmarks is done by the window on its main
//! thread ([`super::run`]), where the caret is known; the handler gives the core what is shown.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rust_i18n::t;
use webcyclone_core::api::{
    BoxFuture, Handlers, Host, Plugin, VERSION,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    dialogs::{Confirmation, TextPrompt},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    keymap::{KeyBinding, Platform},
    languages::Location,
    manifest::{Contribution, Manifest, StringResource},
    menus::{Menu, MenuItem},
    pick_list_handler::PickListHandler,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    settings::Setting,
    text::{Position, Range},
    texts::Label,
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
        ToolWindowEvent, TreeNode, WindowAction,
    },
    values::{Value, ValueKind},
};
use webcyclone_view_api::MainThreadCommands;

use super::{
    branches::BY_BRANCH,
    model::{Bookmark, Bookmarks, List, Of},
};
use crate::{
    editor::{
        language::windows::open_arguments,
        plugin::{OPEN_FILE, PATH},
    },
    key_contexts,
};

pub const PLUGIN: &str = "bookmarks";
/// The tool window.
pub const WINDOW: &str = "bookmarks.window";
pub const TOGGLE_WINDOW: &str = "bookmarks.toggle-window";
/// The popup of all the bookmarks.
pub const SHOW: &str = "bookmarks.show";
const ALL: &str = "bookmarks.all";

pub const TOGGLE: &str = "bookmarks.toggle";
pub const TOGGLE_WITH_MNEMONIC: &str = "bookmarks.toggle-with-mnemonic";
pub const NEXT: &str = "bookmarks.next";
pub const PREVIOUS: &str = "bookmarks.previous";
pub const EDIT_DESCRIPTION: &str = "bookmarks.edit-description";
/// The commands of a digit, before it.
pub const TOGGLE_DIGIT: &str = "bookmarks.toggle-";
pub const GO_TO_DIGIT: &str = "bookmarks.go-to-";

/// The file or the folder of a row of the window Project, and the files of the open tabs in a list of their own (NV-95).
pub const TOGGLE_ROW: &str = "bookmarks.toggle-row";
pub const OPEN_TABS: &str = "bookmarks.open-tabs";

/// The commands of the tool window.
pub const DELETE: &str = "bookmarks.delete";
pub const NEW_LIST: &str = "bookmarks.new-list";
pub const MAKE_DEFAULT: &str = "bookmarks.make-default";
pub const MOVE_TO: &str = "bookmarks.move-to";
pub const MOVE_UP: &str = "bookmarks.move-up";
pub const MOVE_DOWN: &str = "bookmarks.move-down";
pub const SORT: &str = "bookmarks.sort";
pub const GROUP_BY_FILE: &str = "bookmarks.group-by-file";

/// What the fields, the question and the list of the lists run.
pub const DESCRIBE_AS: &str = "bookmarks.describe-as";
pub const ADD_LIST_AS: &str = "bookmarks.add-list-as";
pub const RENAME_LIST_AS: &str = "bookmarks.rename-list-as";
pub const OPEN_TABS_AS: &str = "bookmarks.open-tabs-as";
pub const DELETE_LIST: &str = "bookmarks.delete-list";
pub const MOVE_TO_LIST: &str = "bookmarks.move-to-list";
/// The fields, the question and the list of the lists.
pub const DESCRIPTION: &str = "bookmarks.description";
pub const NAME_OF_NEW: &str = "bookmarks.name-of-new";
pub const NEW_NAME: &str = "bookmarks.new-name";
pub const NAME_OF_TABS: &str = "bookmarks.name-of-tabs";
pub const ASK_TO_DELETE: &str = "bookmarks.ask-to-delete";
pub const LISTS: &str = "bookmarks.lists";

/// Arguments: the node of the tool window, what the person typed, the list a bookmark goes to.
pub const ELEMENT: &str = "element";
pub const TEXT: &str = "text";
pub const TO: &str = "to";

/// Where the commands of the tool window work, and where their keys do: the negations say to the check of the keymap that
/// the focus is in one place (docs/decisions/0140).
const IN_WINDOW: &str = "tool-window == bookmarks.window";
const KEYS: &str = "tool-window == bookmarks.window && !editor && !terminal && !view";

/// The window Project of the plugin `project-tree`: where its rows are a file or a folder, and where the keys of its rows
/// work, as that plugin says it.
pub const PROJECT_WINDOW: &str = "project-tree.project";
const ON_A_ROW: &str = "tool-window == project-tree.project && !several-elements && (project-element == file || project-element == directory)";
const KEYS_OF_ROWS: &str =
    "tool-window == project-tree.project && !editor && !terminal && !view && !find-in-files";
/// Shows a folder in that window.
const SELECT_IN_PROJECT: &str = "project-tree.select-path";

/// The commands that the window does, with the keys of their titles.
const HERE: [(&str, &str); 4] = [
    (TOGGLE, "editor.bookmarks.commands.toggle"),
    (
        TOGGLE_WITH_MNEMONIC,
        "editor.bookmarks.commands.toggle_with_mnemonic",
    ),
    (NEXT, "editor.bookmarks.commands.next"),
    (PREVIOUS, "editor.bookmarks.commands.previous"),
];
/// The titles of the commands of each digit: the one that marks a line and the one that goes there.
const DIGITS: [(&str, &str); 10] = [
    (
        "editor.bookmarks.commands.toggle_0",
        "editor.bookmarks.commands.go_to_0",
    ),
    (
        "editor.bookmarks.commands.toggle_1",
        "editor.bookmarks.commands.go_to_1",
    ),
    (
        "editor.bookmarks.commands.toggle_2",
        "editor.bookmarks.commands.go_to_2",
    ),
    (
        "editor.bookmarks.commands.toggle_3",
        "editor.bookmarks.commands.go_to_3",
    ),
    (
        "editor.bookmarks.commands.toggle_4",
        "editor.bookmarks.commands.go_to_4",
    ),
    (
        "editor.bookmarks.commands.toggle_5",
        "editor.bookmarks.commands.go_to_5",
    ),
    (
        "editor.bookmarks.commands.toggle_6",
        "editor.bookmarks.commands.go_to_6",
    ),
    (
        "editor.bookmarks.commands.toggle_7",
        "editor.bookmarks.commands.go_to_7",
    ),
    (
        "editor.bookmarks.commands.toggle_8",
        "editor.bookmarks.commands.go_to_8",
    ),
    (
        "editor.bookmarks.commands.toggle_9",
        "editor.bookmarks.commands.go_to_9",
    ),
];
const OF_THE_WINDOW: [(&str, &str); 8] = [
    (DELETE, "editor.bookmarks.commands.delete"),
    (NEW_LIST, "editor.bookmarks.commands.new_list"),
    (MAKE_DEFAULT, "editor.bookmarks.commands.make_default"),
    (MOVE_TO, "editor.bookmarks.commands.move_to"),
    (MOVE_UP, "editor.bookmarks.commands.move_up"),
    (MOVE_DOWN, "editor.bookmarks.commands.move_down"),
    (SORT, "editor.bookmarks.commands.sort"),
    (GROUP_BY_FILE, "editor.bookmarks.commands.group_by_file"),
];

/// The groups of the menu of the tool window.
const GROUPS: [(i32, &[&str]); 4] = [
    (10, &[EDIT_DESCRIPTION, DELETE]),
    (20, &[MOVE_TO, MOVE_UP, MOVE_DOWN]),
    (30, &[NEW_LIST, OPEN_TABS, MAKE_DEFAULT]),
    (40, &[SORT, GROUP_BY_FILE]),
];

/// The keys in the tool window: the first of a command is the one its menu shows.
const BINDINGS: [(&str, &[&str]); 4] = [
    (EDIT_DESCRIPTION, &["shift-f6"]),
    (DELETE, &["backspace", "delete"]),
    (MOVE_UP, &["alt-up"]),
    (MOVE_DOWN, &["alt-down"]),
];

/// The bookmarks of a project, which its window, its history and its plugin share.
#[derive(Clone, Debug, Default)]
pub struct Shared(Arc<Mutex<Bookmarks>>);

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, Bookmarks> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the plugin and the window of its project share.
#[derive(Clone)]
pub struct Parts {
    pub bookmarks: Shared,
    /// The services of the plugin.
    pub host: Host,
    /// The name of the project: the first list has it.
    pub project: Arc<str>,
}

/// The plugin of a project, with its services; `main_thread` asks the window of the project for the commands it does.
pub fn plugin(host: Host, main_thread: MainThreadCommands, project: &str) -> (Plugin, Parts) {
    let parts = Parts {
        bookmarks: Shared::default(),
        host,
        project: project.into(),
    };
    let handler = Arc::new(Handler {
        parts: parts.clone(),
        main_thread,
    });
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            tool_window_handler: Some(handler.clone()),
            pick_list_handler: Some(handler),
            ..Handlers::default()
        },
    };
    (plugin, parts)
}

/// Whether the window does the command itself, in the keystroke that runs it.
pub fn is_window_command(command: &str) -> bool {
    command.starts_with("bookmarks.") && command != TOGGLE_WINDOW && command != SHOW
}

fn manifest() -> Manifest {
    Manifest {
        id: PLUGIN.into(),
        name_key: "editor.bookmarks.title".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../../../locales/editor/bookmarks.en.toml").into(),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>, parameters: &[(&str, bool)]| {
        let parameters = parameters.iter().map(|&(name, required)| Parameter {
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
    let prompt = |id: &str, title: &str, runs: &str| {
        Contribution::from(TextPrompt {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: None,
            command: runs.into(),
        })
    };
    let anywhere = format!("{} || {}", key_contexts::EDITOR, key_contexts::TOOL_WINDOW);
    let described = format!("{} || {IN_WINDOW}", key_contexts::EDITOR);
    let mut all = vec![
        command(
            TOGGLE_WINDOW,
            "editor.bookmarks.commands.toggle_window",
            None,
            &[],
        ),
        command(SHOW, "editor.bookmarks.commands.show", None, &[]),
        command(
            TOGGLE_ROW,
            "editor.bookmarks.commands.toggle",
            Some(ON_A_ROW),
            &[(ELEMENT, false)],
        ),
        // Its group comes after the ones of the window Project and of git (crates/builtin/project_tree/src/menu.rs).
        MenuItem {
            command: TOGGLE_ROW.into(),
            menu: Menu::ToolWindow(PROJECT_WINDOW.into()),
            group: 80,
            order: 0,
        }
        .into(),
        command(OPEN_TABS, "editor.bookmarks.commands.open_tabs", None, &[]),
        Setting {
            key: BY_BRANCH.into(),
            kind: ValueKind::Boolean,
            default: false.into(),
            description_key: "editor.bookmarks.by_branch".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        command(
            EDIT_DESCRIPTION,
            "editor.bookmarks.commands.edit_description",
            Some(described.as_str()),
            &[(ELEMENT, false)],
        ),
    ];
    let editor = Some(key_contexts::EDITOR);
    all.extend(HERE.map(|(id, title)| command(id, title, editor, &[])));
    for (digit, (toggles, goes)) in DIGITS.into_iter().enumerate() {
        let toggle = format!("{TOGGLE_DIGIT}{digit}");
        all.push(command(&toggle, toggles, editor, &[]));
        let go_to = format!("{GO_TO_DIGIT}{digit}");
        all.push(command(&go_to, goes, Some(anywhere.as_str()), &[]));
    }
    let of_the_window =
        OF_THE_WINDOW.map(|(id, title)| command(id, title, Some(IN_WINDOW), &[(ELEMENT, false)]));
    all.extend(of_the_window);
    // Only the fields, the question and the list run them: required parameters keep them out of Find Action.
    let of_a_node: &[(&str, bool)] = &[(TEXT, true), (ELEMENT, true)];
    all.extend([
        command(
            DESCRIBE_AS,
            "editor.bookmarks.commands.edit_description",
            None,
            of_a_node,
        ),
        command(
            RENAME_LIST_AS,
            "editor.bookmarks.commands.rename_list",
            None,
            of_a_node,
        ),
        command(
            ADD_LIST_AS,
            "editor.bookmarks.commands.new_list",
            None,
            &[(TEXT, true)],
        ),
        command(
            OPEN_TABS_AS,
            "editor.bookmarks.commands.open_tabs",
            None,
            &[(TEXT, true)],
        ),
        command(
            DELETE_LIST,
            "editor.bookmarks.commands.delete",
            None,
            &[(ELEMENT, true)],
        ),
        command(
            MOVE_TO_LIST,
            "editor.bookmarks.commands.move_to",
            None,
            &[(ELEMENT, true), (TO, true)],
        ),
        prompt(DESCRIPTION, "editor.bookmarks.description", DESCRIBE_AS),
        prompt(NAME_OF_NEW, "editor.bookmarks.name_of_new", ADD_LIST_AS),
        prompt(NEW_NAME, "editor.bookmarks.new_name", RENAME_LIST_AS),
        prompt(NAME_OF_TABS, "editor.bookmarks.name_of_tabs", OPEN_TABS_AS),
        Confirmation {
            id: ASK_TO_DELETE.into(),
            title_key: "editor.bookmarks.delete_list.title".into(),
            text_key: "editor.bookmarks.delete_list.text".into(),
            confirm_key: "editor.bookmarks.delete_list.confirm".into(),
            command: DELETE_LIST.into(),
        }
        .into(),
    ]);
    for (id, title) in [
        (ALL, "editor.bookmarks.title"),
        (LISTS, "editor.bookmarks.to_which_list"),
    ] {
        all.push(
            PickList {
                id: id.into(),
                title_key: title.into(),
                placeholder_key: Some(title.into()),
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
            title_key: "editor.bookmarks.title".into(),
            location: Dock::Left,
            // The contract has no picture of a bookmark; the nearest it has.
            icon: Some(Icon::Action(ActionIcon::Tag)),
            toggle_command: TOGGLE_WINDOW.into(),
            content: ContentKind::Tree,
            open_at_start: false,
            actions: vec![
                action(NEW_LIST, Icon::Action(ActionIcon::Add)),
                action(GROUP_BY_FILE, Icon::Directory),
            ],
        }
        .into(),
    );
    for (group, commands) in GROUPS {
        for (order, command) in (0..).zip(commands) {
            all.push(
                MenuItem {
                    command: (*command).into(),
                    menu: Menu::ToolWindow(WINDOW.into()),
                    group,
                    order,
                }
                .into(),
            );
        }
    }
    for (keys, platforms) in [
        ("f3", vec![Platform::Macos]),
        ("f11", vec![Platform::Windows, Platform::Linux]),
    ] {
        all.push(
            KeyBinding {
                command: TOGGLE_ROW.into(),
                keys: keys.into(),
                platforms,
                context: Some(KEYS_OF_ROWS.into()),
            }
            .into(),
        );
    }
    for (command, keys) in BINDINGS {
        // A binding added later is stronger: the first of the list last.
        for keys in keys.iter().rev() {
            all.push(
                KeyBinding {
                    command: command.into(),
                    keys: (*keys).into(),
                    platforms: vec![Platform::Macos, Platform::Windows, Platform::Linux],
                    context: Some(KEYS.into()),
                }
                .into(),
            );
        }
    }
    all
}

/// A node of the tree by its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    List(u64),
    /// The bookmarks of a file in a list.
    File(u64, String),
    Bookmark(u64),
}

impl Node {
    pub fn id(&self) -> String {
        match self {
            Self::List(id) => format!("list-{id}"),
            Self::File(list, path) => format!("file-{list}/{path}"),
            Self::Bookmark(id) => format!("bookmark-{id}"),
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        if let Some(id) = id.strip_prefix("list-") {
            return id.parse().ok().map(Self::List);
        }
        if let Some(id) = id.strip_prefix("bookmark-") {
            return id.parse().ok().map(Self::Bookmark);
        }
        let (list, path) = id.strip_prefix("file-")?.split_once('/')?;
        Some(Self::File(list.parse().ok()?, path.to_owned()))
    }
}

/// The name of a list for the person: the first one has the name of the project.
pub fn name_of(list: &List, project: &str) -> String {
    match list.name.is_empty() {
        true => project.to_owned(),
        false => list.name.clone(),
    }
}

/// The folder of a path, unless that is the project itself, and the name in it.
fn parts_of(path: &str) -> (Option<&str>, &str) {
    match path.rsplit_once('/') {
        Some((directory, name)) => (Some(directory), name),
        None => (None, path),
    }
}

/// What a bookmark says: its sign, its description or what stands in its line, and where it is. A file and a folder say
/// their names.
fn said(bookmark: &Bookmark) -> (String, String) {
    let (directory, name) = parts_of(&bookmark.path);
    if !bookmark.is_of_a_line() {
        return match bookmark.description.as_str() {
            "" => (name.to_owned(), directory.unwrap_or_default().to_owned()),
            description => (description.to_owned(), bookmark.path.clone()),
        };
    }
    let place = format!("{name}:{}", bookmark.line + 1);
    let text = bookmark.text.as_deref().unwrap_or_default();
    let label = match (bookmark.description.as_str(), text) {
        ("", "") => place.as_str(),
        ("", text) => text,
        (description, _) => description,
    };
    let label = match bookmark.sign {
        Some(sign) => format!("{sign}  {label}"),
        None => label.to_owned(),
    };
    (label, place)
}

/// The nodes of the tool window under `parent`, or the lists.
pub fn nodes(all: &Bookmarks, parent: Option<&Node>, project: &str) -> Vec<TreeNode> {
    let node = |node: Node, label: String, detail: Option<String>, icon: Icon| TreeNode {
        id: node.id(),
        label: Label::Data(label),
        matches: Vec::new(),
        detail,
        icon: Some(icon),
        expandable: !matches!(node, Node::Bookmark(_)),
        expanded: true,
        busy: false,
        path: None,
        check: None,
    };
    let of_a_bookmark = |bookmark: &Bookmark| {
        let (label, place) = said(bookmark);
        let place = Some(place).filter(|place| !place.is_empty());
        TreeNode {
            // The name has the color of the state of the file.
            path: (bookmark.of == Of::File).then(|| bookmark.path.clone()),
            ..node(Node::Bookmark(bookmark.id), label, place, icon_of(bookmark))
        }
    };
    let in_list = |id: &u64| all.list(*id).map_or(&[][..], |list| &list.bookmarks[..]);
    match parent {
        None => {
            let lists = all.lists().iter().map(|list| {
                let is_default = all.is_default(list.id) && all.lists().len() > 1;
                let detail = is_default.then(|| t!("editor.bookmarks.default").into_owned());
                let icon = Icon::Action(ActionIcon::Tag);
                node(Node::List(list.id), name_of(list, project), detail, icon)
            });
            lists.collect()
        }
        Some(Node::List(id)) if all.is_by_file() => {
            // The files in the order of their first bookmarks; a marked file or folder has a row of its own.
            let mut files: Vec<&str> = Vec::new();
            let mut rows = Vec::new();
            for bookmark in in_list(id) {
                let path = bookmark.path.as_str();
                if !bookmark.is_of_a_line() {
                    rows.push(of_a_bookmark(bookmark));
                } else if !files.contains(&path) {
                    files.push(path);
                    let (directory, name) = parts_of(path);
                    rows.push(TreeNode {
                        path: Some(path.to_owned()),
                        ..node(
                            Node::File(*id, path.to_owned()),
                            name.to_owned(),
                            directory.map(str::to_owned),
                            Icon::File(path.to_owned()),
                        )
                    });
                }
            }
            rows
        }
        Some(Node::List(id)) => in_list(id).iter().map(of_a_bookmark).collect(),
        Some(Node::File(id, path)) => {
            let there = in_list(id).iter();
            let there = there.filter(|it| it.is_of_a_line() && it.path == *path);
            there.map(of_a_bookmark).collect()
        }
        Some(Node::Bookmark(_)) => Vec::new(),
    }
}

fn icon_of(bookmark: &Bookmark) -> Icon {
    match bookmark.of {
        Of::Line | Of::File => Icon::File(bookmark.path.clone()),
        Of::Directory => Icon::Directory,
    }
}

/// What goes to a bookmark: a line and a file are in the editors, where the caret of a file stays as it was; a folder is
/// in the window Project.
fn opening(bookmark: &Bookmark) -> CommandTarget {
    let path = || vec![Argument::new(PATH, bookmark.path.as_str())];
    let (command, arguments) = match bookmark.of {
        Of::Line => (OPEN_FILE, open_arguments(&place_of(bookmark))),
        Of::File => (OPEN_FILE, path()),
        Of::Directory => (SELECT_IN_PROJECT, path()),
    };
    CommandTarget {
        command: command.into(),
        arguments,
    }
}

/// The place of a bookmark.
pub fn place_of(bookmark: &Bookmark) -> Location {
    Location {
        path: bookmark.path.clone(),
        range: Range::at(Position::new(bookmark.line, 0)),
    }
}

struct Handler {
    parts: Parts,
    main_thread: MainThreadCommands,
}

impl Handler {
    /// Reads the lines of the bookmarks in files that nobody has opened: open documents tell theirs. A file that cannot
    /// be read has empty lines.
    async fn read_the_lines(&self) {
        let unread = self.parts.bookmarks.lock().unread();
        for path in unread {
            let read = self.parts.host.documents.read(path.clone()).await;
            let text = read.unwrap_or_default();
            let lines: Vec<&str> = text.split('\n').collect();
            self.parts.bookmarks.lock().learn(&path, |line| {
                lines.get(line as usize).copied().unwrap_or_default()
            });
        }
    }

    /// Every bookmark, to go to it; by the lists.
    async fn all(&self) -> Vec<PickItem> {
        self.read_the_lines().await;
        let bookmarks = self.parts.bookmarks.lock();
        let items = bookmarks.all().map(|bookmark| {
            let (label, _) = said(bookmark);
            PickItem {
                label: Label::Data(label),
                detail: Some(match bookmark.is_of_a_line() {
                    true => format!("{}:{}", bookmark.path, bookmark.line + 1),
                    false => bookmark.path.clone(),
                }),
                icon: Some(icon_of(bookmark)),
                group_key: None,
                pinned: false,
                command: opening(bookmark),
            }
        });
        items.collect()
    }

    /// The lists a bookmark can go to.
    fn lists(&self, element: Option<String>) -> Vec<PickItem> {
        let Some(element) = element else {
            return Vec::new();
        };
        let bookmarks = self.parts.bookmarks.lock();
        let own = match Node::of(&element) {
            Some(Node::Bookmark(id)) => bookmarks.list_of(id).map(|list| list.id),
            _ => None,
        };
        let others = bookmarks.lists().iter();
        let others = others.filter(|list| Some(list.id) != own);
        let items = others.map(|list| PickItem {
            label: Label::Data(name_of(list, &self.parts.project)),
            detail: None,
            icon: Some(Icon::Action(ActionIcon::Tag)),
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: MOVE_TO_LIST.into(),
                arguments: vec![
                    Argument::new(ELEMENT, element.as_str()),
                    Argument::new(TO, Node::List(list.id).id()),
                ],
            },
        });
        items.collect()
    }
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let host = &self.parts.host;
            match command.as_str() {
                TOGGLE_WINDOW => host.tool_windows.toggle(WINDOW.into()),
                SHOW => host.pick_lists.show(ALL.into(), None, PickAnchor::Center),
                _ => self.main_thread.run(command, args).await,
            }
        })
    }
}

impl PickListHandler for Handler {
    fn items(
        &self,
        list: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            match list.as_str() {
                ALL => Ok(self.all().await),
                LISTS => Ok(self.lists(context)),
                _ => Err(unexpected(&list, "the plugin has no such list")),
            }
        })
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
            self.read_the_lines().await;
            let parent = match parent {
                Some(id) => match Node::of(&id) {
                    Some(node) => Some(node),
                    None => return Ok(Vec::new()),
                },
                None => None,
            };
            let bookmarks = self.parts.bookmarks.lock();
            Ok(nodes(&bookmarks, parent.as_ref(), &self.parts.project))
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

    /// Enter and a double click go to the bookmark.
    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let opened = match event {
            ToolWindowEvent::Activated(id) => {
                let bookmarks = self.parts.bookmarks.lock();
                let found = match Node::of(&id) {
                    Some(Node::Bookmark(id)) => bookmarks.get(id),
                    _ => None,
                };
                let target = found.map(opening);
                drop(bookmarks);
                let commands = &self.parts.host.commands;
                target.map_or(Ok(()), |target| {
                    commands.execute(target.command, target.arguments)
                })
            }
            _ => Ok(()),
        };
        Box::pin(std::future::ready(opened))
    }
}

/// The text of an argument.
pub fn text_of<'a>(args: &'a [Argument], name: &str) -> Option<&'a str> {
    args.iter().find_map(|argument| match &argument.value {
        Value::Text(text) if argument.name == name => Some(text.as_str()),
        _ => None,
    })
}

fn not_a_tree(window: &str) -> ApiError {
    unexpected(window, "the window is a tree")
}

fn unexpected(what: &str, message: &str) -> ApiError {
    ApiError {
        code: "bookmarks.unexpected-call".into(),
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

    fn labels(nodes: &[TreeNode]) -> Vec<(String, Option<&str>)> {
        let shown = nodes.iter().map(|node| match &node.label {
            Label::Data(label) => (label.clone(), node.detail.as_deref()),
            Label::Message(message) => (message.key.clone(), None),
        });
        shown.collect()
    }

    /// N39, NV-94: the tree has the lists, the first with the name of the project, and in them the bookmarks: the
    /// description, or what stands in the line, or the place.
    #[test]
    fn n39_nv94_the_tree_of_the_lists() {
        let mut all = Bookmarks::default();
        for line in 1..4 {
            all.toggle("src/a.ts", line);
        }
        all.sign("b.ts", 0, '3');
        all.learn("src/a.ts", |line| ["", "one", "two", ""][line as usize]);
        let second = all.at("src/a.ts", 2).unwrap().id;
        all.describe(second, "the second");
        let lists = nodes(&all, None, "shop");
        assert_eq!(labels(&lists), [("shop".to_owned(), None)]);
        assert!(lists[0].expandable && lists[0].expanded);
        let parent = Node::of(&lists[0].id);
        let there = nodes(&all, parent.as_ref(), "shop");
        let row = |label: &str, detail| (label.to_owned(), Some(detail));
        assert_eq!(
            labels(&there),
            [
                row("one", "a.ts:2"),
                row("the second", "a.ts:3"),
                row("a.ts:4", "a.ts:4"),
                row("3  b.ts:1", "b.ts:1")
            ]
        );
        assert!(there.iter().all(|node| !node.expandable));
        assert_eq!(Node::of(&there[1].id), Some(Node::Bookmark(second)));
        let later = all.add_list("Later").unwrap();
        all.set_default(later);
        assert_eq!(
            labels(&nodes(&all, None, "shop")),
            [("shop".to_owned(), None), row("Later", "default")]
        );
    }

    /// N39, NV-94: by files, a list has its files and a file its bookmarks.
    #[test]
    fn n39_nv94_the_tree_by_files() {
        let mut all = Bookmarks::default();
        for (path, line) in [("src/a.ts", 5), ("b.ts", 1), ("src/a.ts", 2)] {
            all.toggle(path, line);
        }
        all.group_by_file();
        let list = Node::List(all.lists()[0].id);
        let files = nodes(&all, Some(&list), "shop");
        assert_eq!(
            labels(&files),
            [("a.ts".to_owned(), Some("src")), ("b.ts".to_owned(), None)]
        );
        assert_eq!(files[0].path.as_deref(), Some("src/a.ts"));
        let file = Node::of(&files[0].id);
        assert_eq!(file, Some(Node::File(all.lists()[0].id, "src/a.ts".into())));
        assert_eq!(
            labels(&nodes(&all, file.as_ref(), "shop")),
            [
                ("a.ts:6".to_owned(), Some("a.ts:6")),
                ("a.ts:3".to_owned(), Some("a.ts:3"))
            ]
        );
    }

    /// N54, NV-95: a file and a folder say their names and where they are; by files they have rows of their own beside the
    /// file whose lines are marked. Enter opens a file where its caret was, and shows a folder in the window Project.
    #[test]
    fn n54_nv95_the_rows_of_files_and_folders() {
        let mut all = Bookmarks::default();
        all.toggle_whole("src/lib", Of::Directory);
        all.toggle("src/a.ts", 5);
        all.toggle_whole("src/a.ts", Of::File);
        all.toggle_whole("b.ts", Of::File);
        let described = all.whole("b.ts").unwrap().id;
        all.describe(described, "the start");
        let list = Node::List(all.lists()[0].id);
        let rows = nodes(&all, Some(&list), "shop");
        let row = |label: &str, detail| (label.to_owned(), Some(detail));
        assert_eq!(
            labels(&rows),
            [
                row("lib", "src"),
                row("a.ts:6", "a.ts:6"),
                row("a.ts", "src"),
                row("the start", "b.ts")
            ]
        );
        assert_eq!(rows[0].icon, Some(Icon::Directory));
        assert_eq!(rows[2].icon, Some(Icon::File("src/a.ts".into())));
        let paths: Vec<_> = rows.iter().map(|row| row.path.as_deref()).collect();
        assert_eq!(paths, [None, None, Some("src/a.ts"), Some("b.ts")]);
        all.group_by_file();
        let rows = nodes(&all, Some(&list), "shop");
        assert_eq!(
            labels(&rows),
            [
                row("lib", "src"),
                row("a.ts", "src"),
                row("a.ts", "src"),
                row("the start", "b.ts")
            ]
        );
        let is_expandable: Vec<bool> = rows.iter().map(|row| row.expandable).collect();
        assert_eq!(is_expandable, [false, true, false, false]);
        let of_the_file = nodes(&all, Node::of(&rows[1].id).as_ref(), "shop");
        assert_eq!(labels(&of_the_file), [row("a.ts:6", "a.ts:6")]);

        let target = |path: &str| {
            let target = opening(all.whole(path).unwrap());
            let names = target.arguments.iter().map(|it| it.name.clone());
            (target.command.clone(), names.collect::<Vec<_>>())
        };
        assert_eq!(target("b.ts"), (OPEN_FILE.into(), vec![PATH.into()]));
        let folder = (SELECT_IN_PROJECT.into(), vec![PATH.into()]);
        assert_eq!(target("src/lib"), folder);
        let line = opening(all.at("src/a.ts", 5).unwrap());
        assert!(line.arguments.len() > 1, "{line:?}");
    }
}
