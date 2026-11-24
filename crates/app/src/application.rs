//! Application startup and shutdown.

use std::rc::Rc;

use gpui_kit::{
    AnyWindowHandle, App, Entity, KeyBinding, QuitMode, Result, actions, application,
    assets::Assets,
};
use rust_i18n::t;
use webcyclone_ui::{MainWindow, open_main_window};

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

/// Sets the application up and opens the main window.
///
/// `quit` is called on Cmd+Q and when the last window closes: [`run`] passes [`App::quit`], tests
/// observe the call, because the test platform ignores `App::quit`.
pub fn start(
    options: Options,
    quit: impl Fn(&App) + 'static,
    cx: &mut App,
) -> Result<(AnyWindowHandle, Entity<MainWindow>)> {
    gpui_kit::init(cx);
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

    open_main_window(options.project, cx)
}
