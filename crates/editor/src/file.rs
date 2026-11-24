//! Reading a file of the project.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use webcyclone_core::api::errors::ApiError;

use crate::OPEN_FILE;

/// The text of a file. `path` is relative to the root of the project, as in `project.read-directory`.
/// Takes as long as the disk does: not for the main thread.
pub(crate) fn read(project: &Path, path: &str) -> Result<String, ApiError> {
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
    let file = resolve(project, path)?;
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

/// The root of the project itself is a directory, so the empty path is as good as any other here.
fn resolve(project: &Path, path: &str) -> Result<PathBuf, ApiError> {
    let is_name = |name: &str| !matches!(name, "" | "." | "..") && !name.contains('\0');
    // On Windows also what would leave the project: `C:`, `a\..\..`.
    let is_plain = |name: &str| !cfg!(windows) || !name.contains(['\\', ':']);
    if path.is_empty() || path.split('/').all(|name| is_name(name) && is_plain(name)) {
        return Ok(project.join(path));
    }
    Err(failure(
        path,
        "editor.invalid-path",
        "it is not a path in the project".to_owned(),
        "names separated with `/`, without `.` and `..`, relative to the root of the project",
        "correct the path",
    ))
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
