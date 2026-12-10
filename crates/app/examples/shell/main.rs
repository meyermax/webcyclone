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
use webcyclone_core::{
    Calls, KeymapStore, LocalProject, NotificationStore, Registry, SettingsFiles, SettingsStore,
    StatusItems, TrustLevel, api::commands::Argument, current_platform,
};
use webcyclone_editor::{EditorTabs, OPEN_FILE};
use webcyclone_ui::{
    GpuiRuntime, MainWindowServices, SELECT_THEME,
    commands::{self, CommandRunner},
    follow_theme, main_window_options, open_main_window,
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
    let calls = Calls::new(registry.clone(), runtime.clone());
    // The theme is kept in a file nobody needs after the run.
    let files = SettingsFiles {
        user: Some(std::env::temp_dir().join("webcyclone-shell-example.toml")),
        project: None,
    };
    let settings = SettingsStore::new(calls.clone(), runtime.clone(), files);
    let (messages, message_requests) = webcyclone_ui::messages();
    let runner = CommandRunner::new(calls.clone(), runtime.clone(), messages.clone());
    let (service, requests) = webcyclone_ui::tool_windows(registry.clone());
    let (ui, main_thread) = webcyclone_ui::plugin(registry.clone(), settings.clone());
    registry.register(ui, TrustLevel::BuiltIn)?;
    let files = Arc::new(LocalProject::new(&project, runtime.clone())?);
    let editor = webcyclone_editor::plugin(
        files,
        calls.clone(),
        runtime.clone(),
        settings.clone(),
        messages,
    );
    registry.register(editor.plugin, TrustLevel::BuiltIn)?;
    let sample = Arc::new(sample::Sample::new(Arc::new(runner.clone())));
    // A third-party plugin has an author in its id since 0.4 (`acme.sample`); the sample is linked in.
    registry.register(sample::plugin(sample.clone()), TrustLevel::BuiltIn)?;

    let keymap = KeymapStore::new(registry.clone(), runtime.clone(), current_platform(), None);
    commands::init(runner.clone(), keymap.clone(), cx);
    let set_appearance = |appearance, cx: &App| cx.set_window_appearance(Some(appearance));
    follow_theme(registry.clone(), settings, set_appearance, cx);
    let services = MainWindowServices {
        status_items: StatusItems::new(registry.clone()),
        notifications: NotificationStore::new(registry.clone()),
        operations: webcyclone_core::Operations::new(runtime.clone()).of_project(&project),
        registry,
        calls: calls.clone(),
        tool_windows: requests,
        runner,
        keymap,
        main_thread,
        messages: message_requests,
    };
    if is_bench {
        return bench::run(project, services, service, sample, cx);
    }
    let (window, main_window) = open_main_window(project, services, main_window_options(cx), cx)?;
    window.update(cx, |_, window, cx| {
        EditorTabs::serve(editor.window, None, &main_window, window, cx);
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
