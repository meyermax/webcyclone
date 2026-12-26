//! The one start of everything a person runs (docs/decisions/0201): a run with its steps before it, or the several runs of a
//! compound. A program goes into a tab of the terminal, with the debugger when that is wanted; tests go to the window Tests.
//! Whoever has a program that is no run with a name — an install, an image of Docker — gives it to [`Desk::start_program`].

use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, Runtime,
    api::{
        BoxFuture,
        errors::ApiError,
        processes::{EnvironmentVariable, ProcessCommand},
    },
    run_configurations::{Around, Configuration, Kind, List, PROMPT, Step, Wrong, program_of},
};

use webcyclone_view_api::{BEHIND, OF_A_RUN};

use super::plugin::{MANAGER, NODE, Parts};
use crate::{
    bell::Bell,
    editor::{
        code_view::settings::choice,
        debugger,
        packages::installed::install_of,
        test_runs::{
            self,
            runs::{Debugging, How},
        },
    },
    external_tools::Filling,
    messages::Messages,
};

/// How often tests that a run waits for are asked whether they are over.
const OFTEN: Duration = Duration::from_millis(100);
/// So many starts that are over are kept, for the marks of how a run went the last time.
const KEPT: usize = 50;

/// What runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    /// In the terminal, by the number of its run there.
    Terminal(u32),
    /// The same, started by the debugger.
    Debugged(u32),
    /// In the window Tests, by its number there.
    Tests(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Its steps go on, or its program starts.
    Starting,
    Running,
    /// With the code of the program; without one it was killed, or did not start.
    Over(Option<i32>),
}

/// A start of a run.
#[derive(Clone, Debug)]
pub struct Launch {
    pub id: u64,
    /// The name of the run.
    pub name: String,
    /// The run as it was then: the file in front is in no list.
    pub run: Arc<Configuration>,
    pub how: How,
    pub phase: Phase,
    pub program: Option<Program>,
    /// The person stopped it.
    pub is_stopped: bool,
    pub began: Instant,
}

impl Launch {
    pub fn is_over(&self) -> bool {
        matches!(self.phase, Phase::Over(_))
    }
}

/// The starts of a project, the oldest first. A clone is the same list.
#[derive(Clone, Default)]
pub struct Launches(Arc<Mutex<Started>>);

#[derive(Default)]
pub struct Started {
    all: Vec<Launch>,
    last: u64,
    /// Grows with every change that a person sees.
    pub version: u64,
}

impl Started {
    pub fn all(&self) -> &[Launch] {
        &self.all
    }

    /// What goes on, the last one first.
    pub fn running(&self) -> impl Iterator<Item = &Launch> {
        self.all.iter().rev().filter(|launch| !launch.is_over())
    }

    /// The start whose program has this number in the terminal; `None`: the last one of all.
    pub fn in_the_terminal(&self, number: Option<u32>) -> Option<&Launch> {
        let Some(number) = number else {
            return self.all.last();
        };
        self.all.iter().rev().find(|launch| {
            let own = [Program::Terminal(number), Program::Debugged(number)];
            launch.program.is_some_and(|program| own.contains(&program))
        })
    }

    /// The last start of a run.
    pub fn of(&self, name: &str) -> Option<&Launch> {
        self.all.iter().rev().find(|launch| launch.name == name)
    }

    fn change(&mut self, id: u64, change: impl FnOnce(&mut Launch)) {
        if let Some(launch) = self.all.iter_mut().find(|launch| launch.id == id) {
            change(launch);
            self.version += 1;
        }
    }

    fn begin(&mut self, run: &Configuration, how: How) -> u64 {
        self.last += 1;
        self.version += 1;
        self.all.push(Launch {
            id: self.last,
            name: run.name.clone(),
            run: Arc::new(run.clone()),
            how,
            phase: Phase::Starting,
            program: None,
            is_stopped: false,
            began: Instant::now(),
        });
        if self.all.len() > KEPT
            && let Some(oldest) = self.all.iter().position(Launch::is_over)
        {
            self.all.remove(oldest);
        }
        self.last
    }
}

impl Launches {
    pub fn lock(&self) -> MutexGuard<'_, Started> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, id: u64, change: impl FnOnce(&mut Launch)) {
        self.lock().change(id, change);
    }

    pub(super) fn get(&self, id: u64) -> Option<Launch> {
        self.lock().all.iter().find(|it| it.id == id).cloned()
    }
}

/// Everything that a start needs, off the thread that draws.
#[derive(Clone)]
pub struct Desk {
    pub parts: Parts,
    pub debugger: debugger::plugin::Parts,
    pub tests: test_runs::plugin::Parts,
    pub runtime: Arc<dyn Runtime>,
    pub bell: Bell,
    pub messages: Messages,
    /// What the person typed for `$Prompt$` (RN-19).
    pub prompt: String,
    /// The windows Run and Tests stay where they are: the person looks at the runs in Services (R20).
    pub is_behind: bool,
}

/// Why a run did not start, for the person.
fn cannot(name: &str, message: String, fix: String) -> ApiError {
    ErrorCode::ProcessesCannotStart.error(
        format!("run {name}"),
        message,
        "a run that is whole",
        fix,
    )
}

fn told(name: &str, wrong: &Wrong) -> ApiError {
    let message = match wrong {
        Wrong::Empty("script") => t!("editor.runs.wrong.no_script").into_owned(),
        Wrong::Empty("command") => t!("editor.runs.wrong.no_command").into_owned(),
        Wrong::Empty(_) => t!("editor.runs.wrong.no_file").into_owned(),
        Wrong::Missing(path) => t!("editor.runs.wrong.missing", path = path.display()).into_owned(),
        Wrong::NoProgram => t!("editor.runs.wrong.no_program").into_owned(),
    };
    cannot(name, message, t!("editor.runs.wrong.fix").into_owned())
}

/// Whether a program that ended did what it was started for.
pub(super) fn is_good(code: Option<i32>) -> bool {
    code == Some(0)
}

impl Desk {
    /// Starts a run by its name: its steps one after another, then its program, or the ones of a compound all at once. A run
    /// that goes on already is ended first, unless it may repeat. Completes when everything has started.
    pub async fn start(&self, name: &str, how: How) -> Result<Vec<u64>, ApiError> {
        let list = self.parts.runs.lock().list.clone();
        let all = list.started_by(name).map_err(|gone| {
            let message = t!("editor.runs.wrong.no_run", name = gone).into_owned();
            cannot(name, message, t!("editor.runs.wrong.fix").into_owned())
        })?;
        // The steps of a compound come before all of its runs.
        if let Some(compound) = list.get(name)
            && matches!(compound.kind, Kind::Compound { .. })
        {
            self.steps(&list, compound, 0).await?;
        }
        let mut started = Vec::new();
        for run in all {
            started.push(self.start_one(&list, run, how, 0).await?);
        }
        Ok(started)
    }

    /// Starts a run that is none of the list, such as the file in front (RN-04).
    pub async fn start_unlisted(&self, run: &Configuration, how: How) -> Result<u64, ApiError> {
        let list = self.parts.runs.lock().list.clone();
        let run = list.from_the_template(run.clone());
        self.start_one(&list, &run, how, 0).await
    }

    /// `depth`: how many runs wait for this one. A circle of steps cannot be made in the window, but a file may have one.
    async fn start_one(
        &self,
        list: &List,
        run: &Configuration,
        how: How,
        depth: usize,
    ) -> Result<u64, ApiError> {
        if !run.may_repeat {
            self.end_the_one_before(&run.name).await;
        }
        let id = self.parts.launches.lock().begin(run, how);
        self.bell.ring();
        let started = match self.steps(list, run, depth).await {
            Ok(()) => self.program(run, how).await,
            Err(error) => Err(error),
        };
        self.follow(id, started)
    }

    async fn steps(&self, list: &List, run: &Configuration, depth: usize) -> Result<(), ApiError> {
        const DEEPEST: usize = 10;
        let failed = |step: &str, code: Option<i32>| {
            let message = match code {
                Some(code) => t!("editor.runs.wrong.step", step = step, code = code),
                None => t!("editor.runs.wrong.step_killed", step = step),
            };
            let fix = t!("editor.runs.wrong.step_fix").into_owned();
            cannot(&run.name, message.into_owned(), fix)
        };
        if depth >= DEEPEST {
            let message = t!("editor.runs.wrong.circle").into_owned();
            let fix = t!("editor.runs.wrong.fix").into_owned();
            return Err(cannot(&run.name, message, fix));
        }
        for step in &run.before {
            let step = match step {
                Step::Run(name) => match list.get(name) {
                    Some(step) => step.clone(),
                    None => {
                        let message = t!("editor.runs.wrong.no_run", name = name).into_owned();
                        let fix = t!("editor.runs.wrong.fix").into_owned();
                        return Err(cannot(&run.name, message, fix));
                    }
                },
                Step::Script { package, script } => Configuration::new(
                    script.clone(),
                    Kind::Npm {
                        package: package.clone(),
                        script: script.clone(),
                        arguments: String::new(),
                        options: String::new(),
                    },
                ),
            };
            let started = self.start_a_step(list, &step, depth + 1).await?;
            let code = self.wait(started).await;
            if !is_good(code) {
                return Err(failed(&step.name, code));
            }
        }
        Ok(())
    }

    /// A step may have steps: the type of the future says that it ends somewhere.
    fn start_a_step<'a>(
        &'a self,
        list: &'a List,
        step: &'a Configuration,
        depth: usize,
    ) -> BoxFuture<'a, Result<u64, ApiError>> {
        Box::pin(self.start_one(list, step, How::Run, depth))
    }

    /// The last start of a run ends, if it goes on.
    async fn end_the_one_before(&self, name: &str) {
        let before = self.parts.launches.lock().of(name).cloned();
        if let Some(before) = before.filter(|it| !it.is_over()) {
            self.stop(before.id);
            self.wait(before.id).await;
        }
    }

    /// Starts the program of a run.
    async fn program(&self, run: &Configuration, how: How) -> Result<Program, ApiError> {
        if let Kind::Tests(tests) = &run.kind {
            let started = test_runs::start_configured(
                self.tests.clone(),
                self.debugging(),
                self.runtime.clone(),
                self.bell.clone(),
                (tests.clone(), run.environment.clone(), how),
            );
            return started.await.map(Program::Tests);
        }
        let command = self.command_of(&self.filled(run).await)?;
        self.start_program(run.name.clone(), command, how).await
    }

    /// The run with its macros put in: the file in front, the root of the project, what the person typed.
    async fn filled(&self, run: &Configuration) -> Configuration {
        let mut run = run.clone();
        let mut texts = run.texts_mut();
        if texts.iter().any(|text| text.contains('$')) {
            let filling = Filling::of(&self.parts.host).await;
            for text in &mut texts {
                // What the person typed is not looked through.
                let parts = text.split(PROMPT).map(|part| filling.put_into(part));
                **text = parts.collect::<Vec<_>>().join(&self.prompt);
            }
        }
        run
    }

    /// Reads the disk.
    fn command_of(&self, run: &Configuration) -> Result<ProcessCommand, ApiError> {
        let root = self.parts.root();
        let (node, manager) = (
            choice(&self.parts.settings, NODE),
            choice(&self.parts.settings, MANAGER),
        );
        let manager_of = |directory: &Path| match manager.trim() {
            "" => install_of(directory, &root).manager.program().to_owned(),
            chosen => chosen.to_owned(),
        };
        let around = Around {
            root: &root,
            node: &node,
            manager: &manager_of,
        };
        let mut command = program_of(run, &around).map_err(|wrong| told(&run.name, &wrong))?;
        // It has a tab in the window Run (R5).
        let place = if self.is_behind { BEHIND } else { "1" };
        command
            .environment
            .push(EnvironmentVariable::set(OF_A_RUN, place));
        Ok(command)
    }

    pub(super) fn debugging(&self) -> Debugging {
        Debugging {
            parts: self.debugger.clone(),
            wanted: debugger::wanted(&self.debugger, &self.parts.settings),
        }
    }

    /// Starts a program in a tab of the terminal.
    async fn start_program(
        &self,
        title: String,
        command: ProcessCommand,
        how: How,
    ) -> Result<Program, ApiError> {
        if how != How::Debug {
            let terminals = &self.parts.host.terminals;
            return terminals.run(title, command).await.map(Program::Terminal);
        }
        let Debugging { parts, wanted } = self.debugging();
        let (runtime, bell) = (self.runtime.clone(), self.bell.clone());
        let started = debugger::runs::start(parts, wanted, runtime, bell, title, command);
        started.await.map(Program::Debugged)
    }

    /// Writes down how a start went, and waits for the end of its program.
    fn follow(&self, id: u64, started: Result<Program, ApiError>) -> Result<u64, ApiError> {
        let launches = &self.parts.launches;
        let program = match started {
            Ok(program) => program,
            Err(error) => {
                launches.change(id, |launch| launch.phase = Phase::Over(None));
                self.bell.ring();
                return Err(error);
            }
        };
        let mut is_stopped = false;
        launches.change(id, |launch| {
            launch.program = Some(program);
            launch.phase = Phase::Running;
            is_stopped = launch.is_stopped;
        });
        // It was stopped before it began.
        if is_stopped {
            self.end(program);
        }
        self.bell.ring();
        let desk = self.clone();
        self.runtime.spawn(Box::pin(async move {
            let code = desk.end_of(program).await;
            let launches = &desk.parts.launches;
            launches.change(id, |launch| launch.phase = Phase::Over(code));
            desk.bell.ring();
        }));
        Ok(id)
    }

    /// The code of a program, once it has ended.
    async fn end_of(&self, program: Program) -> Option<i32> {
        let ended = match program {
            Program::Terminal(run) => self.parts.host.terminals.wait(run).await,
            Program::Debugged(run) => self.debugger.host.terminals.wait(run).await,
            Program::Tests(run) => return self.end_of_the_tests(run).await,
        };
        // The run is gone too when the terminal does not know it any more.
        ended.ok().flatten()
    }

    pub(super) async fn end_of_the_tests(&self, run: u64) -> Option<i32> {
        loop {
            {
                let list = self.tests.runs.lock();
                // Its tab was closed, or another run took it.
                let run = list.get(run)?;
                if let test_runs::runs::Phase::Over(code) = run.phase {
                    let has_failed = run.results.counts(None).failed > 0;
                    // A framework may end well with tests that failed.
                    return if has_failed { Some(1) } else { code };
                }
            }
            self.runtime.timer(OFTEN).await;
        }
    }

    /// Waits for the end of a start: the code of its program.
    pub async fn wait(&self, id: u64) -> Option<i32> {
        loop {
            match self.parts.launches.get(id).map(|launch| launch.phase) {
                Some(Phase::Over(code)) => return code,
                None => return None,
                Some(_) => self.runtime.timer(OFTEN).await,
            }
        }
    }

    /// Ends the program of a start; one that has not begun does not.
    pub fn stop(&self, id: u64) {
        let mut program = None;
        self.parts.launches.change(id, |launch| {
            if !launch.is_over() {
                launch.is_stopped = true;
                program = launch.program;
            }
        });
        if let Some(program) = program {
            self.end(program);
        }
        self.bell.ring();
    }

    /// The core lets only the plugin that started a program end it.
    fn end(&self, program: Program) {
        // One that has ended already is what was wanted.
        let _ = match program {
            Program::Terminal(run) => self.parts.host.terminals.stop(run),
            Program::Debugged(run) => self.debugger.host.terminals.stop(run),
            Program::Tests(run) => {
                if let Some(program) = self.tests.runs.stop(run) {
                    test_runs::runs::end(&self.tests, &self.debugger, program);
                }
                Ok(())
            }
        };
    }
}
