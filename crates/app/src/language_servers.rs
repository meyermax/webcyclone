//! The language servers that plugins describe (PL-11, docs/decisions/0077): for every contribution
//! `language-server` in the registry of a project the application registers a client of the built-in plugin
//! `lsp`, a built-in plugin of its own (`webcyclone_builtin_lsp::described`), and removes it when the
//! contribution goes: with the plugin that describes it, or with the project. The core does not know the plugin
//! `lsp` (AR-1): the application makes them. Without the plugin `lsp` in the build the servers do not run.

use std::{path::PathBuf, sync::Arc};

use webcyclone_core::{
    ProjectTrust, Registry, Runtime, SettingsStore,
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
pub fn follow(of: &Of<'_>, folder_of: FolderOf, problems: Problems, owners: Owners) {
    #[cfg(feature = "builtin-lsp")]
    clients::follow(of, folder_of, problems, owners);
    #[cfg(not(feature = "builtin-lsp"))]
    let _ = (
        (of.registry, of.host, of.trust, of.settings, of.runtime),
        (folder_of, problems, owners),
    );
}

/// The project whose servers are followed.
pub struct Of<'a> {
    pub registry: &'a Registry,
    pub host: &'a Host,
    pub trust: &'a ProjectTrust,
    /// Who answers for TypeScript is a setting of the person (`webcyclone_ui::editor::kinds::servers`).
    pub settings: &'a SettingsStore,
    pub runtime: &'a dyn Runtime,
}

/// The client of a language server that a plugin describes, and that plugin.
pub type Owners = Arc<std::sync::Mutex<std::collections::BTreeMap<String, String>>>;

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
    use std::{
        collections::BTreeMap,
        sync::{
            Arc, Mutex, MutexGuard, PoisonError, Weak,
            atomic::{AtomicBool, Ordering},
        },
    };

    use webcyclone_builtin_lsp::{
        ANSWERING, Asked, BESIDE, Described, INSTEAD, described, plugin_id,
    };
    use webcyclone_core::{
        Change, ContributionId, Entry, ExtensionPoint, PluginId, Registry, SettingsLayer,
        SettingsStore, TrustLevel,
        api::{
            Host,
            commands::{Argument, Command},
            errors::ApiError,
            language_servers::{LanguageServer, ServerProgram},
            values::Value,
        },
        clean_environment,
    };
    use webcyclone_ui::editor::kinds::servers;

    use super::{FolderOf, Of, Owners, Problems};

    pub(super) fn follow(of: &Of<'_>, folder_of: FolderOf, problems: Problems, owners: Owners) {
        let Of {
            registry,
            host,
            trust,
            settings,
            runtime,
        } = *of;
        // Before the look at what is there: nothing that comes after it is missed.
        let mut changes = registry.subscribe();
        let mut clients = Clients {
            registry: registry.clone(),
            host: host.clone(),
            folder_of,
            problems,
            owners,
            settings: settings.clone(),
            made: BTreeMap::new(),
            told: None,
        };
        for entry in registry.all::<LanguageServer>() {
            clients.add(entry.id);
        }
        clients.settle();
        // A person took back or narrowed what a plugin may do: its servers start again, and one whose program
        // it may not run any more does not (docs/decisions/0084).
        let narrowed = registry.subscribe_narrowed();
        // One that was refused for want of a right starts once the person gives it.
        let widened = registry.subscribe_widened();
        let mut trusted = trust.subscribe();
        let mut chosen = settings.subscribe();
        let clients = Arc::new(Mutex::new(clients));
        // Weakly: the clients hold the registry, which holds the channel.
        let restarting: Weak<Mutex<Clients>> = Arc::downgrade(&clients);
        let (starting, untrusting) = (restarting.clone(), restarting.clone());
        let choosing = restarting.clone();
        // The person chose who answers for TypeScript.
        runtime.spawn(Box::pin(async move {
            while let Some(change) = chosen.next().await {
                if change.key != servers::SETTING {
                    continue;
                }
                let Some(clients) = choosing.upgrade() else {
                    return;
                };
                lock(&clients).settle();
            }
        }));
        runtime.spawn(Box::pin(async move {
            while let Ok(plugin) = narrowed.recv().await {
                let Some(clients) = restarting.upgrade() else {
                    return;
                };
                let mut clients = lock(&clients);
                clients.restart_those(|client| client.owner == plugin);
                clients.settle();
            }
        }));
        runtime.spawn(Box::pin(async move {
            while let Ok(plugin) = widened.recv().await {
                let Some(clients) = starting.upgrade() else {
                    return;
                };
                let mut clients = lock(&clients);
                clients.restart_those(|client| client.owner == plugin && client.was_refused());
                clients.settle();
            }
        }));
        // SEC-2: a project that is trusted no more runs no program of a third-party plugin, also none that runs already.
        // When the trust comes the clients themselves look again.
        runtime.spawn(Box::pin(async move {
            while trusted.next().await.is_some() {
                let Some(clients) = untrusting.upgrade() else {
                    return;
                };
                let mut clients = lock(&clients);
                if !clients.host.project.is_trusted() {
                    clients.restart_those(|client| client.is_third_party);
                }
                clients.settle();
            }
        }));
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let mut clients = lock(&clients);
                match change {
                    // The built-in client is here, for the first time or again: it knows of no choice.
                    Change::Added {
                        point: ExtensionPoint::Commands,
                        id,
                        ..
                    } if clients.is_the_answering(id) => clients.told = None,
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
                    _ => continue,
                }
                clients.settle();
            }
        }));
    }

    fn lock(clients: &Mutex<Clients>) -> MutexGuard<'_, Clients> {
        clients.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The client of a described server.
    struct Client {
        plugin: String,
        /// The plugin that describes the server.
        owner: PluginId,
        is_third_party: bool,
        /// The last program it asked for may not run.
        refused: Arc<AtomicBool>,
        /// The languages of the server that somebody else answers for.
        left_out: Vec<String>,
    }

    /// Who answers for TypeScript and JavaScript.
    #[derive(Clone, Debug, PartialEq, Eq)]
    enum Choice {
        /// The TypeScript of the project, then the servers of the plugins.
        All,
        /// The TypeScript of the project alone.
        Program,
        /// A server of a plugin alone, by its id.
        Server(String),
    }

    impl Choice {
        /// The languages of a server that are not its to answer for.
        fn left_out_of(&self, server: &LanguageServer) -> Vec<String> {
            let is_left_out = match self {
                Self::All => false,
                Self::Program => true,
                Self::Server(id) => *id != server.id,
            };
            let languages = server.languages.iter().filter(|_| is_left_out);
            let shared = languages.filter(|one| servers::LANGUAGES.contains(&one.as_str()));
            shared.cloned().collect()
        }
    }

    impl Client {
        fn was_refused(&self) -> bool {
            self.refused.load(Ordering::SeqCst)
        }
    }

    struct Clients {
        registry: Registry,
        host: Host,
        folder_of: FolderOf,
        problems: Problems,
        owners: Owners,
        settings: SettingsStore,
        /// The client of each contribution.
        made: BTreeMap<ContributionId, Client>,
        /// What the built-in client of TypeScript was told of the choice: the name of the server that answers instead of it,
        /// and whether there is such a server at all.
        told: Option<(String, bool)>,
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
            let (folder_of, of) = (self.folder_of.clone(), owner.clone());
            let registry = self.registry.clone();
            let permit_owner = owner.clone();
            let project = self.host.project.clone();
            let left_out = self.choice().left_out_of(&server);
            let refused = Arc::new(AtomicBool::new(false));
            let is_refused = refused.clone();
            let described_server = Described {
                plugin: plugin.clone(),
                title,
                server,
                folder: Arc::new(move || {
                    let folder = folder_of(of.as_str())?;
                    Some(folder.to_string_lossy().into_owned())
                }),
                permit: Arc::new(move |asked| {
                    let answer = permitted(&registry, &permit_owner, project.is_trusted(), asked);
                    is_refused.store(answer.is_err(), Ordering::SeqCst);
                    answer
                }),
                owner: owner.to_string(),
                left_out: left_out.clone(),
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
                    let client = Client {
                        plugin,
                        owner,
                        is_third_party,
                        refused,
                        left_out,
                    };
                    self.made.insert(id, client);
                }
                Err(error) => (self.problems)(error),
            }
        }

        /// The choice of the person as it holds now: a server that is not here, or may not run, answers for nobody.
        fn choice(&self) -> Choice {
            let chosen = self
                .settings
                .value_in(SettingsLayer::User, servers::SETTING);
            let Some(Value::Text(chosen)) = chosen else {
                return Choice::All;
            };
            if chosen == servers::PROGRAM {
                return Choice::Program;
            }
            let entry = self.registry.find::<LanguageServer>(&chosen);
            let answers = entry.is_some_and(|entry| {
                servers::is_for_typescript(&entry.value) && self.may_start(&entry)
            });
            match answers {
                true => Choice::Server(chosen),
                false => Choice::All,
            }
        }

        fn may_start(&self, entry: &Entry<LanguageServer>) -> bool {
            let program = match &entry.value.program {
                ServerProgram::Command(command) => &command.program,
                ServerProgram::Download(download) => {
                    download.runner.as_ref().unwrap_or(&download.file)
                }
            };
            let is_trusted = self.host.project.is_trusted();
            let asked = Asked::Program(program);
            permitted(&self.registry, &entry.plugin, is_trusted, asked).is_ok()
        }

        fn is_the_answering(&self, id: ContributionId) -> bool {
            let command = self.registry.get::<Command>(id);
            command.is_some_and(|command| command.value.id == ANSWERING)
        }

        /// Everybody does what the person chose: the servers of the plugins are asked or left out, and the built-in client of
        /// TypeScript hears whether another one answers instead of it. After everything that may change it.
        fn settle(&mut self) {
            let choice = self.choice();
            let otherwise = self.made.iter().filter(|(id, client)| {
                let entry = self.registry.get::<LanguageServer>(**id);
                entry.is_some_and(|entry| choice.left_out_of(&entry.value) != client.left_out)
            });
            let otherwise: Vec<ContributionId> = otherwise.map(|(id, _)| *id).collect();
            for id in otherwise {
                self.remove(id);
                self.add(id);
            }
            let all = self.registry.all::<LanguageServer>();
            let beside = all
                .iter()
                .any(|entry| servers::is_for_typescript(&entry.value));
            let instead = all
                .iter()
                .find(|entry| choice == Choice::Server(entry.value.id.clone()));
            let instead = instead.map_or_else(String::new, |entry| {
                let key = &entry.value.title_key;
                self.registry.text(entry.plugin.as_str(), key, "en")
            });
            let news = (instead, beside);
            let is_old = match &self.told {
                Some(told) => *told == news,
                // It answers alone from the start.
                None => news == (String::new(), false),
            };
            // The built-in client comes after the first look at the registry: it hears of the choice then.
            if is_old || self.registry.find::<Command>(ANSWERING).is_none() {
                return;
            }
            let arguments = vec![
                Argument::new(INSTEAD, news.0.clone()),
                Argument::new(BESIDE, news.1),
            ];
            match self.host.commands.execute(ANSWERING.into(), arguments) {
                Ok(()) => self.told = Some(news),
                Err(error) => (self.problems)(error),
            }
        }

        /// These clients are made again: the process of each ends, and the new client asks whether it may run its program
        /// before it starts it.
        fn restart_those(&mut self, is_one: impl Fn(&Client) -> bool) {
            let made = self.made.iter().filter(|(_, client)| is_one(client));
            let ids: Vec<ContributionId> = made.map(|(id, _)| *id).collect();
            for id in ids {
                self.remove(id);
                self.add(id);
            }
        }

        fn remove(&mut self, id: ContributionId) {
            if let Some(client) = self.made.remove(&id) {
                // Its process ends with its contribution, its diagnostics and status with it.
                let _ = self.registry.unregister(&client.plugin);
                let mut owners = self
                    .owners
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner());
                owners.remove(&client.plugin);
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
