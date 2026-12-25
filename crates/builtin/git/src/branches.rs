//! The branches of the repository (GIT-4), read with `gix` on a thread of the plugin: the local ones with their
//! upstreams and how far ahead and behind, the ones of the remotes; where a push goes; whether a name is one
//! that git takes for a branch.
//!
//! A repository with thousands of branches is read in a few milliseconds: the references come from
//! `packed-refs` and the loose files at once. What takes long is counting the commits of a branch against
//! its upstream, so that stops after [`COUNTING`]: the rest of the branches are shown without the numbers.

use std::time::{Duration, Instant};

use gix::bstr::ByteSlice;

use crate::repository::{Read, ReadError};

/// How long the commits of the branches against their upstreams are counted for one list.
pub const COUNTING: Duration = Duration::from_millis(150);

/// The full name of a local branch: `refs/heads/<name>`.
pub const LOCAL: &str = "refs/heads/";
/// The full name of a branch of a remote: `refs/remotes/<remote>/<name>`.
pub const REMOTE: &str = "refs/remotes/";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Branches {
    pub local: Vec<Local>,
    pub remote: Vec<Remote>,
    /// The names of the remotes of the configuration: `origin`.
    pub remotes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Local {
    /// Short: `feature/a`.
    pub name: String,
    /// The branch it fetches from, short: `origin/feature/a`.
    pub upstream: Option<String>,
    /// The commits the upstream does not have, and the other way round; `None` when the upstream is not
    /// fetched, or when there was no time to count them.
    pub ahead_behind: Option<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    /// Short: `origin/feature/a`.
    pub name: String,
    /// `origin`.
    pub remote: String,
    /// The name of the branch on the remote: `feature/a`.
    pub branch: String,
}

impl Branches {
    pub fn local(&self, name: &str) -> Option<&Local> {
        self.local.iter().find(|branch| branch.name == name)
    }

    pub fn remote(&self, name: &str) -> Option<&Remote> {
        self.remote.iter().find(|branch| branch.name == name)
    }
}

/// The branches now; the local ones by name, the ones of the remotes by name.
pub(crate) fn read(repository: &gix::Repository) -> Read<Branches> {
    let references = repository.references().map_err(ReadError::of)?;
    let mut remotes: Vec<String> = repository
        .remote_names()
        .into_iter()
        .filter_map(|name| name.to_str().ok().map(str::to_owned))
        .collect();
    // The longest first: a remote `a/b` before `a`.
    remotes.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let began = Instant::now();
    let mut local = Vec::new();
    for reference in references.local_branches().map_err(ReadError::of)? {
        let Ok(reference) = reference else { continue };
        let Some(id) = reference.try_id().map(|id| id.detach()) else {
            continue;
        };
        let Ok(name) = reference.name().shorten().to_str() else {
            continue;
        };
        let (upstream, ahead_behind) = upstream(repository, &reference, id, began);
        local.push(Local {
            name: name.to_owned(),
            upstream,
            ahead_behind,
        });
    }
    let mut remote = Vec::new();
    for reference in references.remote_branches().map_err(ReadError::of)? {
        let Ok(reference) = reference else { continue };
        // `refs/remotes/origin/HEAD` names another one.
        if reference.try_id().is_none() {
            continue;
        }
        let Ok(name) = reference.name().shorten().to_str() else {
            continue;
        };
        let Some(remote_name) = remotes
            .iter()
            .find(|remote| name.starts_with(&format!("{remote}/")))
        else {
            continue;
        };
        let branch = name[remote_name.len() + 1..].to_owned();
        if branch == "HEAD" {
            continue;
        }
        remote.push(Remote {
            name: name.to_owned(),
            remote: remote_name.clone(),
            branch,
        });
    }
    local.sort_by(|a, b| a.name.cmp(&b.name));
    remote.sort_by(|a, b| a.name.cmp(&b.name));
    remotes.sort();
    Ok(Branches {
        local,
        remote,
        remotes,
    })
}

/// The upstream of a local branch, and, while there is time, how far ahead and behind.
fn upstream(
    repository: &gix::Repository,
    branch: &gix::Reference<'_>,
    id: gix::ObjectId,
    began: Instant,
) -> (Option<String>, Option<(u32, u32)>) {
    let Some(Ok(tracking)) =
        repository.branch_remote_tracking_ref_name(branch.name(), gix::remote::Direction::Fetch)
    else {
        return (None, None);
    };
    let name = tracking.shorten().to_string();
    if began.elapsed() > COUNTING {
        return (Some(name), None);
    }
    let remote = repository
        .try_find_reference(tracking.as_ref())
        .ok()
        .flatten()
        .and_then(|mut reference| reference.peel_to_id().ok().map(|id| id.detach()));
    let counts = remote.and_then(|remote| repository.ahead_behind_counts(id, remote).ok());
    let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    let counts = counts.map(|counts| (count(counts.ahead), count(counts.behind)));
    (Some(name), counts)
}

/// Where the push of a branch goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushTarget {
    /// The remote: `origin`, or the address a configuration names instead.
    pub remote: String,
    /// The branch of the remote, full: `refs/heads/feature`.
    pub branch: String,
    /// The push makes this branch of the remote the upstream of the local one (`-u`).
    pub set_upstream: bool,
    /// What the user reads: `origin/feature`.
    pub shown: String,
    /// The application does not name the target: `git push` without a remote and a refspec goes where the
    /// configuration of the user says, or refuses in its own words (review C of stage 3, findings 8 and 10). Then
    /// the target is read from what it says it pushed.
    pub as_configured: bool,
}

/// Where `git push` of the current branch, `branch` (short), would go with the configuration of the user — and of
/// another local branch, as if it were the current one (the tree of the branches, UI-24) —, and
/// never quietly a branch of another name (review A, finding 1, docs/decisions/0062):
///
/// - the remote: `branch.<b>.pushRemote`, `remote.pushDefault`, `branch.<b>.remote`, else `origin` or the only
///   remote; `None` when there is none;
/// - the branch there, by `push.default` (`simple` when it is not set): `upstream` — the upstream, which the
///   user chose to push to; `simple` — the upstream when it has the name of the branch; `current`, `matching`,
///   and a remote that is not the one of the upstream — the branch of the same name;
/// - where `git push` refuses — `simple` and an upstream of another name, such as `origin/main` of a branch
///   made from it — the branch goes to the branch of its own name, which becomes its upstream; a branch without
///   an upstream gets the one it is pushed to;
/// - `nothing`: `git push` pushes nothing without a branch named, and neither does the application.
///
/// Where the rule above would make up a target, `git push` itself decides ([`PushTarget::as_configured`]): the
/// remote has refspecs of its own (`remote.<name>.push`, such as `HEAD:refs/for/main` of a review server),
/// `push.default` is `nothing`, or `upstream` with the upstream on another remote than the one pushed to (a
/// triangle, which `git push` refuses).
pub(crate) fn push_target(repository: &gix::Repository, branch: &str) -> Read<Option<PushTarget>> {
    use gix::remote::Direction;

    // Any local branch: the current one for Push, another one of the tree of the branches (UI-24).
    let found = repository.find_reference(format!("{LOCAL}{branch}").as_str());
    let found = found.map_err(|_| ReadError(format!("there is no local branch {branch}")))?;
    let full = found.name().to_owned();
    let name_of = |name: gix::remote::Name<'_>| match name {
        gix::remote::Name::Symbol(symbol) => symbol.into_owned(),
        gix::remote::Name::Url(url) => url.to_string(),
    };
    let fetch_remote = repository
        .branch_remote_name(branch, Direction::Fetch)
        .map(name_of);
    let upstream = repository
        .branch_remote_ref_name(full.as_ref(), Direction::Fetch)
        .and_then(Result::ok)
        .and_then(|merge| merge.as_bstr().to_str().ok().map(str::to_owned));
    let push_remote = repository
        .branch_remote_name(branch, Direction::Push)
        .map(name_of)
        .or_else(|| {
            let names: Vec<String> = repository
                .remote_names()
                .into_iter()
                .filter_map(|name| name.to_str().ok().map(str::to_owned))
                .collect();
            match names.iter().find(|name| *name == "origin") {
                Some(origin) => Some(origin.clone()),
                None if names.len() == 1 => Some(names[0].clone()),
                None => None,
            }
        });
    let Some(remote) = push_remote else {
        return Ok(None);
    };
    let as_git_push = |remote: &str| PushTarget {
        remote: remote.to_owned(),
        branch: String::new(),
        set_upstream: false,
        shown: remote.to_owned(),
        as_configured: true,
    };
    let has_refspecs = repository
        .find_remote(remote.as_str())
        .ok()
        .is_some_and(|found| !found.refspecs(Direction::Push).is_empty());
    if has_refspecs {
        return Ok(Some(as_git_push(&remote)));
    }
    let mode = repository
        .config_snapshot()
        .string("push.default")
        .map(|mode| mode.to_str_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| "simple".into());
    let own = format!("{LOCAL}{branch}");
    // The remote of the upstream is the one pushed to: not a triangle of a fork.
    let upstream_here = match fetch_remote.as_deref() == Some(remote.as_str()) {
        true => upstream.clone(),
        false => None,
    };
    let has_upstream = fetch_remote.is_some() && upstream.is_some();
    let (target, set_upstream) = match (mode.as_str(), upstream_here) {
        // `git push` refuses: without a branch named, and to a remote that is not the one of the upstream.
        ("nothing", _) => return Ok(Some(as_git_push(&remote))),
        ("upstream" | "tracking", None) if has_upstream => return Ok(Some(as_git_push(&remote))),
        ("upstream" | "tracking", Some(upstream)) => (upstream, false),
        ("simple", Some(upstream)) if upstream == own => (own, false),
        // `git push` would refuse: an upstream of another name.
        ("simple", Some(_)) => (own, true),
        _ => (own, !has_upstream),
    };
    let short = target.strip_prefix(LOCAL).unwrap_or(&target).to_owned();
    Ok(Some(PushTarget {
        shown: format!("{remote}/{short}"),
        remote,
        branch: target,
        set_upstream,
        as_configured: false,
    }))
}

/// Why a name is not taken for a new branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameProblem {
    Empty,
    /// Git does not take it: `git check-ref-format --branch`.
    Invalid,
    Taken,
}

/// Whether git takes `name` (trimmed) for a new branch, before it runs: the rules of `git check-ref-format
/// --branch` (`gix-validate`), and not a branch that is there already.
pub fn check_name(name: &str, branches: &Branches) -> Result<(), NameProblem> {
    if name.is_empty() {
        return Err(NameProblem::Empty);
    }
    let full = format!("{LOCAL}{name}");
    let valid = gix::validate::reference::branch_name(full.as_bytes().as_bstr()).is_ok();
    // `git branch -- -x` would take it, `git switch -c -x` takes it for an option.
    if !valid || name.starts_with('-') || name == "HEAD" {
        return Err(NameProblem::Invalid);
    }
    let taken = branches.local.iter().any(|branch| {
        // The files of a branch `a` and `a/b` cannot both be there.
        let below = |above: &str, below: &str| below.starts_with(&format!("{above}/"));
        branch.name == name || below(&branch.name, name) || below(name, &branch.name)
    });
    match taken {
        true => Err(NameProblem::Taken),
        false => Ok(()),
    }
}

/// The nearest name that git takes for what a person typed: `Fix the login` is `Fix-the-login`; empty when there is none.
pub fn cleaned(typed: &str) -> String {
    let bad = |sign: char| sign.is_whitespace() || sign.is_control() || "~^:?*[\\".contains(sign);
    let name: String = typed
        .trim()
        .chars()
        .map(|sign| if bad(sign) { '-' } else { sign })
        .collect();
    let name = name.replace("@{", "-");
    let parts = name.split('/').map(|part| {
        let mut part = part.to_owned();
        for (twice, once) in [("--", "-"), ("..", ".")] {
            while part.contains(twice) {
                part = part.replace(twice, once);
            }
        }
        let part = part
            .trim_start_matches(['-', '.'])
            .trim_end_matches(['-', '.']);
        part.strip_suffix(".lock").unwrap_or(part).to_owned()
    });
    let parts: Vec<String> = parts.filter(|part| !part.is_empty()).collect();
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G32, GT-06: what git does not take in a name gives way; what comes out is a name.
    #[test]
    fn g32_gt06_a_name_is_made_of_what_was_typed() {
        for (typed, name) in [
            ("Fix the login", "Fix-the-login"),
            (" feature / new page ", "feature/new-page"),
            ("a..b~1^:?*[x\\y", "a.b-1-x-y"),
            ("-x", "x"),
            ("/a//b/", "a/b"),
            (".hidden/a.lock", "hidden/a"),
            ("a@{1}", "a-1}"),
            ("ветка  дня", "ветка-дня"),
            ("???", ""),
        ] {
            assert_eq!(cleaned(typed), name, "{typed}");
            let is_a_name = check_name(name, &Branches::default());
            assert!(name.is_empty() || is_a_name == Ok(()), "{name}");
        }
    }

    fn branches(names: &[&str]) -> Branches {
        Branches {
            local: names
                .iter()
                .map(|name| Local {
                    name: (*name).to_owned(),
                    upstream: None,
                    ahead_behind: None,
                })
                .collect(),
            ..Branches::default()
        }
    }

    /// GIT-4: a name is checked by the rules of git before git runs.
    #[test]
    fn git4_a_name_of_a_branch_is_checked_by_the_rules_of_git() {
        let there = branches(&["main", "feature/a"]);
        for good in ["topic", "feature/b", "fix-12", "ветка", "a.b", "v1.2"] {
            assert_eq!(check_name(good, &there), Ok(()), "{good}");
        }
        assert_eq!(check_name("", &there), Err(NameProblem::Empty));
        for bad in [
            "a b", "a..b", "a~1", "a^", "a:b", "a?", "a*", "a[", "a\\b", "/a", "a/", "a.lock",
            "a//b", ".a", "a/.b", "a@{b", "-a", "HEAD", "a\u{7f}",
        ] {
            assert_eq!(
                check_name(bad, &there),
                Err(NameProblem::Invalid),
                "{bad:?}"
            );
        }
        for taken in ["main", "feature/a", "main/x", "feature"] {
            assert_eq!(
                check_name(taken, &there),
                Err(NameProblem::Taken),
                "{taken}"
            );
        }
    }
}
