//! UI-1, RUN-1 (finding 3 of the review C of stage 3, docs/decisions/0064): the keys of git with the focus in the
//! terminal. With the plugin `git` on a repository with an upstream on a bare one, its runs with a configuration of
//! the test, and the terminal with played shells.

use std::{path::Path, process::Command, sync::Arc, time::Duration};

use gpui_kit::TestAppContext;
use webcyclone_app::{RegisteredViews, Startup, register_views};
use webcyclone_core::{Registry, api::Host};

use crate::{
    played_shells::played,
    support::{FILE, Profile},
};

fn git(root: &Path, home: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .env("LC_ALL", "C")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .trim()
    .replace('\n', " | ")
}

thread_local! {
    static HOME: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}
static GIT: std::sync::OnceLock<Arc<webcyclone_builtin_git::Git>> = std::sync::OnceLock::new();

fn git_plugin(
    host: Host,
) -> (
    webcyclone_core::api::Plugin,
    webcyclone_view_api::NativeViews,
) {
    let (plugin, git, views) = webcyclone_builtin_git::with_views(host);
    let home = HOME.with(|home| home.borrow().clone()).unwrap();
    git.queue().set_environment(vec![
        ("HOME".into(), home.to_str().unwrap().into()),
        ("XDG_CONFIG_HOME".into(), home.to_str().unwrap().into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        (
            "GIT_CONFIG_GLOBAL".into(),
            home.join("gitconfig").to_str().unwrap().into(),
        ),
    ]);
    let _ = GIT.set(git);
    (plugin, views)
}

fn terminal_played(
    host: Host,
) -> (
    webcyclone_core::api::Plugin,
    webcyclone_view_api::NativeViews,
) {
    let host = Host {
        processes: Arc::new(played()),
        ..host
    };
    webcyclone_builtin_terminal::plugin(host)
}

fn git_and_terminal(registry: &Registry, host: &Host) -> RegisteredViews {
    register_views(
        registry,
        host,
        [("git", git_plugin as _), ("terminal", terminal_played as _)],
    )
}

/// UI-1, RUN-1, GIT-2 (finding 3 of the review C): Cmd+K, Clear of the terminals of macOS, and Alt+Cmd+K, their
/// Clear Scrollback, with the focus in the terminal and a message typed earlier in the window Commit: the terminal is
/// cleared, nothing is committed and nothing goes to the server; the shell gets only what was typed.
#[gpui_kit::test]
fn ui1_run1_cmd_k_in_the_terminal_clears_it_and_commits_nothing(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let profile = Profile::new();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("gitconfig"),
        "[user]\n\tname = Tester\n\temail = tester@example.org\n[init]\n\tdefaultBranch = main\n",
    )
    .unwrap();
    HOME.with(|cell| *cell.borrow_mut() = Some(home.path().to_owned()));
    let root = profile.project().to_owned();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    let origin = home.path().join("origin.git");
    git(&root, home.path(), &["init", "-q", "-b", "main"]);
    git(&root, home.path(), &["add", "."]);
    git(&root, home.path(), &["commit", "-q", "-m", "first"]);
    git(
        home.path(),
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
        home.path(),
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    git(&root, home.path(), &["fetch", "-q", "origin"]);
    git(
        &root,
        home.path(),
        &["branch", "-q", "--set-upstream-to", "origin/main"],
    );
    let file = root.join(FILE);
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("{text}// work in progress\n")).unwrap();
    let startup = Startup {
        register_plugins_with_views: git_and_terminal,
        ..profile.startup()
    };
    let running = profile.start_with(startup, cx);
    running.app.trust.set(true);
    running.app.watcher.saw(&file, false);
    let plugin = GIT.get().unwrap().clone();
    for _ in 0..4000 {
        running.settle();
        let known = plugin
            .commit()
            .lock()
            .tree
            .as_ref()
            .is_some_and(|tree| !tree.changes().is_empty());
        if known {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    plugin.commit().set_message("wip: half done".into());
    running.press("alt-f12");
    played().say("make\r\nok\r\n$ ");
    running.type_text("make test");
    let screen = |running: &crate::support::Running| running.terminal().unwrap_or_default();
    assert!(screen(&running).contains("ok"), "{}", screen(&running));
    for keys in ["cmd-k", "alt-cmd-k"] {
        running.press(keys);
        for _ in 0..200 {
            running.settle();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            git(&root, home.path(), &["log", "--format=%s"]),
            "first",
            "{keys} in the terminal committed"
        );
        assert_eq!(
            git(&origin, home.path(), &["log", "--format=%s", "main"]),
            "first",
            "{keys} in the terminal pushed to the server"
        );
    }
    assert!(
        !screen(&running).contains("ok"),
        "Cmd+K clears the terminal: {}",
        screen(&running)
    );
    assert_eq!(
        played().typed(),
        "make test",
        "the shell gets only what was typed"
    );
}
