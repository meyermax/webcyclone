//! The service `downloads` of a project in a process with several (UI-8, docs/decisions/0038). The files are
//! downloaded into the directory of the user, which every project shares: two projects that ask for the
//! same file at the same time get it downloaded once. Each project has its own [`NetworkDownloads`], which
//! knows the contributions of its plugins; a download it starts while another project downloads the same
//! file would remove what that one wrote (`.partial-*`), so the second waits and then finds the file.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use async_channel::{Receiver, Sender};
use webcyclone_core::{
    NetworkDownloads,
    api::{BoxFuture, downloads::Downloads, errors::ApiError},
};

/// The downloads that run in the process, by the id of their contribution: the same plugin is the same
/// file in every project. Another file under the same id only waits a little longer.
pub(crate) type Running = Arc<Mutex<HashMap<String, Receiver<()>>>>;

/// The downloads of one project, one at a time for each file in the process.
pub(crate) struct OneAtATime {
    pub downloads: NetworkDownloads,
    pub running: Running,
}

/// The turn of a download; dropped, it lets the next one go.
struct Turn {
    running: Running,
    id: String,
    _done: Sender<()>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.remove(&self.id);
    }
}

impl Downloads for OneAtATime {
    fn fetch(&self, download: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            let _turn = loop {
                let other = {
                    let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
                    match running.get(&download) {
                        Some(other) => other.clone(),
                        None => {
                            let (done, waited) = async_channel::bounded(1);
                            running.insert(download.clone(), waited);
                            break Turn {
                                running: self.running.clone(),
                                id: download.clone(),
                                _done: done,
                            };
                        }
                    }
                };
                // Nothing is ever sent: the channel is closed when the other one is done.
                let _ = other.recv().await;
            };
            self.downloads.fetch(download).await
        })
    }

    fn find(&self, download: String) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        self.downloads.find(download)
    }
}
