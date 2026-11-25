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
                },
            );
        }
        // It may have been removed since it was found, and nobody would cancel it.
        if self.calls.registry().get::<BackgroundTask>(id).is_none() {
            lock(&self.running).remove(&id);
            return;
        }
        let request = self.calls.background(task);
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
}

#[cfg(test)]
mod tests;
