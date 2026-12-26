//! What the tests of the application share (stage R, docs/decisions/0155): a project with the built-in plugins of this
//! build for the headless runtime of the window (`webcyclone_ui::testing`), and the program itself run without a window
//! — Rune's `--snap`, `--script` and `--tree` after `--` — on a temporary configuration, never the person's.
//!
//! The tests of the window take it with `use crate::support;`, a program of its own with `#[path = "../support/mod.rs"] mod support;`.

#![allow(dead_code)]

pub mod waiting;

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::Value;
use webcyclone_ui::testing::TestProject;

/// A temporary project with the built-in plugins of this build.
pub fn project() -> TestProject {
    TestProject::new().with_plugins(
        webcyclone_app::register_builtin_plugins,
        webcyclone_app::register_builtin_views,
    )
}

/// The project the scenarios open: `crates/app/tests/fixtures/sample`.
pub fn sample() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample")
}

/// The program, run until it ends: `args` are its own and `rune` what follows `--`. The configuration and the data are in
/// `config`; `HOME` is there too, so that nothing of the person is read.
pub fn run(config: &Path, args: &[&Path], rune: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_webcyclone"));
    command
        .args(args)
        .arg("--")
        .args(rune)
        .env("WEBCYCLONE_CONFIG_DIR", config)
        .env("HOME", config)
        // The dates of the log of git are in the time zone of the person.
        .env("TZ", "UTC")
        .env_remove("WEBCYCLONE_BLESS");
    let output = command.output().expect("the program starts");
    assert!(
        output.status.success(),
        "the program failed: {}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

/// The accessibility tree of a `--tree` file, as a text that does not depend on the screen: without the bounds, the
/// scroll offsets, the selections and the shortcuts.
pub fn accessibility_text(tree: &Path) -> String {
    let text = std::fs::read_to_string(tree).expect("the tree is written");
    let tree: Value = serde_json::from_str(&text).expect("the tree is JSON");
    let mut accessibility = tree["accessibility"].clone();
    strip(&mut accessibility);
    serde_json::to_string_pretty(&accessibility).expect("JSON") + "\n"
}

fn strip(value: &mut Value) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    for key in ["bounds", "scroll", "selection", "shortcut"] {
        object.remove(key);
    }
    if let Some(children) = object.get_mut("children").and_then(Value::as_array_mut) {
        children.iter_mut().for_each(strip);
    }
}

/// Whether the accessibility tree has an element with this key, and its name.
pub fn element<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"]
        .as_array()?
        .iter()
        .find_map(|child| element(child, key))
}

/// The station R1: a copy of the project `sample` in `into`, outside of the repository of WebCyclone: the window
/// shows what version control says of its project (the branch in the status bar), which in the repository would depend on
/// the checkout and on the time git takes.
pub fn sample_copy(into: &Path) -> PathBuf {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).expect("a directory of the copy");
        for entry in std::fs::read_dir(from).expect("the sample") {
            let entry = entry.expect("an entry of the sample");
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), &target).expect("a file of the copy");
            }
        }
    }
    let to = into.join("sample");
    copy(&sample(), &to);
    to
}

/// The station S2: makes a repository of git of a directory, whose HEAD has the files as they are, and applies a patch to
/// them. The names and the times are the test's, not the person's; the repository has its own author for the commits of
/// the scenario.
pub fn changed_since_head(root: &Path, patch: &Path) {
    let patch = patch.to_str().expect("a path in UTF-8");
    let steps: &[&[&str]] = &[
        &["init", "-q", "-b", "main"],
        &["config", "user.name", "Tester"],
        &["config", "user.email", "tester@example.org"],
        &["config", "commit.gpgsign", "false"],
        &["add", "."],
        &["commit", "-q", "-m", "The sample"],
        &["apply", patch],
    ];
    for arguments in steps {
        git(root, arguments);
    }
}

/// `git` in a directory with a configuration of the test, not of the person, at a time that is always the same.
pub fn git(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("/usr/bin/git")
        .args(arguments)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", "2026-12-01T12:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-12-01T12:00:00Z")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
    String::from_utf8(output.stdout).expect("UTF-8")
}

/// The person said before that a project is trusted: the file of the trusted projects in the configuration.
pub fn trusted(config: &Path, root: &Path) {
    let root = root.canonicalize().expect("the root");
    let text = format!("projects = [{:?}]\n", root.to_str().expect("UTF-8"));
    std::fs::write(config.join("trusted-projects.toml"), text).expect("written");
}
