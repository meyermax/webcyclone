//! AG-8: every example of the reference of the extension points (`docs/agent/examples/<point>`, the plugin each page of
//! `docs/agent/points` shows whole) is loaded the way an agent installs it — the folder copied into the folder of
//! the global plugins of a temporary configuration — by the real host: the reader of `plugin.toml`, the converter of
//! TypeScript and the engine, with the watcher of the system. A plugin that asks for permissions waits for a person,
//! as its page says, and gets them the way a person gives them (the product's decision, `Answers::allow`). Then the
//! check of the point does what a person or the core does and looks for what the page promises: the contribution in
//! the registry, the handler that answers, the service that was called. The services are the ones of the core for
//! tests (`TestHost`) with the own services of plugins, a clipboard in memory and a terminal provider that writes its
//! runs down.
//!
//! [`ag8_every_point_has_a_page_an_example_and_a_check`] fails when a point of the contract (the data the generator
//! makes of the WIT files) has no page, no example or no check here: a new point is not done without them.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tempfile::TempDir;
use webcyclone_core::{
    ClipboardRequest, Contributed, DataStores, ExtensionPoint, GrantPlace, LeavingMarks,
    OwnServices, ProjectPaths, ProjectWatcher, Runtime, StorageService, TrustLevel, UserPath,
    api::{
        errors::ApiError,
        points::{Kind, POINTS},
    },
    testing::{self as stubs, TestHost, ThreadRuntime, wait},
};
use webcyclone_plugin_host::{
    Limits, Settings,
    lifecycle::{
        Origin, PluginState, PluginStatus, ProcessPlugins, ProcessSettings, ProjectParts,
        ProjectPlugins,
    },
};

mod contributions;
mod handlers;
mod services;

/// The folder of the examples, from the root of the repository.
const EXAMPLES: &str = "docs/agent/examples";
/// The folder of the pages.
const PAGES: &str = "docs/agent/points";

/// The root of the repository.
fn repository() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
    root.expect("the crate is in crates/plugin_host").to_owned()
}

/// The folder of a plugin to load: `$WEBCYCLONE_POINT_FOLDER` when it is set — a plugin an agent wrote from a page,
/// checked as the example of that page — else the example of the point.
fn folder_of(point: &str) -> PathBuf {
    match std::env::var_os("WEBCYCLONE_POINT_FOLDER") {
        Some(folder) if std::env::var("WEBCYCLONE_POINT").as_deref() == Ok(point) => {
            PathBuf::from(folder)
        }
        _ => repository().join(EXAMPLES).join(point),
    }
}

/// The id of a plugin: the key `id` of its `plugin.toml`.
fn id_in(folder: &Path) -> String {
    let manifest = std::fs::read_to_string(folder.join("plugin.toml"))
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
    let line = manifest
        .lines()
        .find_map(|line| line.trim().strip_prefix("id = \""));
    let id = line.and_then(|rest| rest.split_once('"')).map(|(id, _)| id);
    id.unwrap_or_else(|| panic!("{}: no id", folder.display()))
        .to_owned()
}

/// Copies a folder, as a user does who installs a plugin by copying its folder.
fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            write(&target, &std::fs::read_to_string(entry.path()).unwrap());
        }
    }
}

/// Writes a file whole; a program of data protection may refuse the first write into a new file once.
fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    for attempt in 0..3 {
        match std::fs::write(path, text) {
            Ok(()) => return,
            Err(error) if attempt < 2 => {
                eprintln!("{}: {error}, again", path.display());
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => panic!("{}: {error}", path.display()),
        }
    }
}

/// The compiled engine and converter, kept between the tests of a run.
fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// What a world starts with besides the example.
#[derive(Default)]
struct Start<'a> {
    /// Files of the project, on the disk and in the documents of the test.
    files: &'a [(&'a str, &'a str)],
    /// Programs that the processes of the test know.
    programs: &'a [&'a str],
}

/// A process with the example in the folder of its global plugins, and a project.
struct World {
    point: String,
    id: String,
    _config: TempDir,
    _project: TempDir,
    /// The real path of the root of the project.
    root: PathBuf,
    process: ProcessPlugins,
    test: TestHost,
    plugins: ProjectPlugins,
    told: Arc<Mutex<Vec<ApiError>>>,
    /// The text on the clipboard of the test.
    clipboard: Arc<Mutex<Option<String>>>,
    /// What the terminal provider of the test was asked.
    terminal: Arc<Mutex<Vec<String>>>,
    _own: Arc<OwnServices>,
    _watcher: ProjectWatcher,
}

impl World {
    fn of(point: &str) -> Self {
        Self::with(point, Start::default())
    }

    fn with(point: &str, start: Start<'_>) -> Self {
        let source = folder_of(point);
        assert!(
            source.join("plugin.toml").is_file(),
            "the point {point} has no example: {}",
            source.display()
        );
        let id = id_in(&source);
        let config = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(project.path()).unwrap();
        let global = config.path().join("plugins");
        copy_folder(&source, &global.join(&id));
        for (path, text) in start.files {
            write(&root.join(path), text);
        }
        let process = ProcessPlugins::new(ProcessSettings {
            global: Some(global),
            cache: Some(cache()),
            safe_mode: false,
            watch_the_disk: true,
            host: Settings {
                cache: None,
                threads: 2,
                limits: Limits::default(),
            },
            data: Some(config.path().join("data")),
        });
        futures_lite::future::block_on(process.prepare())
            .expect("the engine and the converter start");
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let test = TestHost::at(&root, runtime.clone());
        test.trust.set(true);
        for (path, text) in start.files {
            test.documents.add_file(path, text);
        }
        for program in start.programs {
            test.processes.add_program(program);
        }
        // The terminal finds a program by its name in the PATH of the user: the one of the project here.
        let path = UserPath::given(root.join("bin").display().to_string());
        let _ = test.terminals.clone().with_user_path(path);
        let own = Arc::new(OwnServices {
            storage: StorageService::new(
                DataStores::new(
                    Some(config.path().join("data/plugin-data")),
                    Arc::new(|_| {}),
                    runtime.clone(),
                ),
                test.paths.clone(),
            ),
            secrets: stubs::secrets_in_memory(),
            leaving: LeavingMarks::new(test.registry.clone()),
            terminals: test.terminals.clone(),
            search: test.services.search.clone(),
            runtime: runtime.clone(),
        });
        test.registry.set_own_services(&own);
        let clipboard = Arc::<Mutex<Option<String>>>::default();
        let (service, requests) = webcyclone_core::clipboard();
        let held = clipboard.clone();
        std::thread::spawn(move || {
            futures_lite::future::block_on(async move {
                while let Some(request) = requests.next().await {
                    match request {
                        ClipboardRequest::Read(answer) => {
                            drop(answer.try_send(held.lock().unwrap().clone()))
                        }
                        ClipboardRequest::Write(new, answer) => {
                            *held.lock().unwrap() = Some(new);
                            let _ = answer.try_send(());
                        }
                    }
                }
            })
        });
        let terminal = Arc::<Mutex<Vec<String>>>::default();
        let asked = terminal.clone();
        let mut provider = stubs::plugin(
            "terminal",
            vec![stubs::terminal_provider("terminal.tabs").into()],
        );
        provider.handlers = stubs::handlers(move |call: String| {
            asked.lock().unwrap().push(call);
            async { Ok(()) }
        });
        test.registry
            .register(provider, TrustLevel::BuiltIn)
            .unwrap();
        let mut services = test.host();
        services.clipboard = Arc::new(service);
        let paths = Arc::new(ProjectPaths::new(&root).unwrap());
        let (watcher, started) = ProjectWatcher::start(paths, test.calls.clone(), runtime.clone());
        wait(started.recv()).unwrap().unwrap();
        let told = Arc::<Mutex<Vec<ApiError>>>::default();
        let telling = told.clone();
        let parts = ProjectParts {
            calls: test.calls.clone(),
            services,
            runtime,
            root: root.clone(),
            trust: test.trust.clone(),
            changes: Some(watcher.subscribe()),
            // What a person answers: the product's decision, in the data directory of the test.
            decision: Arc::new(process.answers().clone()),
            tell: Arc::new(move |errors| telling.lock().unwrap().extend(errors)),
            withdraw: Arc::new(|_| {}),
        };
        let plugins = ProjectPlugins::start(&process, parts);
        let world = Self {
            point: point.to_owned(),
            id,
            _config: config,
            _project: project,
            root,
            process,
            test,
            plugins,
            told,
            clipboard,
            terminal,
            _own: own,
            _watcher: watcher,
        };
        world.register();
        world
    }

    /// Waits until the plugin is registered; a plugin that asks for permissions first waits for a person, who
    /// allows what it asks.
    fn register(&self) {
        let status = self.wait_until("registered or waiting for a person", |status| {
            matches!(
                status.state,
                PluginState::Registered | PluginState::WaitsForPermissions
            )
        });
        let asks = std::fs::read_to_string(folder_of(&self.point).join("plugin.toml"))
            .unwrap()
            .contains("[permissions]");
        if status.state == PluginState::WaitsForPermissions {
            assert!(
                asks,
                "{}: waits for permissions it does not ask for",
                self.point
            );
            let requested = status.requested.clone().unwrap_or_default();
            let code = status.code.clone().unwrap();
            self.process
                .answers()
                .allow(&self.id, &GrantPlace::Global, &requested, &code)
                .unwrap();
            self.wait_until("registered once a person allowed it", |status| {
                status.state == PluginState::Registered
            });
        } else {
            assert!(
                !asks,
                "{}: asks for permissions and was not stopped until a person answers",
                self.point
            );
        }
        let status = self.status().expect("a status");
        assert!(
            status.problems.is_empty(),
            "the example of {} registers with problems: {:#?}",
            self.point,
            status.problems
        );
        self.plugins.first_frame();
    }

    fn status(&self) -> Option<PluginStatus> {
        let mut statuses = self.plugins.statuses().into_iter();
        statuses.rfind(|status| status.id == self.id && status.origin == Origin::Global)
    }

    /// Waits until the status of the plugin is `what`; else fails with the point, the last status and what was
    /// told.
    fn wait_until(&self, what: &str, expected: impl Fn(&PluginStatus) -> bool) -> PluginStatus {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            match self.status() {
                Some(status) if expected(&status) => return status,
                status if Instant::now() > deadline => panic!(
                    "the example of {} ({}) is not {what}: {status:#?}\ntold: {:?}",
                    self.point,
                    self.id,
                    self.told()
                ),
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    /// Waits until `done` holds; else fails with the point and `what`.
    fn until(&self, what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(
                Instant::now() < deadline,
                "the example of {} ({}): {what}\nstatus: {:#?}\ntold: {:?}",
                self.point,
                self.id,
                self.status(),
                self.told()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Runs a command as a person does, from Find Action: the plugin may show its dialogs for a while.
    fn run(&self, command: &str) {
        self.run_with(command, Vec::new());
    }

    fn run_with(&self, command: &str, args: Vec<webcyclone_core::api::commands::Argument>) {
        let call = self
            .test
            .calls
            .run_command_by_person(command, args)
            .unwrap_or_else(|error| panic!("{}: {command}: {error}", self.point));
        wait(call).unwrap_or_else(|error| panic!("{}: {command}: {error}", self.point));
    }

    /// The texts of the notifications on the screen.
    fn notifications(&self) -> Vec<String> {
        let shown = self.test.services.notifications.shown("en").into_iter();
        shown.map(|shown| shown.text).collect()
    }

    /// Waits for a notification with this text.
    fn notified(&self, text: &str) {
        self.until(&format!("no notification {text:?}"), || {
            self.notifications().iter().any(|shown| shown == text)
        });
    }

    /// The texts of the items of the status bar.
    fn status_items(&self) -> Vec<String> {
        let items = self.test.services.status_items.items("en").into_iter();
        items.map(|item| item.text).collect()
    }

    /// Waits for an item of the status bar with this text.
    fn status_says(&self, text: &str) {
        self.until(&format!("no status item {text:?}"), || {
            self.status_items().iter().any(|item| item == text)
        });
    }

    /// Whether the registry has a contribution of the plugin with this id to the point of `T`.
    fn contributes<T: Contributed>(&self, id: &str) -> bool {
        self.test.registry.find::<T>(id).is_some()
    }

    /// The points the plugin contributes to.
    fn points(&self) -> Vec<ExtensionPoint> {
        let contributions = self.test.registry.contributions(&self.id);
        let mut points: Vec<ExtensionPoint> =
            contributions.into_iter().map(|(_, point)| point).collect();
        points.sort();
        points.dedup();
        points
    }

    fn told(&self) -> Vec<ApiError> {
        std::mem::take(&mut self.told.lock().unwrap())
    }
}

/// The checks, a test each, and the list of the points they check.
macro_rules! checks {
    ($($test:ident: $point:literal => $check:path,)*) => {
        /// The points that have a check, in the order of the tests.
        const CHECKED: &[&str] = &[$($point),*];
        $(
            #[test]
            fn $test() {
                $check();
            }
        )*
    };
}

checks! {
    ag8_command: "command" => contributions::command,
    ag8_key_binding: "key-binding" => contributions::key_binding,
    ag8_setting: "setting" => contributions::setting,
    ag8_tool_window: "tool-window" => contributions::tool_window,
    ag8_theme: "theme" => contributions::theme,
    ag8_menu_item: "menu-item" => contributions::menu_item,
    ag8_document_listener: "document-listener" => contributions::document_listener,
    ag8_project_listener: "project-listener" => contributions::project_listener,
    ag8_language_provider: "language-provider" => contributions::language_provider,
    ag8_search_source: "search-source" => contributions::search_source,
    ag8_status_item: "status-item" => contributions::status_item,
    ag8_notification: "notification" => contributions::notification,
    ag8_process: "process" => contributions::process,
    ag8_pick_list: "pick-list" => contributions::pick_list,
    ag8_text_prompt: "text-prompt" => contributions::text_prompt,
    ag8_confirmation: "confirmation" => contributions::confirmation,
    ag8_language: "language" => contributions::language,
    ag8_language_server: "language-server" => contributions::language_server,
    ag8_decoration_source: "decoration-source" => contributions::decoration_source,
    ag8_command_handler: "command-handler" => handlers::command_handler,
    ag8_settings_handler: "settings-handler" => handlers::settings_handler,
    ag8_tool_window_handler: "tool-window-handler" => handlers::tool_window_handler,
    ag8_document_handler: "document-handler" => handlers::document_handler,
    ag8_project_handler: "project-handler" => handlers::project_handler,
    ag8_language_handler: "language-handler" => handlers::language_handler,
    ag8_search_handler: "search-handler" => handlers::search_handler,
    ag8_pick_list_handler: "pick-list-handler" => handlers::pick_list_handler,
    ag8_documents: "documents" => services::documents,
    ag8_diagnostics: "diagnostics" => services::diagnostics,
    ag8_commands: "commands" => services::commands,
    ag8_settings: "settings" => services::settings,
    ag8_tool_windows: "tool-windows" => services::tool_windows,
    ag8_project: "project" => services::project,
    ag8_search: "search" => services::search,
    ag8_status_bar: "status-bar" => services::status_bar,
    ag8_notifications: "notifications" => services::notifications,
    ag8_processes: "processes" => services::processes,
    ag8_pick_lists: "pick-lists" => services::pick_lists,
    ag8_dialogs: "dialogs" => services::dialogs,
    ag8_terminals: "terminals" => services::terminals,
    ag8_system: "system" => services::system,
    ag8_storage: "storage" => services::storage,
    ag8_clipboard: "clipboard" => services::clipboard,
    ag8_secrets: "secrets" => services::secrets,
    ag8_leaving: "leaving" => services::leaving,
    ag8_decorations: "decorations" => services::decorations,
}

/// AG-7, AG-8: every point of the contract has its page, its example and its check here; nothing is here for a
/// point the contract does not have.
#[test]
fn ag8_every_point_has_a_page_an_example_and_a_check() {
    let mut missing = Vec::new();
    for point in &POINTS {
        let page = repository().join(PAGES).join(format!("{}.md", point.name));
        if !page.is_file() {
            missing.push(format!("{}: no page {}", point.name, page.display()));
        }
        let example = repository().join(EXAMPLES).join(point.name);
        if !example.join("plugin.toml").is_file() {
            missing.push(format!("{}: no example {}", point.name, example.display()));
        }
        if !CHECKED.contains(&point.name) {
            missing.push(format!(
                "{}: no check in crates/plugin_host/tests/points",
                point.name
            ));
        }
    }
    for checked in CHECKED {
        if !POINTS.iter().any(|point| point.name == *checked) {
            missing.push(format!(
                "{checked}: checked, and the contract has no such point"
            ));
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// SEC-1, AG-7: a contribution point of the reference is one the core opens to third-party plugins — its example
/// registers as one (the check of the point) with the array of tables of its name — and each point the core opens has
/// its page: the list of the generator (`BUILT_IN_CONTRIBUTIONS` in `crates/plugin_api/bindgen`) and the core agree.
#[test]
fn ag7_sec1_the_contributions_of_the_reference_are_the_points_the_core_opens() {
    let open = ExtensionPoint::ALL
        .into_iter()
        .filter(|point| point.required_trust() == TrustLevel::ThirdParty);
    let open: Vec<String> = open.map(|point| point.to_string()).collect();
    let contributions: Vec<&str> = POINTS
        .iter()
        .filter(|point| point.kind == Kind::Contribution)
        .map(|point| point.name)
        .collect();
    assert_eq!(
        contributions.len(),
        open.len(),
        "the reference has the contributions {contributions:?}, the core opens {open:?}"
    );
    for point in contributions {
        let manifest = repository().join(EXAMPLES).join(point).join("plugin.toml");
        let manifest = std::fs::read_to_string(&manifest).unwrap_or_default();
        assert!(
            manifest.contains(&format!("[[{point}]]")) || manifest.contains(&format!("{point} = ")),
            "the example of {point} does not declare it"
        );
    }
}

/// An argument of a command.
fn argument(
    name: &str,
    value: impl Into<webcyclone_core::api::values::Value>,
) -> webcyclone_core::api::commands::Argument {
    webcyclone_core::api::commands::Argument {
        name: name.to_owned(),
        value: value.into(),
    }
}

/// The options of a search that has none.
fn plain_search() -> webcyclone_core::api::search::SearchOptions {
    webcyclone_core::api::search::SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    }
}

impl World {
    /// What the services that only write it down were asked: the tool windows, the lists and prompts shown.
    fn log(&self) -> Vec<String> {
        self.test.take_log()
    }

    /// Waits for a line of the log that starts with `start`.
    fn logged(&self, start: &str) {
        let seen = Mutex::new(Vec::new());
        self.until(&format!("no line {start:?} in the log: {seen:?}"), || {
            let mut seen = seen.lock().unwrap();
            seen.extend(self.log());
            seen.iter().any(|line| line.starts_with(start))
        });
    }

    /// The labels that a search of this kind finds, after every source ended.
    fn search(
        &self,
        kind: webcyclone_core::api::search::SearchKind,
        text: &str,
    ) -> Vec<webcyclone_core::api::search::SearchResult> {
        let mut run = self
            .test
            .services
            .search
            .start(kind, text, 100, &plain_search())
            .unwrap();
        let mut found = Vec::new();
        while let Some(update) = wait(run.next()) {
            match update {
                webcyclone_core::SearchUpdate::Results { results, .. } => found.extend(results),
                webcyclone_core::SearchUpdate::Ended { result, source } => {
                    if let Err(error) = result {
                        panic!("{}: the search of {source} ended with {error}", self.point);
                    }
                }
            }
        }
        found
    }
}
