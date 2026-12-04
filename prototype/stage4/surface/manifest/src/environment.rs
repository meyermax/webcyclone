//! The environment of a process that a third-party plugin starts (PL-12, backlog 2026-11-27): not inherited.
//! The application may have been started from a terminal with tokens in its environment (`GITHUB_TOKEN`,
//! `NPM_TOKEN`, `AWS_*`), and a built-in plugin's process gets them; a third-party one gets only what a
//! program needs to run and what its command sets itself.

use std::{ffi::OsString, process::Command};

/// The variables a process of a third-party plugin keeps from the environment of the application.
pub const KEPT: &[&str] = &["PATH", "HOME", "USER", "LOGNAME", "SHELL", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TERM"];

/// The environment of the application cut to [`KEPT`], then the changes of the command in their order: what
/// `processes.start` of a third-party plugin gives the program.
pub fn clean(
    application: impl IntoIterator<Item = (OsString, OsString)>,
    changes: &[(String, Option<String>)],
) -> Vec<(OsString, OsString)> {
    let mut kept: Vec<(OsString, OsString)> = application
        .into_iter()
        .filter(|(name, _)| KEPT.iter().any(|kept| name == kept))
        .collect();
    for (name, value) in changes {
        kept.retain(|(old, _)| old != name.as_str());
        if let Some(value) = value {
            kept.push((name.into(), value.into()));
        }
    }
    kept
}

/// A command with exactly this environment.
pub fn command(program: &str, environment: &[(OsString, OsString)]) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    command.envs(environment.iter().map(|(name, value)| (name, value)));
    command
}
