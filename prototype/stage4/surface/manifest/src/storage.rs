//! The data store of a plugin (PL-13, question 25 of docs/decisions/0050): keys and string values, one store
//! for the plugin everywhere and one for each project.
//!
//! On the disk: `<data directory>/plugin-data/<id>/global.json` and
//! `<data directory>/plugin-data/<id>/projects/<16 hex of SHA-256 of the real root>.json`, the root written
//! inside for people. Not in the folder of the plugin (a copy of it carries no data) and not in the project
//! (it is not committed).
//!
//! `get` answers from memory; `set` changes memory at once and the file is written whole later, by one task
//! for many changes: temporary file, `fsync`, rename, `fsync` of the directory — a crash leaves the old file or
//! the new one, never a half (`webcyclone_core::write_whole`).

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use sha2::{Digest as _, Sha256};
use webcyclone_plugin_api::errors::ApiError;

use crate::error;

/// Limits of a store; a call over them ends with `storage.too-big`.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub key: usize,
    pub value: usize,
    pub total: usize,
}

impl Default for Limits {
    fn default() -> Self {
        // A key is a name, a value a document of settings or a cache entry; a plugin that keeps more keeps
        // files of its own (it has no such service: a question for a later stage).
        Self { key: 256, value: 1024 * 1024, total: 8 * 1024 * 1024 }
    }
}

pub struct Store {
    file: PathBuf,
    values: BTreeMap<String, String>,
    size: usize,
    limits: Limits,
    changed: bool,
    /// What `project` was, for people reading the file.
    root: Option<String>,
}

/// Where the store of a plugin is.
pub fn file_of(data_dir: &Path, plugin: &str, real_root: Option<&Path>) -> PathBuf {
    let dir = data_dir.join("plugin-data").join(plugin);
    match real_root {
        None => dir.join("global.json"),
        Some(root) => {
            let hash = Sha256::digest(root.as_os_str().as_encoded_bytes());
            let name: String = hash.iter().take(8).map(|byte| format!("{byte:02x}")).collect();
            dir.join("projects").join(format!("{name}.json"))
        }
    }
}

impl Store {
    /// Reads the store; no file is an empty store. Reads the disk: when the plugin is woken.
    pub fn open(file: PathBuf, root: Option<&Path>, limits: Limits) -> Result<Self, ApiError> {
        let place = format!("file {}", file.display());
        let values = match fs::read(&file) {
            Ok(bytes) => {
                let document: serde_json::Value = serde_json::from_slice(&bytes).map_err(|reason| {
                    error(
                        "storage.unreadable",
                        &place,
                        format!("the data of the plugin cannot be read: {reason}"),
                        "the JSON that WebCyclone writes",
                        "delete the file to start the data of the plugin anew",
                    )
                })?;
                let values = document.get("values").and_then(serde_json::Value::as_object);
                let values = values.into_iter().flatten();
                values.filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned()))).collect()
            }
            Err(reason) if reason.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(reason) => {
                return Err(error("storage.unreadable", &place, reason.to_string(), "a file that can be read", "check the disk"));
            }
        };
        let size = values.iter().map(|(key, value): (&String, &String)| key.len() + value.len()).sum();
        Ok(Self { file, values, size, limits, changed: false, root: root.map(|root| root.display().to_string()) })
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn keys(&self, prefix: &str) -> Vec<String> {
        let keys = self.values.range(prefix.to_owned()..).map(|(key, _)| key);
        keys.take_while(|key| key.starts_with(prefix)).cloned().collect()
    }

    /// Changes memory; [`Store::save`] writes it. Absent removes the key.
    pub fn set(&mut self, key: &str, value: Option<String>) -> Result<(), ApiError> {
        let place = format!("data of the plugin, key {key}");
        if key.is_empty() || key.len() > self.limits.key {
            return Err(error("storage.invalid-key", place, format!("the key has {} bytes", key.len()), format!("1 to {} bytes", self.limits.key), "use a shorter key"));
        }
        let old = self.values.get(key).map_or(0, |old| key.len() + old.len());
        let new = value.as_ref().map_or(0, |value| key.len() + value.len());
        if value.as_ref().is_some_and(|value| value.len() > self.limits.value) || self.size - old + new > self.limits.total {
            return Err(error(
                "storage.too-big",
                place,
                format!("the value has {} bytes, the store would have {}", new.saturating_sub(key.len()), self.size - old + new),
                format!("a value of {} bytes at most and {} bytes for the whole store", self.limits.value, self.limits.total),
                "keep less: remove keys that are not needed",
            ));
        }
        self.size = self.size - old + new;
        match value {
            Some(value) => self.values.insert(key.to_owned(), value),
            None => self.values.remove(key),
        };
        self.changed = true;
        Ok(())
    }

    /// Writes the file whole if something changed. Reads and writes the disk: a task, never the thread that
    /// draws (AR-4).
    pub fn save(&mut self) -> io::Result<bool> {
        if !self.changed {
            return Ok(false);
        }
        let document = serde_json::json!({
            "comment": "The data of a WebCyclone plugin (PL-13). Written by WebCyclone.",
            "project": self.root,
            "values": self.values,
        });
        let bytes = serde_json::to_vec(&document).map_err(io::Error::other)?;
        let partial = self.file.with_extension(format!("json.{}", std::process::id()));
        webcyclone_core::write_whole(&self.file, &partial, &bytes)?;
        self.changed = false;
        Ok(true)
    }

    pub fn size(&self) -> usize {
        self.size
    }
}
