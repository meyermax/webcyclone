//! The window Commit in the real window (GIT-2, AR-4, docs/decisions/0058): pictures and measurements from
//! inside the process. The application starts as `webcyclone_app::start` puts a project together, without
//! activating itself: the window does not take the focus. The example makes the repository of the project with
//! the system `git` (a configuration of its own, fixed names and dates); the plugin `git` of the build reads it,
//! its views draw the window and the difference.
//!
//!   cargo run --release -p webcyclone-app --example commit_view -- pictures <light|dark> <config> <project> <pictures>
//!   cargo run --release -p webcyclone-app --example commit_view -- measure <files> <config> <project> -NSAppSleepDisabled YES
//!
//! `pictures`: `<pictures>/step-6-commit-<theme>.png` — the window with the tree of the changes, one file chosen
//! partly, the message; `step-6-commit-diff-<theme>.png` — the difference of that file with the flags of its
//! groups. The frame of the renderer (`Window::render_to_image`): a window of an application that is not active
//! gets no frames of the screen (docs/plans/stage-3/report-step-7.md, "Снимки").
//!
//!   cargo run -p webcyclone-app --example commit_view -- tabs <light|dark> <config> <project> <pictures>
//!
//! `tabs` (UI-27, docs/decisions/0153): `<pictures>/commit-<theme>.png` — the tabs Commit and Shelf in the title, the
//! strip of buttons, the list without directories, Amend, the message and the buttons; `commit-tree-<theme>.png` — the
//! same grouped by directory; `shelf-<theme>.png` — the tab Shelf with two shelved entries, the newer expanded;
//! `commit-with-diff-<theme>.png` — the tab Commit with the difference of a file of its list beside it, its place in the
//! list and the numbers of the lines in the middle. The entries are made today and yesterday, so that the shelf says
//! when in words.
//!
//! `measure`: `<files>` changed files in 100 directories; the time from the start to the tree with all of them,
//! the frames of the window: going down the rows, Space on a directory (the rows made again), a page.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, Focusable as _};
use webcyclone_app::{Application, RegisteredViews, Startup, register_views, start};
use webcyclone_builtin_git::{
    Git,
    commit::{GROUP_BY_DIRECTORY, SHOW_COMMIT_DIFF, SHOW_SHELF, TOGGLE_WINDOW, WINDOW, group_keys},
    diff::{self, DiffKey, Difference},
    views::{CommitView, CommitWindow},
};
use webcyclone_core::{
    Paths, Registry,
    api::{
        Host,
        commands::{Argument, Commands as _},
    },
};

/// The plugin of the build, kept: the example chooses as the user does in the window.
static GIT: OnceLock<Arc<Git>> = OnceLock::new();

fn git_kept(
    host: Host,
) -> (
    webcyclone_core::api::Plugin,
    webcyclone_view_api::NativeViews,
) {
    let (plugin, git, views) = webcyclone_builtin_git::with_views(host);
    let _ = GIT.set(git);
    (plugin, views)
}

fn with_git(registry: &Registry, host: &Host) -> RegisteredViews {
    register_views(registry, host, [("git", git_kept as _)])
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: commit_view pictures <light|dark> <config> <project> <pictures> | \
                 tabs <light|dark> <config> <project> <pictures> | measure <files> <config> <project>";
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    let task = match arg(0).as_str() {
        "pictures" => Task::Pictures {
            theme: arg(1),
            out: PathBuf::from(arg(4)),
        },
        "tabs" => Task::Tabs {
            theme: arg(1),
            out: PathBuf::from(arg(4)),
        },
        "measure" => Task::Measure {
            files: arg(1).parse().expect("a number of files"),
        },
        _ => panic!("{usage}"),
    };
    let (config, project) = (PathBuf::from(arg(2)), PathBuf::from(arg(3)));
    std::fs::create_dir_all(&config).expect("the configuration");
    match &task {
        Task::Pictures { .. } => sample(&project, false),
        Task::Tabs { .. } => sample(&project, true),
        Task::Measure { files } => many(&project, *files),
    }
    let theme = match &task {
        Task::Pictures { theme, .. } | Task::Tabs { theme, .. } => {
            format!("[ui]\ntheme = \"themes.{theme}\"\n")
        }
        Task::Measure { .. } => String::new(),
    };
    let settings = format!("{theme}[editor]\nautosave = false\ninheritance-marks = false\n");
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            register_plugins_with_views: with_git,
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            let began = Instant::now();
            match task {
                Task::Pictures { theme, out } => pictures(&app, &theme, &out, cx).await,
                Task::Tabs { theme, out } => tabs(&app, &theme, &out, cx).await,
                Task::Measure { files } => measure(&app, files, began, cx).await,
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

enum Task {
    Pictures { theme: String, out: PathBuf },
    Tabs { theme: String, out: PathBuf },
    Measure { files: usize },
}

/// `git` with a configuration of its own, not of the user, and fixed names and dates.
fn git(directory: &Path, arguments: &[&str]) {
    git_at(directory, arguments, "2026-01-01T00:00:00Z");
}

/// The same at a moment of its own, such as the one of a stash.
fn git_at(directory: &Path, arguments: &[&str], date: &str) {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("HOME", directory)
        .env("GIT_AUTHOR_NAME", "Example")
        .env("GIT_AUTHOR_EMAIL", "example@example.org")
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_NAME", "Example")
        .env("GIT_COMMITTER_EMAIL", "example@example.org")
        .env("GIT_COMMITTER_DATE", date)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git is installed");
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).expect("the directory");
    std::fs::write(path, text).expect("the file");
}

const APP: &str = "src/app.ts";

/// A moment `days` before now at `hour`:`minute` of UTC, as git takes a date: `@<seconds> +0000`.
fn days_ago(days: u64, hour: u64, minute: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let midnight = now - now % 86_400;
    let at = midnight - days * 86_400 + hour * 3_600 + minute * 60;
    format!("@{at} +0000")
}

/// A project with changes of every kind; with `shelved`, two entries of the stash before them, one of them with an
/// untracked file.
fn sample(project: &Path, shelved: bool) {
    let base = "import { settings } from \"./settings\";\n\nexport async function main(): Promise<void> {\n  const found = await settings(\"app.toml\");\n  console.log(found);\n}\n\nexport function greet(name: string): string {\n  return `Привет, ${name}!`;\n}\n\nexport const VERSION = \"1.0.0\";\n";
    write(&project.join(APP), base);
    write(
        &project.join("src/util/strings.ts"),
        "export const empty = \"\";\n",
    );
    write(
        &project.join("src/legacy.ts"),
        "export const old = 1;\nexport const older = 2;\n",
    );
    write(&project.join("README.md"), "# Shop\n");
    git(project, &["init", "-q", "--template=", "-b", "main"]);
    git(project, &["add", "."]);
    git(project, &["commit", "-q", "-m", "base"]);
    if shelved {
        write(&project.join("README.md"), "# Shop\n\nA smaller logo.\n");
        write(
            &project.join("src/util/strings.ts"),
            "export const empty = \"\";\nexport const logo = \"logo-small.svg\";\n",
        );
        git_at(
            project,
            &["stash", "push", "-q", "-m", "Try a smaller logo"],
            &days_ago(1, 15, 5),
        );
        write(
            &project.join(APP),
            &base.replace("\"1.0.0\"", "\"1.1.0-rc.1\""),
        );
        write(
            &project.join("src/release.ts"),
            "export const notes = [];\n",
        );
        git_at(
            project,
            &[
                "stash",
                "push",
                "-q",
                "-u",
                "-m",
                "Before the release of 1.1",
            ],
            &days_ago(0, 8, 24),
        );
    }
    let changed = base
        .replace(
            "  console.log(found);\n",
            "  if (found.debug) {\n    console.log(found);\n  }\n",
        )
        .replace("`Привет, ${name}!`", "`Здравствуйте, ${name}!`")
        .replace("\"1.0.0\"", "\"1.1.0\"");
    write(&project.join(APP), &changed);
    write(
        &project.join("src/util/strings.ts"),
        "export const empty = \"\";\nexport const space = \" \";\n",
    );
    git(project, &["mv", "src/legacy.ts", "src/core.ts"]);
    std::fs::remove_file(project.join("README.md")).expect("removed");
    write(&project.join("docs/guide.md"), "# Guide\n");
    git(project, &["add", "docs/guide.md"]);
    write(&project.join("notes.txt"), "to do\n");
    write(
        &project.join("src/feature/new-feature.ts"),
        "export const feature = true;\n",
    );
}

/// `files` files in 100 directories, committed, then each changed.
fn many(project: &Path, files: usize) {
    for n in 0..files {
        write(
            &project.join(format!("src/dir{}/file{n}.ts", n % 100)),
            "export const a = 1;\n",
        );
    }
    git(project, &["init", "-q", "--template=", "-b", "main"]);
    git(project, &["add", "."]);
    git(project, &["commit", "-q", "-m", "base"]);
    for n in 0..files {
        write(
            &project.join(format!("src/dir{}/file{n}.ts", n % 100)),
            "export const a = 2;\n",
        );
    }
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

fn run(app: &Application, command: &str, arguments: Vec<Argument>) {
    app.runner
        .execute(command.into(), arguments)
        .unwrap_or_else(|error| panic!("{command}: {error}"));
}

fn plugin() -> &'static Arc<Git> {
    GIT.get().expect("the plugin is made")
}

/// Waits until the window Commit has the changes of the repository.
async fn wait_for_changes(count: usize, cx: &mut AsyncApp) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let known = plugin()
            .commit()
            .lock()
            .tree
            .as_ref()
            .map_or(0, |tree| tree.changes().len());
        if known >= count {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the changes did not come: {known}"
        );
        pause(cx, 10).await;
    }
}

/// Draws a frame of the window and says how long it took.
fn timed(
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
    action: impl FnOnce(&mut gpui_kit::Window, &mut App),
) -> Duration {
    cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            action(window, cx);
            let began = Instant::now();
            window.draw(cx).clear(cx);
            began.elapsed()
        })
    })
    .unwrap_or_default()
}

fn commit_view(app: &Application, cx: &mut AsyncApp) -> Option<gpui_kit::Entity<CommitView>> {
    cx.update(|cx| {
        let panel = app.main_window.read(cx).tool_window(WINDOW, cx)?;
        let window: gpui_kit::Entity<CommitWindow> = panel
            .read(cx)
            .native_view()?
            .view()
            .clone()
            .downcast()
            .ok()?;
        Some(window.read(cx).commit_tab().clone())
    })
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    wait_for_changes(7, cx).await;
    run(app, TOGGLE_WINDOW, Vec::new());
    pause(cx, 300).await;
    let commit = plugin().commit().clone();
    // The untracked new feature in; the second group of src/app.ts out.
    commit.toggle("file:src/feature/");
    let sides = diff::source(plugin())
        .read(&DiffKey::for_commit(APP))
        .await
        .expect("the sides");
    let keys = group_keys(&Difference::new(sides.old, sides.new));
    commit.set_group(APP, &keys, keys[1], false);
    commit.set_message(
        "Show the settings in the debug mode only\n\nThe greeting is polite now.".into(),
    );
    commit.set_cursor(Some(format!("file:{APP}")));
    // The field shows what the plugin has when the view is made.
    pause(cx, 300).await;
    if let Some(view) = commit_view(app, cx) {
        cx.update(|cx| {
            let field = view.read(cx).message_field().clone();
            let _ = cx.update_window(app.window, |_, window, cx| {
                let text = commit.lock().message.clone();
                field.update(cx, |field, cx| field.set_value(text, window, cx));
                let focus = view.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            });
        });
    }
    picture(
        &out.join(format!("step-6-commit-{theme}.png")),
        app.window,
        cx,
    )
    .await;
    run(app, SHOW_COMMIT_DIFF, Vec::new());
    pause(cx, 1_500).await;
    picture(
        &out.join(format!("step-6-commit-diff-{theme}.png")),
        app.window,
        cx,
    )
    .await;
}

/// The pictures of the tabs, the strip, the list, the tree and the shelf (UI-27).
async fn tabs(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    wait_for_changes(7, cx).await;
    run(app, TOGGLE_WINDOW, Vec::new());
    pause(cx, 300).await;
    let commit = plugin().commit().clone();
    commit.toggle("file:src/feature/");
    commit.set_message("Show the settings in the debug mode only".into());
    commit.set_cursor(Some(format!("file:{APP}")));
    pause(cx, 300).await;
    if let Some(view) = commit_view(app, cx) {
        cx.update(|cx| {
            let field = view.read(cx).message_field().clone();
            let _ = cx.update_window(app.window, |_, window, cx| {
                let text = commit.lock().message.clone();
                field.update(cx, |field, cx| field.set_value(text, window, cx));
                let focus = view.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            });
        });
    }
    picture(&out.join(format!("commit-{theme}.png")), app.window, cx).await;
    run(app, GROUP_BY_DIRECTORY, Vec::new());
    pause(cx, 300).await;
    picture(
        &out.join(format!("commit-tree-{theme}.png")),
        app.window,
        cx,
    )
    .await;
    // Back to the list, for the next start of the example.
    run(app, GROUP_BY_DIRECTORY, Vec::new());
    run(app, SHOW_SHELF, Vec::new());
    let deadline = Instant::now() + Duration::from_secs(60);
    let shelf = loop {
        let shelf = cx.update(|cx| {
            let panel = app.main_window.read(cx).tool_window(WINDOW, cx)?;
            let window: gpui_kit::Entity<CommitWindow> = panel
                .read(cx)
                .native_view()?
                .view()
                .clone()
                .downcast()
                .ok()?;
            let shelf = window.read(cx).shelf().clone();
            shelf
                .read(cx)
                .describe()
                .starts_with("2 shelved")
                .then_some(shelf)
        });
        if let Some(shelf) = shelf {
            break shelf;
        }
        assert!(Instant::now() < deadline, "the shelf was not read");
        pause(cx, 20).await;
    };
    cx.update(|cx| {
        let _ = cx.update_window(app.window, |_, window, cx| {
            shelf.update(cx, |shelf, cx| {
                shelf.step(1, cx);
                let first = shelf.selected().map(str::to_owned).unwrap_or_default();
                shelf.set_expanded(&first, true, cx);
            });
            let focus = shelf.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
    });
    pause(cx, 500).await;
    cx.update(|cx| shelf.update(cx, |shelf, cx| shelf.step(1, cx)));
    picture(&out.join(format!("shelf-{theme}.png")), app.window, cx).await;
    // Back to the tab Commit: the difference of the selected file, opened from the list, says where it is in it, with
    // the numbers of the lines in the middle (UI-28).
    commit.ask_to_show(webcyclone_builtin_git::commit::WindowTab::Commit);
    commit.set_cursor(Some(format!("file:{APP}")));
    pause(cx, 300).await;
    run(app, SHOW_COMMIT_DIFF, Vec::new());
    pause(cx, 1_500).await;
    picture(
        &out.join(format!("commit-with-diff-{theme}.png")),
        app.window,
        cx,
    )
    .await;
}

async fn measure(app: &Application, files: usize, began: Instant, cx: &mut AsyncApp) {
    wait_for_changes(files, cx).await;
    let known = began.elapsed();
    run(app, TOGGLE_WINDOW, Vec::new());
    pause(cx, 300).await;
    let window = app.window;
    let first = timed(window, cx, |_, _| {});
    let view = commit_view(app, cx).expect("the window");
    let mut down = Vec::new();
    for _ in 0..200 {
        let view = view.clone();
        down.push(timed(window, cx, move |_, cx| {
            view.update(cx, |view, cx| view.step(1, cx))
        }));
        pause(cx, 1).await;
    }
    let mut toggles = Vec::new();
    for _ in 0..20 {
        let view = view.clone();
        toggles.push(timed(window, cx, move |_, cx| {
            view.update(cx, |view, cx| view.toggle_cursor(cx))
        }));
        pause(cx, 5).await;
    }
    let mut pages = Vec::new();
    for _ in 0..50 {
        let view = view.clone();
        pages.push(timed(window, cx, move |_, cx| {
            view.update(cx, |view, cx| view.step(40, cx))
        }));
        pause(cx, 1).await;
    }
    println!(
        "files {files}: the tree with all of them {:.0} ms from the start",
        known.as_secs_f64() * 1000.
    );
    println!(
        "the first frame of the window: {:.2} ms",
        first.as_secs_f64() * 1000.
    );
    println!(
        "Down ×200, frame ms p50/p95/p99/max: {}",
        percentiles(&mut down)
    );
    println!(
        "Space ×20 (the rows made again), frame ms p50/p95/p99/max: {}",
        percentiles(&mut toggles)
    );
    println!(
        "40 rows ×50, frame ms p50/p95/p99/max: {}",
        percentiles(&mut pages)
    );
}

/// p50 / p95 / p99 / max.
fn percentiles(times: &mut [Duration]) -> String {
    if times.is_empty() {
        return "-".into();
    }
    times.sort();
    let at = |share: f64| times[((times.len() as f64 - 1.) * share).round() as usize];
    let ms = |time: Duration| format!("{:.2}", time.as_secs_f64() * 1000.);
    format!(
        "{} / {} / {} / {}",
        ms(at(0.5)),
        ms(at(0.95)),
        ms(at(0.99)),
        ms(at(1.))
    )
}

/// The frame of the renderer: the window of an application that is not active gets no frames of the screen.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    pause(cx, 300).await;
    let _ = std::fs::remove_file(file);
    for _ in 0..3 {
        let _ = cx.update(|cx| {
            cx.update_window(window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
        });
        pause(cx, 100).await;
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
