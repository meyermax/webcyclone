//! The services the test host of the core does not connect (`NotConnected`): the store of a plugin, its secrets and
//! the clipboard, in memory. Never the keychain or the clipboard of the system.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use webcyclone_plugin_api::{
    BoxFuture,
    clipboard::Clipboard,
    errors::ApiError,
    secrets::Secrets,
    storage::{Storage, Store},
};

#[derive(Clone, Default)]
pub struct MemoryStorage(Arc<Mutex<BTreeMap<(bool, String), String>>>);

impl MemoryStorage {
    /// A value of the global store.
    pub fn get_value(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(&(true, key.to_owned())).cloned()
    }
}

impl Storage for MemoryStorage {
    fn get(&self, store: Store, key: String) -> Result<Option<String>, ApiError> {
        Ok(self.0.lock().unwrap().get(&(store == Store::Global, key)).cloned())
    }

    fn keys(&self, store: Store, prefix: String) -> Result<Vec<String>, ApiError> {
        let values = self.0.lock().unwrap();
        let keys = values.keys().filter(|(global, key)| *global == (store == Store::Global) && key.starts_with(&prefix));
        Ok(keys.map(|(_, key)| key.clone()).collect())
    }

    fn set(&self, store: Store, key: String, value: Option<String>) -> Result<(), ApiError> {
        let mut values = self.0.lock().unwrap();
        match value {
            Some(value) => values.insert((store == Store::Global, key), value),
            None => values.remove(&(store == Store::Global, key)),
        };
        Ok(())
    }

    fn flush(&self, _store: Store) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Default)]
pub struct MemorySecrets(pub Arc<Mutex<BTreeMap<String, String>>>);

impl Secrets for MemorySecrets {
    fn get(&self, name: String) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        let value = self.0.lock().unwrap().get(&name).cloned();
        Box::pin(async move { Ok(value) })
    }

    fn set(&self, name: String, value: String) -> BoxFuture<'_, Result<(), ApiError>> {
        self.0.lock().unwrap().insert(name, value);
        Box::pin(async { Ok(()) })
    }

    fn delete(&self, name: String) -> BoxFuture<'_, Result<(), ApiError>> {
        self.0.lock().unwrap().remove(&name);
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Default)]
pub struct MemoryClipboard(pub Arc<Mutex<Option<String>>>);

impl Clipboard for MemoryClipboard {
    fn read_text(&self) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        let text = self.0.lock().unwrap().clone();
        Box::pin(async move { Ok(text) })
    }

    fn write_text(&self, text: String) -> BoxFuture<'_, Result<(), ApiError>> {
        *self.0.lock().unwrap() = Some(text);
        Box::pin(async { Ok(()) })
    }
}
