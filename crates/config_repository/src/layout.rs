//! Where the repository is: the one place of the decision (docs/decisions/0094).
//!
//! The working tree is the directory of the settings (`settings.toml`, `keymap.toml`, `plugins/`). The directory of
//! git is `configuration.git` in the data directory of the application, not `.git` in the directory of the
//! settings, as decision 2 of the plan of stage 5 said: a `.git` there makes the settings a nested repository for a
//! person who keeps them in their own repository of dotfiles (their repository stops seeing the files), and meets
//! the `.git` of a person who made the directory a repository themselves (report of the probe of the repository,
//! question 2; question 1 of docs/decisions/0091 to the owner, taken as recommended until the owner answers). With
//! `WEBCYCLONE_CONFIG_DIR` the data is in the same directory: `<directory>/configuration.git`.
//!
//! An answer of the owner that moves it changes [`Layout::of`] and nothing else: every other place takes the layout
//! from here.

use std::path::{Path, PathBuf};

use webcyclone_core::Paths;

/// The name of the directory of git in the data directory.
pub const GIT_DIR: &str = "configuration.git";

/// Where a repository is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The directory of the settings.
    pub work_tree: PathBuf,
    /// The directory of git.
    pub git_dir: PathBuf,
}

impl Layout {
    /// The repository of the configuration of the files of the user.
    pub fn of(paths: &Paths) -> Self {
        Self::separate(paths.config_dir(), paths.data_dir())
    }

    /// `<data>/configuration.git`, the working tree in the directory of the settings.
    pub fn separate(settings: &Path, data: &Path) -> Self {
        Self {
            work_tree: settings.to_path_buf(),
            git_dir: data.join(GIT_DIR),
        }
    }

    /// `<settings>/.git`: what decision 2 of the plan said. Only for the tests that show why it is not taken.
    #[cfg(test)]
    pub fn inside(settings: &Path) -> Self {
        Self {
            work_tree: settings.to_path_buf(),
            git_dir: settings.join(".git"),
        }
    }

    /// Whether the directory of git is `.git` of the working tree.
    pub(crate) fn is_inside(&self) -> bool {
        self.git_dir == self.work_tree.join(".git")
    }
}
