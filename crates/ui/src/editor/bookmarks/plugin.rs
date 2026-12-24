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

use super::model::{Bookmark, Bookmarks, List};
use crate::{
    editor::{language::windows::open_arguments, plugin::OPEN_FILE},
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
pub const DELETE_LIST: &str = "bookmarks.delete-list";
pub const MOVE_TO_LIST: &str = "bookmarks.move-to-list";
/// The fields, the question and the list of the lists.
pub const DESCRIPTION: &str = "bookmarks.description";
pub const NAME_OF_NEW: &str = "bookmarks.name-of-new";
pub const NEW_NAME: &str = "bookmarks.new-name";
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
    (30, &[NEW_LIST, MAKE_DEFAULT]),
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

/// What a bookmark says: its sign, its description or what stands in its line, and where it is.
fn said(bookmark: &Bookmark) -> (String, String) {
    let name = bookmark.path.rsplit('/').next().unwrap_or_default();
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
        let icon = Icon::File(bookmark.path.clone());
        node(Node::Bookmark(bookmark.id), label, Some(place), icon)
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
            // The files in the order of their first bookmarks.
            let mut files: Vec<&str> = Vec::new();
            for bookmark in in_list(id) {
                if !files.contains(&bookmark.path.as_str()) {
                    files.push(&bookmark.path);
                }
            }
            let files = files.into_iter().map(|path| {
                let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
                let detail = (!directory.is_empty()).then(|| directory.to_owned());
                let icon = Icon::File(path.to_owned());
                TreeNode {
                    path: Some(path.to_owned()),
                    ..node(
                        Node::File(*id, path.to_owned()),
                        name.to_owned(),
                        detail,
                        icon,
                    )
                }
            });
            files.collect()
        }
        Some(Node::List(id)) => in_list(id).iter().map(of_a_bookmark).collect(),
        Some(Node::File(id, path)) => {
            let there = in_list(id).iter().filter(|bookmark| bookmark.path == *path);
            there.map(of_a_bookmark).collect()
        }
        Some(Node::Bookmark(_)) => Vec::new(),
    }
}

/// The place of a bookmark, for the command that opens it.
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
                detail: Some(format!("{}:{}", bookmark.path, bookmark.line + 1)),
                icon: Some(Icon::File(bookmark.path.clone())),
                group_key: None,
                pinned: false,
                command: CommandTarget {
                    command: OPEN_FILE.into(),
                    arguments: open_arguments(&place_of(bookmark)),
                },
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
                let place = found.map(place_of);
                drop(bookmarks);
                let commands = &self.parts.host.commands;
                place.map_or(Ok(()), |place| {
                    commands.execute(OPEN_FILE.into(), open_arguments(&place))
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
}
