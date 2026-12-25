//! The tests before a commit (G40, RN-81, docs/decisions/0201): the ones that its files have to do with, or the run that the
//! person chose for it. `source::prepared` asks, with the other steps of a commit, and says what was found.

use rust_i18n::t;
use webcyclone_core::test_runs::Shows;

use super::{
    launch::{Desk, Program, is_good},
    plugin::BEFORE_A_COMMIT,
};
use crate::editor::{
    code_view::settings::choice,
    test_runs::{self, runs::How},
};

/// More failed tests than this say nothing new.
const MOST: usize = 20;

/// What keeps the commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    /// Of the project; empty: it is about no file.
    pub path: String,
    /// From one; 0: the whole file.
    pub line: usize,
    pub says: String,
}

impl Failed {
    fn of_no_file(says: String) -> Self {
        Self {
            path: String::new(),
            line: 0,
            says,
        }
    }
}

impl Desk {
    /// Runs what is to be run before the commit of these files of the project, and waits for the end of it.
    pub async fn check(&self, files: &[String]) -> Vec<Failed> {
        let chosen = choice(&self.parts.settings, BEFORE_A_COMMIT);
        let mut failed = match chosen.trim() {
            "" => self.check_with_the_tests(files).await,
            name => self.check_with(name).await,
        };
        failed.truncate(MOST);
        failed
    }

    async fn check_with(&self, name: &str) -> Vec<Failed> {
        let started = match self.start(name, How::Run).await {
            Ok(started) => started,
            Err(error) => return vec![Failed::of_no_file(error.message)],
        };
        let mut failed = Vec::new();
        for id in started {
            let code = self.wait(id).await;
            let launch = self.parts.launches.get(id);
            let (name, program) = launch.map_or_else(
                || (name.to_owned(), None),
                |launch| (launch.name, launch.program),
            );
            match program {
                Some(Program::Tests(run)) => failed.extend(self.failed_of(run, code)),
                _ if is_good(code) => {}
                _ => failed.push(Failed::of_no_file(ended(&name, code))),
            }
        }
        failed
    }

    /// The runs of the packages go one after another: each takes all of the computer.
    async fn check_with_the_tests(&self, files: &[String]) -> Vec<Failed> {
        let mut failed = Vec::new();
        for asked in test_runs::about(&self.tests, files) {
            let started = test_runs::runs::start(
                self.tests.clone(),
                self.debugging(),
                self.runtime.clone(),
                self.bell.clone(),
                asked,
            );
            match started.await {
                Ok(run) => {
                    let code = self.end_of_the_tests(run).await;
                    failed.extend(self.failed_of(run, code));
                }
                Err(error) => failed.push(Failed::of_no_file(error.message)),
            }
        }
        failed
    }

    /// The tests of a run that failed; without one the run itself, when it did not end well.
    fn failed_of(&self, run: u64, code: Option<i32>) -> Vec<Failed> {
        let root = self.tests.root();
        let list = self.tests.runs.lock();
        let run = list.get(run);
        let failed: Vec<Failed> = run
            .into_iter()
            .flat_map(|run| {
                let failed = run.results.failed(Shows::default()).into_iter();
                failed.filter_map(move |at| run.results.node(at))
            })
            .map(|test| {
                let path = test.file.strip_prefix(&root).unwrap_or(&test.file);
                Failed {
                    path: path.to_string_lossy().into_owned(),
                    line: test.line.unwrap_or_default() as usize,
                    says: test.names.join(" › "),
                }
            })
            .collect();
        if !failed.is_empty() || is_good(code) {
            return failed;
        }
        let title = match run {
            Some(run) => run.title.clone(),
            None => t!("editor.tests.of_the_commit").into_owned(),
        };
        vec![Failed::of_no_file(ended(&title, code))]
    }
}

/// How a program ended that did not end well.
fn ended(name: &str, code: Option<i32>) -> String {
    match code {
        Some(code) => t!("editor.runs.wrong.ended", name = name, code = code),
        None => t!("editor.runs.wrong.killed", name = name),
    }
    .into_owned()
}
