//! Built-in plugin: the client of the TypeScript language server, `tsc --lsp` of TypeScript 7 (NAV-1,
//! NAV-2, REL-1).
//!
//! It sees nothing but the plugin API (AR-3): documents come as events, the server is a process of the
//! core, the package of the server a download of the core. Who does what and why:
//! `docs/decisions/0025-lsp-client.md`.
//!
//! - [`conversation`]: the server is found, started, talked to, started again when it fails;
//! - [`sync`]: what the server knows about the documents;
//! - [`features`]: completion, hover and signatures;
//! - [`locate`]: TypeScript of the project or the downloaded one.

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::Waker,
};

use serde_json::Value;
use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin, VERSION,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    diagnostics::Severity,
    document_handler::DocumentHandler,
    documents::{DocumentEvent, Indentation},
    downloads::{Download, DownloadContent},
    errors::ApiError,
    languages::{Feature, LanguageProvider},
    listeners::{DocumentListener, ProjectListener},
    manifest::{Contribution, Manifest, StringResource},
    notifications::{Notification, NotificationAction},
    processes::Process,
    project::ProjectEvent,
    project_handler::ProjectHandler,
    search::{SearchKind, SearchSource},
    settings::Setting,
    status_bar::{Side, StatusItem},
    values::{Value as SettingValue, ValueKind},
};

mod conversation;
mod diagnostics;
mod features;
mod framing;
mod glob;
mod locate;
mod marks;
mod navigation;
mod prettier;
mod status;
mod sync;
mod uri;

use glob::Glob;

const PROVIDER: &str = "lsp.typescript";
/// The formatting of Prettier of the project, asked before the server (ED-6).
const PRETTIER: &str = "lsp.prettier";
/// The symbols of the project for Search Everywhere (NAV-6).
const SYMBOLS: &str = "lsp.symbols";
const STATUS: &str = "lsp.status";
const CONVERSATION: &str = "lsp.conversation";
const INSTALLATION: &str = "lsp.installation";
const SERVER: &str = "lsp.server";
const PACKAGE: &str = "lsp.package";
/// Starts the server again, also after it was stopped for good.
pub const RESTART: &str = "lsp.restart";
/// Downloads the pinned version of the server.
pub const DOWNLOAD: &str = "lsp.download";
const MISSING: &str = "lsp.missing";
const UNTRUSTED: &str = "lsp.untrusted";
const CRASHED: &str = "lsp.crashed";
const DOWNLOAD_FAILED: &str = "lsp.download-failed";
const MESSAGE_ERROR: &str = "lsp.message-error";
const MESSAGE_WARNING: &str = "lsp.message-warning";
const MESSAGE_INFO: &str = "lsp.message-info";

/// The languages of the server: the `languageId` of the protocol is the same name.
pub const LANGUAGES: [&str; 4] = [
    "typescript",
    "typescriptreact",
    "javascript",
    "javascriptreact",
];

/// The version that is downloaded when the project has none (docs/decisions/0025: why this one).
pub const PINNED: &str = "7.0.2";

/// The name of the platform in the names of the packages of TypeScript (`process.platform` and
/// `process.arch` of Node) and the `dist.integrity` of the package of [`PINNED`] for it, as
/// registry.npmjs.org gave them on 2026-11-26.
const NATIVE: Option<(&str, &str)> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some((
        "darwin-arm64",
        "gowzar9MwS/aRWp6f3a4KUqzRjAZjOsmGNCM6LcTgXum+dBfgsBVMN+AgvOCCbguXyick6LJhpBszxMebJ8syA==",
    ))
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some((
        "darwin-x64",
        "SZ9xZInqApNlNGc9s0W1VSsktYSOe9cFqNOIqmN1Gs8SmkjKZYFt017G4VwPxASInODuAdbTW7sXiFUf893RgA==",
    ))
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some((
        "linux-x64",
        "EYdf2cNg7rgCWJnxCdJ+F3V39O8ihb37eHAu1LK8oAFizgTQbPOK7zHHXbPt8rX24COqODXeI3sIf0fCXG7H/A==",
    ))
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some((
        "linux-arm64",
        "Qh4eU4/y3yDjnfjjyPYihMj5/ODIlmt+Bzu17OI+fiSRDW57QmU5SiN63exPRNJPKUzcc1INa1NXdrJ+MqHjUQ==",
    ))
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some((
        "win32-x64",
        "0BQ3HkAHHlKLSp1qRvf3SUhGpGsDuhB/jgFw75guyqbxJqEaS0Cw/VFO8i2nHglJUzQCRtMMR/IBAKE3ETMC4g==",
    ))
} else if cfg!(all(windows, target_arch = "aarch64")) {
    Some((
        "win32-arm64",
        "Gyl1Vy6OsWesLzmq+EP0Fb7b4Nid5232AvcA2SFcdYreldpNtYFFofPjnt62y9hQy7VTaZp65ICJjuAQRaVcIQ==",
    ))
} else {
    None
};

/// The name of the platform in the names of the packages of TypeScript, `darwin-arm64`; `None` where there
/// is no package.
pub fn platform() -> Option<&'static str> {
    NATIVE.map(|(platform, _)| platform)
}

/// The program of the server in its package.
pub const EXECUTABLE: &str = if cfg!(windows) { "tsc.exe" } else { "tsc" };

/// The address of the package of the pinned version for this platform.
pub fn package_url() -> Option<String> {
    NATIVE.map(|(platform, _)| {
        format!(
            "https://registry.npmjs.org/@typescript/typescript-{platform}/-/typescript-{platform}-{PINNED}.tgz"
        )
    })
}

/// Its `dist.integrity` without `sha512-`.
pub fn package_sha512() -> Option<&'static str> {
    NATIVE.map(|(_, sha512)| sha512)
}

/// A language server described by data, as a third-party plugin would describe it in its manifest (stage 4,
/// PL-11): the client runs it as it runs TypeScript 7.
#[derive(Clone, Debug)]
pub struct Description {
    /// What the status bar calls it: `JSON`.
    pub title: String,
    /// The languages of the documents it gets; the `languageId` is the same name.
    pub languages: Vec<String>,
    pub program: ServerProgram,
    pub arguments: Vec<String>,
    /// `initializationOptions` of `initialize`.
    pub initialization: Value,
    /// What `workspace/configuration` answers, by section, and what `didChangeConfiguration` sends.
    pub settings: Value,
    pub features: Vec<Feature>,
    pub completion_triggers: Vec<String>,
    pub signature_triggers: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum ServerProgram {
    /// An absolute path, or one relative to the root: then only in a trusted project (SEC-2).
    Command(String),
    /// A pinned archive (SEC-3) and the program in it.
    Download {
        url: String,
        sha512: String,
        content: DownloadContent,
        program: String,
    },
}

pub fn plugin(host: Host) -> Plugin {
    with_description(host, None)
}

/// The client of the described server.
pub fn described(host: Host, description: Description) -> Plugin {
    with_description(host, Some(description))
}

fn with_description(host: Host, description: Option<Description>) -> Plugin {
    let contributions = match &description {
        None => contributions(),
        Some(description) => described_contributions(description),
    };
    let lsp = Arc::new(Lsp {
        host,
        state: Mutex::default(),
        description,
    });
    Plugin {
        manifest: Manifest {
            id: "lsp".into(),
            name_key: "plugin.name".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../locales/en.toml").into(),
            }],
        },
        handlers: Handlers {
            command_handler: Some(lsp.clone()),
            document_handler: Some(lsp.clone()),
            project_handler: Some(lsp.clone()),
            language_handler: Some(lsp.clone()),
            search_handler: Some(lsp.clone()),
            background_handler: Some(lsp),
            ..Handlers::default()
        },
    }
}

fn contributions() -> Vec<Contribution> {
    let languages = || LANGUAGES.map(str::to_owned).to_vec();
    let mut contributions: Vec<Contribution> = vec![
        DocumentListener {
            languages: languages(),
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        // Asked first: Prettier of a trusted project formats, otherwise the server (docs/decisions/0033).
        LanguageProvider {
            id: PRETTIER.into(),
            languages: languages(),
            features: vec![Feature::Formatting],
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        SearchSource {
            id: SYMBOLS.into(),
            kind: SearchKind::Symbols,
        }
        .into(),
        BackgroundTask {
            id: diagnostics::DIAGNOSTICS.into(),
            at_start: false,
        }
        .into(),
        Process {
            id: prettier::PRETTIER_PROCESS.into(),
        }
        .into(),
        Setting {
            key: prettier::NODE.into(),
            kind: ValueKind::Text,
            default: SettingValue::Text(String::new()),
            description_key: "settings.node".into(),
            choices: Vec::new(),
        }
        .into(),
        LanguageProvider {
            id: PROVIDER.into(),
            languages: languages(),
            features: vec![
                Feature::Completion,
                Feature::Hover,
                Feature::Signatures,
                Feature::Declaration,
                Feature::Implementation,
                Feature::TypeDefinition,
                Feature::Usages,
                Feature::Rename,
                Feature::CodeActions,
                Feature::Formatting,
                Feature::DocumentSymbols,
                Feature::LineMarks,
            ],
            // The ones of the server without the space and `*`: those would ask after every space and in
            // every product (docs/decisions/0025).
            completion_triggers: [".", "\"", "'", "`", "/", "@", "<", "#"]
                .map(str::to_owned)
                .to_vec(),
            signature_triggers: ["(", ",", "<"].map(str::to_owned).to_vec(),
        }
        .into(),
        StatusItem {
            id: STATUS.into(),
            side: Side::Right,
            order: 15,
        }
        .into(),
        command(RESTART, "commands.restart"),
        command(DOWNLOAD, "commands.download"),
        notification(
            MISSING,
            Severity::Warning,
            "notifications.missing",
            &[("actions.download", DOWNLOAD)],
        ),
        notification(
            UNTRUSTED,
            Severity::Warning,
            "notifications.untrusted",
            &[
                ("actions.trust", "app.trust-project"),
                ("actions.download", DOWNLOAD),
            ],
        ),
        notification(
            CRASHED,
            Severity::Error,
            "notifications.crashed",
            &[("actions.start", RESTART)],
        ),
        notification(
            DOWNLOAD_FAILED,
            Severity::Error,
            "notifications.download-failed",
            &[("actions.retry", DOWNLOAD)],
        ),
        notification(MESSAGE_ERROR, Severity::Error, "notifications.message", &[]),
        notification(
            MESSAGE_WARNING,
            Severity::Warning,
            "notifications.message",
            &[],
        ),
        notification(
            MESSAGE_INFO,
            Severity::Information,
            "notifications.message",
            &[],
        ),
        BackgroundTask {
            id: CONVERSATION.into(),
            at_start: false,
        }
        .into(),
        BackgroundTask {
            id: INSTALLATION.into(),
            at_start: false,
        }
        .into(),
        Process { id: SERVER.into() }.into(),
    ];
    if let (Some(url), Some(sha512)) = (package_url(), package_sha512()) {
        let download = Download {
            id: PACKAGE.into(),
            url,
            sha512: sha512.into(),
            content: DownloadContent::TarGz,
        };
        contributions.push(download.into());
    }
    contributions
}

/// What the client of a described server contributes: no Prettier, no marks of NAV-8 (they ask TypeScript).
fn described_contributions(description: &Description) -> Vec<Contribution> {
    let languages = description.languages.clone();
    let mut features = description.features.clone();
    features.retain(|feature| *feature != Feature::LineMarks);
    let mut contributions: Vec<Contribution> = vec![
        DocumentListener {
            languages: languages.clone(),
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        LanguageProvider {
            id: PROVIDER.into(),
            languages,
            features,
            completion_triggers: description.completion_triggers.clone(),
            signature_triggers: description.signature_triggers.clone(),
        }
        .into(),
        BackgroundTask {
            id: diagnostics::DIAGNOSTICS.into(),
            at_start: false,
        }
        .into(),
        StatusItem {
            id: STATUS.into(),
            side: Side::Right,
            order: 15,
        }
        .into(),
        command(RESTART, "commands.restart"),
        command(DOWNLOAD, "commands.download"),
        notification(MISSING, Severity::Warning, "notifications.missing", &[("actions.download", DOWNLOAD)]),
        notification(
            UNTRUSTED,
            Severity::Warning,
            "notifications.untrusted",
            &[("actions.trust", "app.trust-project"), ("actions.download", DOWNLOAD)],
        ),
        notification(CRASHED, Severity::Error, "notifications.crashed", &[("actions.start", RESTART)]),
        notification(DOWNLOAD_FAILED, Severity::Error, "notifications.download-failed", &[("actions.retry", DOWNLOAD)]),
        notification(MESSAGE_ERROR, Severity::Error, "notifications.message", &[]),
        notification(MESSAGE_WARNING, Severity::Warning, "notifications.message", &[]),
        notification(MESSAGE_INFO, Severity::Information, "notifications.message", &[]),
        BackgroundTask {
            id: CONVERSATION.into(),
            at_start: false,
        }
        .into(),
        BackgroundTask {
            id: INSTALLATION.into(),
            at_start: false,
        }
        .into(),
        Process { id: SERVER.into() }.into(),
    ];
    if let ServerProgram::Download { url, sha512, content, .. } = &description.program {
        let download = Download {
            id: PACKAGE.into(),
            url: url.clone(),
            sha512: sha512.clone(),
            content: *content,
        };
        contributions.push(download.into());
    }
    contributions
}

fn command(id: &str, title_key: &str) -> Contribution {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: None,
        parameters: Vec::new(),
    }
    .into()
}

fn notification(
    id: &str,
    severity: Severity,
    text_key: &str,
    actions: &[(&str, &str)],
) -> Contribution {
    let actions = actions
        .iter()
        .map(|(title_key, command)| NotificationAction {
            title_key: (*title_key).into(),
            command: (*command).into(),
        });
    Notification {
        id: id.into(),
        severity,
        text_key: text_key.into(),
        actions: actions.collect(),
    }
    .into()
}

pub(crate) struct Lsp {
    host: Host,
    state: Mutex<State>,
    /// `None`: TypeScript 7.
    description: Option<Description>,
}

/// Everything that the handlers share. The lock is never held across an `await`.
#[derive(Default)]
pub(crate) struct State {
    /// The task of the conversation runs.
    is_talking: bool,
    /// The process of the server once it is started.
    process: Option<u32>,
    /// The real root of the project and its URI, from the start of the conversation.
    root: Option<Root>,
    /// The server answered `initialize`: documents and requests go to it.
    ready: Option<Ready>,
    /// The id of `initialize`.
    hello: Option<i64>,
    /// The program that was started, until it answers `initialize`.
    pending: Option<locate::Program>,
    /// What waits to be written to the server, in order.
    outgoing: VecDeque<Outgoing>,
    /// The conversation, when it waits for something to write.
    writer: Option<Waker>,
    /// The version of each document that the server has.
    sent: BTreeMap<String, u32>,
    /// How the server was told that files are indented.
    told: Option<Indentation>,
    last_id: i64,
    waiting: HashMap<i64, Waiting>,
    /// The file watchers of the server, by the id of the registration.
    watchers: Vec<(String, Vec<Watcher>)>,
    /// The work the server says it does, by its token.
    progress: BTreeMap<String, String>,
    /// The last lines of the error output and of the log of the server.
    log: VecDeque<String>,
    /// The last completion list: whether the next request goes on with it.
    completion: Option<LastCompletion>,
    /// The signature help that is shown, by the path of its document.
    signature: Option<(String, Value)>,
    /// The process is stopped on purpose: its end is not a failure.
    restart: bool,
    /// The failures one after another.
    failures: u32,
    /// What the user is told about the server.
    shown: status::Shown,
    /// Who waits for the server to answer `initialize`.
    ready_wakers: Vec<Waker>,
    /// The configurations of the project and a source file of each, once looked for (step 7).
    projects: Option<navigation::Projects>,
    /// The files the plugin gave the server for a question, until it is answered.
    held: std::collections::BTreeSet<String>,
    /// What the server said is wrong with each open document, as it said it, with the version.
    diagnostics: BTreeMap<String, (u32, Vec<Value>)>,
    /// The code actions of the last answer, with the versions the server had then.
    actions: Actions,
    /// The pull of the diagnostics (NAV-5).
    pull: diagnostics::Pull,
    /// What was asked for the marks of the lines (NAV-8).
    marks: marks::Memory,
}

/// The code actions of the last answer to `code-actions`: `data` is the number of the answer and the
/// index of the action.
#[derive(Default)]
pub(crate) struct Actions {
    answer: u64,
    actions: Vec<Value>,
    versions: BTreeMap<String, u32>,
}

#[derive(Clone)]
pub(crate) struct Root {
    path: String,
    uri: String,
    name: String,
}

#[derive(Clone)]
pub(crate) struct Ready {
    version: String,
    origin: locate::Origin,
    /// The server wants `didSave`.
    save: bool,
    /// The server answers `textDocument/diagnostic`; otherwise it pushes them.
    pull: bool,
    since: std::time::Instant,
}

/// A message for the server; a big one is put together by the conversation, not by the handler that has
/// 50 ms (AR-4).
pub(crate) enum Outgoing {
    Body(Vec<u8>),
    Later(Box<dyn FnOnce() -> Vec<u8> + Send>),
}

#[derive(Default)]
pub(crate) struct Waiting {
    answer: Option<Result<Value, ApiError>>,
    waker: Option<Waker>,
}

#[derive(Clone, Debug)]
pub(crate) struct Watcher {
    glob: Glob,
    /// 1 created, 2 changed, 4 deleted.
    kinds: u8,
}

pub(crate) struct LastCompletion {
    path: String,
    line: u32,
    start: u32,
    incomplete: bool,
}

impl Lsp {
    /// Whether documents of the language go to the server.
    pub(crate) fn serves(&self, language: &str) -> bool {
        match &self.description {
            None => LANGUAGES.contains(&language),
            Some(description) => description.languages.iter().any(|served| served == language),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts the conversation unless there is one: a task that is started while it runs runs once more.
    fn talk(&self) -> Result<(), ApiError> {
        let was_talking = std::mem::replace(&mut self.state().is_talking, true);
        match was_talking {
            true => Ok(()),
            false => self.host.background.start(CONVERSATION.into()),
        }
    }
}

impl State {
    /// Puts a message into the queue of the server, if there is a process.
    fn push(&mut self, message: Outgoing) {
        if self.process.is_none() {
            return;
        }
        self.outgoing.push_back(message);
        if let Some(writer) = self.writer.take() {
            writer.wake();
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        let body = serde_json::json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.push(Outgoing::Body(body.to_string().into_bytes()));
    }

    /// The URI of a path of the API: relative to the real root, or absolute.
    fn uri(&self, path: &str) -> Option<String> {
        let root = self.root.as_ref()?;
        let is_absolute = path.starts_with('/') || path.as_bytes().get(1) == Some(&b':');
        Some(match is_absolute {
            true => uri::from_path(path),
            false => uri::from_path(&format!("{}/{path}", root.path)),
        })
    }
}

// The handlers: thin, the work is in the modules.

impl DocumentHandler for Lsp {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            // The types below and above may be other ones now (NAV-8).
            let changed = match &event {
                DocumentEvent::Opened(document) => Some(document.path.clone()),
                DocumentEvent::Changed(change) => Some(change.path.clone()),
                DocumentEvent::Closed(path) => Some(path.clone()),
                DocumentEvent::IndentationChanged(_) | DocumentEvent::Saved(_) => None,
                DocumentEvent::Lost => None,
            };
            match (&event, changed) {
                (_, Some(path)) => self.state().marks.forget(Some(&[path])),
                (DocumentEvent::Lost, None) => self.state().marks.forget(None),
                _ => {}
            }
            match event {
                DocumentEvent::Opened(document) => {
                    self.opened(&document);
                    self.pull_diagnostics();
                    // The first document starts the server.
                    self.talk()
                }
                DocumentEvent::Changed(change) => {
                    self.changed(change);
                    self.pull_diagnostics();
                    Ok(())
                }
                DocumentEvent::IndentationChanged(_) => Ok(()),
                DocumentEvent::Saved(document) => {
                    self.saved(&document.path);
                    Ok(())
                }
                DocumentEvent::Closed(path) => {
                    self.closed(&path);
                    self.forget_diagnostics(&path);
                    Ok(())
                }
                DocumentEvent::Lost => {
                    self.send_everything(&mut self.state());
                    Ok(())
                }
            }
        })
    }
}

impl ProjectHandler for Lsp {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ProjectEvent::TrustChanged(is_trusted) => self.trust_changed(is_trusted),
                ProjectEvent::FilesChanged(changes) => {
                    let paths: Vec<String> =
                        changes.iter().map(|change| change.path.clone()).collect();
                    self.state().marks.forget(Some(&paths));
                    self.forget_projects(&changes);
                    self.files_changed(changes);
                    Ok(())
                }
                // The protocol has no «look again»: a new server does.
                ProjectEvent::Rescan(_) => {
                    self.state().marks.forget(None);
                    self.restart()
                }
            }
        })
    }
}

impl BackgroundHandler for Lsp {
    fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match task.as_str() {
                CONVERSATION => self.conversation().await,
                INSTALLATION => self.install().await,
                diagnostics::DIAGNOSTICS => self.pull().await,
                _ => Err(unexpected(&task)),
            }
        })
    }
}

impl CommandHandler for Lsp {
    fn run(&self, command: String, _args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                // The user asks: it starts also when no document needs it.
                RESTART => {
                    let is_running = {
                        let mut state = self.state();
                        state.failures = 0;
                        state.process.is_some()
                    };
                    match is_running {
                        true => self.restart(),
                        false => self.talk(),
                    }
                }
                // A download takes longer than a command may.
                DOWNLOAD => self.host.background.start(INSTALLATION.into()),
                _ => Err(unexpected(&command)),
            }
        })
    }
}

/// The positions belong to a text that is gone.
fn stale(path: &str) -> ApiError {
    ApiError {
        code: "documents.stale".into(),
        place: format!("plugin lsp, document {path}"),
        message: "the server has another version of the text".into(),
        expected: "the version the question is about".into(),
        fix: "ask again".into(),
    }
}

fn not_running() -> ApiError {
    ApiError {
        code: "lsp.not-running".into(),
        place: "plugin lsp".into(),
        message: "the TypeScript language server is not running".into(),
        expected: "a server that runs".into(),
        fix: "open a TypeScript or JavaScript file; if the server is stopped, run `lsp.restart`"
            .into(),
    }
}

/// The core calls only what the manifest contributes, so this is a defect of the plugin.
fn unexpected(id: &str) -> ApiError {
    ApiError {
        code: "lsp.unexpected-call".into(),
        place: format!("plugin lsp, {id}"),
        message: "the plugin has nothing for this call".into(),
        expected: "a call for a contribution of the manifest".into(),
        fix: "make the manifest and the handlers agree".into(),
    }
}
