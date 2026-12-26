//! The window Services in the whole window (R20, docs/decisions/0202), with a terminal and programs that the tests play.

use rune::Runtime;
use webcyclone_core::{
    ELEMENT, ELEMENTS,
    api::{commands::Argument, values::Value},
    run_configurations::{Configuration, Kind},
};

use super::{
    plugin::{EDIT, RESTART, START, STOP, WINDOW},
    rows::Row,
};
use crate::{
    editor::{self, runs::window as configurations, test_runs::tests::with_a_terminal},
    testing::{
        TestProject, click, element_text, focused, headless, open_file, press_keys, settle,
        wait_until,
    },
    tool_windows::{action_key, row_key},
    window::{Done, State},
};

const KEYS: &str = match cfg!(target_os = "macos") {
    true => "cmd-8",
    false => "alt-8",
};

fn command(name: &str, line: &str, folder: &str) -> Configuration {
    Configuration {
        folder: folder.into(),
        ..Configuration::new(name, Kind::Command { line: line.into() })
    }
}

/// The window with three runs, two of them in a folder, and Services open.
fn opened(project: &TestProject) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    open_file(&mut rt, "main.js");
    rt.state.project.as_ref().unwrap().trust.set(true);
    settle(&mut rt, 5);
    rt.update(|s, _| {
        let runs = &s.project.as_ref().unwrap().runs.runs;
        runs.change(|list| {
            list.all.extend([
                command("api", "exec sleep 60", "server"),
                command("db", "exec sleep 61", "server"),
                command("bad", "exit 3", ""),
            ]);
        });
    });
    press_keys(&mut rt, KEYS);
    until_rows(
        &mut rt,
        &["Run Configurations", "server", "api", "db", "bad", "Docker"],
    );
    settle(&mut rt, 5);
    let at = focused(&mut rt);
    assert!(rt.state.shell.places.has_focus(WINDOW), "{at:?}");
    rt
}

/// The rows of the window, without the space before them and the words after them.
fn rows(s: &State) -> Vec<String> {
    let rows = s.tool_windows.rows(WINDOW).into_iter();
    rows.map(|row| row.trim().to_owned()).collect()
}

fn until_rows(rt: &mut Runtime<State>, expected: &[&str]) {
    wait_until(rt, &format!("{expected:?}"), |s| {
        let rows = rows(s);
        let are_they = |(row, expected): (&String, &&str)| row.starts_with(*expected);
        rows.len() == expected.len() && rows.iter().zip(expected).all(are_they)
    });
}

/// Waits until a row says how it goes.
fn until_says(rt: &mut Runtime<State>, row: &Row, words: &str) {
    let key = row_key(WINDOW, &row.id());
    let mut said = String::new();
    for _ in 0..400 {
        settle(rt, 1);
        said = element_text(rt, &key).unwrap_or_default();
        if said.contains(words) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("{row:?} says {said}, not {words}");
}

/// Does a command with rows, as the window gives them.
fn act(rt: &mut Runtime<State>, command: &'static str, rows: &[Row]) {
    let ids: Vec<String> = rows.iter().map(Row::id).collect();
    let args = match ids.as_slice() {
        [id] => vec![Argument::new(ELEMENT, id.clone())],
        _ => vec![
            Argument::new(ELEMENT, ids[0].clone()),
            Argument::new(ELEMENTS, Value::Texts(ids)),
        ],
    };
    rt.update(move |s, tx| {
        let done = editor::run(s, command, args, tx);
        assert!(matches!(done, Done::Did(Ok(()))), "{command}");
    });
    settle(rt, 2);
}

/// How the runs go, as the window has them: `api true` while it runs.
fn running(s: &State) -> Vec<String> {
    let known = s.project.as_ref().unwrap().everything.known();
    let last = known.list.all.iter().filter_map(|run| {
        let launch = known.last(&run.name)?;
        Some(format!("{} {}", run.name, !launch.is_over()))
    });
    last.collect()
}

fn run(name: &str) -> Row {
    Row::Run(name.into())
}

/// RN-35, RN-36: the keys show the window with the runs; several rows, or a folder, start and stop at once, and the tree says how
/// each goes. A run that failed says its code; a program of another plugin has a row of its own and is ended there.
#[test]
fn r20_rn36_several_runs_at_once() {
    let project = TestProject::new()
        .file("main.js", "1;\n")
        .with_plugins(with_a_terminal, |_, _| Default::default());
    let mut rt = opened(&project);
    // As a person does it: the row, then the button in the title of the window.
    click(&mut rt, &row_key(WINDOW, &run("bad").id()));
    settle(&mut rt, 2);
    click(&mut rt, &action_key(WINDOW, START));
    wait_until(&mut rt, "the button starts the row", |s| {
        running(s) == ["bad false"]
    });
    act(&mut rt, START, &[run("api"), run("bad")]);
    wait_until(&mut rt, "one runs, one failed", |s| {
        running(s) == ["api true", "bad false"]
    });
    until_says(&mut rt, &run("bad"), "failed with code 3");
    until_says(&mut rt, &Row::Folder("server".into()), "1 of 2 running");
    act(&mut rt, START, &[Row::Folder("server".into())]);
    wait_until(&mut rt, "the folder runs", |s| {
        running(s) == ["api true", "db true", "bad false"]
    });
    let before = {
        let known = rt.state.project.as_ref().unwrap().everything.known();
        known.last("db").unwrap().id
    };
    act(&mut rt, RESTART, &[run("db")]);
    wait_until(&mut rt, "another start", |s| {
        let known = s.project.as_ref().unwrap().everything.known();
        let last = known.last("db").unwrap();
        last.id > before && !last.is_over() && last.program.is_some()
    });

    // A program of an agent.
    let programs = rt
        .state
        .project
        .as_ref()
        .unwrap()
        .everything
        .programs
        .clone();
    let command = webcyclone_core::api::processes::ProcessCommand::new("/bin/sleep", ["62"]);
    let agent = programs.of("agent");
    let started = webcyclone_core::api::terminals::Terminals::run(&agent, "Claude".into(), command);
    let number = futures_lite::future::block_on(started).unwrap();
    wait_until(&mut rt, "the agent", |s| {
        rows(s).ends_with(&["Agents".to_owned(), "Claude".to_owned()])
    });
    act(&mut rt, STOP, &[Row::Runs, Row::Program(number)]);
    wait_until(&mut rt, "the end of all", |s| {
        let known = s.project.as_ref().unwrap().everything.known();
        let ended = known.programs.iter().all(|program| program.ended.is_some());
        ended && running(s) == ["api false", "db false", "bad false"]
    });
    until_says(&mut rt, &run("api"), "stopped");
    until_says(&mut rt, &Row::Program(number), "stopped");

    let before = focused(&mut rt);
    act(&mut rt, EDIT, &[run("db")]);
    assert!(rt.find(configurations::CARD).is_some());
    settle(&mut rt, 30);
    press_keys(&mut rt, "escape");
    settle(&mut rt, 30);
    assert!(rt.find(configurations::CARD).is_none());
    assert_eq!(focused(&mut rt), before, "the focus is back");
    // Again they hide it: the focus is there.
    press_keys(&mut rt, KEYS);
    wait_until(&mut rt, "the window is hidden", |s| {
        !s.shell.places.is_shown(WINDOW)
    });
}
