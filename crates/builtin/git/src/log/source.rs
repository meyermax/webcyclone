//! The log as the plugin reads it: the history on the thread `git.log`, the references and the details of a
//! commit on the thread `git.read`, the difference of a file of a commit in a tab of `git.diff` (AR-3, AR-4).

use std::sync::{Arc, atomic::AtomicBool};

use webcyclone_plugin_api::{BoxFuture, pick_lists::PickAnchor};

use super::{
    ChangedFile, Choice, Details, Fed, Feed, Filter, LogSource, LogState, ObjectId, Reading,
    References, details, history,
};
use crate::{
    Git,
    diff::{DiffKey, commands::DIFF},
    log::commands::{LOG_AUTHORS, LOG_BRANCHES},
    worker,
};

/// The source of the log of the plugin.
pub(crate) struct GitLog(pub(crate) Arc<Git>);

/// Closes the feed when the job of the reading is done with, run or not: the view never waits for a
/// reading that will not come.
struct CloseOnDrop(Arc<Feed>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl LogSource for GitLog {
    fn read(&self, filter: &Filter) -> Reading {
        let feed = Arc::new(Feed::default());
        let git = self.0.clone();
        let filter = filter.clone();
        let closing = CloseOnDrop(feed.clone());
        let state = git.log.clone();
        let opened = {
            let state = git.state();
            state.discovered.then(|| state.repository.clone())
        };
        let Some(opened) = opened else {
            // Not looked for yet: nothing comes, and the view reads again when the plugin has looked
            // (`repository_changed`).
            drop(closing);
            return Reading::new(feed, Box::new(()));
        };
        let Some(opened) = opened else {
            feed.send(Fed::NoRepository);
            drop(closing);
            return Reading::new(feed, Box::new(()));
        };
        let job = move |stop: &Arc<AtomicBool>| {
            let closing = closing;
            let feed = &closing.0;
            let zone = jiff::tz::TimeZone::system();
            let repository = opened.repository.to_thread_local();
            match history::read(repository, &filter, zone, feed, stop) {
                Ok(authors) => {
                    let stopped = stop.load(std::sync::atomic::Ordering::Relaxed);
                    if filter.author.is_none() && !stopped {
                        state.set_authors(authors);
                    }
                }
                Err(error) => feed.send(Fed::Failed(error.0)),
            }
        };
        let pending = git.log_worker.run(job);
        Reading::new(feed, Box::new(pending))
    }

    fn refs(&self) -> BoxFuture<'static, Option<Arc<References>>> {
        let git = self.0.clone();
        Box::pin(async move {
            let (opened, _) = git.known_repository().await?;
            let read = git
                .read
                .run(move |_| history::refs(&opened.repository.to_thread_local()))
                .await;
            match read {
                Ok(Ok(refs)) => Some(Arc::new(refs)),
                Ok(Err(_)) | Err(worker::Gone) => None,
            }
        })
    }

    fn details(&self, commit: ObjectId) -> BoxFuture<'static, Result<Details, String>> {
        let git = self.0.clone();
        Box::pin(async move {
            let Some((opened, _)) = git.known_repository().await else {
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

    fn state(&self) -> &Arc<LogState> {
        &self.0.log
    }

    fn open_diff(&self, commit: ObjectId, file: &ChangedFile) {
        let key = DiffKey::in_commit(&commit.to_string(), &file.path, file.old_path.clone());
        let _ = self
            .0
            .host
            .native_views
            .open(DIFF.into(), key.encode(), true);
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
                Ok(Ok(refs)) => Ok(refs),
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

    fn choose(&self, what: Choice) {
        let list = match what {
            Choice::Branch => LOG_BRANCHES,
            Choice::Author => LOG_AUTHORS,
        };
        let _ = self
            .0
            .host
            .pick_lists
            .show(list.into(), None, PickAnchor::Center);
    }
}
