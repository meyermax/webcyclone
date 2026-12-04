//! The plugin of the example: what a third-party plugin is to the core, its handlers in Rust instead of in
//! WASM. A table of a million rows, a form of its filter and a tree with check boxes.

use std::{
    collections::BTreeSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use webcyclone_core::api::{
    BoxFuture, Handlers, Host, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::{Contribution, Manifest, StringResource},
    texts::{Label, Message, MessageArgument},
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        CellIcon, CellKind, ChoiceField, ContentKind, Dock, FieldChoice, FieldKind, FormContent,
        FormField, FormSubmit, ListItem, NumberField, TableCell, TableColumn, TableContent,
        TablePage, TableRow, TableSort, TextField, ToolWindow, ToolWindowEvent, TreeNode,
    },
    values::{Value, ValueKind},
};

pub const TABLE: &str = "acme.rows.table";
pub const FILTER: &str = "acme.rows.filter";
pub const TASKS: &str = "acme.rows.tasks";
pub const TOGGLE_TABLE: &str = "acme.rows.toggle-table";
pub const TOGGLE_FILTER: &str = "acme.rows.toggle-filter";
pub const TOGGLE_TASKS: &str = "acme.rows.toggle-tasks";
const APPLY: &str = "acme.rows.apply";

const STRINGS: &str = r#"name = "Rows"
[windows]
table = "Rows"
filter = "Filter"
tasks = "Tasks"
[columns]
done = "Done"
name = "Name"
size = "Size, KiB"
state = "State"
path = "Path"
[states]
running = "Running"
stopped = "Stopped"
failed = "Failed"
[fields]
pattern = "Pattern"
pattern-hint = "A regular expression of the name"
pattern-placeholder = "TODO|FIXME"
limit = "At most"
done = "Show done"
severity = "Severity"
warning = "Warning"
error = "Error"
apply = "Apply"
not-found = "No row has %{pattern} in its name"
[tasks]
build = "Build the project"
"#;

/// What the table has: so many rows; each page answers after this long, as a plugin in WASM that works.
pub struct Rows {
    host: Host,
    total: AtomicU64,
    /// Of every page but the first, in milliseconds.
    delay: AtomicU64,
    done: Mutex<BTreeSet<String>>,
    pattern: Mutex<String>,
}

pub fn plugin(host: Host, total: u32) -> (Plugin, Arc<Rows>) {
    let rows = Arc::new(Rows {
        host,
        total: AtomicU64::new(u64::from(total)),
        delay: AtomicU64::new(0),
        done: Mutex::new(["row-1", "row-4"].map(str::to_owned).into()),
        pattern: Mutex::new("TODO".into()),
    });
    let column = |id: &str, kind, sortable, width| TableColumn {
        id: id.into(),
        title_key: format!("columns.{id}"),
        kind,
        width,
        sortable,
    };
    let table = ContentKind::Table(TableContent {
        columns: vec![
            column("done", CellKind::Check, false, None),
            column("name", CellKind::Text, true, Some(180)),
            column("size", CellKind::Number, true, Some(110)),
            column("state", CellKind::Icon, false, None),
            column("path", CellKind::Text, false, None),
        ],
    });
    let window = |id: &str, title: &str, toggle: &str, location, content| -> Contribution {
        ToolWindow {
            id: id.into(),
            title_key: format!("windows.{title}"),
            location,
            icon: None,
            toggle_command: toggle.into(),
            content,
            open_at_start: true,
            actions: Vec::new(),
        }
        .into()
    };
    let command = |id: &str, parameters| -> Contribution {
        Command {
            id: id.into(),
            title_key: "name".into(),
            condition: None,
            parameters,
        }
        .into()
    };
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    let contributions = vec![
        command(TOGGLE_TABLE, Vec::new()),
        command(TOGGLE_FILTER, Vec::new()),
        command(TOGGLE_TASKS, Vec::new()),
        command(
            APPLY,
            vec![
                parameter("pattern", ValueKind::Text, true),
                parameter("limit", ValueKind::Integer, false),
                parameter("done", ValueKind::Boolean, false),
                parameter("severity", ValueKind::Text, false),
            ],
        ),
        window(TABLE, "table", TOGGLE_TABLE, Dock::Bottom, table),
        window(
            FILTER,
            "filter",
            TOGGLE_FILTER,
            Dock::Right,
            ContentKind::Form,
        ),
        window(TASKS, "tasks", TOGGLE_TASKS, Dock::Left, ContentKind::Tree),
    ];
    let plugin = Plugin {
        manifest: Manifest {
            id: "acme.rows".into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: "0.4.0".into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml: STRINGS.into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(rows.clone()),
            tool_window_handler: Some(rows.clone()),
            ..Handlers::default()
        },
    };
    (plugin, rows)
}

impl Rows {
    pub fn set_total(&self, total: u32) {
        self.total.store(u64::from(total), Ordering::Relaxed);
        let _ = self.host.tool_windows.refresh(TABLE.into(), None);
    }

    /// Every page but the first answers after this long.
    pub fn set_delay(&self, delay: Duration) {
        self.delay
            .store(delay.as_millis() as u64, Ordering::Relaxed);
    }
}

fn unexpected(what: &str) -> ApiError {
    ApiError::new(
        "acme.unexpected",
        what,
        "nothing of the kind",
        "a request of the kind of the window",
        "ask for what the window has",
    )
}

impl CommandHandler for Rows {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let windows = &self.host.tool_windows;
            match command.as_str() {
                TOGGLE_TABLE => windows.toggle(TABLE.into()),
                TOGGLE_FILTER => windows.toggle(FILTER.into()),
                TOGGLE_TASKS => windows.toggle(TASKS.into()),
                APPLY => {
                    let pattern = args.iter().find_map(|arg| match (&*arg.name, &arg.value) {
                        ("pattern", Value::Text(pattern)) => Some(pattern.clone()),
                        _ => None,
                    });
                    *self.pattern.lock().unwrap() = pattern.unwrap_or_default();
                    windows.refresh(FILTER.into(), None)?;
                    windows.refresh(TABLE.into(), None)
                }
                _ => Err(unexpected(&command)),
            }
        })
    }
}

impl ToolWindowHandler for Rows {
    fn tree_children(
        &self,
        _: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            let node = |id: &str, label: Label, check, expandable| TreeNode {
                check,
                expandable,
                expanded: expandable,
                ..TreeNode::new(id, label)
            };
            let data = |text: &str| Label::Data(text.into());
            Ok(match parent.as_deref() {
                None => vec![
                    node(
                        "build",
                        Label::Message(Message::new("tasks.build")),
                        Some(true),
                        true,
                    ),
                    node("lint", data("Lint the sources"), Some(false), false),
                    node("release", data("Release 1.2.0"), None, false),
                ],
                Some("build") => vec![
                    node("build/web", data("packages/web"), Some(true), false),
                    node("build/api", data("packages/api"), Some(false), false),
                ],
                Some(_) => Vec::new(),
            })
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
        _: String,
        sort: Option<TableSort>,
        first: u32,
        count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        let total = self.total.load(Ordering::Relaxed) as u32;
        let delay = self.delay.load(Ordering::Relaxed);
        let done = self.done.lock().unwrap().clone();
        let pattern = self.pattern.lock().unwrap().clone();
        Box::pin(async move {
            if first > 0 && delay > 0 {
                // A plugin that works on its thread: the window does not wait for it.
                std::thread::sleep(Duration::from_millis(delay));
            }
            let descending = sort.is_some_and(|sort| sort.descending);
            let end = first.saturating_add(count).min(total);
            let rows = (first..end).map(|index| {
                let number = if descending { total - 1 - index } else { index };
                let id = format!("row-{number}");
                let state = ["running", "stopped", "failed"][number as usize % 3];
                let icon = match state {
                    "running" => Icon::Action(ActionIcon::Run),
                    "stopped" => Icon::Action(ActionIcon::Stop),
                    _ => Icon::Severity(webcyclone_core::api::diagnostics::Severity::Error),
                };
                TableRow {
                    cells: vec![
                        TableCell::Check(done.contains(&id)),
                        TableCell::Label(Label::Data(format!("{pattern} {number}"))),
                        TableCell::Number(f64::from(number) * 12.5),
                        TableCell::Icon(CellIcon {
                            icon,
                            label: Label::Message(Message::new(format!("states.{state}"))),
                        }),
                        TableCell::Label(Label::Data(format!(
                            "src/module-{}/file-{number}.ts",
                            number % 17
                        ))),
                    ],
                    id,
                }
            });
            Ok(TablePage {
                total,
                first,
                rows: rows.collect(),
            })
        })
    }

    fn form(&self, _: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        let pattern = self.pattern.lock().unwrap().clone();
        Box::pin(async move {
            let field = |id: &str, kind| FormField {
                id: id.into(),
                label_key: format!("fields.{id}"),
                description_key: None,
                required: false,
                kind,
                error: None,
            };
            let choice = |value: &str| FieldChoice {
                value: value.into(),
                label: Label::Message(Message::new(format!("fields.{value}"))),
            };
            let not_found = Label::Message(Message {
                key: "fields.not-found".into(),
                arguments: vec![MessageArgument {
                    name: "pattern".into(),
                    value: "XXX".into(),
                }],
            });
            Ok(FormContent {
                fields: vec![
                    FormField {
                        required: true,
                        description_key: Some("fields.pattern-hint".into()),
                        error: (pattern == "XXX").then_some(not_found),
                        ..field(
                            "pattern",
                            FieldKind::Text(TextField {
                                value: pattern,
                                placeholder_key: Some("fields.pattern-placeholder".into()),
                            }),
                        )
                    },
                    field(
                        "limit",
                        FieldKind::Number(NumberField {
                            value: Some(200.),
                            min: Some(1.),
                            max: Some(1e6),
                            integer: true,
                        }),
                    ),
                    field("done", FieldKind::Check(true)),
                    field(
                        "severity",
                        FieldKind::Choice(ChoiceField {
                            value: Some("warning".into()),
                            choices: vec![choice("warning"), choice("error")],
                        }),
                    ),
                ],
                submit: FormSubmit {
                    title_key: "fields.apply".into(),
                    command: APPLY.into(),
                },
            })
        })
    }

    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if let ToolWindowEvent::Checked(change) = event
                && change.cell.is_some()
            {
                let mut done = self.done.lock().unwrap();
                match change.checked {
                    true => done.insert(change.element),
                    false => done.remove(&change.element),
                };
            }
            Ok(())
        })
    }
}
