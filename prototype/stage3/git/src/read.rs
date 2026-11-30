//! What the plugin reads with `gix`, in forms that can be compared with the output of `git` line by line.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use gix::{
    bstr::{BStr, ByteSlice},
    dir::walk::EmissionMode,
    status::{
        UntrackedFiles, index_worktree,
        plumbing::index_as_worktree::{Change, Conflict, EntryStatus},
    },
};

use crate::R;

/// Where the repository of a project directory is (GIT-1, step 3 of the plan).
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    pub workdir: Option<PathBuf>,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub kind: String,
    pub head: String,
}

pub fn discover(directory: &Path) -> R<Found> {
    let repo = gix::discover(directory)?;
    let kind = match repo.kind() {
        gix::repository::Kind::Common if repo.is_bare() => "bare",
        gix::repository::Kind::Common => "common",
        gix::repository::Kind::Submodule => "submodule",
        gix::repository::Kind::LinkedWorkTree => "worktree",
    };
    Ok(Found {
        workdir: repo.workdir().map(canonical),
        git_dir: canonical(repo.git_dir()),
        common_dir: canonical(repo.common_dir()),
        kind: kind.into(),
        head: head(&repo)?,
    })
}

pub fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

/// `branch main`, `detached <id>` or `unborn main`.
pub fn head(repo: &gix::Repository) -> R<String> {
    let head = repo.head()?;
    Ok(match (head.referent_name(), head.is_unborn()) {
        (Some(name), false) => format!("branch {}", name.shorten()),
        (Some(name), true) => format!("unborn {}", name.shorten()),
        (None, _) => format!(
            "detached {}",
            head.id().map(|id| id.to_string()).unwrap_or_default()
        ),
    })
}

/// The current branch, its upstream and how many commits it is ahead and behind: the lines
/// `# branch.head`, `# branch.upstream` and `# branch.ab` of `git status --porcelain=v2 --branch`.
pub fn branch(repo: &gix::Repository) -> R<Vec<String>> {
    let mut lines = Vec::new();
    let head = repo.head()?;
    let name = head.referent_name().map(|name| name.to_owned());
    let Some(name) = name else {
        lines.push("# branch.head (detached)".into());
        return Ok(lines);
    };
    lines.push(format!("# branch.head {}", name.shorten()));
    let Some(upstream) =
        repo.branch_remote_tracking_ref_name(name.as_ref(), gix::remote::Direction::Fetch)
    else {
        return Ok(lines);
    };
    let upstream = upstream?;
    lines.push(format!("# branch.upstream {}", upstream.shorten()));
    let local = repo.find_reference(name.as_ref())?.into_fully_peeled_id()?;
    // An upstream that was not fetched yet: git prints no line `branch.ab`.
    if let Some(mut remote) = repo.try_find_reference(upstream.as_ref())? {
        let remote = remote.peel_to_id()?;
        let counts = repo.ahead_behind_counts(local.detach(), remote.detach())?;
        lines.push(format!("# branch.ab +{} -{}", counts.ahead, counts.behind));
    }
    Ok(lines)
}

/// Every local branch, remote branch and tag with the commit it names: `refname id peeled`.
pub fn refs(repo: &gix::Repository) -> R<Vec<String>> {
    let mut out = Vec::new();
    let platform = repo.references()?;
    for reference in platform.all()? {
        let mut reference = reference?;
        let name = reference.name().as_bstr().to_string();
        if name == "HEAD" || name.starts_with("refs/stash") {
            continue;
        }
        let direct = match reference.target().try_id() {
            Some(id) => id.to_owned(),
            None => continue, // symbolic, like refs/remotes/origin/HEAD
        };
        let peeled = reference.peel_to_id()?.detach();
        out.push(format!("{name} {direct} {peeled}"));
    }
    out.sort();
    Ok(out)
}

/// What the status reads: which index to compare and whether to walk ignored files.
pub struct StatusRequest {
    pub ignored: bool,
    pub untracked: UntrackedFiles,
    pub interrupt: Option<Arc<AtomicBool>>,
}

impl Default for StatusRequest {
    fn default() -> Self {
        Self {
            ignored: true,
            untracked: UntrackedFiles::Files,
            interrupt: None,
        }
    }
}

/// The status in lines like `git status --porcelain=v2`, without the fields of modes and ids:
/// `1 XY path`, `2 RY path<TAB>from`, `u XY path`, `? path`, `! path`; sorted.
pub fn status(repo: &gix::Repository, request: &StatusRequest) -> R<Vec<String>> {
    // path -> (X, Y), and the source of a rename
    let mut changed: BTreeMap<String, (char, char, Option<String>)> = BTreeMap::new();
    let mut other = Vec::new();
    let mut platform = repo
        .status(gix::progress::Discard)?
        .untracked_files(request.untracked)
        .tree_index_track_renames(gix::status::tree_index::TrackRenames::AsConfigured);
    if request.ignored {
        platform = platform
            .dirwalk_options(|options| options.emit_ignored(Some(EmissionMode::CollapseDirectory)));
    }
    if let Some(flag) = &request.interrupt {
        platform = platform.should_interrupt_owned(flag.clone());
    }
    for item in platform.into_iter(Vec::new())? {
        match item? {
            gix::status::Item::TreeIndex(change) => {
                use gix::diff::index::ChangeRef;
                match change {
                    ChangeRef::Addition { location, .. } => slot(&mut changed, &location).0 = 'A',
                    ChangeRef::Deletion { location, .. } => slot(&mut changed, &location).0 = 'D',
                    ChangeRef::Modification {
                        location,
                        previous_entry_mode,
                        entry_mode,
                        ..
                    } => {
                        let kind = if type_of(previous_entry_mode) != type_of(entry_mode) {
                            'T'
                        } else {
                            'M'
                        };
                        slot(&mut changed, &location).0 = kind;
                    }
                    ChangeRef::Rewrite {
                        source_location,
                        location,
                        copy,
                        ..
                    } => {
                        let entry = slot(&mut changed, &location);
                        entry.0 = if copy { 'C' } else { 'R' };
                        entry.2 = Some(source_location.to_string());
                    }
                }
            }
            gix::status::Item::IndexWorktree(item) => match item {
                index_worktree::Item::Modification {
                    rela_path, status, ..
                } => match status {
                    EntryStatus::Conflict { summary, .. } => {
                        let code = match summary {
                            Conflict::BothDeleted => "DD",
                            Conflict::AddedByUs => "AU",
                            Conflict::DeletedByThem => "UD",
                            Conflict::AddedByThem => "UA",
                            Conflict::DeletedByUs => "DU",
                            Conflict::BothAdded => "AA",
                            Conflict::BothModified => "UU",
                        };
                        other.push(format!("u {code} {rela_path}"));
                    }
                    EntryStatus::Change(Change::Removed) => {
                        slot(&mut changed, rela_path.as_ref()).1 = 'D'
                    }
                    EntryStatus::Change(Change::Type { .. }) => {
                        slot(&mut changed, rela_path.as_ref()).1 = 'T'
                    }
                    EntryStatus::Change(Change::Modification { .. }) => {
                        slot(&mut changed, rela_path.as_ref()).1 = 'M'
                    }
                    EntryStatus::Change(Change::SubmoduleModification(_)) => {
                        slot(&mut changed, rela_path.as_ref()).1 = 'M'
                    }
                    // git shows a file added with --intent-to-add as `.A`.
                    EntryStatus::IntentToAdd => slot(&mut changed, rela_path.as_ref()).1 = 'A',
                    EntryStatus::NeedsUpdate(_) => {}
                },
                index_worktree::Item::DirectoryContents { entry, .. } => {
                    let mut path = entry.rela_path.to_string();
                    if entry.disk_kind == Some(gix::dir::entry::Kind::Directory) {
                        path.push('/');
                    }
                    match entry.status {
                        gix::dir::entry::Status::Untracked => other.push(format!("? {path}")),
                        gix::dir::entry::Status::Ignored(_) => other.push(format!("! {path}")),
                        gix::dir::entry::Status::Tracked | gix::dir::entry::Status::Pruned => {}
                    }
                }
                index_worktree::Item::Rewrite { dirwalk_entry, .. } => {
                    other.push(format!("? {}", dirwalk_entry.rela_path));
                }
            },
        }
    }
    let unmerged: Vec<String> = other
        .iter()
        .filter_map(|line| line.strip_prefix("u ").map(|rest| rest[3..].to_owned()))
        .collect();
    let mut lines: Vec<String> = changed
        .into_iter()
        .filter(|(path, _)| !unmerged.contains(path))
        .map(|(path, (x, y, from))| match from {
            Some(from) => format!("2 {x}{y} {path}\t{from}"),
            None => format!("1 {x}{y} {path}"),
        })
        .collect();
    lines.extend(other);
    lines.sort();
    Ok(lines)
}

/// File, link or submodule: a change between them is a change of type, the executable bit is not.
fn type_of(mode: gix::index::entry::Mode) -> u8 {
    use gix::index::entry::Mode;
    if mode == Mode::SYMLINK {
        1
    } else if mode == Mode::COMMIT {
        2
    } else {
        0
    }
}

fn slot<'a>(
    changed: &'a mut BTreeMap<String, (char, char, Option<String>)>,
    path: &BStr,
) -> &'a mut (char, char, Option<String>) {
    changed.entry(path.to_string()).or_insert(('.', '.', None))
}

/// The bytes of `path` in the tree of `HEAD`, `None` when it is not there.
pub fn head_blob(repo: &gix::Repository, path: &str) -> R<Option<Vec<u8>>> {
    let tree = repo.head_tree()?;
    let Some(entry) = tree.lookup_entry_by_path(path)? else {
        return Ok(None);
    };
    Ok(Some(entry.object()?.detach().data))
}

/// The bytes of `path` in the index, stage 0.
pub fn index_blob(repo: &gix::Repository, path: &str) -> R<Option<Vec<u8>>> {
    let index = repo.index_or_empty()?;
    let Some(entry) = index.entry_by_path(path.as_bytes().as_bstr()) else {
        return Ok(None);
    };
    Ok(Some(repo.find_object(entry.id)?.detach().data))
}

/// The text of the working tree file as git stores it (the clean filters, `core.autocrlf`, `eol`): what the
/// marks on the gutter compare with the index.
pub fn worktree_as_git(repo: &gix::Repository, path: &str) -> R<Vec<u8>> {
    let workdir = repo.workdir().ok_or("no working tree")?;
    let file = std::fs::File::open(workdir.join(path))?;
    let (mut pipeline, index) = repo.filter_pipeline(None)?;
    let outcome = pipeline.convert_to_git(file, Path::new(path), &index)?;
    let mut out = Vec::new();
    use gix::filter::plumbing::pipeline::convert::ToGitOutcome;
    use std::io::Read;
    match outcome {
        ToGitOutcome::Unchanged(mut file) => {
            file.read_to_end(&mut out)?;
        }
        ToGitOutcome::Buffer(buffer) => out.extend_from_slice(buffer),
        ToGitOutcome::Process(mut stream) => {
            stream.read_to_end(&mut out)?;
        }
    }
    Ok(out)
}

/// The order of the log.
#[derive(Clone, Copy, Debug)]
pub enum Order {
    Topo,
    Date,
    Time,
}

/// `id parent…` per commit, as `git rev-list --parents`, from `tips`; at most `limit` commits; only those of
/// `author` (a part of `Name <email>`) when given.
pub fn log(
    repo: &gix::Repository,
    tips: &[gix::ObjectId],
    order: Order,
    limit: usize,
    author: Option<&str>,
) -> R<Vec<String>> {
    let sorting = match order {
        Order::Topo => gix::revision::walk::Sorting::TopoOrder,
        Order::Date => gix::revision::walk::Sorting::DateOrder,
        Order::Time => gix::revision::walk::Sorting::ByCommitTime(Default::default()),
    };
    let walk = repo.rev_walk(tips.iter().copied()).sorting(sorting).all()?;
    let mut out = Vec::new();
    for info in walk {
        if out.len() >= limit {
            break;
        }
        let info = info?;
        if let Some(author) = author {
            let commit = info.object()?;
            let signature = commit.author()?;
            let text = format!("{} <{}>", signature.name, signature.email);
            if !text.contains(author) {
                continue;
            }
        }
        let mut line = info.id.to_string();
        for parent in info.parent_ids() {
            line.push(' ');
            line.push_str(&parent.to_string());
        }
        out.push(line);
    }
    Ok(out)
}

/// The tips of `--branches --tags --remotes` and `HEAD`.
pub fn all_tips(repo: &gix::Repository) -> R<Vec<gix::ObjectId>> {
    let mut tips = Vec::new();
    if let Ok(id) = repo.head_id() {
        tips.push(id.detach());
    }
    let platform = repo.references()?;
    for reference in platform.all()? {
        let mut reference = reference?;
        let name = reference.name().as_bstr().to_string();
        if name.starts_with("refs/heads/")
            || name.starts_with("refs/tags/")
            || name.starts_with("refs/remotes/")
        {
            let id = reference.peel_to_id()?.detach();
            // A tag of a tree or a blob is no tip of the log.
            if repo.find_object(id)?.kind == gix::object::Kind::Commit {
                tips.push(id);
            }
        }
    }
    tips.sort();
    tips.dedup();
    Ok(tips)
}

/// The changes of one commit against its first parent, as `git diff-tree -r -M --name-status`:
/// `M path`, `A path`, `D path`, `R old<TAB>new`; in the order of the paths.
pub fn commit_changes(repo: &gix::Repository, commit: gix::ObjectId) -> R<Vec<String>> {
    let commit = repo.find_commit(commit)?;
    let tree = commit.tree()?;
    let parent = match commit.parent_ids().next() {
        Some(parent) => Some(repo.find_commit(parent)?.tree()?),
        None => None,
    };
    // From the configuration, as git: renames by `diff.renames`, which is on by default.
    let changes = repo.diff_tree_to_tree(parent.as_ref(), &tree, None)?;
    let mut out = Vec::new();
    for change in changes {
        use gix::object::tree::diff::ChangeDetached;
        match change {
            ChangeDetached::Addition {
                location,
                entry_mode,
                ..
            } if !entry_mode.is_tree() => out.push(format!("A {location}")),
            ChangeDetached::Deletion {
                location,
                entry_mode,
                ..
            } if !entry_mode.is_tree() => out.push(format!("D {location}")),
            ChangeDetached::Modification {
                location,
                previous_entry_mode,
                entry_mode,
                ..
            } if !entry_mode.is_tree() => {
                let kind = if previous_entry_mode.kind() != entry_mode.kind() {
                    'T'
                } else {
                    'M'
                };
                out.push(format!("{kind} {location}"))
            }
            ChangeDetached::Rewrite {
                source_location,
                location,
                copy,
                entry_mode,
                ..
            } if !entry_mode.is_tree() => {
                let kind = if copy { 'C' } else { 'R' };
                out.push(format!("{kind} {source_location}\t{location}"))
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The commit of every line of `path` at `HEAD`, line by line.
pub fn blame(repo: &gix::Repository, path: &str, follow_renames: bool) -> R<Vec<String>> {
    let head = repo.head_id()?.detach();
    let options = gix::repository::blame_file::Options {
        rewrites: follow_renames.then(gix::diff::Rewrites::default),
        ..Default::default()
    };
    let outcome = repo.blame_file(path.as_bytes().as_bstr(), head, options)?;
    let mut lines = Vec::new();
    for entry in &outcome.entries {
        for _ in 0..entry.len.get() {
            lines.push(entry.commit_id.to_string());
        }
    }
    Ok(lines)
}

/// `id message` of every stash, the newest first, as `git stash list --format='%H %gs'`.
pub fn stashes(repo: &gix::Repository) -> R<Vec<String>> {
    let Some(reference) = repo.try_find_reference("refs/stash")? else {
        return Ok(Vec::new());
    };
    let mut platform = reference.log_iter();
    let Some(lines) = platform.rev()? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for line in lines {
        let line = line?;
        out.push(format!("{} {}", line.new_oid, line.message));
    }
    Ok(out)
}

/// The operation in progress: `merge`, `rebase`, `cherry-pick`, … or `none`.
pub fn state(repo: &gix::Repository) -> String {
    use gix::state::InProgress;
    match repo.state() {
        None => "none",
        Some(InProgress::ApplyMailbox | InProgress::ApplyMailboxRebase) => "am",
        Some(InProgress::Bisect) => "bisect",
        Some(InProgress::CherryPick | InProgress::CherryPickSequence) => "cherry-pick",
        Some(InProgress::Merge) => "merge",
        Some(InProgress::Rebase | InProgress::RebaseInteractive) => "rebase",
        Some(InProgress::Revert | InProgress::RevertSequence) => "revert",
    }
    .into()
}
