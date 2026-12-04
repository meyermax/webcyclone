//! PL-9, AR-4, AR-5, REL-1: the table and the form of a third-party plugin in the application put together.
//! The plugins are data and handlers registered as `TrustLevel::ThirdParty`, as the host registers a plugin
//! that runs in WASM: `acme.rows` gives a table of many rows and a form of its filter, `acme.stuck` never
//! answers for its table and panics for its form. They need no built-in plugin (AR-1).

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use gpui_kit::{Role, TestAppContext, test::TestWindowExt as _};
use webcyclone_app::Startup;
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        texts::Label,
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            CellKind, ContentKind, Dock, FieldKind, FormContent, FormField, FormSubmit, ListItem,
            NumberField, TableCell, TableColumn, TableContent, TablePage, TableRow, TableSort,
            TextField, ToolWindow, ToolWindowEvent, TreeNode,
        },
        values::{Value, ValueKind},
    },
};
use webcyclone_ui::{TABLE_HEADER_ID, tool_window_element_id};

use crate::support::{FILE, Profile, Running};

const TABLE: &str = "acme.rows.table";
const FILTER: &str = "acme.rows.filter";
const TOGGLE_TABLE: &str = "acme.rows.toggle-table";
const TOGGLE_FILTER: &str = "acme.rows.toggle-filter";
const APPLY: &str = "acme.rows.apply";

const STUCK_TABLE: &str = "acme.stuck.table";
const STUCK_FORM: &str = "acme.stuck.form";
const STUCK_TOGGLE_TABLE: &str = "acme.stuck.toggle-table";
const STUCK_TOGGLE_FORM: &str = "acme.stuck.toggle-form";

const STRINGS: &str = "name = \"Rows\"\n\
    table = \"Rows\"\n\
    filter = \"Filter of Rows\"\n\
    apply = \"Apply\"\n\
    [columns]\nname = \"Name\"\nsize = \"Size\"\ndone = \"Done\"\n\
    [fields]\npattern = \"Pattern\"\nlimit = \"At most\"\n";

fn with_rows(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let plugins = [Rows::plugin(host.clone()), Stuck::plugin(host.clone())];
    let problems: Vec<ApiError> = plugins
        .into_iter()
        .filter_map(|plugin| registry.register(plugin, TrustLevel::ThirdParty).err())
        .collect();
    assert!(problems.is_empty(), "{problems:?}");
    problems
}

fn start(cx: &TestAppContext) -> Running {
    let profile = Profile::new();
    let startup = Startup {
        register_plugins: with_rows,
        ..profile.startup()
    };
    profile.start_with(startup, cx)
}

fn manifest(id: &str, contributions: Vec<Contribution>) -> Manifest {
    Manifest {
        id: id.into(),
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
    }
}

fn command(id: &str, parameters: Vec<Parameter>) -> Contribution {
    Command {
        id: id.into(),
        title_key: "name".into(),
        condition: None,
        parameters,
    }
    .into()
}

fn window(id: &str, toggle: &str, content: ContentKind) -> Contribution {
    ToolWindow {
        id: id.into(),
        title_key: "table".into(),
        location: Dock::Bottom,
        icon: None,
        toggle_command: toggle.into(),
        content,
        open_at_start: false,
        actions: Vec::new(),
    }
    .into()
}

fn columns() -> ContentKind {
    let column = |id: &str, kind| TableColumn {
        id: id.into(),
        title_key: format!("columns.{id}"),
        kind,
        width: None,
        sortable: true,
    };
    ContentKind::Table(TableContent {
        columns: vec![
            column("name", CellKind::Text),
            column("size", CellKind::Number),
            column("done", CellKind::Check),
        ],
    })
}

fn unexpected(window: &str) -> ApiError {
    ApiError::new(
        "acme.unexpected",
        format!("tool window {window}"),
        "no such content",
        "a request of the kind of the window",
        "ask for what the window has",
    )
}

/// A table of `limit` rows named by the pattern of the filter, the rows that are done, and the form of the
/// filter.
struct Rows {
    host: Host,
    filter: Mutex<(String, u32)>,
    done: Mutex<BTreeSet<String>>,
}

impl Rows {
    fn plugin(host: Host) -> Plugin {
        let rows = Arc::new(Self {
            host,
            filter: Mutex::new(("TODO".into(), 100_000)),
            done: Mutex::default(),
        });
        let parameter = |name: &str, kind, required| Parameter {
            name: name.into(),
            kind,
            required,
        };
        let contributions = vec![
            command(TOGGLE_TABLE, Vec::new()),
            command(TOGGLE_FILTER, Vec::new()),
            command(
                APPLY,
                vec![
                    parameter("pattern", ValueKind::Text, true),
                    parameter("limit", ValueKind::Integer, false),
                ],
            ),
            window(TABLE, TOGGLE_TABLE, columns()),
            window(FILTER, TOGGLE_FILTER, ContentKind::Form),
        ];
        Plugin {
            manifest: manifest("acme.rows", contributions),
            handlers: Handlers {
                command_handler: Some(rows.clone()),
                tool_window_handler: Some(rows),
                ..Handlers::default()
            },
        }
    }
}

impl CommandHandler for Rows {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE_TABLE => self.host.tool_windows.toggle(TABLE.into()),
                TOGGLE_FILTER => self.host.tool_windows.toggle(FILTER.into()),
                APPLY => {
                    let mut filter = self.filter.lock().unwrap();
                    for argument in args {
                        match (argument.name.as_str(), argument.value) {
                            ("pattern", Value::Text(pattern)) => filter.0 = pattern,
                            ("limit", Value::Integer(limit)) => filter.1 = limit as u32,
                            _ => {}
                        }
                    }
                    self.host.tool_windows.refresh(TABLE.into(), None)
                }
                _ => Err(unexpected(&command)),
            }
        })
    }
}

impl ToolWindowHandler for Rows {
    fn tree_children(
        &self,
        window: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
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
        Box::pin(async move {
            let (pattern, total) = self.filter.lock().unwrap().clone();
            let done = self.done.lock().unwrap().clone();
            let descending = sort.is_some_and(|sort| sort.descending);
            let end = first.saturating_add(count).min(total);
            let rows = (first..end).map(|index| {
                let number = if descending { total - 1 - index } else { index };
                let id = format!("row-{number}");
                TableRow {
                    cells: vec![
                        TableCell::Label(Label::Data(format!("{pattern} {number}"))),
                        TableCell::Number(f64::from(number)),
                        TableCell::Check(done.contains(&id)),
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
        Box::pin(async move {
            let (pattern, limit) = self.filter.lock().unwrap().clone();
            let field = |id: &str, kind| FormField {
                id: id.into(),
                label_key: format!("fields.{id}"),
                description_key: None,
                required: id == "pattern",
                kind,
                error: None,
            };
            Ok(FormContent {
                fields: vec![
                    field(
                        "pattern",
                        FieldKind::Text(TextField {
                            value: pattern,
                            placeholder_key: None,
                        }),
                    ),
                    field(
                        "limit",
                        FieldKind::Number(NumberField {
                            value: Some(f64::from(limit)),
                            min: Some(1.),
                            max: Some(1e6),
                            integer: true,
                        }),
                    ),
                ],
                submit: FormSubmit {
                    title_key: "apply".into(),
                    command: APPLY.into(),
                },
            })
        })
    }

    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if let ToolWindowEvent::Checked(change) = event {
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

/// Never answers for its table and panics for its form.
struct Stuck {
    host: Host,
}

impl Stuck {
    fn plugin(host: Host) -> Plugin {
        let stuck = Arc::new(Self { host });
        let contributions = vec![
            command(STUCK_TOGGLE_TABLE, Vec::new()),
            command(STUCK_TOGGLE_FORM, Vec::new()),
            window(STUCK_TABLE, STUCK_TOGGLE_TABLE, columns()),
            window(STUCK_FORM, STUCK_TOGGLE_FORM, ContentKind::Form),
        ];
        Plugin {
            manifest: manifest("acme.stuck", contributions),
            handlers: Handlers {
                command_handler: Some(stuck.clone()),
                tool_window_handler: Some(stuck),
                ..Handlers::default()
            },
        }
    }
}

impl CommandHandler for Stuck {
    fn run(&self, command: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                STUCK_TOGGLE_TABLE => self.host.tool_windows.toggle(STUCK_TABLE.into()),
                _ => self.host.tool_windows.toggle(STUCK_FORM.into()),
            }
        })
    }
}

impl ToolWindowHandler for Stuck {
    fn tree_children(
        &self,
        window: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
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
        _: Option<TableSort>,
        _: u32,
        _: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(std::future::pending())
    }

    fn form(&self, _: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(async move { panic!("the form of acme.stuck is broken") })
    }

    fn event(&self, _: String, _: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }
}

impl Running {
    /// The rows of a table that are drawn, not its titles: their labels, `*` after the selected one.
    fn table_rows(&self, id: &str) -> Vec<String> {
        self.update(|window, _| {
            let rows = window
                .within(tool_window_element_id(id))
                .find_all_by_role(Role::Row);
            let rows = rows
                .into_iter()
                .filter(|row| row.visible() && row.path().last() != Some(&TABLE_HEADER_ID.into()));
            let row = |row: gpui_kit::test::ElementSnapshot| {
                let selected = if row.selected() == Some(true) {
                    "*"
                } else {
                    ""
                };
                format!("{}{selected}", row.label().unwrap_or_default())
            };
            rows.map(row).collect()
        })
    }

    /// What the window says instead of its content.
    fn window_message(&self, id: &str) -> Option<String> {
        self.update(|window, _| {
            let panel = window.within(tool_window_element_id(id));
            let message = panel.try_find("message")?;
            message.label().map(str::to_owned)
        })
    }
}

/// The plugin is third-party: it describes its table and its form with data, the core draws them, the keys
/// move through the rows, a check box tells the plugin, and the button of the form runs its command with the
/// values, after which the plugin gives other rows.
#[gpui_kit::test]
fn pl9_ar5_the_table_and_the_form_of_a_third_party_plugin(cx: &mut TestAppContext) {
    let running = start(cx);
    let plugin = running.app.registry.plugin("acme.rows").unwrap();
    assert_eq!(plugin.trust, TrustLevel::ThirdParty);
    running.execute(TOGGLE_TABLE, Vec::new());
    let rows = running.table_rows(TABLE);
    assert_eq!(rows[..2], ["TODO 0, 0", "TODO 1, 1"]);
    assert!(rows.len() < 100, "{} rows of 100 000 are drawn", rows.len());

    running.focus_tool_window(TABLE);
    running.press("down down space end");
    let rows = running.table_rows(TABLE);
    assert_eq!(rows.last().map(String::as_str), Some("TODO 99999, 99,999*"));

    running.execute(TOGGLE_FILTER, Vec::new());
    running.focus_tool_window(FILTER);
    running.update(|window, cx| {
        let select_all = if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        };
        window.press(select_all, cx);
        window.input("FIXME", cx);
        window.press("tab", cx);
        window.press(select_all, cx);
        window.input("3", cx);
        window.press("enter", cx);
    });
    running.settle();
    running.execute(TOGGLE_TABLE, Vec::new());
    assert_eq!(
        running.table_rows(TABLE),
        ["FIXME 0, 0", "FIXME 1, 1", "FIXME 2, 2"],
        "the rows the plugin gives after its command"
    );
    // The check box the user checked is what the plugin keeps.
    let checks = running.update(|window, _| {
        let boxes = window
            .within(tool_window_element_id(TABLE))
            .find_all_by_role(Role::CheckBox);
        boxes
            .iter()
            .map(|check| check.checked() == Some(true))
            .collect::<Vec<_>>()
    });
    assert_eq!(checks, [false, true, false]);
}

/// AR-4: what the user types does not wait for a plugin that never answers for its table, and a plugin that
/// panics for its form is an error in its window, not the end of the application (REL-1).
#[gpui_kit::test]
fn ar4_rel1_typing_does_not_wait_for_a_table_whose_plugin_never_answers(cx: &mut TestAppContext) {
    let running = start(cx);
    running.execute(STUCK_TOGGLE_TABLE, Vec::new());
    assert_eq!(
        running.window_message(STUCK_TABLE).as_deref(),
        Some("Loading…")
    );
    running.open_file(FILE);
    let before = running.update(|_, cx| {
        let tab = running.app.tabs.read(cx).tab(FILE).cloned();
        tab.map(|tab| tab.read(cx).editor().read(cx).text().to_string())
    });
    running.type_text("abc");
    let after = running.update(|_, cx| {
        let tab = running.app.tabs.read(cx).tab(FILE).cloned();
        tab.map(|tab| tab.read(cx).editor().read(cx).text().to_string())
    });
    assert_eq!(
        after,
        before.map(|text| format!("abc{text}")),
        "typed at once"
    );
    assert_eq!(
        running.window_message(STUCK_TABLE).as_deref(),
        Some("Loading…")
    );
    running
        .cx
        .borrow()
        .executor()
        .advance_clock(Duration::from_secs(5));
    running.settle();
    assert_eq!(
        running.window_message(STUCK_TABLE).as_deref(),
        Some("The plugin did not answer in time")
    );

    running.execute(STUCK_TOGGLE_FORM, Vec::new());
    let message = running.window_message(STUCK_FORM).unwrap_or_default();
    assert!(message.starts_with("Cannot show the content:"), "{message}");
    assert!(message.contains("panicked"), "{message}");
    assert!(running.window_is_open());
}
