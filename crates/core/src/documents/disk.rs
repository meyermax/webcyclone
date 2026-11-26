//! Text files on the disk: reading, writing that never leaves half of a file, and what tells one state of
//! a file from another. Every function here waits for the disk: not for the thread that draws (AR-4).

use std::{
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

use super::text_file::{self, NotText, TextFile};
use crate::{api::errors::ApiError, error::ErrorCode};

/// A bigger file is not opened: the editor would take seconds for it, a language server minutes.
pub const TEXT_LIMIT: u64 = 32 * 1024 * 1024;

/// Which file it is, whatever it is called: a file under two names, through a link or with the name
/// written another way (NFC and NFD, the case on a system that ignores it), is one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileId {
    pub device: u64,
    pub inode: u64,
}

/// What changes when a file is written. Equal stamps are taken for the same content without reading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// Absent where the system does not say.
    pub id: Option<FileId>,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

impl Stamp {
    fn of(metadata: &fs::Metadata) -> Self {
        Self {
            id: file_id(metadata),
            size: metadata.len(),
            modified: metadata.modified().ok(),
        }
    }
}

/// A text file as it was read.
#[derive(Clone, Debug)]
pub struct ReadFile {
    pub file: TextFile,
    pub stamp: Stamp,
    /// Of the bytes: tells the content that the application wrote from another one.
    pub hash: u64,
}

/// The stamp of a file, following symbolic links.
pub fn stamp(path: &Path) -> io::Result<Stamp> {
    fs::metadata(path).map(|metadata| Stamp::of(&metadata))
}

/// A hash of the content of a file. Not for security: it only tells whether something changed.
pub fn hash(bytes: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};

    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Reads a text file. `name` is how the documents call it, for the errors.
pub fn read(path: &Path, name: &str) -> Result<ReadFile, ApiError> {
    let (bytes, stamp) = read_bytes(path, name)?;
    let file = text_file::decode(&bytes).map_err(|why| not_text(name, why))?;
    Ok(ReadFile {
        file,
        stamp,
        hash: hash(&bytes),
    })
}

/// The bytes of a file that may be a text, with the stamp they belong to.
pub fn read_bytes(path: &Path, name: &str) -> Result<(Vec<u8>, Stamp), ApiError> {
    let unreadable = |error: io::Error| read_error(name, &error);
    // Opening a pipe or reading a device might never end.
    let metadata = fs::metadata(path).map_err(unreadable)?;
    if metadata.is_dir() {
        return Err(ErrorCode::DocumentsNotText.error(
            place(name),
            "it is a directory",
            "the path of a text file",
            "pass the path of a file",
        ));
    }
    if !metadata.is_file() {
        return Err(ErrorCode::DocumentsNotText.error(
            place(name),
            "it is not a regular file",
            "the path of a text file",
            "open another file",
        ));
    }
    if metadata.len() > TEXT_LIMIT {
        return Err(too_big(name, metadata.len()));
    }
    let bytes = fs::read(path).map_err(unreadable)?;
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if size > TEXT_LIMIT {
        return Err(too_big(name, size));
    }
    // The stamp of what was read: the file may have changed after the first look.
    let stamp = Stamp {
        size,
        ..Stamp::of(&metadata)
    };
    Ok((bytes, stamp))
}

/// Writes a file so that it is either the old one or the new one: through a temporary file next to it,
/// which takes the place of the old one. A symbolic link stays a link, the file it leads to is written. A
/// file with more than one name is written in place, or its other names would keep the old content.
///
/// The permissions of the old file stay. Returns the stamp of the new one.
pub fn write(path: &Path, bytes: &[u8], name: &str) -> Result<Stamp, ApiError> {
    write_file(path, bytes).map_err(|error| write_error(name, &error))
}

fn write_file(path: &Path, bytes: &[u8]) -> io::Result<Stamp> {
    let is_link = fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink());
    let target = match is_link {
        true => fs::canonicalize(path)?,
        false => path.to_owned(),
    };
    let existing = fs::metadata(&target).ok();
    if existing.as_ref().is_some_and(has_other_names) {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&target)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        return stamp(&target);
    }
    let temporary = temporary_path(&target);
    let written = (|| {
        let mut file = fs::File::create_new(&temporary)?;
        file.write_all(bytes)?;
        if let Some(existing) = &existing {
            file.set_permissions(existing.permissions())?;
        }
        // Without it the new name may come before the content after a crash of the system.
        file.sync_all()?;
        fs::rename(&temporary, &target)
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    stamp(&target)
}

/// Whether a file name is one of the temporary files of [`write`]: the watcher leaves them out.
pub fn is_temporary(name: &str) -> bool {
    name.starts_with('.') && name.ends_with(TEMPORARY_END) && name.contains(TEMPORARY_MIDDLE)
}

const TEMPORARY_MIDDLE: &str = ".webcyclone-";
const TEMPORARY_END: &str = ".tmp";

fn temporary_path(target: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let process = std::process::id();
    let temporary = format!(".{name}{TEMPORARY_MIDDLE}{process}-{number}{TEMPORARY_END}");
    target.with_file_name(temporary)
}

#[cfg(unix)]
fn file_id(metadata: &fs::Metadata) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt as _;

    Some(FileId {
        device: metadata.dev(),
        inode: metadata.ino(),
    })
}

#[cfg(not(unix))]
fn file_id(_metadata: &fs::Metadata) -> Option<FileId> {
    None
}

#[cfg(unix)]
fn has_other_names(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    metadata.nlink() > 1
}

#[cfg(not(unix))]
fn has_other_names(_metadata: &fs::Metadata) -> bool {
    false
}

pub(super) fn place(name: &str) -> String {
    format!("document {name}")
}

pub(super) fn not_found(name: &str) -> ApiError {
    ErrorCode::DocumentsNotFound.error(
        place(name),
        "there is no such file",
        "the path of a file that exists",
        "read the directory again: the file was removed or renamed",
    )
}

pub(super) fn not_text(name: &str, why: NotText) -> ApiError {
    let message = match why {
        NotText::Binary => "the file is not a text: it has zero bytes",
        NotText::UnknownEncoding => {
            "the file is neither in UTF-8 nor in UTF-16 with a byte order mark"
        }
    };
    ErrorCode::DocumentsNotText.error(
        place(name),
        message,
        "a text in UTF-8, or in UTF-16 with a byte order mark",
        "convert the file to UTF-8 with another program",
    )
}

fn too_big(name: &str, size: u64) -> ApiError {
    ErrorCode::DocumentsTooBig.error(
        place(name),
        format!("the file has {size} bytes"),
        format!("a file of {TEXT_LIMIT} bytes at most"),
        "open the file with another program",
    )
}

fn read_error(name: &str, error: &io::Error) -> ApiError {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => not_found(name),
        io::ErrorKind::IsADirectory => ErrorCode::DocumentsNotText.error(
            place(name),
            "it is a directory",
            "the path of a text file",
            "pass the path of a file",
        ),
        _ => ErrorCode::DocumentsUnreadable.error(
            place(name),
            format!("the file cannot be read: {error}"),
            "a file the user may read",
            "check the permissions of the file and the disk it is on",
        ),
    }
}

fn write_error(name: &str, error: &io::Error) -> ApiError {
    ErrorCode::DocumentsUnwritable.error(
        place(name),
        format!("the file cannot be written: {error}"),
        "a file in a directory the user may write to",
        "check the permissions of the file and of its directory, and the space on the disk",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn ed5_a_file_is_written_through_a_temporary_one_and_keeps_its_permissions() {
        let dir = directory();
        let path = dir.path().join("main.ts");
        fs::write(&path, "old").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o751)).unwrap();
        }
        let before = stamp(&path).unwrap();
        let after = write(&path, "новый".as_bytes(), "main.ts").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "новый");
        assert_eq!(after, stamp(&path).unwrap());
        assert_ne!(
            after.id, before.id,
            "another file took the place of the old one"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o751);
        }
        let names: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().collect();
        assert_eq!(names.len(), 1, "no temporary file is left: {names:?}");
    }

    #[cfg(unix)]
    #[test]
    fn ed5_a_link_stays_a_link_and_other_names_of_a_file_see_the_new_content() {
        let dir = directory();
        let real = dir.path().join("real.ts");
        fs::write(&real, "old").unwrap();
        let link = dir.path().join("link.ts");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, b"through the link", "link.ts").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "through the link");

        let other = dir.path().join("other.ts");
        fs::hard_link(&real, &other).unwrap();
        let id = stamp(&real).unwrap().id;
        let after = write(&real, b"both names", "real.ts").unwrap();
        assert_eq!(after.id, id, "written in place");
        assert_eq!(fs::read_to_string(&other).unwrap(), "both names");
    }

    #[test]
    fn ed5_a_file_that_cannot_be_written_stays_as_it_was() {
        let dir = directory();
        let missing = dir.path().join("gone").join("main.ts");
        let error = write(&missing, b"text", "gone/main.ts").unwrap_err();
        assert_eq!(error.code, "documents.unwritable");
        assert_eq!(error.place, "document gone/main.ts");
    }

    #[test]
    fn ed5_what_is_not_a_text_file_is_refused_by_its_kind() {
        let dir = directory();
        let code = |path: &Path| read(path, "x").unwrap_err().code;
        assert_eq!(code(&dir.path().join("missing")), "documents.not-found");
        assert_eq!(code(dir.path()), "documents.not-text");
        let binary = dir.path().join("image.png");
        fs::write(&binary, b"\x89PNG\0\0").unwrap();
        assert_eq!(code(&binary), "documents.not-text");
        let big = dir.path().join("big.txt");
        let file = fs::File::create(&big).unwrap();
        file.set_len(TEXT_LIMIT + 1).unwrap();
        assert_eq!(code(&big), "documents.too-big");

        let text = dir.path().join("text.ts");
        fs::write(&text, "a\r\nb").unwrap();
        let read = read(&text, "text.ts").unwrap();
        assert_eq!(read.file.text, "a\nb");
        assert_eq!(read.hash, hash(b"a\r\nb"));
        assert_eq!(read.stamp, stamp(&text).unwrap());
    }

    #[test]
    fn ed5_the_temporary_files_are_known_by_their_names() {
        let temporary = temporary_path(Path::new("/p/main.ts"));
        let name = temporary.file_name().unwrap().to_str().unwrap();
        assert!(is_temporary(name), "{name}");
        assert_eq!(temporary.parent(), Some(Path::new("/p")));
        for name in ["main.ts", ".main.ts", "main.webcyclone-1.tmp", ".env.tmp"] {
            assert!(!is_temporary(name), "{name}");
        }
    }
}
