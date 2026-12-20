//! The tab of a difference in the application (GIT-3, step 5): `git.show-diff` on a real repository in the
//! directory of the project, with the real plugin git and its view, the documents of the core and the editor.
//! The plugin reads git on threads of its own (docs/decisions/0053): these tests allow the executor of GPUI to
//! wait for them and wait in real time.

use std::{
    path::Path,
    process::Command,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{Entity, TestAppContext};
use tempfile::TempDir;
use webcyclone_builtin_git::{
    diff::commands::{REVERT_DIFFERENCE, SHOW_DIFF},
    log::commands::WINDOW as LOG_WINDOW,
    views::{DiffView, GitWindow},
};
use webcyclone_core::api::commands::Argument;

use crate::support::{FILE, OTHER_FILE, Profile, Running};

/// The text of [`FILE`] in HEAD.
const HEAD: &str = "let a;\nlet b;\nlet c;\nlet d;\nlet e;\nlet f;\nlet g;\n";

/// `git` with a configuration of the test, not of the user.
struct Git {
    home: TempDir,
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
        Self { home }
    }

    fn run(&self, directory: &Path, arguments: &[&str]) {
        let home = self.home.path();
        let output = Command::new("git")
            .args(arguments)
            .current_dir(directory)
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
            .env("LC_ALL", "C")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("git is installed");
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
    }
}

/// A project in a repository whose HEAD has every file of the profile, [`FILE`] with [`HEAD`].
fn repository(git: &Git) -> Rc<Profile> {
    let profile = Profile::new();
    let root = profile.project();
    std::fs::write(root.join(FILE), HEAD).unwrap();
    git.run(root, &["init", "-q", "-b", "main"]);
    git.run(root, &["add", "."]);
    git.run(root, &["commit", "-q", "-m", "first"]);
    profile
}

/// The project is trusted, as the user said before.
fn trust(profile: &Profile) {
    let root = profile.project().canonicalize().unwrap();
    let config = profile.settings().parent().unwrap().to_owned();
    std::fs::create_dir_all(&config).unwrap();
    let text = format!("projects = [{:?}]\n", root.to_str().unwrap());
    std::fs::write(config.join("trusted-projects.toml"), text).unwrap();
}

fn start(profile: &Rc<Profile>, cx: &mut TestAppContext) -> Running {
    // The plugin reads git on threads of its own.
    cx.executor().allow_parking();
    profile.start(cx)
}

fn view(running: &Running) -> Option<Entity<DiffView>> {
    running.update(|window, cx| {
        let tabs = webcyclone_ui::native_views::tabs(window, cx).into_iter();
        let mut views = tabs.filter_map(|tab| tab.read(cx).view().view().clone().downcast().ok());
        views.next()
    })
}

/// What the tab shows, in a line (`DiffView::summary`).
fn summary(running: &Running) -> Option<String> {
    let view = view(running)?;
    Some(running.update(|_, cx| view.read(cx).summary(cx)))
}

fn wait_until(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        running.settle();
        if done(running) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what}: the tab is {:?}, the layout {}",
            summary(running),
            running.layout()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn shows(running: &Running, end: &str) -> bool {
    summary(running).is_some_and(|summary| summary.ends_with(end))
}

fn document(running: &Running, path: &str) -> Option<String> {
    let documents = running.documents().into_iter();
    let mut found = documents.filter(|(name, ..)| name == path);
    found.next().map(|(_, text, ..)| text)
}

/// GIT-3: Show Diff of the editor in front opens a tab of its file: the text of the document with the changes
/// that are not saved against HEAD, the focus in it; the tab follows the typing.
#[gpui_kit::test]
fn git3_show_diff_compares_the_document_with_head(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let running = start(&profile, cx);
    running.open_file(FILE);
    running.input_at_once("// mine\n");
    running.execute(SHOW_DIFF, Vec::new());
    wait_until(&running, "the difference", |running| {
        shows(running, "Modified -/1")
    });
    assert!(
        running
            .layout()
            .contains("git.diff:HEAD WORKING src/main.ts"),
        "{}",
        running.layout()
    );
    let context = running.context();
    assert!(context.contains("view"), "{context:?}");
    let view = view(&running).unwrap();
    let title = running.update(|_, cx| view.read(cx).title(cx));
    assert_eq!(title, "main.ts: HEAD vs Working Tree");
    // One change, as the reference says it at the right of the bar (found by the acceptance of stage 3: it said
    // "1 changes").
    let position = running.update(|_, cx| view.read(cx).differences_text());
    assert_eq!(position, "1 difference");

    // Typing in the editor: the tab reads the document again.
    running.open_file(FILE);
    running.input_at_once("let z;\n");
    wait_until(&running, "the typing", |running| {
        shows(running, "Modified -/1")
            && running.update(|_, cx| {
                let compared = view
                    .read(cx)
                    .compared()
                    .map(|compared| compared.sides.new.clone());
                compared.is_some_and(|new| {
                    matches!(&new.content, webcyclone_builtin_git::diff::Content::Bytes(bytes)
                        if bytes.starts_with(b"// mine\nlet z;\n"))
                })
            })
    });
}

/// GIT-3: the revert of a group of an open document is an edit of the document, one step of undo in its
/// editor; the tab then has no differences.
#[gpui_kit::test]
fn git3_a_revert_in_an_open_document_is_one_step_of_undo(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    // The document keeps its changes that are not saved: the revert edits the version it was compared with.
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    let running = start(&profile, cx);
    running.open_file(FILE);
    running.input_at_once("// mine\n");
    running.execute(SHOW_DIFF, Vec::new());
    wait_until(&running, "the difference", |running| {
        shows(running, "Modified -/1")
    });
    running.execute(REVERT_DIFFERENCE, Vec::new());
    wait_until(&running, "the revert", |running| {
        shows(running, "Unchanged -/0")
    });
    assert_eq!(document(&running, FILE).as_deref(), Some(HEAD));

    running.open_file(FILE);
    running.execute("editor.undo", Vec::new());
    assert_eq!(
        document(&running, FILE),
        Some(format!("// mine\n{HEAD}")),
        "one step of undo takes the revert back"
    );
    wait_until(&running, "the difference again", |running| {
        shows(running, "Modified -/1")
    });
}

/// GIT-3, SEC-2: a file that is not open is reverted on the disk, also in a project that is not trusted: it is
/// an edit of the user, not a run of a program. The tab follows the disk.
#[gpui_kit::test]
fn git3_sec2_a_file_that_is_not_open_is_reverted_on_the_disk(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let changed = HEAD.replace("let b;", "let B;").replace("let f;", "let F;");
    std::fs::write(profile.project().join(FILE), &changed).unwrap();
    let running = start(&profile, cx);
    assert!(!running.app.trust.is_trusted());
    running.execute(SHOW_DIFF, vec![Argument::new("path", FILE)]);
    wait_until(&running, "the difference", |running| {
        shows(running, "Modified -/2")
    });
    // The second group: the next difference twice.
    running.execute("git.next-difference", Vec::new());
    running.execute("git.next-difference", Vec::new());
    assert!(shows(&running, "Modified 2/2"), "{:?}", summary(&running));
    running.execute(REVERT_DIFFERENCE, Vec::new());
    let file = profile.project().join(FILE);
    let expected = HEAD.replace("let b;", "let B;");
    wait_until(&running, "the file on the disk", |_| {
        std::fs::read_to_string(&file).unwrap() == expected
    });
    wait_until(&running, "the tab", |running| {
        shows(running, "Modified -/1")
    });
    assert_eq!(document(&running, FILE), None, "not opened");
}

/// GIT-3: the tab follows another program that writes the file, and HEAD: after a commit there is nothing to
/// show.
#[gpui_kit::test]
fn git3_the_tab_follows_the_disk_and_head(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    std::fs::write(
        profile.project().join(FILE),
        HEAD.replace("let a;", "let A;"),
    )
    .unwrap();
    let running = start(&profile, cx);
    running.execute(SHOW_DIFF, vec![Argument::new("path", FILE)]);
    wait_until(&running, "the difference", |running| {
        shows(running, "Modified -/1")
    });
    let changed = HEAD.replace("let a;", "let A;").replace("let g;", "let G;");
    running.write(FILE, &changed);
    wait_until(&running, "the change on the disk", |running| {
        shows(running, "Modified -/2")
    });
    git.run(profile.project(), &["commit", "-q", "-am", "second"]);
    // The tests watch no disk: the core tells the plugin that it lost the events (`rescan`), and it reads the
    // repository again, HEAD with it.
    running.app.watcher.lost();
    wait_until(&running, "the new HEAD", |running| {
        shows(running, "Unchanged -/0")
    });
}

/// GIT-3: "Show Diff" of the panel of a change on the margin (`diff-command` of the provider): the file and the
/// line of the document, the tab at the group there.
#[gpui_kit::test]
fn git3_show_diff_at_a_line_of_the_margin(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let changed = HEAD.replace("let b;", "let B;").replace("let f;", "let F;");
    std::fs::write(profile.project().join(FILE), changed).unwrap();
    let running = start(&profile, cx);
    let provider = running
        .app
        .registry
        .all::<webcyclone_core::api::vcs::VcsProvider>();
    let provider = provider
        .iter()
        .find(|entry| entry.value.id == "git.repository");
    let command = provider.and_then(|provider| provider.value.diff_command.clone());
    assert_eq!(command.as_deref(), Some(SHOW_DIFF));
    let arguments = vec![Argument::new("path", FILE), Argument::new("line", 5_i64)];
    running.execute(SHOW_DIFF, arguments);
    wait_until(&running, "the group of line 6", |running| {
        shows(running, "Modified 2/2")
    });
}

/// GIT-1, GIT-3: "Show Diff" of the panel of a change on the margin, with the plugin git of the build as the
/// provider (docs/decisions/0054): the tab of the file, at the group of the change.
#[gpui_kit::test]
fn git3_show_diff_of_the_panel_of_a_change_on_the_margin(cx: &mut TestAppContext) {
    use gpui_kit::{
        MouseButton,
        test::{TestEventExt as _, TestWindowExt as _},
    };
    let git = Git::new();
    let profile = repository(&git);
    let changed = HEAD.replace("let b;", "let B;").replace("let f;", "let F;");
    std::fs::write(profile.project().join(FILE), changed).unwrap();
    let running = start(&profile, cx);
    running.open_file(FILE);
    let tab = running.tab(FILE).unwrap();
    let bars = |running: &Running| {
        running.update(|window, cx| {
            window.render_frame(cx);
            let drawn = tab.read(cx).gutter_drawn();
            drawn
                .bars
                .iter()
                .map(|bar| bar.bounds.center())
                .collect::<Vec<_>>()
        })
    };
    wait_until(&running, "the marks of the changes", |running| {
        bars(running).len() == 2
    });
    let at = bars(&running)[1];
    running.update(|window, cx| window.pointer_move(at, None, cx));
    running.settle();
    running.update(|window, cx| {
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
    running.settle();
    running.update(|window, cx| window.click(webcyclone_editor::gutter::SHOW_DIFF_ID, cx));
    wait_until(&running, "the tab at the second group", |running| {
        shows(running, "Modified 2/2")
    });
}

/// GIT-3: the lines of the tab are copied as the view of gpui-kit copies them: Cmd+A, Cmd+C.
#[gpui_kit::test]
fn git3_the_lines_of_the_tab_are_copied(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    std::fs::write(
        profile.project().join(FILE),
        HEAD.replace("let c;", "let C;"),
    )
    .unwrap();
    let running = start(&profile, cx);
    running.execute(SHOW_DIFF, vec![Argument::new("path", FILE)]);
    wait_until(&running, "the difference", |running| {
        shows(running, "Modified -/1")
    });
    running.press("cmd-a");
    running.press("cmd-c");
    let copied = running.clipboard().unwrap_or_default();
    assert!(copied.contains("let a;\n"), "{copied:?}");
    assert!(
        copied.contains("let C;") || copied.contains("let c;"),
        "{copied:?}"
    );
}

/// AR-4: Show Diff does not hold the main thread while git reads: with a filter of the repository that takes
/// 2 s (a trusted project), the tab is there at once and says that it compares, the editor takes keys, and the
/// difference comes later.
/// GIT-3, question 28 of docs/decisions/0050 (docs/decisions/0061): Show Diff in a project that is not in a
/// repository says so with a notification, as the other actions of git do, and opens no tab.
#[gpui_kit::test]
fn git3_show_diff_without_a_repository_is_a_notification_and_no_tab(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = start(&profile, cx);
    running.open_file(FILE);
    running.execute(SHOW_DIFF, Vec::new());
    let told = |running: &Running| {
        let shown = running.app.services.notifications.shown("en").into_iter();
        let mut found = shown.filter(|shown| shown.id == "git.no-repository-diff");
        found.next().map(|shown| shown.text)
    };
    wait_until(&running, "the notification", |running| {
        told(running).is_some()
    });
    assert_eq!(
        told(&running).as_deref(),
        Some("There is no difference to show: the project is not in a Git repository")
    );
    assert_eq!(summary(&running), None, "no tab");
}

#[gpui_kit::test]
fn ar4_show_diff_does_not_wait_for_git(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let root = profile.project().to_owned();
    let filter = root.join(".git/slow-filter");
    // Without the standard error of the test: a filter that ends after the test is no leak of it.
    std::fs::write(&filter, "#!/bin/sh\nexec 2>/dev/null\nsleep 2\ncat\n").unwrap();
    let mut permissions = std::fs::metadata(&filter).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(&filter, permissions).unwrap();
    git.run(
        &root,
        &["config", "filter.slow.smudge", filter.to_str().unwrap()],
    );
    git.run(&root, &["config", "filter.slow.clean", "cat"]);
    std::fs::write(root.join(".gitattributes"), "*.ts filter=slow\n").unwrap();
    std::fs::write(root.join(FILE), HEAD.replace("let a;", "let A;")).unwrap();
    trust(&profile);
    let running = start(&profile, cx);
    wait_until(&running, "the trust", |running| {
        running.app.trust.is_trusted()
    });

    // The steps of the test do not wait for the tab: what is seen is what the application does meanwhile.
    let without_waiting = WithoutWaiting::new();
    let began = Instant::now();
    running.execute(SHOW_DIFF, vec![Argument::new("path", FILE)]);
    let opened = began.elapsed();
    assert!(
        shows(&running, "loading"),
        "the tab is there at once and compares: {:?}",
        summary(&running)
    );
    assert!(opened < Duration::from_secs(1), "the tab took {opened:?}");
    running.open_file(OTHER_FILE);
    running.input_at_once("typed ");
    assert!(
        document(&running, OTHER_FILE)
            .unwrap()
            .starts_with("typed ")
    );
    assert!(shows(&running, "loading"), "{:?}", summary(&running));
    drop(without_waiting);
    wait_until(&running, "the difference", |running| {
        shows(running, "Modified -/1")
    });
    assert!(
        began.elapsed() >= Duration::from_secs(2),
        "{:?}",
        began.elapsed()
    );
}

// The place `Diff` of the acceptance scenario of stage 1 (`scenario.rs`, `support::Place`).

/// [`OTHER_FILE`] in HEAD of the repository of the place.
const OTHER_IN_HEAD: &str = "let o;\nlet p;\nlet q;\nlet r;\nlet s;\nlet t;\nlet u;\n";

/// The repository of the place `Diff`: made once by `git` in the directory of the temporary files of the
/// target and copied into the project of every place, which the scenario starts hundreds of times. Its
/// commit has fixed names and dates, so it is the same every time.
fn template() -> &'static Path {
    static TEMPLATE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    TEMPLATE.get_or_init(|| {
        let target = Path::new(env!("CARGO_TARGET_TMPDIR"));
        let done = target.join("diff-scenario-repository-1");
        if done.join(".git/HEAD").is_file() {
            return done;
        }
        std::fs::create_dir_all(target).unwrap();
        let work = tempfile::tempdir_in(target).unwrap();
        let file = work.path().join(OTHER_FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, OTHER_IN_HEAD).unwrap();
        let git = |arguments: &[&str]| {
            let output = Command::new("git")
                .args(arguments)
                .current_dir(work.path())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("HOME", work.path())
                .env("GIT_AUTHOR_NAME", "Tester")
                .env("GIT_AUTHOR_EMAIL", "tester@example.org")
                .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
                .env("GIT_COMMITTER_NAME", "Tester")
                .env("GIT_COMMITTER_EMAIL", "tester@example.org")
                .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
                .env_remove("GIT_DIR")
                .env_remove("GIT_INDEX_FILE")
                .output()
                .expect("git is installed");
            assert!(output.status.success(), "git {arguments:?}: {output:?}");
        };
        git(&["init", "-q", "--template=", "-b", "main"]);
        git(&["add", OTHER_FILE]);
        git(&["commit", "-q", "-m", "base"]);
        // Another process of the tests may have made it meanwhile: then its copy is the same.
        let _ = std::fs::rename(work.keep(), &done);
        done
    })
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &target),
            false => {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }
}

/// The project of the place `Diff` is a repository whose HEAD has [`OTHER_FILE`]; the file differs from it in
/// two groups.
pub fn make_the_repository_of_the_place(profile: &Profile) {
    copy(&template().join(".git"), &profile.project().join(".git"));
    let changed = OTHER_IN_HEAD
        .replace("let p;", "let P;")
        .replace("let t;", "let T;");
    std::fs::write(profile.project().join(OTHER_FILE), changed).unwrap();
}

/// Shows the difference of a file, with the focus, and waits until it is compared (or says why it is not).
pub fn show_the_difference(running: &Running, path: &str) {
    running.execute(SHOW_DIFF, vec![Argument::new("path", path)]);
    wait_until(running, "the difference of the place", |running| {
        view(running).is_some_and(|view| running.update(|_, cx| !view.read(cx).is_loading()))
    });
}

thread_local! {
    /// Whether the steps of a test wait for the tabs of differences: not in a test of AR-4, which shows that the
    /// application does not wait for them.
    static WAITS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// The steps of a test do not wait for the tabs of differences while it lives.
struct WithoutWaiting;

impl WithoutWaiting {
    fn new() -> Self {
        WAITS.set(false);
        Self
    }
}

impl Drop for WithoutWaiting {
    fn drop(&mut self) {
        WAITS.set(true);
    }
}

/// What the window Git reads, if it is shown.
fn log_busy(running: &Running) -> Option<Vec<&'static str>> {
    running.cx.borrow().read(|cx| {
        let panel = running
            .app
            .main_window
            .read(cx)
            .tool_window(LOG_WINDOW, cx)?;
        let view = panel.read(cx).native_view()?.view().clone();
        // The log is a tab of the window (UI-25).
        let window = view.downcast::<GitWindow>().ok()?;
        let view = window.read(cx).log().clone();
        Some(view.read(cx).busy())
    })
}

/// Waits until no tab of a difference reads, the window Git does not read (step 8), and no operation of git runs
/// (its status item, step 7): the plugin works with git on threads of its own, which the executor of the test
/// does not wait for. Every way to run an action ends here, so they all see the same.
pub fn wait_for_the_differences(running: &Running) {
    if !WAITS.get() {
        return;
    }
    let busy = |running: &Running| {
        if !running.window_is_open() {
            return false;
        }
        let items = running.app.services.status_items.items("en");
        let operation = items.iter().any(|item| item.id == "git.operation");
        // The window Git, while it reads the log or a commit (step 8).
        let log = running.cx.borrow().read(|cx| {
            let panel = running.app.main_window.read(cx).tool_window(LOG_WINDOW, cx);
            let view = panel
                .and_then(|panel| panel.read(cx).native_view().map(|view| view.view().clone()));
            let view = view.and_then(|view| view.downcast::<GitWindow>().ok());
            let view = view.map(|window| window.read(cx).log().clone());
            view.is_some_and(|view| view.read(cx).is_reading())
        });
        operation
            || log
            // The window Commit reads the changes (step 6).
            || crate::commit::is_loading(running)
            || running.update(|window, cx| {
                let tabs = webcyclone_ui::native_views::tabs(window, cx).into_iter();
                let mut views = tabs.filter_map(|tab| {
                    tab.read(cx)
                        .view()
                        .view()
                        .clone()
                        .downcast::<DiffView>()
                        .ok()
                });
                views.any(|view| view.read(cx).is_reading())
            })
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    while busy(running) {
        assert!(
            Instant::now() < deadline,
            "git works for 20 s; the window Git reads {:?}",
            log_busy(running)
        );
        std::thread::sleep(Duration::from_millis(2));
        running.cx.borrow().run_until_parked();
    }
}

/// What the tabs of differences show, for `State`.
pub fn summaries(running: &Running) -> Vec<String> {
    running.update(|window, cx| {
        let tabs = webcyclone_ui::native_views::tabs(window, cx).into_iter();
        let views = tabs.filter_map(|tab| {
            tab.read(cx)
                .view()
                .view()
                .clone()
                .downcast::<DiffView>()
                .ok()
        });
        views.map(|view| view.read(cx).summary(cx)).collect()
    })
}

/// UI-28, decision 62 of the plan of step 6b: the difference of a file of the window Commit goes to the other files of
/// the window in the same tab — by the button of the bar, by the keys of the data (Ctrl+Shift+Right and Left on macOS)
/// and from Find Action, which offers only the way that has a file; the title follows; the window opening a file again
/// brings the same tab with that file.
#[gpui_kit::test]
fn ui28_the_files_of_the_window_commit_from_the_bar_the_keys_and_find_action(
    cx: &mut TestAppContext,
) {
    use webcyclone_builtin_git::diff::commands::{NEXT_FILE, PREVIOUS_FILE};

    let git = Git::new();
    let profile = Profile::new();
    let root = profile.project().to_owned();
    std::fs::write(root.join(FILE), HEAD).unwrap();
    std::fs::write(root.join(OTHER_FILE), HEAD).unwrap();
    git.run(&root, &["init", "-q", "-b", "main"]);
    git.run(&root, &["add", "."]);
    git.run(&root, &["commit", "-q", "-m", "first"]);
    std::fs::write(root.join(FILE), HEAD.replace("let b;", "let B;")).unwrap();
    std::fs::write(root.join(OTHER_FILE), HEAD.replace("let f;", "let F;")).unwrap();
    let running = start(&profile, cx);
    running.execute("git.toggle-commit-window", Vec::new());
    // The window knows both changes; its difference opens for the first one.
    wait_until(&running, "the difference of the first file", |running| {
        running.execute("git.show-commit-diff", Vec::new());
        summary(running).is_some_and(|summary| summary.contains(" file 1/2 Modified"))
    });
    let tabs = |running: &Running| summaries(running).len();
    let at = |running: &Running, file: usize| {
        summary(running)
            .is_some_and(|summary| summary.contains(&format!(" file {file}/2 Modified")))
    };
    let title = |running: &Running| {
        let view = view(running).unwrap();
        running.update(|_, cx| view.read(cx).title(cx).to_string())
    };
    assert!(
        summary(&running)
            .unwrap()
            .starts_with("commit HEAD WORKING src/main.ts"),
        "{:?}",
        summary(&running)
    );
    // Find Action finds both and can run the next file only: the previous one is grey, as an action that is not
    // available where the focus is.
    let offered = |running: &Running, title: &str| {
        let catalog = running.app.runner.catalog();
        let actions = catalog.actions(&running.context(), "en").into_iter();
        let available = actions
            .filter(|action| action.title == title)
            .any(|action| action.is_available);
        running.open_palette();
        running.input_at_once(title);
        let found = running.found();
        running.press("escape");
        assert!(found.iter().any(|found| found == title), "{found:?}");
        available
    };
    assert!(offered(&running, "Compare Next File"));
    assert!(!offered(&running, "Compare Previous File"));

    // The keys of the data.
    running.press_shortcut(NEXT_FILE);
    wait_until(&running, "the second file", |running| at(running, 2));
    assert!(summary(&running).unwrap().contains("src/other.ts"));
    assert_eq!(title(&running), "other.ts: HEAD vs Working Tree");
    assert_eq!(tabs(&running), 1, "the same tab");
    assert!(!offered(&running, "Compare Next File"));
    running.press_shortcut(PREVIOUS_FILE);
    wait_until(&running, "the first file again", |running| at(running, 1));

    // The button of the bar.
    running.update(|window, cx| {
        use gpui_kit::test::TestWindowExt as _;
        window.render_frame(cx);
        window.click("git.diff-next-file", cx);
    });
    wait_until(&running, "the second file by the button", |running| {
        at(running, 2)
    });

    // Find Action.
    running.open_palette();
    running.input_at_once("Compare Previous File");
    running.press("enter");
    wait_until(&running, "the first file from Find Action", |running| {
        at(running, 1)
    });

    // The window opens the second file again: the tab that shows it; then the first one: the same tab goes back.
    running.press_shortcut(NEXT_FILE);
    wait_until(&running, "the second file", |running| at(running, 2));
    running.execute("git.show-commit-diff", Vec::new());
    running.settle();
    assert_eq!(tabs(&running), 1, "{:?}", summaries(&running));
    wait_until(&running, "the first file opened again", |running| {
        at(running, 1) && summary(running).is_some_and(|summary| summary.contains("src/main.ts"))
    });
    assert_eq!(tabs(&running), 1, "{:?}", summaries(&running));
    assert_eq!(title(&running), "main.ts: HEAD vs Working Tree");
}

/// UI-28: Jump to Source (F4) opens the working file in the editor at the first line of the current difference.
#[gpui_kit::test]
fn ui28_jump_to_source_opens_the_working_file_at_the_line_of_the_difference(
    cx: &mut TestAppContext,
) {
    use webcyclone_builtin_git::diff::commands::JUMP_TO_SOURCE;

    let git = Git::new();
    let profile = repository(&git);
    let changed = HEAD.replace("let b;", "let B;").replace("let f;", "let F;");
    std::fs::write(profile.project().join(FILE), &changed).unwrap();
    let running = start(&profile, cx);
    running.execute(SHOW_DIFF, vec![Argument::new("path", FILE)]);
    wait_until(&running, "the difference", |running| {
        shows(running, "Modified -/2")
    });
    running.execute("git.next-difference", Vec::new());
    running.execute("git.next-difference", Vec::new());
    assert_eq!(running.shortcut(JUMP_TO_SOURCE).to_string(), "f4");
    running.press_shortcut(JUMP_TO_SOURCE);
    wait_until(&running, "the editor at the line", |running| {
        running.place()
            == Some((
                FILE.to_owned(),
                "let a;\nlet b;\nlet c;\nlet d;\nlet e;\n".len(),
            ))
    });
    assert!(
        running.layout().contains("src/main.ts"),
        "{}",
        running.layout()
    );
}

/// UI-28, decision 65 of the plan of step 6b: Revert Difference has the keys of Apply Left Side of the data — ⌃⌘→ on
/// macOS — and they take the current change of the working file back.
#[gpui_kit::test]
fn ui28_revert_difference_by_the_keys_of_the_data(cx: &mut TestAppContext) {
    let git = Git::new();
    let profile = repository(&git);
    let changed = HEAD.replace("let b;", "let B;").replace("let f;", "let F;");
    std::fs::write(profile.project().join(FILE), &changed).unwrap();
    // A line spacing of the person: the lines of the editor are not as high as the rows of gpui-kit.
    std::fs::write(profile.settings(), "[editor]\nline-spacing = 2\n").unwrap();
    let running = start(&profile, cx);
    running.execute(SHOW_DIFF, vec![Argument::new("path", FILE)]);
    wait_until(&running, "the difference", |running| {
        shows(running, "Modified -/2")
    });
    assert_eq!(
        running.shortcut(REVERT_DIFFERENCE).to_string(),
        "ctrl-cmd-right"
    );
    // The rows are as high as the lines of the editor (docs/decisions/0141, 0154).
    let (row, line) = running.update(|window, cx| {
        use gpui_kit::test::TestWindowExt as _;
        window.render_frame(cx);
        let row = window.find_all(("line", 0usize))[0].bounds().size.height;
        (row, webcyclone_ui::code_line_height(window, cx))
    });
    assert_eq!(Some(row), line);
    let standard = running.update(|window, cx| {
        let size = gpui_kit::component::ActiveTheme::theme(cx).mono_font_size;
        window.rem_size() * (f32::from(size) / 16.) * 1.6
    });
    assert!(
        (row - standard).abs() > gpui_kit::px(1.),
        "{row:?} {standard:?}"
    );
    running.execute("git.next-difference", Vec::new());
    running.execute("git.next-difference", Vec::new());
    running.press_shortcut(REVERT_DIFFERENCE);
    let file = profile.project().join(FILE);
    let expected = HEAD.replace("let b;", "let B;");
    wait_until(&running, "the file on the disk", |_| {
        std::fs::read_to_string(&file).unwrap() == expected
    });
}
