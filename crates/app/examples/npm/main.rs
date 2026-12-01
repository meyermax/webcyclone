//! The window of scripts of package.json in a real window of the application (step 10 of stage 3,
//! docs/decisions/0060): the picture of the window with a script that runs in a tab of the terminal.
//!
//!   cargo run -p webcyclone-app --example npm -- <work> <file.png>
//!
//! `<work>` is an empty directory: the project, the configuration (its `settings.toml` chooses the theme of the
//! picture) and the home of the shells go there. The application starts as the tests start it (`start`), not as
//! `webcyclone` does: it does not make itself the active application, so the window does not take the focus of
//! the user. The frame is the one of the renderer (`Window::render_to_image`): a window that is not active gets
//! no frames of the screen.
//!
//! The shell is the one of the user (`SHELL`) with the home and `ZDOTDIR` of `<work>`, whose `.zshrc` puts the
//! directory of a `pnpm` of the example into `PATH`: no real package manager, no network.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::Duration,
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, AsyncApp, Focusable as _, base::actions::SelectDown,
};
use webcyclone_app::{Application, RegisteredViews, Startup, register_builtin_views, start};
use webcyclone_builtin_npm::{RUN, TOGGLE, WINDOW};
use webcyclone_core::{
    Paths, Registry,
    api::{
        BoxFuture, Host,
        commands::{Argument, Commands as _},
        errors::ApiError,
        processes::{
            EnvironmentVariable, ForegroundGroup, ProcessCommand, ProcessOutput, Processes,
            TerminalSize,
        },
    },
};

/// The home of the shells, set before the application starts.
static HOME: OnceLock<PathBuf> = OnceLock::new();

const PNPM: &str = "#!/bin/sh
printf '\\033[2m$ vite --port 5173\\033[0m\\n\\n'
printf '  \\033[1;32mVITE\\033[0m v6.0.0  ready in \\033[1m312\\033[0m ms\\n\\n'
printf '  \\033[32m➜\\033[0m  \\033[1mLocal\\033[0m:   \\033[36mhttp://localhost:5173/\\033[0m\\n'
printf '  \\033[2m➜  press h + enter to show help\\033[0m\\n'
exec sleep 600
";

const FILES: &[(&str, &str)] = &[
    (
        "package.json",
        r#"{"name": "shop", "private": true, "workspaces": ["packages/*"], "scripts": {"build": "tsc -b", "test": "vitest run"}}"#,
    ),
    ("pnpm-lock.yaml", "lockfileVersion: '9.0'\n"),
    (
        "packages/web/package.json",
        r#"{"name": "@shop/web", "scripts": {"dev": "vite --port 5173", "build": "vite build", "preview": "vite preview"}}"#,
    ),
    (
        "packages/api/package.json",
        "{\n  \"name\": \"@shop/api\",\n  \"scripts\": {\"start\": \"node .\"},\n}\n",
    ),
    (
        "packages/ui/package.json",
        r#"{"name": "@shop/ui", "version": "1.0.0"}"#,
    ),
    ("src/main.ts", "export const shop = 'open';\n"),
];

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: npm <work> <file.png>";
    let work = PathBuf::from(args.next().expect(usage));
    let picture = PathBuf::from(args.next().expect(usage));
    let project = work.join("project");
    let config = work.join("config");
    let home = work.join("home");
    for directory in [&project, &config, &home, &home.join("bin")] {
        std::fs::create_dir_all(directory).expect("the directories of the work");
    }
    for (path, text) in FILES {
        let path = project.join(path);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
        std::fs::write(path, text).expect("a file of the project");
    }
    let pnpm = home.join("bin/pnpm");
    std::fs::write(&pnpm, PNPM).expect("pnpm");
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&pnpm, std::fs::Permissions::from_mode(0o755)).expect("pnpm");
    let zshrc = format!(
        "export PATH=\"{}:$PATH\"\nPROMPT='%1~ %# '\nunset HISTFILE\n",
        home.join("bin").display()
    );
    std::fs::write(home.join(".zshrc"), zshrc).expect(".zshrc");
    let _ = HOME.set(home);
    let startup = Startup {
        paths: Ok(Paths::new(&config)),
        register_plugins_with_views: with_isolated_shells,
        watch_the_disk: false,
        ..Startup::new(project.clone())
    };
    webcyclone_app::gpui_application().run(move |cx| {
        let app = start(startup, |_| {}, cx).expect("the application starts");
        cx.spawn(async move |cx| {
            take_picture(&app, &picture, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The real processes, with the home of the example for the shells.
struct Isolated {
    real: Arc<dyn Processes>,
}

impl Processes for Isolated {
    fn start(
        &self,
        process: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        let home = HOME.get().expect("set at the start").display().to_string();
        let mut command = command;
        command.environment.extend([
            EnvironmentVariable::set("HOME", &home),
            EnvironmentVariable::set("ZDOTDIR", &home),
        ]);
        self.real.start(process, command)
    }

    fn write(&self, process: u32, data: Vec<u8>) -> Result<(), ApiError> {
        self.real.write(process, data)
    }

    fn close_input(&self, process: u32) -> Result<(), ApiError> {
        self.real.close_input(process)
    }

    fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        self.real.read(process)
    }

    fn kill(&self, process: u32) -> Result<(), ApiError> {
        self.real.kill(process)
    }

    fn finish_before_leaving(
        &self,
        process: u32,
        doing: webcyclone_core::api::texts::Message,
    ) -> Result<(), ApiError> {
        self.real.finish_before_leaving(process, doing)
    }

    fn resize(&self, process: u32, size: TerminalSize) -> Result<(), ApiError> {
        self.real.resize(process, size)
    }

    fn foreground(&self, process: u32) -> Result<Option<ForegroundGroup>, ApiError> {
        self.real.foreground(process)
    }
}

fn with_isolated_shells(registry: &Registry, host: &Host) -> RegisteredViews {
    let host = Host {
        processes: Arc::new(Isolated {
            real: host.processes.clone(),
        }),
        ..host.clone()
    };
    register_builtin_views(registry, &host)
}

async fn pause(cx: &mut AsyncApp, milliseconds: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(milliseconds))
        .await;
}

fn execute(app: &Application, command: &str, args: Vec<Argument>) {
    let _ = app.runner.execute(command.into(), args);
}

fn front(app: &Application) -> AnyWindowHandle {
    app.window
}

/// Draws a frame now: the window gets none of the screen.
fn draw(app: &Application, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(front(app), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    });
}

async fn take_picture(app: &Application, file: &Path, cx: &mut AsyncApp) {
    app.trust.set(true);
    execute(
        app,
        "editor.open-file",
        vec![Argument::new("path", "src/main.ts")],
    );
    pause(cx, 800).await;
    execute(app, TOGGLE, Vec::new());
    pause(cx, 800).await;
    draw(app, cx);
    // The script `dev` selected, as the user selects it, and run.
    let wanted = "packages/web/package.json::dev";
    for _ in 0..12 {
        let selected = cx.update(|cx| {
            let panel = app.main_window.read(cx).tool_window(WINDOW, cx)?.clone();
            let selected = panel.read(cx).selected_element();
            if selected.as_deref() != Some(wanted) {
                let _ = cx.update_window(front(app), |_, window, cx| {
                    window.focus(&panel.read(cx).focus_handle(cx), cx);
                    window.dispatch_action(Box::new(SelectDown), cx);
                });
            }
            selected
        });
        draw(app, cx);
        pause(cx, 100).await;
        if selected.as_deref() == Some(wanted) {
            break;
        }
    }
    execute(app, RUN, vec![Argument::new("element", wanted)]);
    pause(cx, 3000).await;
    draw(app, cx);
    // The focus back in the window of scripts, as after a click of its button.
    let _ = cx.update(|cx| {
        let panel = app.main_window.read(cx).tool_window(WINDOW, cx).cloned();
        cx.update_window(front(app), |_, window, cx| {
            if let Some(panel) = panel {
                window.focus(&panel.read(cx).focus_handle(cx), cx);
            }
        })
    });
    pause(cx, 500).await;
    draw(app, cx);
    let _ = std::fs::remove_file(file);
    let frame =
        cx.update(|cx| cx.update_window(front(app), |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}
