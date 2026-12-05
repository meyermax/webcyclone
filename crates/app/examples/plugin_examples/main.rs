//! The three examples of the SDK in a real window (QA-2, PL-21, docs/decisions/0082): the folders of
//! `plugins/examples` copied into the folder of the plugins of a configuration of the run, their scenarios with
//! events through GPUI, pictures and the time from an edit of a source to the new behaviour. The window does not take
//! the focus: its frames are drawn on purpose (`Window::draw`), the pictures are the frames of the renderer
//! (`render_to_image`). The plugins get what they ask for: a person's answer is the subject of the tests.
//!
//!   cargo run -p webcyclone-app --example plugin_examples -- pictures <light|dark> <work directory> <pictures>
//!   cargo run -p webcyclone-app --example plugin_examples -- reload <work directory> [edits] -NSAppSleepDisabled YES
//!
//! The work directory gets `config/` (the files of the user, `WEBCYCLONE_CONFIG_DIR` of a run) with the examples in
//! `config/plugins/` and `project/`.
//!
//! `pictures`: Ctrl+Alt+H runs Say Hello of `acme.hello` (`plugin-example-command-<theme>.png`); TODO from Find
//! Action shows the marks of `acme.todo` (`plugin-example-list-<theme>.png`); the file with `console.log` opens with
//! the warning and the icon of `acme.no-console`, Alt+Enter shows its quick fix (`plugin-example-fix-<theme>.png`).
//!
//! `reload`: the source of `acme.hello` is edited `edits` times (20 by default), back and forth between greeting
//! `Ada` and `ADA`; after each write the command runs every millisecond until its notification greets the new way.
//! From the write to that is the time of one edit: the watcher of the folder, its pause, the converter of TypeScript,
//! the engine. Run it with `-NSAppSleepDisabled YES` after the arguments, else the system puts an inactive process to
//! sleep (App Nap).

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, Focusable as _, Keystroke, Modifiers,
    PlatformInput, point, px,
};
use webcyclone_app::{Application, Startup, start};
use webcyclone_core::{
    Paths, Registry,
    api::{
        Host,
        commands::{Argument, Commands as _},
        errors::ApiError,
    },
};
use webcyclone_editor::{EditorTab, OPEN_FILE, assist_of};
use webcyclone_plugin_host::lifecycle::{GrantAsked, PluginState};

const HELLO: &str = "acme.hello";
const TODO: &str = "acme.todo";
const NO_CONSOLE: &str = "acme.no-console";
const FILE: &str = "src/checkout.ts";
/// What the list finds and the diagnostics example marks.
const SAMPLE: &str = r#"// TODO: take the currency from the settings
export function total(prices: number[]): number {
  const sum = prices.reduce((a, b) => a + b, 0);
  console.log("total", sum);
  return sum; // FIXME: round to cents
}
"#;
/// What `acme.hello` greets with in its `src/main.ts`, and the edit of it.
const WHOM: &str = "{ name: \"name\", value: name() },";
const LOUDER: &str = "{ name: \"name\", value: name().toUpperCase() },";

enum Task {
    Pictures { theme: String, out: PathBuf },
    Reload { edits: usize },
}

fn main() {
    let args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|arg| !arg.starts_with('-'))
        .collect();
    let usage =
        "usage: plugin_examples pictures <light|dark> <work> <pictures> | reload <work> [edits]";
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    let (task, work) = match arg(0).as_str() {
        "pictures" => (
            Task::Pictures {
                theme: arg(1),
                out: PathBuf::from(arg(3)),
            },
            PathBuf::from(arg(2)),
        ),
        "reload" => {
            let edits = args.get(2).map_or(20, |edits| edits.parse().expect(usage));
            (Task::Reload { edits }, PathBuf::from(arg(1)))
        }
        _ => panic!("{usage}"),
    };
    let (config, project) = (work.join("config"), work.join("project"));
    std::fs::create_dir_all(project.join("src")).expect("the project");
    std::fs::write(project.join(FILE), SAMPLE).expect("the file");
    let plugins = Paths::new(&config).plugins();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples");
    for id in [HELLO, TODO, NO_CONSOLE] {
        let _ = std::fs::remove_dir_all(plugins.join(id));
        copy_folder(&examples.join(id), &plugins.join(id));
    }
    let theme = match &task {
        Task::Pictures { theme, .. } => format!("[ui]\ntheme = \"themes.{theme}\"\n"),
        Task::Reload { .. } => String::new(),
    };
    let settings = format!("{theme}[editor]\nautosave = false\n\n[acme.hello]\nname = \"Ada\"\n");
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    webcyclone_app::gpui_application().run(move |cx| {
        let mut startup = Startup {
            paths: Ok(Paths::new(&config)),
            register_plugins: without_a_language_server,
            ..Startup::new(project.clone())
        };
        startup.plugins.decision = Some(Arc::new(GrantAsked));
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            ready(&app, cx).await;
            match task {
                Task::Pictures { theme, out } => pictures(&app, &theme, &out, cx).await,
                Task::Reload { edits } => reload(&app, &plugins.join(HELLO), edits, cx).await,
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The plugins of the build without the language server: the pictures show what the examples give.
fn without_a_language_server(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let problems = webcyclone_app::register_builtin_plugins(registry, host);
    let _ = registry.unregister("lsp");
    problems
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder of a plugin");
    for entry in std::fs::read_dir(from).expect("the folder of an example") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("its type").is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("a file of a plugin");
        }
    }
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

/// Waits until `done`, at most 30 s.
async fn until(what: &str, cx: &mut AsyncApp, mut done: impl FnMut(&mut AsyncApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(cx) {
        assert!(Instant::now() < deadline, "not {what} in time");
        pause(cx, 5).await;
    }
}

/// The examples are registered; the window of an inactive process may draw no frame, so the gate of the first
/// frame is opened here (PL-3).
async fn ready(app: &Application, cx: &mut AsyncApp) {
    let started = Instant::now();
    until("registered", cx, |_| {
        let statuses = app.plugins.statuses();
        statuses.len() == 3
            && statuses
                .iter()
                .all(|status| status.state == PluginState::Registered)
    })
    .await;
    println!("registered after {:.1} ms", millis(started.elapsed()));
    app.plugins.first_frame();
}

fn notifications(app: &Application) -> Vec<String> {
    let said = app.services.notifications.history("en").into_iter();
    said.map(|shown| shown.text).collect()
}

/// Presses keystrokes one after another: `ctrl-alt-h`, `cmd-shift-a`.
fn press(app: &Application, keys: &'static str, cx: &mut AsyncApp) {
    for key in keys.split(' ') {
        let keystroke = Keystroke::parse(key).expect("a key");
        let _ = cx.update(|cx| {
            cx.update_window(app.window, |_, window, cx| {
                window.dispatch_keystroke(keystroke.clone(), cx);
            })
        });
    }
}

fn type_text(app: &Application, text: &str, cx: &mut AsyncApp) {
    for character in text.chars() {
        let keystroke = Keystroke {
            modifiers: Modifiers::default(),
            key: match character {
                ' ' => "space".into(),
                other => other.to_lowercase().to_string(),
            },
            key_char: Some(character.to_string()),
        };
        let _ = cx.update(|cx| {
            cx.update_window(app.window, |_, window, cx| {
                window.dispatch_keystroke(keystroke, cx)
            })
        });
    }
}

/// Draws frames on purpose: the window of an application that is not active gets none from the system.
async fn draw(window: AnyWindowHandle, cx: &mut AsyncApp, frames: usize) {
    for _ in 0..frames {
        let _ = cx.update(|cx| {
            cx.update_window(window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
        });
        pause(cx, 60).await;
    }
}

/// The frame of the renderer, drawn now, without the pointer over anything.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            let away = gpui_kit::MouseMoveEvent {
                position: point(px(1.), px(1.)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            };
            window.dispatch_event(PlatformInput::MouseMove(away), cx);
        })
    });
    draw(window, cx, 5).await;
    let _ = std::fs::remove_file(file);
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {} renderer", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}

async fn open(app: &Application, cx: &mut AsyncApp) -> Entity<EditorTab> {
    app.runner
        .execute(OPEN_FILE.into(), vec![Argument::new("path", FILE)])
        .expect("the file opens");
    let mut tab = None;
    until("the file open", cx, |cx| {
        tab = cx.update(|cx| app.tabs.read(cx).tab(FILE).cloned());
        tab.is_some()
    })
    .await;
    tab.expect("the tab")
}

/// The caret after the first `marker`, and the focus in the editor.
fn caret_after(app: &Application, tab: &Entity<EditorTab>, marker: &str, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(app.window, |_, window, cx| {
            let editor = tab.read(cx).editor().clone();
            let text = editor.read(cx).text().to_string();
            let at = text.find(marker).expect("the marker") + marker.len();
            window.focus(&editor.read(cx).focus_handle(cx), cx);
            editor.update(cx, |editor, cx| editor.set_selected_range(at..at, cx));
        })
    });
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    std::fs::create_dir_all(out).expect("the directory of the pictures");
    // Example 1: its keys, then its notification.
    let began = Instant::now();
    press(app, "ctrl-alt-h", cx);
    until("greeted", cx, |_| {
        notifications(app)
            .iter()
            .any(|said| said.starts_with("Hello, Ada!"))
    })
    .await;
    println!(
        "{HELLO}: woken and greeted in {:.1} ms",
        millis(began.elapsed())
    );
    picture(
        &out.join(format!("plugin-example-command-{theme}.png")),
        app.window,
        cx,
    )
    .await;

    // Example 2: TODO from Find Action, the list and the count.
    let tab = open(app, cx).await;
    caret_after(app, &tab, "return sum;", cx);
    press(app, "cmd-shift-a", cx);
    pause(cx, 100).await;
    type_text(app, "TODO", cx);
    pause(cx, 300).await;
    press(app, "enter", cx);
    let began = Instant::now();
    until("the marks listed", cx, |_| {
        let items = app.services.status_items.items("en");
        items.iter().any(|item| item.text == "TODO: 2")
    })
    .await;
    println!(
        "{TODO}: the project looked at in {:.1} ms",
        millis(began.elapsed())
    );
    picture(
        &out.join(format!("plugin-example-list-{theme}.png")),
        app.window,
        cx,
    )
    .await;

    // Example 3: the warning, the icon on the margin, Alt+Enter on the call.
    let decorations = cx.update(|cx| tab.read(cx).plugin_decorations().clone());
    until("the icon on the margin", cx, |cx| {
        cx.update(|cx| decorations.read(cx).icons(cx).len()) == 1
    })
    .await;
    caret_after(app, &tab, "  console", cx);
    press(app, "alt-enter", cx);
    let document = cx.update(|cx| tab.read(cx).document().clone());
    until("the quick fix offered", cx, |cx| {
        let rows =
            cx.update(|cx| assist_of(&document, cx).map(|assist| assist.read(cx).pick_rows()));
        rows.is_some_and(|rows| rows.iter().any(|row| row.contains("Remove console.log")))
    })
    .await;
    picture(
        &out.join(format!("plugin-example-fix-{theme}.png")),
        app.window,
        cx,
    )
    .await;
}

/// Runs Say Hello every millisecond until it greets `name`; how long it took.
async fn until_greeted(app: &Application, name: &str, cx: &mut AsyncApp) -> Duration {
    let started = Instant::now();
    let expected = format!("Hello, {name}!");
    loop {
        let run = app
            .runner
            .catalog()
            .run("acme.hello.greet", Vec::new(), &Default::default());
        if let Ok(call) = run {
            let _ = call.await;
        }
        if notifications(app)
            .first()
            .is_some_and(|said| said.starts_with(&expected))
        {
            return started.elapsed();
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "no `{expected}`: {:?}",
            app.plugins.statuses()
        );
        pause(cx, 1).await;
    }
}

async fn reload(app: &Application, folder: &Path, edits: usize, cx: &mut AsyncApp) {
    let first = until_greeted(app, "Ada", cx).await;
    println!(
        "{HELLO}: first command (engine, converter, activation) {:.1} ms",
        millis(first)
    );
    let main = folder.join("src/main.ts");
    let source = std::fs::read_to_string(&main).expect("the source");
    assert!(source.contains(WHOM), "the example greets with `{WHOM}`");
    let mut times = Vec::new();
    for edit in 1..=edits {
        // Apart from the edit before, more than the pause of the watcher.
        pause(cx, 200).await;
        let (text, name) = match edit % 2 {
            1 => (source.replace(WHOM, LOUDER), "ADA"),
            _ => (source.clone(), "Ada"),
        };
        let written = Instant::now();
        std::fs::write(&main, text).expect("the edit");
        let found = until_greeted(app, name, cx).await;
        times.push(written.elapsed().max(found));
    }
    times.sort();
    let at = |share: f64| times[((times.len() as f64 - 1.) * share).round() as usize];
    println!(
        "{HELLO}: from the write of the source to the new behaviour, {} edits: median {:.1} ms, p95 {:.1} ms, worst {:.1} ms",
        times.len(),
        millis(at(0.5)),
        millis(at(0.95)),
        millis(at(1.))
    );
    let reloads: u64 = app
        .plugins
        .statuses()
        .iter()
        .map(|status| status.account.reloads)
        .sum();
    println!("reloads counted by the host: {reloads}");
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}
