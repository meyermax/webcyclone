//! A host for the plugin under test.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
};

use super::{MemoryDocuments, MemoryDownloads, MemoryProcesses};
use crate::{
    api::{
        BoxFuture, Handlers, Host, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        native_views::{EditorView, NativeViews},
        project::{DirectoryEntry, EntryKind, EntryTime, Project},
        settings::{Setting, Settings},
        text::{Position, Range},
        tool_windows::ToolWindows,
        values::{Value, ValueKind},
    },
    call::Calls,
    error::ErrorCode,
    id::PluginId,
    pick_lists::{PickListService, PickRequests},
    point::TrustLevel,
    project_paths::ProjectPaths,
    registry::Registry,
    runtime::Runtime,
    services::{CoreServices, NotConnected},
    system::SystemService,
    terminals::TerminalService,
    trust::ProjectTrust,
};

/// What plugins did with the services that only write it down, in order.
pub type Log = Arc<Mutex<Vec<String>>>;

/// Reads a log and empties it.
pub fn take(log: &Log) -> Vec<String> {
    std::mem::take(&mut log.lock().unwrap())
}

/// The core with a project in memory and the services for plugins. The core's own plugins are small: the
/// commands `editor.open-file`, which opens a document and writes itself down, and `app.trust-project`,
/// which trusts the project.
pub struct TestHost {
    pub registry: Registry,
    pub calls: Calls,
    pub paths: Arc<ProjectPaths>,
    pub trust: ProjectTrust,
    pub services: CoreServices,
    pub documents: MemoryDocuments,
    pub processes: MemoryProcesses,
    pub downloads: MemoryDownloads,
    pub settings: MemorySettings,
    /// The real service: it calls the provider of the terminal (docs/decisions/0055).
    pub terminals: TerminalService,
    /// What plugins did with tool windows, and the files they opened.
    pub log: Log,
    /// The lists and the prompts that plugins showed: [`TestHost::take_log`] has them as
    /// `show-list <list> <context> <anchor>` and `ask-text <prompt> "<initial>" [error <key>]`.
    pub pick_lists: PickListService,
    pick_requests: Arc<PickRequests>,
}

impl TestHost {
    /// The project is in `/project`, which is not on the disk, and empty.
    pub fn new(runtime: Arc<dyn Runtime>) -> Self {
        let registry = Registry::new();
        let calls = Calls::new(registry.clone(), runtime.clone());
        Self::with_calls(calls, runtime)
    }

    /// With limits of its own.
    pub fn with_calls(calls: Calls, runtime: Arc<dyn Runtime>) -> Self {
        Self::with_calls_at(Path::new("/project"), calls, runtime)
    }

    /// The project in a directory of the disk, such as a temporary one with files and symbolic links: the checks
    /// of the permissions of plugins look at the real paths (docs/decisions/0078).
    pub fn at(root: &Path, runtime: Arc<dyn Runtime>) -> Self {
        let registry = Registry::new();
        let calls = Calls::new(registry.clone(), runtime.clone());
        Self::with_calls_at(root, calls, runtime)
    }

    /// The same with the limits of the calls given.
    pub fn at_with_limits(root: &Path, runtime: Arc<dyn Runtime>, limits: crate::Limits) -> Self {
        let registry = Registry::new();
        let calls = Calls::with_limits(registry.clone(), runtime.clone(), limits);
        Self::with_calls_at(root, calls, runtime)
    }

    fn with_calls_at(root: &Path, calls: Calls, runtime: Arc<dyn Runtime>) -> Self {
        let registry = calls.registry().clone();
        let paths = ProjectPaths::new(root).expect("an absolute path");
        let paths = Arc::new(paths);
        let trust = ProjectTrust::new(calls.clone());
        let (pick_lists, pick_requests) = crate::pick_lists::pick_lists(registry.clone());
        let host = Self {
            pick_lists,
            pick_requests: Arc::new(pick_requests),
            services: CoreServices::new(&calls, &runtime, paths.clone()),
            documents: MemoryDocuments::new(calls.clone(), paths.clone(), runtime.clone()),
            processes: MemoryProcesses::new(
                registry.clone(),
                paths.clone(),
                trust.clone(),
                &*runtime,
            ),
            downloads: MemoryDownloads::new(registry.clone()),
            settings: MemorySettings {
                calls: calls.clone(),
                values: Arc::default(),
            },
            terminals: TerminalService::new(calls.clone(), trust.clone(), paths.clone(), &*runtime),
            log: Log::default(),
            registry,
            calls,
            paths,
            trust,
        };
        host.register_core();
        host
    }

    /// The services for a plugin.
    pub fn host(&self) -> Host {
        Host {
            commands: Arc::new(self.calls.clone()),
            settings: Arc::new(self.settings.clone()),
            tool_windows: Arc::new(LoggedToolWindows(self.log.clone())),
            project: Arc::new(MemoryProject {
                paths: self.paths.clone(),
                documents: self.documents.clone(),
                trust: self.trust.clone(),
            }),
            documents: Arc::new(self.documents.clone()),
            diagnostics: Arc::new(self.services.diagnostics.clone()),
            search: Arc::new(self.services.search.clone()),
            status_bar: Arc::new(self.services.status_items.clone()),
            notifications: Arc::new(self.services.notifications.clone()),
            background: Arc::new(self.services.background.clone()),
            processes: Arc::new(self.processes.clone()),
            downloads: Arc::new(self.downloads.clone()),
            native_views: Arc::new(LoggedNativeViews {
                registry: self.registry.clone(),
                log: self.log.clone(),
            }),
            // The services of stage 3 come with the steps that make them (docs/decisions/0051).
            // The statuses and the bases; the directories of version control need a watcher of the
            // system (docs/decisions/0053), which a test host does not have.
            vcs: Arc::new(self.services.vcs.clone()),
            pick_lists: Arc::new(self.pick_lists.clone()),
            dialogs: Arc::new(self.pick_lists.clone()),
            terminals: Arc::new(self.terminals.clone()),
            system: Arc::new(self.system()),
            // The services of stage 4 come with the steps that make them (docs/decisions/0070).
            storage: Arc::new(NotConnected),
            clipboard: Arc::new(NotConnected),
            secrets: Arc::new(NotConnected),
            leaving: Arc::new(NotConnected),
            decorations: Arc::new(self.services.decorations.clone()),
            // The window Plugins of the application (docs/decisions/0081); its tests give their own.
            plugins: Arc::new(NotConnected),
        }
    }

    /// Opens no link: writes it down, `open-url https://…`.
    fn system(&self) -> SystemService {
        let log = self.log.clone();
        SystemService::with_opener(move |url| {
            log.lock().unwrap().push(format!("open-url {url}"));
            Ok(())
        })
    }

    /// Registers a plugin the way the application registers the built-in ones.
    pub fn register(&self, plugin: fn(Host) -> Plugin) -> PluginId {
        let registered = self
            .registry
            .register(plugin(self.host()), TrustLevel::BuiltIn);
        registered.unwrap_or_else(|error| panic!("{error}"))
    }

    pub fn take_log(&self) -> Vec<String> {
        let shown = self.pick_requests.take().into_iter();
        let shown = shown.map(|request| request.described());
        self.log.lock().unwrap().extend(shown);
        take(&self.log)
    }

    fn register_core(&self) {
        let parameter = |name: &str, kind, required| Parameter {
            name: name.into(),
            kind,
            required,
        };
        let integer = |name| parameter(name, ValueKind::Integer, false);
        let command = |id: &str, parameters| -> Contribution {
            Command {
                id: id.into(),
                title_key: "title".into(),
                condition: None,
                parameters,
            }
            .into()
        };
        let open_file = command(
            "editor.open-file",
            vec![
                parameter("path", ValueKind::Text, true),
                integer("line"),
                integer("character"),
                integer("end-line"),
                integer("end-character"),
            ],
        );
        let delete_file = command(
            "editor.delete-file",
            vec![
                parameter("path", ValueKind::Text, true),
                parameter("others", ValueKind::Texts, false),
            ],
        );
        let prepare_files = command(
            "editor.prepare-files",
            vec![
                parameter("paths", ValueKind::Texts, true),
                parameter("partly", ValueKind::Texts, true),
                parameter("steps", ValueKind::Texts, true),
                parameter("request", ValueKind::Text, true),
            ],
        );
        let trust_project = command("app.trust-project", Vec::new());
        let path = parameter("path", ValueKind::Text, true);
        let open_directory = command("app.open-directory", vec![path]);
        let plugin = parameter("plugin", ValueKind::Text, false);
        let permissions = command("app.plugin-permissions", vec![plugin]);
        for (id, contributions) in [
            ("editor", vec![open_file, delete_file, prepare_files]),
            ("app", vec![trust_project, open_directory, permissions]),
        ] {
            let plugin = Plugin {
                manifest: Manifest {
                    id: id.into(),
                    name_key: "title".into(),
                    version: "0.1.0".into(),
                    api_version: crate::api::VERSION.into(),
                    contributions,
                    strings: vec![StringResource {
                        locale: "en".into(),
                        toml: "title = \"Title\"".into(),
                    }],
                    author: None,
                    implementation: None,
                    main: None,
                    activation: Vec::new(),
                    permissions: None,
                },
                handlers: Handlers {
                    command_handler: Some(Arc::new(CoreCommands {
                        paths: self.paths.clone(),
                        documents: self.documents.clone(),
                        trust: self.trust.clone(),
                        log: self.log.clone(),
                    })),
                    ..Handlers::default()
                },
            };
            let registered = self.registry.register(plugin, TrustLevel::BuiltIn);
            registered.expect("the plugins of the core are correct");
        }
    }
}

struct CoreCommands {
    paths: Arc<ProjectPaths>,
    documents: MemoryDocuments,
    trust: ProjectTrust,
    log: Log,
}

impl CoreCommands {
    fn open_file(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        let mut path = String::new();
        let mut numbers = BTreeMap::new();
        for Argument { name, value } in args {
            match value {
                Value::Text(text) => path = self.paths.name(&text)?,
                Value::Integer(number) => {
                    numbers.insert(name, u32::try_from(number).unwrap_or_default());
                }
                other => panic!("the core checked the arguments: {other:?}"),
            }
        }
        let number = |name: &str| numbers.get(name).copied();
        let start = number("line").map(|line| {
            let character = number("character").unwrap_or_default();
            Position::new(line, character)
        });
        let end = number("end-line").map(|line| {
            let character = number("end-character").unwrap_or_default();
            Position::new(line, character)
        });
        self.documents.open(&path);
        let mut line = format!("open {path}");
        if let Some(start) = start {
            let range = Range::new(start, end.unwrap_or(start));
            self.documents.select_place(range);
            line.push_str(&format!(" {range}"));
        }
        self.log.lock().unwrap().push(line);
        Ok(())
    }
}

impl CommandHandler for CoreCommands {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                "editor.open-file" => self.open_file(args),
                // The test answers with `git.commit-prepared`.
                "editor.prepare-files" => {
                    let said = args.iter().map(|argument| match &argument.value {
                        Value::Texts(texts) => format!("[{}]", texts.join(" ")),
                        Value::Text(text) => text.clone(),
                        other => panic!("the core checked the arguments: {other:?}"),
                    });
                    let line = format!("prepare {}", said.collect::<Vec<_>>().join(" "));
                    self.log.lock().unwrap().push(line);
                    Ok(())
                }
                "app.open-directory" => {
                    let path = args.first().map(|argument| argument.value.clone());
                    if let Some(Value::Text(path)) = path {
                        let line = format!("open-directory {path}");
                        self.log.lock().unwrap().push(line);
                    }
                    Ok(())
                }
                // The question about the rights of a plugin: the test sees of which one.
                "app.plugin-permissions" => {
                    let plugin = args.first().map(|argument| argument.value.clone());
                    let line = format!("permissions {plugin:?}");
                    self.log.lock().unwrap().push(line);
                    Ok(())
                }
                // The question of the core: the test sees what it is about.
                "editor.delete-file" => {
                    let named = args.iter().map(|argument| match &argument.value {
                        Value::Texts(others) => others.join(" "),
                        Value::Text(path) => path.clone(),
                        other => panic!("the core checked the arguments: {other:?}"),
                    });
                    let line = format!("delete {}", named.collect::<Vec<_>>().join(" "));
                    self.log.lock().unwrap().push(line);
                    Ok(())
                }
                _ => {
                    self.trust.set(true);
                    Ok(())
                }
            }
        })
    }
}

/// The default values of the registered settings and the values a test sets. A clone is the same settings.
#[derive(Clone)]
pub struct MemorySettings {
    calls: Calls,
    values: Arc<Mutex<BTreeMap<String, Value>>>,
}

impl MemorySettings {
    /// Changes a setting and tells the plugin that has it.
    pub fn set(&self, key: &str, value: impl Into<Value>) {
        self.set_and_tell(key, value).detach();
    }

    /// The same; the call that tells the plugin ends when it has heard it.
    pub fn set_and_tell(&self, key: &str, value: impl Into<Value>) -> crate::Call<()> {
        let value = value.into();
        self.values
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.clone());
        let changed = self.calls.setting_changed(key, value);
        changed.expect("a registered setting")
    }
}

impl Settings for MemorySettings {
    fn get(&self, key: String) -> Result<Value, ApiError> {
        if let Some(value) = self.values.lock().unwrap().get(&key) {
            return Ok(value.clone());
        }
        // Of a plugin that the test has not: the store says so too.
        let entry = self.calls.registry().find::<Setting>(&key);
        let entry = entry.ok_or_else(|| {
            ErrorCode::SettingsUnknown.error(
                format!("setting {key}"),
                "there is no such setting",
                "the key of a registered setting",
                "register the plugin that has the setting",
            )
        })?;
        Ok(entry.value.default.clone())
    }
}

struct LoggedToolWindows(Log);

impl LoggedToolWindows {
    fn write(&self, line: String) -> Result<(), ApiError> {
        self.0.lock().unwrap().push(line);
        Ok(())
    }
}

impl ToolWindows for LoggedToolWindows {
    fn refresh(&self, window: String, parent: Option<String>) -> Result<(), ApiError> {
        match parent {
            Some(parent) => self.write(format!("refresh {window} {parent}")),
            None => self.write(format!("refresh {window}")),
        }
    }

    fn show(&self, window: String, focus: bool) -> Result<(), ApiError> {
        let how = if focus { " with focus" } else { "" };
        self.write(format!("show {window}{how}"))
    }

    fn toggle(&self, window: String) -> Result<(), ApiError> {
        self.write(format!("toggle {window}"))
    }

    fn select(&self, window: String, node: String) -> Result<(), ApiError> {
        self.write(format!("select {window} {node}"))
    }
}

/// The service `native-views` without a window (docs/decisions/0052): `open-view <view> <key>`, with ` with
/// focus`, and `close-view <view> <key>` in the log; a view that is not contributed is an error, as in the
/// application.
struct LoggedNativeViews {
    registry: Registry,
    log: Log,
}

impl LoggedNativeViews {
    fn write(&self, view: &str, line: String) -> Result<(), ApiError> {
        if self.registry.find::<EditorView>(view).is_none() {
            return Err(ErrorCode::NativeViewsUnknown.error(
                format!("native view {view}"),
                "there is no such editor view",
                "the id of a registered `editor-view`",
                "correct the id or contribute the editor view",
            ));
        }
        self.log.lock().unwrap().push(line);
        Ok(())
    }
}

impl NativeViews for LoggedNativeViews {
    fn open(&self, view: String, key: String, focus: bool) -> Result<(), ApiError> {
        let how = if focus { " with focus" } else { "" };
        self.write(&view, format!("open-view {view} {key}{how}"))
    }

    fn close(&self, view: String, key: String) -> Result<(), ApiError> {
        self.write(&view, format!("close-view {view} {key}"))
    }
}

/// The project whose files are the ones of [`MemoryDocuments`].
pub struct MemoryProject {
    paths: Arc<ProjectPaths>,
    documents: MemoryDocuments,
    trust: ProjectTrust,
}

impl Project for MemoryProject {
    fn root(&self) -> BoxFuture<'_, String> {
        let root = self.paths.real_root().unwrap_or(self.paths.root());
        Box::pin(std::future::ready(root.to_string_lossy().into_owned()))
    }

    fn read_directory(&self, path: String) -> BoxFuture<'_, Result<Vec<DirectoryEntry>, ApiError>> {
        Box::pin(async move {
            self.paths.resolve(&path)?;
            let prefix = match path.as_str() {
                "" => String::new(),
                path => format!("{path}/"),
            };
            let mut entries = BTreeMap::new();
            let files = self.documents.files().into_iter();
            for file in files.filter(|file| !Path::new(file).is_absolute()) {
                if let Some(rest) = file.strip_prefix(&prefix) {
                    let (name, kind) = match rest.split_once('/') {
                        Some((name, _)) => (name, EntryKind::Directory),
                        None => (rest, EntryKind::File),
                    };
                    entries.insert(name.to_owned(), kind);
                }
            }
            let entries = entries.into_iter().map(|(name, kind)| DirectoryEntry {
                name,
                kind,
                symbolic_link: false,
            });
            Ok(entries.collect())
        })
    }

    fn absolute_path(&self, path: String) -> Result<String, ApiError> {
        let absolute = self.paths.at_home(&path, Some(Path::new("/home/ada")))?;
        Ok(absolute.to_string_lossy().into_owned())
    }

    /// The files have no times: each entry was changed a second after the one before it, by the names.
    fn read_times(&self, path: String) -> BoxFuture<'_, Result<Vec<EntryTime>, ApiError>> {
        Box::pin(async move {
            let entries = self.read_directory(path).await?.into_iter();
            let times = (1..).zip(entries).map(|(second, entry)| EntryTime {
                name: entry.name,
                modified: second * 1000,
            });
            Ok(times.collect())
        })
    }

    fn is_trusted(&self) -> bool {
        self.trust.is_trusted()
    }
}
