//! A third-party plugin of the tests and the pictures of step 8 of stage 4 (PL-6, PL-7, PL-8,
//! docs/decisions/0075): code of this repository registered as `TrustLevel::ThirdParty`, as the host of plugins
//! will run one in WASM. It knows no language: it listens to every document and is asked about every one.
//!
//! - `console.log` is a warning without a source of its own (Problems names the plugin), with the quick fix
//!   "Remove console.log", a wavy underline, an icon on the margin whose click removes the line, and a mark on
//!   the scroll bar.
//! - The other kinds of decorations, for the pictures: `debugger` is struck out on a background, `TODO` is
//!   colored and underlined, `unused` is faded.

use webcyclone_core::api::{
    BoxFuture, Handlers, Host, Plugin, VERSION,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    decorations::{Decoration, DecorationKind, DecorationSource, GutterIcon, Underline},
    diagnostics::{Diagnostic, Severity},
    document_handler::DocumentHandler,
    documents::{Document, DocumentEdits, DocumentEvent},
    errors::ApiError,
    icons::Icon,
    language_handler::LanguageHandler,
    languages::{
        CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol, Feature,
        HoverText, LanguageProvider, LineMark, Location, Place, RenameAnswer, RenameCheck,
        SignatureHelp, SignatureReason, Target,
    },
    listeners::DocumentListener,
    manifest::{Contribution, Manifest, StringResource},
    positions::Lines,
    search::CommandTarget,
    text::{Position, Range, TextEdit},
    texts::Message,
    themes::ColorRole,
    values::{Value, ValueKind},
};

pub const PLUGIN: &str = "acme.console";
pub const CHECKS: &str = "acme.console.checks";
pub const MARKS: &str = "acme.console.marks";
/// Removes the line `line` (from zero) of the file `path`: the command of an icon.
pub const REMOVE: &str = "acme.console.remove";
/// What a diagnostic says, in the language of the provider.
pub const MESSAGE: &str = "console.log stays in the code";
/// The title of the quick fix.
pub const FIX: &str = "Remove console.log";
/// The name of the plugin and the tooltip of an icon, in its texts.
pub const NAME: &str = "Console checks";
pub const TOOLTIP: &str = "console.log stays in the code: click to remove the line";

const STRINGS: &str = "name = \"Console checks\"\n\
                       remove = \"Remove the line with console.log\"\n\
                       stays = \"console.log stays in the code: click to remove the line\"\n";

/// The plugin with the services of the host.
pub fn plugin(host: Host) -> Plugin {
    let console = std::sync::Arc::new(Console { host });
    Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "name".into(),
            version: "0.1.0".into(),
            api_version: VERSION.into(),
            contributions: contributions(),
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
            document_handler: Some(console.clone()),
            language_handler: Some(console.clone()),
            command_handler: Some(console),
            ..Handlers::default()
        },
    }
}

fn contributions() -> Vec<Contribution> {
    vec![
        DocumentListener {
            languages: Vec::new(),
            selections: false,
        }
        .into(),
        // Open to a third-party plugin with quick fixes only; no languages: all of them (PL-8).
        LanguageProvider {
            id: CHECKS.into(),
            languages: Vec::new(),
            features: vec![Feature::CodeActions],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        DecorationSource { id: MARKS.into() }.into(),
        Command {
            id: REMOVE.into(),
            title_key: "remove".into(),
            condition: None,
            parameters: vec![
                Parameter {
                    name: "path".into(),
                    kind: ValueKind::Text,
                    required: true,
                },
                Parameter {
                    name: "line".into(),
                    kind: ValueKind::Integer,
                    required: true,
                },
            ],
        }
        .into(),
    ]
}

struct Console {
    host: Host,
}

/// The ranges of a word in a text.
fn found(text: &str, lines: &Lines, word: &str) -> Vec<Range> {
    let found = text.match_indices(word);
    let found = found.map(|(offset, _)| lines.range(text, offset..offset + word.len()));
    found.collect()
}

fn decoration(range: Range, kind: DecorationKind) -> Decoration {
    Decoration { range, kind }
}

impl Console {
    /// Publishes what it finds and marks it, for the version it read.
    fn check(&self, path: &str) -> Result<(), ApiError> {
        let Some(text) = self.host.documents.text(path.into()) else {
            return Ok(());
        };
        let (version, text) = (text.version, text.text);
        let lines = Lines::new(&text);
        let calls = found(&text, &lines, "console.log");
        let diagnostics = calls.iter().map(|range| Diagnostic {
            range: *range,
            severity: Severity::Warning,
            message: MESSAGE.into(),
            code: Some("no-console".into()),
            // Problems says whose it is: the name of the plugin.
            source: None,
            tags: Vec::new(),
            related: Vec::new(),
        });
        self.host.diagnostics.publish(
            CHECKS.into(),
            path.into(),
            Some(version),
            diagnostics.collect(),
        )?;
        let mut marks = Vec::new();
        for range in calls {
            let underline = Underline {
                wavy: true,
                color: ColorRole::Warning,
            };
            marks.push(decoration(range, DecorationKind::Underline(underline)));
            let remove = CommandTarget {
                command: REMOVE.into(),
                arguments: vec![
                    Argument::new("path", path),
                    Argument::new("line", i64::from(range.start.line)),
                ],
            };
            let icon = GutterIcon {
                icon: Icon::Severity(Severity::Warning),
                tooltip: Some(Message::new("stays")),
                command: Some(remove),
            };
            marks.push(decoration(range, DecorationKind::GutterIcon(icon)));
            marks.push(decoration(range, DecorationKind::Ruler(ColorRole::Warning)));
        }
        for range in found(&text, &lines, "debugger") {
            marks.push(decoration(range, DecorationKind::Strikethrough));
            marks.push(decoration(
                range,
                DecorationKind::Background(ColorRole::Error),
            ));
        }
        for range in found(&text, &lines, "TODO") {
            marks.push(decoration(
                range,
                DecorationKind::TextColor(ColorRole::Info),
            ));
            let underline = Underline {
                wavy: false,
                color: ColorRole::Info,
            };
            marks.push(decoration(range, DecorationKind::Underline(underline)));
        }
        for range in found(&text, &lines, "unused") {
            marks.push(decoration(range, DecorationKind::Faded));
        }
        self.host
            .decorations
            .set(MARKS.into(), path.into(), Some(version), marks)
    }

    /// The edits that remove a whole line, for the version of the text that the plugin read.
    fn removal(&self, path: &str, line: u32) -> Option<DocumentEdits> {
        let text = self.host.documents.text(path.into())?;
        let whole = Range::new(Position::new(line, 0), Position::new(line + 1, 0));
        Some(DocumentEdits {
            path: path.into(),
            version: Some(text.version),
            edits: vec![TextEdit::new(whole, "")],
        })
    }
}

fn unexpected(what: &str) -> ApiError {
    ApiError::new(
        "acme.unexpected",
        format!("plugin {PLUGIN}"),
        format!("it was asked for {what}"),
        "quick fixes only",
        "ask for code actions",
    )
}

impl DocumentHandler for Console {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                DocumentEvent::Opened(document) => self.check(&document.path),
                DocumentEvent::Changed(change) => self.check(&change.path),
                _ => Ok(()),
            }
        })
    }
}

impl CommandHandler for Console {
    /// Removes the line of an icon: one step of undo (PL-7).
    fn run(
        &self,
        command: String,
        arguments: Vec<Argument>,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let argument = |name: &str| {
                let found = arguments.iter().find(|argument| argument.name == name);
                found.map(|argument| argument.value.clone())
            };
            let (Some(Value::Text(path)), Some(Value::Integer(line))) =
                (argument("path"), argument("line"))
            else {
                return Err(unexpected(&command));
            };
            let line = u32::try_from(line).map_err(|_| unexpected(&command))?;
            let Some(removal) = self.removal(&path, line) else {
                return Ok(());
            };
            self.host.documents.apply(vec![removal]).await
        })
    }
}

impl LanguageHandler for Console {
    /// The fix of each `console.log` on the lines of the range; `data` is its line.
    fn code_actions(
        &self,
        _provider: String,
        document: Document,
        range: Range,
        kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(async move {
            if kind.is_some_and(|kind| kind != CodeActionKind::QuickFix) {
                return Ok(Vec::new());
            }
            let Some(text) = self.host.documents.text(document.path) else {
                return Ok(Vec::new());
            };
            let lines = text.text.lines().enumerate();
            let calls = lines.filter(|(_, line)| line.contains("console.log"));
            let actions = calls
                .map(|(line, _)| line as u32)
                .filter(|line| (range.start.line..=range.end.line).contains(line))
                .map(|line| CodeAction {
                    title: FIX.into(),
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
        _: String,
        _: Place,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        Box::pin(async { Err(unexpected("complete")) })
    }

    fn resolve_completion(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        Box::pin(async { Err(unexpected("resolve-completion")) })
    }

    fn hover(&self, _: String, _: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        Box::pin(async { Err(unexpected("hover")) })
    }

    fn signatures(
        &self,
        _: String,
        _: Place,
        _: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        Box::pin(async { Err(unexpected("signatures")) })
    }

    fn locate(
        &self,
        _: String,
        _: Place,
        _: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(async { Err(unexpected("locate")) })
    }

    fn prepare_rename(
        &self,
        _: String,
        _: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        Box::pin(async { Err(unexpected("prepare-rename")) })
    }

    fn rename(
        &self,
        _: String,
        _: Place,
        _: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        Box::pin(async { Err(unexpected("rename")) })
    }

    fn format(
        &self,
        _: String,
        _: Document,
        _: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        Box::pin(async { Err(unexpected("format")) })
    }

    fn document_symbols(
        &self,
        _: String,
        _: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        Box::pin(async { Err(unexpected("document-symbols")) })
    }

    fn line_marks(
        &self,
        _: String,
        _: Document,
        _: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        Box::pin(async { Err(unexpected("line-marks")) })
    }
}
