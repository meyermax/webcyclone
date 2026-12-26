//! The debugged runs of a project (R7, docs/decisions/0203): a program in a tab of the terminal with a session of the
//! debugger. Whoever knows what to run — a file, a script of npm, a test — gives the command to [`start`].

use std::{
    collections::hash_map::RandomState,
    env,
    hash::{BuildHasher as _, Hasher as _},
    io,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use webcyclone_core::{
    Runtime,
    api::{
        errors::ApiError,
        processes::{EnvironmentVariable, ProcessCommand},
    },
    debugger::{Said, Session, Wanted},
};

use super::plugin::Parts;
use crate::bell::Bell;

const OPTIONS: &str = "NODE_OPTIONS";

/// A debugged run.
#[derive(Clone)]
pub struct Run {
    pub id: u64,
    /// What runs, for the person: the name of the file or of the script.
    pub title: String,
    pub session: Session,
    /// What the program writes to its console, for the console of the debugger.
    pub said: async_channel::Receiver<Said>,
    /// The number of the run in the terminal, once it has it.
    pub terminal: Option<u32>,
    /// The person attached to a program that ran already: the debugger leaves it, and it runs on (R12).
    pub is_attached: bool,
}

/// The runs that go on, the oldest first. A clone is the same list.
#[derive(Clone, Default)]
pub struct Runs(Arc<Mutex<List>>);

#[derive(Default)]
struct List {
    runs: Vec<Run>,
    last: u64,
}

impl Runs {
    fn lock(&self) -> MutexGuard<'_, List> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn all(&self) -> Vec<Run> {
        self.lock().runs.clone()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().runs.is_empty()
    }

    pub fn get(&self, id: u64) -> Option<Run> {
        let list = self.lock();
        list.runs.iter().find(|run| run.id == id).cloned()
    }

    pub(super) fn add(
        &self,
        title: String,
        session: Session,
        said: async_channel::Receiver<Said>,
    ) -> u64 {
        let mut list = self.lock();
        list.last += 1;
        let id = list.last;
        list.runs.push(Run {
            id,
            title,
            session,
            said,
            terminal: None,
            is_attached: false,
        });
        id
    }

    /// Debugs the program that listens at a port of this computer, and the next ones there. `root`: where the project is
    /// for them.
    pub(super) fn attach(
        &self,
        port: u16,
        root: Option<PathBuf>,
        wanted: Wanted,
        bell: &Bell,
    ) -> io::Result<()> {
        // The same port once more is the same run anew.
        let title = format!("localhost:{port}");
        let before = self.all().into_iter();
        let mut before = before.filter(|run| run.is_attached && run.title == title);
        if let Some(run) = before.next() {
            self.end(run.id);
        }
        let (said, heard) = async_channel::unbounded();
        let wakes = bell.clone();
        let session = Session::attach(port, root, wanted, said, move || wakes.ring())?;
        let id = self.add(title, session, heard);
        let mut list = self.lock();
        if let Some(run) = list.runs.iter_mut().find(|run| run.id == id) {
            run.is_attached = true;
        }
        Ok(())
    }

    fn runs_in(&self, id: u64, terminal: u32) {
        let mut list = self.lock();
        if let Some(run) = list.runs.iter_mut().find(|run| run.id == id) {
            run.terminal = Some(terminal);
        }
    }

    /// The run is over: its session ends.
    pub(super) fn end(&self, id: u64) {
        let ended = {
            let mut list = self.lock();
            let at = list.runs.iter().position(|run| run.id == id);
            at.map(|at| list.runs.remove(at))
        };
        if let Some(run) = ended {
            run.session.end();
        }
    }
}

/// A folder for a session that nobody guesses, among the temporary files of the person.
fn folder() -> PathBuf {
    let name = RandomState::new().build_hasher().finish();
    env::temp_dir().join(format!("webcyclone-debugger-{name:016x}"))
}

/// Runs a program under the debugger, in a new tab of the terminal: every Node.js that it starts is debugged. `title`: what
/// runs, for the person. Completes when the program has started, with the number of the run in the terminal; the core
/// refuses it in a project that is not trusted (SEC-2).
pub async fn start(
    parts: Parts,
    wanted: Wanted,
    runtime: Arc<dyn Runtime>,
    bell: Bell,
    title: String,
    mut command: ProcessCommand,
) -> Result<u32, ApiError> {
    let (said, heard) = async_channel::unbounded();
    let wakes = bell.clone();
    let session = Session::start(folder(), wanted, said, move || wakes.ring());
    let session = session.map_err(|error| ApiError {
        code: "debugger.cannot-start".into(),
        place: title.clone(),
        message: format!("the debugger has no folder for its session: {error}"),
        expected: "a folder of the temporary files that can be written".into(),
        fix: "free some room on the disk, then debug again".into(),
        source: None,
    })?;
    // What the run has anyway stays, the debugger is one more option.
    let own = command.environment.iter().rev();
    let mut own = own.filter(|variable| variable.name == OPTIONS);
    let options = match own.next() {
        Some(variable) => variable.value.clone().unwrap_or_default(),
        None => env::var(OPTIONS).unwrap_or_default(),
    };
    let environment = session.environment(&options).into_iter();
    command
        .environment
        .extend(environment.map(|(name, value)| EnvironmentVariable::set(name, value)));
    let id = parts.runs.add(title.clone(), session, heard);
    let terminals = parts.host.terminals.clone();
    match terminals.run(title, command).await {
        Ok(run) => {
            parts.runs.runs_in(id, run);
            runtime.spawn(Box::pin(async move {
                // The run is gone too when the terminal does not know it any more.
                let _ = terminals.wait(run).await;
                parts.runs.end(id);
                bell.ring();
            }));
            Ok(run)
        }
        Err(error) => {
            parts.runs.end(id);
            Err(error)
        }
    }
}
