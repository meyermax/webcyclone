//! What the panel says of a commit beside its details (G13, GT-109, docs/decisions/0197): the branches and the tags that
//! have it, and what its signature is worth. `git` is asked: it knows the commit-graph and runs the program of the
//! signature. In a big repository that takes a while, so it is asked for the only selected commit, after a pause, and a
//! question whose commit is not selected any more is stopped.

use gix::bstr::ByteSlice as _;

use super::ObjectId;
use crate::{
    Git,
    blame::first,
    run::{Access, GitRun},
};

/// How long a commit is selected before git is asked: the arrow that is held goes over many of them.
const PAUSE_MILLISECONDS: u32 = 250;
/// After this nothing is said: a history without a commit-graph is walked to its start.
const LIMIT_MILLISECONDS: u32 = 30_000;

/// The references that have a commit in their history, in the order of git, by the names the person reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Containing {
    /// The local branches, then the ones of the remotes.
    pub branches: Vec<String>,
    pub tags: Vec<String>,
}

/// What a signature is worth, as `%G?` of git says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Good,
    /// Good, by a key nobody said to trust.
    UnknownKey,
    /// Good, and it, or its key, ended since.
    Expired,
    /// Good, by a key that was taken back.
    Revoked,
    Bad,
    /// The key is not there, or no program checks it.
    Unchecked,
    /// The program that checks it is not run in a project that is not trusted.
    Untrusted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    pub verdict: Verdict,
    /// Who signed, as the key says; empty when it is not known.
    pub signer: String,
}

/// The references of `git for-each-ref --format='%(refname) %(symref)'`. One that only points at another, as
/// `origin/HEAD` does, is left out.
fn containing(output: &[u8]) -> Containing {
    let mut found = Containing::default();
    for line in output.lines() {
        let line = line.to_str_lossy();
        let (name, target) = line.split_once(' ').unwrap_or((&line, ""));
        if !target.is_empty() {
            continue;
        }
        let branch = ["refs/heads/", "refs/remotes/"]
            .iter()
            .find_map(|kind| name.strip_prefix(kind));
        if let Some(branch) = branch {
            found.branches.push(branch.to_owned());
        } else if let Some(tag) = name.strip_prefix("refs/tags/") {
            found.tags.push(tag.to_owned());
        }
    }
    found
}

/// The signature of `git log --format='%G?%n%GS'`.
fn signature(output: &[u8]) -> Signature {
    let output = output.to_str_lossy();
    let mut lines = output.lines();
    let verdict = match lines.next().unwrap_or_default() {
        "G" => Verdict::Good,
        "U" => Verdict::UnknownKey,
        "X" | "Y" => Verdict::Expired,
        "R" => Verdict::Revoked,
        "B" => Verdict::Bad,
        // `E`, and `N` where git has nothing to check it with.
        _ => Verdict::Unchecked,
    };
    Signature {
        verdict,
        signer: lines.next().unwrap_or_default().trim().to_owned(),
    }
}

impl Git {
    /// What git writes for a read, after the pause; `None` when it fails or takes too long.
    async fn looked_up(&self, commit: &ObjectId, arguments: &[&str]) -> Option<Vec<u8>> {
        self.host.background.sleep(PAUSE_MILLISECONDS).await;
        // The log has the commits of every repository of the project (G51).
        let id = commit.to_string();
        let (opened, _) = self.known_repository_with(Some(&id)).await?;
        let target = opened.target();
        let run = GitRun::new(Access::Read, arguments.iter().copied()).silently();
        let limit = self.host.background.sleep(LIMIT_MILLISECONDS);
        let output = first(self.queue.run(&target, run), limit).await?;
        Some(output.ok()?.stdout)
    }

    /// The branches and the tags that have a commit in their history.
    pub(crate) async fn containing(&self, commit: ObjectId) -> Option<Containing> {
        let contains = format!("--contains={commit}");
        let arguments = [
            "for-each-ref",
            contains.as_str(),
            "--format=%(refname) %(symref)",
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ];
        Some(containing(&self.looked_up(&commit, &arguments).await?))
    }

    /// What the signature of a commit that has one is worth.
    pub(crate) async fn signature(&self, commit: ObjectId) -> Option<Signature> {
        if !self.host.project.is_trusted() {
            return Some(Signature {
                verdict: Verdict::Untrusted,
                signer: String::new(),
            });
        }
        let id = commit.to_string();
        let arguments = ["log", "-1", "--no-show-signature", "--format=%G?%n%GS"];
        let arguments = [&arguments[..], &[id.as_str(), "--"]].concat();
        Some(signature(&self.looked_up(&commit, &arguments).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G13, GT-109: the branches of the remotes are after the local ones, without the ones that only point at another.
    #[test]
    fn g13_gt109_the_references_of_git() {
        let output = "refs/heads/feature/вход \nrefs/heads/main \nrefs/remotes/origin/HEAD \
                      refs/remotes/origin/main\nrefs/remotes/origin/main \nrefs/tags/v1.0 \n";
        let expected = Containing {
            branches: ["feature/вход", "main", "origin/main"]
                .map(str::to_owned)
                .to_vec(),
            tags: vec!["v1.0".into()],
        };
        assert_eq!(containing(output.as_bytes()), expected);
        assert_eq!(containing(b""), Containing::default());
    }

    /// G13, GT-109: the letters of `%G?`.
    #[test]
    fn g13_gt109_the_letters_of_a_signature() {
        let letters = [
            ("G", Verdict::Good),
            ("U", Verdict::UnknownKey),
            ("X", Verdict::Expired),
            ("Y", Verdict::Expired),
            ("R", Verdict::Revoked),
            ("B", Verdict::Bad),
            ("E", Verdict::Unchecked),
            ("N", Verdict::Unchecked),
            ("", Verdict::Unchecked),
        ];
        for (letter, verdict) in letters {
            let output = format!("{letter}\nАнна <anna@example.org>\n");
            let expected = Signature {
                verdict,
                signer: "Анна <anna@example.org>".into(),
            };
            assert_eq!(signature(output.as_bytes()), expected, "{letter}");
        }
        assert_eq!(signature(b"E\n\n").signer, "");
    }
}
