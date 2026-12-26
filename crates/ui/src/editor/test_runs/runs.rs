//! The runs of tests of a project (R13, R14, docs/decisions/0204): the program of a framework as a process of the plugin
//! `tests`, what it writes and what its reporter says. Whoever knows what to run gives it to [`start`].

use std::{
    collections::VecDeque,
    env,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, Runtime,
    api::{
        errors::ApiError,
        processes::{EnvironmentVariable, ProcessCommand, ProcessOutput},
    },
    debugger::Wanted,
    test_runs::{
        Extra, Folder, Framework, MEASURERS, Package, Part, Report, Results, Scope, arguments,
        coverage::Coverage, measured, settings_near, without_escapes, words,
    },
};

use super::plugin::{ENVIRONMENT, PROCESS, Parts, options_of};
use crate::{
    bell::Bell,
    editor::{code_view::settings::choice, debugger},
};

/// How often what the reporter says is read.
const OFTEN: Duration = Duration::from_millis(80);
/// The most lines of the output that are kept: a program without an end does not eat the memory.
const MOST: usize = 50_000;
/// The most runs that have a tab.
const TABS: usize = 8;
/// What stands for the folder of the results, which is another one for each start.
pub const RESULTS: &str = "<results>";

/// How the tests are run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    #[default]
    Run,
    /// The lines that they go through are counted (R25).
    Cover,
    /// Under the debugger, in a tab of the terminal.
    Debug,
}

/// What runs the tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    /// A process of the plugin.
    Process(u32),
    /// A debugged program, by the number of its run in the terminal.
    Debugged(u32),
}

/// What a debugged run needs of the debugger, as the window had it when the run was asked for.
pub struct Debugging {
    pub parts: debugger::plugin::Parts,
    pub wanted: Wanted,
}

/// What is run.
#[derive(Clone, Debug, PartialEq)]
pub struct What {
    pub framework: Framework,
    pub package: Package,
    pub scope: Scope,
    pub how: How,
    /// The variables of a run that the person set up (R3), besides the ones of the settings.
    pub environment: Vec<(String, String)>,
    pub updates_snapshots: bool,
}

impl What {
    pub fn new(framework: Framework, package: Package, scope: Scope) -> Self {
        Self {
            framework,
            package,
            scope,
            how: How::Run,
            environment: Vec::new(),
            updates_snapshots: false,
        }
    }

    /// What the tab of the run is called. `None`: some tests of several files, which have no name.
    fn title(&self) -> Option<String> {
        let name = |path: &Path| {
            let name = path.file_name();
            name.map(|name| name.to_string_lossy().into_owned())
        };
        match &self.scope {
            Scope::All => name(&self.package.directory),
            Scope::Directory(path) | Scope::File(path) => name(path),
            Scope::Named { names, .. } => {
                let parts = names.last()?.iter().map(|part| match part {
                    Part::Text(text) => text.as_str(),
                    Part::Any => "…",
                });
                Some(parts.collect())
            }
            Scope::Several(_) | Scope::About(_) => None,
        }
    }
}

/// How far a run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Running,
    /// The program ended with a code; without one it was killed.
    Over(Option<i32>),
}

/// The lines that the program wrote.
#[derive(Clone, Debug, Default)]
pub struct Output {
    pub lines: VecDeque<Arc<str>>,
    /// So many of the first ones are gone.
    pub gone: usize,
}

impl Output {
    fn push(&mut self, line: &str) {
        if self.lines.len() == MOST {
            self.lines.pop_front();
            self.gone += 1;
        }
        self.lines.push_back(without_escapes(line).into());
    }
}

/// A run, with a tab in the window.
#[derive(Clone, Debug)]
pub struct Run {
    pub id: u64,
    pub title: String,
    /// What the tab is about: Rerun runs it.
    pub what: What,
    pub results: Results,
    pub output: Output,
    pub phase: Phase,
    program: Option<Program>,
    began: Instant,
    took: Option<Duration>,
    pub coverage: Option<Arc<Coverage>>,
    /// What Playwright made for a person to look at (R24).
    pub report: Option<Arc<Report>>,
    /// It is made again after every change of the files (R23).
    pub repeats: bool,
    /// The person stopped it.
    pub is_stopped: bool,
}

impl Run {
    pub fn is_over(&self) -> bool {
        matches!(self.phase, Phase::Over(_))
    }

    /// How long it runs, or ran.
    pub fn time(&self) -> Duration {
        self.took.unwrap_or_else(|| self.began.elapsed())
    }
}

/// The runs of a project, the oldest first. A clone is the same list.
#[derive(Clone, Default)]
pub struct Runs(Arc<Mutex<List>>);

#[derive(Default)]
pub struct List {
    pub runs: Vec<Run>,
    /// The one that the window shows.
    pub shown: Option<u64>,
    last: u64,
    /// Grows with every change that a person sees.
    pub version: u64,
}

impl List {
    pub fn get(&self, id: u64) -> Option<&Run> {
        self.runs.iter().find(|run| run.id == id)
    }

    pub fn shown(&self) -> Option<&Run> {
        self.get(self.shown?)
    }

    fn change(&mut self, id: u64, change: impl FnOnce(&mut Run)) {
        if let Some(run) = self.runs.iter_mut().find(|run| run.id == id) {
            change(run);
            self.version += 1;
        }
    }

    /// A place for a new run: the tab of the one of the same name, or a new tab. With the program that ran there. A quiet
    /// one is shown where the one before it was.
    fn begin(&mut self, title: String, what: What, is_quiet: bool) -> (u64, Option<Program>) {
        self.last += 1;
        self.version += 1;
        let id = self.last;
        let mut run = Run {
            id,
            title,
            what,
            results: Results::default(),
            output: Output::default(),
            phase: Phase::Starting,
            program: None,
            began: Instant::now(),
            took: None,
            coverage: None,
            report: None,
            repeats: false,
            is_stopped: false,
        };
        let is_same = |before: &Run| {
            before.title == run.title && before.what.package.directory == run.what.package.directory
        };
        let place = self.runs.iter().position(is_same);
        let is_seen = place.is_some_and(|at| self.shown == Some(self.runs[at].id));
        if !is_quiet || is_seen || self.shown.is_none() {
            self.shown = Some(id);
        }
        let Some(at) = place else {
            // The oldest one that is over makes room.
            if self.runs.len() >= TABS
                && let Some(at) = self.runs.iter().position(Run::is_over)
            {
                self.runs.remove(at);
            }
            self.runs.push(run);
            return (id, None);
        };
        let before = &mut self.runs[at];
        run.repeats = before.repeats;
        // What the tests went through stays until it is measured again.
        run.coverage = before.coverage.take();
        let program = before.program.filter(|_| !before.is_over());
        *before = run;
        (id, program)
    }
}

impl Runs {
    pub fn lock(&self) -> MutexGuard<'_, List> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn change(&self, id: u64, change: impl FnOnce(&mut Run)) {
        self.lock().change(id, change);
    }

    pub fn show(&self, id: u64) {
        let mut list = self.lock();
        if list.get(id).is_some() && list.shown != Some(id) {
            list.shown = Some(id);
            list.version += 1;
        }
    }

    /// Takes the tab of a run away; its program, if it still runs.
    pub fn close(&self, id: u64) -> Option<Program> {
        let mut list = self.lock();
        let at = list.runs.iter().position(|run| run.id == id)?;
        let run = list.runs.remove(at);
        if list.shown == Some(id) {
            let next = list.runs.get(at).or(list.runs.last());
            list.shown = next.map(|run| run.id);
        }
        list.version += 1;
        run.program.filter(|_| !run.is_over())
    }

    /// The program of a run that goes on; the run counts as stopped by the person.
    pub fn stop(&self, id: u64) -> Option<Program> {
        let mut program = None;
        self.change(id, |run| {
            if !run.is_over() {
                run.is_stopped = true;
                program = run.program;
            }
        });
        program
    }
}

/// Ends a program; nobody waits for it. The core lets only the plugin that started a program end it, and a debugged one is
/// started by the debugger.
pub fn end(parts: &Parts, debugger: &debugger::plugin::Parts, program: Program) {
    // One that has ended already is what was wanted.
    let _ = match program {
        Program::Process(process) => parts.host.processes.kill(process),
        Program::Debugged(terminal) => debugger.host.terminals.stop(terminal),
    };
}

/// The names of what is run and where it goes.
pub struct Asked {
    /// What Rerun of the tab runs.
    pub what: What,
    /// What runs now, when it is less: the failed tests, the ones whose snapshots are old.
    pub now: Option<What>,
    /// The name of the tab of some tests of several files.
    pub several: String,
    /// Nobody pressed anything: the tab that the person looks at stays (R23).
    pub is_quiet: bool,
}

impl From<What> for Asked {
    fn from(what: What) -> Self {
        Self {
            what,
            now: None,
            several: String::new(),
            is_quiet: false,
        }
    }
}

fn cannot_start(what: &What, message: String, fix: &str) -> ApiError {
    ErrorCode::ProcessesCannotStart.error(
        format!("tests of {}", what.package.directory.display()),
        message,
        "a framework of tests that the project has installed",
        fix,
    )
}

/// The program of a framework in the project, or Node.js in the `PATH` of the shell of the person.
fn program_of(what: &What, root: &Path, path: &str) -> Result<String, ApiError> {
    let found = match what.framework.program() {
        Some(_) => what.package.program(what.framework, root),
        None => env::split_paths(path)
            .map(|directory| directory.join("node"))
            .find(|program| program.is_file()),
    };
    let title = what.framework.title();
    let program = found.ok_or_else(|| {
        cannot_start(
            what,
            format!("{title} is not installed"),
            "install the packages of the project, then run the tests again",
        )
    })?;
    Ok(program.to_string_lossy().into_owned())
}

/// The program that measures the tests of Mocha, by its name and its path: `None` for the frameworks that measure
/// themselves.
fn measurer_of(what: &What, root: &Path) -> Result<Option<(&'static str, String)>, ApiError> {
    if what.how != How::Cover || what.framework != Framework::Mocha {
        return Ok(None);
    }
    let installed = MEASURERS.into_iter().find_map(|name| {
        let program = what.package.installed(name, root)?;
        Some((name, program.to_string_lossy().into_owned()))
    });
    installed.map(Some).ok_or_else(|| {
        cannot_start(
            what,
            "Mocha does not measure the coverage itself, and neither nyc nor c8 is installed"
                .into(),
            "add nyc or c8 to the project, then run the tests again",
        )
    })
}

/// Runs tests in a tab of the window. Completes when the program has started, with the number of the run; what goes on comes
/// into the list. In a project that is not trusted nothing runs (SEC-2).
pub async fn start(
    parts: Parts,
    debugging: Debugging,
    runtime: Arc<dyn Runtime>,
    bell: Bell,
    asked: Asked,
) -> Result<u64, ApiError> {
    let Asked {
        what,
        now,
        several,
        is_quiet,
    } = asked;
    let asked = now.unwrap_or_else(|| what.clone());
    if !parts.host.project.is_trusted() {
        return Err(ErrorCode::ProcessesUntrusted.error(
            format!("tests of {}", what.package.directory.display()),
            "the tests are code of the project, and the project is not trusted",
            "a trusted project",
            "trust the project, then run the tests again",
        ));
    }
    let (command, folder) = whole_command(&parts, &asked).await?;
    let title = what.title().unwrap_or(several);
    let (id, before) = parts.runs.lock().begin(title.clone(), what, is_quiet);
    bell.ring();
    if let Some(program) = before {
        end(&parts, &debugging.parts, program);
    }
    let is_debugged = asked.how == How::Debug;
    let started = match is_debugged {
        true => debug(&debugging, &runtime, &bell, title, command).await,
        false => {
            let process = parts.host.processes.start(PROCESS.into(), command).await;
            process.map(Program::Process)
        }
    };
    let program = match started {
        Ok(program) => program,
        Err(error) => {
            parts.runs.change(id, |run| {
                run.phase = Phase::Over(None);
                run.took = Some(Duration::ZERO);
                run.results.end();
            });
            bell.ring();
            return Err(error);
        }
    };
    let mut is_wanted = false;
    parts.runs.change(id, |run| {
        run.phase = Phase::Running;
        run.program = Some(program);
        is_wanted = !run.is_stopped;
        if is_debugged {
            run.output.push(&t!("editor.tests.window.in_the_terminal"));
        }
    });
    // Its tab was closed, or it was stopped, before it began.
    if !is_wanted {
        end(&parts, &debugging.parts, program);
    }
    let measured = (asked.how == How::Cover).then(|| asked.package.directory.clone());
    let ended = follow_events(&parts, &bell, id, folder, measured);
    runtime.spawn(Box::pin(async move {
        let code = match program {
            Program::Process(process) => follow_output(&parts, &bell, id, process).await,
            Program::Debugged(terminal) => {
                let ended = debugging.parts.host.terminals.wait(terminal).await;
                ended.ok().flatten()
            }
        };
        *ended.code.lock().unwrap_or_else(PoisonError::into_inner) = code;
        ended.is_over.store(true, Ordering::Release);
    }));
    Ok(id)
}

/// The command that runs the tests, and the folder for its results.
async fn whole_command(parts: &Parts, asked: &What) -> Result<(ProcessCommand, Folder), ApiError> {
    let path = parts.user_path.get().await.path.clone();
    let root = parts.root();
    let program = program_of(asked, &root, &path)?;
    let measurer = measurer_of(asked, &root)?;
    let folder = Folder::new().map_err(|error| {
        cannot_start(
            asked,
            format!("the run has no folder for its results: {error}"),
            "free some room on the disk, then run the tests again",
        )
    })?;
    let mut command = command(parts, asked, &folder, program, path);
    if let Some((name, measurer)) = measurer {
        let program = std::mem::replace(&mut command.program, measurer);
        command.arguments = measured(name, &folder.coverage(), &program, command.arguments);
    }
    Ok((command, folder))
}

/// The command as a person reads it before the start: [`RESULTS`] stands for the folder.
pub(super) async fn described(parts: &Parts, asked: &What) -> Result<ProcessCommand, ApiError> {
    let (mut command, folder) = whole_command(parts, asked).await?;
    let own = folder.path().to_string_lossy();
    let put = |text: &mut String| *text = text.replace(&*own, RESULTS);
    command.arguments.iter_mut().for_each(put);
    let values = command.environment.iter_mut();
    values.filter_map(|one| one.value.as_mut()).for_each(put);
    Ok(command)
}

/// Runs the program under the debugger, in a tab of the terminal, where it writes what it writes.
async fn debug(
    debugging: &Debugging,
    runtime: &Arc<dyn Runtime>,
    bell: &Bell,
    title: String,
    command: ProcessCommand,
) -> Result<Program, ApiError> {
    let terminal = debugger::runs::start(
        debugging.parts.clone(),
        debugging.wanted.clone(),
        runtime.clone(),
        bell.clone(),
        title,
        command,
    );
    terminal.await.map(Program::Debugged)
}

fn command(
    parts: &Parts,
    what: &What,
    folder: &Folder,
    program: String,
    path: String,
) -> ProcessCommand {
    let settings = &parts.settings;
    let of_the_file = match &what.scope {
        Scope::File(file) | Scope::Named { file, .. } => Some(file.as_path()),
        Scope::Directory(directory) => Some(directory.as_path()),
        Scope::Several(chosen) => chosen.first().map(|one| one.file.as_path()),
        Scope::About(files) => files.first().map(PathBuf::as_path),
        Scope::All => None,
    };
    let near =
        of_the_file.and_then(|file| settings_near(what.framework, file, &what.package.directory));
    let extra = Extra {
        options: words(&choice(settings, options_of(what.framework))),
        settings: near,
        updates_snapshots: what.updates_snapshots,
        coverage: (what.how == How::Cover).then(|| folder.coverage()),
        is_debugged: what.how == How::Debug,
        has_tsx: what.package.has_tsx,
    };
    let reporter = folder.reporter(what.framework);
    let mut environment = vec![EnvironmentVariable::set("PATH", path)];
    let own = folder.environment().into_iter();
    environment.extend(own.map(|(name, value)| EnvironmentVariable::set(name, value)));
    let of_the_person = choice(settings, ENVIRONMENT);
    environment.extend(words(&of_the_person).iter().filter_map(|word| {
        let (name, value) = word.split_once('=')?;
        Some(EnvironmentVariable::set(name, value))
    }));
    let of_the_run = what.environment.iter();
    environment.extend(of_the_run.map(|(name, value)| EnvironmentVariable::set(name, value)));
    ProcessCommand {
        program,
        arguments: arguments(what.framework, &what.scope, &extra, &reporter),
        directory: Some(what.package.directory.to_string_lossy().into_owned()),
        environment,
        argv0: None,
        terminal: None,
    }
}

/// How the program ended, for the thread that reads the events: it reads the last ones then.
#[derive(Default)]
struct Ended {
    is_over: AtomicBool,
    code: Mutex<Option<i32>>,
}

/// Reads what the reporter says on a thread of its own until the program has ended. `measured`: the directory of a run
/// whose coverage is measured.
fn follow_events(
    parts: &Parts,
    bell: &Bell,
    id: u64,
    folder: Folder,
    measured: Option<PathBuf>,
) -> Arc<Ended> {
    let ended = Arc::new(Ended::default());
    let (runs, bell, heard) = (parts.runs.clone(), bell.clone(), ended.clone());
    let follow = move || {
        let mut reader = folder.reader();
        loop {
            // Asked first: what was written until the end is read once more.
            let is_over = heard.is_over.load(Ordering::Acquire);
            let events = reader.read();
            if !events.is_empty() {
                runs.change(id, |run| {
                    events.into_iter().for_each(|event| run.results.take(event));
                });
                bell.ring();
            }
            if is_over {
                break;
            }
            thread::sleep(OFTEN);
        }
        let coverage =
            measured.and_then(|directory| Coverage::read(&folder.coverage(), &directory));
        let report = folder.take_the_report().map(Arc::new);
        let code = *heard.code.lock().unwrap_or_else(PoisonError::into_inner);
        runs.change(id, |run| {
            run.report = report;
            run.results.end();
            run.took = Some(run.began.elapsed());
            run.phase = Phase::Over(code);
            if let Some(coverage) = coverage {
                run.coverage = Some(Arc::new(coverage));
            }
        });
        bell.ring();
    };
    let thread = thread::Builder::new().name("tests".into()).spawn(follow);
    // Without a thread nothing of the results comes: the output says what the program does.
    if thread.is_err() {
        parts.runs.change(id, |run| run.phase = Phase::Over(None));
    }
    ended
}

/// Reads the output until its end, line by line, and returns the code of the program.
async fn follow_output(parts: &Parts, bell: &Bell, id: u64, process: u32) -> Option<i32> {
    // What the two outputs have of a line that is not whole yet.
    let mut rests = [Vec::new(), Vec::new()];
    loop {
        let read = parts.host.processes.read(process).await;
        let (rest, part) = match read {
            Ok(ProcessOutput::Standard(part)) => (&mut rests[0], part),
            Ok(ProcessOutput::Error(part)) => (&mut rests[1], part),
            Ok(ProcessOutput::Exited(code)) => {
                parts.runs.change(id, |run| {
                    let rests = rests.iter().filter(|rest| !rest.is_empty());
                    rests.for_each(|rest| run.output.push(&String::from_utf8_lossy(rest)));
                });
                return code;
            }
            Err(_) => return None,
        };
        rest.extend(part);
        let Some(end) = rest.iter().rposition(|byte| *byte == b'\n') else {
            continue;
        };
        let after = rest.split_off(end + 1);
        let whole = std::mem::replace(rest, after);
        let whole = String::from_utf8_lossy(&whole).into_owned();
        parts.runs.change(id, |run| {
            whole.lines().for_each(|line| run.output.push(line));
        });
        bell.ring();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn what(scope: Scope) -> What {
        let package = Package {
            directory: "/p/shop".into(),
            frameworks: vec![Framework::Jest],
            has_tsx: false,
        };
        What::new(Framework::Jest, package, scope)
    }

    /// RN-73: a run has the tab of the one of the same name, whose program ends; the oldest one that is over makes room.
    #[test]
    fn r14_rn73_the_tabs_of_the_runs() {
        let runs = Runs::default();
        let begin = |name: &str| {
            let of = what(Scope::File(format!("/p/shop/{name}").into()));
            let title = of.title().unwrap();
            runs.lock().begin(title, of, false)
        };
        let (first, _) = begin("a.test.ts");
        runs.change(first, |run| {
            run.program = Some(Program::Process(7));
            run.phase = Phase::Running;
            run.repeats = true;
        });
        let (again, before) = begin("a.test.ts");
        assert_eq!(before, Some(Program::Process(7)));
        {
            let list = runs.lock();
            assert_eq!((list.runs.len(), list.shown), (1, Some(again)));
            assert!(list.get(first).is_none() && list.shown().unwrap().repeats);
        }
        runs.change(again, |run| run.phase = Phase::Over(Some(0)));
        for number in 0..TABS {
            begin(&format!("{number}.test.ts"));
        }
        let titles: Vec<String> = runs
            .lock()
            .runs
            .iter()
            .map(|run| run.title.clone())
            .collect();
        assert_eq!((titles.len(), titles[0].as_str()), (TABS, "0.test.ts"));
        let last = runs.lock().shown.unwrap();
        assert_eq!(runs.stop(last), None, "it has no program yet");
        assert!(runs.lock().shown().unwrap().is_stopped);
        runs.close(last);
        assert_eq!(runs.lock().shown().unwrap().title, "6.test.ts");
    }

    /// RN-73, RN-82: a run that starts again keeps what was measured until it is measured anew; the program of one that is over is
    /// not stopped: the number may be of another one now.
    #[test]
    fn r14_rn73_what_a_run_leaves_to_the_next_one() {
        let runs = Runs::default();
        let begin = || {
            let of = what(Scope::File("/p/shop/a.test.ts".into()));
            let title = of.title().unwrap();
            runs.lock().begin(title, of, false)
        };
        let (first, _) = begin();
        runs.change(first, |run| {
            run.program = Some(Program::Process(7));
            run.phase = Phase::Over(Some(0));
            run.coverage = Some(Arc::default());
        });
        let (_, before) = begin();
        assert_eq!(before, None);
        assert!(runs.lock().shown().unwrap().coverage.is_some());
    }

    /// RN-68: what a tab is called.
    #[test]
    fn r13_rn68_the_name_of_a_run() {
        let title = |scope| what(scope).title();
        assert_eq!(title(Scope::All).as_deref(), Some("shop"));
        assert_eq!(
            title(Scope::Directory("/p/shop/src".into())).as_deref(),
            Some("src")
        );
        let names = vec![
            vec![Part::Text("Shop".into())],
            vec![Part::Text("adds ".into()), Part::Any],
        ];
        let named = Scope::Named {
            file: "/p/shop/a.ts".into(),
            names,
            is_suite: false,
            line: None,
        };
        assert_eq!(title(named).as_deref(), Some("adds …"));
        assert_eq!(title(Scope::Several(Vec::new())), None);
    }
}
