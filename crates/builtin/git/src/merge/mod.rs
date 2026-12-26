//! The conflicts of a merge, a rebase, a cherry-pick, a revert and a stash that came back, and the way out of them (G20,
//! G21, docs/decisions/0198): which files have them and what each side did, one side or the other for a whole file, the
//! merge of three texts.
//!
//! Yours is what the person did, whatever git calls it: in a rebase, a series of patches and a stash git has the
//! person's own work as "theirs", since it puts it onto something else ([`Conflicts::is_reversed`]).
//!
//! Nothing is lost without a word: a side that is taken is in a commit or in the stash, and Undo of an open file has
//! what was there; Skip Commit leaves a commit out of the branch, so it asks first ([`crate::confirm`]).

use std::sync::Arc;

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::{
    BoxFuture,
    documents::DocumentEdits,
    errors::ApiError,
    text::{Position, Range, TextEdit},
    values::Value,
};

use crate::{
    Git, base,
    diff::{Changes, Problem, sides::as_document},
    operations::{Operation, Told},
    repository::{Operation as InProgress, Read, ReadError},
    run::{Access, GitRun},
    worker,
};

pub mod chunks;
pub mod commands;
pub mod commits;
pub mod model;

pub use chunks::Side;
pub use commits::SideCommit;

/// The commits of the two sides that changed a file, the newest first: yours, theirs (GT-153).
pub type SideCommits = [Vec<SideCommit>; 2];

/// What a side did to a file with a conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Did {
    Modified,
    Added,
    Deleted,
}

/// A file with a conflict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// Of the repository.
    pub path: String,
    /// Of the project, when the file is in it.
    pub in_project: Option<String>,
    pub yours: Did,
    pub theirs: Did,
}

impl Conflict {
    /// Whether there are two texts to merge: a file that one side deleted is taken or left whole.
    pub fn has_texts(&self) -> bool {
        self.yours != Did::Deleted && self.theirs != Did::Deleted
    }
}

/// The files with conflicts now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Conflicts {
    pub files: Vec<Conflict>,
    /// What stopped with them; `None` for a stash that came back.
    pub waits: Option<InProgress>,
}

impl Conflicts {
    /// Whether git has the work of the person as "theirs".
    pub fn is_reversed(waits: Option<InProgress>) -> bool {
        matches!(
            waits,
            None | Some(InProgress::Rebase | InProgress::ApplyMailbox)
        )
    }
}

/// The three texts of a file, as the core has the text of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Versions {
    pub path: String,
    pub in_project: Option<String>,
    pub base: String,
    pub yours: String,
    pub theirs: String,
    pub language: String,
    pub waits: Option<InProgress>,
}

/// What the views read and change the conflicts through: the plugin asks git, a test gives what it wants. The futures run
/// where the view awaits them (AR-4).
pub trait MergeSource: Send + Sync + 'static {
    fn conflicts(&self) -> BoxFuture<'static, Result<Conflicts, Problem>>;

    fn versions(&self, path: &str) -> BoxFuture<'static, Result<Versions, Problem>>;

    /// The commits of both sides that changed the file; none where there is nothing to tell.
    fn commits(&self, of: &Versions) -> BoxFuture<'static, SideCommits>;

    /// Shows a commit in the log.
    fn show(&self, revision: &str) -> Result<(), ApiError>;

    /// What tells that the conflicts may be others.
    fn changes(&self) -> &Arc<Changes>;

    /// Takes a side of whole files: an operation of the queue.
    fn accept(&self, paths: Vec<String>, side: Side) -> Result<(), ApiError>;

    /// The result of a merge goes into the file, which is resolved with it: an operation of the queue.
    fn apply(&self, path: &str, text: String) -> Result<(), ApiError>;

    /// Opens the merge of a file.
    fn merge(&self, path: &str) -> Result<(), ApiError>;

    /// Closes it.
    fn close(&self, path: &str) -> Result<(), ApiError>;

    /// Nothing is left: the window with the files closes.
    fn close_window(&self) -> Result<(), ApiError>;

    /// Compares two texts in a tab of a difference, each with its title (GT-153).
    fn compare(
        &self,
        old: (String, String),
        new: (String, String),
        language: &str,
    ) -> Result<(), ApiError>;

    /// Whether what does not conflict is taken as soon as a merge opens, and whether the wand resolves the imports.
    fn settings(&self) -> Settings;
}

/// The settings of the merge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub takes_changes: bool,
    pub resolves_imports: bool,
}

/// The stages of a file in the index: the base, the side of HEAD, the other one.
type Stages = [Option<gix::ObjectId>; 3];

/// The files of the index with conflicts, in their order.
fn stages(repository: &gix::Repository) -> Read<Vec<(String, Stages)>> {
    let index = repository.index_or_empty().map_err(ReadError::of)?;
    let mut files: Vec<(String, Stages)> = Vec::new();
    for entry in index.entries() {
        let stage = entry.stage_raw() as usize;
        if stage == 0 {
            continue;
        }
        let path = entry.path(&index).to_str_lossy();
        if files.last().is_none_or(|(last, _)| *last != path) {
            files.push((path.into_owned(), Stages::default()));
        }
        if let Some((_, stages)) = files.last_mut()
            && let Some(of) = stages.get_mut(stage - 1)
        {
            *of = Some(entry.id);
        }
    }
    Ok(files)
}

fn did([base, ours, theirs]: &Stages, of_head: bool) -> Did {
    let side = if of_head { ours } else { theirs };
    match (base, side) {
        (_, None) => Did::Deleted,
        (None, Some(_)) => Did::Added,
        (Some(_), Some(_)) => Did::Modified,
    }
}

/// The source of the views of the plugin.
pub(crate) struct GitMerges(pub(crate) Arc<Git>);

/// For the plugin and for the tests.
pub fn source(git: &Arc<Git>) -> Arc<dyn MergeSource> {
    Arc::new(GitMerges(git.clone()))
}

impl MergeSource for GitMerges {
    fn conflicts(&self) -> BoxFuture<'static, Result<Conflicts, Problem>> {
        let git = self.0.clone();
        Box::pin(async move { git.conflicts().await })
    }

    fn versions(&self, path: &str) -> BoxFuture<'static, Result<Versions, Problem>> {
        let (git, path) = (self.0.clone(), path.to_owned());
        Box::pin(async move { git.versions(path).await })
    }

    fn commits(&self, of: &Versions) -> BoxFuture<'static, SideCommits> {
        let (git, path, waits) = (self.0.clone(), of.path.clone(), of.waits);
        Box::pin(async move { git.commits_of_sides(&path, waits).await })
    }

    fn show(&self, revision: &str) -> Result<(), ApiError> {
        self.0.show_in_the_log(revision)
    }

    fn changes(&self) -> &Arc<Changes> {
        &self.0.changes
    }

    fn accept(&self, paths: Vec<String>, side: Side) -> Result<(), ApiError> {
        self.0.enqueue(Operation::Accept { paths, side })
    }

    fn apply(&self, path: &str, text: String) -> Result<(), ApiError> {
        self.0.enqueue(Operation::ApplyMerge {
            path: path.to_owned(),
            text,
        })
    }

    fn merge(&self, path: &str) -> Result<(), ApiError> {
        let views = &self.0.host.native_views;
        views.open(commands::MERGE_VIEW.into(), path.into(), true)
    }

    fn close(&self, path: &str) -> Result<(), ApiError> {
        let views = &self.0.host.native_views;
        views.close(commands::MERGE_VIEW.into(), path.into())
    }

    fn close_window(&self) -> Result<(), ApiError> {
        self.0.close_conflicts()
    }

    fn compare(
        &self,
        old: (String, String),
        new: (String, String),
        language: &str,
    ) -> Result<(), ApiError> {
        self.0.compare_two_texts(old, new, language)
    }

    fn settings(&self) -> Settings {
        let is_on = |key: &str| {
            let value = self.0.host.settings.get(key.into());
            matches!(value, Ok(Value::Boolean(true)))
        };
        Settings {
            takes_changes: is_on(commands::TAKES_CHANGES),
            resolves_imports: is_on(commands::RESOLVES_IMPORTS),
        }
    }
}

impl Git {
    /// The files with conflicts now and what waits for them.
    pub(crate) async fn conflicts(&self) -> Result<Conflicts, Problem> {
        let (opened, _) = self.known_repository().await.ok_or(Problem::NoRepository)?;
        let location = opened.location.clone();
        let job = move |_: &Arc<std::sync::atomic::AtomicBool>| -> Read<_> {
            let repository = opened.repository.to_thread_local();
            let waits = crate::repository::snapshot(&repository)?.operation;
            Ok((stages(&repository)?, waits))
        };
        let (files, waits) = read(self.read.run(job).await)?;
        let of_head = !Conflicts::is_reversed(waits);
        let files = files.into_iter().map(|(path, stages)| Conflict {
            in_project: location.in_project(&path),
            yours: did(&stages, of_head),
            theirs: did(&stages, !of_head),
            path,
        });
        Ok(Conflicts {
            files: files.collect(),
            waits,
        })
    }

    /// The three texts of a file with a conflict.
    async fn versions(&self, path: String) -> Result<Versions, Problem> {
        let (opened, _) = self.known_repository().await.ok_or(Problem::NoRepository)?;
        let in_project = opened.location.in_project(&path);
        let of = path.clone();
        let job = move |_: &Arc<std::sync::atomic::AtomicBool>| -> Read<_> {
            let repository = opened.repository.to_thread_local();
            let waits = crate::repository::snapshot(&repository)?.operation;
            let files = stages(&repository)?;
            let Some((_, stages)) = files.into_iter().find(|(path, _)| *path == of) else {
                return Ok(None);
            };
            let mut texts = [const { String::new() }; 3];
            for (text, id) in texts.iter_mut().zip(stages) {
                let Some(id) = id else {
                    continue;
                };
                let blob = repository.find_object(id).map_err(ReadError::of)?;
                let blob = blob.detach().data;
                if crate::diff::is_binary(&blob) {
                    return Err(ReadError("the file is not a text".into()));
                }
                let bytes = as_document(base::to_worktree(&repository, &blob, &of)?);
                *text = String::from_utf8(bytes)
                    .map_err(|_| ReadError("the file is not a text".into()))?;
            }
            Ok(Some((texts, waits)))
        };
        let Some(([base, ours, theirs], waits)) = read(self.read.run(job).await)? else {
            return Err(Problem::UnknownRevision);
        };
        let (yours, theirs) = match Conflicts::is_reversed(waits) {
            true => (theirs, ours),
            false => (ours, theirs),
        };
        let language = in_project.clone().unwrap_or_else(|| path.clone());
        Ok(Versions {
            language: self.host.documents.language_of(language),
            path,
            in_project,
            base,
            yours,
            theirs,
            waits,
        })
    }

    /// Takes a side of whole files: git writes the file of the side, or deletes the one that the side deleted, and the
    /// file is resolved.
    pub(crate) async fn accept_a_side(
        &self,
        operation: &Operation,
        paths: &[String],
        side: Side,
    ) -> Option<Told> {
        let conflicts = match self.conflicts().await {
            Ok(conflicts) => conflicts,
            Err(problem) => return Some(told_of(&problem)),
        };
        let is_of_head = (side == Side::Yours) != Conflicts::is_reversed(conflicts.waits);
        let files = conflicts.files.iter();
        let wanted: Vec<&Conflict> = files.filter(|file| paths.contains(&file.path)).collect();
        let is_deleted = |file: &&Conflict| match side {
            Side::Yours => file.yours == Did::Deleted,
            Side::Theirs => file.theirs == Did::Deleted,
        };
        let (deleted, written): (Vec<&Conflict>, Vec<&Conflict>) =
            wanted.into_iter().partition(is_deleted);
        let whose = if is_of_head { "--ours" } else { "--theirs" };
        let runs: [(&[&str], &[&Conflict]); 3] = [
            (&["checkout", whose, "--"], &written),
            (&["add", "--"], &written),
            (&["rm", "-q", "-f", "--ignore-unmatch", "--"], &deleted),
        ];
        for (arguments, files) in runs {
            if files.is_empty() {
                continue;
            }
            let mut arguments: Vec<String> = arguments.iter().map(|it| (*it).to_owned()).collect();
            arguments.extend(files.iter().map(|file| file.path.clone()));
            if let Err(failure) = self.run_literally(operation, arguments).await {
                return Some(self.failed(&failure, operation));
            }
        }
        self.told_what_is_left().await
    }

    /// The result of a merge is the text of the file, by an edit of its document or of the file on the disk, and the file
    /// is resolved.
    pub(crate) async fn apply_a_merge(
        &self,
        operation: &Operation,
        path: &str,
        text: &str,
    ) -> Option<Told> {
        let in_project = self.location().and_then(|it| it.in_project(path));
        let Some(in_project) = in_project else {
            return Some(told_of(&Problem::OutsideOfTheRepository));
        };
        let documents = &self.host.documents;
        let edits = DocumentEdits {
            path: in_project.clone(),
            version: None,
            edits: vec![TextEdit::new(
                Range::new(Position::new(0, 0), Position::new(u32::MAX, 0)),
                text,
            )],
        };
        let applied = async {
            documents.apply(vec![edits]).await?;
            match documents.text(in_project.clone()) {
                // An open document is written before git reads the file.
                Some(_) => documents.save(vec![in_project]).await,
                None => Ok(()),
            }
        };
        if let Err(error) = applied.await {
            return Some(told_of(&Problem::Unreadable(error.message)));
        }
        let arguments = vec!["add".into(), "--".into(), path.to_owned()];
        if let Err(failure) = self.run_literally(operation, arguments).await {
            return Some(self.failed(&failure, operation));
        }
        self.told_what_is_left().await
    }

    /// The paths are paths, not patterns: `pages/[id].tsx` is not `pages/i.tsx`.
    async fn run_literally(
        &self,
        operation: &Operation,
        arguments: Vec<String>,
    ) -> Result<(), crate::failure::Failure> {
        let run = GitRun {
            environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
            ..GitRun::new(Access::Write, arguments)
        };
        self.run_git_as(operation, run).await.map(|_| ())
    }

    /// The last conflict is resolved: said, with the way on. While there are others the window shows them.
    async fn told_what_is_left(&self) -> Option<Told> {
        let conflicts = self.conflicts().await.ok()?;
        if !conflicts.files.is_empty() {
            return None;
        }
        Some(Told::new(match conflicts.waits {
            Some(_) => commands::ALL_RESOLVED,
            None => commands::RESOLVED,
        }))
    }
}

fn told_of(problem: &Problem) -> Told {
    let reason = match problem {
        Problem::Unreadable(reason) => reason.clone(),
        other => format!("{other:?}"),
    };
    Told::new(commands::NOT_RESOLVED).with("reason", reason)
}

fn read<T>(read: Result<Read<T>, worker::Gone>) -> Result<T, Problem> {
    match read {
        Ok(Ok(read)) => Ok(read),
        Ok(Err(error)) => Err(Problem::Unreadable(error.0)),
        Err(worker::Gone) => Err(Problem::Unreadable("reading git panicked".into())),
    }
}
