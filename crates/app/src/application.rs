//! Application startup and shutdown.

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    AnyWindowHandle, App, Entity, KeyBinding, QuitMode, Result, actions, application,
    assets::Assets,
};
use rust_i18n::t;
use webcyclone_core::{Calls, Registry, TrustLevel};
use webcyclone_editor::EditorTabs;
use webcyclone_ui::{
    GpuiRuntime, MainWindow, MainWindowServices, MemoryThemeSetting, follow_theme, open_main_window,
};

use crate::cli::Options;

actions!(webcyclone, [Quit]);

/// Runs the application until it quits.
pub fn run(options: Options) {
    application()
        .with_assets(Assets)
        // The rule "closing the last window quits" lives in `start`, the same on every platform.
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            if let Err(error) = start(options, App::quit, cx) {
                let reason = t!("application.window_failed", reason = format!("{error:#}"));
                eprintln!("{}", t!("cli.error", reason = reason));
                std::process::exit(1);
            }
            cx.activate(true);
        });
}

/// Sets the application up with the plugins of the core and opens the main window.
///
/// `quit` is called on Cmd+Q and when the last window closes: [`run`] passes [`App::quit`], tests
/// observe the call, because the test platform ignores `App::quit`.
pub fn start(
    options: Options,
    quit: impl Fn(&App) + 'static,
    cx: &mut App,
) -> Result<(AnyWindowHandle, Entity<MainWindow>)> {
    gpui_kit::init(cx);
    webcyclone_ui::init(cx);
    cx.set_app_identity(webcyclone_core::APP_ID, &t!("application.name"));

    let quit = Rc::new(quit);
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
    cx.on_action({
        let quit = quit.clone();
        move |_: &Quit, cx| quit(cx)
    });
    cx.on_window_closed(move |cx, _| {
        if cx.windows().is_empty() {
            quit(cx);
        }
    })
    .detach();

    let registry = Registry::new();
    let runtime = Arc::new(GpuiRuntime::new(cx.background_executor().clone()));
    let calls = Calls::new(registry.clone(), runtime);
    // The service is for the plugins that step 7 registers here.
    let (_tool_windows, tool_windows) = webcyclone_ui::tool_windows(registry.clone());

    let theme = Arc::new(MemoryThemeSetting::new(calls.clone()));
    let (ui, theme_changes) = webcyclone_ui::plugin(registry.clone(), theme.clone());
    registry.register(ui, TrustLevel::BuiltIn)?;
    let (editor, tabs) = webcyclone_editor::plugin(options.project.clone());
    registry.register(editor, TrustLevel::BuiltIn)?;

    follow_theme(registry.clone(), theme, theme_changes, cx);
    let services = MainWindowServices {
        registry,
        calls,
        tool_windows,
    };
    let (window, main_window) = open_main_window(options.project, services, cx)?;
    window.update(cx, |_, window, cx| {
        EditorTabs::serve(tabs, &main_window, window, cx);
    })?;
    Ok((window, main_window))
}
