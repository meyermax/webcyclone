//! The channel of the control API in the application (docs/decisions/0093, 0165): the server of the socket of
//! `webcyclone-control-api` with the handlers of [`super::handlers`], the main threads of the windows behind it, the
//! open projects it answers about, and the setting that turns it off.
//!
//! - The server runs on a thread of its own; a job for the main thread is a job of the window of the
//!   project the call is about (`webcyclone_ui::jobs`): it rings a window at rest, covered or not, and runs at its next
//!   turn. A call about no project runs in any window, or in the part of the program that has none.
//! - The main thread tells the server the roots of the open projects whenever they change ([`projects_changed`]):
//!   `app.info` answers from them on the thread of the server, and a request of a project that closes ends with
//!   `project.closed`.
//! - The API is on by default; `app.control-api = false` in the settings of the user turns it off, and back on, without
//!   a restart: the stores of the projects watch that file already, and a change of the setting there is a change
//!   here. Only the file of the user counts: a project does not decide for the process.
//! - With `--safe-mode` only the methods that read answer (docs/decisions/0089).
//! - A server that cannot start (a path that fits nowhere, a directory of another user) leaves the application
//!   working: the person is told once, with what to do, and the API is off.
//! - Quitting answers the requests in flight with `app.quitting` and removes the socket.
//! - The repository of the configuration (docs/decisions/0094) is made when the server starts, before an agent can
//!   change anything, unless `--safe-mode`: with the API off nothing is made, and one that is there is opened and read
//!   (`crate::agent_changes`); turning the API on without a restart makes it with the server.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

use webcyclone_control_api::{
    Handlers,
    server::{self, Gone, Job, Limits, MainThread, Options, Running},
    socket,
};
use webcyclone_core::{Paths, api::errors::ApiError};
use webcyclone_ui::{Project, State};

use crate::{
    agent_changes,
    program::{self, Program},
    projects,
};

/// The setting that turns the control API off: on unless the settings of the user say `false`.
pub const SETTING: &str = "app.control-api";

/// How the channel of a process starts.
pub struct ControlStartup {
    /// The data directory: the sockets are in `control/` there.
    pub data_dir: PathBuf,
    /// The settings file of the user, where [`SETTING`] may turn the API off; `None`: on.
    pub settings: Option<PathBuf>,
    /// `--safe-mode`: only the methods that read answer.
    pub safe_mode: bool,
    /// Where the socket goes when the data directory is too deep; `None`: `$TMPDIR/webcyclone-<uid>`.
    pub short_dir: Option<PathBuf>,
    pub limits: Limits,
    /// The files of the user whose repository of the configuration the server makes when it starts, unless
    /// `safe_mode` (docs/decisions/0094); `None`: none, as in the tests of the channel alone.
    pub configuration: Option<Paths>,
    /// Takes the jobs the server sends to the main thread; `None`: the window. A test runs them itself, to do something
    /// right before a job of a call or right after it.
    pub main_thread: Option<Arc<dyn MainThread<State>>>,
}

impl ControlStartup {
    pub fn new(data_dir: PathBuf, settings: Option<PathBuf>, safe_mode: bool) -> Self {
        Self {
            data_dir,
            settings,
            safe_mode,
            short_dir: None,
            limits: Limits::default(),
            configuration: None,
            main_thread: None,
        }
    }
}

/// The main thread of the windows as the server sees it: a call about a project runs in the window of that project, one
/// about none where the program does what is about no window (docs/decisions/0165).
struct OfWindows(Weak<Program>);

impl MainThread<State> for OfWindows {
    fn post(&self, project: Option<&Path>, job: Job<State>) -> Result<(), Gone> {
        let program = self.0.upgrade().ok_or(Gone)?;
        let main = program.main_of(project);
        main.post(Box::new(move |s, _| job(s))).map_err(|_| Gone)
    }
}

/// The channel of the process.
pub(crate) struct Control {
    startup: Arc<ControlStartup>,
    handlers: Arc<Handlers<State>>,
    running: Option<Running>,
    /// The roots of the open projects, as last told.
    roots: Vec<PathBuf>,
    /// Of them, the ones a person trusts, as last told.
    trusted: Vec<PathBuf>,
    /// A look at the setting with its start or stop is under way: another one waits for it ([`Control::again`]).
    busy: bool,
    again: bool,
}

impl Control {
    /// Ends the server: the requests in flight are answered with `app.quitting`. Waits for its thread: not on the main
    /// thread (AR-4).
    pub(crate) fn stop(self) {
        if let Some(running) = self.running {
            running.stop();
        }
    }
}

/// Starts the channel of the process, once: the setting is read and the server started off the main thread.
pub fn start(startup: ControlStartup, s: &mut State) {
    start_for(&program::of_window(s), startup);
}

pub(crate) fn start_for(program: &Arc<Program>, startup: ControlStartup) {
    let (roots, trusted) = (open_roots(program), trusted_roots(program));
    {
        let mut control = program.control();
        if control.is_some() {
            return;
        }
        *control = Some(Control {
            startup: Arc::new(startup),
            handlers: Arc::new(super::handlers()),
            running: None,
            roots,
            trusted,
            busy: false,
            again: false,
        });
    }
    reconsider(program);
}

/// The socket of the running server: for the tests and the examples.
pub fn socket_path(s: &State) -> Option<PathBuf> {
    let program = program::of(s)?;
    let control = program.control();
    let running = control.as_ref()?.running.as_ref()?;
    Some(running.name().to_owned())
}

/// The data directory the server was started with.
pub(super) fn data_dir(s: &State) -> Option<PathBuf> {
    let program = program::of(s)?;
    let control = program.control();
    Some(control.as_ref()?.startup.data_dir.clone())
}

/// The open projects changed: the server answers with the new ones. Nothing without the channel.
pub(crate) fn projects_changed(program: &Program) {
    let (roots, trusted) = (open_roots(program), trusted_roots(program));
    let mut control = program.control();
    let Some(control) = control.as_mut() else {
        return;
    };
    if let Some(running) = &control.running {
        running.publish(roots.clone());
        running.publish_trusted(trusted.clone());
    }
    control.roots = roots;
    control.trusted = trusted;
}

/// The roots of the open projects that a person trusts, as [`open_roots`] gives them: what `app.info` says.
fn trusted_roots(program: &Program) -> Vec<PathBuf> {
    let open = program.open().into_iter();
    open.filter(|open| {
        let project = open.project.as_ref();
        project.is_some_and(|project| project.trust.is_trusted())
    })
    .map(|open| projects::absolute(&open.root))
    .collect()
}

/// The roots of the open projects as they were opened, absolute: what `app.info` lists and `project` names.
fn open_roots(program: &Program) -> Vec<PathBuf> {
    let open = program.open().into_iter();
    open.map(|open| projects::absolute(&open.root)).collect()
}

/// Listens to the setting in the store of a project that opens — it reads the settings file of the user and watches it
/// — and to its trust, until the project closes.
pub(crate) fn listen(program: &Arc<Program>, project: &Project) {
    // A person trusts the project or takes the trust back: `app.info` says it (review B of stage 5, B2).
    let mut trust = project.trust.subscribe();
    let of_trust = Arc::downgrade(program);
    project.runtime.spawn(Box::pin(async move {
        while trust.next().await.is_some() {
            let Some(program) = of_trust.upgrade() else {
                return;
            };
            projects_changed(&program);
        }
    }));
    let mut changes = project.settings.subscribe();
    let program = Arc::downgrade(program);
    project.runtime.spawn(Box::pin(async move {
        while let Some(change) = changes.next().await {
            let Some(program) = program.upgrade() else {
                return;
            };
            if change.key == SETTING {
                reconsider(&program);
            }
        }
    }));
}

/// What the settings file of the user says about [`SETTING`]: on, unless it says `false`. A file that cannot be read
/// or is not TOML is the store's to tell about.
pub(crate) fn switched_on(settings: Option<&Path>) -> bool {
    let Some(settings) = settings else {
        return true;
    };
    let Ok(text) = std::fs::read_to_string(settings) else {
        return true;
    };
    let Ok(table) = text.parse::<toml::Table>() else {
        return true;
    };
    let (group, key) = SETTING.split_once('.').unwrap_or_default();
    let value = table.get(group).and_then(|group| group.get(key));
    value.and_then(toml::Value::as_bool).unwrap_or(true)
}

/// Reads the setting off the main thread and starts or stops the server to match it; one look at a time.
fn reconsider(program: &Arc<Program>) {
    let settings = {
        let mut control = program.control();
        let Some(control) = control.as_mut() else {
            return;
        };
        if control.busy {
            control.again = true;
            return;
        }
        control.busy = true;
        control.startup.settings.clone()
    };
    let this = program.clone();
    program.spawn(async move {
        change(switched_on(settings.as_deref()), &this).await;
        let again = this.control().as_mut().is_some_and(|control| {
            control.busy = false;
            std::mem::take(&mut control.again)
        });
        if again {
            reconsider(&this);
        }
    });
}

/// Starts or stops the server: both wait for the disk and threads.
async fn change(on: bool, program: &Arc<Program>) {
    let starting = {
        let mut control = program.control();
        let Some(control) = control.as_mut() else {
            return;
        };
        match (on, control.running.is_some()) {
            (true, false) => Ok((
                control.startup.clone(),
                control.handlers.clone(),
                control.roots.clone(),
            )),
            (false, true) => Err(control.running.take()),
            _ => return,
        }
    };
    let (startup, handlers, roots) = match starting {
        Ok(starting) => starting,
        Err(running) => {
            if let Some(running) = running {
                running.stop();
            }
            return;
        }
    };
    let mut options = Options::new(startup.data_dir.clone(), startup.safe_mode);
    options.limits = startup.limits.clone();
    options.projects = roots;
    if let Some(short) = &startup.short_dir {
        options.short_dir = short.clone();
    }
    let main = match &startup.main_thread {
        Some(main) => main.clone(),
        None => Arc::new(OfWindows(Arc::downgrade(program))),
    };
    let started = server::start(options, handlers, main);
    let _ = program
        .main
        .update(move |s, _| started_or_told(started, s))
        .await;
}

fn started_or_told(started: Result<Running, ApiError>, s: &mut State) {
    let running = match started {
        Ok(running) => running,
        // Each start the setting asked for that fails is told; the window shows the same message once.
        Err(error) => return tell(error, s),
    };
    let program = program::of_window(s);
    let startup = {
        let mut control = program.control();
        let Some(control) = control.as_mut() else {
            // The program quits.
            program.spawn(async move { running.stop() });
            return;
        };
        // The projects may have changed while it started.
        running.publish(control.roots.clone());
        running.publish_trusted(control.trusted.clone());
        control.running = Some(running);
        control.startup.clone()
    };
    // Before the first call of an agent can come: its job is the first of the queue of the repository.
    if let Some(paths) = &startup.configuration {
        agent_changes::start(paths, !startup.safe_mode, s);
    }
}

/// The person learns that the API is off and what to do, once: in the project in front, else when one opens.
fn tell(error: ApiError, s: &State) {
    match projects::active_project(s) {
        Some(project) => project.messages.not_used(vec![error]),
        None => program::of_window(s).tell_later(vec![error]),
    }
}

/// Raises the soft limit of open descriptors of the process (docs/decisions/0091, question 13): an application
/// started from Finder may open 256, and the socket adds connections.
pub fn raise_descriptor_limit() {
    socket::raise_descriptor_limit(socket::DESCRIPTORS);
}
