//! Background tasks of plugins: the service `background` of the host.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use async_channel::Sender;
use futures_lite::future;

use crate::{
    api::{
        BoxFuture,
        background::{Background, BackgroundTask},
        errors::ApiError,
        texts::Message,
    },
    call::{Calls, closed},
    error::ErrorCode,
    id::ContributionId,
    lock,
    point::ExtensionPoint,
    registry::{Change, Found},
    runtime::{self, Runtime},
};

/// Runs the background tasks. A clone is the same service.
#[derive(Clone)]
pub struct BackgroundTasks(Arc<Inner>);

struct Inner {
    calls: Calls,
    runtime: Arc<dyn Runtime>,
    running: Mutex<BTreeMap<ContributionId, Running>>,
}

struct Running {
    /// Started once more meanwhile.
    again: bool,
    /// Nothing is sent. Dropping it cancels the task.
    _cancel: Sender<()>,
    /// What the task said it does that changes the files (`background.finish-before-leaving`).
    finishing: Option<Finishing>,
    /// What a person sees of it (UI-10): told what it marks.
    operation: Option<Arc<crate::operations::CallOperation>>,
}

/// A task that changes the files, until it takes it back or ends: dropping the sender wakes who waits.
struct Finishing {
    doing: Message,
    _done: Sender<()>,
    done: async_channel::Receiver<()>,
}

impl BackgroundTasks {
    /// Starts the tasks with `at-start` when they are registered and cancels the ones that are removed. Made
    /// before the plugins are registered.
    pub fn new(calls: Calls, runtime: Arc<dyn Runtime>) -> Self {
        let mut changes = calls.registry().subscribe();
        let service = Self(Arc::new(Inner {
            calls,
            runtime: runtime.clone(),
            running: Mutex::default(),
        }));
        let inner = Arc::downgrade(&service.0);
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let Some(inner) = inner.upgrade() else {
                    return;
                };
                inner.handle(change);
            }
        }));
        service
    }
}

impl BackgroundTasks {
    /// The tasks that change the files now (`background.finish-before-leaving`): what each does, by its plugin;
    /// and a future that completes when every one of them took it back or ended. The application waits for it
    /// before a project closes and before it quits by its command, with the processes of
    /// [`crate::SystemProcesses::finishing`] (review C of stage 3, finding 1, docs/decisions/0064).
    pub fn finishing(
        &self,
    ) -> (
        Vec<crate::processes::Finishing>,
        impl Future<Output = ()> + Send + 'static + use<>,
    ) {
        let registry = self.0.calls.registry();
        let mut finishing = Vec::new();
        let mut done = Vec::new();
        for (id, running) in lock(&self.0.running).iter() {
            let Some(marked) = &running.finishing else {
                continue;
            };
            let plugin = registry
                .get::<BackgroundTask>(*id)
                .map(|entry| entry.plugin.as_str().to_owned())
                .unwrap_or_default();
            finishing.push(crate::processes::Finishing {
                plugin,
                doing: marked.doing.clone(),
            });
            done.push(marked.done.clone());
        }
        let all = async move {
            for done in done {
                // Nothing is ever sent: the channel is closed when the mark goes.
                let _ = done.recv().await;
            }
        };
        (finishing, all)
    }
}

impl Inner {
    fn handle(self: &Arc<Self>, change: Change) {
        match change {
            Change::Added {
                point: ExtensionPoint::BackgroundTasks,
                id,
                ..
            } => {
                let registry = self.calls.registry();
                let found = registry.look_up_by_id::<BackgroundTask>(id);
                if let Some(found) = found.filter(|found| found.entry.value.at_start) {
                    self.start(found);
                }
            }
            Change::Removed {
                point: ExtensionPoint::BackgroundTasks,
                id,
                ..
            } => {
                let removed = lock(&self.running).remove(&id);
                drop(removed);
            }
            _ => {}
        }
    }

    fn start(self: &Arc<Self>, task: Found<BackgroundTask>) {
        let id = task.entry.id;
        let (cancel, cancelled) = async_channel::bounded(1);
        {
            let mut running = lock(&self.running);
            if let Some(running) = running.get_mut(&id) {
                running.again = true;
                return;
            }
            running.insert(
                id,
                Running {
                    again: false,
                    _cancel: cancel,
                    finishing: None,
                    operation: None,
                },
            );
        }
        // It may have been removed since it was found, and nobody would cancel it.
        if self.calls.registry().get::<BackgroundTask>(id).is_none() {
            lock(&self.running).remove(&id);
            return;
        }
        // A person stops it as its contribution is removed: the future is dropped at its next `await`, and it is not
        // run again (UI-10).
        let stopping = Arc::downgrade(self);
        let stop: crate::operations::Stop = Arc::new(move || {
            if let Some(inner) = stopping.upgrade() {
                let removed = lock(&inner.running).remove(&id);
                drop(removed);
            }
        });
        let (request, operation) = self.calls.background(task, stop);
        if let Some(running) = lock(&self.running).get_mut(&id) {
            running.operation = operation;
        }
        let inner = Arc::downgrade(self);
        self.runtime.spawn(Box::pin(async move {
            let ended = async {
                // The error is in the statistics of the plugin.
                let _ = request.await;
                true
            };
            let was_cancelled = async {
                closed(cancelled).await;
                false
            };
            // A request that is dropped is cancelled.
            if future::or(ended, was_cancelled).await
                && let Some(inner) = Weak::upgrade(&inner)
            {
                inner.ended(id);
            }
        }));
    }

    fn ended(self: &Arc<Self>, id: ContributionId) {
        let running = lock(&self.running).remove(&id);
        if !running.is_some_and(|running| running.again) {
            return;
        }
        let registry = self.calls.registry();
        if let Some(found) = registry.look_up_by_id::<BackgroundTask>(id) {
            self.start(found);
        }
    }
}

/// The service of the host.
impl Background for BackgroundTasks {
    fn start(&self, task: String) -> Result<(), ApiError> {
        let registry = self.0.calls.registry();
        let found = registry.look_up::<BackgroundTask>(&task).ok_or_else(|| {
            ErrorCode::BackgroundUnknown.error(
                format!("background task {task}"),
                "there is no such background task",
                "the id of a registered background task",
                "correct the id or enable the plugin that has the task",
            )
        })?;
        self.0.start(found);
        Ok(())
    }

    fn sleep(&self, milliseconds: u32) -> BoxFuture<'_, ()> {
        let duration = Duration::from_millis(milliseconds.into());
        Box::pin(runtime::sleep(&*self.0.runtime, duration))
    }

    fn finish_before_leaving(&self, task: String, doing: Option<Message>) -> Result<(), ApiError> {
        let registry = self.0.calls.registry();
        let found = registry.look_up::<BackgroundTask>(&task).ok_or_else(|| {
            ErrorCode::BackgroundUnknown.error(
                format!("background task {task}"),
                "there is no such background task",
                "the id of a registered background task",
                "correct the id or enable the plugin that has the task",
            )
        })?;
        let mut running = lock(&self.0.running);
        // A task that does not run has nothing to finish.
        let Some(running) = running.get_mut(&found.entry.id) else {
            return Ok(());
        };
        // What it does is an operation, and one that a person does not stop: it must not be cut (UI-10).
        if let Some(operation) = &running.operation {
            operation.finishing(doing.clone());
        }
        match (doing, &mut running.finishing) {
            (Some(doing), Some(marked)) => marked.doing = doing,
            (Some(doing), None) => {
                let (sender, receiver) = async_channel::bounded(1);
                running.finishing = Some(Finishing {
                    doing,
                    _done: sender,
                    done: receiver,
                });
            }
            (None, finishing) => *finishing = None,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
