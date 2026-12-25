//! Run, Debug and Modify Run Configuration… (R2, RN-05, docs/decisions/0201) in the menus of the text and of the window Project.
//! The commands are the ones of the plugin `runs`, which adds them to both; only the core knows the name of what runs there,
//! so the items have it, and without a run there they are not shown.

use webcyclone_core::run_configurations::Configuration;

use crate::{
    editor::runs::{self, plugin::does_of},
    window::State,
};

/// The name of the submenu with what is done more rarely.
pub const NAME: &str = "more-run";

pub const COMMANDS: [&str; 4] = [
    runs::plugin::COVER_HERE,
    runs::plugin::MODIFY_HERE,
    runs::plugin::COVER_ROW,
    runs::plugin::MODIFY_ROW,
];

/// The run of a row of the window Project; `files`: the selected paths, each with whether it is a directory.
pub fn of_a_row(files: &[(String, bool)], element: Option<&str>) -> Option<Configuration> {
    let element = element?;
    let row = files.iter().find(|(path, _)| path == element);
    runs::code::of_a_row(element, row.map(|(_, is_directory)| *is_directory))
}

/// The run at the caret of the text in front.
pub fn of_the_text(s: &State) -> Option<Configuration> {
    s.editor.front().and_then(runs::code::at_the_caret)
}

/// Whether a menu about this run has the item of a command.
pub fn is_shown(id: &str, run: Option<&Configuration>) -> bool {
    does_of(id).is_none_or(|does| run.is_some_and(|run| does.fits(&run.kind)))
}

/// What the item of a command says; `None`: it is not one of these.
pub fn title(id: &str, run: Option<&Configuration>) -> Option<String> {
    Some(does_of(id)?.title(&run?.name))
}
