//! Which `git` the plugin runs, and whether it is new enough (GIT-2, GIT-4, GIT-5).
//!
//! The oldest one: 2.41.0. Push, pull and fetch of step 7 read `push --porcelain` (git 1.6.x) and
//! `fetch --porcelain`, which came with 2.41.0; branches switch with `git switch` (2.23.0). An older `git`
//! reads nothing for the plugin either way (`gix` reads), so it only cannot write: the user is told once.
//!
//! Where it is looked for: the setting `git.path`, a path or a name; when it is empty, on macOS first
//! `/opt/homebrew/bin/git` and `/usr/local/bin/git`, then the name `git` in `PATH`. `/usr/bin/git` of macOS
//! is a stub of the developer tools of Apple with a version of its own: its start costs 16 ms instead of
//! 4 ms, and without the tools it asks the user to install them (docs/plans/stage-3/report-step-1-git.md,
//! 1.3), so a `git` of Homebrew comes first. An application started from the Dock has the short `PATH` of
//! the system, in which `git` is that stub.

use std::{fmt, sync::Arc};

use webcyclone_plugin_api::processes::Processes;

use crate::{
    failure::{Failure, Reason},
    run::Queue,
};

/// The oldest `git` the plugin writes with.
pub const MINIMUM: Version = Version(2, 41, 0);

/// The version of `git`: `git version 2.50.1 (Apple Git-155)` is 2.50.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// From the first line `git --version` writes; `None` when it is not one of `git`.
    pub fn parse(output: &str) -> Option<Self> {
        let line = output.lines().next()?;
        let number = line
            .strip_prefix("git version ")?
            .split_whitespace()
            .next()?;
        // `2.45.2.windows.1`, `2.50.1`, `2.40.0-rc0`.
        let mut parts = number.split(['.', '-']).map(|part| part.parse::<u32>());
        let major = parts.next()?.ok()?;
        let minor = parts.next()?.ok()?;
        let patch = parts.next().and_then(Result::ok).unwrap_or(0);
        Some(Self(major, minor, patch))
    }

    pub fn is_enough(self) -> bool {
        self >= MINIMUM
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The programs to try, in this order: the setting, or the known places and `PATH`.
pub fn candidates(setting: &str) -> Vec<String> {
    let setting = setting.trim();
    if !setting.is_empty() {
        return vec![setting.to_owned()];
    }
    let mut candidates = Vec::new();
    if cfg!(target_os = "macos") {
        candidates.extend(["/opt/homebrew/bin/git", "/usr/local/bin/git"].map(str::to_owned));
    }
    candidates.push("git".to_owned());
    candidates
}

/// The `git` that runs, once it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// As the service `processes` gets it: a path or a name.
    pub path: String,
    pub version: Version,
}

/// Starts the program of the setting `git.path` to see what it is (G56, GT-205): the button Test, where no project is needed.
pub async fn test(processes: Arc<dyn Processes>, path: String) -> Result<Program, Failure> {
    let queue = Queue::new(processes, Box::new(|| true), Box::new(move || path.clone()));
    let found = queue.program().await?;
    let version = found.version;
    match version.is_enough() {
        true => Ok(found),
        false => {
            let version = version.to_string();
            Err(Failure::new(Reason::TooOld { version }, ""))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-5: the version of every build of `git` in use, and the oldest one.
    #[test]
    fn git5_the_version_of_git_is_read() {
        assert_eq!(
            Version::parse("git version 2.50.1\n"),
            Some(Version(2, 50, 1))
        );
        assert_eq!(
            Version::parse("git version 2.39.5 (Apple Git-154)\n"),
            Some(Version(2, 39, 5))
        );
        assert_eq!(
            Version::parse("git version 2.45.2.windows.1\n"),
            Some(Version(2, 45, 2))
        );
        assert_eq!(
            Version::parse("git version 2.41.0-rc0"),
            Some(Version(2, 41, 0))
        );
        assert_eq!(Version::parse("git version 3.0"), Some(Version(3, 0, 0)));
        for other in ["", "hub version 2.14.2", "git version", "git version x.y"] {
            assert_eq!(Version::parse(other), None, "{other}");
        }
        assert!(!Version(2, 40, 9).is_enough(), "no `fetch --porcelain`");
        assert!(Version(2, 41, 0).is_enough());
        assert!(Version(3, 0, 0).is_enough());
        assert_eq!(Version(2, 41, 0).to_string(), "2.41.0");
    }

    /// GIT-5: the setting decides; without it the known places come before `PATH`.
    #[test]
    fn git5_the_setting_names_the_program() {
        assert_eq!(
            candidates(" /usr/local/git/bin/git "),
            ["/usr/local/git/bin/git"]
        );
        let found = candidates("");
        assert_eq!(found.last().map(String::as_str), Some("git"));
        if cfg!(target_os = "macos") {
            assert_eq!(found[0], "/opt/homebrew/bin/git");
        }
    }
}
