//! The settings end to end: a built-in plugin, the registry, the calls and the store with files, on the
//! executor of GPUI.

#[path = "../plugin_api/gpui_runtime.rs"]
mod gpui_runtime;
#[path = "../plugin_api/sample.rs"]
mod sample;

use std::{
    fs,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{BackgroundExecutor, TestAppContext};
use webcyclone_core::{
    Call, Calls, NotConnected, Paths, Registry, SettingChange, SettingsFiles, SettingsLayer,
    SettingsSeverity, SettingsStore, TrustLevel,
    api::{
        BoxFuture,
        errors::ApiError,
        project::{DirectoryEntry, EntryKind, Project},
        settings::Settings as _,
        texts::Label,
        tool_windows::ToolWindows,
        values::Value,
    },
};

use gpui_runtime::GpuiRuntime;

const SHOW_HIDDEN: &str = "sample.show-hidden";

/// The core of an application with the plugin `sample`, the files are in a directory of the test.
struct Application {
    dir: TempDir,
    registry: Registry,
    calls: Calls,
    settings: SettingsStore,
    /// What the plugin did with the host.
    log: Arc<Mutex<Vec<String>>>,
    executor: BackgroundExecutor,
}

impl Application {
    /// `user` and `project` are the settings files as they are before the start.
    fn start(user: Option<&str>, project: Option<&str>, cx: &mut TestAppContext) -> Self {
        let dir = TempDir::new();
        let paths = Paths::new(dir.0.join("config"));
        let root = dir.0.join("project");
        for (file, text) in [
            (paths.settings(), user),
            (Paths::project_settings(&root), project),
        ] {
            if let Some(text) = text {
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, text).unwrap();
            }
        }

        let registry = Registry::new();
        let runtime = Arc::new(GpuiRuntime(cx.executor()));
        let calls = Calls::new(registry.clone(), runtime.clone());
        let files = SettingsFiles::new(&paths, Some(&root));
        let settings = SettingsStore::new(calls.clone(), runtime, files);
        let log = Arc::default();
        let app = Self {
            dir,
            registry,
            calls,
            settings,
            log,
            executor: cx.executor(),
        };
        app.register();
        app
    }

    fn register(&self) {
        let host = NotConnected::host(
            Arc::new(self.calls.clone()),
            Arc::new(self.settings.clone()),
            Arc::new(LoggedToolWindows(self.log.clone())),
            Arc::new(FixedProject),
        );
        let plugin = sample::plugin(host);
        self.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    }

    fn user_file(&self) -> PathBuf {
        Paths::new(self.dir.0.join("config")).settings()
    }

    fn project_file(&self) -> PathBuf {
        Paths::project_settings(&self.dir.0.join("project"))
    }

    fn get(&self) -> Value {
        self.settings.get(SHOW_HIDDEN.into()).unwrap()
    }

    /// Runs the tasks and takes the result of a call that must have ended.
    fn result<T: Send + 'static>(&self, call: Call<T>) -> Result<T, ApiError> {
        let result = Arc::new(Mutex::new(None));
        let sent = result.clone();
        let task = self.executor.spawn(async move {
            *sent.lock().unwrap() = Some(call.await);
        });
        self.executor.run_until_parked();
        drop(task);
        let result = result.lock().unwrap().take();
        result.expect("the call ended")
    }

    fn take_log(&self) -> Vec<String> {
        self.executor.run_until_parked();
        std::mem::take(&mut self.log.lock().unwrap())
    }

    /// The names the plugin shows in its tree.
    fn tree(&self) -> Vec<String> {
        let call = self.calls.tree_children("sample.files", None).unwrap();
        let nodes = self.result(call).unwrap();
        let data = nodes.into_iter().map(|node| match node.label {
            Label::Data(label) => label,
            Label::Message(message) => message.key,
        });
        data.collect()
    }
}

struct LoggedToolWindows(Arc<Mutex<Vec<String>>>);

impl ToolWindows for LoggedToolWindows {
    fn refresh(&self, window: String, _parent: Option<String>) -> Result<(), ApiError> {
        self.0.lock().unwrap().push(format!("refresh {window}"));
        Ok(())
    }

    fn show(&self, window: String, _focus: bool) -> Result<(), ApiError> {
        self.0.lock().unwrap().push(format!("show {window}"));
        Ok(())
    }

    fn toggle(&self, window: String) -> Result<(), ApiError> {
        self.0.lock().unwrap().push(format!("toggle {window}"));
        Ok(())
    }

    fn select(&self, window: String, node: String) -> Result<(), ApiError> {
        self.0
            .lock()
            .unwrap()
            .push(format!("select {window} {node}"));
        Ok(())
    }
}

/// A project of two files, one of them hidden.
struct FixedProject;

impl Project for FixedProject {
    fn root(&self) -> BoxFuture<'_, String> {
        Box::pin(std::future::ready("/project".into()))
    }

    fn is_trusted(&self) -> bool {
        false
    }

    fn read_directory(&self, _: String) -> BoxFuture<'_, Result<Vec<DirectoryEntry>, ApiError>> {
        let entries = [".env", "a.ts"].map(|name| DirectoryEntry {
            name: name.into(),
            kind: EntryKind::File,
            symbolic_link: false,
        });
        Box::pin(std::future::ready(Ok(entries.to_vec())))
    }
}

/// A directory that is removed with its files.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NUMBER: AtomicU64 = AtomicU64::new(0);

        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let name = format!("webcyclone-app-settings-{}-{number}", process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read(file: &Path) -> String {
    fs::read_to_string(file).unwrap()
}

#[gpui_kit::test]
fn ui6_a_plugin_gets_the_value_from_the_file(cx: &mut TestAppContext) {
    let app = Application::start(Some("[sample]\nshow-hidden = true\n"), None, cx);
    assert_eq!(app.get(), false.into(), "the file is not read yet");
    assert_eq!(app.tree(), ["a.ts"]);

    assert_eq!(app.result(app.settings.reload()), Ok(()));
    assert_eq!(app.get(), true.into());
    assert_eq!(app.take_log(), ["refresh sample.files"], "it was told");
    assert_eq!(app.tree(), [".env", "a.ts"]);
    assert_eq!(app.settings.diagnostics(), []);
}

#[gpui_kit::test]
fn ui6_a_plugin_is_told_when_its_setting_is_set(cx: &mut TestAppContext) {
    let app = Application::start(None, Some("# of the project\n"), cx);
    app.settings.reload().detach();
    let mut changes = app.settings.subscribe();
    assert_eq!(app.take_log(), [""; 0]);

    let set = app.settings.set(SettingsLayer::User, SHOW_HIDDEN, true);
    assert_eq!(app.result(set.unwrap()), Ok(()));
    assert_eq!(app.take_log(), ["refresh sample.files"]);
    assert_eq!(app.tree(), [".env", "a.ts"]);
    assert_eq!(read(&app.user_file()), "[sample]\nshow-hidden = true\n");
    let change = SettingChange {
        key: SHOW_HIDDEN.into(),
        value: Some(true.into()),
    };
    assert_eq!(changes.try_next(), Some(change));

    // The project says the same: the current value does not change.
    let set = app.settings.set(SettingsLayer::Project, SHOW_HIDDEN, true);
    assert_eq!(app.result(set.unwrap()), Ok(()));
    assert_eq!(app.take_log(), [""; 0]);
    assert_eq!(changes.try_next(), None);
    assert_eq!(
        read(&app.project_file()),
        "# of the project\n\n[sample]\nshow-hidden = true\n"
    );

    // Now it is the project that decides.
    let set = app.settings.set(SettingsLayer::User, SHOW_HIDDEN, false);
    assert_eq!(app.result(set.unwrap()), Ok(()));
    assert_eq!(app.take_log(), [""; 0]);
    assert_eq!(app.get(), true.into());

    let stats = app.registry.stats("sample").unwrap();
    assert_eq!((stats.errors, stats.last_error), (0, None));
}

/// AR-1: the plugin can be removed at any time. What its user configured stays in the file.
#[gpui_kit::test]
fn ar1_the_settings_of_a_removed_plugin_stay_in_the_file(cx: &mut TestAppContext) {
    let user = "[sample] # kept\nshow-hidden = true\n";
    let app = Application::start(Some(user), None, cx);
    assert_eq!(app.result(app.settings.reload()), Ok(()));
    app.take_log();

    app.registry.unregister("sample").unwrap();
    let error = app.settings.get(SHOW_HIDDEN.into()).unwrap_err();
    assert_eq!(error.code, "settings.unknown");
    let diagnostics = app.settings.diagnostics();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].severity, SettingsSeverity::Note);
    assert_eq!(diagnostics[0].key.as_deref(), Some(SHOW_HIDDEN));
    assert_eq!(diagnostics[0].line, Some(2));
    assert_eq!(read(&app.user_file()), user);

    app.register();
    assert_eq!(app.take_log(), ["refresh sample.files"], "it is told again");
    assert_eq!(app.get(), true.into());
    assert_eq!(app.settings.diagnostics(), []);
}

/// AG-6: a mistake in the file has no effect and is explained.
#[gpui_kit::test]
fn ag6_a_mistake_in_a_file_does_not_stop_the_application(cx: &mut TestAppContext) {
    let app = Application::start(
        Some("[sample]\nshow-hidden = true\n"),
        Some("[sample]\nshow-hidden = \"yes\"\n"),
        cx,
    );
    assert_eq!(app.result(app.settings.reload()), Ok(()));
    assert_eq!(app.get(), true.into(), "the layer is skipped for the key");
    let diagnostics = app.settings.diagnostics();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].severity, SettingsSeverity::Error);
    assert_eq!(diagnostics[0].layer, SettingsLayer::Project);
    let file = app.project_file();
    assert_eq!(
        diagnostics[0].error.to_string(),
        format!(
            "settings.wrong-kind: {}, line 2, setting sample.show-hidden: the value is a text; \
             expected: a value of the kind boolean, for example `true`; fix: write a value of this \
             kind or remove the line; until then the value of the next layer is used",
            file.display()
        )
    );

    fs::write(app.user_file(), "[sample]\nshow-hidden = \n").unwrap();
    assert_eq!(app.result(app.settings.reload()), Ok(()));
    assert_eq!(app.get(), true.into(), "the values from before the error");
    assert_eq!(app.settings.diagnostics().len(), 2);
}

/// AR-4: the thread that draws starts the work and goes on. With the executor of GPUI parked nothing
/// is read or written.
#[gpui_kit::test]
fn ar4_the_main_thread_does_not_wait_for_the_disk(cx: &mut TestAppContext) {
    let app = Application::start(None, None, cx);
    cx.run_until_parked();

    let reload = app.settings.reload();
    let set = app.settings.set(SettingsLayer::User, SHOW_HIDDEN, true);
    assert_eq!(app.get(), true.into(), "set has an effect at once");
    assert!(!app.user_file().exists());
    assert_eq!(app.result(reload), Ok(()));
    assert_eq!(app.result(set.unwrap()), Ok(()));
    assert!(app.user_file().exists());
}
