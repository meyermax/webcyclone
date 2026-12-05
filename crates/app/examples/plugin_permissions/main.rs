//! The notification and the question about the permissions of third-party plugins in the real window, for the
//! report (PL-15, docs/decisions/0078): a plugin installed for the first time that asks for dangerous things, and
//! one that asks for more than a person allowed it before, the new lines marked. The application starts as
//! `webcyclone_app::start` puts a project together, without activating itself: the window does not take the focus,
//! and the pictures are frames of the renderer of GPUI, drawn on purpose (`Window::render_to_image`). No code of a
//! plugin runs: the plugins wait for the answers.
//!
//!   cargo run -p webcyclone-app --example plugin_permissions -- <light|dark> <config> <project> <pictures>
//!
//! Pictures: `<pictures>/step-5-permissions-{notification,first,more}-<theme>.png`. The process quits by itself.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, Keystroke};
use webcyclone_app::{Application, PLUGIN_ARGUMENT, PLUGIN_PERMISSIONS, Startup, start};
use webcyclone_core::{
    Paths,
    api::commands::{Argument, Commands as _},
};

const FILE: &str = "notes.md";

/// A global plugin of TypeScript that asks for `permissions`.
fn write_plugin(plugins: &Path, id: &str, name: &str, permissions: &str) {
    let folder = plugins.join(id);
    std::fs::create_dir_all(folder.join("src")).expect("the folder");
    std::fs::create_dir_all(folder.join("strings")).expect("the strings");
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"2.1.0\"\napi-version = \"0.4.0\"\nimplementation = \"ts\"\n\n\
         [[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n\n[permissions]\n{permissions}"
    );
    std::fs::write(folder.join("plugin.toml"), manifest).expect("plugin.toml");
    std::fs::write(
        folder.join("strings/en.toml"),
        format!("name = \"{name}\"\ngo = \"Go\"\n"),
    )
    .expect("the strings");
    std::fs::write(
        folder.join("src/main.ts"),
        "import type { Plugin } from \"webcyclone:plugin\";\n\
         export default { commandHandler: { run(): void {} } } satisfies Plugin;\n",
    )
    .expect("the source");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: plugin_permissions <light|dark> <config> <project> <pictures>";
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    let (theme, config, project, out) = (
        arg(0),
        PathBuf::from(arg(1)),
        PathBuf::from(arg(2)),
        PathBuf::from(arg(3)),
    );
    std::fs::create_dir_all(&project).expect("the project");
    std::fs::create_dir_all(&config).expect("the configuration");
    std::fs::create_dir_all(&out).expect("the pictures");
    std::fs::write(project.join(FILE), "# Notes\n").expect("a file");
    let paths = Paths::new(&config);
    let settings = format!("[ui]\ntheme = \"themes.{theme}\"\n[editor]\nautosave = false\n");
    std::fs::write(paths.settings(), settings).expect("the settings");
    let plugins = paths.plugins();
    write_plugin(
        &plugins,
        "acme.notes",
        "Notes Sync",
        "files = { read = [\"project\", { path = \"~/notes\" }], write = [{ path = \"~/notes\" }] }\n\
         network = [\"notes.example.com\"]\nprocesses = [\"git\", \"node\"]\nclipboard = [\"read\", \"write\"]\n\
         secrets = true\ncommands = [\"git.push\"]\n",
    );
    write_plugin(
        &plugins,
        "acme.lint",
        "Style Check",
        "files = { read = [\"project\"] }\nprocesses = [\"eslint\"]\nnetwork = [\"*.eslint.org\"]\n\
         clipboard = [\"write\"]\n",
    );
    // What a person allowed the second one before: it asks for more now.
    let answers = "format = 1\n\n[[plugin]]\nid = \"acme.lint\"\nplace = \"global\"\n\
                   granted = [\"files.read:project\", \"processes:eslint\"]\n";
    std::fs::create_dir_all(paths.data_dir()).expect("the data directory");
    std::fs::write(paths.plugin_permissions(), answers).expect("the answers");
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            pause(cx, 1500).await;
            pictures(&app, &theme, &out, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    let window = app.window;
    picture(
        &out.join(format!("step-5-permissions-notification-{theme}.png")),
        window,
        cx,
    )
    .await;
    for (plugin, name) in [("acme.notes", "first"), ("acme.lint", "more")] {
        app.runner
            .execute(
                PLUGIN_PERMISSIONS.into(),
                vec![Argument::new(PLUGIN_ARGUMENT, plugin)],
            )
            .expect("asked");
        picture(
            &out.join(format!("step-5-permissions-{name}-{theme}.png")),
            window,
            cx,
        )
        .await;
        press(window, "escape", cx).await;
    }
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

async fn press(window: AnyWindowHandle, key: &str, cx: &mut AsyncApp) {
    draw(window, cx);
    let _ = cx.update(|cx| {
        let key = Keystroke::parse_with_os(key, cx.platform_info().os).expect("a key");
        cx.update_window(window, |_, window, cx| {
            window.dispatch_keystroke(key, cx);
        })
    });
    pause(cx, 400).await;
    draw(window, cx);
}

/// The frame of the renderer after the dialogs of gpui-kit have faded in.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    for _ in 0..6 {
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
