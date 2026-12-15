//! The plugin of the example: a list on the right side of the main window with two buttons of actions in its
//! title, what a third-party plugin is to the core, its handlers in Rust instead of in WASM. A second plugin, built-in
//! as the providers of the marks of inheritance are (only a built-in plugin may give them), has a language of its own,
//! `acme`, and gives a mark of each kind (NAV-8) to the file [`MARKS_FILE`].

use webcyclone_core::api::{
    BoxFuture, Handlers, Host, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    documents::{Document, DocumentEdits},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    language_handler::LanguageHandler,
    languages::{
        CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol, Feature,
        HoverText, Language, LanguageProvider, LineMark, LineMarkKind, Location, Place,
        RenameAnswer, RenameCheck, SignatureHelp, SignatureReason, Target,
    },
    manifest::{Contribution, Manifest, StringResource},
    text::{Position, Range, TextEdit},
    texts::{Label, Message},
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
        ToolWindowEvent, TreeNode, WindowAction,
    },
};

pub const WINDOW: &str = "acme.outline.outline";
pub const TOGGLE: &str = "acme.outline.toggle";
const REFRESH: &str = "acme.outline.refresh";
const SORT: &str = "acme.outline.sort";

const STRINGS: &str = r#"name = "Outline"
[windows]
outline = "Outline"
[commands]
toggle = "Outline"
refresh = "Refresh the Outline"
sort = "Sort the Outline"
"#;

const SHAPES_STRINGS: &str = r#"name = "Shapes"
[languages]
acme = "Acme"
[marks]
implemented = "Is implemented"
implements = "Implements"
overridden = "Is overridden"
overrides = "Overrides"
"#;

/// The file of the language of the plugin: an interface and a class that implements it, a class and its subclass.
pub const MARKS_FILE: &str = "src/shapes.acme";
pub const MARKS_TEXT: &str = "interface Shape {\n  area(): number;\n}\n\nclass Circle implements Shape {\n  area(): number { return 1; }\n}\n\nclass Animal {\n  speak(): void {}\n}\n\nclass Dog extends Animal {\n  speak(): void {}\n}\n";
const LANGUAGE: &str = "acme";
const PROVIDER: &str = "acme.shapes.marks";

/// The marks of [`MARKS_TEXT`]: each kind, two on the line of the member of the subclass.
fn marks() -> Vec<LineMark> {
    use LineMarkKind::{Implemented, Implements, Overridden, Overrides};
    let at = |line: u32, character: u32| Range::at(Position::new(line, character));
    let mark = |line, character, kind, key: &str, target: Option<(u32, u32)>| LineMark {
        name: at(line, character),
        kind,
        tooltip: Message::new(format!("marks.{key}")),
        targets: target
            .map(|(line, character)| Location {
                path: MARKS_FILE.into(),
                range: at(line, character),
            })
            .into_iter()
            .collect(),
    };
    vec![
        mark(0, 10, Implemented, "implemented", None),
        mark(1, 2, Implemented, "implemented", None),
        mark(5, 2, Implements, "implements", Some((1, 2))),
        mark(8, 6, Overridden, "overridden", None),
        mark(9, 2, Overridden, "overridden", None),
        mark(13, 2, Overrides, "overrides", Some((9, 2))),
        mark(13, 2, Overridden, "overridden", None),
    ]
}

pub struct Outline {
    host: Host,
}

pub fn plugin(host: Host) -> Plugin {
    let command = |id: &str, title: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: format!("commands.{title}"),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let window = ToolWindow {
        id: WINDOW.into(),
        title_key: "windows.outline".into(),
        location: Dock::Right,
        icon: Some(Icon::Action(ActionIcon::Structure)),
        toggle_command: TOGGLE.into(),
        content: ContentKind::List,
        open_at_start: false,
        actions: vec![
            action(REFRESH, ActionIcon::Refresh),
            action(SORT, ActionIcon::CollapseAll),
        ],
    };
    let outline = std::sync::Arc::new(Outline { host });
    Plugin {
        manifest: Manifest {
            id: "acme.outline".into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: "0.4.0".into(),
            contributions: vec![
                command(TOGGLE, "toggle"),
                command(REFRESH, "refresh"),
                command(SORT, "sort"),
                window.into(),
            ],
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
            command_handler: Some(outline.clone()),
            tool_window_handler: Some(outline),
            ..Handlers::default()
        },
    }
}

/// The plugin of the language `acme` and its marks, built-in.
pub struct Shapes;

pub fn shapes_plugin() -> Plugin {
    Plugin {
        manifest: Manifest {
            id: "acme.shapes".into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: "0.4.0".into(),
            contributions: vec![
                Language {
                    id: LANGUAGE.into(),
                    name_key: "languages.acme".into(),
                    extensions: vec![LANGUAGE.into()],
                    file_names: Vec::new(),
                    comment: Some("//".into()),
                    block_comment: None,
                    brackets: Vec::new(),
                    auto_closing: Vec::new(),
                    grammar: None,
                }
                .into(),
                LanguageProvider {
                    id: PROVIDER.into(),
                    languages: vec![LANGUAGE.into()],
                    // A mark below leads to the implementations.
                    features: vec![Feature::Implementation, Feature::LineMarks],
                    completion_triggers: Vec::new(),
                    signature_triggers: Vec::new(),
                }
                .into(),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: SHAPES_STRINGS.into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            language_handler: Some(std::sync::Arc::new(Shapes)),
            ..Handlers::default()
        },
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

impl CommandHandler for Outline {
    fn run(&self, command: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        let done = match command.as_str() {
            TOGGLE => self.host.tool_windows.toggle(WINDOW.into()),
            REFRESH | SORT => self.host.tool_windows.refresh(WINDOW.into(), None),
            _ => Err(unexpected(&command)),
        };
        Box::pin(std::future::ready(done))
    }
}

impl ToolWindowHandler for Outline {
    fn tree_children(
        &self,
        _: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a tree"))))
    }

    fn list_items(&self, _: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        let items = ["Titles", "The name", "The actions", "Hide"].map(|name| ListItem {
            id: name.to_lowercase().replace(' ', "-"),
            label: Label::Data(name.into()),
            matches: Vec::new(),
            detail: None,
            icon: None,
            check: None,
        });
        Box::pin(std::future::ready(Ok(items.into())))
    }

    fn text(&self, _: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a text"))))
    }

    fn table_rows(
        &self,
        _: String,
        _: Option<TableSort>,
        _: u32,
        _: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a table"))))
    }

    fn form(&self, _: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a form"))))
    }

    fn event(&self, _: String, _: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }
}

/// Only the marks of the lines: the provider has no other feature.
impl LanguageHandler for Shapes {
    fn complete(
        &self,
        _: String,
        _: Place,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a completion"))))
    }

    fn resolve_completion(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a completion"))))
    }

    fn hover(&self, _: String, _: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        Box::pin(std::future::ready(Ok(None)))
    }

    fn signatures(
        &self,
        _: String,
        _: Place,
        _: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        Box::pin(std::future::ready(Ok(None)))
    }

    fn locate(
        &self,
        _: String,
        _: Place,
        _: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(std::future::ready(Ok(Vec::new())))
    }

    fn prepare_rename(
        &self,
        _: String,
        _: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        Box::pin(std::future::ready(Ok(None)))
    }

    fn rename(
        &self,
        _: String,
        _: Place,
        _: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a rename"))))
    }

    fn code_actions(
        &self,
        _: String,
        _: Document,
        _: Range,
        _: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(std::future::ready(Ok(Vec::new())))
    }

    fn resolve_code_action(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(std::future::ready(Ok(Vec::new())))
    }

    fn format(
        &self,
        _: String,
        _: Document,
        _: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        Box::pin(std::future::ready(Ok(None)))
    }

    fn document_symbols(
        &self,
        _: String,
        _: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        Box::pin(std::future::ready(Ok(Vec::new())))
    }

    fn line_marks(
        &self,
        _: String,
        _: Document,
        _: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        Box::pin(std::future::ready(Ok(marks())))
    }
}
