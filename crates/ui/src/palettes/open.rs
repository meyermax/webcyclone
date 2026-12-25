//! What choosing a result does (`search-target`): a file and a place in it are opened by the command of the editor
//! `editor.open-file` — the seam of the station R3, called through the registry by its id, as `main` did —, a command
//! is run (`main`: `crates/ui/src/search/open.rs`).

use webcyclone_core::api::{
    commands::{Argument, Command},
    errors::ApiError,
    search::SearchTarget,
    text::{Position, Range},
};

use crate::commands::CommandRunner;

/// The command of the editor that opens a file.
pub const OPEN_FILE: &str = "editor.open-file";

/// The optional parameters of [`OPEN_FILE`] that say where, in the order `commands.wit` names them.
const PLACE: [&str; 4] = ["line", "character", "end-line", "end-character"];

/// Opens a file or a place, or runs a command with arguments. Returns at once; the error says that it could not be
/// started.
pub fn open_result(target: &SearchTarget, runner: &CommandRunner) -> Result<(), ApiError> {
    match target {
        SearchTarget::File(path) => open_file(runner, path, None),
        SearchTarget::Location(location) => {
            open_range(runner, &location.path, Some(location.range))
        }
        // A person chose the result (docs/decisions/0084).
        SearchTarget::Command(command) => {
            runner.execute_by_person(command.command.clone(), command.arguments.clone())
        }
    }
}

/// Whether the target is a command without arguments: it runs like an action, where the person was.
pub fn action_of(target: &SearchTarget) -> Option<&str> {
    match target {
        SearchTarget::Command(command) if command.arguments.is_empty() => Some(&command.command),
        SearchTarget::File(_) | SearchTarget::Location(_) | SearchTarget::Command(_) => None,
    }
}

/// Opens a file with the caret at a place.
pub fn open_file(
    runner: &CommandRunner,
    path: &str,
    place: Option<Position>,
) -> Result<(), ApiError> {
    runner.execute_by_person(OPEN_FILE.into(), open_arguments(runner, path, place))
}

/// The arguments of [`OPEN_FILE`] for a file with the caret at a place.
pub(crate) fn open_arguments(
    runner: &CommandRunner,
    path: &str,
    place: Option<Position>,
) -> Vec<Argument> {
    let range = place.map(|place| Range {
        start: place,
        end: place,
    });
    arguments_of(runner, path, range)
}

fn open_range(runner: &CommandRunner, path: &str, range: Option<Range>) -> Result<(), ApiError> {
    runner.execute_by_person(OPEN_FILE.into(), arguments_of(runner, path, range))
}

/// The place is passed as far as the command takes it: the parameters of the command in the registry say.
fn arguments_of(runner: &CommandRunner, path: &str, range: Option<Range>) -> Vec<Argument> {
    let mut arguments = vec![Argument::new("path", path)];
    if let Some(range) = range {
        let registry = runner.catalog().registry();
        let parameters: Vec<String> = registry
            .find::<Command>(OPEN_FILE)
            .map(|entry| {
                let parameters = entry.value.parameters.iter();
                parameters.map(|parameter| parameter.name.clone()).collect()
            })
            .unwrap_or_default();
        let values = [
            range.start.line,
            range.start.character,
            range.end.line,
            range.end.character,
        ];
        // Each of them needs the ones before it.
        let taken = PLACE.into_iter().zip(values);
        for (name, value) in taken.take_while(|(name, _)| parameters.iter().any(|it| it == name)) {
            arguments.push(Argument::new(name, i64::from(value)));
        }
    }
    arguments
}
