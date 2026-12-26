//! The repository of the project (GIT-1, GIT-7): where it is, how it is opened, and its state in one
//! snapshot for the steps that come next — the branch, its upstream, how far ahead and behind, what is in
//! progress.
//!
//! The repository of the root of the project or of a directory above it, also a linked `git worktree` and a
//! submodule as a repository of its own (docs/decisions/0049). The ones inside of the project are found by
//! `roots.rs` (G51) and opened here as well.

use std::path::{Path, PathBuf};

use gix::bstr::ByteSlice;

use crate::run::Target;

/// What went wrong while reading: the text of `gix`, for the place of an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadError(pub String);

impl ReadError {
    pub(crate) fn of(error: impl std::fmt::Display) -> Self {
        Self(error.to_string())
    }
}

pub(crate) type Read<T> = Result<T, ReadError>;

/// Whether there is a repository for the project at `root` (absolute, without symbolic links): a walk up
/// the directories with a few `stat` calls and no reading of the repository, so it is done where it is asked
/// (docs/decisions/0053). The repository itself is opened by [`open`] on a thread of the plugin.
pub(crate) fn is_there_one(root: &Path) -> bool {
    gix::discover::upwards(root).is_ok()
}

/// How the repository of a project is read, by the trust of the project (SEC-2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// With every program its configuration names: filters, drivers of differences, hooks of the reads.
    Everything,
    /// So that no program of its configuration runs: [`open`] forgets them for `gix`, `run` empties or replaces
    /// them for the system `git`, the submodules are not looked into.
    WithoutPrograms,
    /// Not at all: no repository for the plugin, no read of the system `git`.
    Nothing,
}

/// SEC-2, question 3 of docs/decisions/0050, which the owner has not answered yet. As recommended there, the
/// repository of a project that is not trusted is read so that no program of its configuration runs; the
/// other answer, "not at all", is [`Reading::Nothing`] here. This is the one function that the answer changes:
/// [`open`] and the queue of the runs (`run::Queue`) ask it. Writes and the network are for a trusted project
/// only either way.
pub fn reading(trusted: bool) -> Reading {
    match trusted {
        true => Reading::Everything,
        false => Reading::WithoutPrograms,
    }
}

/// Opens the repository of the project at `root` as [`reading`] says.
///
/// For every project: `gix` never runs the system `git` to find its configuration, and the variables `GIT_*`
/// of the environment, such as the `GIT_INDEX_FILE` of a hook the application was started from, are not
/// used. [`Reading::WithoutPrograms`] forgets the programs that the configuration names for reading: the
/// filters (`filter.<name>.clean`, `smudge`, `process`) of every source of the configuration, so that the
/// attributes of the project cannot choose a program of the user either, and the drivers of differences
/// (`diff.<name>.command`, `textconv`). Nothing else that `gix` reads runs a program: it is built without
/// `fsmonitor`, credentials and the network, and runs no hooks.
pub(crate) fn open(root: &Path, trusted: bool) -> Read<Opened> {
    open_at(root, root, trusted)
}

/// Opens the repository of the directory `place` for the project at `root`, as [`open`] does.
pub(crate) fn open_at(place: &Path, root: &Path, trusted: bool) -> Read<Opened> {
    if reading(trusted) == Reading::Nothing {
        return Err(ReadError("the project is not trusted".into()));
    }
    let repository = gix::ThreadSafeRepository::discover_opts(
        place,
        gix::discover::upwards::Options::default(),
        |mut options, _trust| {
            options.permissions.config.git_binary = false;
            options.permissions.config.env = false;
            options.permissions.env.git_prefix = gix::sec::Permission::Deny;
            options.permissions.env.objects = gix::sec::Permission::Deny;
            options
        },
    )
    .map_err(ReadError::of)?;
    let mut repository = repository.to_thread_local();
    // Before they are forgotten: a read of the system `git` replaces each (`run`).
    let (filters, unnamed_filters) = driver_names(&repository, "filter");
    let (differs, unnamed_differs) = driver_names(&repository, "diff");
    let reading = reading(trusted);
    match reading {
        Reading::Everything => {}
        Reading::WithoutPrograms => forget_programs(&mut repository)?,
        Reading::Nothing => return Err(ReadError("the project is not trusted".into())),
    }
    if repository.git_dir_trust() != gix::sec::Trust::Full {
        no_probe_of_links(&mut repository)?;
    }
    let location = Location::of(&repository, root)?;
    Ok(Opened {
        repository: repository.into_sync(),
        location,
        filters,
        differs,
        unnamed_programs: unnamed_filters || unnamed_differs,
        reading,
    })
}

/// The sections of the configuration that name programs for reading, from every source.
fn forget_programs(repository: &mut gix::Repository) -> Read<()> {
    let mut config = repository.config_snapshot_mut();
    let with_programs: Vec<_> = config
        .sections_and_ids()
        .filter(|(section, _)| {
            let header = section.header();
            let name = header.name();
            let is_driver = header.subsection_name().is_some();
            name.eq_ignore_ascii_case(b"filter")
                || (name.eq_ignore_ascii_case(b"diff") && is_driver)
        })
        .map(|(_, id)| id)
        .collect();
    for id in with_programs {
        config.remove_section_by_id(id);
    }
    config.commit().map_err(ReadError::of)?;
    Ok(())
}

/// A repository of another owner, which `gix` trusts less: without a trusted `core.symlinks` its status finds
/// out whether the disk has links by making one and removing it, `__file_link<number>` in the root of the
/// working tree, on every status (`gix-fs`, `Capabilities::probe_symlink`). The watcher of the project would
/// tell about it, and the plugin would read the statuses again, and again. The systems the plugin runs on have
/// links (docs/decisions/0053).
fn no_probe_of_links(repository: &mut gix::Repository) -> Read<()> {
    if !cfg!(unix) {
        return Ok(());
    }
    let mut config = repository.config_snapshot_mut();
    config
        .append_config(["core.symlinks=true"], gix::config::Source::Api)
        .map_err(ReadError::of)?;
    config.commit().map_err(ReadError::of)?;
    Ok(())
}

/// The names of the filters (`section` is `filter`) or of the drivers of differences (`diff`) that the
/// configuration of the repository has, from every source `gix` reads: a read of the system `git` in a project
/// that is not trusted replaces the programs of each (`run`, docs/decisions/0053). The second value: a name
/// that is not Unicode is there, which an argument of `git` cannot name, so its program cannot be replaced
/// (docs/decisions/0062, finding 2 of the review A).
fn driver_names(repository: &gix::Repository, section: &str) -> (Vec<String>, bool) {
    let config = repository.config_snapshot();
    let sections = config.plumbing().sections_by_name(section);
    let mut unnamed = false;
    let names = sections.into_iter().flatten().filter_map(|section| {
        let name = section.header().subsection_name()?;
        let name = name.to_str().ok().map(str::to_owned);
        unnamed |= name.is_none();
        name
    });
    let mut names: Vec<String> = names.collect();
    names.sort();
    names.dedup();
    (names, unnamed)
}

/// The repository, opened for a trust of the project.
pub struct Opened {
    pub(crate) repository: gix::ThreadSafeRepository,
    pub location: Location,
    /// The names of the filters of the configuration, of every source.
    pub(crate) filters: Vec<String>,
    /// The names of the drivers of differences of the configuration, of every source.
    pub(crate) differs: Vec<String>,
    /// A filter or a driver of differences has a name that is not Unicode: see [`driver_names`].
    pub(crate) unnamed_programs: bool,
    pub(crate) reading: Reading,
}

impl Opened {
    /// Where the runs of `git` for this repository go.
    pub(crate) fn target(&self) -> Target {
        Target {
            directory: self.location.workdir.clone(),
            repository: self.location.common_dir.clone(),
            filters: self.filters.clone(),
            differs: self.differs.clone(),
            unnamed_programs: self.unnamed_programs,
        }
    }
}

/// Where the repository is, all without symbolic links.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    /// The root of the working tree: the root of the project or a directory above it.
    pub workdir: PathBuf,
    /// The directory of git of this working tree: `.git`, or `<common>/worktrees/<name>` of a `git worktree`,
    /// or `<superproject>/.git/modules/<name>` of a submodule.
    pub git_dir: PathBuf,
    /// The one with the objects, the references and the configuration; the same as `git_dir` but for a
    /// `git worktree`.
    pub common_dir: PathBuf,
    pub kind: Kind,
    /// Where the project is in the working tree, `/` between the names; empty when it is its root, and for a
    /// repository inside of the project.
    pub prefix: String,
    /// Where the working tree is in the project, for a repository inside of it (G51); empty for the one the
    /// root of the project is in.
    pub inside: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The working tree of `git init` or `git clone`.
    Main,
    /// A working tree of `git worktree add`.
    LinkedWorktree,
    /// The working tree of a submodule, as a repository of its own.
    Submodule,
}

impl Location {
    fn of(repository: &gix::Repository, root: &Path) -> Read<Self> {
        let real = |path: &Path| gix::path::realpath(path).map_err(ReadError::of);
        let workdir = repository
            .workdir()
            .ok_or_else(|| ReadError("the repository has no working tree".into()))?;
        let workdir = real(workdir)?;
        let (prefix, inside) = match (root.strip_prefix(&workdir), workdir.strip_prefix(root)) {
            (Ok(prefix), _) => (names(prefix), Some(String::new())),
            (Err(_), Ok(inside)) => (Some(String::new()), names(inside)),
            (Err(_), Err(_)) => {
                return Err(ReadError(format!(
                    "the project {} is not in the working tree {}",
                    root.display(),
                    workdir.display()
                )));
            }
        };
        let not_unicode = || ReadError("a name that is not Unicode".into());
        let prefix = prefix.ok_or_else(not_unicode)?;
        let inside = inside.ok_or_else(not_unicode)?;
        let kind = match repository.kind() {
            gix::repository::Kind::LinkedWorkTree => Kind::LinkedWorktree,
            gix::repository::Kind::Submodule => Kind::Submodule,
            gix::repository::Kind::Common => Kind::Main,
        };
        Ok(Self {
            git_dir: real(repository.git_dir())?,
            common_dir: real(repository.common_dir())?,
            workdir,
            kind,
            prefix,
            inside,
        })
    }

    /// The directories that the core watches for the plugin: the one of git and the common one. Absolute:
    /// the core names them so in the events.
    pub fn watched(&self) -> Vec<String> {
        let mut directories = vec![self.git_dir.to_string_lossy().into_owned()];
        if self.common_dir != self.git_dir {
            directories.push(self.common_dir.to_string_lossy().into_owned());
        }
        directories
    }

    /// The path of the repository, `/` between the names, of a path of the project: relative to its root or
    /// absolute. `None` when it is not in the working tree.
    pub(crate) fn in_repository(&self, path: &str, root: &Path) -> Option<String> {
        let path = Path::new(path);
        // An absolute path stays as it is.
        let path = root.join(path);
        names(path.strip_prefix(&self.workdir).ok()?).filter(|path| !path.is_empty())
    }

    /// The path of the project of a path of the repository; `None` when it is outside of the project.
    pub(crate) fn in_project(&self, path: &str) -> Option<String> {
        if !self.inside.is_empty() {
            return Some(format!("{}/{path}", self.inside));
        }
        if self.prefix.is_empty() {
            return Some(path.to_owned());
        }
        let rest = path.strip_prefix(&self.prefix)?.strip_prefix('/')?;
        (!rest.is_empty()).then(|| rest.to_owned())
    }
}

/// `/` between the names; `None` for `..` and names that are not Unicode.
fn names(path: &Path) -> Option<String> {
    let mut names = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::Normal(name) => names.push(name.to_str()?),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    Some(names.join("/"))
}

/// What the next steps read of the repository at once: the status bar, the list of branches, Commit, Pull
/// and the conflicts (GIT-2, GIT-4, GIT-5, GIT-7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub head: Head,
    /// The branch it fetches from, when the configuration names one.
    pub upstream: Option<Upstream>,
    /// What waits to be continued or aborted.
    pub operation: Option<Operation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    /// On a branch with commits: its short name and the full id of its commit.
    Branch { name: String, commit: String },
    /// On a branch without commits yet, as after `git init`.
    Unborn { name: String },
    /// Not on a branch: the full id of the commit, as during a rebase.
    Detached { commit: String },
}

impl Head {
    /// The commit of HEAD, `None` before the first one: what the bases come from.
    pub fn commit(&self) -> Option<&str> {
        match self {
            Self::Branch { commit, .. } | Self::Detached { commit } => Some(commit),
            Self::Unborn { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    /// Short: `origin/main`.
    pub name: String,
    /// The commits of the branch that the upstream does not have, and the other way round; `None` when the
    /// upstream branch is not fetched yet.
    pub ahead_behind: Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
    /// `git am`.
    ApplyMailbox,
}

/// The state of the repository now.
pub(crate) fn snapshot(repository: &gix::Repository) -> Read<Snapshot> {
    let head = repository.head().map_err(ReadError::of)?;
    let name = head.referent_name().map(|name| name.to_owned());
    let commit = head.id().map(|id| id.to_string());
    let head_now = match (name.as_ref(), commit) {
        (Some(name), Some(commit)) => Head::Branch {
            name: name.shorten().to_string(),
            commit,
        },
        (Some(name), None) => Head::Unborn {
            name: name.shorten().to_string(),
        },
        (None, Some(commit)) => Head::Detached { commit },
        (None, None) => return Err(ReadError("HEAD names nothing".into())),
    };
    let upstream = match head_now.commit() {
        Some(commit) => upstream(repository, &head, commit)?,
        None => None,
    };
    let operation = repository.state().map(|state| {
        use gix::state::InProgress;
        match state {
            InProgress::Merge => Operation::Merge,
            InProgress::Rebase | InProgress::RebaseInteractive => Operation::Rebase,
            InProgress::CherryPick | InProgress::CherryPickSequence => Operation::CherryPick,
            InProgress::Revert | InProgress::RevertSequence => Operation::Revert,
            InProgress::Bisect => Operation::Bisect,
            InProgress::ApplyMailbox | InProgress::ApplyMailboxRebase => Operation::ApplyMailbox,
        }
    });
    Ok(Snapshot {
        head: head_now,
        upstream,
        operation,
    })
}

/// The upstream of the branch of `head`, if it is on one.
fn upstream(
    repository: &gix::Repository,
    head: &gix::Head<'_>,
    commit: &str,
) -> Read<Option<Upstream>> {
    let Some(branch) = head.referent_name() else {
        return Ok(None);
    };
    let Some(tracking) =
        repository.branch_remote_tracking_ref_name(branch, gix::remote::Direction::Fetch)
    else {
        return Ok(None);
    };
    let tracking = tracking.map_err(ReadError::of)?;
    let name = tracking.shorten().to_string();
    let Some(mut remote) = repository
        .try_find_reference(tracking.as_ref())
        .map_err(ReadError::of)?
    else {
        return Ok(Some(Upstream {
            name,
            ahead_behind: None,
        }));
    };
    let remote = remote.peel_to_id().map_err(ReadError::of)?.detach();
    let local = gix::ObjectId::from_hex(commit.as_bytes()).map_err(ReadError::of)?;
    let counts = repository
        .ahead_behind_counts(local, remote)
        .map_err(ReadError::of)?;
    let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    Ok(Some(Upstream {
        name,
        ahead_behind: Some((count(counts.ahead), count(counts.behind))),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn location(workdir: &str, prefix: &str) -> Location {
        Location {
            workdir: workdir.into(),
            git_dir: format!("{workdir}/.git").into(),
            common_dir: format!("{workdir}/.git").into(),
            kind: Kind::Main,
            prefix: prefix.into(),
            inside: String::new(),
        }
    }

    /// G51: a repository inside of the project has the paths of the project below its directory, and no others.
    #[test]
    fn g51_the_paths_of_a_repository_inside_of_the_project() {
        let project = Path::new("/w");
        let library = Location {
            inside: "libs/ui".into(),
            ..location("/w/libs/ui", "")
        };
        let of = |path: &str| library.in_repository(path, project);
        assert_eq!(of("libs/ui/src/a.ts"), Some("src/a.ts".into()));
        assert_eq!(of("/w/libs/ui/src/a.ts"), Some("src/a.ts".into()));
        assert_eq!(
            (of("libs/ui"), of("libs/uikit/a.ts"), of("a.ts")),
            (None, None, None)
        );
        assert_eq!(
            library.in_project("src/a.ts"),
            Some("libs/ui/src/a.ts".into())
        );
    }

    /// GIT-1: the paths of the project and of the repository, when the project is the root of the working tree
    /// and when it is a directory in it.
    #[test]
    fn git1_the_paths_of_the_project_are_paths_of_the_repository() {
        let root = location("/w", "");
        assert_eq!(
            root.in_repository("src/a.ts", Path::new("/w")),
            Some("src/a.ts".into())
        );
        assert_eq!(
            root.in_repository("/w/src/a.ts", Path::new("/w")),
            Some("src/a.ts".into())
        );
        assert_eq!(root.in_repository("/elsewhere/a.ts", Path::new("/w")), None);
        assert_eq!(
            root.in_repository("", Path::new("/w")),
            None,
            "the root is no file"
        );
        assert_eq!(root.in_project("src/a.ts"), Some("src/a.ts".into()));

        let inside = location("/w", "packages/app");
        let project = Path::new("/w/packages/app");
        assert_eq!(
            inside.in_repository("src/a.ts", project),
            Some("packages/app/src/a.ts".into())
        );
        assert_eq!(
            inside.in_repository("/w/README.md", project),
            Some("README.md".into())
        );
        assert_eq!(
            inside.in_project("packages/app/src/a.ts"),
            Some("src/a.ts".into())
        );
        assert_eq!(inside.in_project("packages/application/a.ts"), None);
        assert_eq!(inside.in_project("README.md"), None);
        assert_eq!(inside.in_project("packages/app"), None);
    }

    /// GIT-1: the directories of a `git worktree` are two, of another repository one.
    #[test]
    fn git1_the_directories_of_git_are_watched() {
        assert_eq!(location("/w", "").watched(), ["/w/.git"]);
        let linked = Location {
            git_dir: "/main/.git/worktrees/w".into(),
            common_dir: "/main/.git".into(),
            kind: Kind::LinkedWorktree,
            ..location("/w", "")
        };
        assert_eq!(linked.watched(), ["/main/.git/worktrees/w", "/main/.git"]);
    }
}
