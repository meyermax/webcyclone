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
/// The directory of WebCyclone inside a project.
const PROJECT_DIRECTORY: &str = ".webcyclone";
const SETTINGS: &str = "settings.toml";
const KEYMAP: &str = "keymap.toml";
const DOWNLOADS: &str = "downloads";
const TRUSTED_PROJECTS: &str = "trusted-projects.toml";
const PLUGINS: &str = "plugins";
const PLUGIN_CACHE: &str = "plugin-cache";

/// The files of the user. Only names: nothing is read or created here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    config_dir: PathBuf,
    data_dir: PathBuf,
}

impl Paths {
    /// The files in this directory, both what the user configures and what the application keeps.
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        let config_dir = config_dir.into();
        Self {
            data_dir: config_dir.clone(),
            config_dir,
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
                Ok(Self {
                    data_dir: data_dir.unwrap_or_else(|| config_dir.clone()),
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

    /// What the host of plugins compiles once and keeps between the runs: the engine module and the converter
    /// of TypeScript compiled by wasmtime (docs/decisions/0071, 0076).
    pub fn plugin_cache(&self) -> PathBuf {
        self.data_dir.join(PLUGIN_CACHE)
    }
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

/// Where the application keeps its data: on macOS the same directory as the settings, elsewhere the one
/// the system has for data. With [`CONFIG_DIR_VARIABLE`] everything is in that directory.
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
        Platform::Macos => home?.join("Library/Application Support"),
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
            fs::create_dir_all(parent)?;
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
            fs::create_dir_all(parent)?;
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
                "/home/me/Library/Application Support/webcyclone",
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

    /// PL-20: the global plugins are configured by the user like the settings, the ones of a project are in it,
    /// what the host compiles is kept with the data.
    #[test]
    fn pl20_the_folders_of_the_plugins_and_their_cache() {
        let paths = Paths::new("/config");
        assert_eq!(paths.plugins(), Path::new("/config/plugins"));
        assert_eq!(
            Paths::project_plugins(Path::new("/work/app")),
            Path::new("/work/app/.webcyclone/plugins")
        );
        assert_eq!(paths.plugin_cache(), Path::new("/config/plugin-cache"));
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
