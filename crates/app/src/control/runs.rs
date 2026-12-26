//! `runs.*` and `tests.run` (L13, LG-147, docs/decisions/0212, section 10): what would start is described, the person is asked
//! with every command whole ([`super::asking`]), and it starts only while it still is what they read.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use rust_i18n::t;
use webcyclone_control_api::{
    Handlers, project, question,
    runs::{
        DEFAULT_WAIT, FailedTest, MOST_WAIT, RunsList, RunsListAnswer, RunsStart, RunsStartAnswer,
        RunsStartInput, SavedRun, StartedRun, TestResults, TestsRun, TestsRunInput, refusals, wait,
    },
    table::Spec,
};
use webcyclone_core::api::{
    documents::Documents as _, errors::ApiError, processes::ProcessCommand, secret_files::is_secret,
};
use webcyclone_ui::{
    State,
    editor::runs::{
        by_an_agent::{Described, Tested, Wanted, Went, prepared, tests},
        launch::Desk,
    },
};

use super::{
    asking::{Asking, trusted},
    code::answered,
    inside,
    project::with_documents,
};

/// How often the end of a program is looked for.
const OFTEN: Duration = Duration::from_millis(100);

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.main::<RunsList>(|cx, call, _| {
        let app = with_documents(cx, call)?;
        let list = app.runs.runs.lock().list.clone();
        let launches = app.runs.launches.lock();
        let runs = list.all.iter().map(|run| SavedRun {
            name: run.name.clone(),
            kind: run.kind.id().to_owned(),
            selected: list.selected.as_ref() == Some(&run.name),
            running: launches.of(&run.name).is_some_and(|it| !it.is_over()),
        });
        Ok(RunsListAnswer {
            runs: runs.collect(),
        })
    });
    handlers.long::<RunsStart>(|cx, call, input: RunsStartInput| {
        let method = RunsStart::METHOD.name;
        let wanted = trusted(cx, &call, method).and_then(|(app, asking)| {
            let wait = wait(method, input.wait, DEFAULT_WAIT)?;
            let list = app.runs.runs.lock().list.clone();
            if list.get(&input.name).is_none() {
                let known: Vec<&str> = list.all.iter().map(|run| run.name.as_str()).collect();
                return Err(refusals::no_run(method, &input.name, &known));
            }
            Ok((asking, Wanted::Named(input.name), wait))
        });
        answered(cx, call, wanted, |(asking, wanted, wait)| async move {
            let started = start(&asking, RunsStart::METHOD.name, wanted, wait).await?;
            Ok(RunsStartAnswer { started })
        })
    });
    handlers.long::<TestsRun>(|cx, call, input: TestsRunInput| {
        let method = TestsRun::METHOD.name;
        let wanted = trusted(cx, &call, method).and_then(|(app, asking)| {
            let wait = wait(method, input.wait, MOST_WAIT)?;
            let path = match input.path.as_str() {
                "" => String::new(),
                given => app.paths.name(given)?,
            };
            if !inside::by_name(&path) || is_secret(&path) {
                let outside = webcyclone_control_api::code::refusals::outside_root;
                return Err(outside(method, &input.path));
            }
            // Of an open file the text of the editor is meant, as everywhere.
            let open = app.documents.text(path.clone()).map(|open| open.text);
            Ok((asking, app.paths.clone(), path, open, input.line, wait))
        });
        answered(
            cx,
            call,
            wanted,
            |(asking, paths, path, open, line, wait)| async move {
                let method = TestsRun::METHOD.name;
                if !path.is_empty() && !inside::by_real_path(&paths, &path) {
                    let outside = webcyclone_control_api::code::refusals::outside_root;
                    return Err(outside(method, &path));
                }
                let file = paths.absolute(&path)?;
                let text = match open {
                    Some(text) => Some(text),
                    None if file.is_file() => {
                        let text = std::fs::read(&file).unwrap_or_default();
                        Some(String::from_utf8_lossy(&text).into_owned())
                    }
                    None => None,
                };
                let line = line.and_then(|line| usize::try_from(line).ok());
                let run = tests(&path, text.as_deref(), line);
                let run = run.ok_or_else(|| refusals::no_tests(method, &path))?;
                let started = start(&asking, method, Wanted::Tests(Box::new(run)), wait).await?;
                let first = started.into_iter().next();
                first.ok_or_else(|| project::closed(asking.root()))
            },
        )
    });
}

/// Asks about everything that starts, starts it and waits for its end.
async fn start(
    asking: &Asking,
    method: &'static str,
    wanted: Wanted,
    wait: Duration,
) -> Result<Vec<StartedRun>, ApiError> {
    let desk = desk(asking).await?;
    let list = desk.list();
    if let Wanted::Named(name) = &wanted
        && desk.asks(&list, &wanted)
    {
        return Err(refusals::asks(method, name));
    }
    let agreed = desk.described(&list, &wanted).await?;
    let what = match &wanted {
        Wanted::Named(name) => t!("agent_asks.run", name = name),
        Wanted::Tests(run) => t!("agent_asks.tests", name = run.name),
    };
    let ends = desk.ends(&list, &wanted).into_iter();
    let ends = ends.map(|name| t!("agent_asks.ends", name = name).into_owned());
    let root = desk.parts.root();
    let lines = agreed.iter().flat_map(|program| lines_of(program, &root));
    asking
        .allowed(&what, ends.chain(lines).collect(), None)
        .await?;
    // The windows come in sight now, and what the list says is what it says now.
    let desk = desk_in_sight(asking, &wanted).await?;
    let started = desk.start_as_described(&wanted, &agreed).await?;
    let started = started.ok_or_else(|| question::changed(method, "what would start"))?;
    let runtime = desk.runtime.clone();
    let is_over = async {
        while started
            .iter()
            .any(|id| desk.went(*id).is_some_and(|went| went.ended.is_none()))
        {
            runtime.timer(OFTEN).await;
        }
    };
    futures_lite::future::or(is_over, runtime.timer(wait)).await;
    let went = started.iter().filter_map(|id| desk.went(*id));
    Ok(went.map(told).collect())
}

/// What the start is worked out with; no window moves before the person agreed.
async fn desk(asking: &Asking) -> Result<Desk, ApiError> {
    let root = asking.root().to_owned();
    let found = asking.main.update(move |s, _| {
        let is_open = s.project.as_ref().is_some_and(|it| it.root == root);
        is_open.then(|| webcyclone_ui::editor::runs::desk(s))?
    });
    let found = found.await.ok().flatten();
    found.ok_or_else(|| project::closed(asking.root()))
}

async fn desk_in_sight(asking: &Asking, wanted: &Wanted) -> Result<Desk, ApiError> {
    let (root, wanted): (PathBuf, Wanted) = (asking.root().to_owned(), wanted.clone());
    let found = asking.main.update(move |s, _| {
        let is_open = s.project.as_ref().is_some_and(|it| it.root == root);
        is_open.then(|| prepared(s, &wanted))?
    });
    let found = found.await.ok().flatten();
    found.ok_or_else(|| project::closed(asking.root()))
}

/// A program as the person reads it: the whole command, where it runs, the names of its variables — a value may be a secret,
/// and an agent sees the window —, the script behind it.
fn lines_of(program: &Described, root: &Path) -> Vec<String> {
    let command = &program.command;
    let mut lines = vec![match program.is_a_step {
        true => t!("agent_asks.first", command = words_of(command, root)).into_owned(),
        false => words_of(command, root),
    }];
    if let Some(script) = &program.script {
        lines.push(t!("agent_asks.script", text = script).into_owned());
    }
    if let Some(directory) = &command.directory {
        let own = Path::new(directory).strip_prefix(root);
        let own = own.map_or(directory.as_str(), |own| own.to_str().unwrap_or(directory));
        if !own.is_empty() {
            lines.push(t!("agent_asks.directory", path = own).into_owned());
        }
    }
    if !program.variables.is_empty() {
        let names = program.variables.join(", ");
        lines.push(t!("agent_asks.variables", names = names).into_owned());
    }
    lines
}

/// A command as it is typed into a shell. `<project>` stands for the root at the beginning of a path: the person sees at once
/// what is of the project and what is not.
fn words_of(command: &ProcessCommand, root: &Path) -> String {
    let own = format!("{}/", root.display());
    let words = std::iter::once(&command.program).chain(&command.arguments);
    let words = words.map(|word| match word.strip_prefix(&own) {
        Some(rest) => quoted(&format!("<project>/{rest}")),
        None => quoted(word),
    });
    words.collect::<Vec<_>>().join(" ")
}

fn quoted(word: &str) -> String {
    let is_plain = |sign: char| sign.is_alphanumeric() || "-_./:=@%+,<>".contains(sign);
    match !word.is_empty() && word.chars().all(is_plain) {
        true => word.to_owned(),
        false => format!("'{}'", word.replace('\'', "'\\''")),
    }
}

fn told(went: Went) -> StartedRun {
    StartedRun {
        name: went.name,
        running: went.ended.is_none(),
        code: went.ended.flatten(),
        tests: went.tests.map(results),
    }
}

fn results(tested: Tested) -> TestResults {
    let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    let failures = tested.failures.into_iter().map(|failed| FailedTest {
        file: failed.file,
        names: failed.names,
        line: failed.line,
        message: failed.message,
    });
    TestResults {
        passed: count(tested.passed),
        failed: count(tested.failed),
        ignored: count(tested.ignored),
        stopped: count(tested.stopped),
        running: count(tested.running),
        failures: failures.collect(),
        output: tested.output,
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::processes::EnvironmentVariable;

    use super::*;

    /// L13: the person reads the command as it runs, word by word, where it runs, and the names of its variables without their
    /// values.
    #[test]
    fn l13_lg147_a_program_is_read_whole() {
        let command = ProcessCommand {
            directory: Some("/shop/api".into()),
            environment: vec![EnvironmentVariable::set("TOKEN", "of-the-test")],
            ..ProcessCommand::new(
                "npm",
                ["run", "start it", "it's", "", "/shop/api/a.ts", "/shops/a"],
            )
        };
        let program = Described {
            name: "start".into(),
            is_a_step: false,
            command,
            variables: vec!["TOKEN".into()],
            script: Some("rm -rf dist && node .".into()),
        };
        let lines = lines_of(&program, Path::new("/shop"));
        let command = r"npm run 'start it' 'it'\''s' '' <project>/api/a.ts /shops/a";
        let expected = [
            command,
            "The script: rm -rf dist && node .",
            "In api",
            "With the variables TOKEN",
        ];
        assert_eq!(lines, expected);
        let step = Described {
            is_a_step: true,
            script: None,
            ..program
        };
        let command = command.replace("/api/a.ts", "/a.ts");
        let lines = lines_of(&step, Path::new("/shop/api"));
        assert_eq!(
            lines,
            [&format!("First: {command}"), "With the variables TOKEN"]
        );
    }
}
