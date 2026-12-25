//! Where the two versions of a file come from (G21, GT-153, docs/decisions/0198): the commits of each side that changed it
//! since the sides went apart, with their whole messages.
//!
//! In a merge both sides are branches. A rebase, a cherry-pick and a revert put one commit onto HEAD, so the side of that
//! commit is the commit itself. A stash and a series of patches have no commit that git still names: their merge has no
//! details.

use super::{Conflicts, SideCommits};
use crate::{
    Git,
    blame::{LIMIT_MILLISECONDS, first},
    repository::Operation as InProgress,
    run::{Access, GitRun},
};

/// A commit of a side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideCommit {
    pub revision: String,
    pub author: String,
    /// Seconds since 1970-01-01 UTC.
    pub time: i64,
    pub message: String,
}

/// The most commits of a side: the newest ones say why the file is so.
const MOST: usize = 50;

/// What git calls the commit that is put onto HEAD, or merged into it.
fn other_head(waits: InProgress) -> Option<&'static str> {
    match waits {
        InProgress::Merge => Some("MERGE_HEAD"),
        InProgress::Rebase => Some("REBASE_HEAD"),
        InProgress::CherryPick => Some("CHERRY_PICK_HEAD"),
        InProgress::Revert => Some("REVERT_HEAD"),
        InProgress::Bisect | InProgress::ApplyMailbox => None,
    }
}

/// Which commits `git log` is asked for: the ones of HEAD, and the ones of the other side.
fn asked(waits: InProgress, path: &str) -> Option<[Vec<String>; 2]> {
    let other = other_head(waits)?;
    let of_a_branch = |its: &str, not: &str| {
        let of = [its, &format!("^{not}"), "--", path].map(str::to_owned);
        of.to_vec()
    };
    let of_the_other = match waits {
        InProgress::Merge => of_a_branch(other, "HEAD"),
        _ => vec!["--no-walk".to_owned(), other.to_owned()],
    };
    Some([of_a_branch("HEAD", other), of_the_other])
}

/// The commits of `git log` with the format of [`Git::commits_of_sides`].
fn commits(output: &[u8]) -> Vec<SideCommit> {
    let output = String::from_utf8_lossy(output);
    let commit = |commit: &str| {
        let mut fields = commit.splitn(4, '\0');
        let mut next = || fields.next().unwrap_or_default();
        let (revision, author, time, message) = (next(), next(), next(), next());
        SideCommit {
            revision: revision.to_owned(),
            author: author.to_owned(),
            time: time.parse().unwrap_or(0),
            message: message.trim().to_owned(),
        }
    };
    output.split('\u{1}').skip(1).map(commit).collect()
}

impl Git {
    /// The commits of both sides that changed a file, yours and theirs. A side that cannot be read has none: the merge goes
    /// on without its details.
    pub(super) async fn commits_of_sides(
        &self,
        path: &str,
        waits: Option<InProgress>,
    ) -> SideCommits {
        let mut sides = SideCommits::default();
        let asked = waits.and_then(|waits| asked(waits, path));
        let (Some(asked), Some(target)) = (asked, self.target()) else {
            return sides;
        };
        for (side, which) in sides.iter_mut().zip(asked) {
            let mut arguments = vec![
                "log".to_owned(),
                format!("--max-count={MOST}"),
                "--no-color".into(),
                "--no-show-signature".into(),
                "--format=%x01%H%x00%an%x00%at%x00%B".into(),
            ];
            arguments.extend(which);
            let run = GitRun::new(Access::Read, arguments);
            let run = self.queue.run(&target, run);
            let limit = self.host.background.sleep(LIMIT_MILLISECONDS);
            if let Some(Ok(output)) = first(run, limit).await {
                *side = commits(&output.stdout);
            }
        }
        if Conflicts::is_reversed(waits) {
            sides.swap(0, 1);
        }
        sides
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-153: in a merge both sides are branches, in the others the other side is one commit; a stash has no commits.
    #[test]
    fn g21_gt153_which_commits_the_sides_have() {
        let asked = |waits| asked(waits, "src/a.ts").map(|sides| sides.map(|side| side.join(" ")));
        assert_eq!(
            asked(InProgress::Merge),
            Some([
                "HEAD ^MERGE_HEAD -- src/a.ts".to_owned(),
                "MERGE_HEAD ^HEAD -- src/a.ts".to_owned(),
            ])
        );
        assert_eq!(
            asked(InProgress::Revert),
            Some([
                "HEAD ^REVERT_HEAD -- src/a.ts".to_owned(),
                "--no-walk REVERT_HEAD".to_owned(),
            ])
        );
        assert_eq!(asked(InProgress::ApplyMailbox), None);
    }

    /// GT-153: the whole message, of several lines, without the empty ones around it.
    #[test]
    fn g21_gt153_the_whole_messages() {
        let output = "\u{1}aaaa\0Анна\x001700000000\0Second\n\nWhy it is so.\n\n\u{1}bbbb\0Boris\0?\0First\n\n";
        let commits = commits(output.as_bytes());
        let messages: Vec<_> = commits
            .iter()
            .map(|it| (it.revision.as_str(), it.time, it.message.as_str()))
            .collect();
        assert_eq!(
            messages,
            [
                ("aaaa", 1_700_000_000, "Second\n\nWhy it is so."),
                ("bbbb", 0, "First")
            ]
        );
        assert_eq!(commits[0].author, "Анна");
        assert!(super::commits(b"").is_empty());
    }
}
