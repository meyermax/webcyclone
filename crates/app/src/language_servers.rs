//! The language servers that plugins describe (PL-11, docs/decisions/0077): for every contribution
//! `language-server` in the registry of a project the application registers a client of the built-in plugin
//! `lsp`, a built-in plugin of its own (`webcyclone_builtin_lsp::described`), and removes it when the
//! contribution goes: with the plugin that describes it, or with the project. The core does not know the plugin
//! `lsp` (AR-1): the application makes them. Without the plugin `lsp` in the build the servers do not run.

use std::{path::PathBuf, sync::Arc};

use webcyclone_core::{
    Registry, Runtime,
    api::{Host, errors::ApiError},
};

/// Where the folder of a plugin is, for a server whose program is in it (`program-place.plugin`): the host of
/// plugins knows it (step 4 of stage 4). `None` when the plugin has no folder, such as a built-in one.
pub type FolderOf = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// What is told to the user: a client that could not be made or registered (REL-1).
pub type Problems = Arc<dyn Fn(ApiError) + Send + Sync>;

/// Follows the registry of a project from now on, and makes the clients of the servers that are there already.
/// The task ends with the runtime of the project.
/// `owners` gets the id of each client and of the plugin that describes its server: the window Plugins shows the
/// client under that plugin (docs/decisions/0081).
pub fn follow(
    registry: &Registry,
    host: &Host,
    folder_of: FolderOf,
    problems: Problems,
    owners: Owners,
    runtime: &dyn Runtime,
) {
    #[cfg(feature = "builtin-lsp")]
    clients::follow(registry, host, folder_of, problems, owners, runtime);
    #[cfg(not(feature = "builtin-lsp"))]
    let _ = (registry, host, folder_of, problems, owners, runtime);
}

/// The client of a language server that a plugin describes, and that plugin.
pub type Owners = Arc<std::sync::Mutex<std::collections::BTreeMap<String, String>>>;

/// The plugins of the folders that the host of plugins has not given yet: none.
pub fn no_folders() -> FolderOf {
    Arc::new(|_| None)
}

/// The folders of the plugins of a project, from the host of plugins once it is there: the clients of the
/// servers are made before the host of the project starts (docs/decisions/0080).
#[derive(Clone, Default)]
pub struct LateFolders(Arc<std::sync::OnceLock<FolderOf>>);

impl LateFolders {
    /// Asks the folders given by [`LateFolders::set`]; none before.
    pub fn folder_of(&self) -> FolderOf {
        let folders = self.0.clone();
        Arc::new(move |id| folders.get().and_then(|folder_of| folder_of(id)))
    }

    pub fn set(&self, folder_of: FolderOf) {
        let _ = self.0.set(folder_of);
    }
}

#[cfg(feature = "builtin-lsp")]
mod clients {
    use std::{collections::BTreeMap, sync::Arc};

    use webcyclone_builtin_lsp::{Asked, Described, described, plugin_id};
    use webcyclone_core::{
        Change, ContributionId, ExtensionPoint, PluginId, Registry, Runtime, TrustLevel,
        api::{Host, errors::ApiError, language_servers::LanguageServer},
        clean_environment,
    };

    use super::{FolderOf, Owners, Problems};

    pub(super) fn follow(
        registry: &Registry,
        host: &Host,
        folder_of: FolderOf,
        problems: Problems,
        owners: Owners,
        runtime: &dyn Runtime,
    ) {
        // Before the look at what is there: nothing that comes after it is missed.
        let mut changes = registry.subscribe();
        let mut clients = Clients {
            registry: registry.clone(),
            host: host.clone(),
            folder_of,
            problems,
            owners,
            made: BTreeMap::new(),
        };
        for entry in registry.all::<LanguageServer>() {
            clients.add(entry.id);
        }
        // A person took back or narrowed what a plugin may do: its servers start again, and one whose program
        // it may not run any more does not (docs/decisions/0084).
        let narrowed = registry.subscribe_narrowed();
        let clients = Arc::new(std::sync::Mutex::new(clients));
        // Weakly: the clients hold the registry, which holds the channel.
        let restarting = Arc::downgrade(&clients);
        runtime.spawn(Box::pin(async move {
            while let Ok(plugin) = narrowed.recv().await {
                let Some(clients) = restarting.upgrade() else {
                    return;
                };
                let mut clients = clients.lock().unwrap_or_else(|poison| poison.into_inner());
                clients.restart_of(&plugin);
            }
        }));
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let mut clients = clients.lock().unwrap_or_else(|poison| poison.into_inner());
                match change {
                    Change::Added {
                        point: ExtensionPoint::LanguageServers,
                        id,
                        ..
                    } => clients.add(id),
                    Change::Removed {
                        point: ExtensionPoint::LanguageServers,
                        id,
                        ..
                    } => clients.remove(id),
                    _ => {}
                }
            }
        }));
    }

    struct Clients {
        registry: Registry,
        host: Host,
        folder_of: FolderOf,
        problems: Problems,
        owners: Owners,
        /// The plugin of the client of each contribution.
        made: BTreeMap<ContributionId, String>,
    }

    impl Clients {
        fn add(&mut self, id: ContributionId) {
            if self.made.contains_key(&id) {
                return; // seen at the start and as a change
            }
            // Gone meanwhile: its removal comes next and finds nothing.
            let Some(entry) = self.registry.get::<LanguageServer>(id) else {
                return;
            };
            let owner = entry.plugin.clone();
            let server = entry.value.clone();
            let is_third_party = self
                .registry
                .plugin(owner.as_str())
                .is_some_and(|info| info.trust == TrustLevel::ThirdParty);
            let plugin = plugin_id(&server.id);
            let title = self.registry.text(owner.as_str(), &server.title_key, "en");
            let folder = (self.folder_of)(owner.as_str());
            let registry = self.registry.clone();
            let permit_owner = owner.clone();
            let project = self.host.project.clone();
            let described_server = Described {
                plugin: plugin.clone(),
                title,
                server,
                folder: folder.map(|folder| folder.to_string_lossy().into_owned()),
                permit: Arc::new(move |asked| {
                    permitted(&registry, &permit_owner, project.is_trusted(), asked)
                }),
                // PL-12, PL-14: the server of a third-party plugin is a process of it: a clean environment, as
                // the core gives its other processes (docs/decisions/0073).
                environment: match is_third_party {
                    true => clean_environment(Vec::new(), &[]),
                    false => Vec::new(),
                },
            };
            // The services that know the client calls them, as every built-in plugin gets them.
            let host = self.registry.host_of(&self.host, &plugin);
            let made = match described(host, described_server) {
                Ok(client) => {
                    self.registry
                        .register_created(&plugin, move || client, TrustLevel::BuiltIn)
                }
                Err(error) => Err(error),
            };
            match made {
                Ok(_) => {
                    let mut owners = self
                        .owners
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    owners.insert(plugin.clone(), owner.to_string());
                    self.made.insert(id, plugin);
                }
                Err(error) => (self.problems)(error),
            }
        }

        /// The clients of the servers of `owner` are made again: the process of each ends, and the new client
        /// asks whether it may run its program before it starts it.
        fn restart_of(&mut self, owner: &PluginId) {
            let ids: Vec<ContributionId> = self
                .made
                .keys()
                .copied()
                .filter(|id| {
                    self.registry
                        .get::<LanguageServer>(*id)
                        .is_some_and(|entry| entry.plugin == *owner)
                })
                .collect();
            for id in ids {
                self.remove(id);
                self.add(id);
            }
        }

        fn remove(&mut self, id: ContributionId) {
            if let Some(plugin) = self.made.remove(&id) {
                // Its process ends with its contribution, its diagnostics and status with it.
                let _ = self.registry.unregister(&plugin);
                let mut owners = self
                    .owners
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner());
                owners.remove(&plugin);
            }
        }
    }

    /// Whether the plugin that describes a server may have its program run and its download fetched: the one
    /// place of the permissions `processes` and `network` of the plugin (`0070`, `0077`, `0078`) — what a person
    /// allowed it, as the registry keeps it; a built-in plugin may.
    fn permitted(
        registry: &Registry,
        owner: &PluginId,
        trusted: bool,
        asked: Asked<'_>,
    ) -> Result<(), ApiError> {
        let is_third_party = registry
            .plugin(owner.as_str())
            .is_some_and(|info| info.trust == TrustLevel::ThirdParty);
        match asked {
            // SEC-2: in a project that is not trusted a third-party plugin runs no program, its server neither
            // (docs/decisions/0084).
            Asked::Program(program) if is_third_party && !trusted => {
                let place = format!("plugin {owner}, program {program}");
                Err(webcyclone_core::untrusted_program(&place))
            }
            Asked::Program(program) => registry.may_run(owner.as_str(), program),
            Asked::Download(url) => registry.may_reach(owner.as_str(), url),
        }
    }
}
