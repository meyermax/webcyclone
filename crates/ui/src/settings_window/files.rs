//! The files of the person that the settings window opens: a file that is not there yet is made first, with comments that
//! say what can be written in it.

use std::path::{Path, PathBuf};

use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, KeymapStore, SettingsLayer,
    api::{BoxFuture, errors::ApiError},
    writes,
};

use crate::{plugin::FIND_ACTION, project::Project};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserFile {
    Keymap,
    Settings,
}

/// The file, there when the future completes: it waits for the disk, so a task does it.
pub(super) fn make(
    project: &Project,
    file: UserFile,
) -> Result<BoxFuture<'static, Result<PathBuf, ApiError>>, ApiError> {
    let path = match file {
        UserFile::Keymap => project.keymap.user_file().map(Path::to_owned),
        UserFile::Settings => project.settings.file(SettingsLayer::User),
    };
    let Some(path) = path else {
        return Err(ErrorCode::SettingsNoFile.error(
            "the files of the user",
            "there is no place for the files of the user",
            "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
            "start the application with WEBCYCLONE_CONFIG_DIR set to a directory",
        ));
    };
    let template = match file {
        UserFile::Keymap => keymap_template(&project.keymap),
        UserFile::Settings => t!("settings_window.settings_template").into_owned(),
    };
    Ok(Box::pin(async move {
        make_file(&path, template).await.map(|()| path)
    }))
}

/// The text of a new keymap file: the example has the keys of Find Action on this platform.
fn keymap_template(keymap: &KeymapStore) -> String {
    let keymap = keymap.keymap();
    let keys = keymap.shortcuts(FIND_ACTION).first();
    let keys = keys.map_or_else(|| "ctrl-shift-a".to_owned(), ToString::to_string);
    t!("settings_window.keymap_template", keys = keys).into_owned()
}

/// Makes a file with its directories unless there is one. Waits for the disk. Tried once: the person waits for the file
/// to open (docs/decisions/0114).
async fn make_file(path: &Path, text: String) -> Result<(), ApiError> {
    let file = path.to_owned();
    let made = writes::write(
        path,
        writes::Place::Data,
        writes::Kind::Whole,
        writes::Patience::Once,
        None,
        move || {
            let made = make_now(&file, &text);
            made.map_err(|error| writes::failed_to_write(writes::Place::Data, &file, error))
        },
    );
    made.await.map_err(|error| {
        let fix = match writes::Failure::found_in(&error) {
            Some(writes::Failure::RefusedToProcess) => writes::refused_once_fix(
                "open the file again in a minute",
                "quit WebCyclone, start it again and open the file again",
            ),
            _ => "allow to write the directory, or make the file yourself".to_owned(),
        };
        ErrorCode::SettingsUnwritableFile.error(
            format!("file {}", path.display()),
            format!("cannot make the file: {error}"),
            "a directory where the file can be made",
            fix,
        )
    })
}

/// One try of [`make_file`].
fn make_now(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(directory) = path.parent() {
        writes::create_dir_all(directory, None)?;
    }
    match writes::create_new(path) {
        Ok(mut created) => {
            std::io::Write::write_all(&mut created, text.as_bytes())?;
            writes::wrote(writes::Place::Data);
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}
