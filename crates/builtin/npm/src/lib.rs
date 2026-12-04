//! Built-in plugin: the scripts of `package.json` (RUN-2).
//!
//! Of our crates it depends only on `webcyclone-plugin-api` (AR-3), and it has no views: the window of
//! scripts is the declarative tree that a third-party plugin of stage 4 gets (AR-5), with buttons in its
//! title that the core draws. Why it is made this way: `docs/decisions/0060`.
//!
//! - The packages: every `package.json` of the project, found in the background through the services of the
//!   core and kept up to date by the events of the project ([`scan`]).
//! - A script runs in a tab of the terminal named after it, through the service `terminals` of the core, with
//!   the package manager of the nearest lock file ([`manager`]), in the directory of its package. In a
//!   project that is not trusted nothing runs (SEC-2): a notification says why and offers to trust it.
//! - Search Everywhere finds the scripts by their names and the names of their packages ([`search`]).

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

use std::sync::Arc;

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    listeners::ProjectListener,
    manifest::{Contribution, Manifest, StringResource},
    notifications::{Notification, NotificationAction},
    processes::ProcessCommand,
    project::ProjectEvent,
    project_handler::ProjectHandler,
    search::{SearchKind, SearchQuery, SearchSource},
    search_handler::SearchHandler,
    texts::MessageArgument,
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        ContentKind, Dock, ListItem, ToolWindow, ToolWindowEvent, TreeNode, WindowAction,
    },
    values::{Value, ValueKind},
};

mod ignore;
mod json;
mod manager;
mod package;
mod runs;
mod scan;
mod search;
mod tasks;
mod texts;
mod tree;

pub use scan::{MAX_DEPTH, MAX_DIRECTORIES, MAX_PACKAGES};
pub use tree::{EMPTY, MORE, script_id};

use manager::Manager;
use package::directory_of;
use runs::Runs;
use scan::Scan;
use tree::Element;

/// The window of scripts.
pub const WINDOW: &str = "npm.scripts";
/// Shows and hides it.
pub const TOGGLE: &str = "npm.toggle";
/// Runs the script of the parameter [`ELEMENT`]: the selected node of the window, a result of the search.
pub const RUN: &str = "npm.run";
/// Ends the script of [`ELEMENT`], or the scripts of the package.
pub const STOP: &str = "npm.stop";
/// Reads every `package.json` again.
pub const REFRESH: &str = "npm.refresh";
/// The source of Search Everywhere.
pub const SOURCE: &str = "npm.scripts-search";
/// The notification of a script that does not run in a project that is not trusted (SEC-2).
pub const UNTRUSTED: &str = "npm.untrusted";
/// The notification of a script that does not run in a build without the terminal (AR-1).
pub const NO_TERMINAL: &str = "npm.no-terminal";
/// The parameter that gets the node of the window (`menus.wit`).
pub const ELEMENT: &str = "element";

/// The task that finds the packages.
const SCAN: &str = "npm.scan";
/// The task that hears the ends of the runs.
const WAIT: &str = "npm.runs";
/// Where the commands of the selected node work: in the window, as its buttons do.
const IN_WINDOW: &str = "tool-window == npm.scripts";
/// A command of the core (SEC-2).
const TRUST: &str = "app.trust-project";

pub fn plugin(host: Host) -> Plugin {
    let npm = Arc::new(Npm {
        host,
        scan: Scan::new(),
        runs: Runs::default(),
    });
    Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(npm.clone()),
            tool_window_handler: Some(npm.clone()),
            project_handler: Some(npm.clone()),
            background_handler: Some(npm.clone()),
            search_handler: Some(npm),
            ..Handlers::default()
        },
    }
}

fn manifest() -> Manifest {
    Manifest {
        id: "npm".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: "0.4.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: texts::RESOURCES.into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

fn contributions() -> Vec<Contribution> {
    let button = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let element = || Parameter {
        name: ELEMENT.into(),
        kind: ValueKind::Text,
        required: false,
    };
    let command = |id: &str, title_key: &str, condition: Option<&str>, parameters| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: condition.map(str::to_owned),
            parameters,
        })
    };
    vec![
        ToolWindow {
            id: WINDOW.into(),
            title_key: "tool_windows.scripts".into(),
            location: Dock::Left,
            icon: Some(Icon::Action(ActionIcon::Package)),
            toggle_command: TOGGLE.into(),
            content: ContentKind::Tree,
            open_at_start: false,
            actions: vec![
                button(RUN, ActionIcon::Run),
                button(STOP, ActionIcon::Stop),
                button(REFRESH, ActionIcon::Refresh),
            ],
        }
        .into(),
        // No shortcuts: the keymap data of the reference has none for them (docs/decisions/0060).
        command(TOGGLE, "commands.toggle", None, Vec::new()),
        command(RUN, "commands.run", Some(IN_WINDOW), vec![element()]),
        command(STOP, "commands.stop", Some(IN_WINDOW), vec![element()]),
        command(REFRESH, "commands.refresh", Some(IN_WINDOW), Vec::new()),
        SearchSource {
            id: SOURCE.into(),
            kind: SearchKind::Actions,
        }
        .into(),
        // The packages are there before the window is shown and before the first search.
        BackgroundTask {
            id: SCAN.into(),
            at_start: true,
        }
        .into(),
        BackgroundTask {
            id: WAIT.into(),
            at_start: false,
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        Notification {
            id: UNTRUSTED.into(),
            severity: Severity::Warning,
            text_key: "notifications.untrusted".into(),
            // SEC-2: the one thing that makes it run.
            actions: vec![NotificationAction {
                title_key: "notifications.trust".into(),
                command: TRUST.into(),
            }],
        }
        .into(),
        Notification {
            id: NO_TERMINAL.into(),
            severity: Severity::Error,
            text_key: "notifications.no-terminal".into(),
            actions: Vec::new(),
        }
        .into(),
    ]
}

struct Npm {
    host: Host,
    scan: Scan,
    runs: Runs,
}

impl Npm {
    fn start_scan(&self, needed: bool) -> Result<(), ApiError> {
        match needed {
            true => self.host.background.start(SCAN.into()),
            false => Ok(()), // it works and finds what was written down
        }
    }

    /// Runs a script in a new tab of the terminal. A script that runs already ends first, and its tab stays
    /// with its end (docs/decisions/0060).
    async fn run(&self, element: Option<String>) -> Result<(), ApiError> {
        let element = element.ok_or_else(|| no_script("nothing is selected"))?;
        let Element::Script { package, name } = Element::of(&element) else {
            return Err(no_script(&format!("{element} is not a script")));
        };
        let snapshot = self.scan.snapshot();
        let found = snapshot.packages.get(&package);
        if !found.is_some_and(|found| found.script(&name).is_some()) {
            return Err(no_script(&format!(
                "{package} has no script {name} any more"
            )));
        }
        // SEC-2: the core refuses the run too (`terminals.untrusted`); asked first, a script that runs is not
        // ended for a run that cannot be.
        if !self.host.project.is_trusted() {
            return self.tell(UNTRUSTED, name);
        }
        let directory = directory_of(&package);
        let manager = Manager::of_directory(directory, &snapshot.locks);
        // A second Enter while the first run is starting starts nothing: the check and the mark come before
        // the wait for the terminal (finding 6 of the review B).
        let Some(replaced) = self.runs.begin(&element) else {
            return Ok(());
        };
        let command = manager.command(directory, &name);
        let started = self.start(&element, name, replaced, command).await;
        self.runs.done(&element);
        started
    }

    async fn start(
        &self,
        element: &str,
        name: String,
        replaced: Option<u32>,
        command: ProcessCommand,
    ) -> Result<(), ApiError> {
        if let Some(running) = replaced {
            self.host.terminals.stop(running)?;
            self.runs.forget(element);
        }
        match self.host.terminals.run(name.clone(), command).await {
            Ok(run) => {
                if self.runs.started(element.to_owned(), run) {
                    self.host.background.start(WAIT.into())?;
                }
                self.host.tool_windows.refresh(WINDOW.into(), None)
            }
            // What the user can do about it, in words (SEC-2, AR-1).
            Err(error) if error.code == "terminals.untrusted" => self.tell(UNTRUSTED, name),
            Err(error) if error.code == "terminals.no-provider" => self.tell(NO_TERMINAL, name),
            Err(error) => Err(error),
        }
    }

    fn tell(&self, notification: &str, script: String) -> Result<(), ApiError> {
        let script = MessageArgument {
            name: "script".into(),
            value: script,
        };
        self.host
            .notifications
            .show(notification.into(), vec![script])
    }

    /// Ends the script, or every script of the package, that runs. Nothing runs: nothing to do.
    fn stop(&self, element: Option<String>) -> Result<(), ApiError> {
        let runs = match element.as_deref().map(Element::of) {
            Some(Element::Script { .. }) => {
                let element = element.unwrap_or_default();
                self.runs.run_of(&element).into_iter().collect()
            }
            Some(Element::Package(package)) => self.runs.runs_below(&script_id(&package, "")),
            Some(Element::Other) | None => Vec::new(),
        };
        for run in runs {
            self.host.terminals.stop(run)?;
        }
        Ok(())
    }

    fn refresh_window(&self) {
        // The window may be gone with the plugin of the core: nothing to show then.
        let _ = self.host.tool_windows.refresh(WINDOW.into(), None);
    }
}

fn element_of(args: &[Argument]) -> Option<String> {
    args.iter().find_map(|arg| match (&*arg.name, &arg.value) {
        (ELEMENT, Value::Text(element)) => Some(element.clone()),
        _ => None,
    })
}

impl CommandHandler for Npm {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE => self.host.tool_windows.toggle(WINDOW.into()),
                RUN => self.run(element_of(&args)).await,
                STOP => self.stop(element_of(&args)),
                REFRESH => self.start_scan(self.scan.record_everything()),
                _ => Err(unexpected("command", &command)),
            }
        })
    }
}

impl ToolWindowHandler for Npm {
    fn tree_children(
        &self,
        _window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            let snapshot = self.scan.walked(&self.host).await;
            let running = self.runs.running();
            Ok(match parent.as_deref().map(Element::of) {
                None => tree::top(&snapshot, &running),
                Some(Element::Package(package)) => tree::scripts(&snapshot, &package, &running),
                Some(Element::Script { .. } | Element::Other) => Vec::new(),
            })
        })
    }

    /// Enter and a double click run a script: through the command, which does not keep the event waiting.
    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ToolWindowEvent::Activated(id)
                    if matches!(Element::of(&id), Element::Script { .. }) =>
                {
                    let args = vec![Argument::new(ELEMENT, id)];
                    self.host.commands.execute(RUN.into(), args)
                }
                _ => Ok(()),
            }
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<webcyclone_plugin_api::tool_windows::TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<webcyclone_plugin_api::tool_windows::TablePage, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }

    fn form(
        &self,
        window: String,
    ) -> BoxFuture<'_, Result<webcyclone_plugin_api::tool_windows::FormContent, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }
}

/// Within the 50 ms of an event only what happened is written down; the task reads the disk.
impl ProjectHandler for Npm {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ProjectEvent::FilesChanged(changes) => self.start_scan(self.scan.record(changes)),
                ProjectEvent::Rescan(paths) => self.start_scan(self.scan.record_rescan(paths)),
                // The scripts are shown either way; what runs, the core decides at the run.
                ProjectEvent::TrustChanged(_) => Ok(()),
            }
        })
    }
}

impl BackgroundHandler for Npm {
    fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match task.as_str() {
                SCAN => self.scan.work(&self.host, || self.refresh_window()).await,
                WAIT => self.runs.work(&self.host, || self.refresh_window()).await,
                _ => Err(unexpected("background task", &task)),
            }
        })
    }
}

impl SearchHandler for Npm {
    fn search(&self, source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if source != SOURCE {
                return Err(unexpected("search source", &source));
            }
            let snapshot = self.scan.walked(&self.host).await;
            search::search(&self.host, snapshot, query).await
        })
    }
}

/// The command has no script to run: a node that is not one, or a script that is gone.
fn no_script(message: &str) -> ApiError {
    ApiError {
        code: "npm.no-script".into(),
        place: "plugin npm, command npm.run".into(),
        message: message.to_owned(),
        expected: "a script of a package.json of the project".into(),
        fix: "select a script in the window npm".into(),
        source: None,
    }
}

/// The core calls only what the manifest contributes, so this is a defect of the plugin.
fn unexpected(what: &str, id: &str) -> ApiError {
    ApiError {
        code: "npm.unexpected-call".into(),
        place: format!("plugin npm, {what} {id}"),
        message: "the plugin has nothing for this call".into(),
        expected: "a call for a contribution of the manifest".into(),
        fix: "make the manifest and the handlers of the plugin agree".into(),
        source: None,
    }
}
