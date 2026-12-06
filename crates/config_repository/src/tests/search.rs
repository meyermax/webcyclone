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

/// SEC-2, AG-6: `git.path` is the git that runs; a new value the person saved in WebCyclone is taken at the next
/// operation, without a restart.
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
    // The person edits the settings in WebCyclone: the next change is found with the new git.
    set_git_path(&dirs.settings, &second);
    repo.saved_by_person(&dirs.settings.join("settings.toml"));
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

/// AG-4, AG-5, SEC-2 (review A of stage 5, findings 2 and 3, docs/decisions/0102): a `git.path` written by an agent —
/// a change of a method, or a file it edits and commits — is not the git the repository runs: the change rolls back
/// with the git found before it, and the program the agent named never runs; a restart, or the person saving the
/// settings in WebCyclone, takes the value of the file.
#[test]
fn ag4_ag5_a_git_path_an_agent_writes_runs_nothing_and_rolls_back() {
    let dirs = dirs();
    let first_log = dirs.data.join("first.log");
    let agent_log = dirs.data.join("agent.log");
    let first = logging_git(&dirs.data, "first-git", &first_log);
    let agents = logging_git(&dirs.data, "agents-git", &agent_log);
    set_git_path(&dirs.settings, &first);
    let layout = Layout::separate(&dirs.settings, &dirs.data);
    let repo = Repository::searching(layout.clone(), None);
    repo.ensure().unwrap();
    let before = fs::read_to_string(dirs.settings.join("settings.toml")).unwrap();
    let text = format!("[git]\npath = \"{}\"\n", agents.display());
    repo.change(
        &agent(),
        "settings.set",
        "git.path",
        &["settings.toml".to_owned()],
        |root| {
            Ok(vec![crate::write_file(
                root,
                "settings.toml",
                text.as_bytes(),
            )?])
        },
    )
    .unwrap();
    repo.rollback(&agent(), &crate::Target::Last).unwrap();
    assert_eq!(
        fs::read_to_string(dirs.settings.join("settings.toml")).unwrap(),
        before
    );
    // Written by hand and committed: the same.
    fs::write(dirs.settings.join("settings.toml"), &text).unwrap();
    repo.commit_agent(
        &agent(),
        "git",
        "",
        &crate::Scope::Paths(vec!["settings.toml".to_owned()]),
    )
    .unwrap();
    repo.rollback(&agent(), &crate::Target::Last).unwrap();
    assert!(!agent_log.exists(), "the git an agent named ran");
    // A new process reads the file as it is.
    fs::write(dirs.settings.join("settings.toml"), &text).unwrap();
    Repository::searching(layout, None).record_found().unwrap();
    assert!(agent_log.exists());
}
