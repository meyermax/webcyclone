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
    writes::{self, Failure, Kind, Patience, Place},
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
///
/// One for the process, a clone is the same: it believes the file as its first reading finds it — when the process
/// starts — and then only what gives less: a root that another program or another process of WebCyclone put into the
/// file is not trusted before the next start, one taken out of it is trusted no more from the next opening of the
/// project (docs/decisions/0108). What a person trusts in this process is added to both.
#[derive(Clone, Debug)]
pub struct TrustedProjects {
    /// Absent when the user has no directory for the application: then nothing is trusted for long.
    file: Option<PathBuf>,
    /// The roots this process knows; `None` until the file is first read.
    known: Arc<Mutex<Option<Vec<String>>>>,
}

const KEY: &str = "projects";
const HEADER: &str =
    "# The projects whose programs WebCyclone may run (SEC-2): the real paths of their roots.\n";

impl TrustedProjects {
    pub fn new(file: Option<PathBuf>) -> Self {
        Self {
            file,
            known: Arc::default(),
        }
    }

    /// The file of the list; `None` without a directory for the application.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Reads the file now, unless it was read: the process believes the list as it is when it starts. The product calls
    /// it when the process starts.
    pub fn read_now(&self) {
        drop(self.known());
    }

    /// The roots this process knows, the file read the first time. A file that cannot be read then gives none; each
    /// question after says why.
    fn known(&self) -> std::sync::MutexGuard<'_, Option<Vec<String>>> {
        let mut known = lock(&self.known);
        if known.is_none() {
            *known = Some(self.read().unwrap_or_default());
        }
        known
    }

    /// Whether the project with this real root is trusted: this process knows it — its first reading of the file had
    /// it, or the person trusted it here — and the file still has it. A file that is not there trusts none.
    pub fn contains(&self, root: &Path) -> Result<bool, ApiError> {
        // The memory is not held while the disk is read.
        let known = self
            .known()
            .iter()
            .flatten()
            .any(|known| Path::new(known) == root);
        let roots = self.read()?;
        Ok(known && roots.iter().any(|kept| Path::new(kept) == root))
    }

    /// From now on the project with this real root is trusted, also in the next runs: in this process at once, in the
    /// file when the returned future ends. A write the system refused this process is done again (docs/decisions/0114);
    /// the error says why the file was not written. Writes the disk: not on the thread that draws (AR-4).
    pub fn add(&self, root: &Path) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        drop(self.known());
        let written = self.add_to_the_file(root);
        let root = root.to_string_lossy().into_owned();
        let mut known = self.known();
        let known = known.get_or_insert_with(Vec::new);
        if !known.contains(&root) {
            known.push(root);
        }
        written
    }

    /// Read, add, write: under the lock that the other processes take too, so neither loses a project the other one
    /// trusted (docs/decisions/0044). The whole of it is done again when the system refused it: the read too, so what
    /// another process added meanwhile stays (docs/decisions/0114).
    fn add_to_the_file(
        &self,
        root: &Path,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        let file = self.file.clone();
        let root = root.to_string_lossy().into_owned();
        let written = file.clone().map(|file| {
            let reader = self.clone();
            writes::write(
                &file.clone(),
                Place::Data,
                Kind::Change,
                Patience::Again,
                None,
                move || add_to(&reader, &file, &root),
            )
        });
        async move {
            let Some(written) = written else {
                let error = io::Error::other("the application has no directory for its data");
                return Err(unwritable(Path::new("trusted-projects.toml"), &error));
            };
            let file = file.unwrap_or_default();
            match written.await {
                Ok(added) => added,
                Err(error) => Err(unwritable(&file, &error)),
            }
        }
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
}

/// One try of the write of a trust: the lock, the read, the root added, the file written whole. `Ok(Err(_))` when the
/// list cannot be read: then it is not written over.
fn add_to(reader: &TrustedProjects, file: &Path, root: &str) -> io::Result<Result<(), ApiError>> {
    let held = crate::paths::lock_for_writing(&file.with_extension("lock"))?;
    let mut roots = match reader.read() {
        Ok(roots) => roots,
        Err(unreadable) => return Ok(Err(unreadable)),
    };
    if roots.iter().any(|kept| kept == root) {
        return Ok(Ok(()));
    }
    roots.push(root.to_owned());
    let mut table = toml::Table::new();
    let list = roots.into_iter().map(toml::Value::String).collect();
    table.insert(KEY.into(), toml::Value::Array(list));
    let text = toml::to_string(&table).map_err(io::Error::other)?;
    // Another program reads either the old file or the new one, also after a loss of power.
    let partial = file.with_extension(format!("toml.{}", std::process::id()));
    let text = format!("{HEADER}{text}");
    let written = crate::paths::write_whole(file, &partial, text.as_bytes());
    drop(held);
    written.map(Ok)
}

/// What to do follows from why (docs/decisions/0047): room on the disk is the answer to a full disk only; a refusal of
/// the process was tried again before it is told (docs/decisions/0114).
fn unwritable(file: &Path, error: &io::Error) -> ApiError {
    let fix = match Failure::found_in(error).unwrap_or(Failure::Other) {
        Failure::NoRoom => "make room on the disk, then trust the project again".to_owned(),
        Failure::ReadOnlyDisk => {
            "the directory of the data of WebCyclone is on a disk that can only be read".to_owned()
        }
        Failure::NotPermitted => {
            "let the user write the directory of the data of WebCyclone, then trust the project again"
                .to_owned()
        }
        Failure::RefusedToProcess => writes::refused_fix(
            "trust the project again in a minute",
            "quit WebCyclone, start it again and trust the project again",
        ),
        Failure::Other => "check the disk, then trust the project again".to_owned(),
    };
    ErrorCode::TrustUnwritableFile.error(
        format!("file {}", file.display()),
        format!("the project cannot be remembered as trusted: {error}"),
        "a directory of the application that can be written",
        format!("{fix}; until then the project is trusted only until the application quits"),
    )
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
        crate::testing::wait(trusted.add(app)).unwrap();
        crate::testing::wait(trusted.add(app)).unwrap();
        // The next run of the application.
        let again = TrustedProjects::new(Some(file.clone()));
        assert!(again.contains(app).unwrap());
        assert!(!again.contains(other).unwrap());
        assert!(
            !again.contains(Path::new("/work")).unwrap(),
            "a parent is another project"
        );
        crate::testing::wait(again.add(other)).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# The projects"), "{text}");
        assert_eq!(text.matches("приложение").count(), 1, "{text}");
        // Trusted in another process: here from the next start (docs/decisions/0108); it was at once before.
        assert!(!trusted.contains(other).unwrap());
        assert!(
            TrustedProjects::new(Some(file.clone()))
                .contains(other)
                .unwrap()
        );

        std::fs::write(&file, "projects = 3").unwrap();
        let error = trusted.contains(app).unwrap_err();
        assert_eq!(error.code, "trust.unreadable-file");
        let error = crate::testing::wait(trusted.add(app)).unwrap_err();
        assert_eq!(error.code, "trust.unreadable-file");
        std::fs::remove_dir_all(&dir).unwrap();

        let homeless = TrustedProjects::new(None);
        assert!(!homeless.contains(app).unwrap());
        assert_eq!(
            crate::testing::wait(homeless.add(app)).unwrap_err().code,
            "trust.unwritable-file"
        );
    }

    /// SEC-2, AG-5 (finding 1 of the acceptance of stage 5, docs/decisions/0108): a root another program puts into the
    /// list — an agent of the same user — is not trusted in the running process, also after the person trusted another
    /// project there; it stays in the file, which the next start believes. A root taken out of the file is trusted no
    /// more from the next opening of the project.
    #[test]
    fn sec2_ag5_a_root_another_program_puts_into_the_list_is_not_trusted_until_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("trusted-projects.toml");
        let (planted, mine) = (Path::new("/work/planted"), Path::new("/work/mine"));
        let trusted = TrustedProjects::new(Some(file.clone()));
        trusted.read_now();
        std::fs::write(&file, "projects = [\"/work/planted\"]\n").unwrap();
        assert!(!trusted.contains(planted).unwrap(), "put in by a program");
        crate::testing::wait(trusted.add(mine)).unwrap();
        assert!(trusted.contains(mine).unwrap());
        assert!(
            !trusted.contains(planted).unwrap(),
            "put in by a program, after the person trusted another project"
        );
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("/work/planted"), "kept in the file: {text}");
        let clone = trusted.clone();
        assert!(!clone.contains(planted).unwrap(), "a clone is the same");

        std::fs::write(&file, "projects = [\"/work/planted\"]\n").unwrap();
        assert!(!trusted.contains(mine).unwrap(), "taken out of the file");
        assert!(
            TrustedProjects::new(Some(file)).contains(planted).unwrap(),
            "the next start believes the file"
        );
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
                        crate::testing::wait(
                            trusted.add(Path::new(&format!("/work/{writer}-{n}"))),
                        )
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
