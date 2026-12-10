//! Reading and writing a settings file. Everything here waits for the disk (AR-4).

use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
};

use super::diagnostic::Problem;
use crate::{
    error::ErrorCode,
    writes::{self, Failure, Place},
};

/// A file that is bigger was not written by a person, and reading it must not take the memory.
const MAX_BYTES: u64 = 1024 * 1024;

/// The text of a file. `None` when there is no file.
pub(super) fn read(path: &Path) -> Result<Option<String>, Problem> {
    let unreadable = |message: String| {
        Problem::of_file(
            ErrorCode::SettingsUnreadableFile,
            message,
            "a file that can be read",
            "correct the file and read the settings again; until then the values from before the error \
             are used",
        )
    };
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(error.to_string())),
    };
    // Also before opening: opening a pipe waits for its other end.
    if !metadata.is_file() {
        return Err(unreadable("it is not a file".to_owned()));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| unreadable(error.to_string()))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(unreadable(format!("it is bigger than {MAX_BYTES} bytes")));
    }
    let text = String::from_utf8(bytes).map_err(|error| {
        let valid = &error.as_bytes()[..error.utf8_error().valid_up_to()];
        let mut problem = unreadable("the text is not UTF-8".to_owned());
        problem.line = Some(valid.iter().filter(|byte| **byte == b'\n').count() + 1);
        problem
    })?;
    Ok(Some(text))
}

/// Replaces the text of a file, or creates it with its directories. Whoever reads the file sees the
/// old text or the new one; after an error the old one stays. `place`: whose file it is, for the process
/// to learn how the write ended (docs/decisions/0047). One try: the error carries why it failed.
pub(super) fn replace(path: &Path, text: &str, place: Place) -> io::Result<()> {
    let written = replace_with(path, |file| file.write_all(text.as_bytes()));
    writes::ended(place, path, written)
}

/// The problem of a write of a file of the settings that failed, with what to do (docs/decisions/0047, 0114).
pub(super) fn unwritten(error: &io::Error) -> Problem {
    let failure = Failure::found_in(error).unwrap_or(Failure::Other);
    Problem::of_file(
        ErrorCode::SettingsUnwritableFile,
        error.to_string(),
        "a file that can be written",
        fix(failure),
    )
}

/// What the user does about a setting that was not written: it follows from why (docs/decisions/0047).
fn fix(failure: Failure) -> &'static str {
    match failure {
        Failure::NoRoom => "make room on the disk, then change the setting again",
        Failure::ReadOnlyDisk => "the disk can only be read: the setting cannot be kept there",
        Failure::NotPermitted => {
            "allow to write the file and its directory, then change the setting again"
        }
        Failure::RefusedToProcess => REFUSED_FIX,
        Failure::Other => {
            "check the disk and the directory of the file, then change the setting again"
        }
    }
}

/// The words of `writes::refused_once_fix` for a setting (docs/decisions/0114), which a test compares.
const REFUSED_FIX: &str = "a program that protects this computer, or the system, did not answer in time or refused \
    this running WebCyclone: change the setting again in a minute; only if it is refused again and again, quit \
    WebCyclone, start it again and change the setting again; if that does not help either, ask the administrators of \
    this computer to allow WebCyclone";

fn replace_with(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let target = target(path)?;
    let directory = target.parent().unwrap_or(Path::new(""));
    let permissions = match fs::metadata(&target) {
        Ok(metadata) if metadata.permissions().readonly() => {
            // The rename would not notice.
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the file is read-only",
            ));
        }
        Ok(metadata) => Some(metadata.permissions()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };

    writes::create_dir_all(directory, None)?;
    let (temporary, mut file) = Temporary::create(&target)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)?;
    }
    write(&mut file)?;
    // The new text must be on the disk before the name points to it.
    file.sync_all()?;
    drop(file);
    writes::rename(&temporary.0, &target)
}

/// The file itself when the path is a symbolic link: the link stays, as people who keep their
/// settings elsewhere expect.
fn target(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if fs::symlink_metadata(path).is_ok() {
                return Err(io::Error::new(
                    error.kind(),
                    "it is a symbolic link to a file that does not exist",
                ));
            }
            Ok(path.to_owned())
        }
        result => result,
    }
}

/// A file next to the one that will be replaced. It is removed unless it was renamed.
struct Temporary(PathBuf);

impl Temporary {
    fn create(target: &Path) -> io::Result<(Self, File)> {
        static NUMBER: AtomicU64 = AtomicU64::new(0);

        let mut name = OsString::from(".");
        name.push(target.file_name().unwrap_or_default());
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        name.push(format!(".{}-{number}.tmp", process::id()));
        let path = target.with_file_name(name);
        let file = writes::create_new(&path)?;
        Ok((Self(path), file))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        // After the rename there is no such file.
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::testing::TempDir;

    /// QA-4, REL-1: the words about a refusal of the process are the ones of every place (docs/decisions/0114).
    #[test]
    fn rel1_a_refused_setting_says_first_who_refused_and_to_try_in_a_minute() {
        assert_eq!(
            fix(Failure::RefusedToProcess),
            writes::refused_once_fix(
                "change the setting again in a minute",
                "quit WebCyclone, start it again and change the setting again",
            )
        );
    }

    fn names(directory: &Path) -> Vec<String> {
        let entries = fs::read_dir(directory).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    }

    #[test]
    fn ui6_a_file_is_created_with_its_directories_and_replaced() {
        let dir = TempDir::new();
        let file = dir.path("a/b/settings.toml");
        assert!(matches!(read(&file), Ok(None)));

        replace(&file, "one", Place::Data).unwrap();
        assert_eq!(read(&file).unwrap().as_deref(), Some("one"));
        replace(&file, "2", Place::Data).unwrap();
        assert_eq!(read(&file).unwrap().as_deref(), Some("2"));
        assert_eq!(names(&dir.path("a/b")), ["settings.toml"]);
    }

    /// Wherever writing fails, the file has its old text and nothing is left behind.
    #[test]
    fn ui6_a_failure_in_the_middle_leaves_the_old_file() {
        let dir = TempDir::new();
        let file = dir.path("settings.toml");
        fs::write(&file, "old text").unwrap();

        let error = replace_with(&file, |temporary| {
            temporary.write_all(b"new")?;
            Err(io::Error::other("the disk is full"))
        });
        assert_eq!(error.unwrap_err().to_string(), "the disk is full");
        assert_eq!(fs::read_to_string(&file).unwrap(), "old text");
        assert_eq!(names(&dir.path("")), ["settings.toml"]);

        let panic = std::panic::catch_unwind(|| {
            replace_with(&file, |temporary| {
                temporary.write_all(b"new")?;
                panic!("a defect");
            })
        });
        assert!(panic.is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "old text");
        assert_eq!(names(&dir.path("")), ["settings.toml"]);

        // The last step fails: a file cannot replace a directory.
        let directory = dir.path("directory");
        fs::create_dir(&directory).unwrap();
        let problem = unwritten(&replace(&directory, "new", Place::Data).unwrap_err());
        assert_eq!(problem.code.as_str(), "settings.unwritable-file");
        assert!(directory.is_dir());
        assert_eq!(names(&dir.path("")), ["directory", "settings.toml"]);
    }

    /// Until the new text is complete, readers see the old one.
    #[test]
    fn ui6_a_reader_never_sees_a_half_written_file() {
        let dir = TempDir::new();
        let file = dir.path("settings.toml");
        fs::write(&file, "old text").unwrap();
        replace_with(&file, |temporary| {
            temporary.write_all(b"new ")?;
            assert_eq!(fs::read_to_string(&file)?, "old text");
            temporary.write_all(b"text")
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "new text");
    }

    #[test]
    fn ui6_what_is_not_a_text_file_is_a_problem_and_not_a_crash() {
        let dir = TempDir::new();
        let problem = |path: &Path| {
            let problem = read(path).unwrap_err();
            assert_eq!(problem.code.as_str(), "settings.unreadable-file");
            (problem.line, problem.message)
        };

        assert_eq!(
            problem(&dir.path("")),
            (None, "it is not a file".to_owned())
        );
        let bytes = dir.path("bytes");
        fs::write(&bytes, b"a = 1\nb = \"\xff\"\n").unwrap();
        assert_eq!(
            problem(&bytes),
            (Some(2), "the text is not UTF-8".to_owned())
        );
        let big = dir.path("big");
        fs::write(&big, "#".repeat(1024 * 1024)).unwrap();
        assert!(matches!(read(&big), Ok(Some(_))));
        fs::write(&big, "#".repeat(1024 * 1024 + 1)).unwrap();
        assert_eq!(
            problem(&big),
            (None, "it is bigger than 1048576 bytes".to_owned())
        );
        // A part of the path is a file.
        problem(&bytes.join("settings.toml"));
    }

    #[cfg(unix)]
    mod unix {
        use std::{
            os::unix::fs::{PermissionsExt as _, symlink},
            sync::mpsc,
            thread,
            time::Duration,
        };

        use super::*;

        #[test]
        fn ui6_a_symbolic_link_stays_a_link() {
            let dir = TempDir::new();
            let (file, link) = (dir.path("dotfiles/settings.toml"), dir.path("link.toml"));
            replace(&file, "old", Place::Data).unwrap();
            symlink("dotfiles/settings.toml", &link).unwrap();
            replace(&link, "new", Place::Data).unwrap();

            assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
            assert_eq!(fs::read_to_string(&file).unwrap(), "new");
            assert_eq!(names(&dir.path("")), ["dotfiles", "link.toml"]);

            fs::remove_file(&file).unwrap();
            let problem = unwritten(&replace(&link, "new", Place::Data).unwrap_err());
            assert!(
                problem.message.contains("symbolic link"),
                "{}",
                problem.message
            );
            assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        }

        #[test]
        fn ui6_the_permissions_of_the_file_are_kept() {
            let dir = TempDir::new();
            let file = dir.path("settings.toml");
            fs::write(&file, "old").unwrap();
            let mode = |mode| fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();

            mode(0o600);
            replace(&file, "new", Place::Data).unwrap();
            let permissions = fs::metadata(&file).unwrap().permissions();
            assert_eq!(permissions.mode() & 0o777, 0o600);

            mode(0o400);
            let problem = unwritten(&replace(&file, "newer", Place::Data).unwrap_err());
            assert_eq!(problem.message, "the file is read-only");
            assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        }

        /// Opening a pipe waits until something writes to it.
        #[test]
        fn ar4_a_pipe_is_not_opened() {
            let dir = TempDir::new();
            let pipe = dir.path("settings.toml");
            let made = process::Command::new("mkfifo").arg(&pipe).status().unwrap();
            assert!(made.success());
            let (sender, result) = mpsc::channel();
            thread::spawn(move || sender.send(read(&pipe)));
            let result = result.recv_timeout(Duration::from_secs(10));
            let problem = result.expect("the pipe is not opened").unwrap_err();
            assert_eq!(problem.message, "it is not a file");
        }
    }
}
