//! The services that act for one plugin (docs/decisions/0073): what a plugin keeps is its own — the store of its
//! data, its secrets, its mark before leaving — and a run in the terminal gets the environment of its trust
//! level. These services know who calls them: the host of a plugin has them made for its id
//! ([`OwnServices::host_of`], reached through [`Registry::host_of`](crate::Registry::host_of)). A built-in
//! plugin gets it with its id when the application creates it; a third-party one from the host of plugins,
//! which puts its id in the same way (step 5 of stage 4). The other services name what they act on in the
//! call — a contribution, a number — and the registry puts the check of who calls in front of them
//! (`callers`, docs/decisions/0078); a run of a search is checked here, where the searches are known.

use std::sync::Arc;

use crate::{
    api::{
        BoxFuture, Host,
        errors::ApiError,
        leaving::Leaving,
        secrets::Secrets,
        storage::{Storage, Store},
        texts::Message,
    },
    error::ErrorCode,
    leaving::LeavingMarks,
    runtime::Runtime,
    search::SearchResults,
    secrets::SecretService,
    storage::StorageService,
    terminals::TerminalService,
};

/// The services of one project that act for one plugin.
#[derive(Clone)]
pub struct OwnServices {
    pub storage: StorageService,
    pub secrets: SecretService,
    pub leaving: LeavingMarks,
    pub terminals: TerminalService,
    /// The searches: a plugin adds results to the runs of its own sources (docs/decisions/0078).
    pub search: SearchResults,
    /// Where the calls wait for their limits.
    pub runtime: Arc<dyn Runtime>,
}

impl OwnServices {
    /// The host of `plugin`: the services of `host`, and these, made for `plugin`. Starts to read the stores
    /// of its data.
    pub fn host_of(&self, host: &Host, plugin: &str) -> Host {
        self.host_of_placed(host, plugin, false)
    }

    /// The same for the plugin of this project when `of_project`: its data and secrets belong to the plugin of
    /// this project, apart from a plugin of another project with the same id (docs/decisions/0084).
    pub fn host_of_placed(&self, host: &Host, plugin: &str, of_project: bool) -> Host {
        let project = self.storage.project();
        project.find_real_root();
        let root = project.real_root().unwrap_or(project.root()).to_owned();
        let place = of_project.then_some(root.as_path());
        Host {
            storage: Arc::new(self.storage.of_placed(plugin, of_project)),
            secrets: Arc::new(self.secrets.of_placed(plugin, place, self.runtime.clone())),
            leaving: Arc::new(self.leaving.of(plugin)),
            terminals: Arc::new(self.terminals.of(plugin)),
            search: Arc::new(self.search.of(plugin)),
            ..host.clone()
        }
    }

    /// The plugin is removed: its mark ends, its data is written now.
    pub fn forget(&self, plugin: &str) {
        self.leaving.forget(plugin);
        self.storage.stores().write_soon(plugin);
    }
}

/// What the host of the project has in place of the services of one plugin: they know nobody that calls. A
/// plugin gets the real ones from [`Registry::host_of`](crate::Registry::host_of); a call here says so.
pub struct NoCaller;

impl NoCaller {
    fn error<T>(service: &str) -> Result<T, ApiError> {
        Err(ErrorCode::HostNotConnected.error(
            format!("service {service}"),
            "the service belongs to one plugin, and this host is of no plugin",
            "the host of the plugin",
            "create the plugin with the host that `Registry::host_of` gives for its id",
        ))
    }
}

impl Storage for NoCaller {
    fn get(&self, _store: Store, _key: String) -> Result<Option<String>, ApiError> {
        Self::error("storage")
    }

    fn keys(&self, _store: Store, _prefix: String) -> Result<Vec<String>, ApiError> {
        Self::error("storage")
    }

    fn set(&self, _store: Store, _key: String, _value: Option<String>) -> Result<(), ApiError> {
        Self::error("storage")
    }

    fn flush(&self, _store: Store) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("storage") })
    }
}

impl Secrets for NoCaller {
    fn get(&self, _name: String) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        Box::pin(async { Self::error("secrets") })
    }

    fn set(&self, _name: String, _value: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("secrets") })
    }

    fn delete(&self, _name: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("secrets") })
    }
}

impl Leaving for NoCaller {
    fn mark(&self, _doing: Option<Message>) -> Result<(), ApiError> {
        Self::error("leaving")
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{
        api::{storage::Store, texts::Message},
        call::Calls,
        point::TrustLevel,
        project_paths::ProjectPaths,
        storage::DataStores,
        testing::{TestHost, ThreadRuntime, plugin, wait},
        trust::ProjectTrust,
    };

    /// PL-13, docs/decisions/0073: a plugin gets services of its own through the registry, the one place for a
    /// built-in plugin and for the host of third-party ones; its removal ends its mark and writes its data.
    #[test]
    fn pl13_a_plugin_gets_its_own_services_from_the_registry() {
        let dir = tempfile::tempdir().unwrap();
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let test = TestHost::new(runtime.clone());
        let registry = test.registry.clone();
        let paths = Arc::new(ProjectPaths::new(dir.path()).unwrap());
        let stores = DataStores::with_delay(
            Some(dir.path().join("data")),
            Arc::new(|_| {}),
            runtime.clone(),
            Duration::from_secs(3600),
        );
        let trust = ProjectTrust::new(Calls::new(registry.clone(), runtime.clone()));
        let own = Arc::new(OwnServices {
            storage: StorageService::new(stores, paths.clone()),
            secrets: SecretService::of_the_system(),
            leaving: LeavingMarks::new(registry.clone()),
            terminals: TerminalService::new(
                Calls::new(registry.clone(), runtime.clone()),
                trust,
                paths.clone(),
                &*runtime,
            ),
            search: test.services.search.clone(),
            runtime,
        });
        let host = test.host();
        assert!(
            Arc::ptr_eq(&registry.host_of(&host, "a").storage, &host.storage),
            "nothing given yet"
        );
        registry.set_own_services(&own);

        let mut speaking = plugin("a", Vec::new());
        speaking.manifest.strings[0]
            .toml
            .push_str("\nbusy = \"Busy\"");
        registry.register(speaking, TrustLevel::BuiltIn).unwrap();
        registry
            .register(plugin("acme.b", Vec::new()), TrustLevel::ThirdParty)
            .unwrap();
        let a = registry.host_of(&host, "a");
        let b = registry.host_of(&host, "acme.b");
        wait(a.storage.flush(Store::Global)).unwrap();
        wait(b.storage.flush(Store::Global)).unwrap();
        a.storage
            .set(Store::Global, "k".into(), Some("of a".into()))
            .unwrap();
        assert_eq!(
            b.storage.get(Store::Global, "k".into()).unwrap(),
            None,
            "of its own"
        );
        assert_eq!(
            a.storage.get(Store::Global, "k".into()).unwrap().as_deref(),
            Some("of a")
        );
        a.leaving.mark(Some(Message::new("busy"))).unwrap();
        assert_eq!(own.leaving.shown("en").len(), 1);

        registry.unregister("a").unwrap();
        assert!(own.leaving.is_empty(), "the mark ends with the plugin");
        let file = dir.path().join("data/a/global.toml");
        crate::testing::eventually(|| {
            std::fs::read_to_string(&file).is_ok_and(|text| text.contains("of a"))
        });
    }
}
