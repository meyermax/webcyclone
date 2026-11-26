//! The open project on the disk: the service `project` of the host.
//!
//! A directory is read by a task of its own on the [`Runtime`], so whoever asks only waits for a
//! message (AR-4). Why this way, and what happens with symbolic links: `docs/decisions/0012`.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    api::{
        BoxFuture,
        errors::ApiError,
        project::{DirectoryEntry, EntryKind, Project},
    },
    error::ErrorCode,
    project_paths::ProjectPaths,
    runtime::Runtime,
    trust::ProjectTrust,
};

/// A project in a directory of the file system. Nothing is cached: every answer is what the disk has
/// at that moment.
pub struct LocalProject {
    paths: Arc<ProjectPaths>,
    runtime: Arc<dyn Runtime>,
    trust: Option<ProjectTrust>,
}

impl LocalProject {
    /// The project in `root`; a relative path is relative to the current directory. Does not look at
    /// the disk: whether the directory exists, the first reading of it tells.
    pub fn new(root: &Path, runtime: Arc<dyn Runtime>) -> Result<Self, ApiError> {
        Ok(Self {
            paths: Arc::new(ProjectPaths::new(root)?),
            runtime,
            trust: None,
        })
    }

    /// With this, the project may be trusted; without, it never is.
    pub fn with_trust(self, trust: ProjectTrust) -> Self {
        let trust = Some(trust);
        Self { trust, ..self }
    }

    pub fn paths(&self) -> &Arc<ProjectPaths> {
        &self.paths
    }

    /// [`ProjectPaths::resolve`]
    pub fn resolve(&self, path: &str) -> Result<PathBuf, ApiError> {
        self.paths.resolve(path)
    }

    fn place(&self, path: &str) -> String {
        self.paths.place(path)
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
    fn root(&self) -> BoxFuture<'_, String> {
        Box::pin(async move {
            if self.paths.real_root().is_none() {
                let (found, receiver) = async_channel::bounded::<()>(1);
                let paths = self.paths.clone();
                self.runtime.spawn(Box::pin(async move {
                    paths.find_real_root();
                    drop(found);
                }));
                let _ = receiver.recv().await;
            }
            // A root that is not there has no other path.
            let root = self.paths.real_root().unwrap_or(self.paths.root());
            root.to_string_lossy().into_owned()
        })
    }

    fn is_trusted(&self) -> bool {
        self.trust.as_ref().is_some_and(ProjectTrust::is_trusted)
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

    /// A language server finds a file by its real path and takes another one for another file.
    #[cfg(unix)]
    #[test]
    fn nav4_the_root_of_the_project_has_no_symbolic_links() {
        use std::os::unix::fs::symlink;

        use crate::testing::{ManualRuntime, wait};

        let dir = std::env::temp_dir().join(format!("webcyclone-root-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("real")).unwrap();
        symlink(dir.join("real"), dir.join("link")).unwrap();
        let real = dir.join("real").canonicalize().unwrap();
        let real = real.to_str().unwrap();

        let runtime = ManualRuntime::new();
        let project = LocalProject::new(&dir.join("link"), runtime.clone()).unwrap();
        let mut root = project.root();
        assert_eq!(runtime.result(&mut root), None);
        let found = project.paths().real_root();
        assert_eq!(found, None, "the disk is not read on this thread");
        assert_eq!(runtime.result(&mut root).as_deref(), Some(real));
        // Found once.
        assert_eq!(wait(project.root()), real);
        let file = format!("{real}/src/a.ts");
        assert_eq!(project.paths().name(&file).unwrap(), "src/a.ts");
        assert_eq!(project.paths().real_root(), Some(Path::new(real)));

        // One that is not there is named the way it was opened.
        let absent = dir.join("absent");
        let project = LocalProject::new(&absent, runtime.clone()).unwrap();
        let mut root = project.root();
        assert_eq!(runtime.result(&mut root), None);
        assert_eq!(runtime.result(&mut root).as_deref(), absent.to_str());
        fs::remove_dir_all(&dir).unwrap();
    }
}
