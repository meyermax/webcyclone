//! The log as the plugin reads it: the history on the thread `git.log`, the references and the details of a
//! commit on the thread `git.read`, the difference of a file of a commit in a tab of `git.diff` (AR-3, AR-4).

use std::sync::{Arc, atomic::AtomicBool};

use webcyclone_plugin_api::{BoxFuture, commands::Argument, values::Value};

use super::{
    AskedFile, Combined, Details, Fed, Feed, Filter, LogSource, LogState, ObjectId, Reading,
    References,
    about::{Containing, Signature},
    commands::{BRANCH_CLICK_SETTING, CLICK_GOES},
    details,
    file::FileLog,
    history::{self, FileHistory},
    issues::{Issues, NOT_OPENED},
};
use crate::{
    Git, diff::DiffSource, history::rewrite::Rewrite, jira::Card, operations::Told,
    repository::Opened, signatures::Signatures, worker,
};

/// The command that opens a file of the project in the editor (`editor.open-file` of the core).
const OPEN_FILE: &str = "editor.open-file";

/// The source of the log of the plugin.
pub(crate) struct GitLog(pub(crate) Arc<Git>);

/// Closes the feed when the job of the reading is done with, run or not: the view never waits for a
/// reading that will not come.
pub(super) struct CloseOnDrop(pub(super) Arc<Feed>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// The repositories for the thread that reads them.
fn of_this_thread(opened: &[(u8, Arc<Opened>)]) -> Vec<history::Root> {
    let roots = opened.iter().map(|(number, opened)| history::Root {
        number: *number,
        repository: opened.repository.to_thread_local(),
    });
    roots.collect()
}

impl GitLog {
    /// The references of the repositories that a reading of this filter has: what they name is compared with where the
    /// reading started.
    pub(super) fn refs_of(&self, filter: Filter) -> BoxFuture<'static, Option<Arc<References>>> {
        let git = self.0.clone();
        Box::pin(async move {
            git.known_repository().await?;
            let (opened, all) = git.roots_of_the_log(&filter);
            let read = git
                .read
                .run(move |_| history::refs_of(&of_this_thread(&opened), all))
                .await;
            match read {
                Ok(Ok((refs, _))) => Some(Arc::new(refs)),
                Ok(Err(_)) | Err(worker::Gone) => None,
            }
        })
    }

    /// Reads the log in the background; with `file` the history of one file (G15).
    pub(super) fn reading(&self, filter: &Filter, file: Option<Arc<FileHistory>>) -> Reading {
        let feed = Arc::new(Feed::default());
        let git = self.0.clone();
        let filter = filter.clone();
        let closing = CloseOnDrop(feed.clone());
        let state = git.log.clone();
        let is_of_a_file = file.is_some();
        let is_known = git.state().discovered;
        if !is_known {
            // Not looked for yet: nothing comes, and the view reads again when the plugin has looked
            // (`repository_changed`).
            drop(closing);
            return Reading::new(feed, Box::new(()));
        }
        let (opened, all) = git.roots_of_the_log(&filter);
        if opened.is_empty() {
            feed.send(Fed::NoRepository);
            drop(closing);
            return Reading::new(feed, Box::new(()));
        }
        let job = move |stop: &Arc<AtomicBool>| {
            let closing = closing;
            let feed = &closing.0;
            let zone = jiff::tz::TimeZone::system();
            let now = jiff::Timestamp::now().as_second();
            let roots = of_this_thread(&opened);
            let file = file.as_deref();
            match history::read_roots(roots, all, &filter, file, (zone, now), feed, stop) {
                Ok(authors) => {
                    let stopped = stop.load(std::sync::atomic::Ordering::Relaxed);
                    // Of the history of a file only its own went by.
                    if filter.author.is_none() && file.is_none() && !stopped {
                        state.set_authors(authors);
                    }
                }
                Err(error) => feed.send(Fed::Failed(error.0)),
            }
        };
        // The history of a file does not wait until a long log is read.
        let worker = match is_of_a_file {
            true => &git.file_worker,
            false => &git.log_worker,
        };
        let pending = worker.run(job);
        Reading::new(feed, Box::new(pending))
    }
}

impl LogSource for GitLog {
    fn read(&self, filter: &Filter) -> Reading {
        self.reading(filter, None)
    }

    fn refs(&self) -> BoxFuture<'static, Option<Arc<References>>> {
        self.refs_of(self.0.log.filter())
    }

    fn details(&self, commit: ObjectId) -> BoxFuture<'static, Result<Details, String>> {
        let git = self.0.clone();
        Box::pin(async move {
            let id = commit.to_string();
            let Some((opened, _)) = git.known_repository_with(Some(&id)).await else {
                return Err("the project is not in a repository".into());
            };
            let read = git
                .read
                .run(move |_| details::details(&opened.repository.to_thread_local(), commit))
                .await;
            match read {
                Ok(Ok(details)) => Ok(details),
                Ok(Err(error)) => Err(error.0),
                Err(worker::Gone) => Err("reading the commit panicked".into()),
            }
        })
    }

    fn signatures(&self, commits: Vec<ObjectId>) -> BoxFuture<'static, Signatures> {
        let git = self.0.clone();
        Box::pin(async move { git.signatures(&commits).await })
    }

    fn state(&self) -> &Arc<LogState> {
        &self.0.log
    }

    fn issues(&self) -> Arc<Issues> {
        self.0.issues()
    }

    fn open_url(&self, url: &str) -> BoxFuture<'static, ()> {
        let (git, url) = (self.0.clone(), url.to_owned());
        Box::pin(async move {
            if let Err(error) = git.host.system.open_url(url).await {
                git.tell(Told::new(NOT_OPENED).with("reason", error.message));
            }
        })
    }

    fn run_on_file(&self, command: &str, file: &Combined) -> BoxFuture<'static, ()> {
        let (git, command, file) = (self.0.clone(), command.to_owned(), file.clone());
        Box::pin(async move { git.run_on_file(&command, file).await })
    }

    fn me(&self) -> BoxFuture<'static, Option<String>> {
        let git = self.0.clone();
        Box::pin(async move { git.me().await })
    }

    fn goes_to_branches(&self) -> bool {
        let click = self.0.host.settings.get(BRANCH_CLICK_SETTING.into());
        matches!(click, Ok(Value::Text(click)) if click == CLICK_GOES)
    }

    fn history_of(&self, asked: &AskedFile) -> Option<Arc<dyn LogSource>> {
        Some(Arc::new(FileLog::new(self.0.clone(), asked)))
    }

    fn differences(&self) -> Option<Arc<dyn DiffSource>> {
        Some(crate::diff::source(&self.0))
    }

    fn rewrite(&self, planned: Rewrite) {
        // What comes of it the operation says itself.
        let _ = self.0.start_rewrite(planned);
    }

    fn files_at(
        &self,
        commit: ObjectId,
        folder: &str,
    ) -> BoxFuture<'static, Result<Vec<(String, bool)>, String>> {
        let (git, folder) = (self.0.clone(), folder.to_owned());
        Box::pin(async move {
            let id = commit.to_string();
            let Some((opened, _)) = git.known_repository_with(Some(&id)).await else {
                return Err("the project is not in a repository".into());
            };
            let read = git.read.run(move |_| {
                details::folder_at(&opened.repository.to_thread_local(), commit, &folder)
            });
            match read.await {
                Ok(Ok(entries)) => Ok(entries),
                Ok(Err(error)) => Err(error.0),
                Err(worker::Gone) => Err("reading the files panicked".into()),
            }
        })
    }

    fn change_files(&self, command: &str, files: &[Combined]) -> BoxFuture<'static, ()> {
        let (git, command, files) = (self.0.clone(), command.to_owned(), files.to_vec());
        Box::pin(async move { git.change_files(&command, &files).await })
    }

    fn containing(&self, commit: ObjectId) -> BoxFuture<'static, Option<Containing>> {
        let git = self.0.clone();
        Box::pin(async move { git.containing(commit).await })
    }

    fn signature(&self, commit: ObjectId) -> BoxFuture<'static, Option<Signature>> {
        let git = self.0.clone();
        Box::pin(async move { git.signature(commit).await })
    }

    fn cards(&self, message: &str) -> BoxFuture<'static, Option<Vec<Card>>> {
        let (git, message) = (self.0.clone(), message.to_owned());
        Box::pin(async move { Some(git.jira().cards(&message).await) })
    }

    fn open_diff(&self, files: &[Combined], at: usize) {
        let Some(file) = files.get(at) else {
            return;
        };
        // The difference goes through the files as the window has them: of a merge not all of them (G43).
        self.0
            .log
            .set_compared(files.iter().map(Combined::key).collect());
        let _ = self.0.open_diff(&file.key(), true);
    }

    fn branches(&self) -> BoxFuture<'static, Option<Result<crate::branch_tree::Listing, String>>> {
        let git = self.0.clone();
        Box::pin(async move {
            let (opened, _) = git.known_repository().await?;
            let read = git
                .read
                .run(move |_| crate::branch_tree::read(&opened.repository.to_thread_local()))
                .await;
            Some(match read {
                Ok(Ok(refs)) => {
                    let mut refs = git.with_favorites(refs);
                    refs.mine = git.my_branches().await;
                    Ok(refs)
                }
                Ok(Err(error)) => Err(error.0),
                Err(worker::Gone) => Err("reading the branches panicked".into()),
            })
        })
    }

    fn remembered(&self, key: &str) -> Option<String> {
        let store = webcyclone_plugin_api::storage::Store::Project;
        self.0.host.storage.get(store, key.into()).ok().flatten()
    }

    fn remember(&self, key: &str, value: Option<String>) {
        let store = webcyclone_plugin_api::storage::Store::Project;
        // A store that cannot keep it leaves it to this run.
        let _ = self.0.host.storage.set(store, key.into(), value);
    }

    fn jump_to_source(&self, root: u8, path: &str) {
        let Some(path) = self
            .0
            .location_of(root)
            .and_then(|location| location.in_project(path))
        else {
            return;
        };
        let arguments = vec![
            Argument::new("path", path),
            Argument::new("line", 0_i64),
            Argument::new("character", 0_i64),
        ];
        // The editor says itself when the file is not there.
        let _ = self.0.host.commands.execute(OPEN_FILE.into(), arguments);
    }

    fn root(&self) -> u8 {
        self.0.number_of_the_chosen()
    }

    fn root_name(&self, root: u8) -> Option<String> {
        let location = self.0.location_of(root)?;
        let name = location.workdir.file_name()?;
        name.to_str().map(str::to_owned)
    }

    fn absolute_path(&self, root: u8, path: &str) -> Option<String> {
        let location = self.0.location_of(root)?;
        let path = location.workdir.join(path);
        path.to_str().map(str::to_owned)
    }
}
