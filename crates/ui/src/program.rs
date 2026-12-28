//! What the program adds to the projects of its windows (docs/decisions/0165): the third-party plugins and the control
//! API live in `webcyclone-app`, the window does not know them (AR-1, AR-3). The window keeps the program
//! ([`State::program`](crate::State::program)) and calls it at the moments only the window knows: a project is put
//! together, it is in the window, it closes, the program quits.

use std::{
    any::Any,
    path::{Path, PathBuf},
    sync::Arc,
};

use webcyclone_core::{
    CoreServices, Fetch, Operations, Paths, ProjectTrust, Registry, Runtime, SettingsStore,
    TrustedProjects,
    api::{BoxFuture, Host, Plugin, commands::Argument, errors::ApiError, plugins::Plugins},
};

use crate::{
    editor::grammars::Grammars,
    jobs::MainThread,
    messages::Messages,
    project::Project,
    projects::clone::{Running, Say, SayOwn, Wanted},
    settings_window::tested,
    window::State,
};

/// Makes the program behind the windows; `main` runs the jobs of the whole program, whatever windows there are.
pub type Starting = Box<dyn FnOnce(MainThread) -> Arc<dyn Program>>;

/// The program behind the windows, one for all of them.
pub trait Program: Any + Send + Sync {
    /// A project is being put together: what the program adds to it. Called before the host of its plugins is made.
    fn join(self: Arc<Self>, parts: &Parts<'_>) -> Box<dyn Joining>;

    /// What the program does that a person waits for: the indicator of a window shows its project's and the program's
    /// (UI-10).
    fn operations(&self) -> Operations;

    /// The open projects of the process, in the order they were opened: one opened, closed, was put together or came to
    /// the front.
    fn projects_changed(self: Arc<Self>, open: Vec<Open>);

    /// Does a command of the plugin `app` that the windows do not know, in the window of the project; `None`: it is not
    /// one of the program either.
    fn run(
        self: Arc<Self>,
        s: &mut State,
        command: &str,
        args: &[Argument],
        tx: &mut rune::Tx,
    ) -> Option<Result<(), ApiError>>;

    /// Clones a repository for the window Clone Repository (G50) aside; `None`: this build has no git.
    fn clone_repository(&self, wanted: Wanted, say: Say) -> Option<Running> {
        let _ = (wanted, say);
        None
    }

    /// Asks the servers that the person logged in to for the repositories they have there (G50), aside; `None`: nobody is
    /// asked.
    fn own_repositories(&self, say: SayOwn) -> Option<Running> {
        let _ = say;
        None
    }

    /// Starts the program of a setting to see what it is, for the button Test beside its field (G56). `false`: this build
    /// does not know the program.
    fn test_program(&self, setting: &str, path: String, say: tested::Say) -> bool {
        let _ = (setting, path, say);
        false
    }

    /// The projects a person trusts, as this process knows them (docs/decisions/0108).
    fn trusted(&self) -> TrustedProjects;

    /// The program quits: what it runs begins to end now; the future completes when it is over. Every window calls it:
    /// the first call ends everything of the program.
    fn quit(&self) -> BoxFuture<'static, ()>;
}

/// An open project, as the program knows it.
#[derive(Clone)]
pub struct Open {
    /// The directory as it was opened, absolute.
    pub root: PathBuf,
    /// The main thread of its window.
    pub main: MainThread,
    /// The project; `None` while it waits for the person to look at it (REL-3).
    pub project: Option<Project>,
    /// Its window is the one nearest to the front.
    pub is_front: bool,
}

/// What of a project there is before the host of its plugins.
pub struct Parts<'a> {
    pub root: &'a Path,
    pub registry: &'a Registry,
    pub settings: &'a SettingsStore,
    pub runtime: &'a Arc<dyn Runtime>,
    pub trust: &'a ProjectTrust,
    pub services: &'a CoreServices,
    pub operations: &'a Operations,
    pub messages: &'a Messages,
    /// How the project downloads.
    pub fetch: &'a Arc<dyn Fetch>,
    /// The files of the person, when there is a directory for them.
    pub user: Option<&'a Paths>,
    pub watch_the_disk: bool,
}

/// What the program adds to a project, while the project is put together: in this order.
pub trait Joining {
    /// The service `plugins` of the host.
    fn plugins(&self) -> Arc<dyn Plugins>;

    /// The plugin `app` of the windows with what the program adds to it: there is one plugin of this id.
    fn application(&self, app: Plugin) -> Plugin;

    /// The host is made, no built-in plugin is registered yet.
    fn host_made(&mut self, registry: &Registry, host: &Host) -> Vec<ApiError>;

    /// Everything of the project is there.
    fn joined(self: Box<Self>, project: &Project) -> Arc<dyn Joined>;
}

/// What the program keeps for an open project ([`Project::program`](crate::Project::program)).
pub trait Joined: Any + Send + Sync {
    /// The first frame of the window with the project is drawn, or the window is not seen: the code of third-party
    /// plugins may run (PL-3).
    fn first_frame(&self);

    /// The window has the focus, the screen draws the window: called when either changes.
    fn on_the_screen(&self, active: bool, shown: bool);

    /// The editor wrote a file for the person. Waits for nothing.
    fn saved(&self, path: &Path);

    /// The project closes: called before its tasks end.
    fn close(&self);

    /// The grammars of the languages of its plugins (PL-11, docs/decisions/0215); `None`: this program runs none.
    fn grammars(&self) -> Option<Arc<dyn Grammars>> {
        None
    }
}
