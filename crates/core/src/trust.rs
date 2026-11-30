//! Whether the project is trusted (SEC-2).

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use crate::{
    api::{errors::ApiError, project::ProjectEvent},
    call::Calls,
    error::ErrorCode,
    lock,
    updates::{Subscribers, Updates},
    writes::Failure,
};

/// The mark "the project is trusted". A project is not until the user says so. A clone is the same mark.
///
/// Whoever asks the user sets it and keeps it between the runs of the application; plugins read it
/// with `project.is-trusted`.
#[derive(Clone)]
pub struct ProjectTrust {
    calls: Calls,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    is_trusted: bool,
    subscribers: Subscribers<()>,
}

impl ProjectTrust {
    pub fn new(calls: Calls) -> Self {
        Self {
            calls,
            state: Arc::default(),
        }
    }

    pub fn is_trusted(&self) -> bool {
        lock(&self.state).is_trusted
    }

    /// Tells the plugins that listen to the project and the subscribers when it changes.
    pub fn set(&self, is_trusted: bool) {
        // The events are in the order of the changes, so they are sent under the lock: that only puts
        // them into the queues of the plugins.
        let mut state = lock(&self.state);
        if state.is_trusted == is_trusted {
            return;
        }
        state.is_trusted = is_trusted;
        state.subscribers.notify([()]);
        self.calls
            .project_event(ProjectEvent::TrustChanged(is_trusted));
    }

    /// Whenever the mark changes from now on.
    pub fn subscribe(&self) -> Updates<()> {
        lock(&self.state).subscribers.add()
    }
}

/// The projects the user trusts: the real paths of their roots in a file of the user, which is in no
/// project, so that no project trusts itself (`Paths::trusted_projects`). Reads and writes the disk: not
/// for the thread that draws (AR-4).
#[derive(Clone, Debug)]
pub struct TrustedProjects {
    /// Absent when the user has no directory for the application: then nothing is trusted for long.
    file: Option<PathBuf>,
}

const KEY: &str = "projects";
const HEADER: &str =
    "# The projects whose programs WebCyclone may run (SEC-2): the real paths of their roots.\n";

impl TrustedProjects {
    pub fn new(file: Option<PathBuf>) -> Self {
        Self { file }
    }

    /// Whether the project with this real root is trusted. A file that is not there trusts none.
    pub fn contains(&self, root: &Path) -> Result<bool, ApiError> {
        let roots = self.read()?;
        Ok(roots.iter().any(|known| Path::new(known) == root))
    }

    /// From now on the project with this real root is trusted, also in the next runs.
    pub fn add(&self, root: &Path) -> Result<(), ApiError> {
        let Some(file) = &self.file else {
            let error = io::Error::other("the application has no directory for its data");
            return Err(self.unwritable(Path::new("trusted-projects.toml"), &error));
        };
        // Read, add, write: under the lock that the other processes take too, so neither loses a project
        // the other one trusted (docs/decisions/0044).
        let lock = file.with_extension("lock");
        let held = crate::paths::lock_for_writing(&lock)
            .map_err(|error| self.unwritable(&lock, &error))?;
        let mut roots = self.read()?;
        let root = root.to_string_lossy().into_owned();
        if roots.contains(&root) {
            return Ok(());
        }
        roots.push(root);
        let mut table = toml::Table::new();
        let list = roots.into_iter().map(toml::Value::String).collect();
        table.insert(KEY.into(), toml::Value::Array(list));
        let text = toml::to_string(&table)
            .map_err(|error| self.unwritable(file, &io::Error::other(error)))?;
        // Another program reads either the old file or the new one, also after a loss of power.
        let partial = file.with_extension(format!("toml.{}", std::process::id()));
        let text = format!("{HEADER}{text}");
        let written = crate::paths::write_whole(file, &partial, text.as_bytes());
        drop(held);
        written.map_err(|error| self.unwritable(file, &error))
    }

    fn read(&self) -> Result<Vec<String>, ApiError> {
        let Some(file) = &self.file else {
            return Ok(Vec::new());
        };
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(self.unreadable(file, &error.to_string())),
        };
        let table: toml::Table = text
            .parse()
            .map_err(|error: toml::de::Error| self.unreadable(file, error.message()))?;
        let list = match table.get(KEY) {
            None => return Ok(Vec::new()),
            Some(toml::Value::Array(list)) => list,
            Some(_) => return Err(self.unreadable(file, "`projects` is not a list")),
        };
        let roots = list.iter().map(|root| match root {
            toml::Value::String(root) => Ok(root.clone()),
            _ => Err(self.unreadable(file, "a project is not a path")),
        });
        roots.collect()
    }

    fn unreadable(&self, file: &Path, reason: &str) -> ApiError {
        ErrorCode::TrustUnreadableFile.error(
            format!("file {}", file.display()),
            format!("the list of trusted projects cannot be read: {reason}"),
            "a list of the paths of projects: projects = [\"/path\"]",
            "correct or delete the file; then trust the project again",
        )
    }

    /// What to do follows from why (docs/decisions/0047): room on the disk is the answer to a full disk only.
    fn unwritable(&self, file: &Path, error: &io::Error) -> ApiError {
        let fix = match Failure::found_in(error).unwrap_or(Failure::Other) {
            Failure::NoRoom => "make room on the disk, then trust the project again",
            Failure::ReadOnlyDisk => {
                "the directory of the data of WebCyclone is on a disk that can only be read"
            }
            Failure::NotPermitted => {
                "let the user write the directory of the data of WebCyclone, then trust the project again"
            }
            Failure::RefusedToProcess => {
                "the system or a program that protects this computer refuses this running WebCyclone \
                 to write files: quit WebCyclone, start it again and trust the project again"
            }
            Failure::Other => "check the disk, then trust the project again",
        };
        ErrorCode::TrustUnwritableFile.error(
            format!("file {}", file.display()),
            format!("the project cannot be remembered as trusted: {error}"),
            "a directory of the application that can be written",
            format!("{fix}; until then the project is trusted only until the application quits"),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        sync::{Arc, Mutex},
    };

    use super::*;
    use crate::{
        api::{Plugin, listeners::ProjectListener, project::Project as _},
        point::TrustLevel,
        project::LocalProject,
        registry::Registry,
        testing::{ManualRuntime, handlers, plugin},
    };

    #[test]
    fn sec2_a_project_is_not_trusted_until_the_user_says_so() {
        let runtime = ManualRuntime::new();
        let registry = Registry::new();
        let trust = ProjectTrust::new(Calls::new(registry.clone(), runtime.clone()));
        let log = Arc::new(Mutex::new(Vec::new()));
        let heard = log.clone();
        let listener = Plugin {
            handlers: handlers(move |call| {
                heard.lock().unwrap().push(call);
                std::future::ready(Ok(()))
            }),
            ..plugin(
                "a",
                vec![
                    ProjectListener {
                        file_changes: false,
                    }
                    .into(),
                ],
            )
        };
        registry.register(listener, TrustLevel::BuiltIn).unwrap();
        let project = LocalProject::new(Path::new("/project"), runtime.clone()).unwrap();
        assert!(!project.is_trusted());
        let project = project.with_trust(trust.clone());
        assert!(!project.is_trusted());

        let mut updates = trust.subscribe();
        trust.set(false);
        assert!(updates.try_next().is_empty());
        trust.set(true);
        runtime.run();
        assert!(project.is_trusted());
        trust.set(true);
        trust.set(false);
        runtime.run();
        assert!(!project.is_trusted());
        assert_eq!(updates.try_next().len(), 1);
        assert_eq!(*log.lock().unwrap(), ["trusted true", "trusted false"]);
    }

    #[test]
    fn sec2_the_trusted_projects_are_remembered_outside_of_them() {
        let dir = std::env::temp_dir().join(format!("webcyclone-trusted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("data/trusted-projects.toml");
        let trusted = TrustedProjects::new(Some(file.clone()));
        let (app, other) = (Path::new("/work/приложение 😀"), Path::new("/work/other"));
        assert!(!trusted.contains(app).unwrap(), "no file trusts none");
        trusted.add(app).unwrap();
        trusted.add(app).unwrap();
        // The next run of the application.
        let again = TrustedProjects::new(Some(file.clone()));
        assert!(again.contains(app).unwrap());
        assert!(!again.contains(other).unwrap());
        assert!(
            !again.contains(Path::new("/work")).unwrap(),
            "a parent is another project"
        );
        again.add(other).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# The projects"), "{text}");
        assert_eq!(text.matches("приложение").count(), 1, "{text}");
        assert!(trusted.contains(other).unwrap());

        std::fs::write(&file, "projects = 3").unwrap();
        let error = trusted.contains(app).unwrap_err();
        assert_eq!(error.code, "trust.unreadable-file");
        let error = trusted.add(app).unwrap_err();
        assert_eq!(error.code, "trust.unreadable-file");
        std::fs::remove_dir_all(&dir).unwrap();

        let homeless = TrustedProjects::new(None);
        assert!(!homeless.contains(app).unwrap());
        assert_eq!(homeless.add(app).unwrap_err().code, "trust.unwritable-file");
    }

    /// SEC-2, UI-8: writers of the list that do not share a lock of a process — two WebCyclone that trust a
    /// project each at the same time — lose no project: the list is changed under a lock of the file
    /// (docs/decisions/0044).
    #[test]
    fn sec2_ui8_writers_of_two_processes_lose_no_trusted_project() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("trusted-projects.toml");
        let writers: Vec<_> = (0..8)
            .map(|writer| {
                let trusted = TrustedProjects::new(Some(file.clone()));
                std::thread::spawn(move || {
                    for n in 0..5 {
                        trusted
                            .add(Path::new(&format!("/work/{writer}-{n}")))
                            .unwrap();
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let trusted = TrustedProjects::new(Some(file));
        let listed = trusted.read().unwrap();
        assert_eq!(listed.len(), 40, "{listed:?}");
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
        let names: Vec<_> = left.iter().map(|entry| entry.file_name()).collect();
        assert_eq!(
            names.len(),
            2,
            "the list and its lock, no partial file: {names:?}"
        );
    }
}
