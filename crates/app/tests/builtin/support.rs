//! What the tests of this set share.

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::TestAppContext;
use tempfile::TempDir;
use webcyclone_app::{register_builtin_plugins, register_builtin_views};
use webcyclone_core::{
    Call, Calls, LocalProject, Registry, Runtime, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        settings::Setting,
        values::{Value, ValueKind},
    },
};

use crate::{
    gpui_runtime::GpuiRuntime,
    host::{self, Log, MemoryProject, MemorySettings},
};

/// The core of an application with the built-in plugins and a project on the disk.
pub struct Application {
    pub registry: Registry,
    pub calls: Calls,
    pub settings: MemorySettings,
    pub host: Host,
    pub log: Log,
}

/// The plugins of the core (`editor`, `ui`) are replaced, the built-in plugins are real.
pub fn application(project: &Path, cx: &mut TestAppContext) -> Application {
    let app = core(project, cx);
    host::register_editor(&app.registry, &app.log);
    register_ui(&app);
    assert_eq!(register_built_in(&app.registry, &app.host), []);
    app
}

/// Every built-in plugin of the build: the ones with native views too (`git`, docs/decisions/0052); their
/// views are not used here.
pub fn register_built_in(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut errors = register_builtin_plugins(registry, host);
    errors.extend(register_builtin_views(registry, host).errors);
    errors
}

/// The core without any plugin.
pub fn core(project: &Path, cx: &mut TestAppContext) -> Application {
    let registry = Registry::new();
    let runtime = Arc::new(GpuiRuntime(cx.executor()));
    let calls = Calls::new(registry.clone(), runtime.clone());
    let settings = MemorySettings {
        registry: registry.clone(),
        values: Arc::default(),
    };
    let log = Log::default();
    let host = Host {
        project: Arc::new(LocalProject::new(project, runtime).unwrap()),
        ..host::host(&calls, MemoryProject::default(), &settings, &log)
    };
    Application {
        registry,
        calls,
        settings,
        host,
        log,
    }
}

/// The setting `ui.theme` and the command `ui.select-theme`, which changes it.
fn register_ui(app: &Application) {
    struct Ui(MemorySettings, Log);

    impl CommandHandler for Ui {
        fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
            let Some(Value::Text(theme)) = args.into_iter().map(|arg| arg.value).next() else {
                panic!("the core checked the arguments");
            };
            self.1.lock().unwrap().push(format!("{command} {theme}"));
            let mut values = self.0.values.lock().unwrap();
            values.insert("ui.theme".into(), theme.into());
            Box::pin(std::future::ready(Ok(())))
        }
    }

    let select_theme = Command {
        id: "ui.select-theme".into(),
        title_key: "title".into(),
        condition: None,
        parameters: vec![Parameter {
            name: "theme".into(),
            kind: ValueKind::Text,
            required: true,
        }],
    };
    let theme = Setting {
        key: "ui.theme".into(),
        kind: ValueKind::Text,
        default: "".into(),
        description_key: "title".into(),
        choices: Vec::new(),
        program: false,
    };
    let plugin = Plugin {
        manifest: Manifest {
            id: "ui".into(),
            name_key: "title".into(),
            version: "0.1.0".into(),
            api_version: "0.4.0".into(),
            contributions: vec![select_theme.into(), theme.into()],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Title\"".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Ui(app.settings.clone(), app.log.clone()))),
            ..Handlers::default()
        },
    };
    app.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
}

/// Runs the tasks and takes the result of a call that must have ended.
pub fn result<T: Send + 'static>(call: Call<T>, cx: &mut TestAppContext) -> Result<T, ApiError> {
    let result = Arc::new(Mutex::new(None));
    let task = {
        let result = result.clone();
        cx.executor().spawn(async move {
            *result.lock().unwrap() = Some(call.await);
        })
    };
    cx.run_until_parked();
    drop(task);
    let result = result.lock().unwrap().take();
    result.expect("the call ended")
}

/// Runs a command without arguments.
pub fn run(app: &Application, command: &str, cx: &mut TestAppContext) -> Result<(), ApiError> {
    result(app.calls.run_command(command, Vec::new()).unwrap(), cx)
}

/// A directory with these files, and with empty directories where a path ends with `/`.
pub fn directory(paths: &[&str]) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    for path in paths {
        let path = root.path().join(path);
        if path.as_os_str().to_string_lossy().ends_with('/') {
            fs::create_dir_all(path).unwrap();
        } else {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
    }
    root
}

/// Keeps the tasks until the test runs them.
#[derive(Default)]
pub struct HeldTasks(pub Mutex<Vec<BoxFuture<'static, ()>>>);

impl Runtime for HeldTasks {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        self.0.lock().unwrap().push(task);
    }

    fn timer(&self, _: Duration) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }
}
