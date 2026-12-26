//! Text files on the disk: reading, writing that never leaves half of a file, and what tells one state of
//! a file from another. Every function here waits for the disk: not for the thread that draws (AR-4).

use std::{
    convert::Infallible,
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

use super::text_file::{self, Encoding, NoSuchLetter, NotText, TextFile, Wanted};
use crate::{
    api::errors::ApiError,
    error::ErrorCode,
    writes::{self, Failure, Kind, Patience, Place, Stop},
};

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
    pub(crate) fn of(metadata: &fs::Metadata) -> Self {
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

/// Reads a text file. `name` is how the documents call it, for the errors; `wanted` is what the person says about its
/// encoding ([`ProjectPaths::encoding_of`](crate::ProjectPaths::encoding_of)).
pub fn read(path: &Path, name: &str, wanted: Wanted) -> Result<ReadFile, ApiError> {
    let (bytes, stamp) = read_bytes(path, name)?;
    let file = text_file::decode_wanted(&bytes, wanted).map_err(|why| not_text(name, why))?;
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
    let written = write_if(path, bytes, name, |_| Ok::<(), Infallible>(()))?;
    Ok(written.unwrap_or_else(|never| match never {}))
}

/// Writes a file as [`write`] does, if `still` says that the file is the one the writer knows, right before
/// the new content takes its place: after the temporary file is written. What is left between the look and
/// the replacement is one call of the system. `still` gets the path that is written, the target of a link.
///
/// `Ok(Err(why))` when `still` says no: then nothing is written. Tried once: a refusal of the system is the caller's to
/// tell (docs/decisions/0114).
pub fn write_if<T>(
    path: &Path,
    bytes: &[u8],
    name: &str,
    still: impl FnMut(&Path) -> Result<(), T>,
) -> Result<Result<Stamp, T>, ApiError> {
    write_unless(path, bytes, name, still).map_err(|unwritten| unwritten.error)
}

/// Why a file was not written: the error the documents give, and why by the code of the system
/// (docs/decisions/0047).
#[derive(Clone, Debug)]
pub struct Unwritten {
    pub error: ApiError,
    pub failure: Failure,
}

/// [`write_if`], with why the disk refused. The process learns how the write ended (`writes`).
pub fn write_unless<T>(
    path: &Path,
    bytes: &[u8],
    name: &str,
    mut still: impl FnMut(&Path) -> Result<(), T>,
) -> Result<Result<Stamp, T>, Box<Unwritten>> {
    let written = writes::write_once(path, Place::Project, || try_write(path, bytes, &mut still));
    ended(written, name)
}

/// Writes a file as [`write_unless`] does, the first try now — on this thread, which is not the one that draws
/// (AR-4) —, and when the system refused this process, again the same way, `still` asked again before each
/// replacement (docs/decisions/0114). `None` when a newer write of the file, or `stop`, took its place.
pub fn write_again<T: Send + 'static, S: FnMut(&Path) -> Result<(), T> + Send + 'static>(
    path: &Path,
    bytes: Vec<u8>,
    name: &str,
    patience: Patience,
    stop: Option<&Stop>,
    mut still: S,
) -> impl Future<Output = Option<Result<Result<Stamp, T>, Box<Unwritten>>>> + Send + use<T, S> {
    let (file, name) = (path.to_owned(), name.to_owned());
    let written = writes::write(
        path,
        Place::Project,
        Kind::Whole,
        patience,
        stop,
        move || try_write(&file, &bytes, &mut still),
    );
    async move {
        let written = written.await;
        if let Err(error) = &written
            && writes::is_replaced(error)
        {
            return None;
        }
        Some(ended(written, &name))
    }
}

/// One try of a write: the error carries why it failed, found where the disk is at hand.
fn try_write<T>(
    path: &Path,
    bytes: &[u8],
    still: &mut impl FnMut(&Path) -> Result<(), T>,
) -> io::Result<Result<Stamp, T>> {
    match write_file(path, bytes, still) {
        Ok(written) => {
            if written.is_ok() {
                writes::wrote(Place::Project);
            }
            Ok(written)
        }
        Err(error) => {
            // The directory where the temporary file was made: the one of the target of a link.
            let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
            Err(writes::failed_to_write(Place::Project, &target, error))
        }
    }
}

/// What the documents make of the end of a write.
fn ended<T>(
    written: io::Result<Result<Stamp, T>>,
    name: &str,
) -> Result<Result<Stamp, T>, Box<Unwritten>> {
    written.map_err(|error| {
        let failure = Failure::found_in(&error).unwrap_or(Failure::Other);
        let error = write_error(name, &error, failure);
        Box::new(Unwritten { error, failure })
    })
}

fn write_file<T>(
    path: &Path,
    bytes: &[u8],
    still: &mut impl FnMut(&Path) -> Result<(), T>,
) -> io::Result<Result<Stamp, T>> {
    let is_link = fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink());
    let target = match is_link {
        true => fs::canonicalize(path)?,
        false => path.to_owned(),
    };
    let existing = fs::metadata(&target).ok();
    if existing.as_ref().is_some_and(has_other_names) {
        if let Err(why) = still(&target) {
            return Ok(Err(why));
        }
        let mut options = fs::OpenOptions::new();
        let mut file = writes::open(options.write(true).truncate(true), &target)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        return stamp(&target).map(Ok);
    }
    let temporary = temporary_path(&target);
    let written = (|| {
        let mut file = writes::create_new(&temporary)?;
        file.write_all(bytes)?;
        if let Some(existing) = &existing {
            file.set_permissions(existing.permissions())?;
        }
        // Without it the new name may come before the content after a crash of the system.
        file.sync_all()?;
        if let Err(why) = still(&target) {
            return Ok(Err(why));
        }
        writes::rename(&temporary, &target).map(Ok)
    })();
    match written {
        Ok(Ok(())) => stamp(&target).map(Ok),
        Ok(Err(why)) => {
            let _ = fs::remove_file(&temporary);
            Ok(Err(why))
        }
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// What a file is now, next to what the one who asks knows of it.
#[derive(Clone, Debug)]
pub enum Now {
    /// The stamp that is known: the content is taken for the same without reading it.
    Same,
    /// The bytes that are known, with another stamp: written again, or another file with the same bytes.
    SameBytes(Stamp),
    /// Another text.
    Changed(ReadFile),
    /// Something that cannot be read as a text: not a text any more, too big, not readable.
    NotText(Unreadable),
    /// There is no file.
    Missing,
}

/// A file that is there but cannot be the text of a document.
#[derive(Clone, Debug)]
pub struct Unreadable {
    /// Absent when the system did not tell it.
    pub stamp: Option<Stamp>,
    /// Of the bytes, when they could be read.
    pub hash: Option<u64>,
    pub error: ApiError,
}

/// Looks at a file. `known` is its stamp and the hash of its bytes as the one who asks knows them, `None`
/// when that one knows that the file is gone. The bytes are read only when the stamp is another one.
pub fn now(path: &Path, name: &str, known: Option<(Stamp, u64)>, wanted: Wanted) -> Now {
    let stamp = match stamp(path) {
        Ok(stamp) => stamp,
        Err(error) if is_missing(&error) => return Now::Missing,
        Err(error) => {
            let error = read_error(name, &error);
            let unreadable = Unreadable {
                stamp: None,
                hash: None,
                error,
            };
            return Now::NotText(unreadable);
        }
    };
    if known.is_some_and(|(known, _)| known == stamp) {
        return Now::Same;
    }
    let (bytes, stamp) = match read_bytes(path, name) {
        Ok(read) => read,
        Err(error) if error.code == ErrorCode::DocumentsNotFound.as_str() => return Now::Missing,
        Err(error) => {
            let stamp = Some(stamp);
            let unreadable = Unreadable {
                stamp,
                hash: None,
                error,
            };
            return Now::NotText(unreadable);
        }
    };
    let hash = hash(&bytes);
    if known.is_some_and(|(_, known)| known == hash) {
        return Now::SameBytes(stamp);
    }
    match text_file::decode_wanted(&bytes, wanted) {
        Ok(file) => Now::Changed(ReadFile { file, stamp, hash }),
        Err(why) => Now::NotText(Unreadable {
            stamp: Some(stamp),
            hash: Some(hash),
            error: not_text(name, why),
        }),
    }
}

/// For [`write_if`]: `Err` unless the file has these bytes.
pub fn has_bytes(path: &Path, name: &str, bytes: &[u8]) -> Result<(), NotThose> {
    let read = read_bytes(path, name);
    match read.is_ok_and(|(read, _)| read == bytes) {
        true => Ok(()),
        false => Err(NotThose),
    }
}

/// The file does not have the bytes it was expected to have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotThose;

fn is_missing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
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
        "a text in UTF-8, in UTF-16 with a byte order mark, or in the encoding that `editor.file-encodings` names",
        "say the encoding of the file in the setting `editor.file-encodings`, or convert it to UTF-8",
    )
}

/// The text has a letter that the encoding of the file has no byte for, so nothing was written.
pub fn no_letter(name: &str, encoding: Encoding, text: &str, missing: NoSuchLetter) -> ApiError {
    let NoSuchLetter { letter, at } = missing;
    let line = text[..at].matches('\n').count() + 1;
    let encoding = encoding.name();
    ErrorCode::DocumentsNoLetter.error(
        place(name),
        format!("{encoding} has no letter `{letter}`, which is in the line {line}: the file was not written"),
        format!("a text of the letters of {encoding}"),
        "convert the file to UTF-8 by its encoding in the status bar, or take the letter out",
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

/// What to do follows from why (docs/decisions/0047): room on the disk is the answer to a full disk only.
fn write_error(name: &str, error: &io::Error, failure: Failure) -> ApiError {
    ErrorCode::DocumentsUnwritable.error(
        place(name),
        format!("the file cannot be written: {error}"),
        "a file in a directory the user may write to",
        failure.fix(),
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
        let code = |path: &Path| read(path, "x", Wanted::default()).unwrap_err().code;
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
        let read = read(&text, "text.ts", Wanted::default()).unwrap();
        assert_eq!(read.file.text, "a\nb");
        assert_eq!(read.hash, hash(b"a\r\nb"));
        assert_eq!(read.stamp, stamp(&text).unwrap());
    }

    #[test]
    fn ed5_a_file_is_looked_at_next_to_what_is_known_of_it() {
        let dir = directory();
        let path = dir.path().join("a.ts");
        fs::write(&path, "let a;").unwrap();
        let read = read(&path, "a.ts", Wanted::default()).unwrap();
        let known = Some((read.stamp, read.hash));
        assert!(matches!(
            now(&path, "a.ts", known, Wanted::default()),
            Now::Same
        ));
        // The same bytes in another file.
        fs::remove_file(&path).unwrap();
        fs::write(&path, "let a;").unwrap();
        assert!(
            matches!(now(&path, "a.ts", known, Wanted::default()), Now::SameBytes(stamp) if stamp == self::stamp(&path).unwrap())
        );
        fs::write(&path, "let b;").unwrap();
        let Now::Changed(changed) = now(&path, "a.ts", known, Wanted::default()) else {
            panic!("another text");
        };
        assert_eq!(changed.file.text, "let b;");
        assert_eq!(changed.stamp, stamp(&path).unwrap());
        fs::write(&path, b"let caf\xe9;").unwrap();
        let Now::NotText(unreadable) = now(&path, "a.ts", known, Wanted::default()) else {
            panic!("not a text");
        };
        assert_eq!(unreadable.error.code, "documents.not-text");
        assert_eq!(unreadable.stamp, Some(stamp(&path).unwrap()));
        assert_eq!(unreadable.hash, Some(hash(b"let caf\xe9;")));
        fs::remove_file(&path).unwrap();
        assert!(matches!(
            now(&path, "a.ts", known, Wanted::default()),
            Now::Missing
        ));
        // Known to be gone, and there again.
        fs::write(&path, "let a;").unwrap();
        assert!(matches!(
            now(&path, "a.ts", None, Wanted::default()),
            Now::Changed(_)
        ));
    }

    #[test]
    fn ed5_a_write_that_finds_another_file_writes_nothing() {
        let dir = directory();
        let path = dir.path().join("main.ts");
        fs::write(&path, "theirs").unwrap();
        let refused = write_if(&path, b"mine", "main.ts", |target| {
            assert_eq!(target, path, "the file that is written");
            let temporary = fs::read_dir(dir.path()).unwrap().count();
            assert_eq!(
                temporary, 2,
                "looked at after the temporary file is written"
            );
            Err("another file")
        });
        assert_eq!(refused.unwrap(), Err("another file"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
        let names: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().collect();
        assert_eq!(names.len(), 1, "no temporary file is left: {names:?}");
        let written = write_if(&path, b"mine", "main.ts", |_| Ok::<(), ()>(()));
        assert_eq!(written.unwrap(), Ok(stamp(&path).unwrap()));
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");

        // In place, for a file with two names.
        #[cfg(unix)]
        {
            let other = dir.path().join("other.ts");
            fs::hard_link(&path, &other).unwrap();
            let refused = write_if(&path, b"both", "main.ts", |_| Err(()));
            assert_eq!(refused.unwrap(), Err(()));
            assert_eq!(fs::read_to_string(&other).unwrap(), "mine");
            assert!(has_bytes(&other, "other.ts", b"mine").is_ok());
            assert_eq!(has_bytes(&other, "other.ts", b"both"), Err(NotThose));
        }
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
