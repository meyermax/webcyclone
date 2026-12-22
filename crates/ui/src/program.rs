//! What the program adds to the projects of its windows (docs/decisions/0165): the third-party plugins and the control
//! API live in `webcyclone-app`, the window does not know them (AR-1, AR-3). The window keeps the program
//! ([`State::program`](crate::State::program)) and calls it at the moments only the window knows: a project is put
//! together, it is in the window, it closes, the program quits.

use std::{any::Any, path::Path, sync::Arc};

use webcyclone_core::{
    CoreServices, Fetch, Operations, Paths, ProjectTrust, Registry, Runtime, SettingsStore,
    TrustedProjects,
    api::{BoxFuture, Host, errors::ApiError, plugins::Plugins},
};

use crate::{messages::Messages, project::Project, window::State};

/// The program behind the windows.
pub trait Program: Any + Send + Sync {
    /// A project is being put together: what the program adds to it. Called before the host of its plugins is made.
    fn join(self: Arc<Self>, parts: &Parts<'_>) -> Box<dyn Joining>;

    /// What the program does that a person waits for: the indicator of a window shows its project's and the program's
    /// (UI-10).
    fn operations(&self) -> Operations;

    /// The window has another project, or none any more.
    fn projects_changed(&self, s: &mut State);

    /// The projects a person trusts, as this process knows them (docs/decisions/0108).
    fn trusted(&self) -> TrustedProjects;

    /// The program quits: what it runs begins to end now; the future completes when it is over.
    fn quit(&self, s: &mut State) -> BoxFuture<'static, ()>;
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
}
