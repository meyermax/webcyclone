//! The channel of the control API in the application (step 3 of stage 5, docs/decisions/0093): the server of the
//! socket of `webcyclone-control-api` with the handlers of [`super::handlers`], the main thread of GPUI behind it,
//! the open projects it answers about, and the setting that turns it off.
//!
//! - The server runs on a thread of its own; a job for the main thread comes through a channel that a task of GPUI
//!   reads and runs in `cx.update` — the way the application takes what the system sends (`application::run`).
//! - The main thread tells the server the roots of the open projects whenever they change ([`projects_changed`]):
//!   `app.info` answers from them on the thread of the server, and a request of a project that closes ends with
//!   `project.closed`.
//! - The API is on by default; `app.control-api = false` in the settings of the user turns it off, and back on, without
//!   a restart: the stores of the projects watch that file already, and a change of the setting there is a change
//!   here. Only the file of the user counts, as for `app.reopen-projects`: a project does not decide for the process.
//! - With `--safe-mode` only the methods that read answer (docs/decisions/0089).
//! - A server that cannot start (a path that fits nowhere, a directory of another user) leaves the application
//!   working: the person is told once, with what to do, and the API is off.
//! - Quitting answers the requests in flight with `app.quitting` and removes the socket.
//! - The repository of the configuration (docs/decisions/0094) is made when the server starts, before an agent can
//!   change anything, unless `--safe-mode`: with the API off nothing is made, and one that is there is opened and read
//!   (`crate::agent_changes`); turning the API on without a restart makes it with the server.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::{App, AppContext as _, Global, Task, WindowId};
use webcyclone_control_api::{
    Handlers,
    server::{self, Gone, Job, Limits, MainThread, Options, Running},
    socket,
};
use webcyclone_core::{Paths, api::errors::ApiError};

use crate::{agent_changes, projects, session};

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
    /// Who runs the jobs the server sends to the main thread. `None` in the product: a task of GPUI takes them. A
    /// test of the application gives its own and runs them itself between its steps: the executor of the tests of
    /// GPUI refuses a task that a thread of the system wakes, as the thread of the server would.
    pub main_thread: Option<Arc<dyn MainThread<App>>>,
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

/// The main thread of GPUI as the server sees it: a channel a task of GPUI reads.
struct GpuiMain(async_channel::Sender<Job<App>>);

impl MainThread<App> for GpuiMain {
    fn post(&self, job: Job<App>) -> Result<(), Gone> {
        self.0.try_send(job).map_err(|_| Gone)
    }
}

struct Control {
    startup: Arc<ControlStartup>,
    handlers: Arc<Handlers<App>>,
    main: Arc<GpuiMain>,
    /// What the server posts its jobs to: [`Control::main`], or the one of a test.
    posts: Arc<dyn MainThread<App>>,
    running: Option<Running>,
    /// The roots of the open projects, as last told.
    roots: Vec<PathBuf>,
    /// Of them, the ones a person trusts, as last told.
    trusted: Vec<PathBuf>,
    /// A look at the setting with its start or stop is under way: another one waits for it ([`Control::again`]).
    busy: bool,
    again: bool,
    /// The projects whose settings are listened to.
    listened: BTreeSet<WindowId>,
}

impl Global for Control {}

impl Drop for Control {
    /// The channel closes here, on the main thread: a sender dropped last on the thread of the server would wake the
    /// task that reads it from there.
    fn drop(&mut self) {
        self.main.0.close();
        if let Some(running) = self.running.take() {
            running.stop();
        }
    }
}

/// Starts the channel of the process, once: the setting is read and the server started in the background; the task
/// ends when that is done. The product calls it at its start; a test calls it after `start`.
pub fn start(mut startup: ControlStartup, cx: &mut App) -> Task<()> {
    if cx.has_global::<Control>() {
        return Task::ready(());
    }
    let (jobs, taken) = async_channel::unbounded::<Job<App>>();
    let main = Arc::new(GpuiMain(jobs));
    let posts = startup.main_thread.take().unwrap_or_else(|| main.clone());
    cx.spawn(async move |cx| {
        while let Ok(job) = taken.recv().await {
            cx.update(job);
        }
    })
    .detach();
    let roots = open_roots(cx);
    let trusted = trusted_roots(cx);
    cx.set_global(Control {
        startup: Arc::new(startup),
        handlers: Arc::new(super::handlers()),
        main,
        posts,
        running: None,
        roots,
        trusted,
        busy: false,
        again: false,
        listened: BTreeSet::new(),
    });
    listen_to_settings(cx);
    cx.on_app_quit(|cx| {
        let control = cx.global_mut::<Control>();
        // No job is taken from now on: a request that would need the main thread ends with `app.quitting`.
        control.main.0.close();
        let running = control.running.take();
        // The thread of the server is joined in the background: the main thread does not wait for it (AR-4).
        cx.background_spawn(async move {
            if let Some(running) = running {
                running.stop();
            }
        })
    })
    .detach();
    reconsider(cx)
}

/// The socket of the running server: for the tests and the examples.
pub fn socket_path(cx: &App) -> Option<PathBuf> {
    let control = cx.try_global::<Control>()?;
    control
        .running
        .as_ref()
        .map(|running| running.name().to_owned())
}

/// The open projects changed: the server answers with the new ones, and the settings of a new project are listened
/// to. Nothing without the channel.
pub(crate) fn projects_changed(cx: &mut App) {
    if !cx.has_global::<Control>() {
        return;
    }
    let roots = open_roots(cx);
    let trusted = trusted_roots(cx);
    let control = cx.global_mut::<Control>();
    if let Some(running) = &control.running {
        running.publish(roots.clone());
        running.publish_trusted(trusted.clone());
    }
    control.roots = roots;
    control.trusted = trusted;
    listen_to_settings(cx);
}

/// The roots of the open projects that a person trusts, as [`open_roots`] gives them: what `app.info` says.
fn trusted_roots(cx: &App) -> Vec<PathBuf> {
    let open = projects::projects_in_open_order(cx).into_iter();
    open.filter(|app| app.trust.is_trusted())
        .map(|app| {
            let root = app.paths.root().to_owned();
            std::path::absolute(&root).unwrap_or(root)
        })
        .collect()
}

/// The roots of the open projects as they were opened, absolute: what `app.info` lists and `project` names.
fn open_roots(cx: &App) -> Vec<PathBuf> {
    let roots = projects::roots_in_open_order(cx).into_iter();
    roots
        .map(|(_, root)| std::path::absolute(&root).unwrap_or(root))
        .collect()
}

/// Listens to the setting in the stores of the projects not listened to yet: each reads the settings file of the
/// user and watches it.
fn listen_to_settings(cx: &mut App) {
    let open = projects::projects_in_open_order(cx);
    let windows: BTreeSet<WindowId> = open.iter().map(|app| app.window.window_id()).collect();
    let control = cx.global_mut::<Control>();
    control.listened.retain(|window| windows.contains(window));
    let new: Vec<_> = open
        .into_iter()
        .filter(|app| control.listened.insert(app.window.window_id()))
        .collect();
    for app in new {
        // A person trusts the project or takes the trust back: `app.info` says it (review B of stage 5, B2).
        let mut trust = app.trust.subscribe();
        cx.spawn(async move |cx| {
            while trust.next().await.is_some() {
                cx.update(projects_changed);
            }
        })
        .detach();
        let mut changes = app.settings.subscribe();
        cx.spawn(async move |cx| {
            while let Some(change) = changes.next().await {
                if change.key == SETTING {
                    cx.update(|cx| {
                        reconsider(cx).detach();
                    });
                }
            }
        })
        .detach();
    }
}

/// What the settings file of the user says about [`SETTING`]: on, unless it says `false`. A file that cannot be read
/// or is not TOML is the store's to tell about.
fn switched_on(settings: Option<&Path>) -> bool {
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

/// Reads the setting in the background and starts or stops the server to match it; one look at a time.
fn reconsider(cx: &mut App) -> Task<()> {
    let control = cx.global_mut::<Control>();
    if control.busy {
        control.again = true;
        return Task::ready(());
    }
    control.busy = true;
    let settings = control.startup.settings.clone();
    let reading = cx.background_spawn(async move { switched_on(settings.as_deref()) });
    cx.spawn(async move |cx| {
        let on = reading.await;
        let changing = cx.update(|cx| change(on, cx));
        if let Some(changing) = changing {
            changing.await;
        }
        cx.update(|cx| {
            let control = cx.global_mut::<Control>();
            control.busy = false;
            if std::mem::take(&mut control.again) {
                reconsider(cx).detach();
            }
        });
    })
}

/// Starts or stops the server, in the background: both wait for the disk and threads.
fn change(on: bool, cx: &mut App) -> Option<Task<()>> {
    let control = cx.global_mut::<Control>();
    match (on, control.running.is_some()) {
        (true, false) => {
            let startup = control.startup.clone();
            let handlers = control.handlers.clone();
            let main = control.posts.clone();
            let roots = control.roots.clone();
            let starting = cx.background_spawn(async move {
                let mut options = Options::new(startup.data_dir.clone(), startup.safe_mode);
                options.limits = startup.limits.clone();
                options.projects = roots;
                if let Some(short) = &startup.short_dir {
                    options.short_dir = short.clone();
                }
                server::start(options, handlers, main)
            });
            Some(cx.spawn(async move |cx| {
                let started = starting.await;
                cx.update(|cx| started_or_told(started, cx));
            }))
        }
        (false, true) => {
            let running = control.running.take();
            Some(cx.background_spawn(async move {
                if let Some(running) = running {
                    running.stop();
                }
            }))
        }
        _ => None,
    }
}

fn started_or_told(started: Result<Running, ApiError>, cx: &mut App) {
    match started {
        Ok(running) => {
            let control = cx.global_mut::<Control>();
            // The projects may have changed while it started.
            running.publish(control.roots.clone());
            running.publish_trusted(control.trusted.clone());
            control.running = Some(running);
            // Before the first call of an agent can come: its job is the first of the queue of the repository.
            let startup = control.startup.clone();
            if let Some(paths) = &startup.configuration {
                agent_changes::start(paths, !startup.safe_mode, cx);
            }
        }
        // Each start the setting asked for that fails is told; the window shows the same message once.
        Err(error) => tell(error, cx),
    }
}

/// The person learns that the API is off and what to do, once: in the project in front, else when one opens.
fn tell(error: ApiError, cx: &mut App) {
    match crate::active_project(cx) {
        Some(app) => app.messages.not_used(vec![error]),
        None => session::tell_later(vec![error], cx),
    }
}

/// Raises the soft limit of open descriptors of the process (docs/decisions/0091, question 13): an application
/// started from Finder may open 256, and the socket adds connections.
pub fn raise_descriptor_limit() {
    socket::raise_descriptor_limit(socket::DESCRIPTORS);
}
