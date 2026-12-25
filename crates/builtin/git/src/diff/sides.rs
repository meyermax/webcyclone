//! The sides of a difference as the plugin reads them (GIT-3): a revision of the repository through `gix` on
//! the thread `git.read`, the working file through the service `documents` of the core — the text of the open
//! document with the changes that are not saved, else the file on the disk (AR-3, AR-4).
//!
//! Against the working file, the old side is in the form of the working tree (the filters and the line
//! breaks of git, as `base.rs` has it), then in the form of a document: without a byte order mark and with
//! `\n` for every line break, as the core gives the text of a document (`documents.wit`) and as the marks on
//! the margin compare it (docs/decisions/0054). So a file with CRLF is no change, and a change of the line
//! breaks alone is not seen there: the core gives no bytes of a file. Two revisions are compared as git has
//! them, line breaks and all.

use std::{ops::ControlFlow, path::PathBuf, sync::Arc};

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::{
    BoxFuture,
    commands::Argument,
    documents::DocumentEdits,
    errors::ApiError,
    text::{Position, Range, TextEdit},
    texts::Message,
    vcs::Annotation,
};

use super::{
    Changes, Content, DiffKey, DiffSource, Problem, Revert, Revision, Side, Sides, texts::Given,
};
use crate::{
    Git,
    base::{self, commit_of},
    repository::{Opened, Read, ReadError},
    review::{Place, ReviewState, detail::Say, lines::Talk, said, server::Trouble},
    worker,
};

/// The path of a file that is not there, as git gives it to the programs that compare.
const NOTHING: &str = "/dev/null";
/// The command of the editor that opens a file with its old version beside it.
const EDIT_BESIDE: &str = "editor.edit-beside";

/// What the plugin reads the differences through: its repository and the documents of the core.
pub(crate) struct GitSource(pub(crate) Arc<Git>);

impl DiffSource for GitSource {
    fn read(&self, key: &DiffKey) -> BoxFuture<'static, Result<Sides, Problem>> {
        let (git, key) = (self.0.clone(), key.clone());
        Box::pin(async move { git.sides(&key).await })
    }

    fn changes(&self) -> &Arc<Changes> {
        &self.0.changes
    }

    fn revert(
        &self,
        path: &str,
        version: Option<u32>,
        revert: Revert,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        let documents = self.0.host.documents.clone();
        let path = path.to_owned();
        Box::pin(async move {
            // A file that is not open has no version: its text now is compared with the one the lines were
            // counted in, else the edit would land on other lines (review A, finding 5). An open document is
            // compared by the core with its version.
            if version.is_none() {
                let now = documents.read(path.clone()).await.ok();
                if now.as_deref().map(str::as_bytes) != revert.on.as_deref() {
                    return Err(changed_meanwhile(&path));
                }
            }
            documents
                .apply(vec![edits_of(&path, version, revert)])
                .await
        })
    }

    fn take_line(&self, key: &DiffKey) -> Option<usize> {
        self.0.take_diff_line(key)
    }

    fn split(&self) -> bool {
        self.0.diffs_are_split()
    }

    fn set_split(&self, split: bool) {
        self.0.set_diffs_split(split);
    }

    fn commit(&self) -> Option<Arc<crate::commit::Commit>> {
        Some(self.0.commit.clone())
    }

    fn files(&self, key: &DiffKey) -> BoxFuture<'static, Option<Vec<DiffKey>>> {
        let (git, key) = (self.0.clone(), key.clone());
        Box::pin(async move { git.diff_files(&key).await })
    }

    fn tabs(&self) -> Option<Arc<super::DiffTabs>> {
        Some(self.0.diff_tabs.clone())
    }

    fn jump(&self, key: &DiffKey, line: usize) -> BoxFuture<'static, Result<(), ApiError>> {
        let (git, key) = (self.0.clone(), key.clone());
        Box::pin(async move { git.jump_to_source(&key, line).await })
    }

    fn edit(&self, key: &DiffKey, line: usize) -> BoxFuture<'static, Result<(), ApiError>> {
        let arguments = vec![
            Argument::new("path", key.path.as_str()),
            Argument::new("line", i64::try_from(line).unwrap_or(i64::MAX)),
        ];
        let commands = self.0.host.commands.clone();
        Box::pin(async move { commands.execute(EDIT_BESIDE.into(), arguments) })
    }

    fn open_all(&self, key: &DiffKey) -> Result<(), ApiError> {
        let views = &self.0.host.native_views;
        views.open(super::commands::ALL_DIFFS.into(), key.encode(), true)
    }

    fn open_one(&self, key: &DiffKey) -> Result<(), ApiError> {
        self.0.open_diff(key, true)
    }

    fn reviews(&self) -> Option<Arc<ReviewState>> {
        Some(self.0.reviews.clone())
    }

    fn say(&self, talk: &Talk, say: Say) -> BoxFuture<'static, Result<(), Trouble>> {
        let (git, talk) = (self.0.clone(), talk.clone());
        Box::pin(async move { git.say_at_a_line(talk, say).await })
    }

    fn has_an_agent(&self) -> bool {
        self.0.has_an_agent()
    }

    fn send_the_notes(&self) -> Result<(), ApiError> {
        let commands = &self.0.host.commands;
        commands.execute(crate::review::notes::SEND.into(), Vec::new())
    }

    fn annotated(&self) -> bool {
        self.0.diffs_are_annotated()
    }

    fn set_annotated(&self, annotated: bool) {
        self.0.set_diffs_annotated(annotated);
    }

    fn annotations(
        &self,
        key: &DiffKey,
    ) -> BoxFuture<'static, Result<[Vec<Annotation>; 2], ApiError>> {
        let (git, key) = (self.0.clone(), key.clone());
        Box::pin(async move { git.annotations_of(&key).await })
    }

    fn show_commit(
        &self,
        key: &DiffKey,
        revision: &str,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        self.of_a_line(crate::log::commands::SHOW_COMMIT, key, revision)
    }

    fn annotate_before(
        &self,
        key: &DiffKey,
        revision: &str,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        self.of_a_line(crate::blame::options::PREVIOUS, key, revision)
    }

    fn swap(&self, key: &DiffKey) -> Option<DiffKey> {
        self.0.swap_sides(key)
    }

    fn paste(&self, key: &DiffKey, old: bool) -> BoxFuture<'static, Result<(), ApiError>> {
        let (git, key) = (self.0.clone(), key.clone());
        Box::pin(async move { git.paste_into(&key, old).await })
    }

    fn three_sides(&self, key: &DiffKey) -> BoxFuture<'static, Result<(), ApiError>> {
        let given = self.0.texts.of(key).unwrap_or_default();
        let sides = [given.old, given.new].map(Option::unwrap_or_default);
        Box::pin(std::future::ready(self.0.go_on_with_three(sides)))
    }

    fn collapsed(&self) -> bool {
        self.0.diffs_are_collapsed()
    }

    fn set_collapsed(&self, collapsed: bool) {
        self.0.set_diffs_collapsed(collapsed);
    }

    fn by_lines(&self) -> bool {
        self.0.diffs_are_by_lines()
    }

    fn set_by_lines(&self, by_lines: bool) {
        self.0.set_diffs_by_lines(by_lines);
    }

    fn options(&self) -> super::Options {
        super::Options::of(&*self.0.host.settings)
    }
}

impl GitSource {
    /// Runs a command of the plugin about a line of a revision.
    fn of_a_line(
        &self,
        command: &str,
        key: &DiffKey,
        revision: &str,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        // A revision has the names of the repository, a command takes the ones of the project.
        let in_project = match key.is_working() {
            true => None,
            false => self.0.location().and_then(|it| it.in_project(&key.path)),
        };
        let path = in_project.unwrap_or_else(|| key.path.clone());
        let arguments = vec![
            Argument::new("path", path),
            Argument::new("revision", revision),
        ];
        let (commands, command) = (self.0.host.commands.clone(), command.to_owned());
        Box::pin(async move { commands.execute(command, arguments) })
    }
}

impl Git {
    /// Who last changed the lines of the sides that are revisions.
    async fn annotations_of(&self, key: &DiffKey) -> Result<[Vec<Annotation>; 2], ApiError> {
        let Some((opened, root)) = self.known_repository().await else {
            return Ok(Default::default());
        };
        let in_repository = |path: &str| match key.is_working() {
            true => opened.location.in_repository(path, &root),
            false => Some(path.to_owned()),
        };
        let mut found: [Vec<Annotation>; 2] = Default::default();
        let sides = [(&key.old, key.old_path()), (&key.new, key.path.as_str())];
        for (found, (revision, path)) in found.iter_mut().zip(sides) {
            let revision = match revision {
                Revision::Head => "HEAD".to_owned(),
                Revision::Commit(id) => id.clone(),
                Revision::ParentOf(id) => format!("{id}^"),
                // Not a commit: nobody knows who wrote its lines.
                _ => continue,
            };
            // A side without the file has no lines: git says so, and the other one is annotated all the same.
            if let Some(path) = in_repository(path)
                && let Ok(annotations) = self.blame_at(&opened, &revision, &path).await
            {
                *found = annotations;
            }
        }
        Ok(found)
    }
}

/// The file of a revert changed after the tab read it.
fn changed_meanwhile(path: &str) -> ApiError {
    ApiError {
        code: "git.changed-meanwhile".into(),
        place: format!("plugin git, revert of a difference of {path}"),
        message: "the file changed after the tab read it; nothing was reverted".into(),
        expected: "the text the tab shows".into(),
        fix: "look at the difference again and revert then".into(),
        source: None,
    }
}

/// The edit of a revert: whole lines, so the columns are 0; a line past the last one is the end of the text
/// (`text.wit`), and the core gives the new text the line breaks of the file.
fn edits_of(path: &str, version: Option<u32>, revert: Revert) -> DocumentEdits {
    let line = |line: usize| Position::new(u32::try_from(line).unwrap_or(u32::MAX), 0);
    let range = Range::new(line(revert.lines.start), line(revert.lines.end));
    DocumentEdits {
        path: path.into(),
        version,
        edits: vec![TextEdit::new(range, revert.text)],
    }
}

/// What the thread reads of a revision at a path.
#[derive(Debug)]
enum Found {
    Absent,
    Bytes(Vec<u8>),
    /// The revision is not in the repository.
    Unknown,
}

/// What the thread reads for a key.
struct Read2 {
    old: Found,
    /// When the new side is a revision too.
    new: Option<Found>,
    /// The path of the old side in the repository: another one for a rename.
    old_path: String,
    old_label: Message,
    new_label: Option<Message>,
    old_about: Option<Message>,
    new_about: Option<Message>,
    /// Not in HEAD and not in the index.
    untracked: bool,
}

impl Git {
    /// The two sides of `key` as they are now (GIT-3). Waits for the first look for the repository, so that
    /// a difference opened right at the start does not say that there is none.
    pub(crate) async fn sides(&self, key: &DiffKey) -> Result<Sides, Problem> {
        if key.is_of_two() {
            return self.of_two(key).await;
        }
        // A file has its repository, and so has a commit, whichever one the window works with (G51).
        let known = match key.is_working() {
            true => self.known_repository_of(&key.path).await,
            false => self.known_repository_with(key.commit()).await,
        };
        let (opened, root) = known.ok_or(Problem::NoRepository)?;
        let path = match key.is_working() {
            true => opened.location.in_repository(&key.path, &root),
            false => Some(key.path.clone()),
        };
        let path = path.ok_or(Problem::OutsideOfTheRepository)?;
        let old_path = match (&key.old_path, key.is_working()) {
            (Some(old), true) => opened.location.in_repository(old, &root),
            (Some(old), false) => Some(old.clone()),
            (None, _) => Some(path.clone()),
        };
        let old_path = old_path.ok_or(Problem::OutsideOfTheRepository)?;
        // The document first: the old side is read for the text that is shown with it.
        let working = match key.is_working() {
            true => Some(self.working_side(&key.path).await?),
            false => None,
        };
        let job = {
            let (key, path) = (key.clone(), path.clone());
            move |_: &Arc<std::sync::atomic::AtomicBool>| {
                // Against the working file the names are of the disk, which may not be the ones git keeps
                // (review A, findings 15 and 18).
                let (path, old_path) = match key.is_working() {
                    true => {
                        let repository = opened.repository.to_thread_local();
                        let name = |path: &str| crate::names::in_index(&repository, path);
                        (name(&path), name(&old_path))
                    }
                    false => (path, old_path),
                };
                read_revisions(&opened, &key, &path, &old_path)
            }
        };
        let read = match self.read.run(job).await {
            Ok(Ok(read)) => read,
            Ok(Err(error)) => return Err(Problem::Unreadable(error.0)),
            Err(worker::Gone) => return Err(Problem::Unreadable("reading git panicked".into())),
        };
        let read = self.with_the_server(key, read).await?;
        let mut old = side(&read.old_path, read.old_label, read.old)?;
        old.about = read.old_about;
        let (new, version, language) = match (working, read.new, read.new_label) {
            (Some((content, version, language)), _, _) => {
                let label = Message::new("diff.side.working");
                (Side::new(path, label, content), version, language)
            }
            (None, Some(found), Some(label)) => {
                let language = self.host.documents.language_of(path.clone());
                let mut new = side(&path, label, found)?;
                new.about = read.new_about;
                (new, None, language)
            }
            (None, _, _) => return Err(Problem::Unreadable("no new side".into())),
        };
        Ok(Sides {
            old,
            new,
            version,
            language,
            untracked: read.untracked,
        })
    }

    /// The sides whose commits the repository does not have, from the server of the merge request (G28,
    /// docs/decisions/0200): it is read without a fetch. Where the person is not logged in, they stay unknown.
    async fn with_the_server(&self, key: &DiffKey, mut read: Read2) -> Result<Read2, Problem> {
        let Revision::Commit(old) = &key.old else {
            return Ok(read);
        };
        let new = match &key.new {
            Revision::Commit(new) => new,
            // The file of the project has its text; an unread side of it is not unknown.
            Revision::WorkingTree => old,
            _ => return Ok(read),
        };
        let is_unknown = |found: &Found| matches!(found, Found::Unknown);
        if !is_unknown(&read.old) && !read.new.as_ref().is_some_and(is_unknown) {
            return Ok(read);
        }
        let Ok(Place::LoggedIn(project)) = self.place_of_the_reviews().await else {
            return Ok(read);
        };
        let old_path = read.old_path.clone();
        let sides = [
            (old, old_path.as_str(), Some(&mut read.old)),
            (new, key.path.as_str(), read.new.as_mut()),
        ];
        for (commit, path, found) in sides {
            let Some(found) = found.filter(|found| is_unknown(found)) else {
                continue;
            };
            let text = self.file_of_the_server(&project, commit, path).await;
            *found = match text.map_err(|trouble| Problem::OfTheServer(said(&trouble)))? {
                Some(bytes) => Found::Bytes(bytes),
                None => Found::Absent,
            };
        }
        // A changed file is on one side at least. On none: the server does not have the commits either.
        match (&read.old, &read.new) {
            (Found::Absent, Some(Found::Absent)) => Err(Problem::UnknownRevision),
            _ => Ok(read),
        }
    }

    /// Two files of the disk or of the editor, or texts that came with a command (U49, U48, U19): no repository is asked.
    async fn of_two(&self, key: &DiffKey) -> Result<Sides, Problem> {
        let given = match key.old.is_given() || key.new.is_given() {
            true => self.texts.of(key).ok_or(Problem::GoneText)?,
            false => Given::default(),
        };
        let (old, _, old_language) = self
            .side_of_two(&key.old, key.old_path(), given.old)
            .await?;
        let (new, version, language) = self.side_of_two(&key.new, &key.path, given.new).await?;
        Ok(Sides {
            old,
            new,
            version,
            // A text has the language of the file it is compared with, or the one that came with it.
            language: language.or(old_language).unwrap_or(given.language),
            untracked: false,
        })
    }

    /// A side of two: its text, the version of its open document, its language when it is a file.
    async fn side_of_two(
        &self,
        revision: &Revision,
        path: &str,
        given: Option<Arc<str>>,
    ) -> Result<(Side, Option<u32>, Option<String>), Problem> {
        let label = name_of_side(revision, path);
        if revision.is_given() {
            let text = given.ok_or(Problem::GoneText)?;
            let content = Content::Bytes(text.as_bytes().into());
            return Ok((Side::new(path, label, content), None, None));
        }
        let (content, version, language) = self.working_side(path).await?;
        Ok((Side::new(path, label, content), version, Some(language)))
    }

    /// The repository of the project and its root, once the plugin has looked for it.
    pub(crate) async fn known_repository(&self) -> Option<(Arc<Opened>, PathBuf)> {
        let watch = self.changes.watch(Vec::new());
        loop {
            // Before the look at the state: a look that ends right after it is a change after `seen`.
            let seen = watch.seen();
            {
                let state = self.state();
                if state.discovered {
                    return state.repository.clone().zip(state.root.clone());
                }
            }
            watch.after(seen).await;
        }
    }

    /// The working file: the text of its open document, else the one on the disk.
    pub(super) async fn working_side(
        &self,
        path: &str,
    ) -> Result<(Content, Option<u32>, String), Problem> {
        let documents = &self.host.documents;
        if path == NOTHING {
            return Ok((Content::Absent, None, documents.language_of(path.into())));
        }
        if let Some(text) = documents.text(path.into()) {
            let open = documents.open_documents().into_iter();
            let mut language = open
                .filter(|document| document.path == path)
                .map(|document| document.language);
            let language = language
                .next_back()
                .unwrap_or_else(|| documents.language_of(path.into()));
            let content = Content::Bytes(text.text.into_bytes().into());
            return Ok((content, Some(text.version), language));
        }
        // The core says it, with the languages of plugins (PL-11): a plugin keeps no copy of the table.
        let language = documents.language_of(path.into());
        match documents.read(path.into()).await {
            Ok(text) => Ok((Content::Bytes(text.into_bytes().into()), None, language)),
            Err(error) if error.code == "documents.not-found" => {
                Ok((Content::Absent, None, language))
            }
            Err(error) if error.code == "documents.not-text" => {
                Ok((Content::Binary, None, language))
            }
            Err(error) => Err(Problem::Unreadable(error.message)),
        }
    }
}

/// What a side of two files is called: the name of the file.
pub(crate) fn name_of(path: &str) -> Message {
    let name = path.rsplit('/').next().unwrap_or(path);
    match path {
        NOTHING => Message::new("diff.side.no-file"),
        _ => Message::new("diff.side.file").with("name", name),
    }
}

/// What a side of two is called: a file by its name, a text by what is known of it.
pub(crate) fn name_of_side(revision: &Revision, path: &str) -> Message {
    match revision {
        Revision::Text => Message::new("diff.side.text").with("title", path),
        Revision::Clipboard => Message::new("diff.side.clipboard"),
        Revision::Selection => {
            let name = path.rsplit('/').next().unwrap_or(path);
            Message::new("diff.side.selection").with("name", name)
        }
        Revision::Pasted => Message::new("diff.side.pasted"),
        _ => name_of(path),
    }
}

fn side(path: &str, label: Message, found: Found) -> Result<Side, Problem> {
    let content = match found {
        Found::Absent => Content::Absent,
        Found::Bytes(bytes) => Content::Bytes(bytes.into()),
        Found::Unknown => return Err(Problem::UnknownRevision),
    };
    Ok(Side::new(path, label, content))
}

/// On the thread `git.read`: the revisions of the key. Against the working file, the old side is in the form
/// of the working tree and then of a document, and a file that is new in the index may be a rename.
fn read_revisions(opened: &Opened, key: &DiffKey, path: &str, old_path: &str) -> Read<Read2> {
    let repository = opened.repository.to_thread_local();
    let mut old_path = old_path.to_owned();
    let mut old = blob_at(&repository, &key.old, &old_path)?;
    let mut untracked = false;
    if key.is_working()
        && key.old_path.is_none()
        && matches!(old, Found::Absent)
        && key.old == Revision::Head
    {
        match renamed_from(&repository, path)? {
            Renamed::From(source) => {
                old = blob_at(&repository, &key.old, &source)?;
                old_path = source;
            }
            Renamed::No => {}
            Renamed::NotInTheIndex => untracked = true,
        }
    }
    if key.is_working()
        && let Found::Bytes(bytes) = old
    {
        let bytes = match crate::diff::is_binary(&bytes) {
            true => bytes,
            false => as_document(base::to_worktree(&repository, &bytes, &old_path)?),
        };
        old = Found::Bytes(bytes);
    }
    let new = match key.is_working() {
        true => None,
        false => Some(blob_at(&repository, &key.new, path)?),
    };
    Ok(Read2 {
        old,
        new,
        old_about: about(&repository, &key.old),
        new_about: about(&repository, &key.new),
        old_label: label(&repository, &key.old),
        new_label: (!key.is_working()).then(|| label(&repository, &key.new)),
        old_path,
        untracked,
    })
}

/// The bytes of the file at `path` in a revision.
fn blob_at(repository: &gix::Repository, revision: &Revision, path: &str) -> Read<Found> {
    let commit = match revision {
        Revision::Head => match repository.head_commit() {
            Ok(commit) => Some(commit),
            // Before the first commit.
            Err(_) if repository.head().is_ok_and(|head| head.is_unborn()) => None,
            Err(error) => return Err(ReadError::of(error)),
        },
        Revision::Index => {
            let index = repository.index_or_empty().map_err(ReadError::of)?;
            let Some(entry) = index.entry_by_path(path.as_bytes().as_bstr()) else {
                return Ok(Found::Absent);
            };
            // A submodule is its commit, not a file.
            if entry.mode.contains(gix::index::entry::Mode::COMMIT) {
                return Ok(Found::Absent);
            }
            let object = repository.find_object(entry.id).map_err(ReadError::of)?;
            return Ok(Found::Bytes(object.detach().data));
        }
        Revision::Commit(id) => match commit_of(repository, id) {
            Some(commit) => Some(commit),
            None => return Ok(Found::Unknown),
        },
        Revision::ParentOf(id) => {
            let Some(commit) = commit_of(repository, id) else {
                return Ok(Found::Unknown);
            };
            let parent = commit.parent_ids().next().map(|parent| parent.detach());
            match parent {
                Some(parent) => Some(repository.find_commit(parent).map_err(ReadError::of)?),
                // The first commit: the file is new in it.
                None => None,
            }
        }
        Revision::WorkingTree
        | Revision::File
        | Revision::Text
        | Revision::Clipboard
        | Revision::Selection
        | Revision::Pasted => {
            return Err(ReadError(
                "the working tree is not in the repository".into(),
            ));
        }
    };
    let Some(commit) = commit else {
        return Ok(Found::Absent);
    };
    let tree = commit.tree().map_err(ReadError::of)?;
    let Some(entry) = tree.lookup_entry_by_path(path).map_err(ReadError::of)? else {
        return Ok(Found::Absent);
    };
    if !entry.mode().is_blob_or_symlink() {
        return Ok(Found::Absent); // a directory, a submodule
    }
    Ok(Found::Bytes(
        entry.object().map_err(ReadError::of)?.detach().data,
    ))
}

/// What a file that is not in HEAD is.
enum Renamed {
    /// Renamed in the index from this path of HEAD.
    From(String),
    /// New in the index.
    No,
    /// Untracked.
    NotInTheIndex,
}

/// The path in HEAD that `path`, new in the index, was renamed from, as `git status` finds it.
fn renamed_from(repository: &gix::Repository, path: &str) -> Read<Renamed> {
    let index = repository.index_or_empty().map_err(ReadError::of)?;
    if index.entry_by_path(path.as_bytes().as_bstr()).is_none() {
        return Ok(Renamed::NotInTheIndex);
    }
    let tree = match repository.head_commit() {
        Ok(commit) => commit.tree_id().map_err(ReadError::of)?.detach(),
        Err(_) => return Ok(Renamed::No),
    };
    let mut source = None;
    let track = gix::status::tree_index::TrackRenames::AsConfigured;
    repository
        .tree_index_status(&tree, &index, None, track, |change, _, _| {
            if let gix::diff::index::ChangeRef::Rewrite {
                source_location,
                location,
                copy: false,
                ..
            } = change
                && location.as_ref() == path.as_bytes().as_bstr()
            {
                source = Some(source_location.to_str_lossy().into_owned());
                return Ok(ControlFlow::Break(()));
            }
            Ok(ControlFlow::Continue(()))
        })
        .map_err(ReadError::of)?;
    Ok(source.map_or(Renamed::No, Renamed::From))
}

/// What the user reads about a revision.
fn label(repository: &gix::Repository, revision: &Revision) -> Message {
    let short = |id: &str| id.chars().take(7).collect::<String>();
    match revision {
        Revision::Head => match repository.head_id() {
            Ok(id) => {
                Message::new("diff.side.head").with("revision", id.to_hex_with_len(7).to_string())
            }
            Err(_) => Message::new("diff.side.unborn"),
        },
        Revision::Index => Message::new("diff.side.index"),
        Revision::Commit(id) => Message::new("diff.side.commit").with("revision", short(id)),
        Revision::ParentOf(id) => Message::new("diff.side.parent").with("revision", short(id)),
        // Not of the repository.
        _ => Message::new("diff.side.working"),
    }
}

/// The commit of a side, as a person reads it: the whole id, the author, the date and the message.
fn about(repository: &gix::Repository, revision: &Revision) -> Option<Message> {
    let id = match revision {
        Revision::Head => repository.head_id().ok()?.detach(),
        Revision::Commit(id) => commit_of(repository, id)?.id,
        Revision::ParentOf(id) => {
            let parent = commit_of(repository, id)?.parent_ids().next()?;
            parent.detach()
        }
        // Not a commit.
        _ => return None,
    };
    let commit = repository.find_commit(id).ok()?;
    let decoded = commit.decode().ok()?;
    let author = repository.open_mailmap().resolve(decoded.author().ok()?);
    let time = jiff::Timestamp::from_second(author.time.seconds).ok()?;
    let time = jiff::tz::TimeZone::system().to_datetime(time);
    let message = decoded.message.to_str_lossy().trim().to_owned();
    let message = Message::new("diff.side.about")
        .with("revision", id.to_string())
        .with("author", author.name.to_str_lossy().trim())
        .with("date", time.strftime("%Y-%m-%d %H:%M").to_string())
        .with("message", message);
    Some(message)
}

/// The bytes of a text as the core has a document: without a byte order mark, UTF-16 as UTF-8, `\n` for
/// every line break (`\r\n` and a `\r` alone, `text.wit`). Other bytes stay as they are.
pub(crate) fn as_document(bytes: Vec<u8>) -> Vec<u8> {
    let utf16 = |rest: &[u8], of: fn([u8; 2]) -> u16| {
        let units = rest.as_chunks::<2>().0.iter().map(|pair| of(*pair));
        char::decode_utf16(units)
            .map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect::<String>()
            .into_bytes()
    };
    let text = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        rest.to_vec()
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        utf16(rest, u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        utf16(rest, u16::from_be_bytes)
    } else {
        bytes
    };
    let mut lines = Vec::with_capacity(text.len());
    let mut bytes = text.iter().peekable();
    while let Some(&byte) = bytes.next() {
        match byte {
            b'\r' => {
                bytes.next_if_eq(&&b'\n');
                lines.push(b'\n');
            }
            other => lines.push(other),
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-3: the old side against a document has what the core gives of a document: no byte order mark,
    /// `\n` for CRLF and a `\r` alone, UTF-16 as UTF-8; Cyrillic stays.
    #[test]
    fn git3_the_old_side_is_in_the_form_of_a_document() {
        assert_eq!(as_document(b"a\r\nb\rc\n".to_vec()), b"a\nb\nc\n");
        assert_eq!(
            as_document("\u{feff}привет\r\n".as_bytes().to_vec()),
            "привет\n".as_bytes()
        );
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("ы\r\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(as_document(utf16), "ы\n".as_bytes());
        assert_eq!(as_document(b"no break".to_vec()), b"no break");
        assert_eq!(as_document(b"end\r".to_vec()), b"end\n");
    }

    /// GIT-3: the edit of a revert is whole lines; the end past the last line is the end of the text.
    #[test]
    fn git3_a_revert_is_an_edit_of_whole_lines() {
        let revert = Revert {
            lines: 2..4,
            text: "old\n".into(),
            on: None,
        };
        let edits = edits_of("src/a.ts", Some(7), revert);
        assert_eq!(edits.path, "src/a.ts");
        assert_eq!(edits.version, Some(7));
        assert_eq!(
            edits.edits[0].range,
            Range::new(Position::new(2, 0), Position::new(4, 0))
        );
        assert_eq!(edits.edits[0].new_text, "old\n");
    }
}
