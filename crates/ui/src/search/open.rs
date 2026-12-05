//! What choosing a result does (`search-target`): a file and a place in it are opened by the command of the
//! core `editor.open-file`, a command is run.

use gpui_kit::{App, Window};
use webcyclone_core::{
    ContextKeys,
    api::{
        commands::{Argument, Command, Commands as _},
        errors::ApiError,
        search::SearchTarget,
        text::Range,
    },
};

use crate::commands::{self, CommandRunner};

/// The command of the core that opens a file.
pub(crate) const OPEN_FILE: &str = "editor.open-file";

/// The optional parameters of [`OPEN_FILE`] that say where, in the order `commands.wit` names them.
const PLACE: [&str; 4] = ["line", "character", "end-line", "end-character"];

/// Opens a file or a place, or runs a command with arguments. Returns at once; the error says that it
/// could not be started.
pub(crate) fn open_result(target: &SearchTarget, runner: &CommandRunner) -> Result<(), ApiError> {
    match target {
        SearchTarget::File(path) => open_file(runner, path, None),
        SearchTarget::Location(location) => open_file(runner, &location.path, Some(location.range)),
        // A person chose the result (docs/decisions/0084).
        SearchTarget::Command(command) => {
            runner.execute_by_person(command.command.clone(), command.arguments.clone())
        }
    }
}

/// Whether the target is a command without arguments: it runs like an action, where the user was.
pub(crate) fn action_of(target: &SearchTarget) -> Option<&str> {
    match target {
        SearchTarget::Command(command) if command.arguments.is_empty() => Some(&command.command),
        SearchTarget::File(_) | SearchTarget::Location(_) | SearchTarget::Command(_) => None,
    }
}

/// Runs an action in the context the palette was opened in, when the focus is back there.
pub(crate) fn run_action(action: String, context: ContextKeys, window: &mut Window, cx: &mut App) {
    // Still in this keystroke, but when no entity is being updated.
    window.defer(cx, move |window, cx| {
        commands::run(&action, &context, window, cx);
    });
}

/// The place is passed as far as the command takes it: before steps 3 and 9 of stage 2 it takes the path
/// only.
fn open_file(runner: &CommandRunner, path: &str, range: Option<Range>) -> Result<(), ApiError> {
    let mut arguments = vec![Argument::new("path", path)];
    if let Some(range) = range {
        let registry = runner.catalog().registry();
        let parameters: Vec<String> = registry
            .find::<Command>(OPEN_FILE)
            .map(|entry| {
                entry
                    .value
                    .parameters
                    .iter()
                    .map(|it| it.name.clone())
                    .collect()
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
    runner.execute(OPEN_FILE.into(), arguments)
}
