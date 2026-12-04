//! A plugin whose answers a test writes down beforehand.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

use webcyclone_core::{
    Registry,
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        icons::{ActionIcon, Icon},
        manifest::{Contribution, Manifest, StringResource},
        texts::{Label, Message},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            CellIcon, CellKind, ContentKind, Dock, FormContent, ListItem, TableCell, TableColumn,
            TableContent, TablePage, TableRow, TableSort, ToolWindow, ToolWindowEvent, ToolWindows,
            TreeNode,
        },
        values::Value,
    },
};

pub const TREE: &str = "sample.tree";
pub const LIST: &str = "sample.list";
pub const TEXT: &str = "sample.text";
pub const TABLE: &str = "sample.table";
pub const FORM: &str = "sample.form";
/// The command of the button of the form.
pub const APPLY: &str = "sample.apply";

/// The command the windows name.
pub const TOGGLE: &str = "sample.toggle";

/// The top level of a tree, where a parent is expected.
pub const TOP: &str = "";

pub fn tool_window(id: &str, location: Dock, content: ContentKind) -> ToolWindow {
    ToolWindow {
        id: id.into(),
        title_key: id.replace("sample.", "tool_windows."),
        location,
        icon: None,
        toggle_command: TOGGLE.into(),
        content,
        open_at_start: true,
        actions: Vec::new(),
    }
}

/// The same window with a command of its own that shows and hides it, as a real plugin has.
pub fn toggled(window: ToolWindow) -> ToolWindow {
    let name = window.id.trim_start_matches("sample.");
    ToolWindow {
        toggle_command: format!("{TOGGLE}-{name}"),
        ..window
    }
}

pub fn tree() -> ToolWindow {
    tool_window(TREE, Dock::Left, ContentKind::Tree)
}

pub fn list() -> ToolWindow {
    tool_window(LIST, Dock::Right, ContentKind::List)
}

pub fn text() -> ToolWindow {
    tool_window(TEXT, Dock::Bottom, ContentKind::Text)
}

/// The name of a row, its size, a check box and its state; the name and the size sort.
pub fn table() -> ToolWindow {
    let column = |id: &str, kind, sortable| TableColumn {
        id: id.into(),
        title_key: format!("columns.{id}"),
        kind,
        width: None,
        sortable,
    };
    let content = ContentKind::Table(TableContent {
        columns: vec![
            column("name", CellKind::Text, true),
            column("size", CellKind::Number, true),
            column("done", CellKind::Check, false),
            column("state", CellKind::Icon, false),
        ],
    });
    tool_window(TABLE, Dock::Bottom, content)
}

pub fn form() -> ToolWindow {
    tool_window(FORM, Dock::Right, ContentKind::Form)
}

/// How the handler of a table answers.
#[derive(Clone, Debug)]
pub enum Rows {
    /// So many rows `row-<n>`: the name `row <n>`, the size `n * 1000`, checked when `n` is even, the state a
    /// text of the resources.
    Count(u32),
    /// The first page, then nothing.
    FirstOnly(u32),
    /// Never.
    Hang,
    Error(&'static str),
    /// A page that starts elsewhere than asked.
    Garbage,
}

/// The rows from `first` on, in the order of `sort`: by the name or the size, which is the same order.
pub fn rows(total: u32, sort: Option<&TableSort>, first: u32, count: u32) -> TablePage {
    let descending = sort.is_some_and(|sort| sort.descending);
    let end = first.saturating_add(count).min(total);
    let rows = (first..end).map(|index| {
        let number = if descending { total - 1 - index } else { index };
        TableRow {
            id: format!("row-{number}"),
            cells: vec![
                TableCell::Label(Label::Data(format!("row {number}"))),
                TableCell::Number(f64::from(number) * 1000.),
                TableCell::Check(number % 2 == 0),
                TableCell::Icon(CellIcon {
                    icon: Icon::Action(ActionIcon::Run),
                    label: Label::Message(Message::new("states.running")),
                }),
            ],
        }
    });
    TablePage {
        total,
        first,
        rows: rows.collect(),
    }
}

/// How a handler behaves.
#[derive(Clone, Debug)]
pub enum Answer {
    /// Ids, the ones that end with `/` can be expanded. The lines of a text.
    Content(Vec<String>),
    Error(&'static str),
    Panic,
    /// Never answers.
    Hang,
    /// Tree nodes as they are.
    Nodes(Vec<TreeNode>),
}

impl Answer {
    pub fn content(lines: &[&str]) -> Self {
        Self::Content(lines.iter().map(|line| (*line).to_owned()).collect())
    }

    async fn give(self) -> Result<Vec<String>, ApiError> {
        match self {
            Self::Content(lines) => Ok(lines),
            Self::Nodes(nodes) => Ok(nodes.into_iter().map(|node| node.id).collect()),
            Self::Error(message) => Err(failed(message)),
            Self::Panic => panic!("the sample panics"),
            Self::Hang => std::future::pending().await,
        }
    }
}

#[derive(Default)]
pub struct Sample {
    /// By the window and the parent.
    answers: Mutex<HashMap<(String, String), Answer>>,
    /// How events are handled when not at once.
    pub events: Mutex<Option<Answer>>,
    /// How the rows of a table are given.
    pub rows: Mutex<Option<Rows>>,
    /// The form the plugin gives, or why it does not.
    pub form: Mutex<Option<Result<FormContent, &'static str>>>,
    log: Mutex<Vec<String>>,
    /// The commands that were run.
    commands: Mutex<Vec<String>>,
    /// For the commands that show and hide the windows.
    service: Mutex<Option<Arc<dyn ToolWindows>>>,
}

impl Sample {
    pub fn set(&self, window: &str, parent: &str, answer: Answer) {
        let key = (window.to_owned(), parent.to_owned());
        self.answers.lock().unwrap().insert(key, answer);
    }

    /// What the core asked for since the last time: `tree <parent>`, `list`, `text`, and the events.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    /// The commands that were run since the last time.
    pub fn take_commands(&self) -> Vec<String> {
        std::mem::take(&mut self.commands.lock().unwrap())
    }

    pub fn set_service(&self, service: Arc<dyn ToolWindows>) {
        *self.service.lock().unwrap() = Some(service);
    }

    fn log(&self, entry: String) {
        self.log.lock().unwrap().push(entry);
    }

    fn answer(&self, window: String, parent: &str) -> Answer {
        let answers = self.answers.lock().unwrap();
        let answer = answers.get(&(window, parent.to_owned())).cloned();
        answer.unwrap_or(Answer::Content(Vec::new()))
    }
}

/// A command that does nothing.
pub fn command(id: String) -> Contribution {
    Command {
        id,
        title_key: "plugin.name".into(),
        condition: None,
        parameters: Vec::new(),
    }
    .into()
}

/// For the tool windows that are contributed after everything was withdrawn.
pub fn contribute_toggle(registry: &Registry) {
    let toggle = command(TOGGLE.into());
    registry.contribute("sample", toggle).unwrap();
}

pub fn plugin(sample: Arc<Sample>, mut contributions: Vec<Contribution>) -> Plugin {
    let windows = contributions
        .iter()
        .filter_map(|contribution| match contribution {
            Contribution::ToolWindow(window) => Some(window.toggle_command.clone()),
            _ => None,
        });
    let mut commands: BTreeSet<_> = windows.collect();
    if commands.is_empty() {
        commands.insert(TOGGLE.into());
    }
    contributions.extend(commands.into_iter().map(command));
    Plugin {
        manifest: Manifest {
            id: "sample".into(),
            name_key: "plugin.name".into(),
            version: "0.1.0".into(),
            api_version: "0.4.0".into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("sample.en.toml").into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Commands(sample.clone()))),
            tool_window_handler: Some(sample),
            ..Handlers::default()
        },
    }
}

/// `sample.toggle` does nothing: the tests show and hide those windows themselves. The command of a
/// window made by [`toggled`] toggles it, as the plugin of a real window does.
struct Commands(Arc<Sample>);

impl CommandHandler for Commands {
    /// Written down with the node it got, if any: `sample.run b` (docs/decisions/0060).
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        let element = args.iter().find(|arg| arg.name == webcyclone_core::ELEMENT);
        let entry = match element.map(|arg| &arg.value) {
            Some(Value::Text(element)) => {
                format!("{command} {element}")
            }
            // The button of a form: its arguments, `sample.apply pattern=TODO limit=200`.
            _ if command == APPLY => {
                let arguments = args.iter().map(|arg| {
                    let value = match &arg.value {
                        Value::Text(text) => text.clone(),
                        Value::Integer(number) => number.to_string(),
                        Value::Number(number) => format!("{number:?}"),
                        Value::Boolean(value) => value.to_string(),
                        Value::Texts(texts) => texts.join(","),
                    };
                    format!(" {}={value}", arg.name)
                });
                format!("{command}{}", arguments.collect::<String>())
            }
            _ => command.clone(),
        };
        self.0.commands.lock().unwrap().push(entry);
        let window = command.strip_prefix(&format!("{TOGGLE}-"));
        let service = self.0.service.lock().unwrap().clone();
        let done = match (window, service) {
            (Some(window), Some(service)) => service.toggle(format!("sample.{window}")),
            _ => Ok(()),
        };
        Box::pin(std::future::ready(done))
    }
}

impl ToolWindowHandler for Sample {
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            let parent = parent.unwrap_or_default();
            self.log(format!("tree {parent}").trim_end().to_owned());
            let answer = self.answer(window, &parent);
            if let Answer::Nodes(nodes) = answer {
                return Ok(nodes);
            }
            let nodes = answer.give().await?;
            let nodes = nodes.into_iter().map(|id| TreeNode {
                expandable: id.ends_with('/'),
                ..TreeNode::new(id.clone(), label(&id))
            });
            Ok(nodes.collect())
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move {
            self.log("list".to_owned());
            let answer = self.answer(window, TOP);
            // The label and the check box of a node, as an item.
            if let Answer::Nodes(nodes) = answer {
                let items = nodes.into_iter().map(|node| ListItem {
                    check: node.check,
                    ..ListItem::new(node.id, node.label)
                });
                return Ok(items.collect());
            }
            let items = answer.give().await?;
            let items = items
                .into_iter()
                .map(|id| ListItem::new(id.clone(), label(&id)));
            Ok(items.collect())
        })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            self.log("text".to_owned());
            Ok(self.answer(window, TOP).give().await?.join("\n"))
        })
    }

    fn table_rows(
        &self,
        _window: String,
        sort: Option<TableSort>,
        first: u32,
        count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        let by = match &sort {
            Some(sort) if sort.descending => format!(" by {} descending", sort.by),
            Some(sort) => format!(" by {}", sort.by),
            None => String::new(),
        };
        self.log(format!("rows {first} {count}{by}"));
        let answer = self.rows.lock().unwrap().clone();
        Box::pin(async move {
            match answer.unwrap_or(Rows::Count(0)) {
                Rows::Count(total) => Ok(rows(total, sort.as_ref(), first, count)),
                Rows::FirstOnly(total) if first == 0 => {
                    Ok(rows(total, sort.as_ref(), first, count))
                }
                Rows::FirstOnly(_) | Rows::Hang => std::future::pending().await,
                Rows::Error(message) => Err(failed(message)),
                Rows::Garbage => Ok(rows(1_000, sort.as_ref(), first + 1, count)),
            }
        })
    }

    fn form(&self, _window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        self.log("form".to_owned());
        let answer = self.form.lock().unwrap().clone();
        Box::pin(async move {
            match answer {
                Some(Ok(form)) => Ok(form),
                Some(Err(message)) => Err(failed(message)),
                None => std::future::pending().await,
            }
        })
    }

    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            self.log(match event {
                ToolWindowEvent::Expanded(id) => format!("expanded {id}"),
                ToolWindowEvent::Selected(id) => format!("selected {id}"),
                ToolWindowEvent::Activated(id) => format!("activated {id}"),
                ToolWindowEvent::Checked(change) => {
                    let cell = change.cell.map_or(String::new(), |cell| format!(" {cell}"));
                    format!("checked {}{cell} {}", change.element, change.checked)
                }
            });
            let answer = self.events.lock().unwrap().clone();
            if let Some(answer) = answer {
                answer.give().await?;
            }
            Ok(())
        })
    }
}

/// What the sample says when it does not work.
fn failed(message: &str) -> ApiError {
    ApiError {
        code: "sample.failed".into(),
        place: "plugin sample".into(),
        message: message.into(),
        expected: "a plugin that works".into(),
        fix: "write another answer".into(),
        source: None,
    }
}

/// The label is not the id.
fn label(id: &str) -> String {
    let name = id.trim_end_matches('/');
    name.rsplit('/').next().unwrap_or(name).to_owned()
}
