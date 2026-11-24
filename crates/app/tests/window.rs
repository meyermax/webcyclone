//! Headless UI tests of the application startup and shutdown.

#[path = "shell/sample.rs"]
#[allow(dead_code)]
mod sample;

use std::{cell::Cell, path::Path, path::PathBuf, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, Focusable as _, TestAppContext, px, size,
    test::TestWindowExt as _,
};
use webcyclone_app::{cli::Options, start};
use webcyclone_core::{
    Calls, Registry, TrustLevel,
    api::commands::{Argument, Command},
};
use webcyclone_editor::{EDITOR_TAB_ID, OPEN_FILE};
use webcyclone_ui::{
    GpuiRuntime, MAIN_WINDOW_ID, MainWindow, MainWindowServices, SELECT_THEME, open_main_window,
    tool_windows,
};

struct Started {
    window: AnyWindowHandle,
    root: Entity<MainWindow>,
    /// How many times the application was asked to quit.
    quits: Rc<Cell<usize>>,
}

fn start_app(project: &str, cx: &mut TestAppContext) -> Started {
    let options = Options {
        project: PathBuf::from(project),
    };
    let quits = Rc::new(Cell::new(0));
    let (window, root) = cx
        .update(|cx| {
            let quits = quits.clone();
            start(options, move |_| quits.set(quits.get() + 1), cx)
        })
        .expect("the application starts");
    Started {
        window,
        root,
        quits,
    }
}

/// What a window without plugins works with.
fn services(cx: &App) -> MainWindowServices {
    let registry = Registry::new();
    let runtime = Arc::new(GpuiRuntime::new(cx.background_executor().clone()));
    let (_, requests) = tool_windows(registry.clone());
    MainWindowServices {
        calls: Calls::new(registry.clone(), runtime),
        registry,
        tool_windows: requests,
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
    let app = start_app("/work/app", cx);

    assert_eq!(cx.windows(), [app.window]);
    cx.update_window(app.window, |_, window, cx| {
        window.render_frame(cx);
        let root = window.find(MAIN_WINDOW_ID);
        assert!(root.visible());
        assert_eq!(root.bounds().size, window.viewport_size());
        assert_eq!(window.viewport_size(), size(px(1440.), px(900.)));
        assert_eq!(app.root.read(cx).project(), Path::new("/work/app"));
    })
    .unwrap();
    assert_eq!(app.quits.get(), 0);
}

/// QA-4: the name comes from the string resources.
#[gpui_kit::test]
fn app_tells_the_system_its_identifier_and_name(cx: &mut TestAppContext) {
    start_app(".", cx);

    let (id, name) = cx.app_identity().expect("the identity is set");
    assert_eq!(id, "dev.webcyclone.app");
    assert_eq!(name, "WebCyclone");
}

#[gpui_kit::test]
fn app_quits_on_cmd_q(cx: &mut TestAppContext) {
    let app = start_app(".", cx);

    cx.update_window(app.window, |_, window, cx| window.press("q", cx))
        .unwrap();
    assert_eq!(app.quits.get(), 0, "a plain Q does nothing");

    cx.update_window(app.window, |_, window, cx| window.press("cmd-q", cx))
        .unwrap();
    assert_eq!(app.quits.get(), 1);
}

#[gpui_kit::test]
fn app_quits_when_the_last_window_closes_and_not_earlier(cx: &mut TestAppContext) {
    let app = start_app(".", cx);
    let (second, _) = cx
        .update(|cx| open_main_window(PathBuf::from("/work/other"), services(cx), cx))
        .expect("the second window opens");

    close(app.window, cx);
    assert_eq!(app.quits.get(), 0, "one window is still open");

    close(second, cx);
    assert_eq!(app.quits.get(), 1);
}

/// Stage 1, step 5: the commands of the core are there and work in the window.
#[gpui_kit::test]
fn app_registers_the_commands_of_the_interface_and_the_editor(cx: &mut TestAppContext) {
    let app = start_app(env!("CARGO_MANIFEST_DIR"), cx);
    let calls = cx.update(|cx| app.root.read(cx).calls().clone());
    for command in [SELECT_THEME, OPEN_FILE] {
        assert!(
            calls.registry().find::<Command>(command).is_some(),
            "{command}"
        );
    }

    let args = vec![Argument::new("path", "src/main.rs")];
    calls.run_command(OPEN_FILE, args).unwrap().detach();
    cx.run_until_parked();
    cx.update_window(app.window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(EDITOR_TAB_ID).label(), Some("main.rs"));
    })
    .unwrap();
    assert_eq!(calls.registry().stats("editor").unwrap().errors, 0);
}

/// Stage 1, step 5: a plugin that comes later gets its panel, and the keys work in it.
#[gpui_kit::test]
fn app_shows_the_tool_windows_of_plugins(cx: &mut TestAppContext) {
    let app = start_app("/work/app", cx);
    let calls = cx.update(|cx| app.root.read(cx).calls().clone());
    let plugin = Arc::new(sample::Sample::default());
    plugin.set(
        sample::LIST,
        sample::TOP,
        sample::Answer::content(&["a", "b"]),
    );
    let contributions = vec![sample::list().into()];
    let registered = sample::plugin(plugin.clone(), contributions);
    calls
        .registry()
        .register(registered, TrustLevel::BuiltIn)
        .unwrap();
    cx.run_until_parked();

    cx.update_window(app.window, |_, window, cx| {
        window.render_frame(cx);
        let panel = app.root.read(cx).tool_window(sample::LIST, cx).unwrap();
        let focus = panel.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        window.press("down", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(plugin.take_log(), ["list", "selected a"]);
}
