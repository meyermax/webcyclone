//! Writes of files that fail (docs/decisions/0047): why, by the code of the error the system gives, and
//! whether the system refuses this running process to write files at all.
//!
//! A program that protects the machine may refuse one running process every write while other programs,
//! and a new process of the same application, write freely (`docs/decisions/0046`). The application then
//! says so, in one message for the window, and what to do. It never writes around a refusal: no other
//! process writes for it, and no write in place stands in for a refused one.
//!
//! Every write of a file of the application goes through here — the documents (`documents::disk`), the files
//! of the user (`write_whole`, `lock_for_writing`) and the settings — and tells how it ended: [`wrote`],
//! [`failed`]. The process refuses itself nothing: [`is_refused`] only says what the writes found.
//!
//! A write the system refused this process although the permissions let the user write is done again, the same way,
//! by [`write`] (docs/decisions/0114): the refusal of the process is the one that does not pass.

use std::{
    collections::BTreeSet,
    error::Error,
    fmt, fs, io,
    path::Path,
    sync::{LazyLock, Mutex},
};

use crate::{
    lock,
    updates::{Subscribers, Updates},
};

mod again;

pub use again::{
    FIRST_PAUSE, Kind, LIMIT, LONGEST_PAUSE, MOST_TRIES, Patience, Stop, Waiting, Written, begin,
    finish, is_replaced, subscribe_waiting, waiting, write, write_once,
};

/// Where a file that is written is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    /// A file the user edits: a document, the settings of a project.
    Project,
    /// A file the application keeps for the user in the directory of the user: the set of open projects,
    /// the recent projects, the trusted projects, the settings of the user.
    Data,
}

/// Why a write failed, by the code of the error of the system and the permissions on the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Failure {
    /// No room on the disk, or the quota of the user is used up (ENOSPC, EDQUOT).
    NoRoom,
    /// The disk can only be read (EROFS).
    ReadOnlyDisk,
    /// The permissions of the file or of its directory do not let the user write (EACCES or EPERM, and
    /// `access(2)` says the same).
    NotPermitted,
    /// The system says "not permitted" (EPERM or EACCES) although the permissions of the file and of its
    /// directory let the user write: the system, or a program that protects the machine, refuses this
    /// running process.
    RefusedToProcess,
    /// Anything else: an error of the disk, a directory that is gone, a name that is too long.
    Other,
}

impl Failure {
    /// Why writing `file` failed with `error`. Asks the system whether the permissions let the user write
    /// the file and its directory, so it waits for the disk: not in the thread that draws (AR-4).
    pub fn of(error: &io::Error, file: &Path) -> Self {
        if let Some(found) = Self::found_in(error) {
            return found;
        }
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => return Self::NoRoom,
            io::ErrorKind::ReadOnlyFilesystem => return Self::ReadOnlyDisk,
            _ => {}
        }
        match error.raw_os_error() {
            Some(ENOSPC | EDQUOT) => Self::NoRoom,
            Some(EROFS) => Self::ReadOnlyDisk,
            Some(EPERM | EACCES) => match permissions_let_write(file) {
                true => Self::RefusedToProcess,
                false => Self::NotPermitted,
            },
            _ => Self::Other,
        }
    }

    /// The failure an error of [`write_whole`](crate::write_whole) or of
    /// [`lock_for_writing`](crate::lock_for_writing) carries: they found it where the disk was at hand.
    pub fn found_in(error: &io::Error) -> Option<Self> {
        let carried = error.get_ref()?.downcast_ref::<WriteFailed>()?;
        Some(carried.failure)
    }

    /// What the user does about it, for the errors of the core, which are in English (docs/decisions/0005).
    pub fn fix(self) -> &'static str {
        const REFUSED_DOCUMENT_FIX: &str = "a program that protects this computer, or the system, did not answer in \
            time or refused this running WebCyclone, and WebCyclone tried again by itself: save again in a minute; \
            only if it is refused again and again, copy the text that is not saved, quit WebCyclone and start it \
            again; if that does not help either, ask the administrators of this computer to allow WebCyclone";
        match self {
            Self::NoRoom => "make room on the disk, then save again",
            Self::ReadOnlyDisk => {
                "the disk can only be read: copy the text and save it on another disk"
            }
            Self::NotPermitted => {
                "let the user write the file and its directory (their permissions), then save again"
            }
            Self::RefusedToProcess => REFUSED_DOCUMENT_FIX,
            Self::Other => "check the disk and the directory of the file, then save again",
        }
    }
}

/// What a person reads first about a write that the system refused this process and whose tries ended
/// (docs/decisions/0114): a program that protects the computer did not answer in time or refused, WebCyclone tried
/// again by itself, `soon` — what to do in a minute —, and a new start of WebCyclone, `last`, only after that.
pub fn refused_fix(soon: &str, last: &str) -> String {
    format!(
        "a program that protects this computer, or the system, did not answer in time or refused this running \
         WebCyclone, and WebCyclone tried again by itself: {soon}; only if it is refused again and again, {last}; \
         if that does not help either, ask the administrators of this computer to allow WebCyclone"
    )
}

/// The same for a write tried once, whose caller tells at once (`Patience::Once`): the person waits for the answer
/// right there, and what they set stays as it was.
pub fn refused_once_fix(soon: &str, last: &str) -> String {
    format!(
        "a program that protects this computer, or the system, did not answer in time or refused this running \
         WebCyclone: {soon}; only if it is refused again and again, {last}; if that does not help either, ask the \
         administrators of this computer to allow WebCyclone"
    )
}

const EPERM: i32 = 1;
const EACCES: i32 = 13;
const ENOSPC: i32 = 28;
const EROFS: i32 = 30;
/// 69 on macOS and BSD, 122 on Linux.
#[cfg(target_os = "linux")]
const EDQUOT: i32 = 122;
#[cfg(not(target_os = "linux"))]
const EDQUOT: i32 = 69;

/// Whether the permissions let the user write `file` and create a file next to it: its directory, and the
/// file itself when it is there. `access(2)` answers by the permissions, the flags of the file (an
/// immutable one) and the disk, not by what a program that protects the machine decides about a process.
#[cfg(unix)]
fn permissions_let_write(file: &Path) -> bool {
    use rustix::fs::{Access, access};

    let directory = match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let file_lets = match access(file, Access::WRITE_OK) {
        Ok(()) => true,
        // A new file: its directory decides.
        Err(error) => error == rustix::io::Errno::NOENT,
    };
    file_lets && access(directory, Access::WRITE_OK).is_ok()
}

/// Elsewhere nothing tells a refusal from the permissions.
#[cfg(not(unix))]
fn permissions_let_write(_file: &Path) -> bool {
    false
}

/// An error of a write that carries why it failed: the callers that tell the user have no disk at hand.
#[derive(Debug)]
struct WriteFailed {
    failure: Failure,
    error: io::Error,
}

impl fmt::Display for WriteFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl Error for WriteFailed {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.error)
    }
}

/// Tells how a write of `file` in `place` ended, and returns the error with why it failed in it
/// ([`Failure::found_in`]). The error says what the system said, as before.
pub(crate) fn ended<T>(place: Place, file: &Path, written: io::Result<T>) -> io::Result<T> {
    match written {
        Ok(value) => {
            wrote(place);
            Ok(value)
        }
        Err(error) => Err(failed_to_write(place, file, error)),
    }
}

/// Tells that a write of `file` in `place` failed with `error`, and returns the error with why in it. For a
/// write that does not go through the core; waits for the disk, as [`Failure::of`] does.
pub fn failed_to_write(place: Place, file: &Path, error: io::Error) -> io::Error {
    if Failure::found_in(&error).is_some() {
        return error;
    }
    let failure = Failure::of(&error, file);
    failed(place, failure);
    let kind = error.kind();
    io::Error::new(kind, WriteFailed { failure, error })
}

/// What the writes of this process found.
#[derive(Default)]
struct State {
    /// Where the system refused although the permissions let the user write; until a write there works.
    refused: BTreeSet<Place>,
    /// Where the last write was not permitted: by the permissions or by the system.
    not_permitted: BTreeSet<Place>,
    /// The reasons the user was told about since the last write that worked in their place.
    told: BTreeSet<(Place, Failure)>,
    subscribers: Subscribers<()>,
}

impl State {
    /// Refused in a place where the permissions let the user write, or not permitted in both places in a
    /// row: in a document of a project and in a file of the user, which nothing but the process has in
    /// common.
    fn is_refused(&self) -> bool {
        !self.refused.is_empty() || self.not_permitted.len() > 1
    }

    fn wrote(&mut self, place: Place) {
        let was = self.is_refused();
        self.refused.remove(&place);
        self.not_permitted.remove(&place);
        self.told.retain(|(told, _)| *told != place);
        self.tell(was);
    }

    fn failed(&mut self, place: Place, failure: Failure) {
        let was = self.is_refused();
        match failure {
            Failure::RefusedToProcess => {
                self.refused.insert(place);
                self.not_permitted.insert(place);
            }
            Failure::NotPermitted => {
                self.not_permitted.insert(place);
            }
            // Says nothing about the permissions of the process.
            Failure::NoRoom | Failure::ReadOnlyDisk | Failure::Other => {}
        }
        self.tell(was);
    }

    fn tell(&mut self, was: bool) {
        if self.is_refused() != was {
            self.subscribers.notify([()]);
        }
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

/// A write of a file in `place` worked: a refusal found there is over.
pub fn wrote(place: Place) {
    lock(&STATE).wrote(place);
}

/// A write of a file in `place` failed. A refusal of the process in a try that may be done again is not one yet: it
/// is when the tries end (docs/decisions/0114).
pub fn failed(place: Place, failure: Failure) {
    if failure == Failure::RefusedToProcess && again::is_trying() {
        return;
    }
    lock(&STATE).failed(place, failure);
}

/// Whether the system refuses this running process to write files: it said "not permitted" where the
/// permissions let the user write, or in a document of a project and in a file of the user in a row. Until
/// a write works again.
pub fn is_refused() -> bool {
    lock(&STATE).is_refused()
}

/// Whether the user is still to be told that writes in `place` fail for this reason: `true` once, until a
/// write in that place works again. A write that is tried again and again is said once for each reason.
pub fn is_news(place: Place, failure: Failure) -> bool {
    lock(&STATE).told.insert((place, failure))
}

/// Whenever [`is_refused`] changes.
pub fn subscribe() -> Updates<()> {
    lock(&STATE).subscribers.add()
}

// The calls of the system that make and rename files: every write of the product makes them here, and nowhere else
// (the policy `crates/app/tests/policy/writes.rs`). Under the feature `testing` a test can make them fail in a
// directory, the way the system fails them, without touching the permissions of the disk.

pub fn create_new(path: &Path) -> io::Result<fs::File> {
    refusal::check(path)?;
    fs::File::create_new(path)
}

pub fn create(path: &Path) -> io::Result<fs::File> {
    refusal::check(path)?;
    fs::File::create(path)
}

/// Opens a file that is there, or makes it, to write.
pub fn open(options: &fs::OpenOptions, path: &Path) -> io::Result<fs::File> {
    refusal::check(path)?;
    options.open(path)
}

/// Makes a directory and the ones above it that are not there, one after another, as the system does; `mode` is the
/// one of the directories it makes.
pub fn create_dir_all(path: &Path, mode: Option<u32>) -> io::Result<()> {
    // A directory that is there is not made.
    if path.is_dir() {
        return Ok(());
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        create_dir_all(parent, mode)?;
    }
    refusal::check(path)?;
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    match builder.create(path) {
        // Made by another meanwhile.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        made => made,
    }
}

pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    refusal::check(to)?;
    fs::rename(from, to)
}

/// Gives the file `from` the second name `to`, which must not be there.
pub fn hard_link(from: &Path, to: &Path) -> io::Result<()> {
    refusal::check(to)?;
    fs::hard_link(from, to)
}

/// Exchanges two paths in one step of the system (`RENAME_SWAP` of macOS, `RENAME_EXCHANGE` of Linux).
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    refusal::check(b)?;
    renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE).map_err(io::Error::from)
}

/// Renames `from` to `to` unless something is at `to`, in one step of the system: what another process put
/// there meanwhile is never replaced (`AlreadyExists` then). For the files that move to another directory
/// once (docs/decisions/0073).
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    refusal::check(to)?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
            // A system without the call: the same by a second name, which is not made over a name that is there.
            Err(rustix::io::Errno::NOSYS | rustix::io::Errno::INVAL) => {}
            renamed => return renamed.map_err(io::Error::from),
        }
    }
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

/// Makes `to` a symbolic link to `target`; `to` must not be there. For a directory of the project that is copied with
/// its links (UI-23, docs/decisions/0147).
#[cfg(unix)]
pub fn symlink(target: &Path, to: &Path) -> io::Result<()> {
    refusal::check(to)?;
    std::os::unix::fs::symlink(target, to)
}

/// The program of macOS that moves files to the Trash of the person, as the Finder does: the system has it since
/// macOS 15 (its manual page, `HISTORY`). A path of the system, not looked for in `PATH` (docs/decisions/0123).
pub const TRASH_PROGRAM: &str = "/usr/bin/trash";

/// What a person reads when the system has no [`TRASH_PROGRAM`]: macOS 13 and 14, which WebCyclone runs on.
pub const NO_TRASH_PROGRAM: &str =
    "this macOS has no program that moves files to the Trash: it comes with macOS 15";

/// Moves a file or a directory with what it has to the Trash of the system (UI-23, docs/decisions/0147), whence the
/// person takes it back in the Finder. Nothing is deleted for good: where the system has no Trash — another system,
/// a disk without one —, the error says so and the file stays. In the tests the Trash is a directory of the test
/// ([`trash_into`]); without one nothing goes to the Trash of the person who runs them.
pub fn trash(path: &Path) -> io::Result<()> {
    refusal::check(path)?;
    if let Some(trashed) = refusal::trash_of_the_test(path) {
        return trashed;
    }
    trash_by_the_system(path)
}

#[cfg(target_os = "macos")]
fn trash_by_the_system(path: &Path) -> io::Result<()> {
    trash_with(Path::new(TRASH_PROGRAM), path)
}

/// Moves `path` to the Trash with `program`; a system without it says so in words, not by the code of the system.
#[cfg(target_os = "macos")]
fn trash_with(program: &Path, path: &Path) -> io::Result<()> {
    if !program.is_file() {
        return Err(io::Error::new(io::ErrorKind::Unsupported, NO_TRASH_PROGRAM));
    }
    let output = std::process::Command::new(program)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .output()?;
    if output.status.success() && path.symlink_metadata().is_err() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.trim();
    Err(io::Error::other(match said {
        "" => format!("{} ended with {}", program.display(), output.status),
        said => format!("{}: {said}", program.display()),
    }))
}

#[cfg(not(target_os = "macos"))]
fn trash_by_the_system(_: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "this system has no Trash that WebCyclone knows",
    ))
}

#[cfg(any(test, feature = "testing"))]
pub use refusal::{
    Refusal, TrashOfTheTest, refuse, refuse_for, refuse_times, trash_into,
    trash_without_the_program,
};

#[cfg(any(test, feature = "testing"))]
mod refusal {
    use std::{
        io,
        path::{Path, PathBuf},
        sync::{
            Mutex,
            atomic::{AtomicU64, Ordering},
        },
        time::{Duration, Instant},
    };

    use crate::lock;

    /// How long a refusal lasts.
    enum Lasts {
        /// Until it is dropped.
        Held,
        /// For this many more calls.
        Calls(usize),
        /// While the clock is before this.
        Until(Box<dyn Fn() -> Instant + Send>, Instant),
    }

    struct Refusing {
        id: u64,
        names: Vec<PathBuf>,
        code: i32,
        lasts: Lasts,
    }

    /// The directories where the system refuses, with the code of its error.
    static REFUSING: Mutex<Vec<Refusing>> = Mutex::new(Vec::new());
    /// How many files were made and renamed, for the tests that count the writes.
    static CALLS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    fn add(directory: &Path, code: i32, lasts: Lasts) -> Refusal {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut names = vec![directory.to_owned()];
        names.extend(directory.canonicalize());
        lock(&REFUSING).push(Refusing {
            id,
            names,
            code,
            lasts,
        });
        Refusal(id)
    }

    /// For tests: until the value is dropped, making a file and renaming one onto a name in `directory` or
    /// below it fails with the error `code` of the system (`1` is EPERM, "Operation not permitted",
    /// `13` EACCES), the way a program that protects the machine fails them for one process. The
    /// permissions on the disk stay as they are. One process at a time: tests run in processes of their
    /// own (docs/decisions/0027).
    pub fn refuse(directory: &Path, code: i32) -> Refusal {
        add(directory, code, Lasts::Held)
    }

    /// For tests: as [`refuse`], for the next `calls` calls under `directory` only — a refusal that passes, as the one
    /// of a program that protects the machine and did not decide in time (docs/decisions/0114).
    pub fn refuse_times(directory: &Path, code: i32, calls: usize) -> Refusal {
        add(directory, code, Lasts::Calls(calls))
    }

    /// For tests: as [`refuse`], for `time` by the clock `now` — the one of the runtime of the test.
    pub fn refuse_for(
        directory: &Path,
        code: i32,
        time: Duration,
        now: impl Fn() -> Instant + Send + 'static,
    ) -> Refusal {
        let until = now() + time;
        add(directory, code, Lasts::Until(Box::new(now), until))
    }

    /// The system writes there again when it is dropped.
    #[must_use]
    pub struct Refusal(u64);

    impl Refusal {
        /// The names of the files made and renamed onto since the start of the process, in their order.
        pub fn calls() -> Vec<PathBuf> {
            lock(&CALLS).clone()
        }
    }

    impl Drop for Refusal {
        fn drop(&mut self) {
            lock(&REFUSING).retain(|refusing| refusing.id != self.0);
        }
    }

    /// Where [`trash`](super::trash) moves files in a test, while it is set.
    static TRASH: Mutex<Option<PathBuf>> = Mutex::new(None);

    /// For tests: until the value is dropped, [`trash`](super::trash) moves what it is given into `directory`, under
    /// a name of its own, instead of the Trash of the person who runs the tests. One process at a time.
    pub fn trash_into(directory: &Path) -> TrashOfTheTest {
        *lock(&TRASH) = Some(directory.to_owned());
        TrashOfTheTest(())
    }

    /// The Trash of a test is there until it is dropped.
    #[must_use]
    pub struct TrashOfTheTest(());

    impl TrashOfTheTest {
        /// What was moved there, by the names it had, in the order it came.
        pub fn trashed(&self) -> Vec<PathBuf> {
            lock(&TRASHED).clone()
        }
    }

    impl Drop for TrashOfTheTest {
        fn drop(&mut self) {
            *lock(&TRASH) = None;
        }
    }

    static TRASHED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    /// For tests: until the value is dropped, [`trash`](super::trash) goes to a program of the Trash that is not there,
    /// as on macOS 13 and 14.
    pub fn trash_without_the_program() -> TrashOfTheTest {
        *lock(&TRASH) = Some(PathBuf::from(MISSING));
        TrashOfTheTest(())
    }

    /// Where the program of the Trash is not.
    const MISSING: &str = "/nonexistent/webcyclone-tests/trash";

    /// In a test the Trash of the test, else a refusal: the Trash of the person is not for tests.
    pub(super) fn trash_of_the_test(path: &Path) -> Option<io::Result<()>> {
        if lock(&TRASH).as_deref() == Some(Path::new(MISSING)) {
            #[cfg(target_os = "macos")]
            return Some(super::trash_with(Path::new(MISSING), path));
        }
        let Some(directory) = lock(&TRASH).clone() else {
            return Some(Err(io::Error::other(
                "a test moves nothing to the Trash of the person: give it one with writes::trash_into",
            )));
        };
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let to = directory.join(format!("{number}-{name}"));
        // Whoever sees that the file is gone and asks what was trashed waits until it is written down.
        let mut trashed = lock(&TRASHED);
        Some(std::fs::rename(path, to).map(|()| trashed.push(path.to_owned())))
    }

    pub(super) fn check(path: &Path) -> io::Result<()> {
        lock(&CALLS).push(path.to_owned());
        let mut refusing = lock(&REFUSING);
        let found = refusing.iter_mut().find(|refusing| {
            let here = refusing.names.iter().any(|name| path.starts_with(name));
            here && match &refusing.lasts {
                Lasts::Held => true,
                Lasts::Calls(left) => *left > 0,
                Lasts::Until(now, until) => now() < *until,
            }
        });
        match found {
            Some(refusing) => {
                if let Lasts::Calls(left) = &mut refusing.lasts {
                    *left -= 1;
                }
                Err(io::Error::from_raw_os_error(refusing.code))
            }
            None => Ok(()),
        }
    }
}

#[cfg(not(any(test, feature = "testing")))]
mod refusal {
    use std::{io, path::Path};

    #[inline]
    pub(super) fn check(_: &Path) -> io::Result<()> {
        Ok(())
    }

    #[inline]
    pub(super) fn trash_of_the_test(_: &Path) -> Option<io::Result<()>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rel1_a_failure_is_told_by_the_code_of_the_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.ts");
        let of = |code: i32| Failure::of(&io::Error::from_raw_os_error(code), &file);
        assert_eq!(of(ENOSPC), Failure::NoRoom);
        assert_eq!(of(EDQUOT), Failure::NoRoom);
        assert_eq!(of(EROFS), Failure::ReadOnlyDisk);
        assert_eq!(of(5), Failure::Other, "EIO");
        // The directory lets the user write: the system refused the process.
        assert_eq!(of(EPERM), Failure::RefusedToProcess);
        assert_eq!(of(EACCES), Failure::RefusedToProcess);
        let other = io::Error::other("something else");
        assert_eq!(Failure::of(&other, &file), Failure::Other);
    }

    #[cfg(unix)]
    #[test]
    fn rel1_not_permitted_where_the_permissions_say_so_is_not_a_refusal_of_the_process() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ro").join("a.ts");
        fs::create_dir(file.parent().unwrap()).unwrap();
        fs::write(&file, "let a;").unwrap();
        let mode = |path: &Path, mode: u32| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        };
        let of = |code: i32| Failure::of(&io::Error::from_raw_os_error(code), &file);
        mode(file.parent().unwrap(), 0o555);
        let in_a_closed_directory = (of(EACCES), of(EPERM));
        mode(file.parent().unwrap(), 0o755);
        mode(&file, 0o444);
        let of_a_closed_file = of(EACCES);
        mode(&file, 0o644);
        assert_eq!(
            in_a_closed_directory,
            (Failure::NotPermitted, Failure::NotPermitted)
        );
        assert_eq!(of_a_closed_file, Failure::NotPermitted);
        assert_eq!(of(EPERM), Failure::RefusedToProcess, "permitted again");
    }

    #[test]
    fn rel1_an_error_of_a_write_carries_why_and_says_what_the_system_said() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.ts");
        let _refusal = refuse(dir.path(), EPERM);
        let error = ended(Place::Data, &file, create_new(&file)).unwrap_err();
        assert_eq!(Failure::found_in(&error), Some(Failure::RefusedToProcess));
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(
            error.to_string(),
            "Operation not permitted (os error 1)",
            "what the system said"
        );
        assert!(!file.exists());
        let plain = io::Error::from_raw_os_error(EPERM);
        assert_eq!(Failure::found_in(&plain), None);
    }

    /// The state of one process: refused where the permissions let write, or not permitted in a document
    /// and in a file of the user in a row; over when a write works again.
    #[test]
    fn rel1_the_process_is_refused_by_what_the_writes_found() {
        let mut state = State::default();
        let mut told = state.subscribers.add();
        state.failed(Place::Project, Failure::NoRoom);
        state.failed(Place::Data, Failure::Other);
        assert!(!state.is_refused(), "not about permissions");
        state.failed(Place::Project, Failure::NotPermitted);
        assert!(!state.is_refused(), "one place: its permissions");
        state.wrote(Place::Data);
        state.failed(Place::Data, Failure::NotPermitted);
        assert!(state.is_refused(), "a document and a file of the user");
        assert!(!told.try_next().is_empty(), "told");
        state.wrote(Place::Data);
        assert!(!state.is_refused(), "a file of the user is written again");
        assert!(!told.try_next().is_empty(), "told");

        state.failed(Place::Data, Failure::RefusedToProcess);
        assert!(state.is_refused(), "where the permissions let write");
        state.wrote(Place::Project);
        assert!(
            state.is_refused(),
            "the place that refused has not written yet"
        );
        assert!(told.try_next().len() == 1);
        state.wrote(Place::Data);
        assert!(!state.is_refused());
        assert!(!told.try_next().is_empty());
        state.wrote(Place::Data);
        assert!(told.try_next().is_empty(), "nothing changed");
    }

    #[test]
    fn rel1_a_reason_is_news_once_until_a_write_works_again() {
        let mut state = State::default();
        let news = |state: &mut State, place, failure| state.told.insert((place, failure));
        assert!(news(&mut state, Place::Data, Failure::NoRoom));
        assert!(!news(&mut state, Place::Data, Failure::NoRoom), "told");
        assert!(
            news(&mut state, Place::Data, Failure::Other),
            "another reason"
        );
        assert!(
            news(&mut state, Place::Project, Failure::NoRoom),
            "another place"
        );
        state.wrote(Place::Data);
        assert!(
            news(&mut state, Place::Data, Failure::NoRoom),
            "after a write that worked"
        );
        assert!(
            !news(&mut state, Place::Project, Failure::NoRoom),
            "not there"
        );
    }

    #[test]
    fn rel1_a_test_refuses_only_under_its_directory_and_only_while_it_holds_the_refusal() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("in").join("a.ts");
        fs::create_dir(inside.parent().unwrap()).unwrap();
        let outside = dir.path().join("b.ts");
        let refusal = refuse(inside.parent().unwrap(), EACCES);
        let error = create(&inside).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(EACCES));
        assert_eq!(
            rename(&outside, &inside).unwrap_err().raw_os_error(),
            Some(EACCES)
        );
        create(&outside).unwrap();
        drop(refusal);
        create(&inside).unwrap();
        rename(&outside, &inside).unwrap();
        assert!(Refusal::calls().contains(&inside));
    }
}
