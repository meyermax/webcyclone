//! Headless UI tests of the application startup and shutdown.

#[path = "shell/sample.rs"]
#[allow(dead_code)]
mod sample;

use std::{cell::Cell, path::Path, path::PathBuf, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Focusable as _, OperatingSystem, PlatformInfo,
    PlatformTarget, TestAppContext, px, size, test::TestWindowExt as _,
};
use tempfile::TempDir;
use webcyclone_app::{Application, QUIT, Startup, reopen, start, welcome_window};
use webcyclone_core::{
    Calls, KeymapStore, NotificationStore, Paths, Registry, SettingsFiles, SettingsStore,
    StatusItems, TrustLevel,
    api::commands::{Argument, Command, Commands as _},
    current_platform,
};
use webcyclone_editor::{EDITOR_TAB_ID, OPEN_FILE};
use webcyclone_ui::{
    FIND_ACTION, GpuiRuntime, MAIN_WINDOW_ID, MainWindowServices, SELECT_THEME,
    commands::CommandRunner, main_window_options, open_main_window,
};

struct Started {
    app: Application,
    /// How many times the application was asked to quit.
    quits: Rc<Cell<usize>>,
    _config: TempDir,
}

fn start_app(project: &str, cx: &mut TestAppContext) -> Started {
    // A project in the repository of WebCyclone, such as this crate: the plugin git reads it on threads of its
    // own (docs/decisions/0053).
    cx.executor().allow_parking();
    let config = tempfile::tempdir().unwrap();
    let startup = Startup {
        paths: Ok(Paths::new(config.path())),
        watch_the_disk: false,
        ..Startup::new(PathBuf::from(project))
    };
    let quits = Rc::new(Cell::new(0));
    let app = cx
        .update(|cx| {
            let quits = quits.clone();
            start(startup, move |_| quits.set(quits.get() + 1), cx)
        })
        .expect("the application starts");
    cx.run_until_parked();
    Started {
        app,
        quits,
        _config: config,
    }
}

/// What a window without plugins works with.
fn services(cx: &App) -> MainWindowServices {
    let registry = Registry::new();
    let runtime = Arc::new(GpuiRuntime::new(cx.background_executor().clone()));
    let calls = Calls::new(registry.clone(), runtime.clone());
    let settings = SettingsStore::new(calls.clone(), runtime.clone(), SettingsFiles::default());
    let (_, tool_windows) = webcyclone_ui::tool_windows(registry.clone());
    let (_, main_thread) = webcyclone_ui::plugin(registry.clone(), settings);
    let (sender, messages) = webcyclone_ui::messages();
    MainWindowServices {
        runner: CommandRunner::new(calls.clone(), runtime.clone(), sender),
        keymap: KeymapStore::new(registry.clone(), runtime.clone(), current_platform(), None),
        status_items: StatusItems::new(registry.clone()),
        notifications: NotificationStore::new(registry.clone()),
        operations: webcyclone_core::Operations::new(runtime.clone()),
        calls,
        registry,
        tool_windows,
        main_thread,
        messages,
    }
}

fn close(window: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(window, |_, window, _| window.remove_window())
        .expect("the window is open");
    cx.run_until_parked();
}

/// Stage 1, step 1: the application opens one window with the root view over its whole area.
#[gpui_kit::test]
fn app_opens_a_window_with_the_root_view(cx: &mut TestAppContext) {
    let Started { app, quits, .. } = start_app("/work/app", cx);

    assert_eq!(cx.windows(), [app.window]);
    cx.update_window(app.window, |_, window, cx| {
        window.render_frame(cx);
        let root = window.find(MAIN_WINDOW_ID);
        assert!(root.visible());
        assert_eq!(root.bounds().size, window.viewport_size());
        // A window that draws its title bar shows the root view under it too (UI-9).
        let title = webcyclone_ui::title_bar::drawn_under_the_title_bar(cx);
        assert_eq!(window.viewport_size(), size(px(1440.), px(900.) + title));
        assert_eq!(app.main_window.read(cx).project(), Path::new("/work/app"));
    })
    .unwrap();
    assert_eq!(quits.get(), 0);
}

/// QA-4: the name comes from the string resources.
#[gpui_kit::test]
fn app_tells_the_system_its_identifier_and_name(cx: &mut TestAppContext) {
    start_app(".", cx);

    let (id, name) = cx.app_identity().expect("the identity is set");
    assert_eq!(id, "dev.webcyclone.app");
    assert_eq!(name, "WebCyclone");
}

/// By the default keymap of macOS; the other ones have no keys for it.
#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn app_quits_on_cmd_q(cx: &mut TestAppContext) {
    let Started { app, quits, .. } = start_app(".", cx);
    for (keys, expected) in [("q", 0), ("cmd-q", 1)] {
        cx.update_window(app.window, |_, window, cx| window.press(keys, cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(quits.get(), expected, "{keys}");
    }
}

/// UI-1: it is a command like any other, so a plugin and the palette can run it too.
#[gpui_kit::test]
fn app_quits_by_its_command(cx: &mut TestAppContext) {
    let Started { app, quits, .. } = start_app(".", cx);
    app.runner.execute(QUIT.into(), Vec::new()).unwrap();
    assert_eq!(quits.get(), 0, "only the main thread can");
    cx.run_until_parked();
    assert_eq!(quits.get(), 1);
    let title = app.registry.text("app", "commands.quit", "en");
    assert_eq!(title, "Quit");
}

/// UI-8: the last project that closes leaves the window without a project (docs/decisions/0040). When the last
/// window closes, the application quits on Windows and Linux; on macOS it stays without windows, with its menu
/// and its icon in the Dock, which brings a window back (docs/decisions/0042, 0043).
#[gpui_kit::test]
fn app_quits_when_the_last_window_closes_and_not_earlier(cx: &mut TestAppContext) {
    for os in [
        OperatingSystem::Linux,
        OperatingSystem::Windows,
        OperatingSystem::Mac,
    ] {
        let mut cx = cx.new_app();
        cx.set_platform_info(PlatformInfo {
            os,
            target: PlatformTarget::Native,
        });
        let Started { app, quits, .. } = start_app(".", &mut cx);
        let (second, _) = cx
            .update(|cx| {
                let options = main_window_options(cx);
                open_main_window(PathBuf::from("/work/other"), services(cx), options, cx)
            })
            .expect("the second window opens");

        close(app.window, &mut cx);
        assert_eq!(quits.get(), 0, "{os:?}: two windows are still open");
        let welcome = cx
            .update(welcome_window)
            .expect("the window without a project");

        close(second, &mut cx);
        assert_eq!(quits.get(), 0, "{os:?}: one window is still open");

        close(welcome, &mut cx);
        match os {
            OperatingSystem::Mac => {
                assert_eq!(quits.get(), 0, "macOS keeps the application");
                assert!(cx.windows().is_empty());
                cx.update(reopen);
                cx.run_until_parked();
                let back = cx.update(welcome_window);
                assert!(
                    back.is_some(),
                    "the Dock brings the window without a project back"
                );
            }
            _ => assert_eq!(quits.get(), 1, "{os:?}"),
        }
        cx.quit();
    }
}

/// Stage 1, step 5: the commands of the core are there and work in the window.
#[gpui_kit::test]
fn app_registers_the_commands_of_the_core(cx: &mut TestAppContext) {
    let Started { app, .. } = start_app(env!("CARGO_MANIFEST_DIR"), cx);
    for command in [SELECT_THEME, FIND_ACTION, OPEN_FILE, QUIT] {
        assert!(app.registry.find::<Command>(command).is_some(), "{command}");
    }

    let args = vec![Argument::new("path", "src/main.rs")];
    app.runner.execute(OPEN_FILE.into(), args).unwrap();
    cx.run_until_parked();
    cx.update_window(app.window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(EDITOR_TAB_ID).label(), Some("main.rs"));
    })
    .unwrap();
    assert_eq!(app.registry.stats("editor").unwrap().errors, 0);
}

/// Stage 1, step 5: a plugin that comes later gets its panel, and the keys work in it.
#[gpui_kit::test]
fn app_shows_the_tool_windows_of_plugins(cx: &mut TestAppContext) {
    let Started { app, .. } = start_app("/work/app", cx);
    let plugin = Arc::new(sample::Sample::default());
    plugin.set(
        sample::LIST,
        sample::TOP,
        sample::Answer::content(&["a", "b"]),
    );
    let contributions = vec![sample::list().into()];
    let registered = sample::plugin(plugin.clone(), contributions);
    app.registry
        .register(registered, TrustLevel::BuiltIn)
        .unwrap();
    cx.run_until_parked();

    cx.update_window(app.window, |_, window, cx| {
        window.render_frame(cx);
        let main_window = app.main_window.read(cx);
        let panel = main_window.tool_window(sample::LIST, cx).unwrap();
        let focus = panel.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        window.press("down", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(plugin.take_log(), ["list", "selected a"]);
}
