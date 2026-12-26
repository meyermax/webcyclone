//! The window Push Commits as the plugin reads it: the commits and the files on the thread `git.read`, the push in the
//! queue of the operations (AR-4).

use std::sync::Arc;

use webcyclone_plugin_api::BoxFuture;

use super::{
    About, Destination, Order, Plan, PushSource, Range,
    commands::{WINDOW, is_of},
    files,
    force::Force,
    plan,
};
use crate::{
    Git,
    diff::DiffKey,
    log::{ChangedFile, LogState},
    operations::{Operation, short},
    repository::{Opened, Read},
    worker,
};

/// The source of the window of the plugin.
pub(crate) struct GitPush(pub(crate) Arc<Git>);

impl GitPush {
    fn read<T: Send + 'static>(
        &self,
        what: impl FnOnce(&Opened) -> Read<T> + Send + 'static,
    ) -> BoxFuture<'static, Result<T, String>> {
        let git = self.0.clone();
        Box::pin(async move {
            let Some((opened, _)) = git.known_repository().await else {
                return Err("the project is not in a repository".into());
            };
            let read = git.read.run(move |_| what(&opened));
            match read.await {
                Ok(Ok(read)) => Ok(read),
                Ok(Err(error)) => Err(error.0),
                Err(worker::Gone) => Err("reading panicked".into()),
            }
        })
    }
}

impl PushSource for GitPush {
    fn plan(&self, key: &str, to: Option<Destination>) -> BoxFuture<'static, Result<Plan, String>> {
        let about = About::of(key);
        let patterns = self.0.protected_patterns();
        self.read(move |opened| plan_in(opened, &about, to.as_ref(), &patterns))
    }

    fn beside(&self) -> BoxFuture<'static, Vec<Plan>> {
        let git = self.0.clone();
        let patterns = git.protected_patterns();
        Box::pin(async move {
            let Some((own, _)) = git.known_repository().await else {
                return Vec::new();
            };
            let roots = git.state().roots.clone();
            let read = git.read.run(move |_| {
                let others = roots.iter().filter(|opened| !Arc::ptr_eq(opened, &own));
                // One that is on no branch or cannot be read has nothing to send.
                let plans = others
                    .filter_map(|opened| plan_in(opened, &About::default(), None, &patterns).ok());
                plans.filter(Plan::can_push).collect()
            });
            read.await.unwrap_or_default()
        })
    }

    fn files(&self, range: Range) -> BoxFuture<'static, Result<Vec<ChangedFile>, String>> {
        let git = self.0.clone();
        Box::pin(async move {
            // The commits may be of another repository than the one the window works with (G51).
            let newest = range.newest.to_string();
            let Some((opened, _)) = git.known_repository_with(Some(&newest)).await else {
                return Err("the project is not in a repository".into());
            };
            let read = git
                .read
                .run(move |_| files(&opened.repository.to_thread_local(), range));
            match read.await {
                Ok(read) => read.map_err(|error| error.0),
                Err(worker::Gone) => Err("reading panicked".into()),
            }
        })
    }

    fn open_diff(&self, range: Range, file: &ChangedFile) {
        let (oldest, newest) = (range.oldest.to_string(), range.newest.to_string());
        let key = DiffKey::of_commits(&oldest, &newest, &file.path, file.old_path.clone());
        let _ = self.0.open_diff(&key, true);
    }

    fn push(&self, order: Order) {
        let _ = self.0.enqueue(Operation::PushTo(Box::new(order)));
    }

    fn push_each(&self, orders: Vec<Order>) {
        let _ = self.0.enqueue(Operation::PushEach(orders));
    }

    fn push_by_force(&self, order: Order, key: &str) {
        let force = Force {
            order,
            window: Some(key.to_owned()),
            seen: None,
        };
        let _ = self.0.enqueue(Operation::ForcePush(Box::new(force)));
    }

    fn close(&self, key: &str) {
        let _ = self.0.host.native_views.close(WINDOW.into(), key.into());
    }

    fn news(&self) -> &Arc<LogState> {
        &self.0.log
    }
}

/// What a push of a branch of a repository sends: of the current one for an empty name.
fn plan_in(
    opened: &Opened,
    about: &About,
    to: Option<&Destination>,
    patterns: &[String],
) -> Read<Plan> {
    let repository = opened.repository.to_thread_local();
    let mut about = about.clone();
    if about.branch.is_empty() {
        about.branch = current(&repository)?;
    }
    let mut plan = plan(&repository, &about, to)?;
    plan.repository = Some(opened.location.workdir.clone());
    if let Some(goes) = &mut plan.goes {
        let name = short(&goes.target.branch);
        goes.is_protected = patterns.iter().any(|pattern| is_of(pattern, name));
    }
    Ok(plan)
}

/// The branch HEAD is on, short.
pub(super) fn current(repository: &gix::Repository) -> Read<String> {
    use crate::repository::ReadError;

    let head = repository.head_name().map_err(ReadError::of)?;
    match head {
        Some(head) => Ok(head.shorten().to_string()),
        None => Err(ReadError("HEAD is not on a branch".into())),
    }
}
