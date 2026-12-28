//! The plugin `shell` (L25, LG-072, RN-21, docs/decisions/0208): ShellCheck looks at the open scripts when nobody types, shfmt
//! formats them. Both are programs of the computer; in a project that the person does not trust nothing runs.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range as Offsets,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    Runtime,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        diagnostics::{Diagnostic, Severity},
        document_handler::DocumentHandler,
        documents::{Document, DocumentEdits, DocumentEvent},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol, Feature,
            HoverText, LanguageProvider, LineMark, Location, Place, RenameAnswer, RenameCheck,
            SignatureHelp, SignatureReason, Target,
        },
        listeners::{DocumentListener, ProjectListener},
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem},
        notifications::Notification,
        processes::Process,
        project::ProjectEvent,
        project_handler::ProjectHandler,
        settings::Setting,
        text::{Range, TextEdit},
        values::{Value, ValueKind},
    },
    shell_scripts::{self, Comment, Level},
};

use super::{
    program::{self, Asked, PROCESS, Program, Wrong},
    rules::{self, Part, Shell},
};
use crate::editor::{menu::items::INSERT, text};

pub const PLUGIN: &str = "shell";
const PROVIDER: &str = "shell.provider";
pub const LANGUAGE: &str = "shellscript";
/// Whether ShellCheck looks at the scripts.
pub const CHECKS: &str = "shell.check";
/// Opens the page that explains a command.
pub const EXPLAIN: &str = "shell.explain";
const NOT_INSTALLED: &str = "shell.not-installed";
const IN_A_SCRIPT: &str = "editor && editor-language == shellscript";
/// A longer script was made by a program.
const LONGEST: usize = 1024 * 1024;
/// So long nobody types before a script is looked at.
const PAUSE: Duration = Duration::from_millis(500);
/// ShellCheck found something, or nothing; everything else is a mistake of the call.
const ANSWERS: [Option<i32>; 2] = [Some(0), Some(1)];

/// What is known of an open script.
struct Known {
    version: u32,
    comments: Vec<Comment>,
}

#[derive(Default)]
struct Seen {
    /// Grows with every change.
    changes: u64,
    is_looking: bool,
    scripts: BTreeMap<String, Known>,
    /// The person was told that there is no ShellCheck.
    has_told: bool,
}

#[derive(Clone)]
pub struct Scripts {
    host: Host,
    runtime: Arc<dyn Runtime>,
    seen: Arc<Mutex<Seen>>,
}

pub fn plugin(host: Host, runtime: Arc<dyn Runtime>) -> Plugin {
    let handler = Arc::new(Scripts {
        host,
        runtime,
        seen: Arc::default(),
    });
    Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "editor.shell.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/shell.en.toml").into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            document_handler: Some(handler.clone()),
            language_handler: Some(handler.clone()),
            project_handler: Some(handler),
            ..Handlers::default()
        },
    }
}

fn contributions() -> Vec<Contribution> {
    let path = |program: Program, description: &str| {
        Contribution::from(Setting {
            key: program.setting().into(),
            kind: ValueKind::Text,
            default: "".into(),
            description_key: description.into(),
            choices: Vec::new(),
            program: true,
        })
    };
    vec![
        LanguageProvider {
            id: PROVIDER.into(),
            languages: vec![LANGUAGE.into()],
            features: vec![Feature::CodeActions, Feature::Formatting],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        DocumentListener {
            languages: vec![LANGUAGE.into()],
            selections: false,
        }
        .into(),
        ProjectListener {
            file_changes: false,
        }
        .into(),
        Process { id: PROCESS.into() }.into(),
        Command {
            id: EXPLAIN.into(),
            title_key: "editor.shell.explain".into(),
            condition: Some(IN_A_SCRIPT.into()),
            parameters: Vec::new(),
        }
        .into(),
        MenuItem {
            command: EXPLAIN.into(),
            menu: Menu::Editor,
            group: INSERT,
            order: 0,
        }
        .into(),
        Setting {
            key: CHECKS.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: "editor.shell.settings.check".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        path(Program::ShellCheck, "editor.shell.settings.shellcheck_path"),
        path(Program::Shfmt, "editor.shell.settings.shfmt_path"),
        Notification {
            id: NOT_INSTALLED.into(),
            severity: Severity::Information,
            text_key: "editor.shell.not_installed".into(),
            actions: Vec::new(),
        }
        .into(),
    ]
}

fn range_of(text: &str, range: &Offsets<usize>) -> Range {
    Range {
        start: text::position(text, range.start),
        end: text::position(text, range.end),
    }
}

fn edit_of(text: &str, (range, new): &(Offsets<usize>, String)) -> TextEdit {
    TextEdit {
        range: range_of(text, range),
        new_text: new.clone(),
    }
}

fn touches(one: Range, other: Range) -> bool {
    one.start <= other.end && other.start <= one.end
}

/// The directory of a file of the project, or of another one.
fn directory_of(path: &str) -> Option<String> {
    let (directory, _) = path.rsplit_once('/')?;
    (!directory.is_empty()).then(|| directory.to_owned())
}

fn diagnostic(text: &str, comment: &Comment) -> Diagnostic {
    Diagnostic {
        range: range_of(text, &comment.range),
        severity: match comment.level {
            Level::Error => Severity::Error,
            Level::Warning => Severity::Warning,
            Level::Info => Severity::Information,
            Level::Style => Severity::Hint,
        },
        message: comment.message.clone(),
        code: Some(format!("SC{}", comment.code)),
        source: Some("ShellCheck".into()),
        tags: Vec::new(),
        related: Vec::new(),
    }
}

impl Scripts {
    fn lock(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The text of this version of a script; `None` for one that is another by now.
    fn read(&self, document: &Document) -> Option<String> {
        let text = self.host.documents.text(document.path.clone())?;
        let is_it = text.version == document.version && text.text.len() <= LONGEST;
        is_it.then_some(text.text)
    }

    /// Looks at the open scripts when nothing has changed for a while.
    fn look_soon(&self) {
        let mut seen = self.lock();
        seen.changes += 1;
        if std::mem::replace(&mut seen.is_looking, true) {
            return;
        }
        drop(seen);
        let own = self.clone();
        self.runtime.spawn(Box::pin(async move {
            loop {
                let before = own.lock().changes;
                own.runtime.timer(PAUSE).await;
                if own.lock().changes != before {
                    continue;
                }
                own.look().await;
                let mut seen = own.lock();
                if seen.changes == before {
                    seen.is_looking = false;
                    return;
                }
            }
        }));
    }

    async fn look(&self) {
        let is_on = self.host.settings.get(CHECKS.into());
        let is_on = !matches!(is_on, Ok(Value::Boolean(false)));
        let mut open = BTreeSet::new();
        for document in self.host.documents.open_documents() {
            if document.language != LANGUAGE {
                continue;
            }
            let path = document.path.clone();
            open.insert(path.clone());
            let known = self.lock().scripts.get(&path).map(|known| known.version);
            if is_on && known == Some(document.version) {
                continue;
            }
            let Some(text) = self.read(&document) else {
                continue;
            };
            let comments = match is_on {
                true => self.check(&path, &text).await,
                false => Ok(Vec::new()),
            };
            let comments = match comments {
                Ok(comments) => comments,
                Err(Wrong::Missing) => {
                    self.tell_once();
                    Vec::new()
                }
                // The next look asks again, after the person trusts the project or changes the script.
                Err(Wrong::Untrusted | Wrong::Failed(_)) => continue,
            };
            let found = comments.iter().map(|comment| diagnostic(&text, comment));
            self.publish(&path, Some(document.version), found.collect());
            let version = document.version;
            let known = Known { version, comments };
            self.lock().scripts.insert(path, known);
        }
        let mut closed = Vec::new();
        self.lock().scripts.retain(|path, _| {
            let is_open = open.contains(path);
            if !is_open {
                closed.push(path.clone());
            }
            is_open
        });
        for closed in closed {
            self.publish(&closed, None, Vec::new());
        }
    }

    fn tell_once(&self) {
        if !std::mem::replace(&mut self.lock().has_told, true) {
            let notifications = &self.host.notifications;
            let _ = notifications.show(NOT_INSTALLED.into(), Vec::new());
        }
    }

    /// An error is of a document that changed or of a project that closes: the next look says it again.
    fn publish(&self, path: &str, version: Option<u32>, found: Vec<Diagnostic>) {
        let diagnostics = &self.host.diagnostics;
        let _ = diagnostics.publish(PROVIDER.into(), path.into(), version, found);
    }

    /// What ShellCheck says of a script.
    async fn check(&self, path: &str, text: &str) -> Result<Vec<Comment>, Wrong> {
        let Some(shell) = rules::shell_of(path, text) else {
            return Ok(Vec::new());
        };
        // It reads the files that the script takes in with `source`, and its own settings, from the directory of the script.
        let mut arguments = vec!["--format=json1", "--external-sources"];
        let named;
        if let Shell::Named(shell) = shell {
            named = format!("--shell={shell}");
            arguments.push(&named);
        }
        arguments.push("-");
        let asked = Asked {
            arguments: arguments.into_iter().map(str::to_owned).collect(),
            directory: directory_of(path),
            input: text,
        };
        let (code, answer, said) =
            program::ask(&self.host, &self.runtime, Program::ShellCheck, asked).await?;
        let comments = shell_scripts::read(&answer, text).filter(|_| ANSWERS.contains(&code));
        comments.ok_or(Wrong::Failed(said))
    }

    /// The text after shfmt.
    async fn formatted(&self, document: &Document, text: &str) -> Result<String, ApiError> {
        let indentation = document.indentation;
        // None are a tab for each level.
        let blanks = if indentation.tabs {
            0
        } else {
            indentation.size
        };
        let name = document.path.rsplit('/').next().unwrap_or(&document.path);
        let asked = Asked {
            arguments: vec![
                format!("--indent={blanks}"),
                format!("--filename={name}"),
                "-".into(),
            ],
            directory: directory_of(&document.path),
            input: text,
        };
        let failed = |message: String| ApiError {
            code: "shell.not-formatted".into(),
            place: document.path.clone(),
            message,
            expected: "shfmt that formats the script".into(),
            fix: "install shfmt or name it in the setting shell.shfmt-path; mend what it says"
                .into(),
            source: None,
        };
        let answer = program::ask(&self.host, &self.runtime, Program::Shfmt, asked).await;
        match answer {
            Ok((Some(0), formatted, _)) => Ok(formatted),
            Ok((_, _, said)) => Err(failed(said.trim().to_owned())),
            Err(Wrong::Missing) => Err(failed(t!("editor.shell.no_shfmt").into_owned())),
            Err(Wrong::Untrusted) => Err(failed(t!("editor.shell.untrusted").into_owned())),
            Err(Wrong::Failed(said)) => Err(failed(said)),
        }
    }

    /// The fixes of what was found at a place: the one of ShellCheck, and a note that has it pass over the problem.
    fn fixes(&self, document: &Document, range: Range) -> Option<Vec<CodeAction>> {
        let text = self.read(document)?;
        let seen = self.lock();
        let known = seen.scripts.get(&document.path)?;
        if known.version != document.version {
            return None;
        }
        let here = known.comments.iter().enumerate();
        let here: Vec<(usize, &Comment)> = here
            .filter(|(_, comment)| touches(range_of(&text, &comment.range), range))
            .collect();
        let mends = here.iter().filter(|(_, comment)| !comment.fix.is_empty());
        let mends = mends.map(|(at, comment)| CodeAction {
            title: t!("editor.shell.fixes.apply", code = comment.code).into_owned(),
            kind: CodeActionKind::QuickFix,
            preferred: true,
            data: format!("fix {at}"),
        });
        let notes = here.iter().map(|(at, comment)| CodeAction {
            title: t!("editor.shell.fixes.ignore", code = comment.code).into_owned(),
            kind: CodeActionKind::QuickFix,
            preferred: false,
            data: format!("ignore {at}"),
        });
        Some(mends.chain(notes).collect())
    }

    /// The edits of a fix.
    fn edits(&self, document: &Document, data: &str) -> Option<Vec<TextEdit>> {
        let text = self.read(document)?;
        let (what, at) = data.split_once(' ')?;
        let seen = self.lock();
        let known = seen.scripts.get(&document.path)?;
        let comment = known.comments.get(at.parse::<usize>().ok()?)?;
        if known.version != document.version {
            return None;
        }
        Some(match what {
            "fix" => comment
                .fix
                .iter()
                .map(|edit| edit_of(&text, edit))
                .collect(),
            _ => {
                let note = rules::ignored(&text, comment.range.start, comment.code);
                vec![edit_of(&text, &note)]
            }
        })
    }

    async fn explain(&self) -> Result<(), ApiError> {
        let Some(active) = self.host.documents.active() else {
            return Ok(());
        };
        let Some(text) = self.host.documents.text(active.path) else {
            return Ok(());
        };
        let text = text.text;
        let selection = active.selection;
        let selection = match selection.start == selection.end {
            true => {
                let caret = text::offset(&text, active.caret);
                caret..caret
            }
            false => text::offset(&text, selection.start)..text::offset(&text, selection.end),
        };
        match rules::explained(&text, &selection) {
            Some(page) => self.host.system.open_url(page).await,
            None => Ok(()),
        }
    }
}

impl CommandHandler for Scripts {
    fn run(&self, command: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        match command.as_str() {
            EXPLAIN => Box::pin(self.explain()),
            _ => no("run"),
        }
    }
}

impl DocumentHandler for Scripts {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match &event {
            DocumentEvent::SelectionChanged(_) | DocumentEvent::IndentationChanged(_) => {}
            _ => self.look_soon(),
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl ProjectHandler for Scripts {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        if matches!(event, ProjectEvent::TrustChanged(true)) {
            self.look_soon();
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

/// The core asks only for what is in the manifest.
fn no<'a, T: Send + 'a>(function: &str) -> BoxFuture<'a, Result<T, ApiError>> {
    let error = ApiError {
        code: "shell.unexpected-call".into(),
        place: function.into(),
        message: "the plugin has no such feature".into(),
        expected: "a feature of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    };
    Box::pin(std::future::ready(Err(error)))
}

impl LanguageHandler for Scripts {
    fn code_actions(
        &self,
        _: String,
        document: Document,
        range: Range,
        kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        let is_a_fix = kind.is_none_or(|kind| kind == CodeActionKind::QuickFix);
        let fixes = is_a_fix.then(|| self.fixes(&document, range)).flatten();
        Box::pin(std::future::ready(Ok(fixes.unwrap_or_default())))
    }

    fn resolve_code_action(
        &self,
        _: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        // Of another version there is nothing: the list was of the one before.
        let edits = self.edits(&document, &data).map(|edits| DocumentEdits {
            path: document.path,
            version: Some(document.version),
            edits,
        });
        Box::pin(std::future::ready(Ok(edits.into_iter().collect())))
    }

    fn format(
        &self,
        _: String,
        document: Document,
        range: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        Box::pin(async move {
            let Some(text) = self.read(&document) else {
                return Ok(None);
            };
            let edits = match range {
                None => text::line_edits(&text, &self.formatted(&document, &text).await?),
                Some(range) => {
                    let selection =
                        text::offset(&text, range.start)..text::offset(&text, range.end);
                    let Some(part) = Part::of(&text, &selection) else {
                        return Ok(None);
                    };
                    let new = part.with(&self.formatted(&document, &part.text).await?);
                    vec![(part.range, new)]
                }
            };
            Ok(Some(
                edits.iter().map(|edit| edit_of(&text, edit)).collect(),
            ))
        })
    }

    fn complete(
        &self,
        _: String,
        _: Place,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        no("complete")
    }

    fn resolve_completion(
        &self,
        _: String,
        _: Document,
        _: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        no("resolve-completion")
    }

    fn hover(&self, _: String, _: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        no("hover")
    }

    fn locate(
        &self,
        _: String,
        _: Place,
        _: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        no("locate")
    }

    fn signatures(
        &self,
        _: String,
        _: Place,
        _: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        no("signatures")
    }

    fn prepare_rename(
        &self,
        _: String,
        _: Place,
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        no("prepare-rename")
    }

    fn rename(
        &self,
        _: String,
        _: Place,
        _: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        no("rename")
    }

    fn document_symbols(
        &self,
        _: String,
        _: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        no("document-symbols")
    }

    fn line_marks(
        &self,
        _: String,
        _: Document,
        _: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        no("line-marks")
    }
}
