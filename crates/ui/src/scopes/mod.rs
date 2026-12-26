//! Scopes (U50, NV-187, UI-180, docs/decisions/0193): sets of files with a name of the person's own. Find in Files looks
//! in one, the window TODO shows the notes of one, Inspect Code the problems, and a scope with a color gives it to its
//! files in the window Project and to their tabs.
//!
//! They are written in a file ([`file`]): of the person, for every project, and of a project, for everybody who works on
//! it. The one of the project stands for the one of the person with its name.

pub mod file;

use std::{fs, io, path::PathBuf, sync::Arc};

use rune::Color;
use webcyclone_core::{
    Paths,
    api::{commands::Command, errors::ApiError, manifest::Contribution, themes::ColorRole},
    writes,
};
use webcyclone_view_api::Look;

use crate::{
    editor::own_files::{self, OwnFiles},
    window::State,
};
use file::{FILE, NEW_FILE, Read, Scope};

/// Opens the scopes of the person; made with an example when there is no file.
pub const EDIT: &str = "editor.edit-scopes";
/// The same for the ones of the project.
pub const EDIT_OF_THE_PROJECT: &str = "editor.edit-scopes-of-the-project";

/// How much of its color a file has as a background.
const TINT: f32 = 0.12;

/// Every scope there is, in the order of the files.
pub type Scopes = Arc<Vec<Arc<Scope>>>;

/// What is kept for the window.
#[derive(Default)]
pub struct InWindow {
    all: Scopes,
    files: OwnFiles<Read>,
    errors: Vec<ApiError>,
}

impl InWindow {
    pub fn all(&self) -> &Scopes {
        &self.all
    }

    pub fn find(&self, name: &str) -> Option<&Arc<Scope>> {
        find(&self.all, name)
    }
}

pub fn find<'a>(scopes: &'a [Arc<Scope>], name: &str) -> Option<&'a Arc<Scope>> {
    scopes.iter().find(|scope| scope.name == name)
}

pub fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters: Vec::new(),
        })
    };
    vec![
        command(EDIT, "editor.scopes.commands.edit"),
        command(
            EDIT_OF_THE_PROJECT,
            "editor.scopes.commands.edit_of_the_project",
        ),
    ]
}

/// The background of a file by its scopes, faint; `None`: no scope with a color has it. A directory has the color of a
/// scope that has everything in it.
pub fn background(s: &State, path: &str, is_directory: bool) -> Option<Color> {
    let scopes = &s.editor.parts.scopes.all;
    let role = match is_directory {
        // The root of the project is no directory of it.
        true if path.is_empty() => None,
        true => color_of(scopes, &format!("{path}/")),
        false => color_of(scopes, path),
    }?;
    Some(tint(&s.look, role))
}

fn color_of(scopes: &[Arc<Scope>], path: &str) -> Option<ColorRole> {
    let mut colored = scopes
        .iter()
        .filter_map(|scope| Some((scope, scope.color?)));
    colored
        .find(|(scope, _)| scope.has(path))
        .map(|(_, color)| color)
}

fn tint(look: &Look, role: ColorRole) -> Color {
    look.color(role).alpha(TINT)
}

pub fn run(s: &mut State, command: &str) -> Option<Result<(), ApiError>> {
    match command {
        EDIT | EDIT_OF_THE_PROJECT => Some(edit(s, command == EDIT_OF_THE_PROJECT)),
        _ => None,
    }
}

/// The start of a frame: the files are read as soon as the window has a project, and again when they change.
pub fn poll(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let own = &mut s.editor.parts.scopes;
    if !own.files.is_watched() {
        let of_the_project = Paths::project_settings(&project.root).with_file_name(FILE);
        let of_the_person = project
            .user
            .as_ref()
            .map(|user| user.config_dir().join(FILE));
        // The one of the project first: it wins.
        let paths = [Some(of_the_project), of_the_person];
        let paths = paths.into_iter().flatten().collect();
        own.files.watch(paths, read, &project.runtime, &s.bell);
    }
    let Some(read) = own.files.news() else {
        return false;
    };
    let messages = &project.messages;
    messages.withdraw(std::mem::take(&mut own.errors));
    messages.not_used(read.errors.clone());
    own.errors = read.errors;
    own.all = Arc::new(read.scopes.into_iter().map(Arc::new).collect());
    true
}

fn read(paths: &[PathBuf]) -> Read {
    let mut all = Read::default();
    for path in paths {
        let name = path.display().to_string();
        let read = match fs::read_to_string(path) {
            Ok(text) => file::parse(&text, &name),
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                all.errors.push(own_files::unreadable(&name, &error));
                continue;
            }
        };
        all.errors.extend(read.errors);
        for scope in read.scopes {
            if !all.scopes.iter().any(|it| it.name == scope.name) {
                all.scopes.push(scope);
            }
        }
    }
    all
}

fn edit(s: &mut State, of_the_project: bool) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    match of_the_project {
        true => {
            let path = Paths::project_settings(&project.root).with_file_name(FILE);
            own_files::open(s, path, writes::Place::Project, NEW_FILE);
            Ok(())
        }
        false => own_files::open_of_the_person(s, FILE, NEW_FILE),
    }
}

#[cfg(test)]
mod tests;
