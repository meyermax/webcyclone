//! The plugin API end to end: a built-in plugin, the registry and the calls on the executor of GPUI.

mod contract;
mod gpui_runtime;
mod guide;
mod host;
mod language;
mod on_disk;
mod sample;
mod stage3;
mod stage3_tests;
mod stage4;
mod stage4_tests;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::TestAppContext;
use webcyclone_core::{
    Call, Calls, Change, ExtensionPoint, Registry, TrustLevel,
    api::{
        BoxFuture, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        keymap::{KeyBinding, Platform},
        settings::Setting,
        texts::Label,
        themes::{Appearance, Color, ColorRole, Theme},
        tool_windows::{Dock, ToolWindow, ToolWindowEvent, TreeNode},
        values::Value,
    },
};

use gpui_runtime::GpuiRuntime;
use host::{Log, MemoryProject, MemorySettings, take};

/// The core of an application with the plugin `sample`.
struct Application {
    registry: Registry,
    calls: Calls,
    settings: MemorySettings,
    log: Log,
}

fn application(files: Vec<String>, cx: &mut TestAppContext) -> Application {
    let registry = Registry::new();
    let runtime = Arc::new(GpuiRuntime(cx.executor()));
    let calls = Calls::new(registry.clone(), runtime);
    let settings = MemorySettings {
        registry: registry.clone(),
        values: Arc::default(),
    };
    let log = Log::default();
    let project = MemoryProject {
        files,
        ..MemoryProject::default()
    };
    host::register_editor(&registry, &log);
    let host = host::host(&calls, project, &settings, &log);
    registry
        .register(sample::plugin(host), TrustLevel::BuiltIn)
        .unwrap();
    Application {
        registry,
        calls,
        settings,
        log,
    }
}

fn files(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

/// Runs the tasks and takes the result of a call that must have ended.
fn result<T: Send + 'static>(call: Call<T>, cx: &mut TestAppContext) -> Result<T, ApiError> {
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

fn children(app: &Application, parent: Option<&str>, cx: &mut TestAppContext) -> Vec<TreeNode> {
    let call = app.calls.tree_children("sample.files", parent).unwrap();
    result(call, cx).unwrap()
}

fn ids(nodes: &[TreeNode]) -> Vec<&str> {
    nodes.iter().map(|node| node.id.as_str()).collect()
}

#[gpui_kit::test]
fn ar3_the_sample_contributes_to_every_extension_point(cx: &mut TestAppContext) {
    let registry = application(Vec::new(), cx).registry;

    let command = registry.find::<Command>("sample.toggle").unwrap();
    assert_eq!(command.plugin.as_str(), "sample");
    let bindings = registry.all::<KeyBinding>();
    let on_macos = bindings
        .iter()
        .filter(|entry| entry.value.platforms.contains(&Platform::Macos));
    let keys: Vec<_> = on_macos.map(|entry| entry.value.keys.as_str()).collect();
    assert_eq!(keys, ["cmd-9"]);
    let setting = registry.find::<Setting>("sample.show-hidden").unwrap();
    assert_eq!(setting.value.default, Value::Boolean(false));
    let window = registry.find::<ToolWindow>("sample.files").unwrap();
    assert_eq!(window.value.location, Dock::Left);
    let theme = registry.find::<Theme>("sample.night").unwrap();
    assert_eq!(theme.value.appearance, Appearance::Dark);
    assert_eq!(theme.value.colors[0].role, ColorRole::Background);
    assert_eq!(theme.value.colors[0].color, Color::rgb(0x101418));

    for (key, text) in [
        (&command.value.title_key, "Sample Files"),
        (
            &setting.value.description_key,
            "Show files whose names start with a dot",
        ),
        (&window.value.title_key, "Files"),
        (&theme.value.name_key, "Sample Night"),
    ] {
        assert_eq!(registry.text("sample", key, "en"), text);
    }
}

#[gpui_kit::test]
fn ar3_a_command_of_the_sample_reaches_the_host(cx: &mut TestAppContext) {
    let app = application(Vec::new(), cx);
    let call = app.calls.run_command("sample.toggle", Vec::new()).unwrap();
    assert_eq!(result(call, cx), Ok(()));
    assert_eq!(take(&app.log), ["toggle sample.files"]);

    let stats = app.registry.stats("sample").unwrap();
    assert_eq!((stats.calls, stats.errors), (1, 0));
}

#[gpui_kit::test]
fn ar3_the_tree_of_the_sample_is_the_project_level_by_level(cx: &mut TestAppContext) {
    let app = application(files(&["b.ts", "src/z/q.ts", "src/a.ts", "a.ts"]), cx);

    let roots = children(&app, None, cx);
    assert_eq!(ids(&roots), ["src", "a.ts", "b.ts"]);
    assert_eq!(roots[0].label, Label::from("src"));
    assert!(roots[0].expandable);
    assert!(!roots[1].expandable);
    let nested = children(&app, Some("src"), cx);
    assert_eq!(ids(&nested), ["src/z", "src/a.ts"]);
    assert_eq!(nested[1].label, Label::from("a.ts"));
    assert_eq!(take(&app.log), ["read ``", "read `src`"]);
}

/// A project of 100 thousand files costs as much as the part of it that is expanded.
#[gpui_kit::test]
fn ar4_a_big_project_is_read_only_where_it_is_expanded(cx: &mut TestAppContext) {
    let paths = (0..100_000).map(|n| format!("{}/{}/{n}.ts", n / 10_000, n / 100 % 100));
    let app = application(paths.collect(), cx);

    assert_eq!(children(&app, None, cx).len(), 10);
    assert_eq!(children(&app, Some("3"), cx).len(), 100);
    assert_eq!(children(&app, Some("3/7"), cx).len(), 100);
    assert_eq!(take(&app.log), ["read ``", "read `3`", "read `3/7`"]);
}

#[gpui_kit::test]
fn ar3_an_activated_node_opens_the_file_with_a_command_of_the_core(cx: &mut TestAppContext) {
    let app = application(files(&["src/a.ts"]), cx);
    for event in [
        ToolWindowEvent::Expanded("src".into()),
        ToolWindowEvent::Selected("src/a.ts".into()),
        ToolWindowEvent::Activated("src/a.ts".into()),
    ] {
        let event = app.calls.tool_window_event("sample.files", event).unwrap();
        assert_eq!(result(event, cx), Ok(()));
    }
    assert_eq!(
        take(&app.log),
        ["editor.open-file Text(\"src/a.ts\")"],
        "a plugin starts a command of another one by its id"
    );
    assert_eq!(app.registry.stats("editor").unwrap().calls, 1);
}

#[gpui_kit::test]
fn ar3_a_changed_setting_refreshes_the_tree(cx: &mut TestAppContext) {
    let app = application(files(&[".env", "a.ts"]), cx);
    assert_eq!(ids(&children(&app, None, cx)), ["a.ts"]);
    take(&app.log);

    let key = "sample.show-hidden";
    let mut values = app.settings.values.lock().unwrap();
    values.insert(key.into(), Value::Boolean(true));
    drop(values);
    let changed = app.calls.setting_changed(key, true.into()).unwrap();
    assert_eq!(result(changed, cx), Ok(()));
    assert_eq!(take(&app.log), ["refresh sample.files None"]);
    assert_eq!(ids(&children(&app, None, cx)), [".env", "a.ts"]);
}

/// AR-1: without the plugin nothing of it stays.
#[gpui_kit::test]
async fn ar1_the_sample_is_removed_with_everything_it_contributed(cx: &mut TestAppContext) {
    let app = application(Vec::new(), cx);
    let mut changes = app.registry.subscribe();
    app.registry.unregister("sample").unwrap();

    assert!(app.registry.contributions("sample").is_empty());
    assert_eq!(app.registry.all::<Command>().len(), 1); // of the editor
    assert_eq!(app.registry.all::<KeyBinding>().len(), 0);
    let mut points = Vec::new();
    while let Some(Change::Removed { point, .. }) = changes.next().await {
        points.push(point);
    }
    assert_eq!(
        points,
        [
            ExtensionPoint::Commands,
            ExtensionPoint::KeyBindings,
            ExtensionPoint::KeyBindings,
            ExtensionPoint::Settings,
            ExtensionPoint::ToolWindows,
            ExtensionPoint::Themes,
        ]
    );
    let error = app.calls.run_command("sample.toggle", Vec::new());
    assert_eq!(error.err().unwrap().code, "commands.unknown");
}

/// AR-4: the limits work on the clock of GPUI, so tests of the interface control them.
#[gpui_kit::test]
fn ar4_a_plugin_that_hangs_ends_with_a_timeout(cx: &mut TestAppContext) {
    struct Hangs;

    impl CommandHandler for Hangs {
        fn run(&self, _: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
            Box::pin(std::future::pending())
        }
    }

    let app = application(Vec::new(), cx);
    let Plugin {
        mut manifest,
        mut handlers,
    } = sample::plugin(host::host(
        &app.calls,
        MemoryProject::default(),
        &app.settings,
        &app.log,
    ));
    app.registry.unregister("sample").unwrap();
    manifest.contributions.truncate(1);
    handlers.command_handler = Some(Arc::new(Hangs));
    app.registry
        .register(Plugin { manifest, handlers }, TrustLevel::BuiltIn)
        .unwrap();

    let call = app.calls.run_command("sample.toggle", Vec::new()).unwrap();
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(4_999));
    assert_eq!(app.registry.stats("sample").unwrap().calls, 0);
    cx.executor().advance_clock(Duration::from_millis(1));
    let error = result(call, cx).unwrap_err();
    assert_eq!(error.code, "call.timeout");
    let stats = app.registry.stats("sample").unwrap();
    assert_eq!((stats.calls, stats.errors), (1, 1));
    assert_eq!(stats.total_time, Duration::from_secs(5));
}
