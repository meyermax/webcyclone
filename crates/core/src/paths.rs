//! Where the files of the user and of a project are (docs/decisions, settings files).

use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use crate::{
    api::{errors::ApiError, keymap::Platform},
    error::ErrorCode,
    writes::{self, Place},
};

/// The environment variable that replaces the configuration directory of the user: for tests that
/// start the application and for a run with a clean profile.
pub const CONFIG_DIR_VARIABLE: &str = "WEBCYCLONE_CONFIG_DIR";

/// The name of our directory inside the one for all applications.
const DIRECTORY: &str = "webcyclone";
/// The name of the directory of the data on macOS, next to the one of the settings: the settings are what the
/// user configures (and, from stage 5, a repository the agent changes), the data is what the application keeps
/// for itself (docs/decisions/0069, question 4; 0073).
const DATA_DIRECTORY_MACOS: &str = "webcyclone-data";
/// The directory of WebCyclone inside a project.
const PROJECT_DIRECTORY: &str = ".webcyclone";
const SETTINGS: &str = "settings.toml";
const KEYMAP: &str = "keymap.toml";
const DOWNLOADS: &str = "downloads";
const TRUSTED_PROJECTS: &str = "trusted-projects.toml";
const PLUGINS: &str = "plugins";
const PLUGIN_CACHE: &str = "plugin-cache";
/// The data of the plugins (PL-13, `storage`).
const PLUGIN_DATA: &str = "plugin-data";

/// What the application keeps for itself and kept in the directory of the settings on macOS before the data had
/// a directory of its own (docs/decisions/0073): the trusted projects, the recent projects
/// (`crates/app/src/recent.rs`) and the set of open projects (`crates/app/src/session/file.rs`). Each one moves
/// once, by its name; the downloads do not move, they are downloaded again, and the locks are made anew.
pub const MOVED_DATA: [&str; 3] = [TRUSTED_PROJECTS, "recent-projects.toml", "session.toml"];

/// The files of the user. Only names: nothing is read or created here, but by [`Paths::move_old_data`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    config_dir: PathBuf,
    data_dir: PathBuf,
    /// Where the data was before it had a directory of its own (docs/decisions/0073).
    old_data_dir: Option<PathBuf>,
}

impl Paths {
    /// The files in this directory, both what the user configures and what the application keeps.
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        let config_dir = config_dir.into();
        Self {
            data_dir: config_dir.clone(),
            config_dir,
            old_data_dir: None,
        }
    }

    /// The settings in `config_dir`, the data in `data_dir`, and the data of an older build in
    /// `old_data_dir`: what [`Paths::of_user`] gives on macOS, for the tests of the move.
    pub fn with_data(
        config_dir: impl Into<PathBuf>,
        data_dir: impl Into<PathBuf>,
        old_data_dir: Option<PathBuf>,
    ) -> Self {
        Self {
            config_dir: config_dir.into(),
            data_dir: data_dir.into(),
            old_data_dir,
        }
    }

    /// The files of the user who runs the application. [`CONFIG_DIR_VARIABLE`] names another
    /// directory.
    pub fn of_user() -> Result<Self, ApiError> {
        let platform = if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Linux
        };
        let home = env::home_dir();
        let variable = |name: &str| env::var_os(name);
        // A relative name must not change its meaning with the current directory.
        let absolute = |dir: PathBuf| std::path::absolute(&dir).unwrap_or(dir);
        match config_dir(platform, &variable, home.clone()) {
            Some(dir) => {
                let config_dir = absolute(dir);
                let data_dir = data_dir(platform, &variable, home).map(absolute);
                let data_dir = data_dir.unwrap_or_else(|| config_dir.clone());
                // Only macOS kept the data with the settings; a variable puts both in one directory.
                let moved = platform == Platform::Macos && data_dir != config_dir;
                Ok(Self {
                    old_data_dir: moved.then(|| config_dir.clone()),
                    data_dir,
                    config_dir,
                })
            }
            None => Err(ErrorCode::PathsNoConfigDirectory.error(
                "configuration directory",
                "the home directory of the user is not known",
                format!("a home directory or the variable {CONFIG_DIR_VARIABLE}"),
                format!("set {CONFIG_DIR_VARIABLE} to a directory for the settings"),
            )),
        }
    }

    /// The directory with everything the user configures.
    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    /// The settings of the user.
    pub fn settings(&self) -> PathBuf {
        self.config_dir.join(SETTINGS)
    }

    /// The key bindings of the user.
    pub fn keymap(&self) -> PathBuf {
        self.config_dir.join(KEYMAP)
    }

    /// The settings of a project, inside its directory.
    pub fn project_settings(project: &Path) -> PathBuf {
        project.join(PROJECT_DIRECTORY).join(SETTINGS)
    }

    /// The third-party plugins of the user, a folder each (PL-20): configured like the settings.
    pub fn plugins(&self) -> PathBuf {
        self.config_dir.join(PLUGINS)
    }

    /// The third-party plugins of a project, inside its directory (PL-20): they run while it is trusted only.
    pub fn project_plugins(project: &Path) -> PathBuf {
        project.join(PROJECT_DIRECTORY).join(PLUGINS)
    }

    /// The directory with what the application keeps for itself: downloads, the trusted projects.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// What the service `downloads` downloaded (SEC-3).
    pub fn downloads(&self) -> PathBuf {
        self.data_dir.join(DOWNLOADS)
    }

    /// The projects the user trusts (SEC-2): outside of every project, so that none trusts itself.
    pub fn trusted_projects(&self) -> PathBuf {
        self.data_dir.join(TRUSTED_PROJECTS)
    }

    /// What a person allowed third-party plugins (PL-15, docs/decisions/0078): in the data directory, not with the
    /// settings and not in the folder of a plugin.
    pub fn plugin_permissions(&self) -> PathBuf {
        self.data_dir().join(crate::permissions::GRANTS_FILE)
    }

    /// What the host of plugins compiles once and keeps between the runs: the engine module and the converter
    /// of TypeScript compiled by wasmtime (docs/decisions/0071, 0076).
    pub fn plugin_cache(&self) -> PathBuf {
        self.data_dir.join(PLUGIN_CACHE)
    }
    /// The stores of the data of the plugins (PL-13): outside of the folders of the plugins and of the projects.
    pub fn plugin_data(&self) -> PathBuf {
        self.data_dir.join(PLUGIN_DATA)
    }

    /// Where an older build kept the data: the directory of the settings on macOS (docs/decisions/0073).
    pub fn old_data_dir(&self) -> Option<&Path> {
        self.old_data_dir.as_deref()
    }

    /// Moves what an older build kept in the directory of the settings ([`MOVED_DATA`]) into the directory of
    /// the data, before anything reads it there. Each file moves by a rename of the system that never replaces
    /// a file at the new place: a file that is there already stays, and so does the old one. So a move cut in
    /// the middle goes on at the next start, two processes that move at once lose nothing, and an older build
    /// that runs meanwhile keeps its own files in the old place, where the next start leaves them. The
    /// downloads stay where they are: they are downloaded again.
    ///
    /// Returns what could not be moved, one error a file: the user is told, nothing stops (docs/decisions/0046,
    /// 0047). Reads and writes the disk: not in the thread that draws (AR-4).
    pub fn move_old_data(&self) -> Vec<ApiError> {
        let Some(old) = &self.old_data_dir else {
            return Vec::new();
        };
        if old == &self.data_dir {
            return Vec::new();
        }
        if let Err(error) = writes::create_dir_all(&self.data_dir, None) {
            let error = writes::failed_to_write(Place::Data, &self.data_dir, error);
            return vec![not_moved(&self.data_dir, &self.data_dir, &error)];
        }
        let mut problems = Vec::new();
        for name in MOVED_DATA {
            let (from, to) = (old.join(name), self.data_dir.join(name));
            // Tried once: the start reads the data right after it, and the next start moves what stayed
            // (docs/decisions/0114).
            let moved = writes::write_once(&to, Place::Data, || {
                let moved = writes::rename_no_replace(&from, &to);
                moved.map_err(|error| match error.kind() {
                    io::ErrorKind::NotFound | io::ErrorKind::AlreadyExists => error,
                    _ => writes::failed_to_write(Place::Data, &to, error),
                })
            });
            match moved {
                Ok(()) => writes::wrote(Place::Data),
                // Nothing to move, or moved before: by an earlier start or by another process.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::AlreadyExists
                    ) => {}
                Err(error) => {
                    let error = writes::failed_to_write(Place::Data, &to, error);
                    problems.push(not_moved(&from, &to, &error));
                }
            }
        }
        problems
    }
}

/// A file of the data stays in the old place: what to do follows from why (docs/decisions/0047).
fn not_moved(from: &Path, to: &Path, error: &io::Error) -> ApiError {
    let fix = match writes::Failure::found_in(error).unwrap_or(writes::Failure::Other) {
        writes::Failure::NoRoom => "make room on the disk and start WebCyclone again",
        writes::Failure::ReadOnlyDisk => {
            "the directory of the data of WebCyclone is on a disk that can only be read"
        }
        writes::Failure::NotPermitted => {
            "let the user write the directory of the data of WebCyclone, then start it again"
        }
        writes::Failure::RefusedToProcess => {
            "a program that protects this computer, or the system, did not answer in time or refused this running \
             WebCyclone: the file moves by itself at the next start of WebCyclone; only if it stays there again and \
             again, ask the administrators of this computer to allow WebCyclone"
        }
        writes::Failure::Other => "check the disk, then start WebCyclone again",
    };
    ErrorCode::PathsDataNotMoved.error(
        format!("file {}", from.display()),
        format!(
            "the file stays where an older WebCyclone kept it and is not used: it could not move to {}: {error}",
            to.display()
        ),
        "a directory of the data that can be written",
        format!("{fix}; or move the file there by hand while WebCyclone is not running"),
    )
}

fn config_dir(
    platform: Platform,
    variable: &dyn Fn(&str) -> Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    let variable = |name| {
        let value = variable(name).filter(|value| !value.is_empty());
        value.map(PathBuf::from)
    };
    if let Some(dir) = variable(CONFIG_DIR_VARIABLE) {
        return Some(dir);
    }
    let home = home.filter(|home| !home.as_os_str().is_empty());
    let applications = match platform {
        Platform::Macos => home?.join("Library/Application Support"),
        Platform::Windows => match variable("APPDATA") {
            Some(dir) => dir,
            None => home?.join("AppData/Roaming"),
        },
        // The XDG specification: a relative path is invalid and is ignored.
        Platform::Linux => match variable("XDG_CONFIG_HOME").filter(|dir| dir.is_absolute()) {
            Some(dir) => dir,
            None => home?.join(".config"),
        },
    };
    Some(applications.join(DIRECTORY))
}

/// Where the application keeps its data: on macOS a directory next to the one of the settings, elsewhere the
/// one the system has for data. With [`CONFIG_DIR_VARIABLE`] everything is in that directory.
fn data_dir(
    platform: Platform,
    variable: &dyn Fn(&str) -> Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    let variable = |name| {
        let value = variable(name).filter(|value| !value.is_empty());
        value.map(PathBuf::from)
    };
    if let Some(dir) = variable(CONFIG_DIR_VARIABLE) {
        return Some(dir);
    }
    let home = home.filter(|home| !home.as_os_str().is_empty());
    let applications = match platform {
        // Not in the directory of the settings: from stage 5 that one is a repository the agent changes
        // (docs/decisions/0069, question 4).
        Platform::Macos => {
            return Some(
                home?
                    .join("Library/Application Support")
                    .join(DATA_DIRECTORY_MACOS),
            );
        }
        // Downloads are big: they do not roam with the profile.
        Platform::Windows => match variable("LOCALAPPDATA") {
            Some(dir) => dir,
            None => home?.join("AppData/Local"),
        },
        Platform::Linux => match variable("XDG_DATA_HOME").filter(|dir| dir.is_absolute()) {
            Some(dir) => dir,
            None => home?.join(".local/share"),
        },
    };
    Some(applications.join(DIRECTORY))
}

/// Writes a file of the user whole (docs/decisions/0044): the bytes go into `partial` next to it, which is
/// written through to the disk before it takes the name of `file`, and the directory with the new name too.
/// A crash, a full disk or a loss of power leaves the old file or the new one, never an empty one or a part.
/// `partial` is removed when something fails. Reads and writes the disk: not for the thread that draws (AR-4).
///
/// An error carries why the write failed ([`writes::Failure::found_in`]), and the process learns how it
/// ended (docs/decisions/0047).
pub fn write_whole(file: &Path, partial: &Path, bytes: &[u8]) -> io::Result<()> {
    let written = (|| {
        if let Some(parent) = file.parent() {
            writes::create_dir_all(parent, None)?;
        }
        let mut out = writes::create(partial)?;
        out.write_all(bytes)?;
        out.sync_all()?;
        drop(out);
        writes::rename(partial, file)?;
        // The new name is a change of the directory: without this a loss of power may forget it.
        if let Some(parent) = file.parent()
            && let Ok(directory) = fs::File::open(parent)
        {
            let _ = directory.sync_all();
        }
        Ok(())
    })();
    if written.is_err() {
        let _ = fs::remove_file(partial);
    }
    writes::ended(Place::Data, file, written)
}

/// Locks the file `lock` for writing, waiting for another process that holds it; the lock goes with the
/// returned handle, and with the process when it ends. For a file of the user that several processes read,
/// change and write (docs/decisions/0044). An error carries why, as one of [`write_whole`] does; a lock that
/// is taken says nothing of the writes, so only a failure is told to the process (docs/decisions/0047).
pub fn lock_for_writing(lock: &Path) -> io::Result<fs::File> {
    let locked = (|| {
        if let Some(parent) = lock.parent() {
            writes::create_dir_all(parent, None)?;
        }
        let mut options = fs::OpenOptions::new();
        let handle = writes::open(options.create(true).truncate(false).write(true), lock)?;
        handle.lock()?;
        Ok(handle)
    })();
    locked.map_err(|error| writes::failed_to_write(Place::Data, lock, error))
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    fn dir(platform: Platform, variables: &[(&str, &str)], home: Option<&str>) -> Option<PathBuf> {
        let variable = |name: &str| {
            let found = variables.iter().find(|(known, _)| *known == name);
            found.map(|(_, value)| OsString::from(value))
        };
        config_dir(platform, &variable, home.map(PathBuf::from))
    }

    #[test]
    fn ui6_every_platform_has_its_configuration_directory() {
        let home = Some("/home/me");
        for (platform, variables, expected) in [
            (
                Platform::Macos,
                &[("XDG_CONFIG_HOME", "/xdg"), ("APPDATA", "/roaming")][..],
                "/home/me/Library/Application Support/webcyclone",
            ),
            (Platform::Linux, &[], "/home/me/.config/webcyclone"),
            (
                Platform::Linux,
                &[("XDG_CONFIG_HOME", "/xdg")],
                "/xdg/webcyclone",
            ),
            (
                Platform::Linux,
                &[("XDG_CONFIG_HOME", "relative")],
                "/home/me/.config/webcyclone",
            ),
            (
                Platform::Linux,
                &[("XDG_CONFIG_HOME", "")],
                "/home/me/.config/webcyclone",
            ),
            (
                Platform::Windows,
                &[("APPDATA", "/roaming")],
                "/roaming/webcyclone",
            ),
            (
                Platform::Windows,
                &[],
                "/home/me/AppData/Roaming/webcyclone",
            ),
        ] {
            assert_eq!(
                dir(platform, variables, home),
                Some(PathBuf::from(expected)),
                "{platform:?} {variables:?}"
            );
        }
        for platform in [Platform::Macos, Platform::Linux, Platform::Windows] {
            assert_eq!(dir(platform, &[], None), None, "{platform:?}");
            assert_eq!(dir(platform, &[], Some("")), None, "{platform:?}");
        }
    }

    #[test]
    fn sec3_every_platform_has_its_data_directory() {
        let data = |platform, variables: &[(&str, &str)], home: Option<&str>| {
            let variable = |name: &str| {
                let found = variables.iter().find(|(known, _)| *known == name);
                found.map(|(_, value)| OsString::from(value))
            };
            data_dir(platform, &variable, home.map(PathBuf::from))
        };
        let home = Some("/home/me");
        for (platform, variables, expected) in [
            (
                Platform::Macos,
                &[("XDG_DATA_HOME", "/xdg"), ("LOCALAPPDATA", "/local")][..],
                "/home/me/Library/Application Support/webcyclone-data",
            ),
            (
                Platform::Macos,
                &[("WEBCYCLONE_CONFIG_DIR", "/clean")],
                "/clean",
            ),
            (Platform::Linux, &[], "/home/me/.local/share/webcyclone"),
            (
                Platform::Linux,
                &[("XDG_DATA_HOME", "/xdg")],
                "/xdg/webcyclone",
            ),
            (
                Platform::Linux,
                &[("XDG_DATA_HOME", "relative")],
                "/home/me/.local/share/webcyclone",
            ),
            (
                Platform::Windows,
                &[("LOCALAPPDATA", "/local"), ("APPDATA", "/roaming")],
                "/local/webcyclone",
            ),
            (Platform::Windows, &[], "/home/me/AppData/Local/webcyclone"),
            (
                Platform::Linux,
                &[
                    ("WEBCYCLONE_CONFIG_DIR", "/clean"),
                    ("XDG_DATA_HOME", "/xdg"),
                ],
                "/clean",
            ),
        ] {
            assert_eq!(
                data(platform, variables, home),
                Some(PathBuf::from(expected)),
                "{platform:?} {variables:?}"
            );
        }
        assert_eq!(data(Platform::Linux, &[], None), None);
    }

    #[test]
    fn sec2_what_the_application_keeps_is_outside_of_the_project() {
        let paths = Paths::new("/config");
        assert_eq!(paths.data_dir(), Path::new("/config"));
        assert_eq!(paths.downloads(), Path::new("/config/downloads"));
        assert_eq!(
            paths.trusted_projects(),
            Path::new("/config/trusted-projects.toml")
        );
    }

    /// docs/decisions/0069, question 4: on macOS the data is not in the directory of the settings, which stage
    /// 5 makes a repository of the agent; the variable still names one directory for both.
    #[test]
    fn sec2_on_macos_the_data_has_a_directory_of_its_own() {
        let variable = |name: &str| (name == "HOME").then(|| OsString::from("/home/me"));
        let home = Some(PathBuf::from("/home/me"));
        let config = config_dir(Platform::Macos, &variable, home.clone()).unwrap();
        let data = data_dir(Platform::Macos, &variable, home).unwrap();
        assert_ne!(config, data, "the settings and the data are apart");
        assert_eq!(config.parent(), data.parent(), "next to each other");
        let paths = Paths::with_data(&config, &data, Some(config.clone()));
        assert_eq!(paths.settings(), config.join("settings.toml"));
        assert_eq!(paths.keymap(), config.join("keymap.toml"));
        assert_eq!(paths.trusted_projects(), data.join("trusted-projects.toml"));
        assert_eq!(paths.downloads(), data.join("downloads"));
        assert_eq!(paths.plugin_data(), data.join("plugin-data"));
        assert_eq!(paths.old_data_dir(), Some(config.as_path()));
        assert_eq!(
            Paths::new("/clean").old_data_dir(),
            None,
            "one directory: nothing moves"
        );
    }

    /// The old place with the files of an older build, and the new one, empty.
    struct Moving {
        _dir: tempfile::TempDir,
        old: PathBuf,
        new: PathBuf,
    }

    impl Moving {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let old = dir.path().join("webcyclone");
            let new = dir.path().join("webcyclone-data");
            fs::create_dir_all(old.join("downloads/node-22")).unwrap();
            fs::write(old.join("downloads/node-22/node"), "binary").unwrap();
            fs::write(old.join("settings.toml"), "[ui]\n").unwrap();
            for name in MOVED_DATA {
                fs::write(old.join(name), format!("old {name}")).unwrap();
            }
            fs::write(old.join("trusted-projects.lock"), "").unwrap();
            Self {
                _dir: dir,
                old,
                new,
            }
        }

        fn paths(&self) -> Paths {
            Paths::with_data(&self.old, &self.new, Some(self.old.clone()))
        }

        fn read(dir: &Path, name: &str) -> Option<String> {
            fs::read_to_string(dir.join(name)).ok()
        }
    }

    /// docs/decisions/0069, question 4: the data of an older build moves by its names; the settings and the
    /// downloads stay; a second start moves nothing.
    #[test]
    fn sec2_the_data_of_an_older_build_moves_once() {
        let f = Moving::new();
        assert_eq!(f.paths().move_old_data(), Vec::new());
        for name in MOVED_DATA {
            assert_eq!(
                Moving::read(&f.new, name),
                Some(format!("old {name}")),
                "{name}"
            );
            assert_eq!(
                Moving::read(&f.old, name),
                None,
                "{name} left the old place"
            );
        }
        assert!(f.old.join("settings.toml").is_file(), "the settings stay");
        assert!(
            f.old.join("downloads/node-22/node").is_file(),
            "the downloads stay"
        );
        assert!(
            !f.new.join("downloads").exists(),
            "and are downloaded again"
        );
        assert!(
            !f.new.join("trusted-projects.lock").exists(),
            "a lock is made anew"
        );
        assert_eq!(
            f.paths().move_old_data(),
            Vec::new(),
            "nothing more to move"
        );
    }

    /// A start that was cut in the middle of the move: what moved is in the new place, the rest moves at the
    /// next start; a file the new build wrote meanwhile is never replaced.
    #[test]
    fn sec2_a_move_cut_in_the_middle_goes_on_at_the_next_start() {
        let f = Moving::new();
        fs::create_dir_all(&f.new).unwrap();
        // The first start moved one file and ended; the new build wrote the recent projects after it.
        fs::rename(f.old.join("session.toml"), f.new.join("session.toml")).unwrap();
        fs::write(f.new.join("recent-projects.toml"), "new recent").unwrap();
        assert_eq!(f.paths().move_old_data(), Vec::new());
        assert_eq!(
            Moving::read(&f.new, "session.toml").unwrap(),
            "old session.toml"
        );
        assert_eq!(
            Moving::read(&f.new, "trusted-projects.toml").unwrap(),
            "old trusted-projects.toml"
        );
        assert_eq!(
            Moving::read(&f.new, "recent-projects.toml").unwrap(),
            "new recent",
            "not replaced"
        );
        assert_eq!(
            Moving::read(&f.old, "recent-projects.toml").unwrap(),
            "old recent-projects.toml",
            "nothing is lost: the old one stays where it was"
        );
    }

    /// An older build runs next to the new one and keeps trusting projects in its own file while the new one
    /// moves: every project it trusted is in one of the two files, and a later start never puts the file of the
    /// old build over the one that moved.
    #[test]
    fn sec2_an_older_build_next_to_the_new_one_loses_nothing() {
        use crate::trust::TrustedProjects;

        let f = Moving::new();
        fs::remove_file(f.old.join("trusted-projects.toml")).unwrap();
        let old_build = TrustedProjects::new(Some(f.old.join("trusted-projects.toml")));
        crate::testing::wait(old_build.add(Path::new("/projects/0"))).unwrap();
        let writer = {
            let old_build = old_build.clone();
            std::thread::spawn(move || {
                for number in 1..40 {
                    crate::testing::wait(
                        old_build.add(&PathBuf::from(format!("/projects/{number}"))),
                    )
                    .unwrap();
                }
            })
        };
        for _ in 0..20 {
            assert_eq!(f.paths().move_old_data(), Vec::new());
        }
        writer.join().unwrap();
        let moved = TrustedProjects::new(Some(f.new.join("trusted-projects.toml")));
        for number in 0..40 {
            let root = PathBuf::from(format!("/projects/{number}"));
            let kept = moved.contains(&root).unwrap() || old_build.contains(&root).unwrap();
            assert!(kept, "{} is in neither file", root.display());
        }
        let before = fs::read(f.new.join("trusted-projects.toml")).unwrap();
        crate::testing::wait(old_build.add(Path::new("/projects/late"))).unwrap();
        assert_eq!(f.paths().move_old_data(), Vec::new());
        let after = fs::read(f.new.join("trusted-projects.toml")).unwrap();
        assert_eq!(before, after, "the new file stays the new one");
    }

    /// Two processes of the new build start at once: each file ends in the new place once, with what it had.
    #[test]
    fn sec2_two_processes_that_move_at_once_lose_nothing() {
        for _ in 0..20 {
            let f = Moving::new();
            let paths = f.paths();
            let both: Vec<_> = (0..2)
                .map(|_| {
                    let paths = paths.clone();
                    std::thread::spawn(move || paths.move_old_data())
                })
                .collect();
            for moving in both {
                assert_eq!(moving.join().unwrap(), Vec::new());
            }
            for name in MOVED_DATA {
                assert_eq!(
                    Moving::read(&f.new, name),
                    Some(format!("old {name}")),
                    "{name}"
                );
                assert_eq!(Moving::read(&f.old, name), None, "{name}");
            }
        }
    }

    /// docs/decisions/0046, 0047: the system refuses the move. Each file says so, the old files stay as they
    /// were, and the next start moves them.
    #[test]
    fn rel1_a_refused_move_is_a_message_and_the_files_stay() {
        let f = Moving::new();
        fs::create_dir_all(&f.new).unwrap();
        let refused = crate::writes::refuse(&f.new, 1);
        let problems = f.paths().move_old_data();
        let codes: Vec<_> = problems.iter().map(|error| error.code.as_str()).collect();
        assert_eq!(codes, ["paths.data-not-moved"; 3], "{problems:#?}");
        assert!(
            problems[0].place.contains("trusted-projects.toml"),
            "{}",
            problems[0].place
        );
        // docs/decisions/0114: who refused first, and that the next start moves it.
        assert!(
            problems[0].fix.starts_with(
                "a program that protects this computer, or the system, did not answer in time"
            ) && problems[0]
                .fix
                .contains("moves by itself at the next start of WebCyclone"),
            "{}",
            problems[0].fix
        );
        for name in MOVED_DATA {
            assert_eq!(
                Moving::read(&f.old, name),
                Some(format!("old {name}")),
                "{name} stays"
            );
        }
        drop(refused);
        assert_eq!(f.paths().move_old_data(), Vec::new());
        assert_eq!(
            Moving::read(&f.new, "session.toml").unwrap(),
            "old session.toml"
        );
    }

    #[test]
    fn ui6_a_variable_replaces_the_directory_on_every_platform() {
        for platform in [Platform::Macos, Platform::Linux, Platform::Windows] {
            let variables = [("WEBCYCLONE_CONFIG_DIR", "/clean"), ("APPDATA", "/roaming")];
            for home in [Some("/home/me"), None] {
                let expected = Some(PathBuf::from("/clean"));
                assert_eq!(dir(platform, &variables, home), expected, "{platform:?}");
            }
            let empty = [("WEBCYCLONE_CONFIG_DIR", "")];
            assert_eq!(
                dir(platform, &empty, Some("/home/me")),
                dir(platform, &[], Some("/home/me")),
                "an empty variable is as good as none"
            );
        }
    }

    #[test]
    fn ui6_the_files_have_fixed_names() {
        let paths = Paths::new("/config");
        assert_eq!(paths.config_dir(), Path::new("/config"));
        assert_eq!(paths.settings(), Path::new("/config/settings.toml"));
        assert_eq!(paths.keymap(), Path::new("/config/keymap.toml"));
        assert_eq!(
            Paths::project_settings(Path::new("/work/app")),
            Path::new("/work/app/.webcyclone/settings.toml")
        );
    }

    /// PL-20, docs/decisions/0073: the global plugins are configured by the user like the settings, the ones of a
    /// project are in it, what the host compiles is kept with the data, which is apart from the settings on macOS.
    #[test]
    fn pl20_the_folders_of_the_plugins_and_their_cache() {
        let paths = Paths::with_data("/config", "/data", None);
        assert_eq!(paths.plugins(), Path::new("/config/plugins"));
        assert_eq!(
            Paths::project_plugins(Path::new("/work/app")),
            Path::new("/work/app/.webcyclone/plugins")
        );
        assert_eq!(paths.plugin_cache(), Path::new("/data/plugin-cache"));
        let one = Paths::new("/config");
        assert_eq!(one.plugin_cache(), Path::new("/config/plugin-cache"));
    }

    /// The environment of the test process has a home directory.
    #[test]
    fn ui6_the_directory_of_the_user_is_absolute() {
        let paths = Paths::of_user().unwrap();
        assert!(paths.config_dir().is_absolute(), "{paths:?}");
    }

    /// The test runs itself with the variable.
    #[test]
    fn ui6_the_environment_of_the_process_is_used() {
        const NAME: &str = "paths::tests::ui6_the_environment_of_the_process_is_used";
        const DIR: &str = "clean-profile";

        if env::var_os(CONFIG_DIR_VARIABLE).is_some_and(|dir| dir == DIR) {
            let expected = env::current_dir().unwrap().join(DIR);
            assert_eq!(Paths::of_user(), Ok(Paths::new(expected)));
            return;
        }
        let mut again = Command::new(env::current_exe().unwrap());
        let again = again.args([NAME, "--exact"]).env(CONFIG_DIR_VARIABLE, DIR);
        let output = again.output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{text}");
        assert!(text.contains("1 passed"), "{text}");
    }
}
