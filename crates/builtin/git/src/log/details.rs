//! What the panel of a commit shows (GIT-6): the whole message, the author and the date, the id, and the files
//! the commit changed against its first parent — a merge too: against another parent is the backlog. Read
//! with `gix` on a thread of the plugin; renames as the configuration of the repository says, as `git` does.

use gix::bstr::ByteSlice as _;

use super::ObjectId;
use crate::repository::{Read, ReadError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Details {
    pub id: ObjectId,
    pub parents: Vec<ObjectId>,
    pub author: String,
    pub email: String,
    /// When the author made it: seconds since 1970-01-01 UTC.
    pub time: i64,
    /// The committer when it is another person than the author, as after a rebase or a cherry-pick.
    pub committer: Option<String>,
    pub message: String,
    /// Sorted by path.
    pub files: Vec<ChangedFile>,
}

/// What a commit did to a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub kind: ChangeKind,
    /// The path in the repository after the commit; the one before it for a deleted file.
    pub path: String,
    /// The path before the commit, for a rename or a copy.
    pub old_path: Option<String>,
}

/// The details of a commit.
pub fn details(repository: &gix::Repository, id: ObjectId) -> Read<Details> {
    let commit = repository.find_commit(id).map_err(ReadError::of)?;
    let decoded = commit.decode().map_err(ReadError::of)?;
    let author = decoded.author().map_err(ReadError::of)?;
    let committer = decoded.committer().map_err(ReadError::of)?;
    let mailmap = repository.open_mailmap();
    let author = mailmap.resolve(author);
    let committer = mailmap.resolve(committer);
    let author_name = author.name.to_str_lossy().trim().to_owned();
    let committer_name = committer.name.to_str_lossy().trim().to_owned();
    let other_committer = (committer_name != author_name || committer.email != author.email)
        .then_some(committer_name);
    let parents: Vec<ObjectId> = commit.parent_ids().map(|parent| parent.detach()).collect();
    let files = changed_files(repository, &commit, parents.first().copied())?;
    Ok(Details {
        id,
        parents,
        author: author_name,
        email: author.email.to_str_lossy().trim().to_owned(),
        time: author.time.seconds,
        committer: other_committer,
        message: decoded.message.to_str_lossy().trim_end().to_owned(),
        files,
    })
}

/// The files of `commit` against `parent`, or against nothing for the first commit.
pub(crate) fn changed_files(
    repository: &gix::Repository,
    commit: &gix::Commit<'_>,
    parent: Option<ObjectId>,
) -> Read<Vec<ChangedFile>> {
    let tree = commit.tree().map_err(ReadError::of)?;
    let parent = match parent {
        Some(parent) => {
            let parent = repository.find_commit(parent).map_err(ReadError::of)?;
            Some(parent.tree().map_err(ReadError::of)?)
        }
        None => None,
    };
    let changes = repository
        .diff_tree_to_tree(parent.as_ref(), &tree, None)
        .map_err(ReadError::of)?;
    let mut files = Vec::new();
    for change in changes {
        use gix::object::tree::diff::ChangeDetached;
        let text = |location: &gix::bstr::BString| location.to_str_lossy().into_owned();
        let file = match change {
            ChangeDetached::Addition {
                location,
                entry_mode,
                ..
            } if !entry_mode.is_tree() => ChangedFile {
                kind: ChangeKind::Added,
                path: text(&location),
                old_path: None,
            },
            ChangeDetached::Deletion {
                location,
                entry_mode,
                ..
            } if !entry_mode.is_tree() => ChangedFile {
                kind: ChangeKind::Deleted,
                path: text(&location),
                old_path: None,
            },
            ChangeDetached::Modification {
                location,
                entry_mode,
                ..
            } if !entry_mode.is_tree() => ChangedFile {
                kind: ChangeKind::Modified,
                path: text(&location),
                old_path: None,
            },
            ChangeDetached::Rewrite {
                source_location,
                location,
                copy,
                entry_mode,
                ..
            } if !entry_mode.is_tree() => ChangedFile {
                kind: match copy {
                    true => ChangeKind::Copied,
                    false => ChangeKind::Renamed,
                },
                path: text(&location),
                old_path: Some(text(&source_location)),
            },
            _ => continue,
        };
        files.push(file);
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}
