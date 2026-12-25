//! The statuses of the files of the project for the core (GIT-1): what `gix status` says, in the seven
//! states of `vcs.file-state`. Runs on the thread `git.status`; a newer status stops an older one
//! (`crate::Git::want_statuses`). The same walk gives the window Commit its changes (GIT-2, step 6):
//! what a commit of each file would do against HEAD, with the name a rename came from.

use std::{
    collections::BTreeMap,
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
    commit::{Change as Changed, Kind},
    repository::{Location, Opened, Read, ReadError, Reading},
    roots,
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

/// What each file is, by its path in the repository, and where the renamed ones come from.
type Walked = (BTreeMap<String, Columns>, BTreeMap<String, String>);

/// The statuses of the files of the project, sorted by path; `None` when `stop` was set meanwhile: `gix` gives
/// what it had by then without an error, which is not every file (`docs/plans/stage-3/report-step-1-git.md`).
/// `inner` are the directories of the repositories inside of this one that the plugin reads by themselves (G51): their
/// files are not of this repository, and this one says nothing of them.
pub(crate) fn statuses(
    opened: &Opened,
    stop: &Arc<AtomicBool>,
    inner: &[String],
) -> Read<Option<Statuses>> {
    let location = &opened.location;
    // Only the project, when it is a directory of the working tree.
    let patterns = match location.prefix.is_empty() {
        true => Vec::new(),
        false => vec![location.prefix.clone()],
    };
    let read_inside = !inner.is_empty();
    let walked = walk(
        opened,
        stop,
        UntrackedFiles::Collapsed,
        patterns,
        read_inside,
    )?;
    let Some((mut columns, renames)) = walked else {
        return Ok(None);
    };
    let holds_one = |(path, columns): &(&String, &Columns)| {
        let path = path.trim_end_matches('/');
        (columns.untracked || columns.ignored) && inner.iter().any(|it| roots::is_in(it, path))
    };
    let holding = columns.iter().filter(holds_one);
    let holding: Vec<(String, bool)> = holding
        .map(|(path, columns)| (path.clone(), columns.untracked))
        .collect();
    let mut split = Vec::new();
    for (path, is_untracked) in holding {
        columns.remove(&path);
        let directory = path.trim_end_matches('/').to_owned();
        if inner.contains(&directory) {
            continue;
        }
        // The directory has no one status any more: git has it as ignored whole, and lists what is untracked in it.
        if !is_untracked {
            split.extend(location.in_project(&directory));
            continue;
        }
        let pattern = vec![format!(":(literal){directory}")];
        let walked = walk(opened, stop, UntrackedFiles::Files, pattern, read_inside)?;
        let Some((files, _)) = walked else {
            return Ok(None);
        };
        let is_ours = |path: &String| !inner.iter().any(|it| roots::is_in(path, it));
        columns.extend(files.into_iter().filter(|(path, _)| is_ours(path)));
    }
    let changes = changes(location, &columns, &renames);
    // Another commit of a submodule is a change of this repository. As a status it would be the one of every file of the
    // submodule, which has its own.
    columns.retain(|path, _| !inner.iter().any(|it| it == path.trim_end_matches('/')));
    Ok(Some(Statuses {
        files: in_project(location, columns),
        changes,
        names: crate::names::Names::of(&opened.repository.to_thread_local()),
        split,
    }))
}

/// One walk of `gix status` over what the patterns name; `None` when `stop` was set.
fn walk(
    opened: &Opened,
    stop: &Arc<AtomicBool>,
    untracked: UntrackedFiles,
    patterns: Vec<String>,
    read_inside: bool,
) -> Read<Option<Walked>> {
    let repository = opened.repository.to_thread_local();
    let mut columns: BTreeMap<String, Columns> = BTreeMap::new();
    let mut renames: BTreeMap<String, String> = BTreeMap::new();
    let submodules = match opened.reading {
        Reading::Everything if !read_inside => {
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
        .untracked_files(untracked)
        .index_worktree_submodules(submodules)
        .index_worktree_options_mut(|options| options.thread_limit = Some(THREADS))
        .tree_index_track_renames(gix::status::tree_index::TrackRenames::AsConfigured)
        .dirwalk_options(|options| {
            options.emit_ignored(Some(gix::dir::walk::EmissionMode::CollapseDirectory))
        })
        .should_interrupt_owned(stop.clone());
    let patterns: Vec<gix::bstr::BString> = patterns.into_iter().map(Into::into).collect();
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
    match stop.load(Ordering::SeqCst) {
        true => Ok(None),
        false => Ok(Some((columns, renames))),
    }
}

/// The changes of the files of the project for the window Commit, by path.
fn changes(
    location: &Location,
    columns: &BTreeMap<String, Columns>,
    renames: &BTreeMap<String, String>,
) -> Vec<Changed> {
    let changes = columns.iter().filter_map(|(path, columns)| {
        let kind = columns.kind(renames.get(path))?;
        // A collapsed directory of untracked files ends with `/`: the commit adds all that is in it.
        let bare = path.strip_suffix('/').unwrap_or(path);
        let in_project = location.in_project(bare)?;
        let (path, in_project) = match columns.directory || path.ends_with('/') {
            true => (format!("{bare}/"), format!("{in_project}/")),
            false => (path.clone(), in_project),
        };
        Some(Changed {
            path,
            in_project,
            kind,
        })
    });
    changes.collect()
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

/// The paths of the project with their states; a path outside of it is left out.
fn in_project(location: &Location, columns: BTreeMap<String, Columns>) -> Vec<FileStatus> {
    let statuses = columns.into_iter().filter_map(|(path, columns)| {
        let is_something = columns.index.is_some()
            || columns.worktree.is_some()
            || columns.conflict
            || columns.untracked
            || columns.ignored;
        if !is_something {
            return None;
        }
        // A collapsed directory ends with `/`.
        let path = path.strip_suffix('/').unwrap_or(&path);
        Some(FileStatus {
            path: location.in_project(path)?,
            state: columns.state(),
        })
    });
    statuses.collect()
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
        let statuses = in_project(&location, columns);
        assert_eq!(
            statuses,
            [FileStatus {
                path: "node_modules".into(),
                state: FileState::Ignored
            }]
        );
    }
}
