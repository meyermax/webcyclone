//! The plugin `packages`. It looks at the open files `package.json` and at the one of the root a moment after anything about
//! packages changed on the disk or in them, so that an install of thousands of files is one look.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range as Offsets,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    ProjectPaths, Runtime,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        diagnostics::{Diagnostic, Severity},
        document_handler::DocumentHandler,
        documents::{Document, DocumentEdits, DocumentEvent},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionEdit, CompletionItem,
            CompletionList, DocumentSymbol, Feature, HoverText, LanguageProvider, LineMark,
            Location, Place, RenameAnswer, RenameCheck, SignatureHelp, SignatureReason, SymbolKind,
            Target,
        },
        listeners::{DocumentListener, ProjectListener},
        manifest::{Contribution, Manifest, StringResource},
        notifications::{Notification, NotificationAction},
        processes::ProcessCommand,
        project::ProjectEvent,
        project_handler::ProjectHandler,
        text::{Range, TextEdit},
        texts::MessageArgument,
        values::ValueKind,
    },
};

use super::{
    installed::{self, Install, Wrong},
    list::{self, At, Dependency},
    range, types,
};
use crate::editor::{bookmarks::plugin::text_of, text};

pub const PLUGIN: &str = "packages";
/// Install Packages: of the file in front, or of the root of the project.
pub const INSTALL: &str = "packages.install";
/// Installs a package with types ([`NAME`]) for the file in front (L18).
pub const INSTALL_TYPES: &str = "packages.install-types";
pub const NAME: &str = "name";
/// The card that says that the packages are not the ones of the file.
pub const CHANGED: &str = "packages.changed";
const PROVIDER: &str = "packages.provider";
const FILE: &str = "package.json";
pub(super) const LANGUAGE: &str = "json";

/// So long nothing about packages changes before they are looked at.
const PAUSE: Duration = Duration::from_millis(500);

/// The fix that installs; the other one says which bytes get which text.
const TO_INSTALL: &str = "install";

#[derive(Default)]
struct Seen {
    /// Grows with every change.
    changes: u64,
    is_looking: bool,
    /// The files whose problems are published.
    published: BTreeSet<String>,
    /// What was wrong when the card was shown last: the same is not said twice.
    offered: Vec<(String, Wrong)>,
    /// The installs that were started here and have not ended.
    installing: usize,
    /// The latest versions of the packages that have a newer one than the installed, as the check of the day found them (N29,
    /// `crate::editor::language::package::latest`). Nothing is asked here.
    latest: BTreeMap<String, String>,
}

#[derive(Clone)]
pub struct Packages {
    host: Host,
    paths: Arc<ProjectPaths>,
    runtime: Arc<dyn Runtime>,
    seen: Arc<Mutex<Seen>>,
}

/// The plugin of a project. [`Packages::look_soon`] begins, once it is registered.
pub fn plugin(
    host: Host,
    paths: Arc<ProjectPaths>,
    runtime: Arc<dyn Runtime>,
) -> (Plugin, Packages) {
    let packages = Packages {
        host,
        paths,
        runtime,
        seen: Arc::default(),
    };
    let handler = Arc::new(packages.clone());
    let plugin = Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "editor.packages.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/packages.en.toml").into(),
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
    };
    (plugin, packages)
}

fn contributions() -> Vec<Contribution> {
    vec![
        Command {
            id: INSTALL.into(),
            title_key: "editor.packages.commands.install".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
        Command {
            id: INSTALL_TYPES.into(),
            title_key: "editor.packages.commands.install_types".into(),
            condition: None,
            // The list of ⌥⏎ runs it: a required parameter keeps it out of Find Action.
            parameters: vec![Parameter {
                name: NAME.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
        LanguageProvider {
            id: PROVIDER.into(),
            languages: vec![LANGUAGE.into()],
            features: vec![Feature::Completion, Feature::CodeActions],
            completion_triggers: ["\"", "@", "/"].map(str::to_owned).into(),
            signature_triggers: Vec::new(),
        }
        .into(),
        DocumentListener {
            languages: vec![LANGUAGE.into()],
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        Notification {
            id: CHANGED.into(),
            severity: Severity::Warning,
            text_key: "editor.packages.changed".into(),
            actions: vec![NotificationAction {
                title_key: "editor.packages.install".into(),
                command: INSTALL.into(),
            }],
        }
        .into(),
    ]
}

/// Whether it is a file of a person: every package has one of its own.
pub(super) fn is_its(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    parts.next() == Some(FILE) && parts.all(|part| part != "node_modules")
}

impl Packages {
    fn lock(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The check of the day has found these.
    pub fn learn_the_latest(&self, latest: BTreeMap<String, String>) {
        self.lock().latest = latest;
    }

    /// Looks when nothing has changed for a while.
    pub fn look_soon(&self) {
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
                own.look();
                let mut seen = own.lock();
                if seen.changes == before {
                    seen.is_looking = false;
                    return;
                }
            }
        }));
    }

    /// Reads the disk: not on the thread that draws (AR-4).
    fn look(&self) {
        let documents = &self.host.documents;
        let mut open = BTreeSet::new();
        for Document { path, .. } in documents.open_documents() {
            let text = documents.text(path.clone()).filter(|_| is_its(&path));
            let (Some(text), Some(directory)) = (text, self.directory_of(&path)) else {
                continue;
            };
            let wrong = installed::wrong(&text.text, &directory);
            let found = wrong.iter().map(|wrong| diagnostic(&text.text, wrong));
            self.publish(&path, Some(text.version), found.collect());
            open.insert(path);
        }
        let before = std::mem::replace(&mut self.lock().published, open.clone());
        for closed in before.difference(&open) {
            self.publish(closed, None, Vec::new());
        }
        self.offer();
    }

    /// An error is of a document that changed or of a project that closes: the next look says it again.
    fn publish(&self, path: &str, version: Option<u32>, found: Vec<Diagnostic>) {
        let diagnostics = &self.host.diagnostics;
        let _ = diagnostics.publish(PROVIDER.into(), path.into(), version, found);
    }

    fn directory_of(&self, path: &str) -> Option<PathBuf> {
        let file = self.paths.absolute(path).ok()?;
        file.parent().map(Path::to_owned)
    }

    /// Shows or takes back the card about the file of the root, as it is on the disk: not while a person types in it.
    fn offer(&self) {
        // Nothing is installed in a project that is not trusted; its trust is a change too.
        if !self.host.project.is_trusted() {
            return;
        }
        let root = self.paths.root();
        let text = installed::read(&root.join(FILE)).unwrap_or_default();
        let wrong = installed::wrong(&text, root).into_iter();
        let wrong: Vec<_> = wrong.map(|(it, wrong)| (it.name, wrong)).collect();
        {
            let mut seen = self.lock();
            if seen.installing > 0 || seen.offered == wrong {
                return;
            }
            seen.offered.clone_from(&wrong);
        }
        let notifications = &self.host.notifications;
        // A card that cannot be shown is no reason for another one.
        let _ = match wrong.is_empty() {
            true => notifications.hide(CHANGED.into()),
            false => {
                let program = installed::install_of(root, root).manager.program();
                let arguments = vec![MessageArgument {
                    name: "manager".into(),
                    value: program.into(),
                }];
                notifications.show(CHANGED.into(), arguments)
            }
        };
    }

    /// Runs the package manager for this file in a tab of the terminal, which refuses it in a project that is not trusted.
    async fn install(&self, path: &str) -> Result<(), ApiError> {
        let file = self.paths.absolute(path)?;
        // The manager reads the disk.
        self.host.documents.save(vec![path.to_owned()]).await?;
        let root = self.paths.root();
        let Install { manager, directory } =
            installed::install_of(file.parent().unwrap_or(root), root);
        let install = Install { manager, directory };
        self.run_manager(&install, vec![TO_INSTALL.to_owned()])
            .await
    }

    /// Adds a package with types to the nearest `package.json` above a file, with the manager of the project.
    async fn install_types(&self, path: &str, name: &str) -> Result<(), ApiError> {
        if !types::is_a_name(name) {
            return Err(unexpected(name));
        }
        let file = self.paths.absolute(path)?;
        let root = self.paths.root();
        let above = file.ancestors().skip(1);
        let mut above = above.take_while(|directory| directory.starts_with(root));
        let directory = above.find(|directory| directory.join(FILE).is_file());
        let directory = directory.unwrap_or(root);
        let manager = installed::install_of(directory, root).manager;
        let install = Install {
            manager,
            directory: directory.to_owned(),
        };
        let arguments = types::arguments(&install, name);
        self.run_manager(&install, arguments).await
    }

    /// The package manager in a tab of the terminal; what is installed is looked at again after it.
    async fn run_manager(&self, install: &Install, arguments: Vec<String>) -> Result<(), ApiError> {
        let program = install.manager.program();
        let title = format!("{program} {}", arguments.first().map_or("", String::as_str));
        let command = ProcessCommand {
            directory: Some(install.directory.to_string_lossy().into_owned()),
            ..ProcessCommand::new(program, arguments)
        };
        let terminals = self.host.terminals.clone();
        let run = terminals.run(title, command).await?;
        {
            let mut seen = self.lock();
            seen.installing += 1;
            // What is still wrong after it is said again.
            seen.offered.clear();
        }
        let _ = self.host.notifications.hide(CHANGED.into());
        let own = self.clone();
        self.runtime.spawn(Box::pin(async move {
            let _ = terminals.wait(run).await;
            own.lock().installing -= 1;
            own.look_soon();
        }));
        Ok(())
    }

    /// The text of this version of a `package.json`.
    fn text_of(&self, document: &Document) -> Option<String> {
        let text = self.host.documents.text(document.path.clone());
        let text = text.filter(|text| text.version == document.version && is_its(&document.path));
        text.map(|text| text.text)
    }

    /// The packages at the range that have a newer version than their own range names, with the range that names it.
    fn outdated_at(&self, text: &str, range: Range) -> Vec<(Dependency, String)> {
        let latest = self.lock().latest.clone();
        let packages = list::dependencies(text).into_iter();
        let outdated = packages.filter_map(|package| {
            let whole = range_of(text, &(package.name_at.start..package.wanted_at.end));
            let latest = latest.get(&package.name)?;
            // A tag, a folder and an address stay: they are no range of versions.
            range::allows(&package.wanted, latest)?;
            let new = taken(&package.wanted, latest);
            let is_meant = touches(whole, range) && new != package.wanted;
            is_meant.then_some((package, new))
        });
        outdated.collect()
    }

    fn completions(&self, place: &Place) -> Option<Vec<CompletionItem>> {
        let path = &place.document.path;
        let text = self.host.documents.text(path.clone())?;
        if !is_its(path) || text.version != place.document.version {
            return None;
        }
        let text = text.text;
        let caret = text::offset(&text, place.position);
        let directory = self.directory_of(path)?;
        let item = |label: String, at: &Offsets<usize>, order: usize| CompletionItem {
            kind: SymbolKind::Module,
            detail: None,
            origin: None,
            filter_text: None,
            sort_text: Some(format!("{order:04}")),
            edit: Some(CompletionEdit {
                new_text: label.clone(),
                insert: range_of(&text, &(at.start..caret)),
                replace: range_of(&text, at),
            }),
            preselected: false,
            deprecated: false,
            data: String::new(),
            label,
        };
        Some(match list::at(&text, caret)? {
            At::Name(at) => {
                let mut names = installed::names(&directory);
                for there in list::dependencies(&text) {
                    if there.name_at != at {
                        names.remove(&there.name);
                    }
                }
                let names = names.into_iter().enumerate();
                names.map(|(order, name)| item(name, &at, order)).collect()
            }
            At::Version(name, at) => {
                let is_there = |name: &String| list::is_a_name(name);
                let name = Some(name).filter(is_there)?;
                let version = installed::version_of(&directory, &name)?;
                let ways = ["^", "~", ""].into_iter().enumerate();
                ways.map(|(order, way)| item(format!("{way}{version}"), &at, order))
                    .collect()
            }
        })
    }
}

fn touches(one: Range, other: Range) -> bool {
    one.start <= other.end && other.start <= one.end
}

fn range_of(text: &str, at: &Offsets<usize>) -> Range {
    Range {
        start: text::position(text, at.start),
        end: text::position(text, at.end),
    }
}

fn diagnostic(text: &str, (dependency, wrong): &(Dependency, Wrong)) -> Diagnostic {
    let name = &dependency.name;
    let (at, message) = match wrong {
        Wrong::Missing => (
            &dependency.name_at,
            t!("editor.packages.missing", name = name),
        ),
        Wrong::Other(version) => (
            &dependency.wanted_at,
            t!("editor.packages.other", name = name, version = version),
        ),
    };
    Diagnostic {
        range: range_of(text, at),
        severity: Severity::Warning,
        message: message.into_owned(),
        code: None,
        source: None,
        tags: Vec::new(),
        related: Vec::new(),
    }
}

/// The range that allows the version that is there, written as the one of the person: `~17.0.2` for `~18.2.0`.
fn taken(wanted: &str, version: &str) -> String {
    let is_pinned = range::Version::of(wanted).is_some();
    let way = match wanted.starts_with('~') {
        true => "~",
        false if is_pinned => "",
        false => "^",
    };
    format!("{way}{version}")
}

#[cfg(test)]
#[test]
fn r26_a_new_range_is_written_as_the_old_one() {
    for (wanted, new) in [
        ("^18.2.0", "^19.1.0"),
        ("~18.2", "~19.1.0"),
        ("18.2.0", "19.1.0"),
        ("18.x", "^19.1.0"),
        (">=16 <19", "^19.1.0"),
        ("*", "^19.1.0"),
    ] {
        assert_eq!(taken(wanted, "19.1.0"), new, "{wanted}");
    }
}

impl DocumentHandler for Packages {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let is_about = match &event {
            DocumentEvent::Opened(document) | DocumentEvent::Saved(document) => {
                is_its(&document.path)
            }
            DocumentEvent::Changed(change) => is_its(&change.path),
            DocumentEvent::Closed(path) => is_its(path),
            DocumentEvent::Lost => true,
            DocumentEvent::IndentationChanged(_) | DocumentEvent::SelectionChanged(_) => false,
        };
        if is_about {
            self.look_soon();
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl ProjectHandler for Packages {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let is_about = match &event {
            ProjectEvent::FilesChanged(files) => {
                let mut files = files.iter();
                files.any(|file| installed::is_about_packages(&file.path))
            }
            ProjectEvent::Rescan(_) | ProjectEvent::TrustChanged(_) => true,
            ProjectEvent::ProgramEnded(_) => false,
        };
        if is_about {
            self.look_soon();
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

impl CommandHandler for Packages {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let front = self.host.documents.active().map(|editor| editor.path);
            if command == INSTALL_TYPES {
                let name = text_of(&args, NAME).unwrap_or_default();
                return self
                    .install_types(front.as_deref().unwrap_or(FILE), name)
                    .await;
            }
            if command != INSTALL {
                return Err(unexpected(&command));
            }
            let path = front.filter(|path| is_its(path));
            self.install(path.as_deref().unwrap_or(FILE)).await
        })
    }
}

/// The core asks only for the features of the manifest.
fn no<'a, T: Send + 'a>(function: &str) -> BoxFuture<'a, Result<T, ApiError>> {
    Box::pin(std::future::ready(Err(unexpected(function))))
}

fn unexpected(what: &str) -> ApiError {
    ApiError {
        code: "packages.unexpected-call".into(),
        place: what.into(),
        message: "the plugin has no such command and no such feature".into(),
        expected: "a command or a feature of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

impl LanguageHandler for Packages {
    fn complete(
        &self,
        _provider: String,
        place: Place,
        _trigger: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        Box::pin(async move {
            Ok(CompletionList {
                items: self.completions(&place).unwrap_or_default(),
                incomplete: false,
            })
        })
    }

    fn resolve_completion(
        &self,
        _provider: String,
        _document: Document,
        _data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        let nothing_more = CompletionDetails {
            detail: None,
            documentation: None,
            additional_edits: Vec::new(),
        };
        Box::pin(std::future::ready(Ok(nothing_more)))
    }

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
            let text = self.text_of(&document);
            let (Some(text), Some(directory)) = (text, self.directory_of(&document.path)) else {
                return Ok(Vec::new());
            };
            let mut wrong = installed::wrong(&text, &directory);
            wrong.retain(|wrong| touches(diagnostic(&text, wrong).range, range));
            let fix = |title: String, preferred: bool, data: String| CodeAction {
                title,
                kind: CodeActionKind::QuickFix,
                preferred,
                data,
            };
            let mut fixes = Vec::new();
            if !wrong.is_empty() {
                let manager = installed::install_of(&directory, self.paths.root()).manager;
                let title = t!("editor.packages.run_install", manager = manager.program());
                fixes.push(fix(title.into_owned(), true, TO_INSTALL.into()));
            }
            let written = |dependency: &Dependency, new: &str| {
                let Offsets { start, end } = dependency.wanted_at;
                format!("{start} {end} {new}")
            };
            for (dependency, wrong) in &wrong {
                if let Wrong::Other(version) = wrong {
                    let new = taken(&dependency.wanted, version);
                    let title = t!("editor.packages.take", range = new).into_owned();
                    fixes.push(fix(title, false, written(dependency, &new)));
                }
            }
            for (dependency, new) in self.outdated_at(&text, range) {
                let title = t!("editor.packages.update", range = new).into_owned();
                fixes.push(fix(title, false, written(&dependency, &new)));
            }
            Ok(fixes)
        })
    }

    fn resolve_code_action(
        &self,
        _provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(async move {
            if data == TO_INSTALL {
                self.install(&document.path).await?;
                return Ok(Vec::new());
            }
            let mut parts = data.splitn(3, ' ');
            let mut number = || parts.next()?.parse::<usize>().ok();
            let (Some(start), Some(end)) = (number(), number()) else {
                return Err(unexpected("resolve-code-action"));
            };
            let new_text = parts.next().unwrap_or_default().to_owned();
            let text = self.host.documents.text(document.path.clone());
            // The core refuses the edits of another version.
            let text = text.map(|text| text.text).unwrap_or_default();
            Ok(vec![DocumentEdits {
                path: document.path,
                version: Some(document.version),
                edits: vec![TextEdit {
                    range: range_of(&text, &(start..end)),
                    new_text,
                }],
            }])
        })
    }

    fn hover(&self, _: String, _: Place) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        no("hover")
    }

    fn signatures(
        &self,
        _: String,
        _: Place,
        _: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        no("signatures")
    }

    fn locate(
        &self,
        _: String,
        _: Place,
        _: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        no("locate")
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

    fn format(
        &self,
        _: String,
        _: Document,
        _: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        no("format")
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
