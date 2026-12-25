//! What the panel of a commit shows (GIT-6): the whole message, the author and the date, the id, and the files
//! the commit changed against its first parent — a merge too: against another parent is the backlog. Read
//! with `gix` on a thread of the plugin; renames as the configuration of the repository says, as `git` does.

use std::{ops::Range, sync::LazyLock};

use gix::bstr::ByteSlice as _;
use regex::Regex;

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
    /// Where the message names other commits of the repository by their hashes, and which (G13).
    pub hashes: Vec<(Range<usize>, ObjectId)>,
    /// The commit has a signature (G13): what it is worth, `git` says.
    pub is_signed: bool,
    /// Against the first parent, sorted by path.
    pub files: Vec<ChangedFile>,
    /// Of a merge the files against each of its parents (G43); empty for another commit.
    pub against_parents: Vec<Vec<ChangedFile>>,
}

impl Details {
    /// The files of a merge that are as no parent has them: what was put together, or changed, in the merge itself.
    pub fn own_of_the_merge(&self) -> Vec<ChangedFile> {
        let Some((first, others)) = self.against_parents.split_first() else {
            return self.files.clone();
        };
        let has = |files: &[ChangedFile], path: &str| files.iter().any(|file| file.path == path);
        let own = first.iter();
        let own = own.filter(|file| others.iter().all(|other| has(other, &file.path)));
        own.cloned().collect()
    }
}

/// A word that may be a hash: git writes seven signs of it at least.
static HASH: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\b[0-9a-f]{7,64}\b").ok());
/// How many of them are looked for in a message: each is a look into the objects.
const MOST_HASHES: usize = 50;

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
    let against_parents = match parents.as_slice() {
        [_, others @ ..] if !others.is_empty() => {
            let others = others.iter();
            let others = others.map(|parent| changed_files(repository, &commit, Some(*parent)));
            let mut all = vec![files.clone()];
            for other in others {
                all.push(other?);
            }
            all
        }
        _ => Vec::new(),
    };
    let message = decoded.message.to_str_lossy().trim_end().to_owned();
    // `gpgsig`, or `gpgsig-sha256`: a signature of GPG, of SSH or of X.509.
    let mut headers = decoded.extra_headers.iter();
    let is_signed = headers.any(|(name, _)| name.starts_with(b"gpgsig"));
    Ok(Details {
        id,
        parents,
        author: author_name,
        email: author.email.to_str_lossy().trim().to_owned(),
        time: author.time.seconds,
        committer: other_committer,
        hashes: hashes(repository, &message),
        message,
        is_signed,
        files,
        against_parents,
    })
}

/// What a folder has in the tree of a commit (G43): its folders first, each part by name; the root is the empty path. A
/// submodule has no files here.
pub(crate) fn folder_at(
    repository: &gix::Repository,
    commit: ObjectId,
    folder: &str,
) -> Read<Vec<(String, bool)>> {
    let commit = repository.find_commit(commit).map_err(ReadError::of)?;
    let mut tree = commit.tree().map_err(ReadError::of)?;
    if !folder.is_empty() {
        let entry = tree.lookup_entry_by_path(folder).map_err(ReadError::of)?;
        let Some(entry) = entry.filter(|entry| entry.mode().is_tree()) else {
            return Ok(Vec::new());
        };
        let id = entry.object_id();
        tree = repository.find_tree(id).map_err(ReadError::of)?;
    }
    let mut entries = Vec::new();
    for entry in tree.iter() {
        let entry = entry.map_err(ReadError::of)?;
        if !entry.mode().is_commit() {
            let name = entry.filename().to_str_lossy().into_owned();
            entries.push((name, entry.mode().is_tree()));
        }
    }
    entries.sort_by_key(|(name, is_folder)| (!is_folder, name.to_lowercase()));
    Ok(entries)
}

/// The words of a message that are the hash, or the start of the hash, of one commit of the repository.
fn hashes(repository: &gix::Repository, message: &str) -> Vec<(Range<usize>, ObjectId)> {
    let words = HASH.iter().flat_map(|hash| hash.find_iter(message));
    let known = words.take(MOST_HASHES).filter_map(|word| {
        let id = repository.rev_parse_single(word.as_str()).ok()?;
        // A branch may have such a name.
        let is_its_hash = id.to_string().starts_with(word.as_str());
        let is_a_commit = id.object().ok()?.kind == gix::object::Kind::Commit;
        (is_its_hash && is_a_commit).then(|| (word.range(), id.detach()))
    });
    known.collect()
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
