//! Downloads without a network: the service `downloads` of the host for tests.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

use crate::{
    api::{
        BoxFuture,
        downloads::{Download, Downloads},
        errors::ApiError,
    },
    error::ErrorCode,
    lock,
    registry::Registry,
};

/// What can be downloaded. A clone is the same.
#[derive(Clone)]
pub struct MemoryDownloads {
    registry: Registry,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// The checksum of what is there, and where it gets to, by the address.
    offered: BTreeMap<String, (String, String)>,
    downloaded: BTreeSet<String>,
}

impl MemoryDownloads {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            state: Arc::default(),
        }
    }

    /// Puts something at an address, with its checksum. When it is downloaded, it is in `directory`.
    pub fn offer(&self, url: &str, sha512: &str, directory: &str) {
        let offer = (sha512.to_owned(), directory.to_owned());
        lock(&self.state).offered.insert(url.to_owned(), offer);
    }

    fn contribution(&self, id: &str) -> Result<Download, ApiError> {
        let entry = self.registry.find::<Download>(id).ok_or_else(|| {
            ErrorCode::DownloadsUnknown.error(
                format!("download {id}"),
                "there is no such download",
                "the id of a registered download",
                "correct the id or enable the plugin that has the download",
            )
        })?;
        Ok(entry.value.clone())
    }
}

impl Downloads for MemoryDownloads {
    fn fetch(&self, download: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            let contribution = self.contribution(&download)?;
            let mut state = lock(&self.state);
            let place = format!("download {download}, {}", contribution.url);
            let offered = state.offered.get(&contribution.url);
            let (sha512, directory) = offered.cloned().ok_or_else(|| {
                ErrorCode::DownloadsFailed.error(
                    place.clone(),
                    "there is nothing at the address",
                    "a file at the address",
                    "check the network, then repeat",
                )
            })?;
            if sha512 != contribution.sha512 {
                return Err(ErrorCode::DownloadsChecksum.error(
                    place,
                    format!("the sha512 of the file is {sha512}"),
                    format!("the sha512 {}", contribution.sha512),
                    "do not use the file: it is not the one the plugin was made for",
                ));
            }
            state.downloaded.insert(contribution.url);
            Ok(directory)
        })
    }

    fn find(&self, download: String) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        Box::pin(async move {
            let contribution = self.contribution(&download)?;
            let state = lock(&self.state);
            let is_there = state.downloaded.contains(&contribution.url);
            let offered = state.offered.get(&contribution.url);
            Ok(offered
                .filter(|_| is_there)
                .map(|(_, directory)| directory.clone()))
        })
    }
}
