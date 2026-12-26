//! `runs.*` and `tests.run`: the programs of a project that an agent runs when the person agrees (L13, LG-147,
//! docs/decisions/0212, section 10). Only a run that the project has a name for, and tests: there is no method for a command
//! line. The person reads the whole command before each start ([`crate::question`]).

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    errors::invalid_params,
    table::{Effect, Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods},
};

/// How long an answer waits for the end of a program, in seconds, without `wait` and at most.
pub const DEFAULT_WAIT: u32 = 20;
pub const MOST_WAIT: u32 = 300;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunsListInput {}

/// A run that the project has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SavedRun {
    pub name: String,
    /// `node` runs a file, `npm` a script of a package.json, `tests` tests, `command` a line of the shell, `compound` several
    /// of the others.
    pub kind: String,
    /// The one that the button Run of the window starts.
    pub selected: bool,
    /// It goes on now.
    pub running: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RunsListAnswer {
    /// In the order of the window.
    pub runs: Vec<SavedRun>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunsStartInput {
    /// The name of a run of runs.list.
    pub name: String,
    /// How many seconds to wait for the end of it: 20 without it, 0 to 300. A server has none.
    #[serde(default)]
    #[schemars(range(min = 0, max = 300))]
    pub wait: Option<u32>,
}

/// A test that failed, or something that went wrong outside of the tests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FailedTest {
    /// Relative to the root of the project with `/`; absent: it is of no file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The suites and the test, the outermost first.
    pub names: Vec<String>,
    /// From one, as the framework counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub message: String,
}

/// How the tests went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestResults {
    pub passed: u32,
    pub failed: u32,
    pub ignored: u32,
    /// The run was over before them.
    pub stopped: u32,
    /// They go on.
    pub running: u32,
    /// At most 100.
    pub failures: Vec<FailedTest>,
    /// The last 200 lines that the program wrote.
    pub output: String,
}

/// A run that was started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StartedRun {
    pub name: String,
    /// It has not ended yet: it goes on in the window.
    pub running: bool,
    /// The code of its program; absent while it runs, and when it was stopped or did not start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
    /// Of a run of tests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests: Option<TestResults>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RunsStartAnswer {
    /// One, or the ones of a compound.
    pub started: Vec<StartedRun>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestsRunInput {
    /// A file with tests or a directory, relative to the root of the project with `/`, or absolute; empty: all of the tests of
    /// the project.
    #[serde(default)]
    pub path: String,
    /// Only the test or the suite at this line of the file, from zero.
    #[serde(default)]
    pub line: Option<u32>,
    /// How many seconds to wait for the end of them: 300 without it, 0 to 300.
    #[serde(default)]
    #[schemars(range(min = 0, max = 300))]
    pub wait: Option<u32>,
}

/// The time to wait for the end of a program.
pub fn wait(method: &str, given: Option<u32>, usual: u32) -> Result<Duration, ApiError> {
    match given.unwrap_or(usual) {
        wait @ 0..=MOST_WAIT => Ok(Duration::from_secs(wait.into())),
        wait => Err(invalid_params(
            method,
            format!("`wait` is {wait}, not 0 to {MOST_WAIT} seconds"),
        )),
    }
}

/// The refusals of the runs.
pub mod refusals {
    use super::{ApiError, invalid_params};

    /// The project has no run with this name.
    pub fn no_run(method: &str, name: &str, known: &[&str]) -> ApiError {
        let known = match known {
            [] => "it has none".to_owned(),
            known => format!("it has {}", webcyclone_core::quoted_names(known)),
        };
        invalid_params(method, format!("the project has no run {name:?}: {known}"))
    }

    /// The run asks the person for something each time.
    pub fn asks(method: &str, name: &str) -> ApiError {
        invalid_params(
            method,
            format!(
                "the run {name:?} asks the person for a value when it starts: ask them to start it"
            ),
        )
    }

    /// The file has no tests, or the line has none.
    pub fn no_tests(method: &str, path: &str) -> ApiError {
        invalid_params(method, format!("{path:?} has no tests"))
    }
}

const ERRORS: &[ErrorCode] = &[
    ErrorCode::ControlPersonRefused,
    ErrorCode::ControlPersonSilent,
    ErrorCode::ControlChangedMeanwhile,
    ErrorCode::ProjectUntrusted,
    ErrorCode::ProjectOutsideRoot,
    ErrorCode::ProjectInvalidPath,
    ErrorCode::ProjectOpening,
    ErrorCode::ProcessesCannotStart,
];

/// The question, then the end of the program.
const ASKING: Limits = Limits {
    input: 4 * KIB,
    output: 2 * MIB,
    time: Duration::from_secs(600),
};

methods! {
    RunsList(RunsListInput) -> RunsListAnswer {
        name: "runs.list",
        summary: "The runs that the project has a name for: scripts, files, tests, commands.",
        text: "The ones of the window Run/Debug Configurations, also the ones that WebStorm keeps in the project. Give a name \
               to runs.start. The values of the variables of a run are not given. Reading changes nothing.",
        kind: Kind::Read(&[Source::Runs]),
        scope: Scope::Project,
        runs: Runs::Main,
        limits: Limits { input: KIB, output: 256 * KIB, time: Duration::from_secs(2) },
        example: Example {
            input: "{}",
            output: r#"{"runs":[{"name":"dev","kind":"npm","selected":true,"running":false}]}"#,
        },
        errors: &[ErrorCode::ProjectOpening],
        since: "0.13.0",
    }

    RunsStart(RunsStartInput) -> RunsStartAnswer {
        name: "runs.start",
        summary: "Starts a run of the project, after the person agrees in WebCyclone.",
        text: "As the button Run: the run with the programs that stand before it. WebCyclone shows the person every command \
               whole and waits for the answer up to four minutes, each time: tell the person before you call. Nothing \
               starts without it: `control.person-refused`, `control.person-silent`. `control.changed-meanwhile`: a \
               command, a script of a package.json or the run is another one than the person read. The program runs in \
               the window Run, where the person sees and stops it; its output is not given, so run a program whose output \
               you need yourself. A run that goes on already is ended first, unless it may repeat. The answer comes when \
               the program has ended or after `wait` seconds, with `running` then: a server goes on. The project has to \
               be trusted.",
        kind: Kind::Act(&[Effect::Program]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: ASKING,
        example: Example {
            input: r#"{"name":"build","wait":60}"#,
            output: r#"{"started":[{"name":"build","running":false,"code":0}]}"#,
        },
        errors: ERRORS,
        since: "0.13.0",
    }

    TestsRun(TestsRunInput) -> StartedRun {
        name: "tests.run",
        summary: "Runs tests of the project and gives their results, after the person agrees in WebCyclone.",
        text: "Vitest, Jest, Mocha, Playwright or the tests of Node.js, whichever the project has: of a file, of a directory, \
               of the test at a `line` of a file, or all. WebCyclone shows the person the whole command and waits for the \
               answer up to four minutes, each time: tell the person before you call. Nothing starts without it: \
               `control.person-refused`, `control.person-silent`. The results are in the window Tests too. The answer \
               has the tests that failed with their messages, and the end of the output. After `wait` seconds it comes \
               with `running`, and the tests go on in the window. Save the files first: the tests read the disk. The \
               project has to be trusted.",
        kind: Kind::Act(&[Effect::Program]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: ASKING,
        example: Example {
            input: r#"{"path":"src/total.test.ts","line":4}"#,
            output: r#"{"name":"adds","running":false,"code":1,"tests":{"passed":0,"failed":1,"ignored":0,"stopped":0,"running":0,"failures":[{"file":"src/total.test.ts","names":["total","adds"],"line":5,"message":"expected 3 to be 4"}],"output":""}}"#,
        },
        errors: ERRORS,
        since: "0.13.0",
    }
}
