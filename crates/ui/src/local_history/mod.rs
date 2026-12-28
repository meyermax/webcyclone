//! Local History (U18, UI-159, docs/decisions/0193): the window with the states of a file or the changes of a directory,
//! the comparison of each with the current text, and the way back to it. The history itself is of the core
//! ([`webcyclone_core::local_history`]); this is the plugin `local-history` with its commands, its window and its settings.
//! The difference is the one of the plugin git (`git.compare-text`).

mod revert;
mod rows;
mod selection;
#[cfg(test)]
mod tests;

use std::{
    ops::Range,
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use async_channel::Receiver;
use rust_i18n::t;
use webcyclone_core::{
    Calls, Paths, ProjectPaths, ProjectWatcher, Runtime, SettingsStore,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        diagnostics::Severity,
        dialogs::{Confirmation, TextPrompt},
        errors::ApiError,
        icons::{ActionIcon, Icon},
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem, TitleItem},
        notifications::Notification,
        settings::{Setting, Settings as _},
        texts::{Label, Message, MessageArgument},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
            ToolWindowEvent, TreeNode, WindowAction,
        },
        values::{Value, ValueKind},
    },
    documents::{DocumentStore, text_file},
    local_history::{
        Condition, LocalHistory, Wanted, now, renamed_from,
        store::{Change, Moment, Record, Was, What},
    },
};

use crate::editor::{bookmarks::plugin::text_of, plugin::PATH};
use revert::{Files, Plan, Step};
use rows::Node;

pub const PLUGIN: &str = "local-history";
pub const WINDOW: &str = "local-history.window";

pub const TOGGLE_WINDOW: &str = "local-history.toggle-window";
/// The history of a file or a directory (`element`: of the window Project), else of the file the person is in.
pub const SHOW: &str = "local-history.show";
pub const SHOW_PROJECT: &str = "local-history.show-project";
pub const SHOW_SELECTION: &str = "local-history.show-selection";
/// Gives this moment a name.
pub const PUT_LABEL: &str = "local-history.put-label";
const PUT_LABEL_AS: &str = "local-history.put-label-as";
/// A person sent a message to an agent that works in the project (L37, docs/decisions/0212): the hook of its session says so
/// (`webcyclone_control_api::hook`), with the beginning of the message.
pub const BEGIN_TURN: &str = "local-history.begin-turn";
/// What changed since the last such message, and the way back.
pub const SHOW_TURN: &str = "local-history.show-turn";
pub const UNDO_TURN: &str = "local-history.undo-turn";
pub const LOOK_AGAIN: &str = "local-history.refresh";
pub const CLEAR: &str = "local-history.clear";
const DO_CLEAR: &str = "local-history.do-clear";
/// These are about a row of the window (`element`), else about the selected one.
pub const COMPARE: &str = "local-history.compare";
pub const SHOW_CHANGE: &str = "local-history.show-change";
pub const REVERT: &str = "local-history.revert";
pub const UNDO: &str = "local-history.undo-change";
const DO_REVERT: &str = "local-history.do-revert";

/// The dialogs.
pub const LABEL_NAME: &str = "local-history.label-name";
pub const ASK_TO_REVERT: &str = "local-history.ask-to-revert";
pub const ASK_TO_CLEAR: &str = "local-history.ask-to-clear";

/// The notifications.
const REVERTED: &str = "local-history.reverted";
const SKIPPED: &str = "local-history.skipped";
const NOTHING_TO_DO: &str = "local-history.nothing-to-do";
const NO_TEXT: &str = "local-history.no-text";
const NO_FILE: &str = "local-history.no-file";
const NO_TURN: &str = "local-history.no-turn";

const ENABLED: &str = "local-history.enabled";
const DAYS: &str = "local-history.days";
const SIZE: &str = "local-history.size";
const EXCLUDE: &str = "local-history.exclude";
const DEFAULT_DAYS: u32 = 5;
const DEFAULT_MEGABYTES: u32 = 200;

const ELEMENT: &str = "element";
const TEXT: &str = "text";
/// Keeps a command that only a dialog runs out of Find Action.
const SURE: &str = "sure";

/// The command of the plugin git that draws a difference, and its parameters.
const COMPARE_TEXT: &str = "git.compare-text";
const TITLE: &str = "title";
const NEW_TEXT: &str = "new-text";
const NEW_TITLE: &str = "new-title";
const LANGUAGE: &str = "language";

/// The window Project.
const PROJECT: &str = "project-tree.project";
/// Under the items that open the file elsewhere and above the ones of git, in both menus.
const MENU_GROUP: i32 = 65;

/// The project does what the person waits for, then its files are looked at.
const PAUSE: Duration = Duration::from_secs(2);
/// The history of a selection reads the text of every state: so many of the last ones.
const STATES_OF_A_SELECTION: usize = 300;

/// What the plugin works with in its project.
pub struct Parts {
    pub host: Host,
    pub calls: Calls,
    pub paths: Arc<ProjectPaths>,
    pub store: DocumentStore,
    /// The files of the person; without them there is no place for a history.
    pub user: Option<Paths>,
}

/// What the window shows the history of.
#[derive(Clone, Debug, Default)]
struct About {
    /// From the root of the project; the root is empty.
    path: String,
    is_file: bool,
    /// Only the states in which these lines of the text changed.
    lines: Option<(Range<usize>, Arc<str>)>,
    /// Only what changed since the record with this number.
    since: Option<u64>,
}

#[derive(Default)]
struct Shown {
    about: About,
    /// The id of the selected row.
    selected: Option<String>,
    /// What the person is asked about.
    pending: Vec<Step>,
}

struct Handler {
    parts: Parts,
    history: LocalHistory,
    shown: Mutex<Shown>,
}

/// The plugin and the history it shows, which is off until [`start`].
pub fn plugin(parts: Parts) -> (Plugin, LocalHistory) {
    let off = Wanted {
        is_on: false,
        days: DEFAULT_DAYS,
        megabytes: DEFAULT_MEGABYTES,
        without: Vec::new(),
    };
    let tool_windows = parts.host.tool_windows.clone();
    let news = move || {
        // Without the window there is nothing to show anew.
        let _ = tool_windows.refresh(WINDOW.into(), None);
    };
    let history = LocalHistory::new(parts.user.as_ref(), parts.paths.clone(), off, news);
    let handler = Arc::new(Handler {
        parts,
        history: history.clone(),
        shown: Mutex::default(),
    });
    let plugin = Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "local_history.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../locales/local_history.en.toml").into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            tool_window_handler: Some(handler),
            ..Handlers::default()
        },
    };
    (plugin, history)
}

/// What the settings say.
pub fn wanted(settings: &SettingsStore) -> Wanted {
    let number = |key: &str, default: u32| match settings.get(key.into()) {
        Ok(Value::Integer(number)) => u32::try_from(number).unwrap_or(default),
        _ => default,
    };
    Wanted {
        is_on: matches!(settings.get(ENABLED.into()), Ok(Value::Boolean(true))),
        days: number(DAYS, DEFAULT_DAYS),
        megabytes: number(SIZE, DEFAULT_MEGABYTES),
        without: match settings.get(EXCLUDE.into()) {
            Ok(Value::Texts(masks)) => masks,
            _ => Vec::new(),
        },
    }
}

/// Follows the project and the settings, once they were read (`read` is closed then), for as long as the project is open.
pub fn start(
    history: &LocalHistory,
    watcher: &ProjectWatcher,
    settings: &SettingsStore,
    read: &Receiver<()>,
    runtime: &Arc<dyn Runtime>,
) {
    history.follow(watcher.subscribe(), runtime, Duration::ZERO);
    let mut changes = settings.subscribe();
    let (history, settings, read) = (history.clone(), settings.clone(), read.clone());
    let pause = runtime.timer(PAUSE);
    runtime.spawn(Box::pin(async move {
        // Nothing is ever sent: the channel is closed.
        let _ = read.recv().await;
        pause.await;
        history.want(wanted(&settings)).await;
        while let Some(change) = changes.next().await {
            if [ENABLED, DAYS, SIZE, EXCLUDE].contains(&change.key.as_str()) {
                history.want(wanted(&settings)).await;
            }
        }
    }));
}

fn contributions() -> Vec<Contribution> {
    let command =
        |id: &str, title_key: &str, condition: Option<&str>, parameter: Option<(&str, bool)>| {
            let parameters = parameter.into_iter().map(|(name, required)| Parameter {
                name: name.into(),
                kind: ValueKind::Text,
                required,
            });
            Contribution::from(Command {
                id: id.into(),
                title_key: title_key.into(),
                condition: condition.map(str::to_owned),
                parameters: parameters.collect(),
            })
        };
    let setting = |key: &str, kind, default: Value, description: &str| {
        Contribution::from(Setting {
            key: key.into(),
            kind,
            default,
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        })
    };
    let question = |id: &str, title: &str, text: &str, confirm: &str, runs: &str| {
        Contribution::from(Confirmation {
            id: id.into(),
            title_key: title.into(),
            text_key: text.into(),
            confirm_key: confirm.into(),
            command: runs.into(),
        })
    };
    let notification = |id: &str, severity, text: &str| {
        Contribution::from(Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions: Vec::new(),
        })
    };
    let item = |command: &str, menu: Menu, group, order| {
        Contribution::from(MenuItem {
            command: command.into(),
            menu,
            group,
            order,
        })
    };
    let of_the_title = || {
        Menu::ToolWindowTitle(TitleItem {
            window: WINDOW.into(),
            setting: None,
            value: None,
        })
    };
    let row = Some((ELEMENT, false));
    let here = Some("tool-window == local-history.window");
    let of_the_window = || Menu::ToolWindow(WINDOW.into());
    let of_the_project = || Menu::ToolWindow(PROJECT.into());
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    vec![
        command(TOGGLE_WINDOW, "local_history.title", None, None),
        command(SHOW, "local_history.commands.show", None, row),
        command(
            SHOW_PROJECT,
            "local_history.commands.show_project",
            None,
            None,
        ),
        command(
            SHOW_SELECTION,
            "local_history.commands.show_selection",
            None,
            None,
        ),
        command(PUT_LABEL, "local_history.commands.put_label", None, None),
        command(LOOK_AGAIN, "local_history.commands.refresh", None, None),
        command(CLEAR, "local_history.commands.clear", None, None),
        command(
            BEGIN_TURN,
            "local_history.commands.begin_turn",
            None,
            Some((TEXT, true)),
        ),
        command(SHOW_TURN, "local_history.commands.show_turn", None, None),
        command(UNDO_TURN, "local_history.commands.undo_turn", None, None),
        command(COMPARE, "local_history.commands.compare", here, row),
        command(SHOW_CHANGE, "local_history.commands.show_change", here, row),
        command(REVERT, "local_history.commands.revert", here, row),
        command(UNDO, "local_history.commands.undo_change", here, row),
        // Only the dialogs run them.
        command(
            PUT_LABEL_AS,
            "local_history.commands.put_label",
            None,
            Some((TEXT, true)),
        ),
        command(
            DO_REVERT,
            "local_history.commands.revert",
            None,
            Some((SURE, true)),
        ),
        command(
            DO_CLEAR,
            "local_history.commands.clear",
            None,
            Some((SURE, true)),
        ),
        setting(
            ENABLED,
            ValueKind::Boolean,
            true.into(),
            "local_history.settings.enabled",
        ),
        setting(
            DAYS,
            ValueKind::Integer,
            i64::from(DEFAULT_DAYS).into(),
            "local_history.settings.days",
        ),
        setting(
            SIZE,
            ValueKind::Integer,
            i64::from(DEFAULT_MEGABYTES).into(),
            "local_history.settings.size",
        ),
        setting(
            EXCLUDE,
            ValueKind::Texts,
            Value::Texts(Vec::new()),
            "local_history.settings.exclude",
        ),
        TextPrompt {
            id: LABEL_NAME.into(),
            title_key: "local_history.commands.put_label".into(),
            placeholder_key: Some("local_history.label_name".into()),
            command: PUT_LABEL_AS.into(),
        }
        .into(),
        question(
            ASK_TO_REVERT,
            "local_history.ask_to_revert.title",
            "local_history.ask_to_revert.text",
            "local_history.ask_to_revert.confirm",
            DO_REVERT,
        ),
        question(
            ASK_TO_CLEAR,
            "local_history.ask_to_clear.title",
            "local_history.ask_to_clear.text",
            "local_history.ask_to_clear.confirm",
            DO_CLEAR,
        ),
        notification(REVERTED, Severity::Information, "local_history.reverted"),
        notification(SKIPPED, Severity::Warning, "local_history.skipped"),
        notification(
            NOTHING_TO_DO,
            Severity::Information,
            "local_history.nothing_to_do",
        ),
        notification(NO_TEXT, Severity::Information, "local_history.no_text"),
        notification(NO_FILE, Severity::Information, "local_history.no_file"),
        notification(NO_TURN, Severity::Information, "local_history.no_turn"),
        item(COMPARE, of_the_window(), 10, 10),
        item(SHOW_CHANGE, of_the_window(), 10, 20),
        item(REVERT, of_the_window(), 20, 10),
        item(UNDO, of_the_window(), 20, 20),
        item(PUT_LABEL, of_the_title(), 10, 0),
        item(SHOW_TURN, of_the_title(), 15, 0),
        item(UNDO_TURN, of_the_title(), 15, 10),
        item(CLEAR, of_the_title(), 20, 0),
        // The submenu «Local History» of the window Project and of the editor.
        item(SHOW, of_the_project(), MENU_GROUP, 10),
        item(PUT_LABEL, of_the_project(), MENU_GROUP, 20),
        item(SHOW, Menu::Editor, MENU_GROUP, 10),
        item(SHOW_SELECTION, Menu::Editor, MENU_GROUP, 20),
        item(PUT_LABEL, Menu::Editor, MENU_GROUP, 30),
        ToolWindow {
            id: WINDOW.into(),
            title_key: "local_history.title".into(),
            location: Dock::Bottom,
            icon: Some(Icon::Action(ActionIcon::History)),
            toggle_command: TOGGLE_WINDOW.into(),
            content: ContentKind::Tree,
            open_at_start: false,
            actions: vec![
                action(SHOW_PROJECT, ActionIcon::Project),
                action(PUT_LABEL, ActionIcon::Tag),
                action(LOOK_AGAIN, ActionIcon::Refresh),
            ],
        }
        .into(),
    ]
}

fn message(key: &str) -> Message {
    Message::new(key)
}

fn told(name: &str, value: impl ToString) -> MessageArgument {
    MessageArgument {
        name: name.into(),
        value: value.to_string(),
    }
}

/// A side of a comparison: a title and a text, `None`: the file is not there.
type Side = (String, Option<String>);

/// The other one.
enum New {
    /// The file as it is now.
    File,
    Text(Side),
}

impl Handler {
    fn lock(&self) -> MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn say(&self, notification: &str, arguments: Vec<MessageArgument>) {
        let notifications = &self.parts.host.notifications;
        let _ = notifications.show(notification.into(), arguments);
    }

    fn files(&self) -> Files<'_> {
        Files {
            host: &self.parts.host,
            calls: &self.parts.calls,
            paths: &self.parts.paths,
            store: &self.parts.store,
            history: &self.history,
        }
    }

    /// The window has the history of this from now on.
    fn show(&self, about: About) -> Result<(), ApiError> {
        *self.lock() = Shown {
            about,
            ..Shown::default()
        };
        let tool_windows = &self.parts.host.tool_windows;
        tool_windows.refresh(WINDOW.into(), None)?;
        tool_windows.show(WINDOW.into(), true)
    }

    /// The file of the project the person is in.
    fn active(&self) -> Option<String> {
        let path = self.parts.store.active()?.path;
        let name = self.parts.paths.name(&path).ok()?;
        (!Path::new(&name).is_absolute()).then_some(name)
    }

    fn show_of(&self, element: Option<&str>) -> Result<(), ApiError> {
        let path = match element {
            Some(element) => Some(element.to_owned()),
            None => self.active(),
        };
        let Some(path) = path else {
            self.say(NO_FILE, Vec::new());
            return Ok(());
        };
        let is_directory = path.is_empty() || self.parts.paths.resolve(&path)?.is_dir();
        self.show(About {
            path,
            is_file: !is_directory,
            ..About::default()
        })
    }

    /// The history of the selected lines; without a selection the line of the caret.
    fn show_selection(&self) -> Result<(), ApiError> {
        let active = self.parts.store.active();
        let open = active.and_then(|active| {
            let open = self.parts.store.get(&active.path)?;
            Some((active, open))
        });
        let (Some((active, open)), Some(path)) = (open, self.active()) else {
            self.say(NO_FILE, Vec::new());
            return Ok(());
        };
        let (start, end) = (active.selection.start, active.selection.end);
        // A selection to the start of a line has nothing of it.
        let last = match end.character == 0 && end.line > start.line {
            true => end.line,
            false => end.line + 1,
        };
        self.show(About {
            path,
            is_file: true,
            lines: Some((start.line as usize..last as usize, open.text.text().into())),
            since: None,
        })
    }

    /// The text of a state of the file `path`; `Err`: it is not kept, or it is no text.
    fn read(&self, was: Was, path: &str) -> Result<Option<String>, ()> {
        match was {
            Was::Absent => Ok(None),
            Was::NotKept => Err(()),
            Was::Text(id) => {
                let bytes = self.history.text(id).map_err(|_| ())?;
                let encoding = self.parts.paths.encoding_of(path);
                let file = text_file::decode_wanted(&bytes, encoding).map_err(|_| ())?;
                Ok(Some(file.text))
            }
        }
    }

    fn record(&self, number: u64) -> Option<Record> {
        let mut records = self.history.records().into_iter();
        records.find(|record| record.number == number)
    }

    /// The change of a file that a row stands for: the record and what it did; `None`: the row has no file of its own or
    /// is not there any more.
    fn change_of(&self, about: &About, node: &Node) -> Option<(Record, Change)> {
        let (number, path) = match node {
            Node::State(number) => {
                let states = self.history.states(&about.path);
                let state = states.into_iter().find(|state| {
                    let record = state.record.as_ref();
                    record.is_some_and(|record| record.number == *number)
                })?;
                (*number, state.path)
            }
            Node::File(number, path) => (*number, path.clone()),
            Node::First | Node::Record(_) | Node::Label(_) | Node::Since(..) => return None,
        };
        let record = self.record(number)?;
        let What::Files { changes, .. } = &record.what else {
            return None;
        };
        let change = changes.iter().find(|change| change.path == path)?.clone();
        Some((record, change))
    }

    /// The path a row is compared with, what it was then and when.
    fn state_of(
        &self,
        about: &About,
        node: &Node,
    ) -> Option<(String, String, Was, Option<Moment>)> {
        if *node == Node::First {
            let state = self.history.states(&about.path).pop()?;
            let was = state.record.is_none().then_some(state.was)?;
            return Some((about.path.clone(), state.path, was, None));
        }
        if let Node::Since(number, path) = node {
            let mut changes = self.history.since(*number).into_iter();
            let change = changes.find(|change| change.path == *path)?;
            let at = self.record(*number)?.at;
            return Some((path.clone(), path.clone(), change.before, Some(at)));
        }
        let (record, change) = self.change_of(about, node)?;
        let now = match node {
            Node::File(..) => change.path.clone(),
            _ => about.path.clone(),
        };
        Some((now, change.path, change.after, Some(record.at)))
    }

    /// Shows a text against another one or against a file as it is now.
    fn compare(&self, path: &str, old: Side, new: New) -> Result<(), ApiError> {
        let host = &self.parts.host;
        let mut arguments = vec![
            Argument::new(TITLE, old.0),
            Argument::new(TEXT, old.1.unwrap_or_default()),
            Argument::new(LANGUAGE, host.documents.language_of(path.to_owned())),
        ];
        match new {
            New::File => arguments.push(Argument::new(PATH, path.to_owned())),
            New::Text((title, text)) => arguments.extend([
                Argument::new(NEW_TITLE, title),
                Argument::new(NEW_TEXT, text.unwrap_or_default()),
            ]),
        }
        host.commands.execute(COMPARE_TEXT.into(), arguments)
    }

    /// Enter: the state against the file as it is now, where the differences can be taken back one by one.
    fn compare_with_now(&self, about: &About, node: &Node) -> Result<(), ApiError> {
        let Some((path, old_path, was, at)) = self.state_of(about, node) else {
            return Ok(());
        };
        let Ok(old) = self.read(was, &path) else {
            self.say(NO_TEXT, Vec::new());
            return Ok(());
        };
        let is_open = self.parts.store.get(&path).is_some();
        let new = match is_open || self.parts.paths.resolve(&path)?.is_file() {
            true => New::File,
            false => {
                let title = t!("local_history.title_gone", name = path.as_str());
                New::Text((title.into_owned(), None))
            }
        };
        self.compare(&path, (rows::title_of(&old_path, at), old), new)
    }

    /// What the change did: the file before it and after it.
    fn show_change(&self, about: &About, node: &Node) -> Result<(), ApiError> {
        if let Node::Since(..) = node {
            return self.compare_with_now(about, node);
        }
        let Some((record, change)) = self.change_of(about, node) else {
            return Ok(());
        };
        let read = |was| self.read(was, &change.path);
        let (Ok(before), Ok(after)) = (read(change.before), read(change.after)) else {
            self.say(NO_TEXT, Vec::new());
            return Ok(());
        };
        let path = change.path.as_str();
        let title = t!("local_history.title_before", name = path).into_owned();
        let new = (rows::title_of(path, Some(record.at)), after);
        self.compare(path, (title, before), New::Text(new))
    }

    /// What the files are to become: with `undo` what the change of the row did is taken back, else they are what they were
    /// after it.
    fn steps(&self, about: &About, node: &Node, undo: bool) -> Vec<Step> {
        let of = |changes: Vec<Change>| {
            let steps = changes.into_iter().map(|change| Step {
                path: change.path,
                to: change.before,
                from: Some(change.after),
            });
            steps.collect::<Vec<_>>()
        };
        match node {
            Node::Label(number) | Node::Record(number) if !undo => {
                // A label of a file has the state of the file at it.
                let files = self.history.after(*number, &about.path).into_iter();
                let steps = files.map(|(path, to)| Step {
                    path,
                    to,
                    from: None,
                });
                steps.collect()
            }
            Node::Record(number) => match self.record(*number).map(|record| record.what) {
                Some(What::Files { changes, .. }) => {
                    let changes = changes.into_iter();
                    let is_here = |change: &Change| {
                        webcyclone_core::local_history::is_in(&change.path, &about.path)
                    };
                    of(changes.filter(is_here).collect())
                }
                _ => Vec::new(),
            },
            Node::Label(_) => Vec::new(),
            // The name that it had is of the same change.
            Node::Since(number, path) => {
                let changes = self.history.since(*number);
                let row = changes.iter().find(|change| change.path == *path);
                let from = row.and_then(|change| renamed_from(&changes, change));
                back_to(row.into_iter().chain(from))
            }
            _ if undo => match self.change_of(about, node) {
                Some((_, mut change)) => {
                    // The file keeps the name it has now.
                    if let Node::State(_) = node {
                        change.path.clone_from(&about.path);
                    }
                    of(vec![change])
                }
                None => Vec::new(),
            },
            _ => {
                let state = self.state_of(about, node).into_iter();
                let steps = state.map(|(path, _, to, _)| Step {
                    path,
                    to,
                    from: None,
                });
                steps.collect()
            }
        }
    }

    /// The last message to an agent; without one the person is told so.
    fn turn(&self) -> Option<Record> {
        let turn = self.history.last_turn();
        if turn.is_none() {
            self.say(NO_TURN, Vec::new());
        }
        turn
    }

    /// Changes the files, after a question unless it is one text that undo takes back.
    async fn revert(&self, command: &str, steps: Vec<Step>) -> Result<(), ApiError> {
        let plan = self.files().plan(steps.clone())?;
        if plan.count() == 0 {
            self.say_skipped(&plan.skipped);
            if plan.skipped.is_empty() {
                self.say(NOTHING_TO_DO, Vec::new());
            }
            return Ok(());
        }
        if !plan.is_simple() {
            self.lock().pending = steps;
            let texts = vec![
                told("count", plan.count()),
                told("gone", plan.gone()),
                told("skipped", plan.skipped.len()),
            ];
            let sure = vec![Argument::new(SURE, "yes")];
            let dialogs = &self.parts.host.dialogs;
            return dialogs.confirm(ASK_TO_REVERT.into(), texts, sure);
        }
        self.make(command, plan).await
    }

    async fn make(&self, command: &str, plan: Plan) -> Result<(), ApiError> {
        let (count, skipped) = (plan.count(), plan.skipped.clone());
        self.files().make(command, plan).await?;
        self.say(REVERTED, vec![told("count", count)]);
        self.say_skipped(&skipped);
        Ok(())
    }

    fn say_skipped(&self, skipped: &[String]) {
        if let Some(first) = skipped.first() {
            let more = skipped.len() - 1;
            self.say(SKIPPED, vec![told("first", first), told("more", more)]);
        }
    }

    async fn do_it(&self, command: &str, args: &[Argument]) -> Result<(), ApiError> {
        let host = &self.parts.host;
        let (about, selected) = {
            let shown = self.lock();
            (shown.about.clone(), shown.selected.clone())
        };
        let element = text_of(args, ELEMENT).map(str::to_owned);
        let row = || {
            let id = element.clone().or(selected);
            id.and_then(|id| Node::of(&id))
        };
        match command {
            TOGGLE_WINDOW => host.tool_windows.toggle(WINDOW.into()),
            SHOW => self.show_of(element.as_deref()),
            SHOW_PROJECT => self.show(About::default()),
            SHOW_SELECTION => self.show_selection(),
            PUT_LABEL => {
                let dialogs = &host.dialogs;
                dialogs.ask_text(LABEL_NAME.into(), String::new(), None, Vec::new())
            }
            PUT_LABEL_AS => {
                let name = text_of(args, TEXT).unwrap_or_default().trim();
                if name.is_empty() {
                    let says = Some(message("local_history.no_name"));
                    let dialogs = &host.dialogs;
                    return dialogs.ask_text(LABEL_NAME.into(), String::new(), says, Vec::new());
                }
                self.history.label(name);
                Ok(())
            }
            BEGIN_TURN => {
                let words = text_of(args, TEXT).unwrap_or_default();
                self.history.turn(&rows::one_line(words));
                Ok(())
            }
            SHOW_TURN => {
                // What the agent wrote just now is among them, whatever the system has told of it.
                self.history.look().await;
                self.turn().map_or(Ok(()), |turn| {
                    self.show(About {
                        since: Some(turn.number),
                        ..About::default()
                    })
                })
            }
            UNDO_TURN => {
                self.history.look().await;
                match self.turn() {
                    Some(turn) => {
                        let changes = self.history.since(turn.number);
                        self.revert(command, back_to(&changes)).await
                    }
                    None => Ok(()),
                }
            }
            LOOK_AGAIN => {
                self.history.look().await;
                Ok(())
            }
            CLEAR => {
                let sure = vec![Argument::new(SURE, "yes")];
                host.dialogs.confirm(ASK_TO_CLEAR.into(), Vec::new(), sure)
            }
            DO_CLEAR => {
                self.history.clear().await;
                Ok(())
            }
            COMPARE => row().map_or(Ok(()), |node| self.compare_with_now(&about, &node)),
            SHOW_CHANGE => row().map_or(Ok(()), |node| self.show_change(&about, &node)),
            REVERT | UNDO => match row() {
                Some(node) => {
                    let steps = self.steps(&about, &node, command == UNDO);
                    self.revert(command, steps).await
                }
                None => Ok(()),
            },
            DO_REVERT => {
                let steps = std::mem::take(&mut self.lock().pending);
                let plan = self.files().plan(steps)?;
                self.make(command, plan).await
            }
            _ => Err(unexpected(command)),
        }
    }

    /// What the window has, under one row that says whose history it is.
    fn first_level(&self) -> Vec<TreeNode> {
        let about = self.lock().about.clone();
        if let Some(record) = about.since.and_then(|number| self.record(number)) {
            return vec![TreeNode {
                id: ABOUT.into(),
                expandable: true,
                expanded: true,
                ..rows::of_a_turn(&record, now())
            }];
        }
        let root = self.parts.paths.root();
        let name = match about.path.rsplit('/').next() {
            Some(name) if !name.is_empty() => name.to_owned(),
            _ => root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        };
        let detail = about.lines.as_ref().map(|(lines, _)| {
            t!(
                "local_history.lines",
                from = lines.start + 1,
                to = lines.end
            )
            .into_owned()
        });
        let icon = match about.is_file {
            true => Icon::File(about.path.clone()),
            false => Icon::Directory,
        };
        vec![TreeNode {
            detail: detail.or_else(|| about.path.contains('/').then(|| about.path.clone())),
            icon: Some(icon),
            expandable: true,
            expanded: true,
            path: Some(about.path).filter(|path| !path.is_empty()),
            ..TreeNode::new(ABOUT, name)
        }]
    }

    fn rows(&self) -> Vec<TreeNode> {
        let about = self.lock().about.clone();
        let records = self.history.records();
        let mut rows = match (about.is_file, about.since) {
            (_, Some(number)) => rows::since(number, &self.history.since(number)),
            (false, None) => rows::of_a_directory(&records, &about.path, now()),
            (true, None) => {
                let mut states = self.history.states(&about.path);
                if let Some((lines, text)) = about.lines {
                    states.truncate(STATES_OF_A_SELECTION);
                    let texts = states
                        .iter()
                        .map(|state| self.read(state.was, &about.path).ok().flatten());
                    let texts: Vec<Option<String>> = texts.collect();
                    let mut changed = selection::changed_at(&text, lines, &texts).into_iter();
                    states.retain(|_| changed.next() == Some(true));
                }
                rows::of_a_file(&states, &records, now())
            }
        };
        let says = match self.history.condition() {
            Condition::Off => Some(message("local_history.off")),
            Condition::Looks => Some(message("local_history.looks")),
            Condition::Elsewhere => Some(message("local_history.elsewhere")),
            Condition::Failed(why) => Some(message("local_history.failed").with("why", why)),
            Condition::Ready if rows.is_empty() && about.since.is_some() => {
                Some(message("local_history.nothing_since"))
            }
            Condition::Ready if rows.is_empty() => Some(message("local_history.nothing")),
            Condition::Ready => None,
        };
        if let Some(says) = says {
            rows.insert(0, TreeNode::new("condition", Label::Message(says)));
        }
        rows
    }

    fn children(&self, parent: &str) -> Vec<TreeNode> {
        if parent == ABOUT {
            return self.rows();
        }
        let Some(Node::Record(number)) = Node::of(parent) else {
            return Vec::new();
        };
        let directory = self.lock().about.path.clone();
        let record = self.record(number);
        record.map_or_else(Vec::new, |record| rows::files_of(&record, &directory))
    }
}

/// What takes the changes back, whatever the files are by now.
fn back_to<'a>(changes: impl IntoIterator<Item = &'a Change>) -> Vec<Step> {
    let steps = changes.into_iter().map(|change| Step {
        path: change.path.clone(),
        to: change.before,
        from: None,
    });
    steps.collect()
}

/// The id of the row above all the others.
const ABOUT: &str = "about";

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { self.do_it(&command, &args).await })
    }
}

impl ToolWindowHandler for Handler {
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            match (window == WINDOW, parent) {
                (false, _) => Err(unexpected(&window)),
                (true, None) => Ok(self.first_level()),
                (true, Some(parent)) => Ok(self.children(&parent)),
            }
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(&window))))
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(&window))))
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(&window))))
    }

    fn form(&self, window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(&window))))
    }

    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let done = match event {
            ToolWindowEvent::Selected(id) => {
                self.lock().selected = Some(id);
                Ok(())
            }
            ToolWindowEvent::Activated(id) => {
                let about = self.lock().about.clone();
                let node = Node::of(&id);
                node.map_or(Ok(()), |node| self.compare_with_now(&about, &node))
            }
            _ => Ok(()),
        };
        Box::pin(std::future::ready(done))
    }
}

fn unexpected(what: &str) -> ApiError {
    ApiError {
        code: "local-history.unexpected-call".into(),
        place: what.into(),
        message: "the plugin has no such command or window".into(),
        expected: "a command or the window of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}
