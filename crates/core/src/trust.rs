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
    /// Something did not run because the project is not trusted.
    is_missed: bool,
    subscribers: Subscribers<()>,
    /// Told when the trust is missed the first time.
    of_the_miss: Subscribers<()>,
}

impl ProjectTrust {
    pub fn new(calls: Calls) -> Self {
        Self {
            calls,
            state: Arc::default(),
        }
    }

    /// The calls of the plugins of the project.
    pub(crate) fn calls(&self) -> &Calls {
        &self.calls
    }

    pub fn is_trusted(&self) -> bool {
        lock(&self.state).is_trusted
    }

    /// Whether something of the project may run now. A refusal is kept, so that the window tells the person why it does
    /// not run (U51); the reason of the refusal is the caller's.
    pub fn allows(&self) -> bool {
        let mut state = lock(&self.state);
        if !state.is_trusted && !state.is_missed {
            state.is_missed = true;
            state.of_the_miss.notify([()]);
        }
        state.is_trusted
    }

    /// Whether something did not run because the project is not trusted, and it is not trusted still.
    pub fn is_missed(&self) -> bool {
        let state = lock(&self.state);
        state.is_missed && !state.is_trusted
    }

    /// When something did not run the first time from now on.
    pub fn subscribe_to_the_miss(&self) -> Updates<()> {
        lock(&self.state).of_the_miss.add()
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

/// What a person trusts (U51, docs/decisions/0192), by its real path.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Trusted {
    /// The project with this root, and no other.
    Project(PathBuf),
    /// Every project in this folder, however deep, and the folder itself.
    Folder(PathBuf),
}

impl Trusted {
    /// Whether the project with this real root is trusted by it.
    pub fn covers(&self, root: &Path) -> bool {
        match self {
            Self::Project(project) => project == root,
            // By whole names: `/work` is not over `/workshop`.
            Self::Folder(folder) => root.starts_with(folder),
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Project(path) | Self::Folder(path) => path,
        }
    }
}

/// How the list changed in this process.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TrustChange {
    Added(Trusted),
    Removed(Trusted),
}

/// The projects the user trusts: the real paths of their roots, and of folders of projects, in a file of the user, which
/// is in no project, so that no project trusts itself (`Paths::trusted_projects`). Reads and writes the disk: not
/// for the thread that draws (AR-4).
///
/// One for the process, a clone is the same: it believes the file as its first reading finds it — when the process
/// starts — and then only what gives less: a root that another program or another process of WebCyclone put into the
/// file is not trusted before the next start, one taken out of it is trusted no more from the next opening of the
/// project (docs/decisions/0108). What a person trusts in this process is added to both.
#[derive(Clone)]
pub struct TrustedProjects {
    /// Absent when the user has no directory for the application: then nothing is trusted for long.
    file: Option<PathBuf>,
    /// What this process knows; `None` until the file is first read.
    known: Arc<Mutex<Option<Vec<Trusted>>>>,
    subscribers: Arc<Mutex<Subscribers<TrustChange>>>,
}

const PROJECTS: &str = "projects";
/// A build from before U51 does not read this list, so there its projects are not trusted.
const FOLDERS: &str = "folders";
const HEADER: &str = "# The projects whose programs WebCyclone may run (SEC-2): the real paths of their roots, and of \
                      the folders every project of which is trusted.\n";

impl TrustedProjects {
    pub fn new(file: Option<PathBuf>) -> Self {
        Self {
            file,
            known: Arc::default(),
            subscribers: Arc::default(),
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

    /// What this process trusts, in the order it was added. Reads the disk the first time.
    pub fn list(&self) -> Vec<Trusted> {
        self.known().clone().unwrap_or_default()
    }

    /// What changes from now on in this process, by the person.
    pub fn subscribe(&self) -> Updates<TrustChange> {
        lock(&self.subscribers).add()
    }

    /// The roots this process knows, the file read the first time. A file that cannot be read then gives none; each
    /// question after says why.
    fn known(&self) -> std::sync::MutexGuard<'_, Option<Vec<Trusted>>> {
        let mut known = lock(&self.known);
        if known.is_none() {
            *known = Some(self.read().unwrap_or_default());
        }
        known
    }

    /// Whether the project with this real root is trusted: this process knows it or a folder it is in — its first
    /// reading of the file had it, or the person trusted it here — and the file still has the same line. A file that is
    /// not there trusts none.
    pub fn contains(&self, root: &Path) -> Result<bool, ApiError> {
        // The memory is not held while the disk is read.
        let mut covering = self.list();
        covering.retain(|known| known.covers(root));
        let kept = self.read()?;
        Ok(covering.iter().any(|known| kept.contains(known)))
    }

    /// From now on the project with this real root is trusted, also in the next runs: in this process at once, in the
    /// file when the returned future ends. A write the system refused this process is done again (docs/decisions/0114);
    /// the error says why the file was not written. Writes the disk: not on the thread that draws (AR-4).
    pub fn add(&self, root: &Path) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        self.trust(Trusted::Project(root.to_owned()))
    }

    /// As [`Self::add`], of a folder too: only a person asks for it, in the window.
    pub fn trust(
        &self,
        what: Trusted,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        self.change(TrustChange::Added(what))
    }

    /// From now on this line trusts nothing, in this process at once, as [`Self::trust`]. Another line may still cover
    /// the same project.
    pub fn forget(
        &self,
        what: Trusted,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        self.change(TrustChange::Removed(what))
    }

    fn change(
        &self,
        change: TrustChange,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        drop(self.known());
        let written = self.change_the_file(change.clone());
        let mut known = self.known();
        let is_news = change.apply(known.get_or_insert_with(Vec::new));
        // Under the lock of the memory: the subscribers hear of the changes in their order.
        if is_news {
            lock(&self.subscribers).notify([change]);
        }
        drop(known);
        written
    }

    /// Read, change, write: under the lock that the other processes take too, so neither loses a project the other one
    /// trusted (docs/decisions/0044). The whole of it is done again when the system refused it: the read too, so what
    /// another process added meanwhile stays (docs/decisions/0114).
    fn change_the_file(
        &self,
        change: TrustChange,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        let file = self.file.clone();
        let written = file.clone().map(|file| {
            let reader = self.clone();
            writes::write(
                &file.clone(),
                Place::Data,
                Kind::Change,
                Patience::Again,
                None,
                move || change_in(&reader, &file, &change),
            )
        });
        async move {
            let Some(written) = written else {
                let error = io::Error::other("the application has no directory for its data");
                return Err(unwritable(Path::new("trusted-projects.toml"), &error));
            };
            let file = file.unwrap_or_default();
            match written.await {
                Ok(changed) => changed,
                Err(error) => Err(unwritable(&file, &error)),
            }
        }
    }

    fn read(&self) -> Result<Vec<Trusted>, ApiError> {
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
        let lines = |key: &str, line: fn(PathBuf) -> Trusted| {
            let list = match table.get(key) {
                None => return Ok(Vec::new()),
                Some(toml::Value::Array(list)) => list,
                Some(_) => return Err(self.unreadable(file, &format!("`{key}` is not a list"))),
            };
            let paths = list.iter().map(|path| match path {
                // A path that is not whole would be over every project (an empty one) or over none.
                toml::Value::String(path) if key == PROJECTS || Path::new(path).is_absolute() => {
                    Ok(line(path.into()))
                }
                _ => Err(self.unreadable(file, &format!("a line of `{key}` is not a path"))),
            });
            paths.collect::<Result<Vec<_>, _>>()
        };
        let mut kept = lines(PROJECTS, Trusted::Project)?;
        kept.extend(lines(FOLDERS, Trusted::Folder)?);
        Ok(kept)
    }

    fn unreadable(&self, file: &Path, reason: &str) -> ApiError {
        ErrorCode::TrustUnreadableFile.error(
            format!("file {}", file.display()),
            format!("the list of trusted projects cannot be read: {reason}"),
            "lists of the paths of projects and of folders of projects: projects = [\"/path\"]",
            "correct or delete the file; then trust the project again",
        )
    }
}

impl TrustChange {
    /// Whether the list is another one after it.
    fn apply(&self, list: &mut Vec<Trusted>) -> bool {
        match self {
            Self::Added(what) if list.contains(what) => false,
            Self::Added(what) => {
                list.push(what.clone());
                true
            }
            Self::Removed(what) => {
                let before = list.len();
                list.retain(|kept| kept != what);
                list.len() != before
            }
        }
    }
}

/// One try of the write of a change: the lock, the read, the change, the file written whole. `Ok(Err(_))` when the
/// list cannot be read: then it is not written over.
fn change_in(
    reader: &TrustedProjects,
    file: &Path,
    change: &TrustChange,
) -> io::Result<Result<(), ApiError>> {
    let held = crate::paths::lock_for_writing(&file.with_extension("lock"))?;
    let mut kept = match reader.read() {
        Ok(kept) => kept,
        Err(unreadable) => return Ok(Err(unreadable)),
    };
    if !change.apply(&mut kept) {
        return Ok(Ok(()));
    }
    let (mut projects, mut folders) = (Vec::new(), Vec::new());
    for line in &kept {
        let list = match line {
            Trusted::Project(_) => &mut projects,
            Trusted::Folder(_) => &mut folders,
        };
        let path = line.path().to_string_lossy().into_owned();
        list.push(toml::Value::String(path));
    }
    let mut table = toml::Table::new();
    table.insert(PROJECTS.into(), toml::Value::Array(projects));
    if !folders.is_empty() {
        table.insert(FOLDERS.into(), toml::Value::Array(folders));
    }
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
        collections::BTreeSet,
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

    /// U51, SEC-2: a folder trusts itself and every project in it, however deep, and no other whose name begins the same;
    /// the next start believes the file. The projects stay in their list.
    #[test]
    fn u51_ui181_a_folder_trusts_every_project_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("trusted-projects.toml");
        let trusted = TrustedProjects::new(Some(file.clone()));
        crate::testing::wait(trusted.add(Path::new("/else/one"))).unwrap();
        let folder = Trusted::Folder("/work".into());
        crate::testing::wait(trusted.trust(folder.clone())).unwrap();
        for list in [trusted, TrustedProjects::new(Some(file.clone()))] {
            for root in ["/work", "/work/a", "/work/deep/b", "/else/one"] {
                assert!(list.contains(Path::new(root)).unwrap(), "{root}");
            }
            for root in ["/workshop", "/", "/else", "/else/one/inner"] {
                assert!(!list.contains(Path::new(root)).unwrap(), "{root}");
            }
            let expected = [Trusted::Project("/else/one".into()), folder.clone()];
            assert_eq!(list.list(), expected);
        }
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("folders = [\"/work\"]"), "{text}");

        // A line that is no whole path would be over every project.
        for folders in ["[\"\"]", "[\"work\"]", "[3]", "\"/work\""] {
            std::fs::write(&file, format!("folders = {folders}\n")).unwrap();
            let error = TrustedProjects::new(Some(file.clone())).contains(Path::new("/work/a"));
            assert_eq!(
                error.unwrap_err().code,
                "trust.unreadable-file",
                "{folders}"
            );
        }
    }

    /// U51: a trust taken back is gone at once and in the next runs; another line that covers the project still does; who
    /// listens hears of each change once.
    #[test]
    fn u51_ui181_a_trust_is_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("trusted-projects.toml");
        let trusted = TrustedProjects::new(Some(file.clone()));
        let (folder, project) = (
            Trusted::Folder("/work".into()),
            Trusted::Project("/work/a".into()),
        );
        let root = Path::new("/work/a");
        let mut changes = trusted.subscribe();
        for what in [&folder, &project, &project] {
            crate::testing::wait(trusted.trust(what.clone())).unwrap();
        }
        let added = [&folder, &project].map(|what| TrustChange::Added(what.clone()));
        assert_eq!(changes.try_next(), BTreeSet::from(added));
        crate::testing::wait(trusted.forget(folder.clone())).unwrap();
        assert!(trusted.contains(root).unwrap(), "by its own line");
        assert!(!trusted.contains(Path::new("/work/b")).unwrap());
        crate::testing::wait(trusted.forget(project.clone())).unwrap();
        let removed = [&folder, &project].map(|what| TrustChange::Removed(what.clone()));
        assert_eq!(changes.try_next(), BTreeSet::from(removed));
        crate::testing::wait(trusted.forget(project)).unwrap();
        assert!(changes.try_next().is_empty(), "nothing changed");
        assert!(!trusted.contains(root).unwrap());
        let next = TrustedProjects::new(Some(file));
        assert!(next.list().is_empty());
    }

    /// U51, SEC-2, AG-5 (docs/decisions/0108): a folder another program puts into the file covers nothing in the running
    /// process, also when the person trusted a project of it here and that line is gone from the file.
    #[test]
    fn u51_sec2_a_folder_another_program_puts_into_the_file_covers_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("trusted-projects.toml");
        let trusted = TrustedProjects::new(Some(file.clone()));
        trusted.read_now();
        crate::testing::wait(trusted.add(Path::new("/work/mine"))).unwrap();
        std::fs::write(&file, "projects = []\nfolders = [\"/work\"]\n").unwrap();
        for root in ["/work/mine", "/work/other"] {
            assert!(!trusted.contains(Path::new(root)).unwrap(), "{root}");
        }
        assert_eq!(trusted.list(), [Trusted::Project("/work/mine".into())]);
    }

    /// U51: the first refusal of a project that is not trusted is told once, and there is none once it is trusted.
    #[test]
    fn u51_ui181_a_refusal_is_told_once() {
        let runtime = ManualRuntime::new();
        let trust = ProjectTrust::new(Calls::new(Registry::new(), runtime));
        let mut misses = trust.subscribe_to_the_miss();
        assert!(!trust.is_missed());
        assert!(!trust.is_trusted());
        assert!(!trust.is_missed(), "a question is no refusal");
        assert!(!trust.allows() && !trust.allows());
        assert!(trust.is_missed());
        assert_eq!(misses.try_next().len(), 1);
        assert!(!trust.allows());
        assert!(misses.try_next().is_empty());
        trust.set(true);
        assert!(trust.allows() && !trust.is_missed());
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
