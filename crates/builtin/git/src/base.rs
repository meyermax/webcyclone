//! The base of a file (`vcs-handler.base`, GIT-1): its text in HEAD in the form of the working tree, which
//! the core compares the document with for the marks on the margin (docs/decisions/0050).

use std::io::Read as _;

use gix::bstr::ByteSlice;
use webcyclone_plugin_api::vcs::FileBase;

use crate::repository::{Opened, Read, ReadError};

/// git looks for a zero byte in the first 8000 bytes to call a file binary (`buffer_is_binary`).
const BINARY_PROBE: usize = 8000;

/// The base of the file at `path` of the repository: the bytes in HEAD with the line breaks and the filters
/// of the working tree, as `git cat-file --filters HEAD:<path>` gives them, and the short id of HEAD.
/// Empty bytes for a file that is new in the index: every line is added. `None` when there are no marks:
/// the file is not in the repository (untracked or ignored), it is binary, a link or a submodule.
/// `of_the_review`: the commit and the name there that Review Mode compares with (G52), when the repository has the commit.
pub(crate) fn base(
    opened: &Opened,
    path: &str,
    of_the_review: Option<&(String, String)>,
) -> Read<Option<FileBase>> {
    let repository = opened.repository.to_thread_local();
    // The name of the disk may not be the one git keeps (review A, findings 15 and 18).
    let path = crate::names::in_index(&repository, path);
    let path = path.as_str();
    let of_the_review = of_the_review.and_then(|(commit, name)| {
        let commit = commit_of(&repository, commit)?;
        Some((commit, name.as_str()))
    });
    let (of_the_review, old_path) = of_the_review.unzip();
    let old_path = old_path.unwrap_or(path);
    let head = match of_the_review.map_or_else(|| repository.head_commit(), Ok) {
        Ok(commit) => Some(commit),
        // Before the first commit.
        Err(_) if repository.head().is_ok_and(|head| head.is_unborn()) => None,
        Err(error) => return Err(ReadError::of(error)),
    };
    let revision = head
        .as_ref()
        .map(|commit| commit.id().to_hex_with_len(7).to_string())
        .unwrap_or_default();
    let entry = match &head {
        Some(commit) => {
            let tree = commit.tree().map_err(ReadError::of)?;
            tree.lookup_entry_by_path(old_path).map_err(ReadError::of)?
        }
        None => None,
    };
    let Some(entry) = entry else {
        // New in the index: every line is added. Anything else is not in the repository.
        let index = repository.index_or_empty().map_err(ReadError::of)?;
        let is_added = index.entry_by_path(path.as_bytes().as_bstr()).is_some();
        return Ok(is_added.then(|| FileBase {
            content: Vec::new(),
            revision,
        }));
    };
    if !entry.mode().is_blob() {
        return Ok(None); // a link, a directory, a submodule
    }
    let blob = entry.object().map_err(ReadError::of)?.detach().data;
    if is_binary(&blob) {
        return Ok(None);
    }
    let content = to_worktree(&repository, &blob, path)?;
    Ok(Some(FileBase { content, revision }))
}

/// `None`: the repository does not have it, such as in a shallow clone.
pub(crate) fn commit_of<'a>(repository: &'a gix::Repository, id: &str) -> Option<gix::Commit<'a>> {
    let id = gix::ObjectId::from_hex(id.as_bytes()).ok()?;
    repository.find_commit(id).ok()
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_PROBE)].contains(&0)
}

/// The bytes as the working tree has them: the line breaks of `core.autocrlf` and `eol`, the encoding, `ident`
/// and the filters (none in a project that is not trusted, `repository::open`). The differences of the
/// working file take their old side this way too (`diff::sides`).
pub(crate) fn to_worktree(repository: &gix::Repository, blob: &[u8], path: &str) -> Read<Vec<u8>> {
    use gix::filter::plumbing::{
        driver::apply::{Delay, MaybeDelayed},
        pipeline::convert::{ToWorktreeOutcome, to_worktree},
    };

    let (mut pipeline, _index) = repository.filter_pipeline(None).map_err(ReadError::of)?;
    let options = to_worktree::Options {
        can_delay: Delay::Forbid,
        ..Default::default()
    };
    let outcome = pipeline
        .convert_to_worktree(blob, path.as_bytes().as_bstr(), options)
        .map_err(ReadError::of)?;
    Ok(match outcome {
        ToWorktreeOutcome::Unchanged(bytes) => bytes.to_vec(),
        ToWorktreeOutcome::Buffer(bytes) => bytes.to_vec(),
        ToWorktreeOutcome::Process(MaybeDelayed::Immediate(mut read)) => {
            let mut bytes = Vec::new();
            read.read_to_end(&mut bytes).map_err(ReadError::of)?;
            bytes
        }
        ToWorktreeOutcome::Process(MaybeDelayed::Delayed(_)) => {
            return Err(ReadError("a filter delayed the file".into()));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-1: as git, a zero byte in the first 8000 bytes makes a file binary.
    #[test]
    fn git1_a_file_with_a_zero_byte_at_its_start_is_binary() {
        assert!(!is_binary(b"export const a = 1;\r\n"));
        assert!(!is_binary("Отчёт".as_bytes()));
        assert!(is_binary(b"PNG\0\x01"));
        let mut late = vec![b'a'; BINARY_PROBE];
        late.push(0);
        assert!(!is_binary(&late));
    }
}
