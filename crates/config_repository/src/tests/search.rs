//! The `git` the product looks for (AG-6, SEC-2): `git.path` of the settings of the user wins, a wrong one is a
//! refusal with advice that writes nothing, and a new value is taken without a restart.

use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
};

use super::{codes, support::agent};
use crate::{Layout, Repository};

struct Dirs {
    _root: tempfile::TempDir,
    settings: PathBuf,
    data: PathBuf,
}

fn dirs() -> Dirs {
    let root = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(root.path()).unwrap();
    let (settings, data) = (base.join("settings"), base.join("data"));
    fs::create_dir_all(&settings).unwrap();
    fs::create_dir_all(&data).unwrap();
    Dirs {
        _root: root,
        settings,
        data,
    }
}

/// A `git` that writes a line into `log` and runs the real one.
fn logging_git(dir: &Path, name: &str, log: &Path) -> PathBuf {
    let real = super::support::git().program;
    let script = dir.join(name);
    fs::write(
        &script,
        format!(
            "#!/bin/sh\necho run >> '{}'\nexec '{}' \"$@\"\n",
            log.display(),
            real.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    script
}

fn set_git_path(settings: &Path, git: &Path) {
    fs::write(
        settings.join("settings.toml"),
        format!("[git]\npath = \"{}\"\n", git.display()),
    )
    .unwrap();
}

/// AG-6: `git.path` names no `git`: every action refuses with what was tried and how to fix it, nothing is made
/// in the data directory; the list of a repository that is not there is empty.
#[test]
fn ag6_a_git_path_that_is_not_git_is_a_refusal_and_nothing_is_made() {
    let dirs = dirs();
    let missing = dirs.data.join("nowhere/git");
    set_git_path(&dirs.settings, &missing);
    let repo = Repository::searching(
        Layout::separate(&dirs.settings, &dirs.data),
        std::env::var_os("PATH"),
    );
    let error = repo.ensure().unwrap_err();
    assert_eq!(error.code, codes::NO_GIT, "{error}");
    assert!(error.message.contains("nowhere/git"), "{error}");
    assert!(error.fix.contains("git.path"), "{error}");
    let error = repo
        .change(
            &agent(),
            "settings.set",
            "x",
            &["settings.toml".to_owned()],
            |_| panic!("nothing is written without git"),
        )
        .unwrap_err();
    assert_eq!(error.code, codes::NO_GIT, "{error}");
    assert!(!dirs.data.join("configuration.git").exists());
    assert_eq!(repo.changes(10).unwrap(), []);
}

/// SEC-2, AG-6: `git.path` is the git that runs; a new value is taken at the next operation, without a restart.
#[test]
fn sec2_the_git_of_git_path_runs_and_a_new_one_is_taken() {
    let dirs = dirs();
    let first_log = dirs.data.join("first.log");
    let second_log = dirs.data.join("second.log");
    let first = logging_git(&dirs.data, "first-git", &first_log);
    let second = logging_git(&dirs.data, "second-git", &second_log);
    set_git_path(&dirs.settings, &first);
    let repo = Repository::searching(Layout::separate(&dirs.settings, &dirs.data), None);
    repo.ensure().unwrap();
    assert!(fs::read_to_string(&first_log).unwrap().lines().count() > 1);
    // The person edits the settings: the next change is found with the new git.
    set_git_path(&dirs.settings, &second);
    repo.record_found().unwrap();
    assert!(fs::read_to_string(&second_log).unwrap().lines().count() > 1);
    let runs = fs::read_to_string(&first_log).unwrap().lines().count();
    repo.record_found().unwrap();
    assert_eq!(
        fs::read_to_string(&first_log).unwrap().lines().count(),
        runs,
        "the old git runs no more"
    );
}
