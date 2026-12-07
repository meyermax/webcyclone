//! What an operation answers when it cannot be done (AG-6): an `ApiError` of the core with a code `changes.*` —
//! where, what happened, what was expected, how to fix it. The texts are for an agent, in English; the person sees
//! them in the notification of the application as they are (docs/decisions/0094).

use std::{io, path::Path, time::Duration};

use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{git::MINIMUM, layout::Layout, message};

/// The place of an error that is about the repository as a whole.
pub(crate) const REPOSITORY_PLACE: &str = "repository of the configuration";

pub(crate) fn cannot_write(path: &Path, error: &io::Error) -> ApiError {
    ErrorCode::ChangesGitFailed.error(
        path.display().to_string(),
        format!("cannot write: {error}"),
        "a directory that can be written",
        "check the disk and the rights of the directory",
    )
}

pub(crate) fn not_configuration(path: &str) -> ApiError {
    ErrorCode::ChangesNotConfiguration.error(
        message::one_line(path, 200),
        "not a file of the configuration",
        "settings.toml, keymap.toml or a file in plugins/<id>/ whose names do not begin with a dot",
        "change only the files of the configuration",
    )
}

/// A name of a file of the configuration written another way — absolute, with `./` or doubled `/`: the refusal names
/// the name to give (review A of stage 5, docs/decisions/0102).
pub(crate) fn not_configuration_but(path: &str, name: &str) -> ApiError {
    ErrorCode::ChangesNotConfiguration.error(
        message::one_line(path, 200),
        format!(
            "not a name of a file of the configuration as the method takes it: the file is `{}`",
            message::one_line(name, 200)
        ),
        "a name relative to the directory of the settings, with one `/` between its names: settings.toml, \
         keymap.toml or plugins/<id>/…",
        format!("name it `{}`", message::one_line(name, 200)),
    )
}

pub(crate) fn not_declared(path: &str, declared: &[String]) -> ApiError {
    ErrorCode::ChangesNotConfiguration.error(
        message::one_line(path, 200),
        format!(
            "the method wrote a file it did not declare; it declared {}",
            message::one_line(&declared.join(", "), 200)
        ),
        "only the files the method declares",
        "report it: this is a mistake of WebCyclone; the file is committed as found with the next change",
    )
}

pub(crate) fn too_big(path: &str, size: u64, limit: u64) -> ApiError {
    ErrorCode::ChangesTooBig.error(
        message::one_line(path, 200),
        format!("the file has {size} bytes"),
        format!("at most {limit} bytes"),
        "keep big files out of the folder of the plugin",
    )
}

pub(crate) fn nested(path: &str) -> ApiError {
    ErrorCode::ChangesNestedRepository.error(
        message::one_line(path, 200),
        "the folder is a git repository of its own: its files cannot be committed in the repository of the \
         configuration, and a rollback would not reach them",
        "a folder of a plugin without .git",
        "remove .git of the folder, or keep the repository elsewhere and copy its files into the folder",
    )
}

pub(crate) fn outside(path: &str, real: &Path) -> ApiError {
    ErrorCode::ChangesOutside.error(
        message::one_line(path, 200),
        format!(
            "{} is a symbolic link to {}, outside of the directory of the settings: a change there is not in the \
             repository and cannot be rolled back",
            message::one_line(path, 200),
            real.display()
        ),
        "a file inside the directory of the settings",
        "a person changes this file; or replace the link with the file",
    )
}

pub(crate) fn foreign(git_dir: &Path) -> ApiError {
    ErrorCode::ChangesForeignRepository.error(
        git_dir.display().to_string(),
        "the directory of git of the configuration is a git repository WebCyclone did not make",
        "a repository of WebCyclone",
        "WebCyclone does not commit into your repository; move it away, and WebCyclone makes its own with the \
         next change",
    )
}

pub(crate) fn in_the_middle(layout: &Layout, what: &str) -> ApiError {
    ErrorCode::ChangesInTheMiddle.error(
        layout.git_dir.display().to_string(),
        format!("{what} in the repository of the configuration is not finished"),
        "a repository without an operation in progress",
        format!(
            "a person finishes or aborts it: git --git-dir=\"{}\" --work-tree=\"{}\" status; reading works meanwhile",
            layout.git_dir.display(),
            layout.work_tree.display()
        ),
    )
}

pub(crate) fn index_locked(layout: &Layout, age: Duration) -> ApiError {
    ErrorCode::ChangesIndexLocked.error(
        layout.git_dir.join("index.lock").display().to_string(),
        format!(
            "another git works in the repository of the configuration, or one was stopped: index.lock is {} s old",
            age.as_secs()
        ),
        "no index.lock",
        "try again; if no git runs, a person removes index.lock",
    )
}

pub(crate) fn broken(layout: &Layout, why: &str) -> ApiError {
    ErrorCode::ChangesBrokenRepository.error(
        layout.git_dir.display().to_string(),
        format!("the repository of the configuration cannot be read: {why}"),
        "a repository git can read",
        format!(
            "a person moves {} away; WebCyclone makes a new one with the next change (the history stays in the \
             moved one)",
            layout.git_dir.display()
        ),
    )
}

pub(crate) fn busy(path: &Path, wait: Duration) -> ApiError {
    ErrorCode::ChangesBusy.error(
        path.display().to_string(),
        format!("another WebCyclone changes the configuration and did not finish in {wait:?}"),
        "the repository free",
        "try again in a moment",
    )
}

pub(crate) fn git_failed(what: &str, words: &str, fix: &str) -> ApiError {
    ErrorCode::ChangesGitFailed.error(
        message::one_line(what, 120),
        message::one_line(words, 600),
        "git to succeed",
        fix,
    )
}

pub(crate) fn git_timeout(what: &str, limit: Duration) -> ApiError {
    ErrorCode::ChangesGitTimeout.error(
        message::one_line(what, 120),
        format!("git did not end in {limit:?} and was ended"),
        "git to end in time",
        "check the disk of the directory of the settings and of the data, then try again",
    )
}

pub(crate) fn not_git(program: &Path, words: &str) -> ApiError {
    ErrorCode::ChangesNoGit.error(
        program.display().to_string(),
        format!(
            "{} is not git: {}",
            program.display(),
            message::one_line(words, 200)
        ),
        "git",
        "set git.path to the git program",
    )
}

pub(crate) fn too_old(program: &Path, version: impl std::fmt::Display) -> ApiError {
    ErrorCode::ChangesNoGit.error(
        program.display().to_string(),
        format!("git {version} is too old"),
        format!("git {MINIMUM} or newer"),
        "install a newer git, or set git.path to one",
    )
}

pub(crate) fn cannot_start(program: &Path, error: &io::Error) -> ApiError {
    ErrorCode::ChangesNoGit.error(
        program.display().to_string(),
        format!("{} does not start: {error}", program.display()),
        "a git that starts",
        "install git or set git.path to it",
    )
}

/// The advice when no `git` is found: what to install, and that reading works without it.
pub fn no_git(tried: &str) -> ApiError {
    let fix = if cfg!(target_os = "macos") {
        "install the developer tools (xcode-select --install) or git of Homebrew, or set git.path; reading the \
         settings and the plugins works without git, changes of an agent do not"
    } else {
        "install git or set git.path; reading the settings and the plugins works without git, changes of an agent \
         do not"
    };
    ErrorCode::ChangesNoGit.error(
        REPOSITORY_PLACE,
        message::one_line(tried, 600),
        format!("git {MINIMUM} or newer"),
        fix,
    )
}

pub(crate) fn nothing_to_roll_back(why: &str) -> ApiError {
    ErrorCode::ChangesNothingToRollBack.error(
        REPOSITORY_PLACE,
        why,
        "a change of an agent that is in effect",
        "nothing to do; changes.list says what each change is",
    )
}

pub(crate) fn unknown_change(id: &str, why: &str) -> ApiError {
    ErrorCode::ChangesUnknownChange.error(
        format!("change {}", message::one_line(id, 64)),
        why,
        "the id of a change, at least 7 characters, from changes.list",
        "take the id from changes.list",
    )
}

pub(crate) fn already_rolled_back(id: &str, rollback: &str) -> ApiError {
    ErrorCode::ChangesAlreadyRolledBack.error(
        format!("change {}", short(id)),
        format!("the change was rolled back by {}", short(rollback)),
        "a change in effect",
        format!("roll back {} to bring the change back", short(rollback)),
    )
}

pub(crate) fn changed_meanwhile(words: &str) -> ApiError {
    ErrorCode::ChangesChangedMeanwhile.error(
        REPOSITORY_PLACE,
        format!(
            "a file changed on the disk while the rollback was made: {}",
            message::one_line(words, 300)
        ),
        "the files as they were committed a moment before",
        "roll back again; nothing was written",
    )
}

/// The first characters of an id that the history shows.
pub fn short(id: &str) -> &str {
    id.get(..10).unwrap_or(id)
}
