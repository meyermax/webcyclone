//! What the tests of the views of git share: a repository with a commit, commands as the person runs them, and what the
//! window shows.

use std::{
    path::Path,
    pin::pin,
    process::Command,
    sync::Arc,
    task::{Context, Wake},
    thread,
    time::{Duration, Instant},
};

use rune::{Key, KeyEvent, Mods, Runtime};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::{
    State,
    palettes::{self, Kind},
    testing::{TestProject, headless, settle, until_open, wait_until},
};

use crate::git_views::support;

pub const FILE: &str = "src/main.ts";
pub const OTHER_FILE: &str = "src/other.ts";
/// The text of [`FILE`] in HEAD.
pub const HEAD: &str = "let a;\nlet b;\nlet c;\nlet d;\nlet e;\nlet f;\nlet g;\n";

/// `git` with a configuration of the test, not of the person.
pub fn git(root: &Path, arguments: &[&str]) -> String {
    run_git(root, None, arguments)
}

/// [`git`] so many minutes after a moment of the past: the log has the commits in the order of their times.
pub fn git_at(root: &Path, minute: i64, arguments: &[&str]) -> String {
    let date = format!("@{} +0000", 1_700_000_000 + minute * 60);
    run_git(root, Some(&date), arguments)
}

fn run_git(root: &Path, date: Option<&str>, arguments: &[&str]) -> String {
    let config = [
        "user.name=Tester",
        "user.email=tester@example.org",
        "init.defaultBranch=main",
        "commit.gpgsign=false",
        "core.autocrlf=false",
    ];
    let config = config.iter().flat_map(|value| ["-c", value]);
    let dates = ["GIT_AUTHOR_DATE", "GIT_COMMITTER_DATE"];
    let dates = dates.into_iter().zip(date.into_iter().cycle());
    let output = Command::new("/usr/bin/git")
        .envs(dates)
        .args(config)
        .args(arguments)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
    String::from_utf8(output.stdout).expect("UTF-8")
}

/// A project in a repository whose HEAD has [`FILE`] and [`OTHER_FILE`], both with [`HEAD`].
pub fn repository() -> TestProject {
    let project = support::project().file(FILE, HEAD).file(OTHER_FILE, HEAD);
    git(project.root(), &["init", "-q"]);
    git(project.root(), &["add", "."]);
    git(project.root(), &["commit", "-q", "-m", "first"]);
    project
}

/// The person said before that the project is trusted.
pub fn trusted(project: &TestProject) {
    let root = project.root().canonicalize().expect("the root");
    let file = project.paths().settings();
    let directory = file.parent().expect("the directory of the settings");
    let text = format!("projects = [{:?}]\n", root.to_str().expect("UTF-8"));
    std::fs::write(directory.join("trusted-projects.toml"), text).expect("written");
}

/// Another program writes a file of the project.
pub fn write(project: &TestProject, path: &str, text: &str) {
    std::fs::write(project.root().join(path), text).expect("written");
}

pub fn on_the_disk(project: &TestProject, path: &str) -> String {
    std::fs::read_to_string(project.root().join(path)).expect("read")
}

/// Whether the file has this text now: `git` takes a file away before it writes it again, so a test that waits may find
/// none.
pub fn is_on_the_disk(project: &TestProject, path: &str, text: &str) -> bool {
    std::fs::read_to_string(project.root().join(path)).is_ok_and(|now| now == text)
}

/// The window of the project.
pub fn window(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    settle(&mut rt, 2);
    rt
}

/// The window ends as at Quit: what the plugins keep for the next start is written.
pub fn quit(rt: Runtime<State>) {
    struct Unpark(thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let closed = rt.state.project.as_ref().expect("a project").close();
    let mut closed = pin!(closed);
    let waker = Arc::new(Unpark(thread::current())).into();
    while closed
        .as_mut()
        .poll(&mut Context::from_waker(&waker))
        .is_pending()
    {
        thread::park();
    }
}

/// Runs a command of the registry as the person does from Find Action; its answer is not waited for.
pub fn execute(rt: &mut Runtime<State>, command: &str, arguments: Vec<Argument>) {
    let runner = rt.state.project.as_ref().expect("a project").runner.clone();
    let command = command.to_owned();
    let ran = thread::spawn({
        let command = command.clone();
        move || runner.execute_by_person(command, arguments)
    });
    // The command may need the main thread.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ran.is_finished() {
        settle(rt, 1);
        assert!(Instant::now() < deadline, "{command} does not end");
        thread::sleep(Duration::from_millis(1));
    }
    let ran = ran.join().expect("no panic");
    ran.unwrap_or_else(|error| panic!("{command}: {error}"));
    settle(rt, 2);
}

/// Frames until the condition holds of what the window shows.
#[track_caller]
pub fn wait_for(rt: &mut Runtime<State>, what: &str, holds: impl Fn(&Runtime<State>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        settle(rt, 1);
        if holds(rt) {
            settle(rt, 2);
            return;
        }
        assert!(
            Instant::now() < deadline,
            "waited in vain: {what}\n{}",
            webcyclone_ui::testing::tree_text(rt)
        );
        thread::sleep(Duration::from_millis(5));
    }
}

pub fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

/// The words of an element, or its name for a reader of the screen.
pub fn words(rt: &Runtime<State>, key: &str) -> Option<String> {
    let mut elements = rt.elements().into_iter();
    let found = elements.find(|element| element.key.as_deref() == Some(key))?;
    found.text.or(found.accessible_name).or(found.label)
}

/// The texts in sight in the element with a key, from the top.
pub fn lines(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let inside = format!("/{key}/");
    let elements = rt.elements().into_iter();
    let mut lines: Vec<_> = elements
        .filter(|element| element.path.contains(&inside))
        .filter_map(|element| Some((element.rect[1], element.text?)))
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines.into_iter().map(|(_, text)| text).collect()
}

/// The text of the document of an open file.
pub fn document(rt: &Runtime<State>, path: &str) -> Option<String> {
    let project = rt.state.project.as_ref()?;
    let documents = project.host.documents.open_documents().into_iter();
    let mut found = documents.filter(|info| info.path.as_str() == path);
    let found = found.next()?;
    Some(project.host.documents.text(found.path)?.text)
}

pub fn has(rt: &Runtime<State>, key: &str) -> bool {
    let mut elements = rt.elements().into_iter();
    elements.any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

pub fn has_tag(rt: &Runtime<State>, tag: &str) -> bool {
    rt.active_key_context().has_tag(tag)
}

/// The keys of the keymap of macOS: Command, with Option or Shift.
#[cfg(target_os = "macos")]
pub fn command_key(rt: &mut Runtime<State>, sign: char, alt: bool, shift: bool) {
    let mods = Mods {
        cmd: true,
        logo: true,
        alt,
        shift,
        ..Mods::NONE
    };
    press(rt, Key::Command(sign), mods);
}

/// Find Action where the focus is: the command with this title is the first one found, and Enter runs it.
#[track_caller]
pub fn find_action(rt: &mut Runtime<State>, title: &str) {
    rt.update(|s, tx| palettes::open_palette(s, Kind::FindAction, tx));
    settle(rt, 2);
    type_text(rt, title);
    settle(rt, 2);
    let labels = palettes::labels(&rt.state);
    assert_eq!(
        labels.first().map(String::as_str),
        Some(title),
        "{labels:?}"
    );
    press(rt, Key::Enter, Mods::NONE);
    settle(rt, 3);
}

pub fn type_text(rt: &mut Runtime<State>, text: &str) {
    for sign in text.chars() {
        press(rt, Key::Text(sign.to_string()), Mods::NONE);
    }
}

/// The dialog of a plugin that is open: its kind, its title and its choices.
#[track_caller]
pub fn dialog(rt: &mut Runtime<State>, kind: Kind, title: &str) -> Vec<String> {
    wait_until(rt, title, |s| s.palettes.open.is_some());
    settle(rt, 2);
    let project = rt.state.project.as_ref();
    let open = rt.state.palettes.open.as_ref().expect("a dialog");
    assert_eq!((open.kind, open.title(project)), (kind, title.to_owned()));
    // The plugin gives the rows a little after its list is open.
    if kind == Kind::PickList {
        wait_until(rt, "the rows of the list", |s| {
            !palettes::labels(s).is_empty()
        });
    }
    palettes::labels(&rt.state)
}

/// Presses the button of the question.
pub fn answer(rt: &mut Runtime<State>, label: &str) {
    let labels = palettes::labels(&rt.state);
    let index = labels.iter().position(|found| found == label);
    let index = index.unwrap_or_else(|| panic!("no {label} among {labels:?}"));
    rt.update(move |s, tx| palettes::choose(s, index, tx));
    wait_until(rt, "the question closes", |s| s.palettes.open.is_none());
    settle(rt, 3);
}
