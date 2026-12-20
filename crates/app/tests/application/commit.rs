//! The window Commit in the application (GIT-2, step 6 of stage 3, docs/decisions/0058): the documents of the
//! chosen files are saved before git reads them, the others are not; the window with the keys of the core, the
//! difference of a file with the flags of its groups, the flags of the tree and of the difference agree, the
//! button commits. With the plugin `git` and its views, and the system `git` of the test with a configuration of
//! its own for the runs of the plugin. And what the scenario of acceptance reads of the window.

use std::{
    path::Path,
    process::Command,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::Duration,
};

use gpui_kit::{Entity, TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{RegisteredViews, Startup, register_views};
use webcyclone_builtin_git::{
    Git,
    commit::{Check, Said, WINDOW},
    views::{CommitView, CommitWindow, DiffView},
};
use webcyclone_core::{Registry, api::Host};
use webcyclone_ui::tool_window_element_id;

use crate::support::{FILE, OTHER_FILE, Profile, Running};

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

pub(crate) fn with_git_views(registry: &Registry, host: &Host) -> RegisteredViews {
    register_views(registry, host, [("git", git_of_the_test as _)])
}

pub(crate) fn git(root: &Path, arguments: &[&str]) -> String {
    let mut command = Command::new("git");
    command
        .args(arguments)
        .current_dir(root)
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
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A trusted project in a repository whose HEAD has the files of the profile, [`FILE`] with `head`.
pub(crate) fn repository(
    head: &str,
    cx: &mut TestAppContext,
) -> (Rc<Profile>, Running, tempfile::TempDir) {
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
    std::fs::write(root.join(FILE), head).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "first"]);
    let startup = Startup {
        register_plugins_with_views: with_git_views,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.app.trust.set(true);
    (profile, running, home)
}

pub(crate) fn plugin() -> &'static Arc<Git> {
    GIT.get().expect("the plugin is made")
}

impl Running {
    /// Waits for the plugin: its processes and threads are real.
    pub(crate) fn wait_for_the_plugin(&self, what: &str, done: impl Fn(&Running) -> bool) {
        for _ in 0..4000 {
            self.settle();
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!(
            "{what} did not happen; the window Commit says {:?}, the changes are {:?}, the last error {:?}",
            self.commit_window(),
            self.known_changes(),
            plugin().last_error()
        );
    }

    /// The changes the plugin knows, `path kind`.
    pub(crate) fn known_changes(&self) -> Vec<String> {
        let state = plugin().commit().lock();
        let changes = state.tree.iter().flat_map(|tree| tree.changes().iter());
        changes
            .map(|change| format!("{} {:?}", change.in_project, change.kind))
            .collect()
    }

    fn document_of(&self, name: &str) -> (String, bool) {
        let documents = self.documents().into_iter();
        let mut found = documents.filter(|document| document.0 == name);
        let (_, text, modified, _) = found.next().expect("open");
        (text, modified)
    }

    fn committed(&self) -> bool {
        matches!(plugin().commit().lock().said, Some(Said::Committed { .. }))
    }
}

/// The view of the window Commit with its tabs, once it is made (UI-27).
pub fn window_view(running: &Running) -> Option<Entity<CommitWindow>> {
    let cx = running.cx.borrow();
    cx.read(|cx| {
        let panel = running.app.main_window.read(cx).tool_window(WINDOW, cx)?;
        let view = panel.read(cx).native_view()?.view().clone();
        view.downcast().ok()
    })
}

/// The view of the tab Commit, once the window is made.
pub fn view(running: &Running) -> Option<Entity<CommitView>> {
    let window = window_view(running)?;
    let cx = running.cx.borrow();
    Some(cx.read(|cx| window.read(cx).commit_tab().clone()))
}

/// What the window Commit shows, while it is shown: for `State`.
pub fn summary(running: &Running) -> Option<String> {
    let id = tool_window_element_id(WINDOW);
    let shown =
        running.update(|window, _| window.try_find(id).is_some_and(|panel| panel.visible()));
    let view = window_view(running).filter(|_| shown)?;
    let cx = running.cx.borrow();
    Some(cx.read(|cx| view.read(cx).describe(cx)))
}

/// Whether the window Commit is shown and still reads the changes: the steps of a test wait for it.
pub fn is_loading(running: &Running) -> bool {
    let Some(view) = view(running) else {
        return false;
    };
    let cx = running.cx.borrow();
    cx.read(|cx| view.read(cx).describe(cx).starts_with("loading"))
}

/// GIT-2: what the user sees is what is committed: a file changed on the disk and then in its document, whose
/// difference shows the text of the document, is saved first, and the commit has that text; a document of a
/// file that is not chosen keeps its changes unsaved (no "save all" before every operation, question 17 of
/// docs/decisions/0050).
#[gpui_kit::test]
fn git2_the_documents_of_the_chosen_files_are_saved_before_the_commit(cx: &mut TestAppContext) {
    let (profile, running, _home) = repository("let a;\n", cx);
    let root = profile.project().to_owned();
    std::fs::write(root.join(FILE), "let a1;\n").unwrap();
    running.app.watcher.saw(&root.join(FILE), false);
    std::fs::write(root.join(OTHER_FILE), "let o2;\n").unwrap();
    running.app.watcher.saw(&root.join(OTHER_FILE), false);
    running.open_file(FILE);
    running.type_text("// typed\n");
    running.open_file(OTHER_FILE);
    running.type_text("// not chosen\n");
    running.wait_for_the_plugin("the changes are known", |running| {
        running.known_changes() == ["src/main.ts Modified", "src/other.ts Modified"]
    });
    assert!(running.document_of(FILE).1, "the edit is not saved");
    plugin().commit().toggle(&format!("file:{OTHER_FILE}"));
    plugin().commit().set_message("Saved first".into());

    running.execute("git.commit", Vec::new());
    running.wait_for_the_plugin("the commit", Running::committed);
    assert_eq!(
        git(&root, &["show", "HEAD:src/main.ts"]),
        "// typed\nlet a1;\n",
        "the text of the editor"
    );
    assert_eq!(
        git(&root, &["show", "--format=", "--name-only", "HEAD"]),
        "src/main.ts\n"
    );
    assert!(!running.document_of(FILE).1, "saved");
    let (text, modified) = running.document_of(OTHER_FILE);
    assert_eq!(text, "// not chosen\nlet o2;\n");
    assert!(modified, "not chosen: not saved");
    assert_eq!(
        std::fs::read_to_string(root.join(OTHER_FILE)).unwrap(),
        "let o2;\n"
    );
}

/// GIT-2, UI-1: the keys of Show Diff of the reference (Cmd+D, `vcs.showDiff` of the data of OpenIDEA) show the
/// difference of the change under the cursor while the window Commit has the focus; elsewhere they are the ones
/// of `git.show-diff` (docs/decisions/0061). The scenario test has no place with that focus
/// (`PRESSED_ELSEWHERE`).
#[gpui_kit::test]
fn git2_ui1_the_keys_of_show_diff_in_the_window_commit_show_its_change(cx: &mut TestAppContext) {
    let (profile, running, _home) = repository(HEAD, cx);
    let root = profile.project().to_owned();
    std::fs::write(root.join(FILE), HEAD.replace("let a;", "let A;")).unwrap();
    running.app.watcher.saw(&root.join(FILE), false);
    running.wait_for_the_plugin("the changes are known", |running| {
        running.known_changes().first().map(String::as_str) == Some("src/main.ts Modified")
    });
    running.press_shortcut("git.toggle-commit-window");
    running.wait_for_the_plugin("the window shows the changes", |running| {
        summary(running).is_some_and(|summary| summary.starts_with("1 of"))
    });
    // Section, file: the list without directories (UI-27).
    running.press("down down");
    assert_eq!(
        plugin().commit().lock().cursor.as_deref(),
        Some("file:src/main.ts")
    );
    assert!(crate::diff::summaries(&running).is_empty());
    running.press("cmd-d");
    running.wait_for_the_plugin("the difference of the change", |running| {
        let summaries = crate::diff::summaries(running);
        summaries
            .iter()
            .any(|summary| summary.starts_with("commit "))
    });
}

/// The text of [`FILE`] in HEAD: two groups apart when the first and the last lines change.
const HEAD: &str = "let a;\nlet b;\nlet c;\nlet d;\nlet e;\nlet f;\nlet g;\nlet h;\n";

/// GIT-2, UI-2: the window shows the tree with the keys of the core (Down, Space, Enter); Enter shows the
/// difference of the file with a flag for each group; a group left out there makes the file partly checked in
/// the tree, and the tree checks it whole again; the message typed in the window and its button commit exactly
/// the chosen group.
#[gpui_kit::test]
fn git2_ui2_the_window_the_keys_and_the_flags_of_a_difference_agree(cx: &mut TestAppContext) {
    let (profile, running, _home) = repository(HEAD, cx);
    let root = profile.project().to_owned();
    std::fs::write(
        root.join(FILE),
        HEAD.replace("let a;", "let A;").replace("let h;", "let H;"),
    )
    .unwrap();
    running.app.watcher.saw(&root.join(FILE), false);
    running.wait_for_the_plugin("the changes are known", |running| {
        running.known_changes().first().map(String::as_str) == Some("src/main.ts Modified")
    });

    running.execute("git.toggle-commit-window", Vec::new());
    running.wait_for_the_plugin("the window shows the changes", |running| {
        summary(running).is_some_and(|summary| summary.starts_with("1 of"))
    });
    let shown = summary(&running).unwrap();
    assert!(shown.starts_with("1 of "), "{shown}");
    // Section, file: the list without directories (UI-27).
    running.press("down down");
    assert_eq!(
        plugin().commit().lock().cursor.as_deref(),
        Some("file:src/main.ts")
    );
    running.press("space");
    assert!(
        summary(&running).unwrap().starts_with("0 of "),
        "{:?}",
        summary(&running)
    );
    running.press("space");
    assert!(
        summary(&running).unwrap().starts_with("1 of "),
        "{:?}",
        summary(&running)
    );

    running.press("enter");
    running.wait_for_the_plugin("the difference with its flags", |running| {
        crate::diff::summaries(running)
            .iter()
            .any(|summary| summary.starts_with("commit ") && summary.ends_with("chosen 2"))
    });
    // A click on the flag of the first group leaves it out.
    let diff = running.update(|window, cx| {
        let tabs = webcyclone_ui::native_views::tabs(window, cx).into_iter();
        let mut views = tabs.filter_map(|tab| {
            tab.read(cx)
                .view()
                .view()
                .clone()
                .downcast::<DiffView>()
                .ok()
        });
        views.next().expect("the tab of the difference")
    });
    running.update(|window, cx| {
        window.render_frame(cx);
        window.click(("diff-choose", 0usize), cx);
    });
    running.settle();
    let groups = running.update(|_, cx| diff.read(cx).chosen_groups());
    assert_eq!(groups, Some(vec![false, true]));
    let check = |_: &Running| {
        let mut state = plugin().commit().lock();
        let rows = state.rows();
        let row = rows.rows.iter().find(|row| row.id == "file:src/main.ts");
        row.map(|row| row.check)
    };
    assert_eq!(check(&running), Some(Check::Partial), "the tree follows");

    // The message in the field of the window, and its button.
    let commit_view = view(&running).expect("the view of the window");
    let field = running.update(|_, cx| commit_view.read(cx).message_field().clone());
    running.update(|window, cx| {
        let focus = gpui_kit::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&focus, cx);
    });
    running.input_at_once("Only H");
    assert_eq!(plugin().commit().lock().message, "Only H");
    running.update(|window, cx| {
        window.render_frame(cx);
        window.click("commit-commit", cx);
    });
    running.wait_for_the_plugin("the commit", Running::committed);
    assert_eq!(
        git(&root, &["show", "HEAD:src/main.ts"]),
        HEAD.replace("let h;", "let H;"),
        "exactly the chosen group"
    );
    running.wait_for_the_plugin("the field is cleared", |running| {
        running.update(|_, cx| field.read(cx).value().is_empty())
    });
}
