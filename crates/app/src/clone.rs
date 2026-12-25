//! Git without the plugin of a project (docs/decisions/0199): the clone of the window Clone Repository (G50) and the test of
//! the path to git (G56). They are of the program behind the windows: there may be no
//! project, and the plugin `git` is one of a project. What runs `git` is of the plugin
//! ([`webcyclone_builtin_git::clone`]); the core starts it as every process of a plugin, with its group and an environment
//! without the repository of somebody else.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rust_i18n::t;
use webcyclone_builtin_git::{
    clone,
    failure::Failure,
    program,
    progress::Progress,
    review::{self, accounts::Accounts, own::OfAccount},
};
use webcyclone_core::{
    Calls, DataStores, Paths, ProjectPaths, ProjectTrust, Registry, Runtime, SecretService,
    StorageService, SystemProcesses, TrustLevel,
    api::storage::{Storage as _, Store},
};
use webcyclone_ui::{
    projects::clone::{OfServer, Own, Running, Said, Say, SayOwn, Wanted},
    settings_window::tested,
};

/// Runs the clone aside, says how far it is and how it ended. Nothing of it goes on once the answer is dropped.
pub(crate) fn start(
    runtime: &Arc<dyn Runtime>,
    user: Option<&Paths>,
    wanted: Wanted,
    say: Say,
) -> Running {
    let (running, dropped) = Running::new();
    let settings = user.map(Paths::settings);
    let (threads, spawner) = (runtime.clone(), runtime.clone());
    spawner.spawn(Box::pin(async move {
        let cloning = async {
            let ended = run(threads, settings.as_deref(), &wanted, &say).await;
            say(Said::Ended(ended));
        };
        // Nothing is ever sent: the channel closes when the window does not wait any more, and the drop of the clone
        // ends git with its group; git removes the directory that it began.
        let stopped = async {
            let _ = dropped.recv().await;
        };
        futures_lite::future::or(cloning, stopped).await;
    }));
    running
}

/// Asks the servers that the person logged in to for their repositories, aside; the last word is that there are no more.
/// `None`: nobody could have logged in, without a directory for the files of the person or without a keychain.
pub(crate) fn own(
    runtime: &Arc<dyn Runtime>,
    user: Option<&Paths>,
    secrets: Option<&SecretService>,
    say: SayOwn,
) -> Option<Running> {
    let (data, secrets) = (user?.plugin_data(), secrets?.clone());
    let (running, dropped) = Running::new();
    let threads = runtime.clone();
    runtime.spawn(Box::pin(async move {
        let asking = async {
            // Why there is nothing to ask with is said by the clone itself.
            if let Ok((registry, accounts)) = accounts_of(&threads, data, &secrets).await {
                let heard = |found: OfAccount| say(Some(in_words(&registry, found)));
                review::own::all(&accounts, heard).await;
            }
            say(None);
        };
        let stopped = async {
            let _ = dropped.recv().await;
        };
        futures_lite::future::or(asking, stopped).await;
    }));
    Some(running)
}

/// The accounts that the plugin `git` keeps for every project. They are only read here.
async fn accounts_of(
    runtime: &Arc<dyn Runtime>,
    data: PathBuf,
    secrets: &SecretService,
) -> Result<(Registry, Accounts), String> {
    let (registry, processes) = processes_of(runtime)?;
    let home = ProjectPaths::new(&home()).map_err(|error| error.message)?;
    let stores = DataStores::new(Some(data), Arc::new(|_| {}), runtime.clone());
    let storage = StorageService::new(stores, Arc::new(home)).of("git");
    // It answers from memory, once the disk was read.
    let read = storage.flush(Store::Global).await;
    read.map_err(|error| error.message)?;
    let secrets = secrets.of("git", runtime.clone());
    let accounts = Accounts::with(Arc::new(storage), Arc::new(secrets), processes);
    Ok((registry, accounts))
}

fn in_words(registry: &Registry, of: OfAccount) -> OfServer {
    let server = of.server.split_once("://");
    let server = server.map_or(of.server.as_str(), |(_, server)| server);
    let locale = rust_i18n::locale();
    let found = of.found.map(|all| {
        let all = all.into_iter().map(|own| Own {
            name: own.name,
            address: own.address,
            ssh: own.ssh,
        });
        all.collect()
    });
    OfServer {
        account: t!("clone.account", login = of.login, server = server).into_owned(),
        repositories: found.map_err(|why| registry.message("git", &why, &locale)),
    }
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| "/".into())
}

async fn run(
    runtime: Arc<dyn Runtime>,
    settings: Option<&Path>,
    wanted: &Wanted,
    say: &Say,
) -> Result<(), String> {
    if is_taken(&wanted.directory) {
        let directory = wanted.directory.display();
        return Err(t!("clone.taken", directory = directory).into_owned());
    }
    let (registry, processes) = processes_of(&runtime)?;
    let git = settings.map(path_of_git).unwrap_or_default();
    let wanted = clone::Wanted {
        address: wanted.address.clone(),
        directory: wanted.directory.clone(),
        commits: wanted.commits,
    };
    let mut last = None;
    let mut progress = |now: Progress| {
        let step = match now.percent {
            Some(percent) => format!("{}: {percent}%", now.phase),
            None => now.phase,
        };
        if last.as_ref() != Some(&step) {
            say(Said::Step(step.clone()));
            last = Some(step);
        }
    };
    let ran = clone::run(processes, git, Vec::new(), &wanted, &mut progress);
    ran.await.map_err(|failure| words_of(&registry, &failure))
}

/// What starts git without the plugin of a project. It runs in the home of the person, which is there: the directory of a
/// clone is not yet. Nothing of a project runs, only the git that the person names, so there is nobody to trust first.
fn processes_of(runtime: &Arc<dyn Runtime>) -> Result<(Registry, Arc<SystemProcesses>), String> {
    let registry = Registry::new();
    let registered = registry.register(clone::plugin(), TrustLevel::BuiltIn);
    registered.map_err(|error| error.message)?;
    let trust = ProjectTrust::new(Calls::new(registry.clone(), runtime.clone()));
    trust.set(true);
    let paths = ProjectPaths::new(&home()).map_err(|error| error.message)?;
    let processes = SystemProcesses::new(registry.clone(), Arc::new(paths), trust, &**runtime);
    Ok((registry, Arc::new(processes)))
}

fn words_of(registry: &Registry, failure: &Failure) -> String {
    let why = registry.message("git", &failure.message(), &rust_i18n::locale());
    format!("{why}\n{}", failure.text.trim()).trim().to_owned()
}

/// Starts git as the setting `git.path` names it, for the settings window (G56): the version and the place, or why not.
pub(crate) fn test(runtime: &Arc<dyn Runtime>, path: String, say: tested::Say) {
    let threads = runtime.clone();
    runtime.spawn(Box::pin(async move {
        // The setting is one of the person, never of a project.
        let tested = match processes_of(&threads) {
            Ok((registry, processes)) => {
                let tested = program::test(processes, path).await;
                tested.map_err(|failure| words_of(&registry, &failure))
            }
            Err(why) => Err(why),
        };
        say(tested.map(|program| tested::Found {
            version: program.version.to_string(),
            path: program.path,
        }));
    }));
}

/// Whether something is there already: git takes an empty directory.
fn is_taken(directory: &Path) -> bool {
    match std::fs::read_dir(directory) {
        Ok(mut entries) => entries.next().is_some(),
        Err(_) => directory.symlink_metadata().is_ok(),
    }
}

/// The setting `git.path` of the person: the settings of a project come with it.
fn path_of_git(settings: &Path) -> String {
    let text = std::fs::read_to_string(settings).unwrap_or_default();
    let table = text.parse::<toml::Table>().unwrap_or_default();
    let path = table.get("git").and_then(|git| git.get("path"));
    let path = path.and_then(toml::Value::as_str);
    path.unwrap_or_default().to_owned()
}
