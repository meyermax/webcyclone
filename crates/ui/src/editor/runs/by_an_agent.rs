//! What an agent runs once the person agreed (L13, LG-147, docs/decisions/0212, section 10): a run that has a name, or tests.
//!
//! The person reads every program that will start, as it would start now ([`Desk::described`]). After the answer it is all
//! worked out once more from the list as it is then, and only when nothing of it is another thing does it start, from the
//! same list ([`Desk::start_as_described`]). What the programs themselves do is in files of the project, which an agent
//! writes anyway: the question shows the script of a `package.json`, not more.

use std::path::Path;

use rust_i18n::t;
use webcyclone_core::{
    api::{BoxFuture, errors::ApiError, processes::ProcessCommand},
    run_configurations::{Configuration, Kind, List, Step, Tests, script_of},
    test_runs::{Shows, State},
};

use super::{
    Fills, desk, has_the_window,
    launch::{Desk, Phase, Program, cannot, no_run},
};
use crate::{
    editor::test_runs::{self, runs::How},
    window::State as Window,
};

/// So many runs may wait for one another.
const DEEPEST: usize = 10;
/// So many lines of what tests wrote go to the agent, and so many tests that failed.
const LINES: usize = 200;
const FAILED: usize = 100;
/// The longest text of a failure, in characters.
const LONGEST: usize = 4000;

/// What an agent wants to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// A run of the project, by its name.
    Named(String),
    /// Tests of a file or of a directory, in no list.
    Tests(Box<Configuration>),
}

/// A program that starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Described {
    /// The name of the run it is of.
    pub name: String,
    /// It has to end well before the ones after it start.
    pub is_a_step: bool,
    pub command: ProcessCommand,
    /// The names of the variables that the person gave it: a value may be a secret, and an agent sees the window.
    pub variables: Vec<String>,
    /// What the script of a `package.json` says.
    pub script: Option<String>,
}

/// How a run that was started went.
#[derive(Clone, Debug, PartialEq)]
pub struct Went {
    pub name: String,
    /// `None`: it goes on.
    pub ended: Option<Option<i32>>,
    pub tests: Option<Tested>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tested {
    pub passed: usize,
    pub failed: usize,
    pub ignored: usize,
    /// Neither, when the run was over.
    pub stopped: usize,
    pub running: usize,
    pub failures: Vec<Failed>,
    /// The end of what the program wrote.
    pub output: String,
}

/// A test that failed, or something outside of the tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Failed {
    /// From the root of the project.
    pub file: Option<String>,
    pub names: Vec<String>,
    /// From one, as the framework counts.
    pub line: Option<u32>,
    pub message: String,
}

/// The tests of a file, of a directory or of everything (an empty path); `line` from zero: the test or the suite there. `text` is
/// the one of the file. `None`: the file has no tests.
pub fn tests(path: &str, text: Option<&str>, line: Option<usize>) -> Option<Configuration> {
    let (name, tests) = match text {
        Some(text) => test_runs::tests_in(path, text, line)?,
        None => {
            let name = path.rsplit('/').next().unwrap_or(path).to_owned();
            let tests = Tests {
                path: path.to_owned(),
                ..Tests::default()
            };
            (name, tests)
        }
    };
    Some(Configuration::new(name, Kind::Tests(tests)))
}

/// What the start needs, with the windows that get something of it: they come in sight and leave the keyboard where it is.
pub fn prepared(s: &mut Window, wanted: &Wanted) -> Option<Desk> {
    let desk = desk(s)?;
    let fills = match wanted {
        Wanted::Named(name) => Fills::of(&desk.parts.runs.lock().list, name),
        Wanted::Tests(_) => Fills {
            tests: true,
            run: false,
        },
    };
    if fills.tests {
        test_runs::show_the_window(s);
    }
    if fills.run {
        has_the_window(s);
    }
    Some(desk)
}

impl Desk {
    /// The list as it is now: what is described and what is started come from the same one.
    pub fn list(&self) -> List {
        self.parts.runs.lock().list.clone()
    }

    /// Whether the person has to type something for it.
    pub fn asks(&self, list: &List, wanted: &Wanted) -> bool {
        match wanted {
            Wanted::Named(name) => {
                let started = list.started_by(name).unwrap_or_default();
                started.iter().any(|run| run.asks())
            }
            Wanted::Tests(_) => false,
        }
    }

    /// The runs of the wanted ones that go on and would be ended first.
    pub fn ends(&self, list: &List, wanted: &Wanted) -> Vec<String> {
        let Wanted::Named(name) = wanted else {
            return Vec::new();
        };
        let launches = self.parts.launches.lock();
        let started = list.started_by(name).unwrap_or_default().into_iter();
        let goes_on = |run: &&Configuration| {
            !run.may_repeat && launches.of(&run.name).is_some_and(|it| !it.is_over())
        };
        started
            .filter(goes_on)
            .map(|run| run.name.clone())
            .collect()
    }

    /// Every program that would start, in its order. Reads the disk.
    pub async fn described(
        &self,
        list: &List,
        wanted: &Wanted,
    ) -> Result<Vec<Described>, ApiError> {
        let mut found = Vec::new();
        let all = match wanted {
            Wanted::Tests(run) => vec![&**run],
            Wanted::Named(name) => {
                let all = list.started_by(name).map_err(|gone| no_run(name, &gone))?;
                if let Some(compound) = list.get(name)
                    && matches!(compound.kind, Kind::Compound { .. })
                {
                    self.steps_of(list, compound, 0, &mut found).await?;
                }
                all
            }
        };
        for run in all {
            self.steps_of(list, run, 0, &mut found).await?;
            found.push(self.one(run, false).await?);
        }
        Ok(found)
    }

    fn steps_of<'a>(
        &'a self,
        list: &'a List,
        run: &'a Configuration,
        depth: usize,
        found: &'a mut Vec<Described>,
    ) -> BoxFuture<'a, Result<(), ApiError>> {
        Box::pin(async move {
            if depth >= DEEPEST {
                let message = t!("editor.runs.wrong.circle").into_owned();
                let fix = t!("editor.runs.wrong.fix").into_owned();
                return Err(cannot(&run.name, message, fix));
            }
            for step in &run.before {
                let step = match step {
                    Step::Run(name) => list
                        .get(name)
                        .cloned()
                        .ok_or_else(|| no_run(&run.name, name))?,
                    Step::Script { package, script } => Configuration::of_a_script(package, script),
                };
                self.steps_of(list, &step, depth + 1, found).await?;
                found.push(self.one(&step, true).await?);
            }
            Ok(())
        })
    }

    async fn one(&self, run: &Configuration, is_a_step: bool) -> Result<Described, ApiError> {
        let run = &self.filled(run).await;
        let own = run.environment.iter().map(|(name, _)| name.clone());
        let mut variables: Vec<String> = own.collect();
        let command = match &run.kind {
            Kind::Tests(tests) => {
                let environment = run.environment.clone();
                variables.extend(test_runs::variables(&self.tests));
                test_runs::described(&self.tests, tests.clone(), environment).await?
            }
            Kind::Npm { options, .. } if !options.trim().is_empty() => {
                variables.push(format!("NODE_OPTIONS={}", options.trim()));
                self.command_of(run)?
            }
            _ => self.command_of(run)?,
        };
        let script = match &run.kind {
            Kind::Npm {
                package, script, ..
            } => script_of(&self.parts.root().join(package.trim()), script.trim()),
            _ => None,
        };
        Ok(Described {
            name: run.name.clone(),
            is_a_step,
            command,
            variables,
            script,
        })
    }

    /// Starts it when it still is what was described. `None`: it is another thing by now, and nothing started.
    pub async fn start_as_described(
        &self,
        wanted: &Wanted,
        agreed: &[Described],
    ) -> Result<Option<Vec<u64>>, ApiError> {
        let list = self.list();
        if self.described(&list, wanted).await? != agreed {
            return Ok(None);
        }
        let started = match wanted {
            Wanted::Named(name) => self.start_from(&list, name, How::Run).await?,
            Wanted::Tests(run) => vec![self.start_one(&list, run, How::Run, 0).await?],
        };
        Ok(Some(started))
    }

    /// How a start goes now.
    pub fn went(&self, id: u64) -> Option<Went> {
        let launch = self.parts.launches.get(id)?;
        let ended = match launch.phase {
            Phase::Over(code) => Some(code),
            Phase::Starting | Phase::Running => None,
        };
        let tests = match launch.program {
            Some(Program::Tests(run)) => self.tested(run),
            _ => None,
        };
        Some(Went {
            name: launch.name,
            ended,
            tests,
        })
    }

    fn tested(&self, run: u64) -> Option<Tested> {
        let root = self.parts.root();
        let of_the_project = |file: &Path| {
            let own = file.strip_prefix(&root).unwrap_or(file);
            own.to_string_lossy().into_owned()
        };
        let list = self.tests.runs.lock();
        let run = list.get(run)?;
        let counts = run.results.counts(None);
        let outside = run.results.failures.iter().map(|failure| Failed {
            message: cut(&failure.message),
            ..Failed::default()
        });
        let failed = run.results.failed(Shows::default()).into_iter();
        let failed = failed.filter_map(|at| {
            let node = run.results.node(at)?;
            let messages = node.failures.iter().map(|failure| cut(&failure.message));
            Some(Failed {
                file: Some(of_the_project(&node.file)),
                names: node.names.clone(),
                line: node.line,
                message: messages.collect::<Vec<_>>().join("\n"),
            })
        });
        let lines = &run.output.lines;
        let last = lines.iter().skip(lines.len().saturating_sub(LINES));
        Some(Tested {
            passed: counts.passed,
            failed: counts.failed,
            ignored: counts.ignored,
            stopped: counts.stopped,
            running: counts.running,
            failures: outside.chain(failed).take(FAILED).collect(),
            output: last.map(|line| &**line).collect::<Vec<_>>().join("\n"),
        })
    }
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}
