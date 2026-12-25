//! G24 (docs/decisions/0199): the window Push Commits in the window of the project, with a bare repository instead of a
//! server: its keys, the push and the tab that closes with it, Commit and Push that shows it first.

use rune::{Key, Mods, Runtime};
use webcyclone_builtin_git::views::{
    commit::MESSAGE,
    push::{COMMITS, NAME, PUSH_BUTTON, commit_key},
};
use webcyclone_ui::{
    State,
    testing::{TestProject, click, element},
};

use crate::git_views::kit::{
    FILE, HEAD, command_key, git, has, press, repository, trusted, type_text, wait_for, window,
    write,
};

const PUSH_COMMITS: &str = "Push Commits";

/// A trusted repository whose `main` is on `origin`, a bare repository beside its own files, and one commit more.
fn with_a_commit() -> TestProject {
    let project = repository();
    trusted(&project);
    let root = project.root().to_owned();
    let server = root.join(".git/server.git");
    let server = server.to_str().expect("UTF-8");
    git(&root, &["init", "-q", "--bare", server]);
    git(&root, &["remote", "add", "origin", server]);
    git(&root, &["push", "-q", "-u", "origin", "main"]);
    write(&project, FILE, &HEAD.replace("let a;", "let A;"));
    git(&root, &["commit", "-q", "-a", "-m", "second"]);
    project
}

/// The subject of the last commit of a branch of the server.
fn on_the_server(project: &TestProject, branch: &str) -> String {
    let server = project.root().join(".git/server.git");
    let last = ["log", "-1", "--format=%s", branch];
    git(&server, &last).trim().to_owned()
}

fn front(rt: &Runtime<State>) -> Option<String> {
    rt.state.editor.front_view().map(|tab| tab.title())
}

fn wait_for_the_window(rt: &mut Runtime<State>, commits: usize) {
    wait_for(rt, "the commits to push", |rt| {
        has(rt, &commit_key(commits)) && element(rt, COMMITS).focused
    });
    assert_eq!(front(rt).as_deref(), Some(PUSH_COMMITS));
}

/// GT-164: ⇧⌘K shows the window with the focus in the commits, Escape closes it and nothing is sent; ⌘Enter sends the
/// commits to the target that was changed with F2, and the tab closes.
#[cfg(target_os = "macos")]
#[test]
fn g24_gt164_the_keys_of_the_window() {
    let project = with_a_commit();
    let mut rt = window(&project);
    command_key(&mut rt, 'k', false, true);
    wait_for_the_window(&mut rt, 1);
    press(&mut rt, Key::Escape, Mods::NONE);
    wait_for(&mut rt, "the tab closes", |rt| front(rt).is_none());
    assert_eq!(on_the_server(&project, "main"), "first");

    command_key(&mut rt, 'k', false, true);
    wait_for_the_window(&mut rt, 1);
    press(&mut rt, Key::Function(2), Mods::NONE);
    wait_for(&mut rt, "the field", |rt| element(rt, NAME).focused);
    type_text(&mut rt, "review");
    press(&mut rt, Key::Escape, Mods::NONE);
    wait_for(&mut rt, "the name that was", |rt| {
        element(rt, COMMITS).focused
    });
    assert_eq!(
        front(&rt).as_deref(),
        Some(PUSH_COMMITS),
        "Escape of the field leaves the window"
    );
    press(&mut rt, Key::Function(2), Mods::NONE);
    wait_for(&mut rt, "the field", |rt| element(rt, NAME).focused);
    type_text(&mut rt, "review");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait_for(&mut rt, "the new target", |rt| {
        !element(rt, PUSH_BUTTON).disabled && element(rt, COMMITS).focused
    });
    let mods = Mods {
        cmd: true,
        logo: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Enter, mods);
    wait_for(&mut rt, "the tab closes", |rt| front(rt).is_none());
    let review = "refs/heads/review";
    let server = project.root().join(".git/server.git");
    wait_for(&mut rt, "the push", |_| {
        !git(&server, &["for-each-ref", review]).is_empty()
    });
    assert_eq!(on_the_server(&project, review), "second");
    assert_eq!(on_the_server(&project, "main"), "first");
}

/// GT-168: Commit and Push commits, then shows the window with every commit that is not on the server; the push waits for
/// the person.
#[cfg(target_os = "macos")]
#[test]
fn g24_gt168_commit_and_push_shows_the_window_first() {
    let project = with_a_commit();
    write(&project, FILE, &HEAD.replace("let b;", "let B;"));
    let mut rt = window(&project);
    crate::git_views::kit::execute(&mut rt, "git.toggle-commit-window", Vec::new());
    wait_for(&mut rt, "the changes", |rt| {
        let row = webcyclone_builtin_git::views::commit::change_key(&format!("file:{FILE}"));
        has(rt, &row)
    });
    click(&mut rt, MESSAGE);
    type_text(&mut rt, "third");
    command_key(&mut rt, 'k', true, false);
    wait_for_the_window(&mut rt, 2);
    assert_eq!(
        git(project.root(), &["log", "-1", "--format=%s"]).trim(),
        "third"
    );
    assert_eq!(on_the_server(&project, "main"), "first");
    click(&mut rt, PUSH_BUTTON);
    wait_for(&mut rt, "the push", |_| {
        on_the_server(&project, "main") == "third"
    });
}
