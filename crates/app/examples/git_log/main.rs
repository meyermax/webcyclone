//! The window Git in the real window (GIT-6, GIT-7, AR-4, docs/decisions/0059): measurements from inside the
//! process and pictures. The application starts as `webcyclone_app::start` puts a project together, without
//! activating itself: the window does not take the focus, and a frame is drawn on purpose and timed
//! (`Window::draw`), as the probes of step 1 did. Run it with `-NSAppSleepDisabled YES` after the arguments: an
//! inactive process is put to sleep by the system otherwise (App Nap, docs/plans/stage-3/report-step-9.md).
//!
//!   cargo run --release -p webcyclone-app --example git_log -- measure <config> <repository>
//!   cargo run --release -p webcyclone-app --example git_log -- pictures <light|dark> <config> <project> <pictures>
//!   cargo run --release -p webcyclone-app --example git_log -- console <light|dark> <config> <project> <pictures>
//!
//! `measure`: the repository is there already, such as the one of `scripts/make-big-repository.py` with 50
//! thousand commits. The time from Git to the first frame with rows and to the frame with every commit, the
//! frames drawn while the log is read, the memory of the process, 300 frames of a scroll by two rows, 100 moves
//! of the selection, and the time from Annotate to the column of the longest file it names.
//!
//! `pictures`: makes a repository with branches, merges, a tag and Cyrillic in the project with the system `git`
//! (a configuration of its own), then `<pictures>/step-8-log-<theme>.png` (the log with the graph and the panel
//! of a commit), `step-8-blame-<theme>.png` (the column of annotations of the plugin) and
//! `step-8-stash-<theme>.png` (the list of the stash), by the id of the window of this process when the window
//! is seen, else the frame of the renderer.
//!
//! `console` (UI-25, docs/decisions/0150): the same repository with the window hidden from the screen, and the frames
//! of the renderer: `<pictures>/git-tabs-<theme>.png` (the title of the window Git with its tabs, the log in front)
//! and `git-console-<theme>.png` (the console after a checkout that git does and one that it refuses).
//!
//! `filters` (UI-26, docs/decisions/0151): the same repository with two commits of yesterday and today, the window
//! hidden, the frames of the renderer: `<pictures>/log-filters-<theme>.png` (the field with a text, the filters User and
//! Date chosen, the labels after the subjects, the dates in words, the files of the commit by folders with their
//! counts) and `log-date-filter-<theme>.png` (the list of Date open).
//!
//!   cargo run -p webcyclone-app --example git_log -- filters <light|dark> <config> <project> <pictures>

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, Entity};
use webcyclone_app::{Application, Startup, start};
use webcyclone_builtin_git::{
    console::SHOW_CONSOLE,
    log::commands::{TOGGLE, WINDOW},
    stash::UNSTASH,
    views::{GitWindow, LogView},
};
use webcyclone_core::{
    Paths,
    api::commands::{Argument, Commands as _},
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: git_log measure <config> <repository> [file] | \
                 pictures <light|dark> <config> <project> <pictures> | \
                 console <light|dark> <config> <project> <pictures> | \
                 filters <light|dark> <config> <project> <pictures>";
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    let (task, config, project) = match arg(0).as_str() {
        "measure" => {
            let file = args
                .get(3)
                .filter(|file| !file.starts_with('-'))
                .cloned()
                .unwrap_or_else(|| "src/core/long-history.ts".into());
            (Task::Measure { file }, arg(1), arg(2))
        }
        "pictures" => (
            Task::Pictures {
                theme: arg(1),
                out: PathBuf::from(arg(4)),
            },
            arg(2),
            arg(3),
        ),
        "console" => (
            Task::Console {
                theme: arg(1),
                out: PathBuf::from(arg(4)),
            },
            arg(2),
            arg(3),
        ),
        "filters" => (
            Task::Filters {
                theme: arg(1),
                out: PathBuf::from(arg(4)),
            },
            arg(2),
            arg(3),
        ),
        _ => panic!("{usage}"),
    };
    let (config, project) = (PathBuf::from(config), PathBuf::from(project));
    std::fs::create_dir_all(&config).expect("the configuration");
    let theme = match &task {
        Task::Pictures { theme, .. } | Task::Console { theme, .. } => {
            make_the_repository(&project);
            trust(&config, &project);
            format!("[ui]\ntheme = \"themes.{theme}\"\n")
        }
        Task::Filters { theme, .. } => {
            make_the_repository(&project);
            make_the_recent_commits(&project);
            trust(&config, &project);
            format!("[ui]\ntheme = \"themes.{theme}\"\n")
        }
        Task::Measure { .. } => String::new(),
    };
    let settings = format!("{theme}[editor]\nautosave = false\ninheritance-marks = false\n");
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        // The frames of the renderer only: the window is not on the screen.
        if matches!(task, Task::Console { .. } | Task::Filters { .. }) {
            cx.hide();
        }
        cx.spawn(async move |cx| {
            // The plugin finds the repository on a thread of its own.
            pause(cx, 800).await;
            match task {
                Task::Measure { file } => measure(&app, &file, cx).await,
                Task::Pictures { theme, out } => pictures(&app, &theme, &out, cx).await,
                Task::Console { theme, out } => console(&app, &project, &theme, &out, cx).await,
                Task::Filters { theme, out } => filters(&app, &theme, &out, cx).await,
            }
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

enum Task {
    Measure { file: String },
    Pictures { theme: String, out: PathBuf },
    Console { theme: String, out: PathBuf },
    Filters { theme: String, out: PathBuf },
}

thread_local! {
    /// The time of the next commit of the pictures: a minute after the one before.
    static CLOCK: Cell<i64> = const { Cell::new(1_764_000_000) };
}

/// `git` with a configuration of its own, not of the user, and fixed names and dates.
fn git(directory: &Path, arguments: &[&str]) {
    git_as(directory, arguments, "Анна Петрова")
}

fn git_as(directory: &Path, arguments: &[&str], author: &str) {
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
        .env("GIT_AUTHOR_NAME", author)
        .env("GIT_AUTHOR_EMAIL", "team@example.org")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_NAME", author)
        .env("GIT_COMMITTER_EMAIL", "team@example.org")
        .env("GIT_COMMITTER_DATE", &date)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git is installed");
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
}

fn commit(project: &Path, file: &str, text: &str, message: &str, author: &str) {
    let path = project.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).expect("the directory");
    std::fs::write(path, text).expect("the file");
    git_as(project, &["add", file], author);
    git_as(project, &["commit", "-q", "-m", message], author);
}

/// A shop with a few branches, merges, a tag and a stash.
fn make_the_repository(project: &Path) {
    if project.join(".git").exists() {
        return;
    }
    std::fs::create_dir_all(project).expect("the project");
    git(project, &["init", "-q", "--template=", "-b", "main"]);
    commit(
        project,
        "README.md",
        "# Магазин\n",
        "Начало проекта",
        "Анна Петрова",
    );
    commit(
        project,
        "src/greeting.ts",
        "export function greet(name: string): string {\n  return `Hello, ${name}`;\n}\n",
        "Add the greeting",
        "Boris Smith",
    );
    commit(
        project,
        "src/cart.ts",
        "export const cart: string[] = [];\n",
        "Корзина",
        "Анна Петрова",
    );
    git(project, &["switch", "-q", "-c", "feature/login"]);
    commit(
        project,
        "src/login.ts",
        "export function login() {}\n",
        "Login form",
        "Chen Wu",
    );
    commit(
        project,
        "src/login.ts",
        "export function login(user: string) {\n  return user;\n}\n",
        "Login with a user",
        "Chen Wu",
    );
    git(project, &["switch", "-q", "main"]);
    commit(
        project,
        "src/greeting.ts",
        "export function greet(name: string): string {\n  return `Привет, ${name}!`;\n}\n",
        "Приветствие по-русски",
        "Анна Петрова",
    );
    git(project, &["switch", "-q", "-c", "fix/cart"]);
    commit(
        project,
        "src/cart.ts",
        "export const cart: string[] = [];\nexport const total = () => cart.length;\n",
        "Fix the total of the cart",
        "Boris Smith",
    );
    git(project, &["switch", "-q", "main"]);
    git_as(
        project,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "Merge branch 'feature/login'",
            "feature/login",
        ],
        "Анна Петрова",
    );
    git(project, &["tag", "v1.0"]);
    commit(
        project,
        "src/greeting.ts",
        "export function greet(name: string): string {\n  // Приветствие для витрины.\n  return `Привет, ${name}!`;\n}\n",
        "Комментарий к приветствию",
        "Boris Smith",
    );
    git_as(
        project,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "Merge branch 'fix/cart'",
            "fix/cart",
        ],
        "Chen Wu",
    );
    commit(
        project,
        "docs/plan.md",
        "# План\n\n- корзина\n- вход\n",
        "План работ",
        "Анна Петрова",
    );
    commit(
        project,
        "docs/plan.md",
        "# План\n\n- корзина\n- вход\n- поиск по каталогу\n",
        "Plan the search",
        "Chen Wu",
    );
    commit(
        project,
        "docs/plan.md",
        "# План\n\n- корзина со скидками\n- вход\n- поиск по каталогу\n",
        "Скидки в плане",
        "Boris Smith",
    );
    git(project, &["switch", "-q", "-c", "feature/search"]);
    // A commit of a few files in a few directories, selected in the picture.
    std::fs::create_dir_all(project.join("src/views")).unwrap();
    std::fs::write(
        project.join("src/views/search-box.ts"),
        "export const box = 'поиск';\n",
    )
    .unwrap();
    std::fs::write(project.join("src/cart.ts"), "export const cart: string[] = [];\nexport const total = () => cart.length;\nexport const empty = () => cart.length === 0;\n").unwrap();
    std::fs::remove_file(project.join("src/login.ts")).unwrap();
    git(project, &["add", "-A"]);
    commit(
        project,
        "src/search.ts",
        "export const search = (q: string) => q;\n",
        "Search in the catalog\n\nThe box, the query and a check of an empty cart.",
        "Chen Wu",
    );
    git(project, &["switch", "-q", "main"]);
    git(
        project,
        &["update-ref", "refs/remotes/origin/main", "main~1"],
    );
    // Two stashes.
    std::fs::write(
        project.join("src/cart.ts"),
        "export const cart: string[] = ['чай'];\n",
    )
    .unwrap();
    git(project, &["stash", "push", "-q", "-m", "Черновик корзины"]);
    std::fs::write(project.join("README.md"), "# Магазин\n\nЗаметки.\n").unwrap();
    git(
        project,
        &["stash", "push", "-q", "-m", "Notes in the readme"],
    );
}

/// Two commits of the catalog on the branch `feature/catalog`, of yesterday and of today in the time zone of the
/// computer, the second with files in a few folders; `main` takes the first one. Once: a second run keeps them.
fn make_the_recent_commits(project: &Path) {
    let marker = project.join("docs/catalog.md");
    if marker.exists() {
        return;
    }
    let zone = webcyclone_builtin_git::log::Zone::system();
    let today = webcyclone_builtin_git::log::Timestamp::now()
        .to_zoned_datetime(zone.clone())
        .date();
    let at = |date: webcyclone_builtin_git::log::Date, hour: i64, minute: i64| {
        let midnight = date
            .to_zoned_datetime(zone.clone())
            .expect("a day")
            .timestamp();
        midnight.as_second() + hour * 3_600 + minute * 60
    };
    let yesterday = today.yesterday().expect("a day");
    let commit_at = |time: i64, message: &str, author: &str, files: &[(&str, &str)]| {
        for (file, text) in files {
            let path = project.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).expect("the directory");
            std::fs::write(path, text).expect("the file");
        }
        // `git add` and `git commit` each move the clock an hour on.
        CLOCK.with(|clock| clock.set(time - 2 * 3_600));
        git_as(project, &["add", "-A"], author);
        git_as(project, &["commit", "-q", "-m", message], author);
    };
    git(project, &["switch", "-q", "-c", "feature/catalog"]);
    commit_at(
        at(yesterday, 14, 30),
        "Catalog: the list of goods",
        "Chen Wu",
        &[(
            "src/catalog/list.ts",
            "export const goods: string[] = [];\n",
        )],
    );
    git(project, &["switch", "-q", "main"]);
    git(project, &["merge", "-q", "--ff-only", "feature/catalog"]);
    git(project, &["switch", "-q", "feature/catalog"]);
    commit_at(
        at(today, 9, 15),
        "Filters of the catalog by price and by brand\n\nThe box of the filters, the query and the docs.",
        "Chen Wu",
        &[
            (
                "src/catalog/filters/price.ts",
                "export const byPrice = (max: number) => max;\n",
            ),
            (
                "src/catalog/filters/brand.ts",
                "export const byBrand = (name: string) => name;\n",
            ),
            (
                "src/catalog/list.ts",
                "export const goods: string[] = ['чай'];\n",
            ),
            ("src/views/filter-box.ts", "export const box = 'фильтры';\n"),
            (
                "docs/catalog.md",
                "# Каталог\n\nФильтры по цене и бренду.\n",
            ),
        ],
    );
    git(project, &["tag", "v1.1-rc"]);
    git(project, &["switch", "-q", "main"]);
}

/// The project is trusted, as the user said before: the stash is for a trusted project only.
fn trust(config: &Path, project: &Path) {
    let root = project.canonicalize().expect("the project");
    let text = format!("projects = [{:?}]\n", root.to_str().unwrap());
    std::fs::write(config.join("trusted-projects.toml"), text).expect("the trust");
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

/// The memory of this process, in MiB, as `ps` says it.
fn resident() -> f64 {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    let kib: f64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap_or(0.);
    kib / 1024.
}

fn log_view(app: &Application, cx: &mut AsyncApp) -> Option<Entity<LogView>> {
    cx.update(|cx| {
        let panel = app.main_window.read(cx).tool_window(WINDOW, cx)?;
        let view = panel.read(cx).native_view()?.view().clone();
        // The log is a tab of the window (UI-25).
        let window: Entity<GitWindow> = view.downcast().ok()?;
        Some(window.read(cx).log().clone())
    })
}

/// Runs `action` in the window, then draws a frame and returns how long the frame took.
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

fn run(app: &Application, command: &str, arguments: Vec<Argument>) {
    app.runner
        .execute(command.into(), arguments)
        .unwrap_or_else(|error| panic!("{command}: {error}"));
}

async fn measure(app: &Application, file: &str, cx: &mut AsyncApp) {
    let window = app.window;
    let before = resident();
    let began = Instant::now();
    cx.update(|_| run(app, TOGGLE, Vec::new()));
    let mut first = None;
    let mut reading_frames = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(120);
    let all = loop {
        let frame = timed(window, cx, |_, _| {});
        let (len, done) = log_view(app, cx)
            .map(|view| cx.update(|cx| (view.read(cx).len(), view.read(cx).is_done())))
            .unwrap_or_default();
        if len > 0 && first.is_none() {
            first = Some(began.elapsed());
        }
        if done {
            break began.elapsed();
        }
        // Every frame from Git on: the log is read meanwhile.
        reading_frames.push(frame);
        assert!(Instant::now() < deadline, "the log was not read");
        pause(cx, 1).await;
    };
    let view = log_view(app, cx).expect("the window Git");
    let (count, from_view) = cx.update(|cx| {
        let view = view.read(cx);
        (view.len(), (view.first_rows, view.all_rows))
    });
    let read = resident();
    println!("commits: {count}");
    println!(
        "from Git to the first frame with rows: {:.1} ms (the view got them after {:.1} ms)",
        first.unwrap_or_default().as_secs_f64() * 1000.,
        from_view.0.unwrap_or_default().as_secs_f64() * 1000.
    );
    println!(
        "from Git to the frame with every commit: {:.1} ms (the view got them after {:.1} ms)",
        all.as_secs_f64() * 1000.,
        from_view.1.unwrap_or_default().as_secs_f64() * 1000.
    );
    println!(
        "frames while the log was read ({}), ms p50/p95/p99/max: {}",
        reading_frames.len(),
        percentiles(&mut reading_frames)
    );
    let mut frames = Vec::new();
    for step in 0..300 {
        let view = view.clone();
        frames.push(timed(window, cx, move |_, cx| {
            view.update(cx, |view, cx| view.scroll_to_row(step * 2, cx))
        }));
        pause(cx, 1).await;
    }
    println!(
        "scroll 300 frames by two rows, frame ms p50/p95/p99/max: {}",
        percentiles(&mut frames)
    );
    let mut moves = Vec::new();
    for _ in 0..100 {
        let view = view.clone();
        moves.push(timed(window, cx, move |_, cx| {
            view.update(cx, |view, cx| view.move_by(1, cx))
        }));
        pause(cx, 2).await;
    }
    println!(
        "the selection one row down ×100, frame ms p50/p95/p99/max: {}",
        percentiles(&mut moves)
    );
    let jump = {
        let view = view.clone();
        timed(window, cx, move |_, cx| {
            view.update(cx, |view, cx| view.move_by(isize::MAX / 2, cx))
        })
    };
    println!(
        "a jump to the last commit, frame {:.2} ms",
        jump.as_secs_f64() * 1000.
    );
    let scrolled = resident();

    // Annotate the file.
    cx.update(|_| run(app, "editor.open-file", vec![Argument::new("path", file)]));
    pause(cx, 500).await;
    // The window is inactive and gets no frames of the system: the first one of the file is drawn here.
    let opened = timed(window, cx, |_, _| {});
    pause(cx, 100).await;
    let next = timed(window, cx, |_, _| {});
    println!(
        "the first frame of {file}: {:.2} ms, the next one {:.2} ms",
        opened.as_secs_f64() * 1000.,
        next.as_secs_f64() * 1000.
    );
    let began = Instant::now();
    cx.update(|_| run(app, "editor.toggle-annotations", Vec::new()));
    let mut typing = Vec::new();
    let annotated = loop {
        let frame = timed(window, cx, |_, _| {});
        let shown = cx.update(|cx| {
            let tab = app.tabs.read(cx).tab(file).cloned();
            tab.is_some_and(|tab| !tab.read(cx).gutter_drawn().annotations.is_empty())
        });
        if shown {
            break began.elapsed();
        }
        typing.push(frame);
        assert!(began.elapsed() < Duration::from_secs(60), "no annotations");
        pause(cx, 2).await;
    };
    println!(
        "from Annotate of {file} to the frame with the column: {:.1} ms; frames meanwhile ({}), ms p50/p95/max: {}",
        annotated.as_secs_f64() * 1000.,
        typing.len(),
        percentiles(&mut typing)
    );
    println!(
        "memory, MiB: before {before:.0}, with the log {read:.0}, after the scroll {scrolled:.0}, with the column {:.0}",
        resident()
    );
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    cx.update(|_| run(app, TOGGLE, Vec::new()));
    // A taller window Git, as the user makes it with the focus in it: a frame first, for the focus.
    for _ in 0..16 {
        timed(app.window, cx, |_, _| {});
        pause(cx, 20).await;
        cx.update(|_| run(app, "ui.stretch-tool-window", Vec::new()));
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    while !log_view(app, cx).is_some_and(|view| cx.update(|cx| view.read(cx).is_done())) {
        assert!(Instant::now() < deadline, "the log was not read");
        pause(cx, 20).await;
    }
    // The first commit is selected, with its files.
    pause(cx, 500).await;
    picture(&out.join(format!("step-8-log-{theme}.png")), app.window, cx).await;

    cx.update(|_| {
        run(
            app,
            "editor.open-file",
            vec![Argument::new("path", "docs/plan.md")],
        )
    });
    pause(cx, 500).await;
    cx.update(|_| run(app, "editor.toggle-annotations", Vec::new()));
    pause(cx, 1_500).await;
    picture(
        &out.join(format!("step-8-blame-{theme}.png")),
        app.window,
        cx,
    )
    .await;

    cx.update(|_| run(app, UNSTASH, Vec::new()));
    pause(cx, 1_000).await;
    picture(
        &out.join(format!("step-8-stash-{theme}.png")),
        app.window,
        cx,
    )
    .await;
}

/// The pictures of the tabs of the window Git and of its console (UI-25): the log in front, then the console after a
/// checkout that git does and one it refuses because of a change of a file.
async fn console(app: &Application, project: &Path, theme: &str, out: &Path, cx: &mut AsyncApp) {
    cx.update(|_| run(app, TOGGLE, Vec::new()));
    for _ in 0..12 {
        timed(app.window, cx, |_, _| {});
        pause(cx, 20).await;
        cx.update(|_| run(app, "ui.stretch-tool-window", Vec::new()));
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    while !log_view(app, cx).is_some_and(|view| cx.update(|cx| view.read(cx).is_done())) {
        assert!(Instant::now() < deadline, "the log was not read");
        pause(cx, 20).await;
    }
    pause(cx, 500).await;
    frame(&out.join(format!("git-tabs-{theme}.png")), app.window, cx).await;

    let branch = |name: &str| vec![Argument::new("branch", format!("refs/heads/{name}"))];
    cx.update(|_| run(app, "git.checkout", branch("fix/cart")));
    pause(cx, 1_500).await;
    // A change git would lose: it refuses the checkout.
    // `src/greeting.ts` of `main` has a comment the branch does not have.
    let greeting = "export function greet(name: string): string {\n  return `Hi, ${name}`;\n}\n";
    std::fs::write(project.join("src/greeting.ts"), greeting).expect("the change");
    cx.update(|_| run(app, "git.checkout", branch("main")));
    pause(cx, 1_500).await;
    cx.update(|_| run(app, SHOW_CONSOLE, Vec::new()));
    pause(cx, 800).await;
    frame(
        &out.join(format!("git-console-{theme}.png")),
        app.window,
        cx,
    )
    .await;
}

/// The pictures of the bar of the filters of the log and of the panel of its commit (UI-26): the text "catalog" in the
/// field, the user Chen Wu and the last 7 days chosen; then the list of Date.
async fn filters(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    use webcyclone_builtin_git::log::commands::{
        CHOOSE_DATE, FILTER_AUTHOR, FILTER_DATE, FILTER_TEXT, FOCUS_SEARCH,
    };
    cx.update(|_| run(app, TOGGLE, Vec::new()));
    for _ in 0..12 {
        timed(app.window, cx, |_, _| {});
        pause(cx, 20).await;
        cx.update(|_| run(app, "ui.stretch-tool-window", Vec::new()));
    }
    let done = |cx: &mut AsyncApp| {
        log_view(app, cx).is_some_and(|view| cx.update(|cx| view.read(cx).is_done()))
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(cx) {
        assert!(Instant::now() < deadline, "the log was not read");
        pause(cx, 20).await;
    }
    let text = vec![Argument::new("text", "catalog")];
    cx.update(|_| run(app, FILTER_TEXT, text));
    let author = vec![Argument::new("author", "Chen Wu")];
    cx.update(|_| run(app, FILTER_AUTHOR, author));
    cx.update(|_| run(app, FILTER_DATE, vec![Argument::new("date", "7d")]));
    pause(cx, 500).await;
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(cx) {
        assert!(
            Instant::now() < deadline,
            "the log of the filters was not read"
        );
        pause(cx, 20).await;
    }
    // The field has the focus, with its text, as after typing.
    cx.update(|_| run(app, FOCUS_SEARCH, Vec::new()));
    pause(cx, 1_000).await;
    frame(
        &out.join(format!("log-filters-{theme}.png")),
        app.window,
        cx,
    )
    .await;
    if theme == "dark" {
        cx.update(|_| run(app, CHOOSE_DATE, Vec::new()));
        pause(cx, 1_000).await;
        frame(
            &out.join(format!("log-date-filter-{theme}.png")),
            app.window,
            cx,
        )
        .await;
    }
}

/// The frame of the renderer, drawn on purpose: the window is not on the screen.
async fn frame(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    for _ in 0..3 {
        let _ = cx.update(|cx| {
            cx.update_window(window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
        });
        pause(cx, 100).await;
    }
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

/// The picture of the window on the screen, by its id found by the PID of this process; else the frame of
/// the renderer.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    pause(cx, 300).await;
    let _ = std::fs::remove_file(file);
    let mut visible = false;
    for _ in 0..3 {
        visible = cx
            .update(|cx| {
                cx.update_window(window, |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                    window.is_visible()
                })
            })
            .unwrap_or(false);
        pause(cx, 100).await;
    }
    if let Some(id) = window_number().filter(|_| visible) {
        let taken = Command::new("screencapture")
            .args(["-x", "-o", "-l", &id])
            .arg(file)
            .status();
        let is_there = std::fs::metadata(file).is_ok_and(|meta| meta.len() > 0);
        if taken.is_ok_and(|status| status.success()) && is_there {
            println!("PICTURE {} window", file.display());
            return;
        }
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

/// The number of the window of this process on the screen.
fn window_number() -> Option<String> {
    let script = format!(
        "ObjC.import('CoreGraphics');\
         var list = ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0));\
         var found = [];\
         for (var i = 0; i < list.count; i++) {{\
           var w = list.objectAtIndex(i);\
           if (w.objectForKey('kCGWindowOwnerPID').js != {pid} || w.objectForKey('kCGWindowLayer').js != 0) continue;\
           found.push(String(w.objectForKey('kCGWindowNumber').js));\
         }}\
         found.join('\\n');",
        pid = std::process::id()
    );
    let found = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", &script])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&found.stdout).into_owned();
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}
