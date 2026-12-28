//! A language server that a plugin describes (PL-11, `language-servers.wit`, docs/decisions/0077): the client
//! runs it as it runs TypeScript 7, one client for each contribution `language-server`. The application makes
//! them (AR-1: the core does not know this plugin) and registers each as a built-in plugin of its own: the
//! ids of its contributions, its item of the status bar, its commands and texts are its own and name the
//! server.
//!
//! What is not the one of TypeScript: the program is the one of the description — a command, or the file of a
//! pinned download (SEC-3) run by itself or by its runner — with its arguments; `initializationOptions` and the
//! settings are the JSON of the description, and `workspace/configuration` answers from them; the server says
//! the diagnostics when it wants (`publishDiagnostics`), and is asked for them only if it says it can be; it is
//! asked only what it says it can do (`initialize`); snippets of completion are inserted with the places
//! that Tab goes through (`snippet.rs`, docs/decisions/0194). It starts when the first document of its languages is
//! open, not when it is registered. A program of the project runs only while the project is trusted (SEC-2). Before a program starts and before a download, the
//! application is asked ([`Permit`]): step 5 of stage 4 checks the permissions of the plugin there.

use std::sync::Arc;

use serde_json::Value;
use webcyclone_plugin_api::{
    Handlers, Host, Plugin, VERSION,
    background::BackgroundTask,
    commands::{Argument, Command},
    diagnostics::Severity,
    documents::DocumentEvent,
    downloads::Download,
    errors::ApiError,
    language_servers::{LanguageServer, ProgramPlace, ServerProgram},
    languages::{Feature, LanguageProvider},
    listeners::{DocumentListener, ProjectListener},
    manifest::{Contribution, Manifest, StringResource},
    notifications::{Notification, NotificationAction},
    processes::{EnvironmentVariable, Process},
    settings::Setting,
    status_bar::{Side, StatusItem},
};

use crate::{
    Ids, Kind, LANGUAGES, Lsp,
    conversation::has,
    locate::{Origin, Program},
    package_servers::Own,
    status::{Shown, argument, shorten},
};

/// Where the folder of a plugin is now: asked at every start of a program from it, since a plugin may come before its folder is
/// known, or be frozen meanwhile.
pub type Folder = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// What the application says about a server that a plugin describes.
#[derive(Clone)]
pub struct Described {
    /// The id of the plugin of the client: [`plugin_id`] of the contribution.
    pub plugin: String,
    /// The name of the server for the user, from the resources of the plugin that describes it: `Taplo`.
    pub title: String,
    /// The contribution as the registry has it, checked.
    pub server: LanguageServer,
    /// The folder of the plugin that describes the server, absolute, for a program of the place `plugin`;
    /// absent when the application does not know it.
    pub folder: Folder,
    /// Asked before a program starts and before a download.
    pub permit: Permit,
    /// The plugin that describes the server: the person is asked about its rights.
    pub owner: String,
    /// The languages of the server that somebody else answers for, as the person chose (docs/decisions/0215): the server is
    /// not asked about their files, and its item says so.
    pub left_out: Vec<String>,
    /// Changes of the environment of the process of the server, after the ones of the core: the application
    /// makes it clean for a server of a third-party plugin, as for its other processes (PL-12, PL-14).
    pub environment: Vec<EnvironmentVariable>,
}

/// What the application decides before a program of a described server starts and before its download: the
/// one place where step 5 of stage 4 checks the permissions `processes` and `network` of the plugin that
/// describes it (docs/decisions/0077). An error is told to the user, and nothing starts.
pub type Permit = Arc<dyn Fn(Asked<'_>) -> Result<(), ApiError> + Send + Sync>;

/// What is asked of [`Permit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked<'a> {
    /// A program, as the manifest writes it: `taplo`, `bin/server` of the folder of the plugin, `node` that runs
    /// a download, the file of a download that is the program itself.
    Program(&'a str),
    /// A download, by its address.
    Download(&'a str),
}

/// The id of the plugin of the client of a contribution `language-server`: `lsp-` and each segment of its id after
/// its length, `acme.toml.taplo` → `lsp-4-acme-4-toml-5-taplo`. One segment, so that it continues the namespace
/// of no plugin, nor does a plugin continue it — no third-party id starts with `lsp-` (`core::id::CLIENT_PREFIX`)
/// —, and one id of a server gives one id of a client: `acme.x-y.srv` and `acme.x.y-srv` no longer give the same
/// one (docs/decisions/0084).
pub fn plugin_id(server: &str) -> String {
    let segments = server
        .split('.')
        .map(|segment| format!("{}-{segment}", segment.len()));
    format!("lsp-{}", segments.collect::<Vec<_>>().join("-"))
}

/// The task that looks, when the client is registered, whether a document of its languages is open already.
pub(crate) fn look_id(plugin: &str) -> String {
    format!("{plugin}.look")
}

/// The client of a described server, to be registered as a built-in plugin. An error when the JSON of the
/// description is not the text of an object.
pub fn described(host: Host, described: Described) -> Result<Plugin, ApiError> {
    let Described {
        plugin,
        title,
        server,
        folder,
        permit,
        owner,
        left_out,
        environment,
    } = described;
    let place = format!("plugin {plugin}, language server {}", server.id);
    let initialization = json_object(&place, "initialization", server.initialization.as_deref())?;
    let settings = json_object(&place, "settings", server.settings.as_deref())?;
    let ids = Ids::of(&plugin, &format!("{plugin}.server"));
    let contributions = contributions(&ids, &server, &left_out);
    let texts = include_str!("../locales/server.toml").to_owned();
    let server = Server {
        description: format!("the language server {title}"),
        languages: served(&server, &left_out),
        left_out,
        owner,
        source: Source::Described(server.program),
        folder,
        initialization,
        settings,
        permit,
        environment,
    };
    Ok(client_of(host, ids, &title, texts, contributions, server))
}

/// A server that comes with a package of the project ([`crate::package_servers`]), as its client is made.
pub(crate) struct Client {
    pub(crate) plugin: &'static str,
    pub(crate) title: &'static str,
    /// Its texts besides the ones of every server.
    pub(crate) texts: &'static str,
    pub(crate) own: Own,
    pub(crate) features: Vec<Feature>,
    pub(crate) setting: Setting,
}

/// The client of a server of a package, a plugin as the ones of the described servers.
pub(crate) fn client(host: Host, client: Client) -> Plugin {
    let ids = Ids::of(client.plugin, &format!("{}.server", client.plugin));
    let languages = client.own.languages().iter();
    let languages: Vec<String> = languages.map(|&language| language.to_owned()).collect();
    let mut contributions = around(&ids, languages.clone());
    contributions.extend([
        provider(
            &ids,
            languages.clone(),
            client.features,
            Vec::new(),
            Vec::new(),
        ),
        client.setting.into(),
    ]);
    let server = Server {
        description: format!("the language server of {}", client.title),
        languages,
        left_out: Vec::new(),
        owner: String::new(),
        source: Source::Package(client.own),
        folder: Arc::new(|| None),
        initialization: None,
        settings: client.own.settings(),
        // It is asked about its trust before it is looked for.
        permit: Arc::new(|_| Ok(())),
        environment: Vec::new(),
    };
    let texts = format!("{}{}", include_str!("../locales/server.toml"), client.texts);
    client_of(host, ids, client.title, texts, contributions, server)
}

fn client_of(
    host: Host,
    ids: Ids,
    title: &str,
    texts: String,
    contributions: Vec<Contribution>,
    server: Server,
) -> Plugin {
    let manifest = Manifest {
        id: ids.plugin.clone(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions,
        strings: vec![StringResource {
            locale: "en".into(),
            toml: texts.replace("%{name}", &toml_text(title)),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    let has_settings = server.own().is_some();
    let lsp = Arc::new(Lsp::new(host, ids, Kind::Described(Box::new(server))));
    Plugin {
        manifest,
        handlers: Handlers {
            settings_handler: has_settings.then(|| lsp.clone() as _),
            command_handler: Some(lsp.clone()),
            document_handler: Some(lsp.clone()),
            project_handler: Some(lsp.clone()),
            language_handler: Some(lsp.clone()),
            code_insight_handler: Some(lsp.clone()),
            background_handler: Some(lsp),
            ..Handlers::default()
        },
    }
}

/// The JSON of a description: absent, or the text of an object.
fn json_object(place: &str, field: &str, text: Option<&str>) -> Result<Option<Value>, ApiError> {
    let Some(text) = text else {
        return Ok(None);
    };
    match serde_json::from_str::<Value>(text) {
        Ok(value @ Value::Object(_)) => Ok(Some(value)),
        Ok(_) => Err(invalid_json(place, field, "it is not an object".into())),
        Err(error) => Err(invalid_json(place, field, error.to_string())),
    }
}

fn invalid_json(place: &str, field: &str, why: String) -> ApiError {
    ApiError {
        code: "language-servers.invalid-server".into(),
        place: format!("{place}, {field}"),
        message: format!("`{field}` is not the JSON of an object: {why}"),
        expected: "the text of a JSON object, such as `{\"json\": {\"schemas\": []}}`".into(),
        fix: format!("correct `{field}` in the manifest"),
        source: None,
    }
}

/// A text inside the quotes of a basic string of TOML.
fn toml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            character if character.is_control() => out.push(' '),
            character => out.push(character),
        }
    }
    out
}

/// The code of the refusal of a program where the project is not trusted (`webcyclone_core::untrusted_program`).
const UNTRUSTED: &str = "processes.untrusted";

/// What the client contributes: the provider of the features of the description without the marks of the
/// lines (they ask TypeScript), no Prettier, no symbols of the project.
fn contributions(ids: &Ids, server: &LanguageServer, left_out: &[String]) -> Vec<Contribution> {
    let languages = served(server, left_out);
    let mut features = server.features.clone();
    features.retain(|feature| *feature != Feature::LineMarks);
    // Whether the server knows them it says itself.
    features.extend([
        Feature::DocumentHighlights,
        Feature::CompletionStops,
        Feature::InlayHints,
        Feature::CallHierarchy,
        Feature::TypeHierarchy,
        Feature::CodeActionPreviews,
    ]);
    // It hears of the files it is left out of too: its item says so while one is open.
    let mut contributions = around(ids, server.languages.clone());
    // A provider without languages would be one for all of them.
    if !languages.is_empty() {
        contributions.push(provider(
            ids,
            languages,
            features,
            server.completion_triggers.clone(),
            server.signature_triggers.clone(),
        ));
    }
    if let ServerProgram::Download(download) = &server.program {
        contributions.extend([
            task(&ids.installation, false),
            command(&ids.download, "commands.download"),
            notification(
                &ids.missing,
                Severity::Warning,
                "notifications.missing",
                &[("actions.download", &ids.download)],
            ),
            notification(
                &ids.download_failed,
                Severity::Error,
                "notifications.download-failed",
                &[("actions.retry", &ids.download)],
            ),
            Download {
                id: ids.package.clone(),
                url: download.url.clone(),
                sha512: download.sha512.clone(),
                content: download.content,
            }
            .into(),
        ]);
    }
    contributions
}

/// The languages whose files go to the server.
fn served(server: &LanguageServer, left_out: &[String]) -> Vec<String> {
    let languages = server.languages.iter();
    let served = languages.filter(|language| !left_out.contains(language));
    served.cloned().collect()
}

fn task(id: &str, at_start: bool) -> Contribution {
    BackgroundTask {
        id: id.to_owned(),
        at_start,
    }
    .into()
}

fn provider(
    ids: &Ids,
    languages: Vec<String>,
    features: Vec<Feature>,
    completion_triggers: Vec<String>,
    signature_triggers: Vec<String>,
) -> Contribution {
    LanguageProvider {
        id: ids.provider.clone(),
        languages,
        features,
        completion_triggers,
        signature_triggers,
    }
    .into()
}

/// What every client has besides its provider: what it hears, its tasks, its item of the status bar, what it tells.
fn around(ids: &Ids, languages: Vec<String>) -> Vec<Contribution> {
    vec![
        DocumentListener {
            languages,
            selections: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        task(&ids.diagnostics, false),
        task(&ids.conversation, false),
        // A document of its languages may be open when the client comes: it looks once.
        task(&look_id(&ids.plugin), true),
        StatusItem {
            id: ids.status.clone(),
            side: Side::Right,
            order: 16,
            initial: None,
        }
        .into(),
        command(&ids.restart, "commands.restart"),
        notification(
            &ids.untrusted,
            Severity::Warning,
            "notifications.untrusted",
            &[("actions.trust", "app.trust-project")],
        ),
        notification(
            &ids.cannot_start,
            Severity::Error,
            "notifications.cannot-start",
            &[("actions.start", &ids.restart)],
        ),
        notification(
            &ids.refused,
            Severity::Error,
            "notifications.refused",
            // The restart of a server that may not run asks the person for what it lacks.
            &[("actions.review", &ids.restart)],
        ),
        notification(
            &ids.crashed,
            Severity::Error,
            "notifications.crashed",
            &[("actions.start", &ids.restart)],
        ),
        notification(
            &ids.message_error,
            Severity::Error,
            "notifications.message",
            &[],
        ),
        notification(
            &ids.message_warning,
            Severity::Warning,
            "notifications.message",
            &[],
        ),
        notification(
            &ids.message_info,
            Severity::Information,
            "notifications.message",
            &[],
        ),
        Process {
            id: ids.server.clone(),
        }
        .into(),
    ]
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

/// Where the program of a server is from.
pub(crate) enum Source {
    /// As the plugin that describes the server says it.
    Described(ServerProgram),
    /// A package of the project, where the project uses it (L46).
    Package(Own),
}

/// A server that is not the one of TypeScript, as the client keeps it.
pub(crate) struct Server {
    /// What the errors call it: `the language server Taplo`.
    pub(crate) description: String,
    languages: Vec<String>,
    /// The languages that somebody else answers for.
    left_out: Vec<String>,
    /// The plugin that describes it; empty for the one of a package.
    owner: String,
    source: Source,
    folder: Folder,
    /// `initializationOptions`.
    initialization: Option<Value>,
    /// What `workspace/configuration` and `workspace/didChangeConfiguration` give, by section.
    pub(crate) settings: Option<Value>,
    permit: Permit,
    pub(crate) environment: Vec<EnvironmentVariable>,
}

impl Server {
    pub(crate) fn serves(&self, language: &str) -> bool {
        self.languages.iter().any(|served| served == language)
    }

    /// Whether the person chooses if it answers: it knows a language that the program has a server for.
    pub(crate) fn is_a_choice(&self) -> bool {
        let mut languages = self.languages.iter().chain(&self.left_out);
        self.own().is_none() && languages.any(|language| LANGUAGES.contains(&language.as_str()))
    }

    pub(crate) fn is_downloaded(&self) -> bool {
        matches!(self.source, Source::Described(ServerProgram::Download(_)))
    }

    /// Which package it is of, if it is of one.
    pub(crate) fn own(&self) -> Option<Own> {
        match self.source {
            Source::Described(_) => None,
            Source::Package(own) => Some(own),
        }
    }

    /// What `initialize` says besides what the client says of itself: the options of the description.
    pub(crate) fn introduce(&self, hello: &mut Value) {
        let own = self.own().and_then(|own| own.options(&hello["rootUri"]));
        if let Some(options) = own.or_else(|| self.initialization.clone()) {
            hello["initializationOptions"] = options;
        }
    }

    /// The settings of a section of `workspace/configuration`: a key of the settings, or a path of keys with
    /// dots (`json.format`); all of them without a section; `null` for what they do not have.
    pub(crate) fn section(&self, section: Option<&str>) -> Value {
        let Some(settings) = &self.settings else {
            return Value::Null;
        };
        let Some(section) = section.filter(|section| !section.is_empty()) else {
            return settings.clone();
        };
        if let Some(whole) = settings.get(section) {
            return whole.clone();
        }
        let mut found = settings;
        for key in section.split('.') {
            match found.get(key) {
                Some(next) => found = next,
                None => return Value::Null,
            }
        }
        found.clone()
    }

    /// Asks the application whether the download may be fetched.
    pub(crate) fn ask_download(&self) -> Result<(), ApiError> {
        match &self.source {
            Source::Described(ServerProgram::Download(download)) => {
                (self.permit)(Asked::Download(&download.url))
            }
            _ => Ok(()),
        }
    }
}

impl Lsp {
    /// Whether the server says it can answer a request of this capability. TypeScript, unless its files are given to another
    /// server, and a server that has not said hello yet, are asked: the answer says what there is.
    pub(crate) fn can(&self, capability: &str) -> bool {
        if self.described().is_none() {
            return !self.is_given_away();
        }
        let state = self.state();
        let Some(ready) = &state.ready else {
            return true;
        };
        has(&ready.capabilities[capability])
    }

    /// Whether the server resolves the items of a capability (`resolveProvider`).
    pub(crate) fn can_resolve(&self, capability: &str) -> bool {
        if self.described().is_none() {
            return true;
        }
        let state = self.state();
        let Some(ready) = &state.ready else {
            return true;
        };
        ready.capabilities[capability]["resolveProvider"].as_bool() == Some(true)
    }

    /// Whether the server checks a name before a rename (`renameProvider.prepareProvider`).
    pub(crate) fn can_prepare_rename(&self) -> bool {
        let state = self.state();
        let Some(ready) = &state.ready else {
            return false;
        };
        ready.capabilities["renameProvider"]["prepareProvider"].as_bool() == Some(true)
    }

    /// The program of a described server, or `None` when it may not or cannot run: the user is told why.
    pub(crate) async fn described_program(
        &self,
        server: &Server,
    ) -> Result<Option<Program>, ApiError> {
        let program = match &server.source {
            Source::Described(program) => program,
            Source::Package(own) => return self.package_program(*own).await,
        };
        let (asked, path, arguments, origin) = match program {
            ServerProgram::Command(command) => {
                let arguments = command.arguments.clone();
                match command.place {
                    ProgramPlace::System => {
                        let program = command.program.clone();
                        (
                            program.clone(),
                            program.clone(),
                            arguments,
                            Origin::System(program),
                        )
                    }
                    ProgramPlace::Plugin => {
                        // First the folder, then the right: the folder is compared with the one the right was given for,
                        // and the right is gone when it is another (docs/decisions/0214).
                        let Some(folder) = (server.folder)() else {
                            self.tell_cannot_start(&ApiError {
                                code: "lsp.unknown-folder".into(),
                                place: format!("plugin {}", self.ids.plugin),
                                message: "the folder of the plugin that describes the server is not \
                                          known, or the plugin is frozen: a frozen plugin runs no program \
                                          of its folder"
                                    .into(),
                                expected: "a plugin from a folder, not frozen".into(),
                                fix: "install the plugin into the folder of plugins, or unfreeze it".into(),
                                source: None,
                            })?;
                            return Ok(None);
                        };
                        let path = format!("{}/{}", folder.trim_end_matches('/'), command.program);
                        (
                            command.program.clone(),
                            path.clone(),
                            arguments,
                            Origin::System(path),
                        )
                    }
                    // SEC-2: the core refuses it anyway (`processes.untrusted`); the user is told why.
                    ProgramPlace::Project if !self.host.project.is_trusted() => {
                        self.tell_untrusted()?;
                        return Ok(None);
                    }
                    ProgramPlace::Project => {
                        let program = command.program.clone();
                        (
                            program.clone(),
                            program.clone(),
                            arguments,
                            Origin::Project(program),
                        )
                    }
                }
            }
            ServerProgram::Download(download) => {
                let found = self.host.downloads.find(self.ids.package.clone()).await?;
                let Some(directory) = found else {
                    self.tell_not_downloaded(&download.url)?;
                    return Ok(None);
                };
                let file = format!("{}/{}", directory.trim_end_matches('/'), download.file);
                let mut arguments = download.arguments.clone();
                match &download.runner {
                    Some(runner) => {
                        arguments.insert(0, file.clone());
                        (
                            runner.clone(),
                            runner.clone(),
                            arguments,
                            Origin::Downloaded(file),
                        )
                    }
                    None => (
                        download.file.clone(),
                        file.clone(),
                        arguments,
                        Origin::Downloaded(file),
                    ),
                }
            }
        };
        // Step 5 of stage 4 asks for the permission `processes` here (docs/decisions/0077).
        if let Err(error) = (server.permit)(Asked::Program(&asked)) {
            self.tell_refused(&error)?;
            return Ok(None);
        }
        Ok(Some(Program::new(path, arguments, String::new(), origin)))
    }

    /// The task that runs when the client is registered: a document of its languages that is open already
    /// starts the server, as one that opens later does.
    pub(crate) fn look(&self) -> Result<(), ApiError> {
        self.say_who_is_left_out()?;
        match self.wants_server() {
            true => self.talk(),
            false => Ok(()),
        }
    }

    /// Whether an event is about a file that another server answers for; the item of this one says so while such a file is
    /// open, or nobody would find the way back.
    pub(crate) fn leaves_out(&self, event: &DocumentEvent) -> Result<bool, ApiError> {
        let Some(server) = self
            .described()
            .filter(|server| !server.left_out.is_empty())
        else {
            return Ok(false);
        };
        let language = match event {
            DocumentEvent::Opened(document) | DocumentEvent::Saved(document) => {
                document.language.clone()
            }
            DocumentEvent::Changed(change) => self.host.documents.language_of(change.path.clone()),
            DocumentEvent::Closed(path) => self.host.documents.language_of(path.clone()),
            _ => return Ok(false),
        };
        self.say_who_is_left_out()?;
        Ok(server.left_out.contains(&language))
    }

    fn say_who_is_left_out(&self) -> Result<(), ApiError> {
        let Some(server) = self
            .described()
            .filter(|server| !server.left_out.is_empty())
        else {
            return Ok(());
        };
        let open = self.host.documents.open_documents().into_iter();
        let mut left_out = open.filter(|document| server.left_out.contains(&document.language));
        let is_one_open = left_out.next().is_some();
        let shown = self.state().shown.clone();
        // One that runs for another language of its own says what it does.
        match (is_one_open, shown) {
            (true, Shown::Nothing) => self.show(Shown::LeftOut),
            (false, Shown::LeftOut) => self.show(Shown::Nothing),
            _ => Ok(()),
        }
    }

    /// The notifications that a running server makes needless.
    pub(crate) fn notifications_of_missing(&self) -> Vec<String> {
        let ids = &self.ids;
        let mut ids = match self.described() {
            None => vec![
                &ids.missing,
                &ids.untrusted,
                &ids.crashed,
                &ids.download_failed,
            ],
            Some(server) => {
                let mut of_described = vec![
                    &ids.untrusted,
                    &ids.crashed,
                    &ids.cannot_start,
                    &ids.refused,
                ];
                if server.is_downloaded() {
                    of_described.extend([&ids.missing, &ids.download_failed]);
                }
                of_described
            }
        };
        ids.drain(..).cloned().collect()
    }

    fn tell_untrusted(&self) -> Result<(), ApiError> {
        self.show(Shown::Missing)?;
        self.host
            .notifications
            .show(self.ids.untrusted.clone(), Vec::new())
    }

    fn tell_not_downloaded(&self, url: &str) -> Result<(), ApiError> {
        self.show(Shown::Missing)?;
        let host = url
            .strip_prefix("https://")
            .unwrap_or(url)
            .split('/')
            .next()
            .unwrap_or_default();
        self.host
            .notifications
            .show(self.ids.missing.clone(), vec![argument("host", host)])
    }

    /// The program of the server cannot start: the user is told, and it is not tried again by itself.
    pub(crate) fn tell_cannot_start(&self, error: &ApiError) -> Result<(), ApiError> {
        self.note(format!("{}: {}", error.code, error.message));
        self.show(Shown::Missing)?;
        let reason = argument("reason", &shorten(&error.message));
        self.host
            .notifications
            .show(self.ids.cannot_start.clone(), vec![reason])
    }

    /// Why the program of a described server may not run now, before it waits for its turn. A program of the project says it by
    /// itself where the project is not trusted.
    pub(crate) fn refusal(&self) -> Option<ApiError> {
        let server = self.described()?;
        let program = match &server.source {
            Source::Described(ServerProgram::Command(command)) => {
                let is_of_project = command.place == ProgramPlace::Project;
                if is_of_project && !self.host.project.is_trusted() {
                    return None;
                }
                &command.program
            }
            Source::Described(ServerProgram::Download(download)) => {
                download.runner.as_ref().unwrap_or(&download.file)
            }
            Source::Package(_) => return None,
        };
        (server.permit)(Asked::Program(program)).err()
    }

    /// The application did not allow it (step 5 of stage 4). Every question to the server comes here: the person hears it once.
    pub(crate) fn tell_refused(&self, error: &ApiError) -> Result<(), ApiError> {
        let reason = shorten(&error.message);
        let refused = Shown::Refused {
            reason: reason.clone(),
            is_untrusted: error.code == UNTRUSTED,
        };
        if self.state().shown == refused {
            return Ok(());
        }
        self.show(refused)?;
        self.host
            .notifications
            .show(self.ids.refused.clone(), vec![argument("reason", &reason)])
    }

    /// The question to the person about what the server lacks to run: the rights of its plugin, or the trust of the project.
    /// `false`: it lacks nothing.
    pub(crate) fn ask_the_person(&self) -> Result<bool, ApiError> {
        let shown = self.state().shown.clone();
        let (Some(server), Shown::Refused { is_untrusted, .. }) = (self.described(), shown) else {
            return Ok(false);
        };
        let (command, args) = match is_untrusted {
            true => ("app.trust-project", Vec::new()),
            false => {
                let plugin = Argument::new("plugin", server.owner.clone());
                ("app.plugin-permissions", vec![plugin])
            }
        };
        self.host.commands.execute(command.into(), args)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn server(settings: Option<Value>) -> Server {
        Server {
            description: "the language server JSON".into(),
            languages: vec!["json".into()],
            left_out: Vec::new(),
            owner: "acme.json".into(),
            source: Source::Described(ServerProgram::Command(
                webcyclone_plugin_api::language_servers::ServerCommand {
                    program: "server".into(),
                    place: ProgramPlace::System,
                    arguments: Vec::new(),
                },
            )),
            folder: Arc::new(|| None),
            initialization: None,
            settings,
            permit: Arc::new(|_| Ok(())),
            environment: Vec::new(),
        }
    }

    /// PL-11: `workspace/configuration` gets the section of the settings of the description by its key or by a
    /// path of keys; `null` for what is not there.
    #[test]
    fn pl11_a_section_of_the_settings_is_found_by_its_key_or_its_path() {
        let settings =
            json!({"json": {"schemas": [1], "format": {"enable": true}}, "http.proxy": "x"});
        let server = server(Some(settings.clone()));
        assert_eq!(server.section(Some("json")), settings["json"]);
        assert_eq!(server.section(Some("json.format")), json!({"enable": true}));
        assert_eq!(
            server.section(Some("http.proxy")),
            json!("x"),
            "a key with a dot"
        );
        assert_eq!(server.section(Some("css")), Value::Null);
        assert_eq!(server.section(Some("json.schemas.x")), Value::Null);
        assert_eq!(server.section(None), settings);
        let without = super::tests::server(None);
        assert_eq!(without.section(Some("json")), Value::Null);
    }

    /// Review A, finding A-15 (PL-11): one id of a server gives one id of a client — the length of each segment is
    /// in it, so the ids of servers that differ only in where a dot and a dash are differ as clients too.
    #[test]
    fn pl11_two_servers_never_get_one_client() {
        assert_ne!(plugin_id("acme.x-y.srv"), plugin_id("acme.x.y-srv"));
        assert_ne!(plugin_id("acme.x-y"), plugin_id("acme-x.y"));
        assert_eq!(plugin_id("acme.x-y.srv"), "lsp-4-acme-3-x-y-3-srv");
        assert!(plugin_id("acme.x-y.srv").starts_with("lsp-"));
    }

    /// PL-11: the id of the client continues no namespace; the JSON of a description is an object.
    #[test]
    fn pl11_the_client_has_an_id_of_its_own_and_takes_json_objects_only() {
        assert_eq!(plugin_id("acme.toml.taplo"), "lsp-4-acme-4-toml-5-taplo");
        let place = "plugin p";
        assert_eq!(json_object(place, "settings", None).unwrap(), None);
        let object = json_object(place, "settings", Some(r#"{"a": 1}"#)).unwrap();
        assert_eq!(object, Some(json!({"a": 1})));
        let error = json_object(place, "settings", Some("[1]")).unwrap_err();
        assert_eq!(error.code, "language-servers.invalid-server");
        assert_eq!(error.place, "plugin p, settings");
        let error = json_object(place, "initialization", Some("{")).unwrap_err();
        assert!(
            error
                .message
                .starts_with("`initialization` is not the JSON"),
            "{error}"
        );
        assert_eq!(toml_text("a \"b\" \\ c\nd"), "a \\\"b\\\" \\\\ c\\nd");
    }
}
