//! What tells one directory from another (UI-8, docs/decisions/0044): its real path, and the device and the number of
//! its file where the system has them. One directory may have two real paths: on macOS every file of the disk of the
//! system is under `/System/Volumes/Data` too, by a link that is not a symbolic one. The functions read the disk: not
//! for the main thread (AR-4).

use std::path::{Path, PathBuf};

use rust_i18n::t;
use webcyclone_core::{ErrorCode, api::errors::ApiError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directory {
    pub real: PathBuf,
    pub identity: Option<(u64, u64)>,
}

impl Directory {
    /// The directory of a path, as the disk has it now.
    pub fn of(path: &Path) -> Self {
        let real = real_path(path);
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt as _;
            std::fs::metadata(&real)
                .ok()
                .map(|found| (found.dev(), found.ino()))
        };
        #[cfg(not(unix))]
        let identity = None;
        Self { real, identity }
    }

    /// A directory nobody looked at yet: its path as it is known.
    pub fn unseen(path: &Path) -> Self {
        Self {
            real: std::path::absolute(path).unwrap_or_else(|_| path.to_owned()),
            identity: None,
        }
    }

    /// Whether it is the same directory as the one with this real path and this identity.
    pub fn is(&self, real: &Path, identity: Option<(u64, u64)>) -> bool {
        self.real == real || (self.identity.is_some() && self.identity == identity)
    }
}

/// The path without symbolic links, `.` and `..`; of a directory that is not there, the absolute one.
pub fn real_path(path: &Path) -> PathBuf {
    match path.canonicalize() {
        Ok(real) => real,
        Err(_) => std::path::absolute(path).map_or_else(
            |_| path.to_owned(),
            |absolute| absolute.components().collect(),
        ),
    }
}

/// The directory of a path that is to be opened as a project; what is not a directory is not opened, the error says
/// why.
pub fn look(path: &Path) -> Result<Directory, ApiError> {
    match std::fs::metadata(path) {
        Ok(found) if found.is_dir() => Ok(Directory::of(path)),
        Ok(_) => Err(not_opened(path, None)),
        Err(error) => Err(not_opened(path, Some(error))),
    }
}

/// Why a directory is not opened: it is a file, or it is not there.
pub fn not_opened(path: &Path, error: Option<std::io::Error>) -> ApiError {
    let why = match error {
        None => t!("open.not_a_directory").into_owned(),
        Some(error) => t!("open.not_there", reason = error.to_string()).into_owned(),
    };
    let place = t!("open.project", path = path.display().to_string());
    ErrorCode::ProjectNotADirectory.error(place, why, t!("open.expected"), t!("open.fix"))
}

/// Why the dialog of the system that asks for a directory was not shown.
pub fn no_dialog(reason: &str) -> ApiError {
    ErrorCode::SystemCannotOpen.error(
        t!("open.dialog"),
        t!("open.no_dialog", reason = reason),
        t!("open.expected"),
        t!("open.no_dialog_fix"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-8: a directory is the same by any of its paths — a symbolic link, `..`, the number of its file —, and another
    /// one is not.
    #[test]
    fn rs3_ui8_a_directory_is_the_same_by_every_path() {
        let work = tempfile::tempdir().unwrap();
        let app = work.path().join("app");
        std::fs::create_dir(&app).unwrap();
        std::fs::create_dir(work.path().join("lib")).unwrap();
        let real = Directory::of(&app);
        let dotted = Directory::of(&work.path().join("lib/../app"));
        assert_eq!(dotted, real);
        assert!(real.is(&dotted.real, None));
        // By the file of the directory, when the path is another one.
        assert!(real.is(Path::new("/elsewhere"), dotted.identity) || cfg!(not(unix)));
        let lib = Directory::of(&work.path().join("lib"));
        assert!(!real.is(&lib.real, lib.identity));
        // Two directories nobody looked at are not the same because neither has a number.
        let (a, b) = (
            Directory::unseen(Path::new("/a")),
            Directory::unseen(Path::new("/b")),
        );
        assert!(!a.is(&b.real, b.identity));
        #[cfg(unix)]
        {
            let link = work.path().join("link");
            std::os::unix::fs::symlink(&app, &link).unwrap();
            assert_eq!(Directory::of(&link), real);
        }
    }

    /// UI-8: only a directory opens as a project; a file and a path that is not there say why.
    #[test]
    fn rs3_ui8_only_a_directory_opens() {
        let work = tempfile::tempdir().unwrap();
        let file = work.path().join("file.txt");
        std::fs::write(&file, "").unwrap();
        assert_eq!(look(work.path()), Ok(Directory::of(work.path())));
        let error = look(&file).unwrap_err();
        assert_eq!(error.code, "project.not-a-directory");
        assert_eq!(error.message, t!("open.not_a_directory"));
        let error = look(&work.path().join("gone")).unwrap_err();
        assert!(
            error
                .message
                .starts_with("there is no such file or directory"),
            "{}",
            error.message
        );
    }
}
