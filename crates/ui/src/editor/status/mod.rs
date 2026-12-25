//! What the items of the status bar do when they are pressed (U39, ED-155, UI-81, UI-82, UI-84, NV-186,
//! docs/decisions/0191): the line breaks of a file ([`line_breaks`]) or of the files of a directory ([`directory`]), and
//! where the indentation of a file comes from ([`indents`]). The place of the caret opens Go to Line:Column, which is the
//! station of the editor.

pub mod directory;
pub mod indents;
pub mod line_breaks;
#[cfg(test)]
mod tests;

use rune::Tx;
use webcyclone_core::{
    ELEMENT, ELEMENTS,
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::Contribution,
        values::{Value, ValueKind},
    },
};

use super::no_editor;
use crate::window::{Scene, State};

/// The line breaks are the ones of the text in front, or of the selected row of the tree of the project.
const IN_A_TEXT_OR_THE_TREE: &str = "editor || tool-window == project-tree.project";

pub(super) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>, parameters| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(Into::into),
            parameters,
        }
        .into()
    };
    // The status bar runs it wherever the focus is.
    let choose = command(
        line_breaks::CHOOSE,
        "editor.status.commands.choose_line_separator",
        None,
        Vec::new(),
    );
    let of_the_breaks = line_breaks::COMMANDS.map(|(id, title, _)| {
        let rows = [(ELEMENT, ValueKind::Text), (ELEMENTS, ValueKind::Texts)];
        let rows = rows.map(|(name, kind)| Parameter {
            name: name.into(),
            kind,
            required: false,
        });
        command(id, title, Some(IN_A_TEXT_OR_THE_TREE), rows.into())
    });
    let of_the_indents = indents::COMMANDS.map(|(id, title)| command(id, title, None, Vec::new()));
    let all = std::iter::once(choose).chain(of_the_breaks);
    all.chain(of_the_indents).collect()
}

pub(super) fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    // The selected rows of the tree, or the one that has the focus.
    let given = |name: &str| args.iter().find(|argument| argument.name == name);
    let rows = match (given(ELEMENTS), given(ELEMENT)) {
        (
            Some(Argument {
                value: Value::Texts(paths),
                ..
            }),
            _,
        ) => paths.clone(),
        (
            _,
            Some(Argument {
                value: Value::Text(path),
                ..
            }),
        ) => vec![path.clone()],
        _ => Vec::new(),
    };
    let is_done = match line_breaks::of(command) {
        Some(to) if !rows.is_empty() => {
            directory::ask(s, rows, to);
            true
        }
        _ => line_breaks::run(s, command).or_else(|| indents::run(s, command, tx))?,
    };
    Some(is_done.then_some(()).ok_or_else(|| no_editor(command)))
}

/// What came from the background since the last frame.
pub(super) fn poll(s: &mut State) -> bool {
    indents::poll(&mut s.editor, &s.bell) | directory::poll(s)
}

pub const SCENES: &[Scene] = directory::SCENES;
