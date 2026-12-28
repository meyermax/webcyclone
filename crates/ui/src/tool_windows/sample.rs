//! A built-in plugin with a window of each kind of content (docs/decisions/0157): a tree, a list, a text, a table and a
//! form, with buttons in the title of the tree and items in its menu. The tests of the tool windows run on it, and the
//! scenes `r2-tree-100k` and `r2-table-100k` show its tree and its table of 100 thousand rows to the headless
//! benchmark. What the window tells it — events and commands — goes to a log the tests read ([`SampleLog`]).

use std::sync::{Arc, Mutex, PoisonError};

use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        icons::{ActionIcon, Icon},
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem, TitleItem},
        text::Span,
        texts::Label,
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            CellKind, ChoiceField, ContentKind, Dock, FieldChoice, FieldKind, FormContent,
            FormField, FormSubmit, ListItem, NumberField, TableCell, TableColumn, TableContent,
            TablePage, TableRow, TableSort, TextField, ToolWindow, ToolWindowEvent, TreeNode,
            WindowAction,
        },
        values::{Value, ValueKind},
        vcs::{Annotation, FileBase, VcsEvent, VcsProvider},
        vcs_handler::VcsHandler,
    },
};

/// The id of the plugin and of its windows.
pub const SAMPLE: &str = "tw";
pub const TREE: &str = "tw.tree";
pub const LIST: &str = "tw.list";
pub const TEXT: &str = "tw.text";
pub const TABLE: &str = "tw.table";
pub const FORM: &str = "tw.form";
/// The commands: a button of the title of the tree, items of its menu, the button of the form.
pub const REFRESH: &str = "tw.refresh";
pub const OPEN: &str = "tw.open";
pub const RENAME: &str = "tw.rename";
pub const DELETE: &str = "tw.delete";
pub const SUBMIT: &str = "tw.submit";
/// The provider of version control of the plugin: the tests give the statuses of its nodes through the core.
pub const VCS: &str = "tw.vcs";

/// How big the content is: the nodes of the top level of the tree, of each directory below it, and the rows of the table.
#[derive(Clone, Copy, Debug)]
pub struct Size {
    pub top: usize,
    pub children: usize,
    pub rows: u32,
    /// The plugin is the provider of version control ([`VCS`]): only where no other plugin is one, as in the tests of
    /// this crate; a registry has one provider (`contribution.only-one`).
    pub vcs: bool,
}

impl Default for Size {
    fn default() -> Self {
        Self {
            top: 3,
            children: 2,
            rows: 250,
            vcs: false,
        }
    }
}

/// What the window told the plugin, in order: `event tw.tree selected a`, `command tw.open element=a`.
#[derive(Clone, Default)]
pub struct SampleLog(Arc<Mutex<Vec<String>>>);

impl SampleLog {
    fn push(&self, line: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(line);
    }

    /// Everything so far.
    pub fn lines(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether a line is there.
    pub fn has(&self, line: &str) -> bool {
        self.lines().iter().any(|seen| seen == line)
    }
}

struct Sample {
    host: Host,
    size: Size,
    log: SampleLog,
}

/// The plugin, with what it tells into `log`.
pub fn plugin(host: Host, size: Size, log: SampleLog) -> Plugin {
    let sample = Arc::new(Sample { host, size, log });
    let vcs: Option<Arc<dyn VcsHandler>> = match size.vcs {
        true => Some(sample.clone()),
        false => None,
    };
    Plugin {
        manifest: manifest(size.vcs),
        handlers: Handlers {
            command_handler: Some(sample.clone()),
            tool_window_handler: Some(sample),
            vcs_handler: vcs,
            ..Handlers::default()
        },
    }
}

/// Registers the plugin in a registry, as a built-in one.
pub fn register(registry: &Registry, host: &Host, size: Size, log: SampleLog) -> Vec<ApiError> {
    let registered = registry.register_created(
        SAMPLE,
        || plugin(registry.host_of(host, SAMPLE), size, log),
        TrustLevel::BuiltIn,
    );
    registered.err().into_iter().collect()
}

fn command(id: &str, parameters: Vec<Parameter>) -> Contribution {
    Command {
        id: id.into(),
        title_key: id.replace("tw.", "command.").replace('-', "_"),
        condition: None,
        parameters,
    }
    .into()
}

fn element() -> Parameter {
    Parameter {
        name: "element".into(),
        kind: ValueKind::Text,
        required: false,
    }
}

fn window(
    id: &str,
    location: Dock,
    content: ContentKind,
    actions: Vec<WindowAction>,
) -> Contribution {
    ToolWindow {
        id: id.into(),
        title_key: id.replace("tw.", "window."),
        location,
        icon: None,
        toggle_command: format!("{id}-toggle"),
        content,
        open_at_start: false,
        actions,
    }
    .into()
}

fn manifest(vcs: bool) -> Manifest {
    let columns = vec![
        TableColumn {
            id: "name".into(),
            title_key: "column.name".into(),
            kind: CellKind::Text,
            width: None,
            sortable: true,
        },
        TableColumn {
            id: "size".into(),
            title_key: "column.size".into(),
            kind: CellKind::Number,
            width: None,
            sortable: true,
        },
        TableColumn {
            id: "done".into(),
            title_key: "column.done".into(),
            kind: CellKind::Check,
            width: None,
            sortable: false,
        },
    ];
    let mut contributions = vec![
        window(
            TREE,
            Dock::Left,
            ContentKind::Tree,
            vec![
                WindowAction {
                    command: REFRESH.into(),
                    icon: Icon::Action(ActionIcon::Refresh),
                },
                WindowAction {
                    command: OPEN.into(),
                    icon: Icon::Action(ActionIcon::Run),
                },
                // Not in the registry: no button.
                WindowAction {
                    command: "tw.nowhere".into(),
                    icon: Icon::Action(ActionIcon::Close),
                },
            ],
        ),
        window(LIST, Dock::Right, ContentKind::List, Vec::new()),
        window(TEXT, Dock::Bottom, ContentKind::Text, Vec::new()),
        window(
            TABLE,
            Dock::Bottom,
            ContentKind::Table(TableContent { columns }),
            Vec::new(),
        ),
        window(FORM, Dock::Right, ContentKind::Form, Vec::new()),
        command(REFRESH, Vec::new()),
        // Takes the element: inactive without a selection.
        command(
            OPEN,
            vec![Parameter {
                required: true,
                ..element()
            }],
        ),
        command(RENAME, vec![element()]),
        command(DELETE, vec![element()]),
        command(
            SUBMIT,
            vec![
                Parameter {
                    name: "name".into(),
                    kind: ValueKind::Text,
                    required: true,
                },
                Parameter {
                    name: "count".into(),
                    kind: ValueKind::Integer,
                    required: false,
                },
                Parameter {
                    name: "force".into(),
                    kind: ValueKind::Boolean,
                    required: false,
                },
                Parameter {
                    name: "kind".into(),
                    kind: ValueKind::Text,
                    required: false,
                },
            ],
        ),
    ];
    for id in [TREE, LIST, TEXT, TABLE, FORM] {
        contributions.push(command(&format!("{id}-toggle"), Vec::new()));
    }
    if vcs {
        contributions.push(
            VcsProvider {
                id: VCS.into(),
                annotation_command: None,
                diff_command: None,
                ignored: Vec::new(),
            }
            .into(),
        );
    }
    for (command, group, order) in [(OPEN, 10, 0), (RENAME, 20, 0), (DELETE, 20, 1)] {
        contributions.push(
            MenuItem {
                command: command.into(),
                menu: Menu::ToolWindow(TREE.into()),
                group,
                order,
            }
            .into(),
        );
    }
    // The menu in the title of the list: a command of the plugin and a setting of the core.
    for (command, setting, group) in [
        (REFRESH, None, 10),
        (
            "editor.toggle-tabs-preview",
            Some("editor.tabs-preview"),
            20,
        ),
    ] {
        contributions.push(
            MenuItem {
                command: command.into(),
                menu: Menu::ToolWindowTitle(TitleItem {
                    window: LIST.into(),
                    setting: setting.map(str::to_owned),
                    value: None,
                }),
                group,
                order: 0,
            }
            .into(),
        );
    }
    let strings = "\
name = \"Sample of the tool windows\"
[window]
tree = \"Tree\"
list = \"List\"
text = \"Text\"
table = \"Table\"
form = \"Form\"
[command]
refresh = \"Refresh\"
open = \"Open\"
rename = \"Rename…\"
delete = \"Delete\"
submit = \"Make\"
tree_toggle = \"Tree\"
list_toggle = \"List\"
text_toggle = \"Text\"
table_toggle = \"Table\"
form_toggle = \"Form\"
[column]
name = \"Name\"
size = \"Size\"
done = \"Done\"
[field]
name = \"Name\"
count = \"Count\"
force = \"Force\"
kind = \"Kind\"
hint = \"What to make\"
[choice]
file = \"File\"
directory = \"Directory\"
[node]
busy = \"Running\"
";
    Manifest {
        id: SAMPLE.into(),
        name_key: "name".into(),
        version: "0.1.0".into(),
        api_version: VERSION.into(),
        contributions,
        strings: vec![StringResource {
            locale: "en".into(),
            toml: strings.into(),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

impl Sample {
    /// The nodes of the tree: `dir-N/` at the top that expand, `file-N.ts` in them; the first directory is expanded by
    /// the plugin, the second is busy, the third has a check box.
    fn nodes(&self, parent: Option<&str>) -> Vec<TreeNode> {
        let node = |id: String, label: String, expandable: bool| TreeNode {
            label: Label::Data(label),
            matches: Vec::new(),
            detail: None,
            icon: Some(if expandable {
                Icon::Directory
            } else {
                Icon::File(id.clone())
            }),
            expandable,
            expanded: false,
            busy: false,
            path: Some(id.clone()),
            check: None,
            id,
        };
        match parent {
            None => (0..self.size.top)
                .map(|index| {
                    let id = format!("dir-{index}");
                    let mut node = node(id.clone(), id, true);
                    match index {
                        0 => node.detail = Some("first".into()),
                        1 => node.busy = true,
                        2 => node.check = Some(false),
                        _ => {}
                    }
                    if index == 0 {
                        // The matches of a search: `ir` of `dir-0`.
                        node.matches = vec![Span { start: 1, end: 3 }];
                    }
                    node
                })
                .collect(),
            Some(parent) => (0..self.size.children)
                .map(|index| {
                    let id = format!("{parent}/file-{index}.ts");
                    node(id, format!("file-{index}.ts"), false)
                })
                .collect(),
        }
    }

    fn row(&self, index: u32) -> TableRow {
        TableRow {
            id: format!("row-{index}"),
            cells: vec![
                TableCell::Label(Label::Data(format!("row {index:06}"))),
                TableCell::Number(f64::from(index) * 1000.5),
                TableCell::Check(index.is_multiple_of(2)),
            ],
        }
    }
}

impl ToolWindowHandler for Sample {
    fn tree_children(
        &self,
        _window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move { Ok(self.nodes(parent.as_deref())) })
    }

    fn list_items(&self, _window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move {
            Ok((0..self.size.top)
                .map(|index| ListItem {
                    id: format!("item-{index}"),
                    label: Label::Data(format!("item {index}")),
                    matches: Vec::new(),
                    detail: Some(format!("detail {index}")),
                    icon: Some(Icon::Action(ActionIcon::Plugin)),
                    check: None,
                })
                .collect())
        })
    }

    fn text(&self, _window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move { Ok("first line\nsecond line\nthird line".into()) })
    }

    fn table_rows(
        &self,
        _window: String,
        sort: Option<TableSort>,
        first: u32,
        count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(async move {
            let total = self.size.rows;
            let end = first.saturating_add(count).min(total);
            let descending = sort.as_ref().is_some_and(|sort| sort.descending);
            let rows = (first..end).map(|index| match descending {
                true => self.row(total - 1 - index),
                false => self.row(index),
            });
            Ok(TablePage {
                total,
                first,
                rows: rows.collect(),
            })
        })
    }

    fn form(&self, _window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(async move {
            Ok(FormContent {
                fields: vec![
                    FormField {
                        id: "name".into(),
                        label_key: "field.name".into(),
                        description_key: Some("field.hint".into()),
                        required: true,
                        kind: FieldKind::Text(TextField {
                            value: String::new(),
                            placeholder_key: None,
                        }),
                        error: None,
                    },
                    FormField {
                        id: "count".into(),
                        label_key: "field.count".into(),
                        description_key: None,
                        required: false,
                        kind: FieldKind::Number(NumberField {
                            value: Some(1.),
                            min: Some(1.),
                            max: Some(10.),
                            integer: true,
                        }),
                        error: None,
                    },
                    FormField {
                        id: "force".into(),
                        label_key: "field.force".into(),
                        description_key: None,
                        required: false,
                        kind: FieldKind::Check(false),
                        error: None,
                    },
                    FormField {
                        id: "kind".into(),
                        label_key: "field.kind".into(),
                        description_key: None,
                        required: false,
                        kind: FieldKind::Choice(ChoiceField {
                            value: Some("file".into()),
                            choices: vec![
                                FieldChoice {
                                    value: "file".into(),
                                    label: Label::Data("File".into()),
                                },
                                FieldChoice {
                                    value: "directory".into(),
                                    label: Label::Data("Directory".into()),
                                },
                            ],
                        }),
                        error: None,
                    },
                ],
                submit: FormSubmit {
                    title_key: "command.submit".into(),
                    command: SUBMIT.into(),
                },
            })
        })
    }

    fn event(&self, window: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let line = match event {
                ToolWindowEvent::Expanded(id) => format!("event {window} expanded {id}"),
                ToolWindowEvent::Selected(id) => format!("event {window} selected {id}"),
                ToolWindowEvent::Activated(id) => format!("event {window} activated {id}"),
                ToolWindowEvent::Checked(change) => format!(
                    "event {window} checked {}{} {}",
                    change.element,
                    change
                        .cell
                        .map(|cell| format!("/{cell}"))
                        .unwrap_or_default(),
                    change.checked
                ),
            };
            self.log.push(line);
            Ok(())
        })
    }
}

impl CommandHandler for Sample {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let args: Vec<String> = args
                .iter()
                .map(|arg| {
                    let value = match &arg.value {
                        Value::Text(text) => text.clone(),
                        Value::Integer(number) => number.to_string(),
                        Value::Number(number) => number.to_string(),
                        Value::Boolean(on) => on.to_string(),
                        Value::Texts(texts) => texts.join(","),
                    };
                    format!("{}={value}", arg.name)
                })
                .collect();
            self.log.push(
                format!("command {command} {}", args.join(" "))
                    .trim_end()
                    .to_owned(),
            );
            if let Some(window) = command.strip_suffix("-toggle") {
                return self.host.tool_windows.toggle(window.into());
            }
            if command == REFRESH {
                return self.host.tool_windows.refresh(TREE.into(), None);
            }
            Ok(())
        })
    }
}

/// A provider without bases and annotations: only the statuses the tests give the core.
impl VcsHandler for Sample {
    fn base(
        &self,
        _provider: String,
        _path: String,
    ) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        Box::pin(async { Ok(None) })
    }

    fn annotations(
        &self,
        _provider: String,
        _path: String,
    ) -> BoxFuture<'_, Result<Vec<Annotation>, ApiError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn event(&self, _provider: String, _event: VcsEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }
}
