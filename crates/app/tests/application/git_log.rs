//! The window Git and the column of annotations with the real plugin git (GIT-6, step 8 of stage 3,
//! docs/decisions/0059): a real repository in the directory of the project, the keys of the core for tool
//! windows, the lists of the core for the filters, the tab of a difference of a file of a commit, and blame in
//! the editor beside the side of the core of step 4. The plugin reads git on threads of its own: these tests
//! allow the executor of GPUI to wait for them and wait in real time.

use std::{
    cell::Cell,
    path::Path,
    process::Command,
    sync::OnceLock,
    time::{Duration, Instant},
};

use gpui_kit::{
    Entity, MouseButton, TestAppContext,
    test::{TestEventExt as _, TestWindowExt as _},
};
use tempfile::TempDir;
use webcyclone_app::{PluginWithViews, RegisteredViews, Startup, register_views};
use webcyclone_builtin_git::{
    log::commands::{REFRESH, TOGGLE, WINDOW},
    views::{DiffView, GitWindow, LogView, log::Place},
};
use webcyclone_core::{
    Registry,
    api::{Host, Plugin},
};
use webcyclone_editor::TOGGLE_ANNOTATIONS;
use webcyclone_view_api::NativeViews;

use crate::support::{FILE, Profile, Running};

/// `git` with a configuration of the test, each commit a minute after the one before.
struct Git {
    home: TempDir,
    clock: Cell<i64>,
}

impl Git {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("gitconfig"),
            "[user]\n\tname = Tester\n\temail = tester@example.org\n[init]\n\tdefaultBranch = main\n\
             [core]\n\tautocrlf = false\n",
        )
        .unwrap();
        Self {
            home,
            clock: Cell::new(1_700_000_000),
        }
    }

    fn run(&self, directory: &Path, arguments: &[&str]) -> String {
        let home = self.home.path();
        self.clock.set(self.clock.get() + 60);
        let date = format!("@{} +0000", self.clock.get());
        let output = Command::new("git")
            .args(arguments)
            .current_dir(directory)
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .env("LC_ALL", "C")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("git is installed");
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn commit(&self, root: &Path, file: &str, text: &str, message: &str, author: &str) {
        std::fs::write(root.join(file), text).unwrap();
        self.run(root, &["add", file]);
        let name = format!("user.name={author}");
        self.run(root, &["-c", &name, "commit", "-q", "-m", message]);
    }
}

/// The configuration of the `git` of the test, for the runs of the plugin too.
static ENVIRONMENT: OnceLock<Vec<(String, String)>> = OnceLock::new();

/// The plugin git with the processes of the system: the other tests play the processes of the plugins with
/// views for the terminal, and `git` would not run (`played_shells`). Without the terminal.
fn git_with_views(host: Host) -> (Plugin, NativeViews) {
    let (plugin, git, views) = webcyclone_builtin_git::with_views(host);
    git.queue()
        .set_environment(ENVIRONMENT.get().cloned().unwrap_or_default());
    (plugin, views)
}

fn views_with_real_git(registry: &Registry, host: &Host) -> RegisteredViews {
    let git: PluginWithViews = ("git", git_with_views);
    register_views(registry, host, [git])
}

/// A project in a repository: [`FILE`] in three commits of two authors, a branch `side`.
fn repository(git: &Git) -> std::rc::Rc<Profile> {
    let profile = Profile::new();
    let root = profile.project();
    git.run(root, &["init", "-q", "-b", "main"]);
    git.run(root, &["add", "."]);
    git.run(root, &["commit", "-q", "-m", "first"]);
    git.commit(root, FILE, "let a;\nlet b;\nlet c;\n", "Три строки", "Анна");
    git.run(root, &["switch", "-q", "-c", "side"]);
    git.commit(root, "src/side.ts", "let s;\n", "side", "Tester");
    git.run(root, &["switch", "-q", "main"]);
    git.commit(
        root,
        FILE,
        "let a;\nlet B;\nlet c;\n",
        "Second line",
        "Boris",
    );
    profile
}

fn start(profile: &std::rc::Rc<Profile>, cx: &mut TestAppContext) -> Running {
    // The plugin reads git on threads of its own.
    cx.executor().allow_parking();
    profile.start(cx)
}

/// The same with the system `git` for the runs of the plugin, with the configuration of the test.
fn start_with_git(git: &Git, profile: &std::rc::Rc<Profile>, cx: &mut TestAppContext) -> Running {
    let home = git.home.path();
    let _ = ENVIRONMENT.set(vec![
        ("HOME".into(), home.to_str().unwrap().into()),
        ("XDG_CONFIG_HOME".into(), home.to_str().unwrap().into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        (
            "GIT_CONFIG_GLOBAL".into(),
            home.join("gitconfig").to_str().unwrap().into(),
        ),
    ]);
    cx.executor().allow_parking();
    let startup = Startup {
        register_plugins_with_views: views_with_real_git,
        ..profile.startup()
    };
    profile.start_with(startup, cx)
}

impl Running {
    fn log_view(&self) -> Option<Entity<LogView>> {
        self.cx.borrow().read(|cx| {
            let window = self.git_window_in(cx)?;
            Some(window.read(cx).log().clone())
        })
    }

    /// The view of the window Git: the log and the console are its tabs (UI-25).
    fn git_window_in(&self, cx: &gpui_kit::App) -> Option<Entity<GitWindow>> {
        let panel = self.app.main_window.read(cx).tool_window(WINDOW, cx)?;
        let view = panel.read(cx).native_view()?.view().clone();
        view.downcast().ok()
    }

    fn log<R>(&self, read: impl FnOnce(&LogView) -> R) -> R {
        let view = self.log_view().expect("the window Git is shown");
        self.cx.borrow().read(|cx| read(view.read(cx)))
    }

    fn wait_for_the_log(&self, what: &str, done: impl Fn(&Running) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.settle();
            if done(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{what} did not happen; the messages: {:?}",
                self.messages()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn place_in_the_log(&self) -> Option<Place> {
        let view = self.log_view()?;
        self.update(|window, cx| view.read(cx).place(window))
    }
}

/// GIT-6, UI-2: Git shows the window at the bottom with the focus: the log of every branch with the labels and
/// the graph, the first commit selected with its files; the keys of the core move in it, Enter goes to the files
/// and opens the difference of a file against the first parent of its commit.
#[gpui_kit::test]
fn git6_the_window_git_shows_the_log_and_the_files_of_a_commit(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&profile, cx);
    running.execute(TOGGLE, Vec::new());
    running.wait_for_the_log("the log", |running| running.log(LogView::is_done));
    assert!(running.context().contains("tool-window"));
    assert_eq!(running.place_in_the_log(), Some(Place::Log));
    running.log(|view| {
        assert_eq!(view.len(), 4);
        assert_eq!(view.row_text(0), "* [main] Second line — Boris");
        assert_eq!(view.row_text(1), "|* [side] side — Tester");
        assert_eq!(view.status(), "4 commits");
    });
    running.press("down down");
    running.wait_for_the_log("the commit", |running| {
        running.log(|view| !view.is_reading())
    });
    let second = git.run(profile.project(), &["rev-parse", "main~1"]);
    running.log(|view| {
        assert_eq!(view.selected(), Some(2));
        assert_eq!(
            view.selected_commit().map(|id| id.to_string()),
            Some(second.clone())
        );
        assert!(view.panel_text().contains("Анна"), "{}", view.panel_text());
    });
    running.press("enter");
    assert_eq!(running.place_in_the_log(), Some(Place::Files));
    running.press("enter");
    running.wait_for_the_log("the difference", |running| {
        running.update(|window, cx| {
            let tabs = webcyclone_ui::native_views::tabs(window, cx).into_iter();
            let mut views = tabs.filter_map(|tab| {
                tab.read(cx)
                    .view()
                    .view()
                    .clone()
                    .downcast::<DiffView>()
                    .ok()
            });
            views.any(|view| {
                !view.read(cx).is_loading() && view.read(cx).summary(cx).contains("Modified")
            })
        })
    });
}

/// GIT-6: Refresh reads the log again when a commit came from elsewhere: the selected commit stays selected; the
/// list of the filter of a branch has the branches, and the one chosen is read.
#[gpui_kit::test]
fn git6_refresh_and_the_filter_of_a_branch(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&profile, cx);
    running.execute(TOGGLE, Vec::new());
    running.wait_for_the_log("the log", |running| running.log(LogView::is_done));
    running.press("down");
    let selected = running.log(LogView::selected_commit);
    git.commit(
        profile.project(),
        "src/new.ts",
        "let n;\n",
        "From a terminal",
        "Tester",
    );
    running.execute(REFRESH, Vec::new());
    running.wait_for_the_log("the new commit", |running| {
        running.log(|view| view.is_done() && view.len() == 5)
    });
    running.log(|view| {
        assert_eq!(view.selected_commit(), selected);
        assert_eq!(view.selected(), Some(2));
    });
    running.update(|window, cx| window.click("log-branch", cx));
    let rows = || {
        running.update(|_, cx| {
            let list = running.app.main_window.read(cx).pick_list()?;
            Some(list.read(cx).rows())
        })
    };
    // The core asks the plugin for the items: "Loading…" until they come.
    running.wait_for_the_log("the list of the branches", |_| {
        rows().is_some_and(|rows| !rows.iter().any(|row| row.contains("Loading")))
    });
    let rows = rows().expect("the list of the branches");
    assert!(
        rows.iter().any(|row| row.contains("All Branches")),
        "{rows:?}"
    );
    assert!(rows.iter().any(|row| row.contains("side")), "{rows:?}");
    running.input_at_once("side");
    running.press("enter");
    running.wait_for_the_log("the commits of side", |running| {
        running.log(|view| {
            view.is_done() && view.filter().branch.as_deref() == Some("refs/heads/side")
        })
    });
    assert_eq!(running.log(LogView::len), 3);
}

/// GIT-6: a project without a repository: the window says so and reads nothing.
#[gpui_kit::test]
fn git6_a_project_without_a_repository_says_so(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.execute(TOGGLE, Vec::new());
    running.wait_for_the_log("the answer", |running| {
        running.log(|view| !view.is_reading())
    });
    running.log(|view| {
        assert_eq!(view.status(), "The project is not in a Git repository");
        assert_eq!(view.len(), 0);
    });
}

/// GIT-6: Annotate with the real plugin: the column has the authors and the dates of `git blame` of the lines of
/// HEAD; a click on an annotation shows the window Git with its commit selected.
#[gpui_kit::test]
fn git6_the_column_of_annotations_is_the_blame_of_git(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start_with_git(&git, &profile, cx);
    running.open_file(FILE);
    running.execute(TOGGLE_ANNOTATIONS, Vec::new());
    let tab = running.tab(FILE).expect("the file is open");
    let drawn = || {
        running.update(|window, cx| window.render_frame(cx));
        running.cx.borrow().read(|cx| tab.read(cx).gutter_drawn())
    };
    running.wait_for_the_log("the annotations", |_| drawn().annotations.len() == 3);
    let labels: Vec<String> = drawn()
        .annotations
        .iter()
        .map(|annotation| annotation.text.clone())
        .collect();
    // The first line is of the first commit, the second of HEAD, the third of the commit before it; the dates of
    // the commits of the test are in November 2023 in every time zone.
    assert_eq!(labels.len(), 3);
    assert!(
        labels[0].starts_with("2023-11-") && labels[0].ends_with("  Tester"),
        "{labels:?}"
    );
    assert!(labels[1].ends_with("  Boris"), "{labels:?}");
    assert!(labels[2].ends_with("  Анна"), "{labels:?}");

    // The third line is of the commit before HEAD.
    let at = drawn().annotations[2].bounds.center();
    running.update(|window, cx| window.pointer_move(at, None, cx));
    running.settle();
    running.update(|window, cx| {
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
    let before = git.run(profile.project(), &["rev-parse", "main~1"]);
    running.wait_for_the_log("the commit in the log", |running| {
        running.log_view().is_some()
            && running
                .log(|view| view.selected_commit().map(|id| id.to_string()) == Some(before.clone()))
    });
    assert_eq!(running.place_in_the_log(), Some(Place::Log));
}
