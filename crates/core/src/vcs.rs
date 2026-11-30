//! The core side of the point "version control" (`vcs.wit`): what a provider says about the paths of the
//! directories it watches. The services themselves come with steps 3, 4 and 8 of stage 3
//! (docs/decisions/0051).

/// Whether `pattern` is one of `vcs-provider.ignored`: `name/`, `*.lock`, `logs/refs/stash`, with `!` before
/// it to take a path back.
pub(crate) fn is_pattern(pattern: &str) -> bool {
    let pattern = pattern.strip_prefix('!').unwrap_or(pattern);
    if pattern.starts_with('!') {
        return false;
    }
    let pattern = pattern.strip_suffix('/').unwrap_or(pattern);
    let body = pattern.strip_prefix('*').unwrap_or(pattern);
    let names_are_names = body
        .split('/')
        .all(|name| !name.is_empty() && name != "." && name != "..");
    let is_ending = body.len() < pattern.len();
    !body.is_empty() && !body.contains('*') && names_are_names && !(is_ending && body.contains('/'))
}

/// Whether the provider is not told about `path`, relative to a watched directory with `/` between the
/// names: the last pattern that covers it decides.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the watcher of step 3 of stage 3 tells the provider through it"
    )
)]
pub(crate) fn is_ignored(patterns: &[String], path: &str) -> bool {
    let mut ignored = false;
    for pattern in patterns {
        let (takes_back, pattern) = match pattern.strip_prefix('!') {
            Some(pattern) => (true, pattern),
            None => (false, pattern.as_str()),
        };
        let directory = pattern.strip_suffix('/').unwrap_or(pattern);
        let covers = match directory.strip_prefix('*') {
            // Any name in the path with this ending, and what is inside of it.
            Some(ending) => path.split('/').any(|name| name.ends_with(ending)),
            None => {
                path == directory
                    || path
                        .strip_prefix(directory)
                        .is_some_and(|rest| rest.starts_with('/'))
            }
        };
        if covers {
            ignored = !takes_back;
        }
    }
    ignored
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The patterns that the provider of git needs (`docs/plans/stage-3/report-step-1-git.md`, 1.6).
    fn git() -> Vec<String> {
        [
            "*.lock",
            "objects/",
            "!objects/info/commit-graph",
            "!objects/info/commit-graphs/",
            "logs/",
            "!logs/refs/stash",
        ]
        .map(str::to_owned)
        .into()
    }

    /// GIT-1: what changes in bulk or for a moment is not told, the state is.
    #[test]
    fn git1_the_noise_of_the_directory_of_git_is_not_told() {
        let patterns = git();
        for path in [
            "index.lock",
            "refs/heads/main.lock",
            "objects/ab/cdef0123",
            "objects/pack/pack-1.pack",
            "objects/maintenance.lock",
            "logs/HEAD",
            "logs/refs/heads/main",
            "worktrees/feature/index.lock",
        ] {
            assert!(is_ignored(&patterns, path), "{path}");
        }
        for path in [
            "HEAD",
            "index",
            "refs/heads/main",
            "refs/heads/feature/x",
            "packed-refs",
            "FETCH_HEAD",
            "MERGE_HEAD",
            "rebase-merge/msgnum",
            "config",
            "objects/info/commit-graph",
            "objects/info/commit-graphs/graph-1.graph",
            "logs/refs/stash",
            "worktrees/feature/HEAD",
            "objectsX",
            "logsfile",
        ] {
            assert!(!is_ignored(&patterns, path), "{path}");
        }
        assert!(!is_ignored(&[], "index.lock"), "nothing without patterns");
        // The last one decides.
        let back_and_forth = ["!a/b".into(), "a/".into()];
        assert!(is_ignored(&back_and_forth, "a/b"));
    }

    #[test]
    fn git1_a_pattern_is_a_path_with_a_star_at_the_start_at_most() {
        for pattern in git()
            .iter()
            .map(String::as_str)
            .chain(["a", "a/b/", "!*.tmp", "*~"])
        {
            assert!(is_pattern(pattern), "{pattern}");
        }
        for pattern in [
            "", "!", "/", "*", "*/", "a//b", "/a", "a/*", "a*b", "**/a", "*/a", "./a", "a/../b",
            "!!a",
        ] {
            assert!(!is_pattern(pattern), "{pattern}");
        }
    }
}
