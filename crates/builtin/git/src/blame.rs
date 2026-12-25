//! Who last changed each line of a file, for the column of annotations of the editor (GIT-6): the answer to
//! `vcs-handler.annotations`. The system `git blame --porcelain` of the file in HEAD (docs/decisions/0050:
//! `gix` blames 1.6 times slower, with three times the memory, in the process of the application, and cannot
//! be stopped), through the queue of the runs of reads: beside the writes, without a lock of the repository,
//! and in a project that is not trusted without the programs of its repository (SEC-2, docs/decisions/0053).
//!
//! The run waits at an `await` and holds no thread of the plugin (AR-4); it ends after [`LIMIT`] and when the
//! core stops asking — dropping it ends `git` with its group. A file that HEAD does not have (new, untracked)
//! and a binary one get an answer that says so before any run.

use std::{collections::HashMap, future::Future, pin::pin, task::Poll};

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::{
    errors::ApiError,
    text::{Position, Range},
    vcs::Annotation,
};

use crate::{
    Git,
    repository::{Read, ReadError},
    run::{Access, GitRun, Target},
    worker,
};

pub mod options;

/// How long a blame may take: the limit of the contract for `annotations` (`vcs.wit`), so that the core does
/// not give up first without telling the plugin, and `git` does not run on after nobody waits.
pub const LIMIT_MILLISECONDS: u32 = 29_000;

/// What the file is in HEAD, or in the commit of Review Mode, before `git` is asked.
#[derive(Debug, PartialEq, Eq)]
enum InHead {
    Text,
    Binary,
    /// HEAD has no such file: new, untracked, or no commit yet.
    Absent,
}

fn problem(path: &str, code: &str, message: &str, fix: &str) -> ApiError {
    ApiError {
        code: code.into(),
        place: format!("plugin git, annotations of {path}"),
        message: message.into(),
        expected: "a file that the last commit has".into(),
        fix: fix.into(),
        source: None,
    }
}

impl Git {
    /// The annotations of the lines of a file of the project, as HEAD has it, or the commit that Review Mode compares with.
    pub(crate) async fn blame(&self, path: &str) -> Result<Vec<Annotation>, ApiError> {
        let Some((opened, root)) = self.known_repository().await else {
            return Err(problem(
                path,
                "git.no-repository",
                "the project is not in a Git repository, so its lines have no history",
                "open a project that is in a Git repository",
            ));
        };
        let Some(mut in_repository) = opened.location.in_repository(path, &root) else {
            return Err(problem(
                path,
                "git.outside",
                "the file is not in the working tree of the repository",
                "annotate a file of the repository",
            ));
        };
        // The lines that the editor compares with, which are of another commit in Review Mode (G52).
        let of_the_review = self.reviews.base_of(&in_repository);
        let looking = in_repository.clone();
        let read = self
            .read
            .run(move |_| {
                let repository = opened.repository.to_thread_local();
                // The name of the disk may not be the one git keeps (review A, findings 15 and 18).
                let name = crate::names::in_index(&repository, &looking);
                let before = of_the_review.and_then(|(id, name)| {
                    let commit = crate::base::commit_of(&repository, &id)?;
                    let found = in_commit(commit, &name);
                    Some(found.map(|found| (found, name, id)))
                });
                before.unwrap_or_else(|| {
                    in_head(&repository, &name).map(|found| (found, name, "HEAD".to_owned()))
                })
            })
            .await;
        let mut revision = String::new();
        let read = match read {
            Ok(Ok((found, name, commit))) => {
                (in_repository, revision) = (name, commit);
                Ok(Ok(found))
            }
            Ok(Err(error)) => Ok(Err(error)),
            Err(gone) => Err(gone),
        };
        match read {
            Ok(Ok(InHead::Text)) => {}
            Ok(Ok(InHead::Binary)) => {
                return Err(problem(
                    path,
                    "git.binary",
                    "the file is binary: it has no lines to annotate",
                    "annotate a text file",
                ));
            }
            Ok(Ok(InHead::Absent)) => {
                return Err(problem(
                    path,
                    "git.not-committed",
                    "the file is not in the last commit: it is new or not tracked, so nobody changed its \
                     lines yet",
                    "commit the file first",
                ));
            }
            Ok(Err(error)) => {
                return Err(problem(
                    path,
                    "git.unreadable",
                    &error.0,
                    "check the repository",
                ));
            }
            Err(worker::Gone) => {
                return Err(problem(
                    path,
                    "git.unreadable",
                    "reading HEAD panicked",
                    "try again",
                ));
            }
        }
        let Some(target) = self.target() else {
            return Err(problem(
                path,
                "git.no-repository",
                "the repository is gone",
                "try again",
            ));
        };
        self.blame_at(&target, &revision, &in_repository).await
    }

    /// The annotations of the lines of a file as a revision has it, both as git names them.
    pub(crate) async fn blame_at(
        &self,
        target: &Target,
        revision: &str,
        path: &str,
    ) -> Result<Vec<Annotation>, ApiError> {
        let mut options = self.blame_options();
        options.hidden = self.known_revisions(options.hidden).await;
        let mut arguments = vec!["blame".to_owned(), "--porcelain".into()];
        arguments.extend(options.arguments());
        arguments.extend([revision.to_owned(), "--".into(), path.to_owned()]);
        let blame = self.queue.run(target, GitRun::new(Access::Read, arguments));
        let limit = self.host.background.sleep(LIMIT_MILLISECONDS);
        let output = match first(blame, limit).await {
            Some(Ok(output)) => output,
            Some(Err(failure)) => {
                let message = failure.text.trim().to_owned();
                return Err(problem(
                    path,
                    "git.blame-failed",
                    &format!("git blame failed: {message}"),
                    "run git blame in a terminal to see why",
                ));
            }
            None => {
                return Err(problem(
                    path,
                    "git.timeout",
                    "git blame took more than its limit and was stopped",
                    "annotate a shorter file, or run git blame in a terminal",
                ));
            }
        };
        // A long file has a long output: it is read on the thread of the plugin, not where the handlers run.
        let has_commit_date = options.has_commit_date;
        let parsed = self
            .read
            .run(move |_| annotations(&output.stdout, has_commit_date))
            .await;
        parsed.map_err(|worker::Gone| {
            problem(
                path,
                "git.unreadable",
                "reading the blame panicked",
                "try again",
            )
        })
    }

    /// The ones of some revisions that the repository has: git refuses to ignore another one.
    async fn known_revisions(&self, revisions: Vec<String>) -> Vec<String> {
        let opened = self.state().repository.clone();
        let Some(opened) = opened.filter(|_| !revisions.is_empty()) else {
            return Vec::new();
        };
        let known = self.read.run(move |_| {
            let repository = opened.repository.to_thread_local();
            let is_there = |id: &String| {
                let id = gix::ObjectId::from_hex(id.as_bytes());
                id.is_ok_and(|id| repository.find_commit(id).is_ok())
            };
            revisions.into_iter().filter(is_there).collect()
        });
        known.await.unwrap_or_default()
    }
}

/// `work`, unless `limit` ends first: then `None`, and `work` is dropped.
pub(crate) async fn first<T>(
    work: impl Future<Output = T>,
    limit: impl Future<Output = ()>,
) -> Option<T> {
    let (mut work, mut limit) = (pin!(work), pin!(limit));
    std::future::poll_fn(|cx| {
        if let Poll::Ready(done) = work.as_mut().poll(cx) {
            return Poll::Ready(Some(done));
        }
        match limit.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// What HEAD has at `path`.
fn in_head(repository: &gix::Repository, path: &str) -> Read<InHead> {
    let commit = match repository.head_commit() {
        Ok(commit) => commit,
        Err(_) if repository.head().is_ok_and(|head| head.is_unborn()) => {
            return Ok(InHead::Absent);
        }
        Err(error) => return Err(ReadError::of(error)),
    };
    in_commit(commit, path)
}

fn in_commit(commit: gix::Commit<'_>, path: &str) -> Read<InHead> {
    let tree = commit.tree().map_err(ReadError::of)?;
    let Some(entry) = tree.lookup_entry_by_path(path).map_err(ReadError::of)? else {
        return Ok(InHead::Absent);
    };
    if !entry.mode().is_blob() {
        return Ok(InHead::Binary); // a link or a submodule has no lines of text either
    }
    let object = entry.object().map_err(ReadError::of)?;
    Ok(match crate::diff::is_binary(&object.data) {
        true => InHead::Binary,
        false => InHead::Text,
    })
}

/// The annotations of the output of `git blame --porcelain`: one for each run of lines of the same commit.
///
/// Each line of the file is a header `<id> <line before> <line now>[ <lines of the group>]`, the first time a
/// commit comes followed by what it is (`author`, `author-time`, `summary`, …), then the text of the line after
/// a tab. The time is the one the author wrote the commit at, or the one it was made at (`has_commit_date`).
pub fn annotations(output: &[u8], has_commit_date: bool) -> Vec<Annotation> {
    #[derive(Default, Clone)]
    struct About {
        author: String,
        time: i64,
        summary: String,
    }
    let mut about: HashMap<String, About> = HashMap::new();
    // The commit of each line of the file now, from zero.
    let mut lines: Vec<(usize, String)> = Vec::new();
    let mut current: Option<String> = None;
    for line in output.split(|byte| *byte == b'\n') {
        if line.first() == Some(&b'\t') {
            continue; // the text of the line
        }
        let line = line.to_str_lossy();
        let mut words = line.splitn(4, ' ');
        let first = words.next().unwrap_or_default();
        if first.len() >= 40 && first.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            let _before = words.next();
            let Some(now) = words.next().and_then(|now| now.parse::<usize>().ok()) else {
                continue;
            };
            lines.push((now.saturating_sub(1), first.to_owned()));
            about.entry(first.to_owned()).or_default();
            current = Some(first.to_owned());
            continue;
        }
        let Some(commit) = current.as_ref().and_then(|commit| about.get_mut(commit)) else {
            continue;
        };
        let (key, value) = line.split_once(' ').unwrap_or((&line, ""));
        match key {
            "author" => commit.author = value.to_owned(),
            "author-time" if !has_commit_date => commit.time = value.parse().unwrap_or(0),
            "committer-time" if has_commit_date => commit.time = value.parse().unwrap_or(0),
            "summary" => commit.summary = value.to_owned(),
            _ => {}
        }
    }
    lines.sort_by_key(|(line, _)| *line);
    let mut result: Vec<Annotation> = Vec::new();
    let position = |line: usize| Position::new(u32::try_from(line).unwrap_or(u32::MAX), 0);
    for (line, commit) in lines {
        if let Some(last) = result.last_mut()
            && last.revision == commit
            && last.lines.end == position(line)
        {
            last.lines.end = position(line + 1);
            continue;
        }
        let about = about.get(&commit).cloned().unwrap_or_default();
        result.push(Annotation {
            lines: Range::new(position(line), position(line + 1)),
            revision: commit,
            author: about.author,
            time: about.time,
            summary: about.summary,
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "1111111111111111111111111111111111111111";
    const B: &str = "2222222222222222222222222222222222222222";

    /// GIT-6: the lines of a commit that are together are one annotation; the commit is described the first
    /// time it comes; Cyrillic stays as it is.
    #[test]
    fn git6_the_porcelain_of_git_blame_is_runs_of_lines() {
        let output = format!(
            "{A} 1 1 2\nauthor Анна Петрова\nauthor-mail <anna@example.org>\nauthor-time 1700000000\n\
             author-tz +0300\nsummary Первая версия\nfilename a.ts\n\tone\n{A} 2 2\n\ttwo\n\
             {B} 3 3 1\nauthor Boris\nauthor-time 1800000000\nsummary Second\nprevious {A} a.ts\n\
             filename a.ts\n\tthree\n{A} 3 4 1\n\tfour\n"
        );
        let found = annotations(output.as_bytes(), false);
        let described: Vec<String> = found
            .iter()
            .map(|annotation| {
                format!(
                    "{}..{} {} {} {} {}",
                    annotation.lines.start.line,
                    annotation.lines.end.line,
                    &annotation.revision[..1],
                    annotation.author,
                    annotation.time,
                    annotation.summary
                )
            })
            .collect();
        assert_eq!(
            described,
            [
                "0..2 1 Анна Петрова 1700000000 Первая версия",
                "2..3 2 Boris 1800000000 Second",
                "3..4 1 Анна Петрова 1700000000 Первая версия",
            ]
        );
        assert!(annotations(b"", false).is_empty());
    }
    /// GT-130: the date of a line is the one the commit was made at when the person wants that.
    #[test]
    fn g47_gt130_the_date_of_the_commit() {
        let output = format!(
            "{A} 1 1 1\nauthor Anna\nauthor-time 1700000000\ncommitter Boris\ncommitter-time 1800000000\n\
             summary One\nfilename a.ts\n\tone\n"
        );
        let time = |has_commit_date| annotations(output.as_bytes(), has_commit_date)[0].time;
        assert_eq!((time(false), time(true)), (1_700_000_000, 1_800_000_000));
    }
}
