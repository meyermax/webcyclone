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
    ErrorCode, Paths,
    api::{commands::Command, errors::ApiError, manifest::Contribution, themes::ColorRole},
    write_whole, writes,
};
use webcyclone_view_api::Look;

use crate::{editor::own_files::OwnFiles, projects, window::State};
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
                let error = ErrorCode::SettingsUnreadableFile.error(
                    format!("file {name}"),
                    format!("cannot read the file: {error}"),
                    "a file of text in UTF-8",
                    "allow to read the file, or correct it",
                );
                all.errors.push(error);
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

fn edit(s: &State, of_the_project: bool) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let (path, place) = match (of_the_project, &project.user) {
        (true, _) => (
            Paths::project_settings(&project.root).with_file_name(FILE),
            writes::Place::Project,
        ),
        (false, Some(user)) => (user.config_dir().join(FILE), writes::Place::Data),
        (false, None) => {
            return Err(ErrorCode::SettingsNoFile.error(
                "the files of the user",
                "there is no place for the files of the user",
                "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
                "start the application with WEBCYCLONE_CONFIG_DIR set to a directory",
            ));
        }
    };
    let (messages, root) = (project.messages.clone(), project.root.clone());
    let open = s.settings_window.open_file.clone();
    project.runtime.spawn(Box::pin(async move {
        let file = path.clone();
        let written = writes::write(
            &path,
            place,
            writes::Kind::Whole,
            writes::Patience::Once,
            None,
            move || begin(&file),
        );
        match written.await {
            Ok(()) => projects::aside(move || open(&path, Some(&root))),
            Err(error) => messages.command_failed(ErrorCode::SettingsUnwritableFile.error(
                format!("file {}", path.display()),
                format!("cannot write the file: {error}"),
                "a file that can be written",
                "allow to write the file and its directory, or make the file yourself",
            )),
        }
    }));
    Ok(())
}

/// The file with an example, when there is none.
fn begin(path: &std::path::Path) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        writes::create_dir_all(parent, None)?;
    }
    write_whole(
        path,
        &path.with_extension("toml.partial"),
        NEW_FILE.as_bytes(),
    )
}

#[cfg(test)]
mod tests;
