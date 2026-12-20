//! The acceptance of stage 3, criterion 2 of `docs/plans/stage-3.md` ("Цель и приёмка", "Как проверяются критерии
//! приёмки"): change two files, commit one group of one of them, make a new branch, push it — without a terminal,
//! only with the keys of the user (the shortcuts of step 11, `docs/decisions/0061`) and the commands of Find
//! Action where there is no shortcut. The plugin `git` with its views, the system `git` of the test with a
//! configuration of its own, a local bare repository instead of a server (GIT-1…GIT-5, UI-1, UI-4).
//!
//! At the end the commit (`git show`), the real index and the working tree (`git status --porcelain`: what was
//! not chosen stays changed and out of the index), the branch and its upstream, the reference of the bare
//! repository and the notifications, which name where the push went.
//!
//! The same scenario in the real window: `crates/app/examples/acceptance_3`.

use std::{
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use gpui_kit::{
    Role, TestAppContext,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_app::{RegisteredViews, Startup, register_views};
use webcyclone_builtin_git::Git;
use webcyclone_core::{Registry, api::Host};
use webcyclone_editor::{GO_TO_LINE, SAVE_ALL};
use webcyclone_ui::search::{GO_TO_FILE, SEARCH_EVERYWHERE_ID};

use crate::support::{Profile, Running};

/// The configuration of the `git` of the test, for the runs of the plugin too; and the plugin, once made.
static ENVIRONMENT: OnceLock<Vec<(String, String)>> = OnceLock::new();
static GIT: OnceLock<Arc<Git>> = OnceLock::new();

fn git_of_the_test(
    host: Host,
) -> (
    webcyclone_core::api::Plugin,
    webcyclone_view_api::NativeViews,
) {
    let (plugin, git, views) = webcyclone_builtin_git::with_views(host);
    git.queue()
        .set_environment(ENVIRONMENT.get().cloned().unwrap_or_default());
    let _ = GIT.set(git);
    (plugin, views)
}

fn with_git_views(registry: &Registry, host: &Host) -> RegisteredViews {
    register_views(registry, host, [("git", git_of_the_test as _)])
}

fn plugin() -> &'static Arc<Git> {
    GIT.get().expect("the plugin is made")
}

/// `git` of the test in `directory`; the test fails when it fails.
fn git(directory: &Path, arguments: &[&str]) -> String {
    let mut command = Command::new("git");
    command
        .args(arguments)
        .current_dir(directory)
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE");
    for (name, value) in ENVIRONMENT.get().unwrap() {
        command.env(name, value);
    }
    let output = command.output().expect("git is installed");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned()
}

const MAIN: &str = "src/main.ts";
/// The file with the two groups, one of which is committed: a Cyrillic name.
const SHAPES: &str = "src/фигуры.ts";
const MAIN_TEXT: &str = "import { площадь } from \"./фигуры\";\n\nconsole.log(площадь(2));\n";
const SHAPES_TEXT: &str = "export function площадь(сторона: number): number {\n  return сторона * сторона;\n}\n\n\
export function периметр(сторона: number): number {\n  return 4 * сторона;\n}\n\n\
export const единица = \"см\";\n";
/// The branch the scenario makes and pushes.
const BRANCH: &str = "feature/приёмка";

/// A trusted project in a repository with [`MAIN`] and [`SHAPES`], whose `main` tracks `main` of a bare repository.
fn repository(cx: &mut TestAppContext) -> (Rc<Profile>, Running, tempfile::TempDir, PathBuf) {
    // The processes of git and the threads of the plugin wake the tasks of the test.
    cx.executor().allow_parking();
    let profile = Profile::new();
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("gitconfig");
    std::fs::write(
        &config,
        "[user]\n\tname = Tester\n\temail = tester@example.org\n[init]\n\tdefaultBranch = main\n\
         [core]\n\tautocrlf = false\n",
    )
    .unwrap();
    let home_path = home.path().to_str().unwrap().to_owned();
    let _ = ENVIRONMENT.set(vec![
        ("HOME".into(), home_path.clone()),
        ("XDG_CONFIG_HOME".into(), home_path),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ("GIT_CONFIG_GLOBAL".into(), config.to_str().unwrap().into()),
    ]);
    let root = profile.project().to_owned();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join(MAIN), MAIN_TEXT).unwrap();
    std::fs::write(root.join(SHAPES), SHAPES_TEXT).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "first"]);
    let origin = home.path().join("origin.git");
    git(
        home.path(),
        &[
            "clone",
            "-q",
            "--bare",
            root.to_str().unwrap(),
            origin.to_str().unwrap(),
        ],
    );
    git(
        &root,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    git(&root, &["fetch", "-q", "origin"]);
    git(
        &root,
        &["branch", "-q", "--set-upstream-to=origin/main", "main"],
    );
    let startup = Startup {
        register_plugins_with_views: with_git_views,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.app.trust.set(true);
    (profile, running, home, origin)
}

fn wait_until(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        running.settle();
        if done(running) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "{what} did not happen; the changes are {:?}, the window Commit says {:?}, the differences {:?}, \
         the notifications {:?}, the last error of the plugin {:?}, the keys {:?}",
        changes(running),
        crate::commit::summary(running),
        crate::diff::summaries(running),
        notifications(running),
        GIT.get().and_then(|git| git.last_error()),
        running.context()
    );
}

fn changes(_: &Running) -> Vec<String> {
    let Some(git) = GIT.get() else {
        return Vec::new();
    };
    let state = git.commit().lock();
    let changes = state.tree.iter().flat_map(|tree| tree.changes().iter());
    changes
        .map(|change| format!("{} {:?}", change.in_project, change.kind))
        .collect()
}

fn notifications(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.shown("en").into_iter();
    shown
        .map(|shown| format!("{}: {}", shown.id, shown.text))
        .collect()
}

fn status_item(running: &Running, id: &str) -> Option<String> {
    let items = running.app.services.status_items.items("en").into_iter();
    items
        .into_iter()
        .find(|item| item.id == id)
        .map(|item| item.text)
}

/// The rows of Search Everywhere that are seen.
fn found(running: &Running) -> Vec<String> {
    running.update(|window, _| {
        if window.try_find(SEARCH_EVERYWHERE_ID).is_none() {
            return Vec::new();
        }
        let palette = window.within(SEARCH_EVERYWHERE_ID);
        let mut rows = palette.find_all_by_role(Role::ListBoxOption);
        rows.retain(ElementSnapshot::visible);
        rows.iter()
            .map(|row| row.label().unwrap_or_default().to_owned())
            .collect()
    })
}

/// Opens a file by Go to File, as the user does: the shortcut, a part of its name, Enter.
fn go_to_file(running: &Running, name: &str) {
    running.press_shortcut(GO_TO_FILE);
    running.input_at_once(name);
    wait_until(running, "Go to File finds the file", |running| {
        found(running)
            .first()
            .is_some_and(|found| found.contains(name))
    });
    running.press("enter");
}

/// Puts the caret at the end of a line (from 1) by Go to Line and End.
fn go_to_the_end_of_line(running: &Running, line: usize) {
    running.press_shortcut(GO_TO_LINE);
    running.input_at_once(&line.to_string());
    running.press("enter");
    running.press("end");
}

/// GIT-1, GIT-2, GIT-3, GIT-4, GIT-5, UI-1, UI-4: the acceptance scenario of stage 3 with the keys of the user.
#[gpui_kit::test]
fn git2_git3_git4_git5_ui4_acceptance_two_files_one_group_a_new_branch_and_its_push(
    cx: &mut TestAppContext,
) {
    let (profile, running, _home, origin) = repository(cx);
    let root = profile.project().to_owned();
    wait_until(&running, "the repository is found", |_| {
        GIT.get().is_some_and(|git| git.target().is_some())
    });

    // Two files changed in the editor: two groups apart in the one with the Cyrillic name, one in the other.
    go_to_file(&running, "фигуры");
    go_to_the_end_of_line(&running, 2);
    running.input_at_once(" // площадь квадрата");
    go_to_the_end_of_line(&running, 9);
    running.input_at_once(" // единица длины");
    running.press_shortcut(SAVE_ALL);
    go_to_file(&running, "main.ts");
    go_to_the_end_of_line(&running, 3);
    running.input_at_once(" // отладка");
    running.press_shortcut(SAVE_ALL);
    // The watcher of the system tells what was written; the one of the test is told so.
    for path in [SHAPES, MAIN] {
        running.app.watcher.saw(&root.join(path), false);
    }
    wait_until(
        &running,
        "the window Commit knows both changes",
        |running| changes(running) == [format!("{MAIN} Modified"), format!("{SHAPES} Modified")],
    );

    // The window Commit (Cmd+0): Changes, main.ts, фигуры.ts — the list without directories (UI-27). main.ts out of
    // the commit whole (Space).
    running.press_shortcut(webcyclone_builtin_git::commit::TOGGLE_WINDOW);
    wait_until(&running, "the window shows the changes", |running| {
        crate::commit::summary(running).is_some_and(|summary| summary.starts_with("2 of"))
    });
    running.press("down down");
    assert_eq!(
        plugin().commit().lock().cursor.as_deref(),
        Some("file:src/main.ts")
    );
    running.press("space");
    running.press("down");
    let summary = crate::commit::summary(&running);
    assert_eq!(
        summary.as_deref(),
        Some("1 of 2 chosen at \"file:src/фигуры.ts\""),
        "main.ts out, the cursor on фигуры.ts"
    );
    // Its difference with a flag for each group (Cmd+D); the second group out: F7 goes to the first, then the
    // second, Space leaves it out.
    running.press_shortcut(webcyclone_builtin_git::commit::SHOW_COMMIT_DIFF);
    wait_until(
        &running,
        "the difference of the change with its flags",
        |running| {
            crate::diff::summaries(running)
                .iter()
                .any(|summary| summary.starts_with("commit ") && summary.ends_with("chosen 2"))
        },
    );
    running.press("f7 f7 space");
    assert_eq!(
        crate::diff::summaries(&running),
        ["commit HEAD WORKING src/фигуры.ts split file 2/2 Modified 2/2 chosen 1"],
        "the second group of фигуры.ts is out"
    );

    // Back in the window (Cmd+0), Tab to the message, the message, Commit (Cmd+K).
    running.press_shortcut(webcyclone_builtin_git::commit::TOGGLE_WINDOW);
    running.press("tab");
    assert!(
        running.context().contains("Input"),
        "the message: {:?}",
        running.context()
    );
    running.input_at_once("Площадь: подпись строки");
    running.press_shortcut(webcyclone_builtin_git::commit::COMMIT);
    wait_until(&running, "the commit", |running| {
        notifications(running)
            .iter()
            .any(|told| told.starts_with("git.committed: Committed "))
    });
    let head = git(&root, &["rev-parse", "--short", "HEAD"]);
    assert!(
        notifications(&running).contains(&format!(
            "git.committed: Committed {head}: Площадь: подпись строки"
        )),
        "{:?}",
        notifications(&running)
    );

    // A new branch (Alt+Cmd+N): its name typed into the question, Enter; it becomes the current one.
    running.press_shortcut("git.new-branch");
    running.input_at_once(BRANCH);
    running.press("enter");
    wait_until(&running, "the new branch is the current one", |running| {
        status_item(running, "git.branch").as_deref() == Some(BRANCH)
    });

    // Push (Cmd+Shift+K): the new branch goes to its own name on the server and becomes its upstream.
    running.press_shortcut("git.push");
    let pushed = format!(
        "git.pushed-new: Pushed {BRANCH} to the new branch origin/{BRANCH}, which is its upstream from now on"
    );
    wait_until(&running, "the push", |running| {
        notifications(running).contains(&pushed)
    });

    // What git says now.
    assert_eq!(
        git(
            &root,
            &[
                "-c",
                "core.quotepath=false",
                "show",
                "--format=%s",
                "--name-only",
                "HEAD"
            ]
        ),
        format!("Площадь: подпись строки\n\n{SHAPES}"),
        "one file in the commit"
    );
    assert_eq!(
        git(&root, &["show", "HEAD:src/фигуры.ts"]),
        SHAPES_TEXT
            .replace(
                "сторона * сторона;",
                "сторона * сторона; // площадь квадрата"
            )
            .trim_end(),
        "exactly the first group"
    );
    assert_eq!(
        git(
            &root,
            &["-c", "core.quotepath=false", "status", "--porcelain"]
        ),
        format!(" M {MAIN}\n M {SHAPES}"),
        "what was not chosen stays changed on the disk and out of the index"
    );
    assert!(
        std::fs::read_to_string(root.join(SHAPES))
            .unwrap()
            .contains("\"см\"; // единица длины"),
        "the second group stays in the file"
    );
    assert_eq!(git(&root, &["rev-parse", "--abbrev-ref", "HEAD"]), BRANCH);
    assert_eq!(
        git(&root, &["rev-parse", "--abbrev-ref", "@{upstream}"]),
        format!("origin/{BRANCH}"),
        "the upstream of the branch is its branch on the server"
    );
    assert_eq!(
        git(&origin, &["rev-parse", &format!("refs/heads/{BRANCH}")]),
        git(&root, &["rev-parse", "HEAD"]),
        "the server has the commit on the branch"
    );
    assert_eq!(
        git(&origin, &["rev-parse", "refs/heads/main"]),
        git(&root, &["rev-parse", "HEAD~1"]),
        "main of the server is as it was"
    );
    assert_eq!(
        plugin().last_error(),
        None,
        "the plugin read everything it tried"
    );
}
