//! The clone of the window Clone Repository (G50, docs/decisions/0199), in the program behind the windows: there may be no
//! project, and the plugin `git` is one of a project. What runs `git` is of the plugin
//! ([`webcyclone_builtin_git::clone`]); the core starts it as every process of a plugin, with its group and an environment
//! without the repository of somebody else.

use std::{path::Path, sync::Arc};

use rust_i18n::t;
use webcyclone_builtin_git::clone;
use webcyclone_core::{
    Calls, Paths, ProjectPaths, ProjectTrust, Registry, Runtime, SystemProcesses, TrustLevel,
};
use webcyclone_ui::projects::clone::{Running, Said, Say, Wanted};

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
            let ended = clone(threads, settings.as_deref(), &wanted, &say).await;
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

async fn clone(
    runtime: Arc<dyn Runtime>,
    settings: Option<&Path>,
    wanted: &Wanted,
    say: &Say,
) -> Result<(), String> {
    if is_taken(&wanted.directory) {
        let directory = wanted.directory.display();
        return Err(t!("clone.taken", directory = directory).into_owned());
    }
    let registry = Registry::new();
    let registered = registry.register(clone::plugin(), TrustLevel::BuiltIn);
    registered.map_err(|error| error.message)?;
    let trust = ProjectTrust::new(Calls::new(registry.clone(), runtime.clone()));
    let home = std::env::home_dir().unwrap_or_else(|| "/".into());
    let paths = ProjectPaths::new(&home).map_err(|error| error.message)?;
    let processes = SystemProcesses::new(registry.clone(), Arc::new(paths), trust, &*runtime);
    let git = settings.map(path_of_git).unwrap_or_default();
    let wanted = clone::Wanted {
        address: wanted.address.clone(),
        directory: wanted.directory.clone(),
        commits: wanted.commits,
    };
    let mut last = None;
    let mut progress = |now: webcyclone_builtin_git::progress::Progress| {
        let step = match now.percent {
            Some(percent) => format!("{}: {percent}%", now.phase),
            None => now.phase,
        };
        if last.as_ref() != Some(&step) {
            say(Said::Step(step.clone()));
            last = Some(step);
        }
    };
    let ran = clone::run(
        Arc::new(processes),
        git,
        Vec::new(),
        &wanted,
        &mut progress,
    );
    ran.await.map_err(|failure| {
        let why = registry.message("git", &failure.message(), &rust_i18n::locale());
        format!("{why}\n{}", failure.text.trim()).trim().to_owned()
    })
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
