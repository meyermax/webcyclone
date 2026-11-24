//! Where the files of the user and of a project are (docs/decisions, settings files).

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

use crate::{
    api::{errors::ApiError, keymap::Platform},
    error::ErrorCode,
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

/// The files of the user. Only names: nothing is read or created here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    config_dir: PathBuf,
}

impl Paths {
    /// The files in this directory.
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        Self {
            config_dir: config_dir.into(),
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
        match config_dir(platform, &|name| env::var_os(name), home) {
            // A relative name must not change its meaning with the current directory.
            Some(dir) => Ok(Self::new(std::path::absolute(&dir).unwrap_or(dir))),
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
