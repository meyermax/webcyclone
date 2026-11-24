//! The shell with a sample plugin: tool windows of the three kinds, a theme and an open file.
//!
//!   cargo run -p webcyclone-app --example shell
//!   cargo run -p webcyclone-app --example shell --release -- --bench
//!
//! With `--bench` it measures how long a level of 100 thousand nodes takes from the answer of the plugin
//! to the frame, prints the numbers and quits.

mod bench;
mod sample;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui_kit::{App, Keystroke, QuitMode, Result, TaskExt as _, application, assets::Assets};
use webcyclone_core::{Calls, Registry, TrustLevel, api::commands::Argument};
use webcyclone_editor::{EditorTabs, OPEN_FILE};
use webcyclone_ui::{
    GpuiRuntime, MainWindowServices, MemoryThemeSetting, SELECT_THEME, follow_theme,
    open_main_window,
};

const KEY_PAUSE: Duration = Duration::from_millis(200);

fn main() {
    let is_bench = std::env::args().any(|arg| arg == "--bench");
    application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            start(is_bench, cx).expect("the shell starts");
            cx.activate(true);
        });
}

fn start(is_bench: bool, cx: &mut App) -> Result<()> {
    gpui_kit::init(cx);
    webcyclone_ui::init(cx);

    let project = repository();
    let registry = Registry::new();
    let runtime = Arc::new(GpuiRuntime::new(cx.background_executor().clone()));
    let calls = Calls::new(registry.clone(), runtime);
    let (service, requests) = webcyclone_ui::tool_windows(registry.clone());
    let theme = Arc::new(MemoryThemeSetting::new(calls.clone()));
    let (ui, theme_changes) = webcyclone_ui::plugin(registry.clone(), theme.clone());
    registry.register(ui, TrustLevel::BuiltIn)?;
    let (editor, tabs) = webcyclone_editor::plugin(project.clone());
    registry.register(editor, TrustLevel::BuiltIn)?;
    let sample = Arc::new(sample::Sample::new(Arc::new(calls.clone())));
    registry.register(sample::plugin(sample.clone()), TrustLevel::ThirdParty)?;

    follow_theme(registry.clone(), theme, theme_changes, cx);
    let services = MainWindowServices {
        registry,
        calls: calls.clone(),
        tool_windows: requests,
    };
    if is_bench {
        return bench::run(project, services, service, sample, cx);
    }
    let (window, main_window) = open_main_window(project, services, cx)?;
    window.update(cx, |_, window, cx| {
        EditorTabs::serve(tabs, &main_window, window, cx);
    })?;

    cx.spawn(async move |cx| {
        for (command, name, value) in [
            (SELECT_THEME, "theme", sample::THEME),
            (OPEN_FILE, "path", "crates/app/src/main.rs"),
            (OPEN_FILE, "path", "crates/app/examples/shell/sample.ts"),
        ] {
            let call = calls.run_command(command, vec![Argument::new(name, value)]);
            if let Err(error) = async { call?.await }.await {
                eprintln!("{command}: {error}");
            }
        }
        // The same as a user with the keyboard: the focus in the tree, some levels expanded.
        service.toggle(sample::FILES.into())?;
        for key in [
            "down", "right", "down", "right", "down", "right", "down", "right",
        ] {
            cx.background_executor().timer(KEY_PAUSE).await;
            let key = Keystroke::parse(key)?;
            window.update(cx, |_, window, cx| window.dispatch_keystroke(key, cx))?;
        }
        Ok(()) as Result<()>
    })
    .detach_and_log_err(cx);
    Ok(())
}

fn repository() -> PathBuf {
    let app = Path::new(env!("CARGO_MANIFEST_DIR"));
    app.ancestors()
        .nth(2)
        .expect("crates/app is in it")
        .to_owned()
}
