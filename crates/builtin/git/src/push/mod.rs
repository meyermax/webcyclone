//! The window Push Commits (G24, docs/decisions/0199): what a push would send and where, before it is sent.
//!
//! - [`Plan`]: the commits of a branch that its target does not have, as the last fetch or push left the target, read
//!   with `gix` on the thread `git.read`; nothing here asks the server.
//! - [`PushSource`]: what the view reads through and what it gives the push to: the plugin, or a source of a test.
//! - [`commands`]: the commands of the window, and whether Commit and Push shows it (GT-168).
//! - [`force`]: Force Push, its question and the protected branches; [`rejected`]: what a push that the server refused
//!   can do next (G25).
//!
//! The target is the one that Push had before the window (`branches::push_target`, docs/decisions/0062) until the person
//! names another one.

pub mod commands;
pub mod force;
pub mod rejected;
pub(crate) mod source;

use std::{collections::HashSet, path::PathBuf, sync::Arc};

// The test of what a plugin reads from the disk looks for the letters `fs` before a `::`.
use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::BoxFuture;

use crate::{
    branches::{self, LOCAL, PushTarget},
    hosting::tips_of,
    log::{ChangedFile, LogState, ObjectId, details::changed_files},
    repository::{Read, ReadError},
};

/// The window as the plugin reads it, for the window and the tests.
pub fn source(git: &Arc<crate::Git>) -> Arc<dyn PushSource> {
    Arc::new(source::GitPush(git.clone()))
}

/// What a push is about: a local branch, or the part of it up to a commit (G8, GT-96).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    /// Short; empty for the current one.
    pub branch: String,
    pub up_to: Option<ObjectId>,
}

impl About {
    /// The key of a tab of the window: `main`, or `main..<commit>`. No name of a branch has two dots.
    pub fn of(key: &str) -> Self {
        let parts = key.split_once("..");
        let part = parts.and_then(|(branch, commit)| Some((branch, commit.parse().ok()?)));
        match part {
            Some((branch, commit)) => Self {
                branch: branch.to_owned(),
                up_to: Some(commit),
            },
            None => Self {
                branch: key.to_owned(),
                up_to: None,
            },
        }
    }

    pub fn key(&self) -> String {
        match self.up_to {
            Some(commit) => format!("{}..{commit}", self.branch),
            None => self.branch.clone(),
        }
    }
}

/// How many commits the window lists: a first push of an old repository has all of them.
pub const LIMIT: usize = 1_000;

/// A branch of a remote that a push goes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub remote: String,
    /// The branch there, short: `feature`.
    pub branch: String,
}

impl Destination {
    /// Whether git takes the name for a branch.
    pub fn is_valid(&self) -> bool {
        let full = format!("{LOCAL}{}", self.branch);
        !self.branch.starts_with('-')
            && gix::validate::reference::branch_name(full.as_bytes().as_bstr()).is_ok()
    }
}

/// Where a push goes, and what is known of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goes {
    pub target: PushTarget,
    /// The remote has no such branch, as the last fetch left it: the push makes it.
    pub is_new: bool,
    /// The branch is not the upstream of the local one: the person may make it so.
    pub may_be_upstream: bool,
    /// How many commits of the target the local branch does not have: then the server refuses the push.
    pub behind: usize,
    /// The branch of the remote is protected: Force Push is not for it (GT-166).
    pub is_protected: bool,
}

/// A commit that the target does not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    pub id: ObjectId,
    /// The first paragraph of the message in one line.
    pub subject: String,
    pub author: String,
}

/// What a push of a branch sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The root of the repository that was read, when the plugin knows it (G51).
    pub repository: Option<PathBuf>,
    /// The local branch, short.
    pub branch: String,
    /// The commit it is at, or the one that the push goes up to.
    pub tip: ObjectId,
    /// How many commits of the branch after `tip` stay here; `None`: the push is of the whole branch.
    pub stays: Option<usize>,
    /// `None`: the repository has no remote.
    pub goes: Option<Goes>,
    /// The newest first.
    pub commits: Vec<Outgoing>,
    /// There are more of them than [`LIMIT`].
    pub more: bool,
    /// The oldest of `commits` on the line of the first parents of the branch: the files of all of them are the ones
    /// that differ between its parent and the branch.
    pub oldest: Option<ObjectId>,
}

impl Plan {
    /// The name of the repository: the one of its directory.
    pub fn name(&self) -> String {
        let name = self.repository.as_ref().and_then(|root| root.file_name());
        name.map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    }

    /// Whether there is something to send: a commit, a new branch, or what git itself decides.
    pub fn can_push(&self) -> bool {
        self.goes.as_ref().is_some_and(|goes| {
            // Git sends a whole branch where the configuration says, and no part of it.
            let as_git_decides = goes.target.as_configured && self.stays.is_none();
            let is_named = !goes.target.as_configured;
            as_git_decides || is_named && (goes.is_new || !self.commits.is_empty())
        })
    }

    /// The commit that the push goes up to, when it is not of the whole branch.
    pub fn up_to(&self) -> Option<ObjectId> {
        self.stays.map(|_| self.tip)
    }
}

/// A push that the person confirmed in the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    /// The root of the repository the window showed: the push is for no other one (G51).
    pub repository: Option<PathBuf>,
    /// The local branch, short.
    pub branch: String,
    pub target: PushTarget,
    /// The commits of the branch up to this one; `None`: all of them.
    pub up_to: Option<ObjectId>,
}

impl Order {
    /// What git is given to send: the branch, or the commit it goes up to.
    pub(crate) fn source(&self) -> String {
        match self.up_to {
            Some(commit) => commit.to_string(),
            None => format!("{LOCAL}{}", self.branch),
        }
    }

    /// What is pushed, as the person reads it: `main`, or `main (0123abcd)`.
    pub fn shown(&self) -> String {
        match self.up_to {
            Some(commit) => format!("{} ({})", self.branch, commit.to_hex_with_len(8)),
            None => self.branch.clone(),
        }
    }
}

/// The files that the window shows: of one commit, or of all from the oldest one to the newest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub oldest: ObjectId,
    pub newest: ObjectId,
}

/// What the window reads through: the plugin, or a source of a test.
pub trait PushSource: Send + Sync {
    /// What a push sends: of the branch or of the part of it that the key of a tab says ([`About`]); to the destination
    /// that the person named, or where Push goes by itself.
    fn plan(&self, key: &str, to: Option<Destination>) -> BoxFuture<'static, Result<Plan, String>>;

    /// The files that differ between the first parent of the oldest commit and the newest one, by their paths.
    fn files(&self, range: Range) -> BoxFuture<'static, Result<Vec<ChangedFile>, String>>;

    /// Opens the difference of a file, with the focus.
    fn open_diff(&self, range: Range, file: &ChangedFile);

    /// Sends the commits, in the queue of the operations.
    fn push(&self, order: Order);

    /// What a push of the current branch sends in each of the other repositories of the project that has something to send
    /// (G51).
    fn beside(&self) -> BoxFuture<'static, Vec<Plan>> {
        Box::pin(async { Vec::new() })
    }

    /// Sends the commits of several repositories, one after another.
    fn push_each(&self, orders: Vec<Order>);

    /// Force Push: fetches, asks what may go, then sends; the tab of `key` closes with the push.
    fn push_by_force(&self, order: Order, key: &str);

    /// Closes the tab that was opened with `key`.
    fn close(&self, key: &str);

    /// The news of the repository: a commit, a fetch, another branch.
    fn news(&self) -> &Arc<LogState>;
}

/// Reads what a push of a branch, or of a part of it, sends.
pub(crate) fn plan(
    repository: &gix::Repository,
    About { branch, up_to }: &About,
    to: Option<&Destination>,
) -> Read<Plan> {
    let branch = branch.as_str();
    let end = repository
        .find_reference(format!("{LOCAL}{branch}").as_str())
        .map_err(ReadError::of)?
        .peel_to_id()
        .map_err(ReadError::of)?
        .detach();
    let (tip, stays) = match up_to {
        Some(commit) => (*commit, Some(after(repository, *commit, end)?)),
        None => (end, None),
    };
    let Some(target) = target(repository, branch, to)? else {
        return Ok(Plan {
            repository: None,
            branch: branch.to_owned(),
            tip,
            stays,
            goes: None,
            commits: Vec::new(),
            more: false,
            oldest: None,
        });
    };
    let there = there(repository, &target)?;
    // A new branch sends what no branch of the remote has.
    let hidden = match there {
        Some(there) => vec![there],
        None => tips_of(repository, &target.remote)?,
    };
    let (commits, more) = outgoing(repository, tip, hidden)?;
    let behind = match there {
        // The server has the commit already, with the ones after it.
        Some(_) if up_to.is_some() && commits.is_empty() => 0,
        Some(there) if there != tip => {
            let counts = repository.ahead_behind_counts(tip, there);
            counts.map_or(0, |counts| counts.behind)
        }
        _ => 0,
    };
    Ok(Plan {
        // The source knows.
        repository: None,
        branch: branch.to_owned(),
        tip,
        stays,
        oldest: oldest(repository, tip, &commits)?,
        commits,
        more,
        goes: Some(Goes {
            is_new: there.is_none() && !target.as_configured,
            may_be_upstream: !target.as_configured && !is_upstream(repository, branch, &target),
            behind,
            // The settings know.
            is_protected: false,
            target,
        }),
    })
}

/// How many commits a branch has after one of its own; an error when the commit is not on the branch.
fn after(repository: &gix::Repository, commit: ObjectId, end: ObjectId) -> Read<usize> {
    let counts = repository.ahead_behind_counts(end, commit);
    let counts = counts.map_err(ReadError::of)?;
    match counts.behind {
        0 => Ok(counts.ahead),
        _ => Err(ReadError("the commit is not on the branch".into())),
    }
}

/// The files of a range ([`PushSource::files`]).
pub(crate) fn files(repository: &gix::Repository, range: Range) -> Read<Vec<ChangedFile>> {
    let oldest = repository.find_commit(range.oldest);
    let oldest = oldest.map_err(ReadError::of)?;
    let parent = oldest.parent_ids().next().map(|parent| parent.detach());
    let newest = repository.find_commit(range.newest);
    changed_files(repository, &newest.map_err(ReadError::of)?, parent)
}

/// Where the push goes: to the branch that the person named, else where Push goes by itself.
fn target(
    repository: &gix::Repository,
    branch: &str,
    to: Option<&Destination>,
) -> Read<Option<PushTarget>> {
    let Some(to) = to else {
        return branches::push_target(repository, branch);
    };
    let mut target = PushTarget {
        remote: to.remote.clone(),
        branch: format!("{LOCAL}{}", to.branch),
        set_upstream: false,
        shown: format!("{}/{}", to.remote, to.branch),
        as_configured: false,
    };
    // As Push does it: a branch without an upstream gets the one it is pushed to.
    target.set_upstream = upstream(repository, branch).is_none();
    Ok(Some(target))
}

/// The remote and the branch there, full, that a local branch is updated from.
fn upstream(repository: &gix::Repository, branch: &str) -> Option<(String, String)> {
    let fetch = gix::remote::Direction::Fetch;
    let remote = repository.branch_remote_name(branch, fetch)?;
    let full = format!("{LOCAL}{branch}");
    let name = repository.branch_remote_ref_name(full.as_str().try_into().ok()?, fetch)?;
    let name = name.ok()?.as_bstr().to_string();
    Some((remote.as_bstr().to_string(), name))
}

fn is_upstream(repository: &gix::Repository, branch: &str, target: &PushTarget) -> bool {
    upstream(repository, branch)
        .is_some_and(|(remote, name)| remote == target.remote && name == target.branch)
}

/// The commit of the target, as the last fetch or push left it; `None` when the remote has no such branch, and for a
/// target that git itself finds.
fn there(repository: &gix::Repository, target: &PushTarget) -> Read<Option<ObjectId>> {
    let Some(short) = target.branch.strip_prefix(LOCAL) else {
        return Ok(None);
    };
    let name = format!("refs/remotes/{}/{short}", target.remote);
    let found = repository.try_find_reference(name.as_str());
    let Some(mut found) = found.map_err(ReadError::of)? else {
        return Ok(None);
    };
    let id = found.peel_to_id().map_err(ReadError::of)?;
    Ok(Some(id.detach()))
}

/// The commits that `tip` reaches and `hidden` do not, the newest first, and whether there are more than the limit.
pub(crate) fn outgoing(
    repository: &gix::Repository,
    tip: ObjectId,
    hidden: Vec<ObjectId>,
) -> Read<(Vec<Outgoing>, bool)> {
    // The walk gives the commits of a branch that has nothing to send otherwise.
    if hidden.contains(&tip) {
        return Ok((Vec::new(), false));
    }
    let walk = repository
        .rev_walk([tip])
        .sorting(gix::revision::walk::Sorting::TopoOrder)
        .with_hidden(hidden)
        .all()
        .map_err(ReadError::of)?;
    let mailmap = repository.open_mailmap();
    let mut commits = Vec::new();
    for info in walk {
        if commits.len() == LIMIT {
            return Ok((commits, true));
        }
        let info = info.map_err(ReadError::of)?;
        let commit = info.object().map_err(ReadError::of)?;
        let decoded = commit.decode().map_err(ReadError::of)?;
        let author = mailmap.resolve(decoded.author().map_err(ReadError::of)?);
        let message = gix::objs::commit::MessageRef::from_bytes(decoded.message);
        commits.push(Outgoing {
            id: info.id,
            subject: message.summary().to_str_lossy().into_owned(),
            author: author.name.to_str_lossy().trim().to_owned(),
        });
    }
    Ok((commits, false))
}

/// [`Plan::oldest`].
fn oldest(
    repository: &gix::Repository,
    tip: ObjectId,
    commits: &[Outgoing],
) -> Read<Option<ObjectId>> {
    let listed: HashSet<ObjectId> = commits.iter().map(|commit| commit.id).collect();
    if !listed.contains(&tip) {
        return Ok(None);
    }
    let mut oldest = tip;
    loop {
        let commit = repository.find_commit(oldest).map_err(ReadError::of)?;
        let parent = commit.parent_ids().next().map(|parent| parent.detach());
        match parent {
            Some(parent) if listed.contains(&parent) => oldest = parent,
            _ => return Ok(Some(oldest)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G8, GT-96: the key of a tab says the branch and the commit that the push goes up to.
    #[test]
    fn g8_gt96_the_key_of_a_part_of_a_branch() {
        let commit = ObjectId::from_bytes_or_panic(&[7; 20]);
        for branch in ["", "main", "card/pay.v1"] {
            for up_to in [None, Some(commit)] {
                let branch = branch.to_owned();
                let about = About { branch, up_to };
                assert_eq!(About::of(&about.key()), about, "{about:?}");
            }
        }
        // Not a commit: git has no such branch, and says so.
        assert_eq!(About::of("main..next").branch, "main..next");
    }
}
