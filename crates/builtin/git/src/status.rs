//! The statuses of the files of the project for the core (GIT-1): what `gix status` says, in the seven
//! states of `vcs.file-state`. Runs on the thread `git.status`; a newer status stops an older one
//! (`crate::Git::want_statuses`). The same walk gives the window Commit its changes (GIT-2, step 6):
//! what a commit of each file would do against HEAD, with the name a rename came from.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gix::{
    bstr::{BStr, ByteSlice},
    status::{
        UntrackedFiles, index_worktree,
        plumbing::index_as_worktree::{Change, EntryStatus},
    },
};
use webcyclone_plugin_api::vcs::{FileState, FileStatus};

use crate::{
    commit::{Change as Changed, Kind, Outside},
    repository::{Location, Opened, Read, ReadError, Reading},
    roots,
    untracked::{self, New},
};

/// How many threads of its own the status of `gix` takes for the files that changed on the disk, besides the
/// walk of the directories and the comparison of HEAD and the index: the default of `gix` on macOS, on every
/// system (`crates/plugin_api/GUIDE.md`, "Блокирующая работа", rule 4).
const THREADS: usize = 3;

/// What one file is in the index (against HEAD) and in the working tree (against the index), as the columns
/// X and Y of `git status --porcelain`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Columns {
    index: Option<Staged>,
    worktree: Option<Unstaged>,
    conflict: bool,
    untracked: bool,
    ignored: bool,
    /// A directory of the walk, collapsed: all that is in it has the status.
    directory: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Staged {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unstaged {
    Modified,
    Deleted,
    /// `git add --intent-to-add`.
    Added,
}

impl Columns {
    /// One color for a file: the conflict first, then what the file is on the disk now.
    fn state(self) -> FileState {
        if self.conflict {
            return FileState::Conflicted;
        }
        match (self.index, self.worktree) {
            (_, Some(Unstaged::Deleted)) => FileState::Deleted,
            // Removed from the index and there on the disk: untracked again.
            (Some(Staged::Deleted), _) if self.untracked => FileState::Untracked,
            (Some(Staged::Deleted), _) => FileState::Deleted,
            (Some(Staged::Added), _) | (None, Some(Unstaged::Added)) => FileState::Added,
            (Some(Staged::Renamed), _) => FileState::Renamed,
            (Some(Staged::Modified), _) | (_, Some(Unstaged::Modified)) => FileState::Modified,
            (None, None) if self.untracked => FileState::Untracked,
            (None, None) => FileState::Ignored,
        }
    }
}

/// What one status walk found: for the core and for the window Commit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Statuses {
    pub(crate) files: Vec<FileStatus>,
    pub(crate) changes: Vec<Changed>,
    /// What git does not track beside them (G6).
    pub(crate) outside: Outside,
    /// How the repository tells names apart: the names of git are put to the ones of the disk with it.
    pub(crate) names: crate::names::Names,
    /// The ignored directories with a repository of the project inside, by their paths in the project (G51): what is
    /// around the repository is ignored, and the repository is not.
    pub(crate) split: Vec<String>,
}

impl Columns {
    /// What a commit of the file would do against HEAD (step 6); `None` for nothing, such as an ignored file
    /// or one added to the index and deleted from the disk again.
    fn kind(self, renamed_from: Option<&String>) -> Option<Kind> {
        if self.conflict {
            return Some(Kind::Conflicted);
        }
        match (self.index, self.worktree) {
            // In the index only: HEAD has it not, nor does the disk.
            (Some(Staged::Added), Some(Unstaged::Deleted)) => None,
            (_, Some(Unstaged::Deleted)) => Some(Kind::Deleted),
            // `git rm --cached`: there on the disk and untracked again.
            (Some(Staged::Deleted), _) if self.untracked => Some(Kind::Untracked),
            (Some(Staged::Deleted), _) => Some(Kind::Deleted),
            (Some(Staged::Renamed), _) => match renamed_from {
                Some(from) => Some(Kind::Renamed { from: from.clone() }),
                None => Some(Kind::Added),
            },
            (Some(Staged::Added), _) | (None, Some(Unstaged::Added)) => Some(Kind::Added),
            (Some(Staged::Modified), _) | (_, Some(Unstaged::Modified)) => Some(Kind::Modified),
            (None, None) if self.untracked => Some(Kind::Untracked),
            (None, None) => None,
        }
    }
}

/// The statuses of the files of the project, sorted by path; `None` when `stop` was set meanwhile: `gix` gives
/// what it had by then without an error, which is not every file (`docs/plans/stage-3/report-step-1-git.md`).
/// `inner` are the directories of the repositories inside of this one that the plugin reads by themselves (G51): their
/// files are not of this repository, and this one says nothing of them.
pub(crate) fn statuses(
    opened: &Opened,
    stop: &Arc<AtomicBool>,
    inner: &[String],
) -> Read<Option<Statuses>> {
    let repository = opened.repository.to_thread_local();
    let location = &opened.location;
    let mut columns: BTreeMap<String, Columns> = BTreeMap::new();
    let mut renames: BTreeMap<String, String> = BTreeMap::new();
    let submodules = match opened.reading {
        Reading::Everything if inner.is_empty() => {
            gix::status::Submodule::AsConfigured { check_dirty: true }
        }
        // The status of a submodule runs the filters of its own configuration: only its commit then. And only its commit
        // when its files are read by themselves.
        _ => gix::status::Submodule::Given {
            ignore: gix::submodule::config::Ignore::Dirty,
            check_dirty: false,
        },
    };
    let platform = repository
        .status(gix::progress::Discard)
        .map_err(ReadError::of)?
        // Each new file has a flag of its own in the window Commit (G6, GT-30).
        .untracked_files(UntrackedFiles::Files)
        .index_worktree_submodules(submodules)
        .index_worktree_options_mut(|options| options.thread_limit = Some(THREADS))
        .tree_index_track_renames(gix::status::tree_index::TrackRenames::AsConfigured)
        .dirwalk_options(|options| {
            options.emit_ignored(Some(gix::dir::walk::EmissionMode::CollapseDirectory))
        })
        .should_interrupt_owned(stop.clone());
    // Only the project, when it is a directory of the working tree.
    let patterns = match location.prefix.is_empty() {
        true => Vec::new(),
        false => vec![location.prefix.clone().into()],
    };
    let items = platform.into_iter(patterns).map_err(ReadError::of)?;
    for item in items {
        if stop.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let item = match item {
            Ok(item) => item,
            Err(_) if stop.load(Ordering::SeqCst) => return Ok(None),
            Err(error) => return Err(ReadError::of(error)),
        };
        take(&mut columns, &mut renames, item);
    }
    if stop.load(Ordering::SeqCst) {
        return Ok(None);
    }
    let split = leave_the_inner(location, &mut columns, inner);
    let new = new_files(&repository, location, &columns, inner)?;
    let changes = changes(location, &columns, &renames, &new);
    let outside = outside(location, &columns, &new);
    // Another commit of a submodule is a change of this repository. As a status it would be the one of every file of the
    // submodule, which has its own.
    columns.retain(|path, _| !inner.iter().any(|it| it == path.trim_end_matches('/')));
    Ok(Some(Statuses {
        files: in_project(location, columns, &new),
        changes,
        outside,
        names: crate::names::Names::of(&repository),
        split,
    }))
}

/// Takes out what is not tracked here because it is of a repository inside, and the ignored directories around one: their
/// paths in the project. Such a directory has no one status, and the walk gives it as one.
fn leave_the_inner(
    location: &Location,
    columns: &mut BTreeMap<String, Columns>,
    inner: &[String],
) -> Vec<String> {
    let mut split = Vec::new();
    columns.retain(|path, columns| {
        let path = path.trim_end_matches('/');
        let is_loose = columns.untracked || columns.ignored;
        if is_loose && inner.iter().any(|it| roots::is_in(path, it)) {
            return false;
        }
        if columns.ignored && inner.iter().any(|it| roots::is_in(it, path)) {
            split.extend(location.in_project(path));
            return false;
        }
        true
    });
    split
}

/// The new files of the project: only the index knows whether git tracks something beside them. A directory with a
/// repository inside is not a new one as a whole either.
fn new_files(
    repository: &gix::Repository,
    location: &Location,
    columns: &BTreeMap<String, Columns>,
    inner: &[String],
) -> Read<New> {
    let untracked: Vec<String> = columns
        .iter()
        .filter(|(_, columns)| columns.kind(None) == Some(Kind::Untracked))
        .filter(|(path, _)| location.in_project(path).is_some())
        .map(|(path, columns)| named(path, columns))
        .collect();
    if untracked.is_empty() {
        return Ok(New::default());
    }
    let index = repository.index_or_empty().map_err(ReadError::of)?;
    let base = match location.prefix.len() {
        0 => 0,
        prefix => prefix + 1,
    };
    let files: Vec<&str> = untracked.iter().map(String::as_str).collect();
    Ok(untracked::fold(&files, base, &|directory| {
        index.prefixed_entries_range(directory.into()).is_some()
            || inner.iter().any(|it| it.starts_with(directory))
    }))
}

/// The path of an entry of the walk: a directory of it ends with `/`.
fn named(path: &str, columns: &Columns) -> String {
    let bare = path.strip_suffix('/').unwrap_or(path);
    match columns.directory || path.ends_with('/') {
        true => format!("{bare}/"),
        false => bare.to_owned(),
    }
}

/// The changes of the files of the project for the window Commit: the ones of the repository by path, then the new files.
/// A path that ends with `/` is a directory of new files: the commit adds all that is in it.
fn changes(
    location: &Location,
    columns: &BTreeMap<String, Columns>,
    renames: &BTreeMap<String, String>,
    new: &New,
) -> Vec<Changed> {
    let of_the_repository = columns.iter().filter_map(|(path, columns)| {
        let kind = columns.kind(renames.get(path))?;
        (kind != Kind::Untracked).then(|| (path.clone(), kind))
    });
    let new = new.shown.iter();
    let changes = of_the_repository.chain(new.map(|path| (path.clone(), Kind::Untracked)));
    let changes = changes.filter_map(|(path, kind)| {
        Some(Changed {
            in_project: location.in_project(&path)?,
            path,
            kind,
        })
    });
    changes.collect()
}

/// What the repository ignores in the project, and the directories where it tracks nothing.
fn outside(location: &Location, columns: &BTreeMap<String, Columns>, new: &New) -> Outside {
    let ignored = columns
        .iter()
        .filter(|(_, columns)| columns.ignored && columns.state() == FileState::Ignored);
    let ignored = ignored.filter_map(|(path, of)| location.in_project(&named(path, of)));
    let directories = new.directories.iter();
    Outside {
        ignored: ignored.collect(),
        new_directories: directories
            .filter_map(|path| location.in_project(path))
            .collect(),
    }
}

fn take(
    columns: &mut BTreeMap<String, Columns>,
    renames: &mut BTreeMap<String, String>,
    item: gix::status::Item,
) {
    use gix::diff::index::ChangeRef;

    match item {
        gix::status::Item::TreeIndex(change) => match change {
            ChangeRef::Addition { location, .. } => {
                if let Some(file) = slot(columns, location.as_ref()) {
                    file.index = Some(Staged::Added);
                }
            }
            ChangeRef::Deletion { location, .. } => {
                if let Some(file) = slot(columns, location.as_ref()) {
                    file.index = Some(Staged::Deleted);
                }
            }
            ChangeRef::Modification { location, .. } => {
                if let Some(file) = slot(columns, location.as_ref()) {
                    file.index = Some(Staged::Modified);
                }
            }
            ChangeRef::Rewrite {
                location,
                source_location,
                copy,
                ..
            } => {
                if let Some(file) = slot(columns, location.as_ref()) {
                    file.index = Some(if copy { Staged::Added } else { Staged::Renamed });
                }
                if !copy && let Ok(from) = source_location.as_ref().to_str() {
                    let to = location.as_ref().to_str().unwrap_or_default();
                    renames.insert(to.to_owned(), from.to_owned());
                }
            }
        },
        gix::status::Item::IndexWorktree(item) => match item {
            index_worktree::Item::Modification {
                rela_path, status, ..
            } => {
                let Some(file) = slot(columns, rela_path.as_ref()) else {
                    return;
                };
                match status {
                    EntryStatus::Conflict { .. } => file.conflict = true,
                    EntryStatus::Change(Change::Removed) => file.worktree = Some(Unstaged::Deleted),
                    EntryStatus::Change(
                        Change::Type { .. }
                        | Change::Modification { .. }
                        | Change::SubmoduleModification(_),
                    ) => file.worktree = Some(Unstaged::Modified),
                    EntryStatus::IntentToAdd => file.worktree = Some(Unstaged::Added),
                    // Only the time of the file changed: nothing to show.
                    EntryStatus::NeedsUpdate(_) => {}
                }
            }
            index_worktree::Item::DirectoryContents { entry, .. }
            | index_worktree::Item::Rewrite {
                dirwalk_entry: entry,
                ..
            } => {
                let Some(file) = slot(columns, entry.rela_path.as_ref()) else {
                    return;
                };
                file.directory |= entry.disk_kind == Some(gix::dir::entry::Kind::Directory);
                match entry.status {
                    gix::dir::entry::Status::Untracked => file.untracked = true,
                    gix::dir::entry::Status::Ignored(_) => file.ignored = true,
                    gix::dir::entry::Status::Tracked | gix::dir::entry::Status::Pruned => {}
                }
            }
        },
    }
}

/// The columns of a file; a name that is not Unicode has none.
fn slot<'a>(columns: &'a mut BTreeMap<String, Columns>, path: &BStr) -> Option<&'a mut Columns> {
    let path = path.to_str().ok()?;
    Some(columns.entry(path.to_owned()).or_default())
}

/// The paths of the project with their states; a path outside of it is left out. A directory where git tracks nothing has
/// one state, and its new files have none of their own.
fn in_project(
    location: &Location,
    columns: BTreeMap<String, Columns>,
    new: &New,
) -> Vec<FileStatus> {
    let loose: BTreeSet<&str> = new.loose.iter().map(String::as_str).collect();
    let directories = new.directories.iter().filter_map(|path| {
        Some(FileStatus {
            path: location.in_project(path)?,
            state: FileState::Untracked,
        })
    });
    let statuses = columns.into_iter().filter_map(|(path, columns)| {
        let is_something = columns.index.is_some()
            || columns.worktree.is_some()
            || columns.conflict
            || columns.untracked
            || columns.ignored;
        let state = columns.state();
        if !is_something || state == FileState::Untracked && !loose.contains(path.as_str()) {
            return None;
        }
        // A collapsed directory ends with `/`.
        let path = path.strip_suffix('/').unwrap_or(&path);
        Some(FileStatus {
            path: location.in_project(path)?,
            state,
        })
    });
    let mut statuses: Vec<FileStatus> = statuses.chain(directories).collect();
    statuses.sort_by(|one, other| one.path.cmp(&other.path));
    statuses
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(index: Option<Staged>, worktree: Option<Unstaged>) -> FileState {
        Columns {
            index,
            worktree,
            ..Columns::default()
        }
        .state()
    }

    /// GIT-1: one color for each pair of columns of `git status --porcelain`.
    #[test]
    fn git1_a_file_has_one_state() {
        use Staged as S;
        use Unstaged as U;
        assert_eq!(state(Some(S::Modified), None), FileState::Modified);
        assert_eq!(state(None, Some(U::Modified)), FileState::Modified);
        assert_eq!(state(Some(S::Added), Some(U::Modified)), FileState::Added);
        assert_eq!(state(Some(S::Added), Some(U::Deleted)), FileState::Deleted);
        assert_eq!(
            state(Some(S::Renamed), Some(U::Modified)),
            FileState::Renamed
        );
        assert_eq!(state(Some(S::Deleted), None), FileState::Deleted);
        assert_eq!(state(None, Some(U::Deleted)), FileState::Deleted);
        assert_eq!(state(None, Some(U::Added)), FileState::Added);
        let untracked = Columns {
            index: Some(S::Deleted),
            untracked: true,
            ..Columns::default()
        };
        assert_eq!(untracked.state(), FileState::Untracked, "`git rm --cached`");
        let conflict = Columns {
            index: Some(S::Modified),
            conflict: true,
            ..Columns::default()
        };
        assert_eq!(conflict.state(), FileState::Conflicted);
        let ignored = Columns {
            ignored: true,
            ..Columns::default()
        };
        assert_eq!(ignored.state(), FileState::Ignored);
    }

    /// GIT-1: a collapsed directory is one entry without its `/`; what is outside of the project is left out.
    #[test]
    fn git1_the_statuses_are_of_the_project() {
        let location = Location {
            workdir: "/w".into(),
            git_dir: "/w/.git".into(),
            common_dir: "/w/.git".into(),
            kind: crate::repository::Kind::Main,
            prefix: "app".into(),
            inside: String::new(),
        };
        let mut columns = BTreeMap::new();
        let ignored = Columns {
            ignored: true,
            ..Columns::default()
        };
        columns.insert("app/node_modules/".to_owned(), ignored);
        columns.insert(
            "README.md".to_owned(),
            Columns {
                worktree: Some(Unstaged::Modified),
                ..Columns::default()
            },
        );
        columns.insert("app/a.ts".to_owned(), Columns::default());
        let statuses = in_project(&location, columns, &New::default());
        assert_eq!(
            statuses,
            [FileStatus {
                path: "node_modules".into(),
                state: FileState::Ignored
            }]
        );
    }
}
