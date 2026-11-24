//! The open project on the disk: the service `project` of the host.
//!
//! A directory is read by a task of its own on the [`Runtime`], so whoever asks only waits for a
//! message (AR-4). Why this way, and what happens with symbolic links: `docs/decisions/0012`.

use std::{
    fs, io,
    path::{self, Component, Path, PathBuf},
    sync::Arc,
};

use crate::{
    api::{
        BoxFuture,
        errors::ApiError,
        project::{DirectoryEntry, EntryKind, Project},
    },
    error::ErrorCode,
    runtime::Runtime,
};

/// A project in a directory of the file system. Nothing is cached: every answer is what the disk has
/// at that moment.
pub struct LocalProject {
    root: PathBuf,
    runtime: Arc<dyn Runtime>,
}

impl LocalProject {
    /// The project in `root`; a relative path is relative to the current directory. Does not look at
    /// the disk: whether the directory exists, the first reading of it tells.
    pub fn new(root: &Path, runtime: Arc<dyn Runtime>) -> Result<Self, ApiError> {
        let absolute = path::absolute(root).map_err(|error| {
            ErrorCode::ProjectInvalidRoot.error(
                format!("project `{}`", root.display()),
                format!("there is no absolute path for it: {error}"),
                "the path of a directory",
                "give the absolute path of the project directory",
            )
        })?;
        Ok(Self {
            // Without a slash at the end.
            root: absolute.components().collect(),
            runtime,
        })
    }

    /// The absolute path of a file or a directory that is named the way the API names it
    /// (`project.wit`). Does not look at the disk.
    pub fn resolve(&self, path: &str) -> Result<PathBuf, ApiError> {
        let mut resolved = self.root.clone();
        if path.is_empty() {
            return Ok(resolved);
        }
        for name in path.split('/') {
            if is_name(name) {
                resolved.push(name);
            } else if leaves_the_root(path) {
                return Err(ErrorCode::ProjectOutsideRoot.error(
                    self.place(path),
                    "the path leads out of the project",
                    "a path relative to the root of the project",
                    "pass the path of something inside the project",
                ));
            } else {
                return Err(ErrorCode::ProjectInvalidPath.error(
                    self.place(path),
                    format!("`{}` is not a name", name.escape_debug()),
                    "names joined with `/`, without `.` and `..`; the root is the empty string",
                    "join the names of the entries the project gave",
                ));
            }
        }
        Ok(resolved)
    }

    /// `project /work/app, path src/lib`
    fn place(&self, path: &str) -> String {
        let root = self.root.display();
        match path {
            "" => format!("project {root}, the root"),
            path => format!("project {root}, path {path}"),
        }
    }

    fn read_error(&self, path: &str, error: &io::Error) -> ApiError {
        let place = self.place(path);
        match error.kind() {
            io::ErrorKind::NotFound => ErrorCode::ProjectNotFound.error(
                place,
                "there is no such directory",
                "a directory that exists",
                "read the parent directory again: the directory was removed or renamed",
            ),
            io::ErrorKind::NotADirectory => ErrorCode::ProjectNotADirectory.error(
                place,
                "it is not a directory",
                "a directory",
                "read the parent directory again and pass an entry of the kind `directory`",
            ),
            io::ErrorKind::PermissionDenied => ErrorCode::ProjectAccessDenied.error(
                place,
                format!("the system does not let the application read it: {error}"),
                "a directory the user may read",
                "give the user or the application the permission to read the directory",
            ),
            _ => ErrorCode::ProjectUnreadable.error(
                place,
                format!("the system cannot read it: {error}"),
                "a directory that can be read",
                "check the disk or the network the directory is on, then repeat",
            ),
        }
    }
}

impl Project for LocalProject {
    fn root(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }

    fn read_directory(&self, path: String) -> BoxFuture<'_, Result<Vec<DirectoryEntry>, ApiError>> {
        Box::pin(async move {
            let directory = self.resolve(&path)?;
            let (result, receiver) = async_channel::bounded(1);
            self.runtime.spawn(Box::pin(async move {
                let entries = list(&directory, || !result.is_closed());
                // Whoever asked may be gone.
                let _ = result.try_send(entries);
            }));
            match receiver.recv().await {
                Ok(entries) => entries.map_err(|error| self.read_error(&path, &error)),
                Err(_) => Err(ErrorCode::CallCancelled.error(
                    self.place(&path),
                    "the reading was cancelled before it ended",
                    "a runtime that runs its tasks to the end",
                    "repeat the call; nothing to do if the application is quitting",
                )),
            }
        })
    }
}

/// Whether it is the name of one entry of a directory. A part of a path, such as `..`, or on Windows
/// `C:` and `a\b`, would change the directory.
fn is_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    let first = components.next();
    let is_one = matches!(first, Some(Component::Normal(first)) if first == name);
    is_one && components.next().is_none() && !name.contains('\0')
}

/// Whether a path that is not valid is an absolute one or climbs above the root.
fn leaves_the_root(path: &str) -> bool {
    let mut depth = 0_usize;
    for name in path.split(path::is_separator) {
        match name {
            "" | "." => {}
            ".." => match depth.checked_sub(1) {
                Some(parent) => depth = parent,
                None => return true,
            },
            _ => depth += 1,
        }
    }
    // Has a root or, on Windows, a drive.
    let first = Path::new(path).components().next();
    matches!(first, Some(Component::RootDir | Component::Prefix(_)))
}

/// The entries of a directory; stops early, with some of them, when they are not needed any more.
fn list(directory: &Path, is_needed: impl Fn() -> bool) -> io::Result<Vec<DirectoryEntry>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(directory)? {
        if !is_needed() {
            break;
        }
        entries.extend(describe(&entry?));
    }
    Ok(entries)
}

/// `None` if the name is not Unicode.
fn describe(entry: &fs::DirEntry) -> Option<DirectoryEntry> {
    let name = entry.file_name().into_string().ok()?;
    let mut file_type = entry.file_type();
    let symbolic_link = file_type.as_ref().is_ok_and(fs::FileType::is_symlink);
    if symbolic_link {
        // Follows the link. An error means that it leads nowhere.
        file_type = fs::metadata(entry.path()).map(|target| target.file_type());
    }
    let kind = match file_type {
        Ok(file_type) if file_type.is_dir() => EntryKind::Directory,
        Ok(file_type) if file_type.is_file() => EntryKind::File,
        _ => EntryKind::Other,
    };
    Some(DirectoryEntry {
        name,
        kind,
        symbolic_link,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory that takes long is not read for nobody.
    #[test]
    fn ar4_a_reading_nobody_waits_for_stops() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(list(directory, || true).unwrap().len() > 1);
        assert_eq!(list(directory, || false).unwrap(), []);

        let asked = std::cell::Cell::new(0);
        let one = list(directory, || asked.replace(asked.get() + 1) == 0);
        assert_eq!(one.unwrap().len(), 1);
        assert_eq!(asked.get(), 2, "once per entry");
    }
}
