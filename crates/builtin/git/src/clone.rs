//! A clone of a repository where no project is open (G50, UI-03, GT-170, docs/decisions/0199): the window Clone Repository
//! of the program gives the address and the directory, this runs `git clone` as every other run of the plugin — with no
//! question in a terminal, with its progress, ended with its group when nobody waits for it.
//!
//! Submodules come with it. A clone of the last commits has every branch, so that it goes on as a whole one does once the
//! rest of the history is there (`git.unshallow`).

use std::{path::PathBuf, sync::Arc};

use webcyclone_plugin_api::{
    Plugin, VERSION,
    manifest::{Manifest, StringResource},
    processes::{Process, Processes},
};

use crate::{
    console::mask_addresses,
    failure::Failure,
    progress::Progress,
    run::{Access, GitRun, PROCESS, Queue, Target},
};

/// What the person asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub address: String,
    /// The directory that is made, absolute.
    pub directory: PathBuf,
    /// Only the last commits of every branch.
    pub commits: Option<u32>,
}

/// The plugin that owns the processes of a clone, with the texts of its refusals: the core starts nothing that belongs to no
/// plugin, and there is no project whose plugin `git` could.
pub fn plugin() -> Plugin {
    let strings = StringResource {
        locale: "en".into(),
        toml: include_str!("../locales/en.toml").into(),
    };
    // Git, and what asks the servers for the repositories of the person.
    let processes = [PROCESS, crate::review::http::PROCESS];
    let processes = processes.map(|id| Process { id: id.into() }.into());
    Plugin {
        manifest: Manifest {
            id: "git".into(),
            name_key: "plugin.name".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: processes.into(),
            strings: vec![strings],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Default::default(),
    }
}

/// `git clone` with the program of `path`, the setting `git.path`; `environment` is added to the one of every run, for the
/// tests.
pub async fn run(
    processes: Arc<dyn Processes>,
    path: String,
    environment: Vec<(String, String)>,
    wanted: &Wanted,
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<(), Failure> {
    // The person asked for it and nothing of the repository runs: its hooks do not come with a clone.
    let queue = Queue::new(processes, Box::new(|| true), Box::new(move || path.clone()));
    queue.set_environment(environment);
    let target = Target {
        // Not in a repository, whose configuration git would read too.
        directory: std::env::home_dir().unwrap_or_else(|| "/".into()),
        repository: wanted.directory.clone(),
        filters: Vec::new(),
        differs: Vec::new(),
        unnamed_programs: false,
    };
    let run = GitRun::new(Access::Network, arguments(wanted));
    let ran = queue.run_with_progress(&target, run, progress).await;
    // The words of git have the address, and it may have the password of the person.
    ran.map(|_| ()).map_err(|failure| Failure {
        text: mask_addresses(&failure.text),
        ..failure
    })
}

fn arguments(wanted: &Wanted) -> Vec<String> {
    let mut arguments = vec![
        "clone".to_owned(),
        "--progress".into(),
        "--recurse-submodules".into(),
    ];
    if let Some(commits) = wanted.commits {
        arguments.push(format!("--depth={commits}"));
        arguments.push("--no-single-branch".into());
    }
    // An address is never an option.
    arguments.push("--".into());
    arguments.push(wanted.address.clone());
    arguments.push(wanted.directory.to_string_lossy().into_owned());
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-170: the last commits are of every branch; the address stands behind the end of the options.
    #[test]
    fn g50_gt170_the_line_of_a_clone() {
        let mut wanted = Wanted {
            address: "--upload-pack=x".into(),
            directory: "/work/a".into(),
            commits: None,
        };
        let whole = ["clone", "--progress", "--recurse-submodules"];
        let ends = ["--", "--upload-pack=x", "/work/a"];
        assert_eq!(arguments(&wanted), [whole, ends].concat());
        wanted.commits = Some(3);
        let short = ["--depth=3", "--no-single-branch"];
        assert_eq!(arguments(&wanted), [&whole[..], &short, &ends].concat());
    }
}
