//! The window Push Commits as the plugin reads it: the commits and the files on the thread `git.read`, the push in the
//! queue of the operations (AR-4).

use std::sync::Arc;

use webcyclone_plugin_api::BoxFuture;

use super::{Destination, Order, Plan, PushSource, Range, commands::WINDOW, files, plan};
use crate::{
    Git,
    diff::DiffKey,
    log::{ChangedFile, LogState},
    operations::Operation,
    repository::Read,
    worker,
};

/// The source of the window of the plugin.
pub(crate) struct GitPush(pub(crate) Arc<Git>);

impl GitPush {
    fn read<T: Send + 'static>(
        &self,
        what: impl FnOnce(&gix::Repository) -> Read<T> + Send + 'static,
    ) -> BoxFuture<'static, Result<T, String>> {
        let git = self.0.clone();
        Box::pin(async move {
            let Some((opened, _)) = git.known_repository().await else {
                return Err("the project is not in a repository".into());
            };
            let read = git
                .read
                .run(move |_| what(&opened.repository.to_thread_local()));
            match read.await {
                Ok(Ok(read)) => Ok(read),
                Ok(Err(error)) => Err(error.0),
                Err(worker::Gone) => Err("reading panicked".into()),
            }
        })
    }
}

impl PushSource for GitPush {
    fn plan(
        &self,
        branch: &str,
        to: Option<Destination>,
    ) -> BoxFuture<'static, Result<Plan, String>> {
        let branch = branch.to_owned();
        self.read(move |repository| {
            let branch = match branch.is_empty() {
                false => branch,
                true => current(repository)?,
            };
            plan(repository, &branch, to.as_ref())
        })
    }

    fn files(&self, range: Range) -> BoxFuture<'static, Result<Vec<ChangedFile>, String>> {
        self.read(move |repository| files(repository, range))
    }

    fn open_diff(&self, range: Range, file: &ChangedFile) {
        let (oldest, newest) = (range.oldest.to_string(), range.newest.to_string());
        let key = DiffKey::of_commits(&oldest, &newest, &file.path, file.old_path.clone());
        let _ = self.0.open_diff(&key, true);
    }

    fn push(&self, order: Order) {
        let _ = self.0.enqueue(Operation::PushTo(Box::new(order)));
    }

    fn close(&self, key: &str) {
        let _ = self.0.host.native_views.close(WINDOW.into(), key.into());
    }

    fn news(&self) -> &Arc<LogState> {
        &self.0.log
    }
}

/// The branch HEAD is on, short.
fn current(repository: &gix::Repository) -> Read<String> {
    use crate::repository::ReadError;

    let head = repository.head_name().map_err(ReadError::of)?;
    match head {
        Some(head) => Ok(head.shorten().to_string()),
        None => Err(ReadError("HEAD is not on a branch".into())),
    }
}
