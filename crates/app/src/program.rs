//! What the process has once, whatever projects it opens (stage 4 and 5; docs/decisions/0165): the host of the
//! third-party plugins, the answers of the person about their permissions, the toolchain of Rust, the control API and
//! the queue of the repository of the configuration. The window knows it only as [`webcyclone_ui::program::Program`] and
//! says when a project is put together, closes, and when the program quits.
//!
//! Everything of the windows runs on the main thread, everything here waits off it: a task of the program runs on the
//! pool of the core ([`Program::spawn`]) and comes back with [`MainThread::update`]. What is about a project goes to the
//! window of that project ([`Program::main_of`]), the rest to whatever window there is ([`Program::main`]).

use std::{
    any::Any,
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use webcyclone_core::{
    Operations, Paths, Runtime, SecretService, TrustedProjects, Turns, UserPath,
    api::{BoxFuture, commands::Argument, errors::ApiError},
};
use webcyclone_plugin_host::{
    Limits, Settings,
    lifecycle::{Answers, LoadDecision, ProcessPlugins, ProcessSettings},
    recording::{Ended, Writing},
};
use webcyclone_ui::{
    State,
    jobs::MainThread,
    program::{Joining, Open, Parts},
    runtime::ThreadPool,
};
#[cfg(feature = "builtin-git")]
use webcyclone_ui::{
    projects::clone::{Running, Say, SayOwn, Wanted},
    settings_window::tested,
};

use crate::{
    agent_changes, agent_session::AgentStartup, control, projects, rust_compiler::LateFetch,
};

/// How the third-party plugins of the process start (docs/decisions/0076).
#[derive(Clone, Default)]
pub struct PluginStartup {
    /// `--safe-mode` (PL-19): no third-party plugin is looked for or run.
    pub safe_mode: bool,
    /// Whether a plugin may be loaded, and with what it was granted; `None`: what a person answers in the window,
    /// kept in the data directory (docs/decisions/0078). Tests whose subject is not the permissions give what is
    /// asked.
    pub decision: Option<Arc<dyn LoadDecision>>,
    /// Where wasmtime keeps the engine and the converter it compiled; `None`: in the data of the user
    /// (`Paths::plugin_cache`).
    pub cache: Option<PathBuf>,
    /// The limits of the code of the plugins.
    pub limits: Limits,
    /// Shows the folder of a plugin instead of the file manager of the system: the tests see what Show Plugin
    /// Folder would show (docs/decisions/0081).
    pub reveal: Option<crate::plugins_service::RevealFolder>,
    /// Where the programs of third-party plugins are looked for and the `PATH` they get; `None`: the shell of the
    /// user, read once a process (docs/decisions/0090). Tests give a shell with a home of their own.
    pub user_path: Option<UserPath>,
    /// Where the command `webcyclone` is put (U20); `None`: the home directory of the person. A test never writes there.
    pub home: Option<PathBuf>,
    /// What the folder of a session of an agent runs (AG-18, docs/decisions/0112): this binary and its configuration
    /// directory, unless a test gives others.
    pub agent: AgentStartup,
}

/// What the program starts with.
pub struct ProgramStartup {
    /// The files of the person; `None`: there is no directory for them.
    pub user: Option<Paths>,
    pub plugins: PluginStartup,
    /// The control API; `None`: the program has none, as in the tests of other surfaces.
    pub control: Option<control::ControlStartup>,
    /// The threads and the clock of the process; `None`: the pool of the core. The tests of waits give a clock they move.
    pub runtime: Option<Arc<dyn Runtime>>,
    /// The secrets that are asked for without a project: the keychain of the person, never in a test; `None`: nothing is
    /// asked for.
    pub secrets: Option<SecretService>,
}

/// What the projects of the process share.
pub struct Program {
    pub(crate) startup: PluginStartup,
    /// The main thread for what is about no project: any window does it, or the part of the program without one.
    pub(crate) main: MainThread,
    /// The open projects, in the order they were opened.
    open: Mutex<Vec<Open>>,
    /// The pool of the core: it outlives every project.
    pub(crate) runtime: Arc<dyn Runtime>,
    /// The list of trusted projects and the answers about the permissions of plugins, one of each for the process:
    /// read when it starts, then changed by what the person answers in its windows (docs/decisions/0108).
    pub(crate) trusted: TrustedProjects,
    pub(crate) answers: Answers,
    pub(crate) user: Option<Paths>,
    #[cfg_attr(not(feature = "builtin-git"), allow(dead_code))]
    secrets: Option<SecretService>,
    /// The host of the third-party plugins, one for the process: made by the first project (docs/decisions/0076).
    plugins: Mutex<Option<ProcessPlugins>>,
    /// What the program does that a person waits for, of every project and of the process (UI-10).
    pub(crate) operations: Operations,
    /// The turns of the starts of language servers, one at a time in the process and for the projects on the screen
    /// (docs/decisions/0119).
    pub(crate) turns: Turns,
    /// The toolchain of Rust that ports of plugins are built with (docs/decisions/0127): it downloads with the fetcher
    /// of the first project.
    pub(crate) rust_toolchain: webcyclone_core::rust_toolchain::RustToolchain,
    pub(crate) rust_fetch: Arc<LateFetch>,
    changes: Mutex<agent_changes::Changing>,
    control: Mutex<Option<control::Control>>,
    /// What the person is told when a project opens: nothing could show it yet.
    untold: Mutex<Vec<ApiError>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Program {
    /// Starts the program behind the windows, before the first project opens; `main` does the jobs that are about no
    /// project. The files of the person are read off the main thread (AR-4).
    pub fn start(main: MainThread, startup: ProgramStartup) -> Arc<Self> {
        let ProgramStartup {
            user,
            plugins,
            control,
            runtime,
            secrets,
        } = startup;
        let runtime = runtime.unwrap_or_else(|| Arc::new(ThreadPool::shared()));
        // The writes the system refused are tried again on the clock of the process (docs/decisions/0114).
        webcyclone_core::writes::begin(runtime.clone());
        let trusted = TrustedProjects::new(user.as_ref().map(Paths::trusted_projects));
        let answers = Answers::new(
            user.as_ref()
                .map(|user| user.data_dir().join(webcyclone_core::GRANTS_FILE)),
        );
        let operations = Operations::new(runtime.clone());
        webcyclone_core::show_waiting_writes(&operations, &runtime);
        // The builds of ports may run, and the toolchain they need is installed once the person allows it
        // (docs/decisions/0127).
        webcyclone_core::rust_build::begin();
        let rust_fetch = Arc::new(LateFetch::default());
        let rust_toolchain = webcyclone_core::rust_toolchain::RustToolchain::new(
            user.as_ref().map(Paths::data_dir),
            rust_fetch.clone(),
            Some(operations.clone()),
            runtime.clone(),
        );
        let program = Arc::new(Self {
            startup: plugins,
            main,
            open: Mutex::default(),
            turns: Turns::new(runtime.clone()),
            runtime,
            trusted: trusted.clone(),
            answers: answers.clone(),
            user: user.clone(),
            secrets,
            plugins: Mutex::default(),
            operations,
            rust_toolchain: rust_toolchain.clone(),
            rust_fetch,
            changes: Mutex::default(),
            control: Mutex::default(),
            untold: Mutex::default(),
        });
        let main = program.main.clone();
        answers.tell_unwritten(move |error| {
            let _ = main.post(Box::new(move |s, _| projects::tell_in_front(s, error)));
        });
        program.spawn(async move {
            trusted.read_now();
            answers.read_now();
            rust_toolchain.read_now();
        });
        #[cfg(feature = "builtin-terminal")]
        if let Some(user) = &user {
            crate::shell_scripts::keep_in(user.data_dir());
        }
        crate::terminate::quit_when_asked(&program);
        // The repository of the configuration (docs/decisions/0094): one that is there is opened for the person; the
        // server of the control API makes it when it starts, unless `--safe-mode`.
        if let Some(user) = &user {
            agent_changes::start_for(&program, user, false);
        }
        if let Some(control) = control {
            control::start_for(&program, control);
        }
        program
    }

    /// Runs a task of the program off the main thread. It outlives the projects.
    pub(crate) fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) {
        self.runtime.spawn(Box::pin(task));
    }

    /// The host of the third-party plugins, if a project made it.
    pub(crate) fn plugins(&self) -> Option<ProcessPlugins> {
        lock(&self.plugins).clone()
    }

    /// The host of the third-party plugins: made by the first project that opens, with whether the system tells about
    /// the changes of the disk (docs/decisions/0076).
    pub(crate) fn plugins_for(&self, watch_the_disk: bool) -> ProcessPlugins {
        let mut plugins = lock(&self.plugins);
        let made = plugins.get_or_insert_with(|| {
            let user = self.user.as_ref();
            let settings = ProcessSettings {
                global: user.map(Paths::plugins),
                cache: self
                    .startup
                    .cache
                    .clone()
                    .or_else(|| user.map(Paths::plugin_cache)),
                safe_mode: self.startup.safe_mode,
                watch_the_disk,
                host: Settings {
                    limits: self.startup.limits,
                    ..Settings::default()
                },
                // What a person answered about the permissions of the plugins, and what no plugin reaches.
                data: user.map(|user| user.data_dir().to_owned()),
            };
            let made = ProcessPlugins::with_answers(settings, self.answers.clone());
            // The making of the engine is an operation of the process (UI-10).
            made.host().set_operations(self.operations.clone());
            made
        });
        made.clone()
    }

    /// The open projects, in the order they were opened; also the ones that wait for the person to look at them.
    pub(crate) fn open(&self) -> Vec<Open> {
        lock(&self.open).clone()
    }

    /// The open project with this root, as `app.info` lists it.
    pub(crate) fn open_at(&self, root: &Path) -> Option<Open> {
        let open = self.open().into_iter();
        // The roots as the snapshot of the server has them: as opened, absolute; no disk is read.
        open.into_iter()
            .find(|open| projects::absolute(&open.root) == root)
    }

    /// The main thread of the window of this project; the one of the program when it is not open.
    pub(crate) fn main_of(&self, project: Option<&Path>) -> MainThread {
        let open = project.and_then(|root| self.open_at(root));
        open.map_or_else(|| self.main.clone(), |open| open.main)
    }

    pub(crate) fn changes(&self) -> MutexGuard<'_, agent_changes::Changing> {
        lock(&self.changes)
    }

    pub(crate) fn control(&self) -> MutexGuard<'_, Option<control::Control>> {
        lock(&self.control)
    }

    /// The person is told of `errors` when a project opens.
    pub(crate) fn tell_later(&self, errors: Vec<ApiError>) {
        lock(&self.untold).extend(errors);
    }
}

impl webcyclone_ui::program::Program for Program {
    fn operations(&self) -> Operations {
        self.operations.clone()
    }

    fn join(self: Arc<Self>, parts: &Parts<'_>) -> Box<dyn Joining> {
        Box::new(projects::Project::joining(self, parts))
    }

    fn projects_changed(self: Arc<Self>, open: Vec<Open>) {
        // What of a project that closed is only here goes when the list is not held any more.
        let before = std::mem::replace(&mut *lock(&self.open), open);
        if let Some(front) = projects::in_front(&self) {
            let untold = std::mem::take(&mut *lock(&self.untold));
            front.messages.not_used(untold);
        }
        control::projects_changed(&self);
        drop(before);
    }

    fn run(
        self: Arc<Self>,
        s: &mut State,
        command: &str,
        args: &[Argument],
        tx: &mut rune::Tx,
    ) -> Option<Result<(), ApiError>> {
        crate::plugin::run(command, args, s, tx)
    }

    #[cfg(feature = "builtin-git")]
    fn clone_repository(&self, wanted: Wanted, say: Say) -> Option<Running> {
        let user = self.user.as_ref();
        Some(crate::clone::start(&self.runtime, user, wanted, say))
    }

    #[cfg(feature = "builtin-git")]
    fn own_repositories(&self, say: SayOwn) -> Option<Running> {
        let (user, secrets) = (self.user.as_ref(), self.secrets.as_ref());
        crate::clone::own(&self.runtime, user, secrets, say)
    }

    #[cfg(feature = "builtin-git")]
    fn test_program(&self, setting: &str, path: String, say: tested::Say) -> bool {
        let is_git = setting == webcyclone_builtin_git::run::PATH_SETTING;
        if is_git {
            crate::clone::test(&self.runtime, path, say);
        }
        is_git
    }

    fn trusted(&self) -> TrustedProjects {
        self.trusted.clone()
    }

    fn quit(&self) -> BoxFuture<'static, ()> {
        let control = self.control().take();
        // No job is taken from now on: a request that would need the main thread ends with `app.quitting`.
        self.main.close();
        let open = self.open();
        for open in &open {
            open.main.close();
        }
        // A build of a port and the download of its toolchain end now, nobody waits for them (docs/decisions/0127).
        webcyclone_core::rust_build::quit();
        self.rust_toolchain.quit();
        // The recordings of plugins that run end and are kept (AG-9, docs/decisions/0101).
        let writing = open
            .iter()
            .filter_map(projects::application)
            .fold(Writing::default(), |writing, app| {
                writing.and(app.plugins.end_recordings(Ended::Closed))
            });
        Box::pin(async move {
            if !writing.is_empty() {
                let _ = writing.wait(Instant::now() + RECORDINGS_WRITTEN);
            }
            if let Some(control) = control {
                control.stop();
            }
        })
    }
}

/// How long the end of the program waits for the recordings of plugins to be written.
const RECORDINGS_WRITTEN: Duration = Duration::from_millis(900);

/// Runs a task of the program behind `s` off the main thread; nobody waits for it.
pub(crate) fn spawn(s: &State, task: impl Future<Output = ()> + Send + 'static) {
    of_window(s).spawn(task);
}

/// Runs `task` off the main thread at once and gives what it made. It ends by itself when nobody waits for it.
pub(crate) fn off_main<T: Send + 'static>(
    s: &State,
    task: impl Future<Output = T> + Send + 'static,
) -> impl Future<Output = T> + Send + 'static {
    let (made, taken) = async_channel::bounded(1);
    spawn(s, async move {
        let _ = made.try_send(task.await);
    });
    async move {
        match taken.recv().await {
            Ok(made) => made,
            // The pool of the process never drops a task; a task that panicked has nothing to give.
            Err(_) => std::future::pending().await,
        }
    }
}

/// The program behind the window, for what runs only while there is one: a handler of the control API, a command of the
/// plugin `app`.
pub(crate) fn of_window(s: &State) -> Arc<Program> {
    of(s).expect("the control API and the plugin `app` are started by the program of the windows")
}

/// The program behind the window: the one [`Program::start`] made.
pub(crate) fn of(s: &State) -> Option<Arc<Program>> {
    let program: Arc<dyn Any + Send + Sync> = s.program.clone()?;
    program.downcast().ok()
}
