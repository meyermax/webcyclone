//! The window Services (R20, RN-35, RN-36, docs/decisions/0202): the runs of the project, Docker, the agents and the other programs
//! in one tree, with how each goes; several are started and ended at once. The programs themselves stay where they are: in the
//! window Run, in Terminal, in Docker.
//!
//! - [`rows`]: the tree.
//! - [`plugin`]: the window, its commands and their keys.
//!
//! Here is what the window of the project does: the commands, and that the tree follows what goes on.

pub mod plugin;
pub mod rows;

use rune::Tx;
use webcyclone_core::{
    ELEMENT, ELEMENTS,
    api::{commands::Argument, errors::ApiError, terminals::Terminals as _, values::Value},
};

use self::{
    plugin::{DEBUG, EDIT, Parts, RESTART, SHOW, START, STOP, WINDOW},
    rows::Row,
};
use super::{
    docker,
    runs::{self, launch::Program, window},
    test_runs::{self, runs::How},
};
use crate::window::State;

#[cfg(all(test, unix))]
mod tests;

/// Brings the tab of a program of the terminal to the front, and the name of its number.
const SHOW_A_TAB: &str = "terminal.show-run";
const RUN: &str = "run";

/// What the window keeps: the versions of what the tree showed last.
#[derive(Default)]
pub struct InWindow {
    seen: (u64, u64, u64),
}

fn parts(s: &State) -> Option<&Parts> {
    s.project.as_ref().map(|project| &project.everything)
}

/// The tree is asked for again when a run, a start or a program of the terminal changed. The rows of Docker come with its own
/// refresh.
pub fn poll(s: &mut State) -> bool {
    let Some(parts) = parts(s) else {
        return false;
    };
    let now = (
        parts.runs.runs.lock().version,
        parts.runs.launches.lock().version,
        parts.programs.version(),
    );
    if s.editor.parts.services.seen != now {
        // A window that nobody asked for yet is not there.
        let _ = parts.host.tool_windows.refresh(WINDOW.into(), None);
        s.editor.parts.services.seen = now;
    }
    false
}

/// The rows of a command: all the selected ones, or the one it names.
fn rows_of(args: &[Argument]) -> Vec<Row> {
    let value = |name: &str| {
        let argument = args.iter().find(|argument| argument.name == name);
        argument.map(|argument| &argument.value)
    };
    match (value(ELEMENTS), value(ELEMENT)) {
        (Some(Value::Texts(all)), _) if !all.is_empty() => {
            all.iter().filter_map(|id| Row::of(id)).collect()
        }
        (_, Some(Value::Text(id))) => Row::of(id).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Does a command of the plugin; `None`: it is not one of them.
pub fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    _: &mut Tx,
) -> Option<Result<(), ApiError>> {
    if !plugin::is_window_command(command) {
        return None;
    }
    let parts = parts(s)?.clone();
    let known = parts.known();
    let rows = rows_of(args);
    if command == SHOW {
        if let Some(row) = rows.first() {
            show(s, &parts, row);
        }
        return Some(Ok(()));
    }
    if command == EDIT {
        let run = rows.iter().find_map(|row| match row {
            Row::Run(name) => known.list.get(name).cloned(),
            _ => None,
        });
        window::open(s, run);
        return Some(Ok(()));
    }
    for row in known.each(&rows) {
        match (&row, command) {
            (Row::Run(name), START | RESTART) => runs::start(s, name, How::Run),
            (Row::Run(name), DEBUG) => runs::start(s, name, How::Debug),
            (Row::Launch(id), START | RESTART | DEBUG) => {
                let launch = known.launches.iter().find(|launch| launch.id == *id);
                if let Some(launch) = launch {
                    let how = match command {
                        DEBUG => How::Debug,
                        _ => launch.how,
                    };
                    runs::again(s, launch, how);
                }
            }
            (Row::Run(_) | Row::Launch(_), STOP) => {
                if let Some(desk) = runs::desk(s) {
                    known.running(&row).into_iter().for_each(|id| desk.stop(id));
                }
            }
            (Row::Program(number), STOP) => {
                let mut programs = known.programs.iter();
                let owner = programs.find(|program| program.run == *number);
                let owner = owner.and_then(|program| program.owner.as_deref());
                // The core lets only the plugin that started a program end it.
                let service = match owner {
                    Some(owner) => parts.programs.of(owner),
                    None => parts.programs.clone(),
                };
                if let Err(error) = service.stop(*number) {
                    crate::shell::said(s, error);
                }
            }
            (Row::OfDocker(thing), START | STOP | RESTART) => {
                let command = match command {
                    START => docker::plugin::START,
                    STOP => docker::plugin::STOP,
                    _ => docker::plugin::RESTART,
                };
                ask_docker(s, command, thing);
            }
            _ => {}
        }
    }
    Some(Ok(()))
}

fn ask_docker(s: &State, command: &str, thing: &str) {
    if let Some(project) = &s.project {
        let args = vec![Argument::new(docker::plugin::ELEMENT, thing)];
        project.runner.run_with(command, args);
    }
}

/// Shows where the output of a row is: its tab of the terminal, the window Tests, the log of a container. A run that was not
/// started yet has none.
fn show(s: &mut State, parts: &Parts, row: &Row) {
    let program = {
        let launches = parts.runs.launches.lock();
        let launch = match row {
            Row::Run(name) => launches.of(name),
            Row::Launch(id) => launches.all().iter().find(|launch| launch.id == *id),
            _ => None,
        };
        launch.and_then(|launch| launch.program)
    };
    let program = match row {
        Row::Program(number) => Some(Program::Terminal(*number)),
        Row::OfDocker(thing) => return ask_docker(s, docker::plugin::SHOW_LOG, thing),
        _ => program,
    };
    match program {
        Some(Program::Terminal(number) | Program::Debugged(number)) => {
            if let Some(project) = &s.project {
                let args = vec![Argument::new(RUN, i64::from(number))];
                project.runner.run_with(SHOW_A_TAB, args);
            }
        }
        Some(Program::Tests(run)) => {
            if let Some(project) = &s.project {
                project.tests.runs.show(run);
            }
            test_runs::show_the_window(s);
        }
        None => {}
    }
}
