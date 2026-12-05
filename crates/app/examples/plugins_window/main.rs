//! The window Plugins in the real window, for the report (PL-18, PL-19, docs/decisions/0081): a plugin that runs
//! and wrote lines with `console`, one whose code has an error, one that waits for a person to answer about its
//! permissions, a frozen one, a sleeping one, one that a person turned off, the built-in ones; and a run with
//! `--safe-mode`. The application starts as `webcyclone_app::start` puts a project together, without activating
//! itself: the window does not take the focus, and the pictures are frames of the renderer of GPUI, drawn on
//! purpose (`Window::render_to_image`).
//!
//!   cargo run -p webcyclone-app --example plugins_window -- <light|dark> <normal|safe-mode> <config> <project> <pictures>
//!
//! Pictures: `<pictures>/step-11-plugins-{running,error,waits,frozen}-<theme>.png`, or with `safe-mode`
//! `step-11-plugins-safe-mode-<theme>.png`. The process quits by itself.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, component::WindowExt as _};
use webcyclone_app::{Application, Startup, start};
use webcyclone_builtin_plugins::{Action, TOGGLE};
use webcyclone_core::{
    Paths,
    api::{
        commands::{Argument, Commands as _},
        notifications::Notifications as _,
    },
};
use webcyclone_plugin_host::lifecycle::PluginState;

const FILE: &str = "notes.md";

/// A global plugin of TypeScript with the command `<id>.go`.
fn write_plugin(plugins: &Path, id: &str, name: &str, extra: &str, main: &str) {
    let folder = plugins.join(id);
    std::fs::create_dir_all(folder.join("src")).expect("the folder");
    std::fs::create_dir_all(folder.join("strings")).expect("the strings");
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"1.4.0\"\napi-version = \"0.4.0\"\nimplementation = \"ts\"\n\
         {extra}\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n"
    );
    std::fs::write(folder.join("plugin.toml"), manifest).expect("plugin.toml");
    std::fs::write(
        folder.join("strings/en.toml"),
        format!("name = \"{name}\"\ngo = \"{name}: Go\"\n"),
    )
    .expect("the strings");
    std::fs::write(folder.join("src/main.ts"), main).expect("the source");
}

const WRITING: &str = "import type { Plugin } from \"webcyclone:plugin\";\nlet count = 0;\n\
                       export default { commandHandler: { run(): void {\n  count += 1;\n  \
                       console.log(`synced ${count} notes`);\n  if (count === 2) console.warn(\"one note is too long\");\n\
                       } } } satisfies Plugin;\n";

const BROKEN: &str = "import type { Plugin } from \"webcyclone:plugin\";\n\
                      const settings: Record<string, string> = {};\n\
                      if (!settings.server) throw new Error(\"no server in the settings\");\n\
                      export default { commandHandler: { run(): void {} } } satisfies Plugin;\n";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage =
        "usage: plugins_window <light|dark> <normal|safe-mode> <config> <project> <pictures>";
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    let (theme, mode, config, project, out) = (
        arg(0),
        arg(1),
        PathBuf::from(arg(2)),
        PathBuf::from(arg(3)),
        PathBuf::from(arg(4)),
    );
    let safe_mode = mode == "safe-mode";
    std::fs::create_dir_all(&project).expect("the project");
    std::fs::create_dir_all(&config).expect("the configuration");
    std::fs::create_dir_all(&out).expect("the pictures");
    std::fs::write(project.join(FILE), "# Notes\n").expect("a file");
    let paths = Paths::new(&config);
    let settings = format!("[ui]\ntheme = \"themes.{theme}\"\n[editor]\nautosave = false\n");
    std::fs::write(paths.settings(), settings).expect("the settings");
    let plugins = paths.plugins();
    write_plugin(&plugins, "acme.notes", "Notes Sync", "", WRITING);
    write_plugin(&plugins, "acme.broken", "Broken Settings", "", BROKEN);
    write_plugin(
        &plugins,
        "acme.lint",
        "Style Check",
        "[permissions]\nfiles = { read = [\"project\"] }\nprocesses = [\"eslint\"]\n",
        WRITING,
    );
    write_plugin(&plugins, "acme.icy", "Frozen Snippets", "", WRITING);
    write_plugin(&plugins, "acme.sleepy", "Word Count", "", WRITING);
    write_plugin(&plugins, "acme.off", "Old Theme Tools", "", WRITING);
    // A person turned one off before (docs/decisions/0081).
    let answers = "format = 1\n\n[[plugin]]\nid = \"acme.off\"\nplace = \"global\"\ngranted = []\ndisabled = true\n";
    std::fs::create_dir_all(paths.data_dir()).expect("the data directory");
    std::fs::write(paths.plugin_permissions(), answers).expect("the answers");
    webcyclone_app::gpui_application().run(move |cx| {
        let mut startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        startup.plugins.safe_mode = safe_mode;
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            pause(cx, 1500).await;
            match safe_mode {
                true => safe(&app, &theme, &out, cx).await,
                false => pictures(&app, &theme, &out, cx).await,
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

fn run(app: &Application, command: &str, plugin: Option<&str>) {
    let arguments = plugin
        .map(|id| vec![Argument::new("plugin", id)])
        .unwrap_or_default();
    app.runner
        .execute(command.into(), arguments)
        .unwrap_or_else(|error| panic!("{command}: {error}"));
}

/// Waits until the plugins of the project are so, at most a minute: the first run compiles the engine.
async fn until(
    app: &Application,
    what: &str,
    cx: &mut AsyncApp,
    done: impl Fn(&Application) -> bool,
) {
    let began = Instant::now();
    while !done(app) {
        if began.elapsed() > Duration::from_secs(60) {
            panic!("not in a minute: {what}: {:?}", app.plugins.statuses());
        }
        pause(cx, 100).await;
        draw(app.window, cx);
    }
}

fn state(app: &Application, id: &str) -> Option<PluginState> {
    let statuses = app.plugins.statuses().into_iter();
    statuses
        .filter(|status| status.id == id)
        .map(|status| status.state)
        .next_back()
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    let window = app.window;
    until(app, "registered", cx, |app| {
        state(app, "acme.icy") == Some(PluginState::Registered)
    })
    .await;
    // The first frame lets their code run (PL-3); a window without the focus gets no frames of the screen.
    app.plugins.first_frame();
    for _ in 0..3 {
        run(app, "acme.notes.go", None);
    }
    run(app, "acme.broken.go", None);
    run(app, Action::Freeze.command(), Some("acme.icy"));
    until(app, "the code ran", cx, |app| {
        matches!(state(app, "acme.broken"), Some(PluginState::Failed(_)))
            && app
                .plugins
                .statuses()
                .iter()
                .any(|status| status.id == "acme.icy" && status.frozen)
            && app
                .plugins
                .console("acme.notes", 10)
                .is_some_and(|lines| lines.len() >= 3)
    })
    .await;
    run(app, "acme.icy.go", None);
    run(app, TOGGLE, None);
    for (plugin, name) in [
        ("acme.notes", "running"),
        ("acme.broken", "error"),
        ("acme.lint", "waits"),
        ("acme.icy", "frozen"),
    ] {
        run(app, Action::ShowLog.command(), Some(plugin));
        without_cards(app, cx);
        picture(
            &out.join(format!("step-11-plugins-{name}-{theme}.png")),
            window,
            cx,
        )
        .await;
    }
}

async fn safe(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    let window = app.window;
    until(app, "listed", cx, |app| app.plugins.statuses().len() == 6).await;
    app.plugins.first_frame();
    run(app, TOGGLE, None);
    run(app, webcyclone_builtin_plugins::TOGGLE_DETAILS, None);
    run(app, Action::ShowLog.command(), Some("acme.notes"));
    without_cards(app, cx);
    picture(
        &out.join(format!("step-11-plugins-safe-mode-{theme}.png")),
        window,
        cx,
    )
    .await;
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

fn draw(window: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    });
}

/// The cards of the notifications and messages go: they would hide the numbers of the table.
fn without_cards(app: &Application, cx: &mut AsyncApp) {
    let notifications = &app.services.notifications;
    for shown in notifications.shown("en") {
        let _ = notifications.hide(shown.id);
    }
    let _ = cx
        .update(|cx| cx.update_window(app.window, |_, window, cx| window.clear_notifications(cx)));
}

/// The frame of the renderer after the rows came.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    for _ in 0..8 {
        pause(cx, 200).await;
        draw(window, cx);
    }
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}
