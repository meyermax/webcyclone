//! The open project on the disk: the service `project` of the host.
//!
//! A directory is read by a task of its own on the [`Runtime`], so whoever asks only waits for a
//! message (AR-4). Why this way, and what happens with symbolic links: `docs/decisions/0012`.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::UNIX_EPOCH,
};

use crate::{
    api::{
        BoxFuture,
        errors::ApiError,
        project::{DirectoryEntry, EntryKind, EntryTime, Project},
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
    reaches_outside: bool,
}

impl LocalProject {
    /// The project in `root`; a relative path is relative to the current directory. Does not look at
    /// the disk: whether the directory exists, the first reading of it tells.
    pub fn new(root: &Path, runtime: Arc<dyn Runtime>) -> Result<Self, ApiError> {
        Ok(Self {
            paths: Arc::new(ProjectPaths::new(root)?),
            runtime,
            trust: None,
            reaches_outside: false,
        })
    }

    /// With this, a directory outside of the project is read too, by its absolute path: for the third-party plugins, whose
    /// every path is checked against what a person allowed before it comes here (PL-14). The built-in plugins have no such
    /// check, and an agent names paths to their commands: they read the project only.
    pub fn with_what_is_outside(self) -> Self {
        Self {
            reaches_outside: true,
            ..self
        }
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
        match Path::new(path).is_absolute() {
            true => format!("directory {path}"),
            false => self.paths.place(path),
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

    fn absolute_path(&self, path: String) -> Result<String, ApiError> {
        let home = std::env::home_dir();
        let absolute = self.paths.from_home(&path, home.as_deref())?;
        Ok(absolute.to_string_lossy().into_owned())
    }

    fn read_directory(&self, path: String) -> BoxFuture<'_, Result<Vec<DirectoryEntry>, ApiError>> {
        Box::pin(self.read(path, describe))
    }

    fn read_times(&self, path: String) -> BoxFuture<'_, Result<Vec<EntryTime>, ApiError>> {
        Box::pin(self.read(path, time_of))
    }
}

impl LocalProject {
    /// What `describe` says about each entry of a directory, read in the background.
    async fn read<T: Send + 'static>(
        &self,
        path: String,
        describe: fn(&fs::DirEntry) -> Option<T>,
    ) -> Result<Vec<T>, ApiError> {
        let directory = match self.reaches_outside {
            true => self.paths.absolute(&path)?,
            false => self.resolve(&path)?,
        };
        let (result, receiver) = async_channel::bounded(1);
        self.runtime.spawn(Box::pin(async move {
            let entries = list(&directory, describe, || !result.is_closed());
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
    }
}

/// What `describe` says about the entries of a directory; stops early, with some of them, when they are not needed any
/// more.
fn list<T>(
    directory: &Path,
    describe: fn(&fs::DirEntry) -> Option<T>,
    is_needed: impl Fn() -> bool,
) -> io::Result<Vec<T>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(directory)? {
        if !is_needed() {
            break;
        }
        entries.extend(describe(&entry?));
    }
    Ok(entries)
}

/// `None` if the name is not Unicode, or the disk does not tell the time.
fn time_of(entry: &fs::DirEntry) -> Option<EntryTime> {
    let name = entry.file_name().into_string().ok()?;
    // Follows a link; one that leads nowhere has a time of its own.
    let metadata = fs::metadata(entry.path()).or_else(|_| entry.metadata());
    let modified = metadata.ok()?.modified().ok()?;
    let since = modified.duration_since(UNIX_EPOCH).unwrap_or_default();
    let modified = u64::try_from(since.as_millis()).unwrap_or(u64::MAX);
    Some(EntryTime { name, modified })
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
        assert!(list(directory, describe, || true).unwrap().len() > 1);
        assert_eq!(list(directory, describe, || false).unwrap(), []);

        let asked = std::cell::Cell::new(0);
        let one = list(directory, describe, || asked.replace(asked.get() + 1) == 0);
        assert_eq!(one.unwrap().len(), 1);
        assert_eq!(asked.get(), 2, "once per entry");
    }

    /// U7: the times of the entries are the ones of the disk; a link has the time of what it points to.
    #[cfg(unix)]
    #[test]
    fn u7_the_times_of_a_directory_are_the_ones_of_the_disk() {
        use std::time::Duration;

        use crate::testing::ManualRuntime;

        let dir = tempfile::tempdir().unwrap();
        let set = |name: &str, time: std::time::SystemTime| {
            let file = fs::File::create(dir.path().join(name)).unwrap();
            file.set_modified(time).unwrap();
        };
        set("old.ts", UNIX_EPOCH + Duration::from_millis(1_500));
        set("new.ts", UNIX_EPOCH + Duration::from_millis(7_000_250));
        set("ancient.ts", UNIX_EPOCH - Duration::from_secs(5));
        std::os::unix::fs::symlink("old.ts", dir.path().join("link.ts")).unwrap();
        std::os::unix::fs::symlink("nowhere", dir.path().join("lost.ts")).unwrap();
        let runtime = ManualRuntime::new();
        let project = LocalProject::new(dir.path(), runtime.clone()).unwrap();

        let mut reading = project.read_times(String::new());
        assert!(runtime.result(&mut reading).is_none(), "a task of its own");
        let times = runtime.result(&mut reading).expect("the times").unwrap();
        let mut times: Vec<_> = times
            .into_iter()
            .map(|entry| (entry.name, entry.modified))
            .collect();
        times.sort_unstable();
        let lost = times.remove(2);
        assert!(lost.0 == "lost.ts" && lost.1 > 7_000_250, "its own time");
        assert_eq!(
            times,
            [
                ("ancient.ts".to_owned(), 0),
                ("link.ts".to_owned(), 1_500),
                ("new.ts".to_owned(), 7_000_250),
                ("old.ts".to_owned(), 1_500),
            ]
        );
        let mut absent = project.read_times("nowhere".into());
        assert!(runtime.result(&mut absent).is_none());
        let error = runtime.result(&mut absent).expect("an answer").unwrap_err();
        assert_eq!(error.code, "project.not-found");
    }

    /// The project of the third-party plugins reads a directory outside, once a person allowed it (the check is before it);
    /// the one of the built-in plugins, to which an agent names paths, never does.
    #[test]
    fn s7_pl14_only_the_project_of_the_plugins_reads_outside() {
        use crate::testing::ManualRuntime;

        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("known.txt"), "").unwrap();
        let path = outside.path().to_string_lossy().into_owned();
        let runtime = ManualRuntime::new();
        let local = LocalProject::new(project.path(), runtime.clone()).unwrap();
        let mut reading = local.read_directory(path.clone());
        let refused = runtime.result(&mut reading).expect("refused at once");
        assert_eq!(refused.unwrap_err().code, "project.outside-root");
        drop(reading);

        let local = local.with_what_is_outside();
        let mut reading = local.read_directory(path.clone());
        assert!(runtime.result(&mut reading).is_none(), "a task of its own");
        let entries = runtime.result(&mut reading).expect("the entries").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "known.txt");
        let mut times = local.read_times(path.clone());
        assert!(runtime.result(&mut times).is_none());
        assert_eq!(runtime.result(&mut times).unwrap().unwrap().len(), 1);
        // The project by its names, and what climbs nowhere.
        let mut reading = local.read_directory(String::new());
        assert!(runtime.result(&mut reading).is_none());
        assert_eq!(runtime.result(&mut reading).unwrap().unwrap(), []);
        let mut climbing = local.read_directory(format!("{path}/.."));
        assert!(runtime.result(&mut climbing).unwrap().is_err());
        let mut absent = local.read_directory(format!("{path}/nowhere"));
        assert!(runtime.result(&mut absent).is_none());
        let error = runtime.result(&mut absent).unwrap().unwrap_err();
        assert_eq!(error.code, "project.not-found");
        assert_eq!(error.place, format!("directory {path}/nowhere"));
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
