//! The history of one file as a source of the log (G15, docs/decisions/0197): the commits that changed the file, with its
//! renames followed. Of a commit it gives the file only, under the name it had there, so everything that is done with the
//! file of a commit is done with this one.

use std::sync::Arc;

use webcyclone_plugin_api::BoxFuture;

use super::{
    AskedFile, ChangeKind, ChangedFile, Combined, Details, Filter, LogSource, LogState, ObjectId,
    Reading, References,
    about::{Containing, Signature},
    history::FileHistory,
    issues::Issues,
    source::GitLog,
};
use crate::{Git, branch_tree::HEAD, diff::DiffSource, jira::Card, signatures::Signatures};

/// What the window keeps of the tab is under names of its own.
const KEPT: &str = "file-history.";

pub(super) struct FileLog {
    log: GitLog,
    state: Arc<LogState>,
    asked: AskedFile,
    history: Arc<FileHistory>,
}

impl FileLog {
    pub(super) fn new(git: Arc<Git>, asked: &AskedFile) -> Self {
        let filter = Filter {
            // The commits of the current branch: the reference shows them first too.
            branch: Some(HEAD.to_owned()),
            path: Some(asked.path.clone()),
            // Of the repository that has the file, also when the window works with another one later (G51).
            root: git.location().map(|location| location.inside),
            ..Filter::default()
        };
        Self {
            state: git.log.other(filter),
            log: GitLog(git),
            asked: asked.clone(),
            history: Arc::new(FileHistory::starting_at(asked.from)),
        }
    }
}

/// The file called `name` among the changed ones. A file that took another name in the commit is gone under this one.
fn the_only(files: Vec<ChangedFile>, name: &str) -> Option<ChangedFile> {
    let mut is_gone = false;
    for file in files {
        if file.path == name {
            return Some(file);
        }
        is_gone |= file.kind == ChangeKind::Renamed && file.old_path.as_deref() == Some(name);
    }
    is_gone.then(|| ChangedFile {
        kind: ChangeKind::Deleted,
        path: name.to_owned(),
        old_path: None,
    })
}

impl LogSource for FileLog {
    fn read(&self, filter: &Filter) -> Reading {
        self.log.reading(filter, Some(self.history.clone()))
    }

    fn refs(&self) -> BoxFuture<'static, Option<Arc<References>>> {
        self.log.refs_of(self.state.filter())
    }

    fn details(&self, commit: ObjectId) -> BoxFuture<'static, Result<Details, String>> {
        let details = self.log.details(commit);
        let name = self.history.name_in(&commit);
        Box::pin(async move {
            let mut details = details.await?;
            let name = name.as_deref().unwrap_or_default();
            details.files = the_only(details.files, name).into_iter().collect();
            details.against_parents.clear();
            Ok(details)
        })
    }

    fn state(&self) -> &Arc<LogState> {
        &self.state
    }

    fn file(&self) -> Option<&AskedFile> {
        Some(&self.asked)
    }

    fn me(&self) -> BoxFuture<'static, Option<String>> {
        self.log.me()
    }

    fn show_commit(&self, commit: String) {
        self.log.show_commit(commit);
    }

    fn differences(&self) -> Option<Arc<dyn DiffSource>> {
        self.log.differences()
    }

    fn issues(&self) -> Arc<Issues> {
        self.log.issues()
    }

    fn open_url(&self, url: &str) -> BoxFuture<'static, ()> {
        self.log.open_url(url)
    }

    fn containing(&self, commit: ObjectId) -> BoxFuture<'static, Option<Containing>> {
        self.log.containing(commit)
    }

    fn signatures(&self, commits: Vec<ObjectId>) -> BoxFuture<'static, Signatures> {
        self.log.signatures(commits)
    }

    fn signature(&self, commit: ObjectId) -> BoxFuture<'static, Option<Signature>> {
        self.log.signature(commit)
    }

    fn cards(&self, message: &str) -> BoxFuture<'static, Option<Vec<Card>>> {
        self.log.cards(message)
    }

    fn open_diff(&self, files: &[Combined], at: usize) {
        self.log.open_diff(files, at);
    }

    fn run_on_file(&self, command: &str, file: &Combined) -> BoxFuture<'static, ()> {
        self.log.run_on_file(command, file)
    }

    fn jump_to_source(&self, root: u8, path: &str) {
        self.log.jump_to_source(root, path);
    }

    fn absolute_path(&self, root: u8, path: &str) -> Option<String> {
        self.log.absolute_path(root, path)
    }

    fn root(&self) -> u8 {
        self.log.root()
    }

    fn root_name(&self, root: u8) -> Option<String> {
        self.log.root_name(root)
    }

    fn remembered(&self, key: &str) -> Option<String> {
        self.log.remembered(&format!("{KEPT}{key}"))
    }

    fn remember(&self, key: &str, value: Option<String>) {
        self.log.remember(&format!("{KEPT}{key}"), value);
    }
}
