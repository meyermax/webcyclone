//! The queue of the repository (AR-4): every operation runs on one thread of its own, in the order it was asked,
//! and the caller awaits a channel — the main thread, the thread of the server of the control API and the executor
//! of GPUI never wait for the disk or for `git`. While nothing is asked the thread sleeps on the channel: no timer,
//! no polling (docs/decisions/0066).
//!
//! An operation whose caller is gone before its turn — a call cancelled or past its deadline — does not start:
//! what timed out is not done. An operation that panics answers an error and the queue goes on (REL-1).

use std::{
    panic::{self, AssertUnwindSafe},
    path::Path,
    sync::Arc,
    thread,
};

use webcyclone_core::{
    ErrorCode,
    api::{BoxFuture, errors::ApiError},
};

use crate::{
    layout::Layout,
    message::Actor,
    repository::{Applied, Change, Repository, Scope, Target, Written},
};

type Job = Box<dyn FnOnce(&Repository) + Send>;

/// The answer of an operation of the queue.
pub type Answer<T> = BoxFuture<'static, Result<T, ApiError>>;

/// The repository of the configuration behind its queue. A clone is the same queue; the thread ends when the last
/// clone is dropped.
#[derive(Clone)]
pub struct Changes {
    shared: Arc<Shared>,
}

struct Shared {
    jobs: async_channel::Sender<Job>,
    repository: Arc<Repository>,
}

impl Changes {
    /// Starts the thread of the queue. Nothing is read or run until an operation is asked.
    pub fn start(repository: Repository) -> Self {
        let repository = Arc::new(repository);
        let (jobs, queue) = async_channel::unbounded::<Job>();
        let worker = repository.clone();
        // Without the thread every operation answers that the queue stopped: the channel closes with `queue`.
        let _ = thread::Builder::new()
            .name("configuration repository".into())
            .spawn(move || {
                while let Ok(job) = queue.recv_blocking() {
                    let _ = panic::catch_unwind(AssertUnwindSafe(|| job(&worker)));
                }
            });
        Self {
            shared: Arc::new(Shared { jobs, repository }),
        }
    }

    pub fn layout(&self) -> &Layout {
        self.shared.repository.layout()
    }

    /// The editor of WebCyclone saved this file for a person ([`Repository::saved_by_person`]). Waits for nothing:
    /// this process knows at once, and a thread of its own writes the save for the other processes — the queue may be
    /// busy, and the lock of the repository held by another process (review A of stage 5, docs/decisions/0102).
    pub fn saved_by_person(&self, path: &Path) {
        let repository = self.shared.repository.clone();
        repository.saved_in_memory(path);
        let path = path.to_path_buf();
        let spawned = thread::Builder::new()
            .name("configuration save".into())
            .spawn(move || repository.note_save(&path));
        // Without a thread the other processes do not hear of it; this one has it.
        drop(spawned);
    }

    /// The keys of the settings only a person changes, as the caller knows them now ([`Repository::close_settings`]).
    /// Waits for nothing.
    pub fn close_settings(&self, keys: std::collections::BTreeSet<String>) {
        self.shared.repository.close_settings(keys);
    }

    /// Makes the repository if there is none: when the control API starts, before an agent can change anything.
    pub fn ensure(&self) -> Answer<()> {
        self.run(Repository::ensure)
    }

    /// The same, and nobody waits for the answer: the repository is made when the control API starts, before an
    /// agent can change anything; what goes wrong is told when an agent tries a change.
    pub fn ensure_in_the_background(&self) {
        let job: Job = Box::new(|repository| {
            let _ = repository.ensure();
        });
        let _ = self.shared.jobs.try_send(job);
    }

    /// A change of an action method ([`Repository::change`]): `write` runs on the thread of the queue, in the turn
    /// of the change, and says what it wrote.
    pub fn change(
        &self,
        by: Actor,
        method: &str,
        subject: &str,
        declared: Vec<String>,
        write: impl FnOnce(&Path) -> Result<Vec<Written>, ApiError> + Send + 'static,
    ) -> Answer<Applied> {
        let (method, subject) = (method.to_owned(), subject.to_owned());
        self.run(move |repository| repository.change(&by, &method, &subject, &declared, write))
    }

    /// `changes.commit` ([`Repository::commit_agent`]).
    pub fn commit(&self, by: Actor, subject: &str, text: &str, scope: Scope) -> Answer<Applied> {
        let (subject, text) = (subject.to_owned(), text.to_owned());
        self.run(move |repository| repository.commit_agent(&by, &subject, &text, &scope))
    }

    /// A rollback ([`Repository::rollback`]).
    pub fn rollback(&self, by: Actor, target: Target) -> Answer<Applied> {
        self.run(move |repository| repository.rollback(&by, &target))
    }

    /// The latest `limit` changes ([`Repository::changes`]).
    pub fn list(&self, limit: usize) -> Answer<Vec<Change>> {
        self.run(move |repository| repository.changes(limit))
    }

    /// Asks the thread of the queue: the operation is in the queue when this returns, the future answers it.
    fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Repository) -> Result<T, ApiError> + Send + 'static,
    ) -> Answer<T> {
        let (reply, answer) = async_channel::bounded(1);
        let job: Job = Box::new(move |repository| {
            // Nobody waits any more: what did not start is not done.
            if reply.is_closed() {
                return;
            }
            let _ = reply.try_send(work(repository));
        });
        let sent = self.shared.jobs.try_send(job).is_ok();
        Box::pin(async move {
            if !sent {
                return Err(stopped());
            }
            answer.recv().await.unwrap_or_else(|_| Err(stopped()))
        })
    }
}

/// The thread of the queue is gone, or an operation ended without an answer.
fn stopped() -> ApiError {
    ErrorCode::ControlInternal.error(
        crate::errors::REPOSITORY_PLACE,
        "the operation of the repository of the configuration ended without an answer",
        "an answer or an error",
        "report it: this is a mistake of WebCyclone; try again",
    )
}
