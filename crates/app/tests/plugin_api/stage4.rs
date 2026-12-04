//! Three small plugins on the points of the contract 0.4.0: the examples of `crates/plugin_api/GUIDE.md`. A
//! test checks that the code in the guide is the code here. Each is what a third-party plugin is to the core:
//! the manifest that the host reads from `plugin.toml`, and handlers that stand for its code in WASM.
//!
//! - `acme.todo`: a table of the TODO of the project and a form of its filter, its data in the store, a
//!   confirmation, a status item that shows something before the plugin is woken, the clipboard, a secret
//!   and the mark of what would be lost;
//! - `acme.toml`: a language with its grammar and a language server, without code;
//! - `acme.no-console`: diagnostics, a quick fix and decorations for any file; it hears where the user is.
//!
//! Like a crate in `crates/builtin` each sees nothing but the plugin API (AR-3).

use std::sync::{Arc, Mutex};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    decorations::{Decoration, DecorationKind, DecorationSource, Underline},
    diagnostics::{Diagnostic, Severity},
    dialogs::Confirmation,
    document_handler::DocumentHandler,
    documents::{Document, DocumentEdits, DocumentEvent},
    errors::ApiError,
    language_handler::LanguageHandler,
    language_servers::{LanguageServer, ProgramPlace, ServerCommand, ServerProgram},
    languages::{
        CodeAction, CodeActionKind, CompletionDetails, CompletionList, Delimiters, DocumentSymbol,
        Feature, Grammar, HoverText, Language, LanguageProvider, LineMark, Location, Place,
        RenameAnswer, RenameCheck, SignatureHelp, SignatureReason, Target,
    },
    listeners::DocumentListener,
    manifest::{
        ActivationEvent, ClipboardAccess, Contribution, FilePermissions, FileScope, Implementation,
        Manifest, Permissions, StringResource,
    },
    positions,
    status_bar::{Side, Status, StatusItem, StatusLevel},
    storage::Store,
    text::{Position, Range, TextEdit},
    texts::{Label, Message, MessageArgument},
    themes::ColorRole,
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        CellKind, ChoiceField, ContentKind, Dock, FieldChoice, FieldKind, FormContent, FormField,
        FormSubmit, ListItem, NumberField, TableCell, TableColumn, TableContent, TablePage,
        TableRow, TableSort, TextField, ToolWindow, ToolWindowEvent, TreeNode,
    },
    values::{Value, ValueKind},
};

pub const LIST: &str = "acme.todo.list";
pub const FILTER: &str = "acme.todo.filter";
pub const TOGGLE: &str = "acme.todo.toggle";
pub const TOGGLE_FILTER: &str = "acme.todo.toggle-filter";
pub const APPLY: &str = "acme.todo.apply";
pub const COPY: &str = "acme.todo.copy";
pub const FORGET: &str = "acme.todo.forget";
pub const FORGET_DONE: &str = "acme.todo.forget-done";
pub const QUESTION: &str = "acme.todo.forget-question";
pub const COUNT: &str = "acme.todo.count";
pub const SYNC: &str = "acme.todo.sync";
pub const CHECKS: &str = "acme.no-console.checks";
pub const MARKS: &str = "acme.no-console.marks";
pub const CARET: &str = "acme.no-console.caret";

fn strings() -> Vec<StringResource> {
    vec![StringResource {
        locale: "en".into(),
        toml: include_str!("stage4.en.toml").into(),
    }]
}

fn command(id: &str, title_key: &str, parameters: Vec<Parameter>) -> Contribution {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: None,
        parameters,
    }
    .into()
}

fn parameter(name: &str, kind: ValueKind, required: bool) -> Parameter {
    Parameter {
        name: name.into(),
        kind,
        required,
    }
}

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

fn unexpected(call: &str) -> ApiError {
    ApiError::new(
        "sample.unexpected-call",
        format!("call {call}"),
        "the plugin has nothing for this call",
        "a call for a contribution of the manifest",
        "make the manifest and the handlers of the plugin agree",
    )
}

/// A TODO of the project, a row of the table.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub file: String,
    pub line: u32,
    pub text: String,
    pub done: bool,
}

/// The TODO of a project: a table, a form, a confirmation; the store, the clipboard, a secret.
pub fn todo(host: Host, items: Vec<Item>) -> Plugin {
    let todo = Arc::new(Todo {
        host,
        items: Mutex::new(items),
    });
    Plugin {
        manifest: todo_manifest(),
        handlers: Handlers {
            command_handler: Some(todo.clone()),
            tool_window_handler: Some(todo),
            ..Handlers::default()
        },
    }
}

/// What `plugin.toml` of the plugin says (the guide has the file).
fn todo_manifest() -> Manifest {
    Manifest {
        id: "acme.todo".into(),
        name_key: "todo.name".into(),
        version: "0.2.0".into(),
        api_version: "0.4.0".into(),
        contributions: todo_contributions(),
        strings: strings(),
        implementation: Some(Implementation::Ts),
        main: Some("src/main.ts".into()),
        // Its commands and windows wake it; so does a project with a `package.json`.
        activation: vec![ActivationEvent::ProjectFile("package.json".into())],
        permissions: Some(Permissions {
            files: FilePermissions {
                read: vec![FileScope::Project],
                write: Vec::new(),
            },
            clipboard: vec![ClipboardAccess::Write],
            secrets: true,
            ..Permissions::default()
        }),
    }
}

fn todo_contributions() -> Vec<Contribution> {
    let optional = |name, kind| parameter(name, kind, false);
    vec![
        command(TOGGLE, "todo.commands.toggle", Vec::new()),
        command(TOGGLE_FILTER, "todo.commands.toggle-filter", Vec::new()),
        ToolWindow {
            id: LIST.into(),
            title_key: "todo.windows.list".into(),
            location: Dock::Bottom,
            icon: None,
            toggle_command: TOGGLE.into(),
            content: ContentKind::Table(TableContent {
                columns: vec![
                    column("done", "todo.columns.done", CellKind::Check, false),
                    column("file", "todo.columns.file", CellKind::Text, true),
                    column("line", "todo.columns.line", CellKind::Number, true),
                    column("text", "todo.columns.text", CellKind::Text, false),
                ],
            }),
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
        ToolWindow {
            id: FILTER.into(),
            title_key: "todo.windows.filter".into(),
            location: Dock::Right,
            icon: None,
            toggle_command: TOGGLE_FILTER.into(),
            // The fields come from `tool-window-handler.form`.
            content: ContentKind::Form,
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
        // The button of the form: a parameter for each field, named by its id.
        command(
            APPLY,
            "todo.commands.apply",
            vec![
                parameter("pattern", ValueKind::Text, true),
                optional("limit", ValueKind::Integer),
                optional("done", ValueKind::Boolean),
                optional("severity", ValueKind::Text),
            ],
        ),
        command(
            COPY,
            "todo.commands.copy",
            vec![optional("element", ValueKind::Text)],
        ),
        command(FORGET, "todo.commands.forget", Vec::new()),
        command(FORGET_DONE, "todo.commands.forget-done", Vec::new()),
        Confirmation {
            id: QUESTION.into(),
            title_key: "todo.forget.title".into(),
            text_key: "todo.forget.text".into(),
            confirm_key: "todo.forget.confirm".into(),
            command: FORGET_DONE.into(),
        }
        .into(),
        StatusItem {
            id: COUNT.into(),
            side: Side::Right,
            order: 5,
            // Shown before the plugin is woken: data of the manifest, no code runs for it.
            initial: Some(Status {
                text: Message::new("todo.status.idle"),
                tooltip: None,
                level: StatusLevel::Normal,
                command: Some(TOGGLE.into()),
                icon: None,
            }),
        }
        .into(),
        command(SYNC, "todo.commands.sync", Vec::new()),
    ]
}

fn column(id: &str, title_key: &str, kind: CellKind, sortable: bool) -> TableColumn {
    TableColumn {
        id: id.into(),
        title_key: title_key.into(),
        kind,
        width: None,
        sortable,
    }
}

struct Todo {
    host: Host,
    items: Mutex<Vec<Item>>,
}

impl CommandHandler for Todo {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE => self.host.tool_windows.toggle(LIST.into()),
                TOGGLE_FILTER => self.host.tool_windows.toggle(FILTER.into()),
                APPLY => {
                    // The core checked the fields: the pattern is there, the limit is a whole number.
                    let pattern = text(&args, "pattern").unwrap_or_default();
                    let store = &self.host.storage;
                    store.set(Store::Project, "pattern".into(), Some(pattern))?;
                    self.host.tool_windows.refresh(LIST.into(), None)
                }
                COPY => {
                    // The selected row, when the command runs in the window.
                    let Some(row) = text(&args, "element") else {
                        return Ok(());
                    };
                    let line = self.text_of(&row).unwrap_or_default();
                    self.host.clipboard.write_text(line).await
                }
                FORGET => {
                    let done = self
                        .items
                        .lock()
                        .unwrap()
                        .iter()
                        .filter(|item| item.done)
                        .count();
                    let texts = vec![MessageArgument {
                        name: "count".into(),
                        value: done.to_string(),
                    }];
                    // Returns at once; the button runs `acme.todo.forget-done`.
                    self.host
                        .dialogs
                        .confirm(QUESTION.into(), texts, Vec::new())
                }
                FORGET_DONE => {
                    self.items.lock().unwrap().retain(|item| !item.done);
                    self.host.tool_windows.refresh(LIST.into(), None)
                }
                SYNC => self.sync().await,
                _ => Err(unexpected(&command)),
            }
        })
    }
}

impl Todo {
    fn text_of(&self, row: &str) -> Option<String> {
        let items = self.items.lock().unwrap();
        let item = items.iter().find(|item| item.id == row)?;
        Some(format!("{}:{} {}", item.file, item.line, item.text))
    }

    /// Sends the list to a service with the token of the user.
    async fn sync(&self) -> Result<(), ApiError> {
        // While it runs, closing the project would lose it: the core asks the user first.
        self.host
            .leaving
            .mark(Some(Message::new("todo.leaving.sync")))?;
        let token = self.host.secrets.get("token".into()).await;
        self.host.leaving.mark(None)?;
        let _token = token?;
        Ok(())
    }
}

impl ToolWindowHandler for Todo {
    fn tree_children(
        &self,
        window: String,
        _parent: Option<String>,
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
        _window: String,
        sort: Option<TableSort>,
        first: u32,
        count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(async move {
            let mut items = self.items.lock().unwrap().clone();
            // The order the user chose by the title of a column; the plugin sorts, the core shows.
            if let Some(TableSort { by, descending }) = sort {
                match by.as_str() {
                    "line" => items.sort_by_key(|item| (item.line, item.file.clone())),
                    _ => items.sort_by_key(|item| (item.file.clone(), item.line)),
                }
                if descending {
                    items.reverse();
                }
            }
            let total = items.len() as u32;
            let page = items.into_iter().skip(first as usize).take(count as usize);
            let rows = page.map(|item| TableRow {
                cells: vec![
                    TableCell::Check(item.done),
                    TableCell::Label(Label::Data(item.file)),
                    TableCell::Number(f64::from(item.line)),
                    TableCell::Label(Label::Data(item.text)),
                ],
                id: item.id,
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
            let pattern = self.host.storage.get(Store::Project, "pattern".into())?;
            let field = |id: &str, label_key: &str, kind| FormField {
                id: id.into(),
                label_key: label_key.into(),
                description_key: None,
                required: false,
                kind,
                error: None,
            };
            let severity = |value: &str, key: &str| FieldChoice {
                value: value.into(),
                label: Label::Message(Message::new(key)),
            };
            Ok(FormContent {
                fields: vec![
                    FormField {
                        required: true,
                        description_key: Some("todo.filter.pattern-hint".into()),
                        ..field(
                            "pattern",
                            "todo.filter.pattern",
                            FieldKind::Text(TextField {
                                value: pattern.unwrap_or_else(|| "TODO|FIXME".into()),
                                placeholder_key: None,
                            }),
                        )
                    },
                    field(
                        "limit",
                        "todo.filter.limit",
                        FieldKind::Number(NumberField {
                            value: Some(200.0),
                            min: Some(1.0),
                            max: Some(10_000.0),
                            integer: true,
                        }),
                    ),
                    field("done", "todo.filter.done", FieldKind::Check(false)),
                    field(
                        "severity",
                        "todo.filter.severity",
                        FieldKind::Choice(ChoiceField {
                            value: Some("warning".into()),
                            choices: vec![
                                severity("warning", "todo.filter.warning"),
                                severity("error", "todo.filter.error"),
                            ],
                        }),
                    ),
                ],
                submit: FormSubmit {
                    title_key: "todo.filter.apply".into(),
                    command: APPLY.into(),
                },
            })
        })
    }

    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            // The core has checked the box already; the plugin keeps what it means.
            if let ToolWindowEvent::Checked(change) = event {
                let mut items = self.items.lock().unwrap();
                let item = items.iter_mut().find(|item| item.id == change.element);
                if let Some(item) = item {
                    item.done = change.checked;
                }
            }
            Ok(())
        })
    }
}

/// TOML: a language with its grammar and its server. Without code: nothing of it runs but the server.
pub fn toml(_host: Host) -> Plugin {
    Plugin {
        manifest: Manifest {
            id: "acme.toml".into(),
            name_key: "toml.name".into(),
            version: "1.0.0".into(),
            api_version: "0.4.0".into(),
            contributions: toml_contributions(),
            strings: strings(),
            implementation: None,
            main: None,
            activation: Vec::new(),
            // The server is a program of the system: the person allows it.
            permissions: Some(Permissions {
                processes: vec!["taplo".into()],
                ..Permissions::default()
            }),
        },
        handlers: Handlers::default(),
    }
}

fn toml_contributions() -> Vec<Contribution> {
    let pair = |open: &str, close: &str| Delimiters {
        open: open.into(),
        close: close.into(),
    };
    vec![
        Language {
            id: "toml".into(),
            name_key: "toml.language".into(),
            extensions: vec!["toml".into()],
            file_names: vec!["Cargo.lock".into()],
            comment: Some("#".into()),
            block_comment: None,
            brackets: vec![pair("[", "]"), pair("{", "}")],
            auto_closing: vec![pair("\"", "\""), pair("[", "]")],
            // In the folder of the plugin, built by the SDK; the host runs it in WASM.
            grammar: Some(Grammar {
                module: "grammar/toml.wasm".into(),
                highlights: "grammar/highlights.scm".into(),
                folds: Some("grammar/folds.scm".into()),
            }),
        }
        .into(),
        LanguageServer {
            id: "acme.toml.taplo".into(),
            title_key: "toml.server".into(),
            languages: vec!["toml".into()],
            program: ServerProgram::Command(ServerCommand {
                program: "taplo".into(),
                place: ProgramPlace::System,
                arguments: vec!["lsp".into(), "stdio".into()],
            }),
            initialization: None,
            // JSON, as text: the contract has no JSON.
            settings: Some(r#"{"evenBetterToml": {"formatter": {"alignEntries": true}}}"#.into()),
            features: vec![Feature::Completion, Feature::Hover, Feature::Formatting],
            completion_triggers: vec![".".into()],
            signature_triggers: Vec::new(),
        }
        .into(),
    ]
}

/// `console.log` in any file: a warning, a quick fix that removes it, an underline in the color of warnings.
pub fn no_console(host: Host) -> Plugin {
    let checks = Arc::new(NoConsole { host });
    Plugin {
        manifest: Manifest {
            id: "acme.no-console".into(),
            name_key: "no-console.name".into(),
            version: "1.0.0".into(),
            api_version: "0.4.0".into(),
            contributions: no_console_contributions(),
            strings: strings(),
            implementation: Some(Implementation::Ts),
            main: Some("src/main.ts".into()),
            activation: Vec::new(),
            permissions: Some(Permissions {
                files: FilePermissions {
                    read: vec![FileScope::Project],
                    write: vec![FileScope::Project],
                },
                ..Permissions::default()
            }),
        },
        handlers: Handlers {
            document_handler: Some(checks.clone()),
            language_handler: Some(checks),
            ..Handlers::default()
        },
    }
}

fn no_console_contributions() -> Vec<Contribution> {
    vec![
        DocumentListener {
            languages: Vec::new(),
            // Told where the user is, too.
            selections: true,
        }
        .into(),
        // Open to a third-party plugin with quick fixes only; no languages: all of them.
        LanguageProvider {
            id: CHECKS.into(),
            languages: Vec::new(),
            features: vec![Feature::CodeActions],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        DecorationSource { id: MARKS.into() }.into(),
        StatusItem {
            id: CARET.into(),
            side: Side::Right,
            order: 6,
            initial: None,
        }
        .into(),
    ]
}

struct NoConsole {
    host: Host,
}

impl NoConsole {
    /// Publishes what it finds and marks it.
    fn check(&self, path: &str) -> Result<(), ApiError> {
        let Some(text) = self.host.documents.text(path.into()) else {
            return Ok(());
        };
        let found: Vec<Range> = text
            .text
            .match_indices("console.log")
            .map(|(offset, call)| {
                let start = positions::position(&text.text, offset);
                Range::new(start, positions::position(&text.text, offset + call.len()))
            })
            .collect();
        let diagnostics = found.iter().map(|range| Diagnostic {
            range: *range,
            severity: Severity::Warning,
            message: "console.log stays in the code".into(),
            code: Some("no-console".into()),
            source: Some("acme".into()),
            tags: Vec::new(),
            related: Vec::new(),
        });
        let version = Some(text.version);
        let diagnostics = diagnostics.collect();
        self.host
            .diagnostics
            .publish(CHECKS.into(), path.into(), version, diagnostics)?;
        let marks = found.into_iter().map(|range| Decoration {
            range,
            kind: DecorationKind::Underline(Underline {
                wavy: false,
                color: ColorRole::Warning,
            }),
        });
        let marks = marks.collect();
        self.host
            .decorations
            .set(MARKS.into(), path.into(), version, marks)
    }
}

impl DocumentHandler for NoConsole {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                DocumentEvent::Opened(document) => self.check(&document.path),
                DocumentEvent::Changed(change) => self.check(&change.path),
                // Where the user is: the line and the column, as a person counts.
                DocumentEvent::SelectionChanged(editor) => {
                    let caret = Message::new("no-console.caret")
                        .with("line", (editor.caret.line + 1).to_string())
                        .with("column", (editor.caret.character + 1).to_string());
                    let status = Status {
                        text: caret,
                        tooltip: None,
                        level: StatusLevel::Normal,
                        command: None,
                        icon: None,
                    };
                    self.host.status_bar.update(CARET.into(), Some(status))
                }
                _ => Ok(()),
            }
        })
    }
}

impl LanguageHandler for NoConsole {
    /// The fix of each `console.log` in the range; `data` says which.
    fn code_actions(
        &self,
        _provider: String,
        document: Document,
        range: Range,
        _kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(async move {
            let Some(text) = self.host.documents.text(document.path) else {
                return Ok(Vec::new());
            };
            let lines = text.text.lines().enumerate();
            let calls = lines.filter(|(_, line)| line.contains("console.log"));
            let calls = calls.map(|(line, _)| line as u32);
            let actions = calls
                .filter(|line| (range.start.line..=range.end.line).contains(line))
                .map(|line| CodeAction {
                    title: "Remove console.log".into(),
                    kind: CodeActionKind::QuickFix,
                    preferred: true,
                    data: line.to_string(),
                });
            Ok(actions.collect())
        })
    }

    /// The whole line goes: the core applies the edit, one step of undo (PL-7).
    fn resolve_code_action(
        &self,
        _provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(async move {
            let line: u32 = data.parse().map_err(|_| unexpected(&data))?;
            let whole = Range::new(Position::new(line, 0), Position::new(line + 1, 0));
            Ok(vec![DocumentEdits {
                path: document.path,
                version: Some(document.version),
                edits: vec![TextEdit::new(whole, "")],
            }])
        })
    }

    fn complete(
        &self,
        _provider: String,
        _place: Place,
        _trigger: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        Box::pin(async { Err(unexpected("complete")) })
    }

    fn resolve_completion(
        &self,
        _provider: String,
        _document: Document,
        _data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        Box::pin(async { Err(unexpected("resolve-completion")) })
    }

    fn hover(
        &self,
        _provider: String,
        _place: Place,
    ) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        Box::pin(async { Err(unexpected("hover")) })
    }

    fn signatures(
        &self,
        _provider: String,
        _place: Place,
        _reason: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        Box::pin(async { Err(unexpected("signatures")) })
    }

    fn locate(
        &self,
        _provider: String,
        _place: Place,
        _target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(async { Err(unexpected("locate")) })
    }

    fn prepare_rename(
        &self,
        _provider: String,
        _place: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        Box::pin(async { Err(unexpected("prepare-rename")) })
    }

    fn rename(
        &self,
        _provider: String,
        _place: Place,
        _new_name: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        Box::pin(async { Err(unexpected("rename")) })
    }

    fn format(
        &self,
        _provider: String,
        _document: Document,
        _range: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        Box::pin(async { Err(unexpected("format")) })
    }

    fn document_symbols(
        &self,
        _provider: String,
        _document: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        Box::pin(async { Err(unexpected("document-symbols")) })
    }

    fn line_marks(
        &self,
        _provider: String,
        _document: Document,
        _lines: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        Box::pin(async { Err(unexpected("line-marks")) })
    }
}
