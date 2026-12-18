//! The tree of the branches of the window Git in the real window (UI-24, docs/decisions/0149): pictures from the frames
//! of the renderer, without the screen. The application starts as `webcyclone_app::start` puts a project together,
//! without activating itself; a frame is drawn on purpose before each picture. The names of the people, the branches and
//! the files are made up.
//!
//!   cargo run -p webcyclone-app --example git_branches -- <light|dark> <config> <project> <pictures>
//!
//! Makes a repository with folders of branches, a remote with an upstream that has commits on both sides and tags, then
//! `<pictures>/branches-tree-<theme>.png` (every folder open, a branch selected and its log), `<pictures>/branches-<theme>.png`
//! (a search: folders, the numbers of the current branch, the text marked) and
//! `<pictures>/branch-menu-<theme>.png` (the menu of a branch).

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, test::TestWindowExt as _};
use webcyclone_app::{Application, Startup, start};
use webcyclone_builtin_git::{
    log::commands::{TOGGLE, WINDOW},
    views::{
        GitWindow, LogView,
        log::branches::{self, BranchesPanel},
    },
};
use webcyclone_core::{
    Paths,
    api::commands::{Argument, Commands as _},
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: git_branches <light|dark> <config> <project> <pictures>";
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
    std::fs::create_dir_all(&config).expect("the configuration");
    std::fs::create_dir_all(&out).expect("the directory of the pictures");
    make_the_repository(&project);
    let settings = format!(
        "[ui]\ntheme = \"themes.{theme}\"\n[editor]\nautosave = false\ninheritance-marks = false\n"
    );
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            // The plugin finds the repository on a thread of its own.
            pause(cx, 800).await;
            pictures(&app, &theme, &out, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

thread_local! {
    /// The time of the next commit: an hour after the one before.
    static CLOCK: Cell<i64> = const { Cell::new(1_764_000_000) };
}

/// `git` with a configuration of its own, not of the user, and fixed names and dates.
fn git(directory: &Path, arguments: &[&str]) -> String {
    let time = CLOCK.with(|clock| {
        clock.set(clock.get() + 3_600);
        clock.get()
    });
    let date = format!("@{time} +0300");
    let output = Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("HOME", directory)
        .env("GIT_AUTHOR_NAME", "Ирина Соколова")
        .env("GIT_AUTHOR_EMAIL", "team@example.org")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_NAME", "Ирина Соколова")
        .env("GIT_COMMITTER_EMAIL", "team@example.org")
        .env("GIT_COMMITTER_DATE", &date)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git is installed");
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn commit(project: &Path, file: &str, text: &str, message: &str) {
    let path = project.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).expect("the directory");
    std::fs::write(path, text).expect("the file");
    git(project, &["add", file]);
    git(project, &["commit", "-q", "-m", message]);
}

/// A shop of books: branches in folders, a remote `origin` whose `main` has two commits that the local one does not
/// and the other way round one, two tags.
fn make_the_repository(project: &Path) {
    if project.join(".git").exists() {
        return;
    }
    std::fs::create_dir_all(project).expect("the project");
    git(project, &["init", "-q", "--template=", "-b", "main"]);
    commit(project, "README.md", "# Книжная лавка\n", "Начало проекта");
    commit(
        project,
        "src/catalog.ts",
        "export const books: string[] = [];\n",
        "Каталог",
    );
    git(project, &["tag", "v2.3.0"]);
    for (branch, file, message) in [
        (
            "feature/catalog/filters",
            "src/filters.ts",
            "Filters of the catalog",
        ),
        (
            "feature/catalog/search",
            "src/search.ts",
            "Поиск по каталогу",
        ),
        ("feature/cart", "src/cart.ts", "Корзина"),
        (
            "fix/discount-rounding",
            "src/discount.ts",
            "Round the discount",
        ),
        ("release/2.4", "CHANGELOG.md", "Release 2.4"),
    ] {
        git(project, &["switch", "-q", "-c", branch, "main"]);
        commit(project, file, "export {};\n", message);
    }
    git(project, &["switch", "-q", "main"]);
    git(project, &["branch", "spike-reader"]);
    let base = git(project, &["rev-parse", "HEAD"]);
    commit(
        project,
        "src/catalog.ts",
        "export const books: string[] = ['Пушкин'];\n",
        "Первая книга",
    );
    git(project, &["tag", "v2.4.0-rc1"]);
    // The remote: references and the configuration, without a server.
    for (key, value) in [
        ("remote.origin.url", "git@example.org:bookshop/web.git"),
        ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"),
        ("branch.main.remote", "origin"),
        ("branch.main.merge", "refs/heads/main"),
        ("branch.feature/cart.remote", "origin"),
        ("branch.feature/cart.merge", "refs/heads/feature/cart"),
    ] {
        git(project, &["config", key, value]);
    }
    git(project, &["switch", "-q", "--detach", &base]);
    commit(project, "src/price.ts", "export const price = 0;\n", "Цены");
    commit(
        project,
        "src/price.ts",
        "export const price = 1;\n",
        "Prices in roubles",
    );
    let remote = git(project, &["rev-parse", "HEAD"]);
    git(project, &["switch", "-q", "main"]);
    git(
        project,
        &["update-ref", "refs/remotes/origin/main", &remote],
    );
    for branch in ["feature/cart", "release/2.4"] {
        git(
            project,
            &[
                "update-ref",
                &format!("refs/remotes/origin/{branch}"),
                branch,
            ],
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

fn log_view(app: &Application, cx: &mut AsyncApp) -> Option<Entity<LogView>> {
    cx.update(|cx| {
        let panel = app.main_window.read(cx).tool_window(WINDOW, cx)?;
        let view = panel.read(cx).native_view()?.view().clone();
        // The log is a tab of the window (UI-25, docs/decisions/0150).
        let window: Entity<GitWindow> = view.downcast().ok()?;
        Some(window.read(cx).log().clone())
    })
}

fn tree(app: &Application, cx: &mut AsyncApp) -> Option<Entity<BranchesPanel>> {
    let view = log_view(app, cx)?;
    Some(cx.update(|cx| view.read(cx).branches().clone()))
}

fn draw(window: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    });
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    let window = app.window;
    cx.update(|_| run(app, TOGGLE, Vec::new()));
    // A taller window Git, as the user makes it with the focus in it.
    for _ in 0..14 {
        draw(window, cx);
        pause(cx, 20).await;
        cx.update(|_| run(app, "ui.stretch-tool-window", Vec::new()));
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let ready = match (log_view(app, cx), tree(app, cx)) {
            (Some(view), Some(tree)) => {
                cx.update(|cx| view.read(cx).is_done() && tree.read(cx).is_ready())
            }
            _ => false,
        };
        if ready {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the log and the tree were not read"
        );
        draw(window, cx);
        pause(cx, 20).await;
    }
    let tree = tree(app, cx).expect("the tree");
    // The folder of the catalog open, `feature/cart` selected: the log of it.
    cx.update(|cx| {
        tree.update(cx, |tree, cx| tree.set_width(gpui_kit::px(280.), cx));
    });
    draw(window, cx);
    // Every folder open, `feature/cart` selected.
    cx.update(|_| {
        run(
            app,
            webcyclone_builtin_git::branch_actions::EXPAND_ALL,
            Vec::new(),
        )
    });
    pause(cx, 200).await;
    draw(window, cx);
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.click(branches::row_id("refs/heads/feature/cart"), cx);
        })
    });
    pause(cx, 1_000).await;
    picture(&out.join(format!("branches-tree-{theme}.png")), window, cx).await;

    // A search: what has `in` in its name, marked: `main` with its numbers, the folder `fix`.
    let field = cx.update(|cx| tree.read(cx).search_field().clone());
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            let focus = gpui_kit::Focusable::focus_handle(field.read(cx), cx);
            window.focus(&focus, cx);
            window.draw(cx).clear(cx);
            window.input("in", cx);
        })
    });
    pause(cx, 500).await;
    picture(&out.join(format!("branches-{theme}.png")), window, cx).await;
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            for _ in 0..2 {
                window.press("backspace", cx);
            }
        })
    });
    pause(cx, 300).await;

    // The menu of a branch that is not the current one.
    draw(window, cx);
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.right_click(branches::row_id("refs/heads/release/2.4"), cx);
        })
    });
    pause(cx, 300).await;
    draw(window, cx);
    // Under no item: gpui-kit selects the item under a pointer that rests.
    let away = gpui_kit::MouseMoveEvent {
        position: gpui_kit::point(gpui_kit::px(1300.), gpui_kit::px(120.)),
        pressed_button: None,
        modifiers: gpui_kit::Modifiers::default(),
    };
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.dispatch_event(gpui_kit::PlatformInput::MouseMove(away), cx);
        })
    });
    pause(cx, 300).await;
    picture(&out.join(format!("branch-menu-{theme}.png")), window, cx).await;
}

/// The frame of the renderer: no screen is needed.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    pause(cx, 300).await;
    let _ = std::fs::remove_file(file);
    draw(window, cx);
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {}", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}
