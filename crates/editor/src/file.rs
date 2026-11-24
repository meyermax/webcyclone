//! Reading a file of the project.

use std::{fs, io::ErrorKind};

use webcyclone_core::{LocalProject, api::errors::ApiError};

use crate::OPEN_FILE;

/// The text of a file. `path` is relative to the root of the project, as in `project.read-directory`.
/// Takes as long as the disk does: not for the main thread.
pub(crate) fn read(project: &LocalProject, path: &str) -> Result<String, ApiError> {
    let unreadable = |error: std::io::Error| match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => failure(
            path,
            "editor.file-not-found",
            "there is no such file".to_owned(),
            "the path of a file of the project",
            "correct the path",
        ),
        ErrorKind::IsADirectory => is_directory(path),
        ErrorKind::InvalidData => failure(
            path,
            "editor.not-text",
            "the file is not a text in UTF-8".to_owned(),
            "a text file in UTF-8",
            "open another file",
        ),
        _ => failure(
            path,
            "editor.file-unreadable",
            format!("the file cannot be read: {error}"),
            "a file that can be read",
            "check the permissions of the file",
        ),
    };
    let file = project.resolve(path)?;
    // Opening a pipe or reading a device might never end.
    let kind = fs::metadata(&file).map_err(unreadable)?.file_type();
    if kind.is_dir() {
        return Err(is_directory(path));
    }
    if !kind.is_file() {
        return Err(failure(
            path,
            "editor.not-a-file",
            "it is not a regular file".to_owned(),
            "the path of a regular file",
            "open another file",
        ));
    }
    fs::read_to_string(&file).map_err(unreadable)
}

fn is_directory(path: &str) -> ApiError {
    failure(
        path,
        "editor.is-directory",
        "it is a directory".to_owned(),
        "the path of a file of the project",
        "pass the path of a file",
    )
}

fn failure(path: &str, code: &str, message: String, expected: &str, fix: &str) -> ApiError {
    ApiError {
        code: code.into(),
        place: format!("command {OPEN_FILE}, file `{path}`"),
        message,
        expected: expected.into(),
        fix: fix.into(),
    }
}
