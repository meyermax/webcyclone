//! The plugin git hears which files a person made and deleted in the window (G56, GT-204, docs/decisions/0199): it adds
//! them, or asks. The events of the files do not say who made them.

use webcyclone_core::api::{
    commands::{Argument, Command},
    values::Value,
};

use crate::State;

/// Of the plugin git (`crates/builtin/git/src/new_files.rs`).
const MADE: &str = "git.files-made";
const DELETED: &str = "git.files-deleted";
const PATHS: &str = "paths";

pub(in crate::editor) fn made(s: &State, names: Vec<String>) {
    tell(s, MADE, names);
}

pub(in crate::editor) fn deleted(s: &State, names: Vec<String>) {
    tell(s, DELETED, names);
}

/// Nothing in a build without git.
fn tell(s: &State, command: &str, names: Vec<String>) {
    let Some(project) = s.project.as_ref().filter(|_| !names.is_empty()) else {
        return;
    };
    let registry = project.runner.catalog().registry();
    if registry.find::<Command>(command).is_none() {
        return;
    }
    let paths = Argument {
        name: PATHS.into(),
        value: Value::Texts(names),
    };
    project.runner.run_with(command, vec![paths]);
}
