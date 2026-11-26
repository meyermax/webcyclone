//! Watching the files of the user: the settings files and the keymap file (UI-1, UI-6).
//!
//! The files are looked at, not listened to: every [`WATCH_INTERVAL`] a task of the runtime asks the
//! system what they are now and compares that with what they were when they were read last. A file that
//! is not there yet, a directory that is created later, an editor that saves by renaming a new file over
//! the old one, a symbolic link to a file elsewhere: all of them are seen the same way. Three files cost
//! three questions to the system twice a second.

use std::{
    fs, io,
    path::Path,
    sync::{Arc, Weak},
    time::{Duration, SystemTime},
};

use crate::{api::BoxFuture, runtime::Runtime};

/// How often the files are looked at.
pub const WATCH_INTERVAL: Duration = Duration::from_millis(500);

/// What a file is on the disk, as far as a change is concerned. Taken before the file is read: a change
/// while it is read is seen at the next look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stamp {
    Missing,
    /// The system cannot say.
    Unknown,
    Present {
        length: u64,
        modified: Option<SystemTime>,
        /// Another file under the same name, such as after a save by renaming.
        file: u64,
    },
}

impl Stamp {
    /// Asks the system: this waits for the disk (AR-4). A symbolic link counts for the file it leads to.
    pub(crate) fn of(path: &Path) -> Self {
        match fs::metadata(path) {
            Ok(metadata) => Self::Present {
                length: metadata.len(),
                modified: metadata.modified().ok(),
                file: file_number(&metadata),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::Missing,
            Err(_) => Self::Unknown,
        }
    }
}

#[cfg(unix)]
fn file_number(metadata: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt as _;
    metadata.ino()
}

#[cfg(not(unix))]
fn file_number(_: &fs::Metadata) -> u64 {
    0
}

/// What a store does for the watch.
pub(crate) trait Watched: Send + Sync + 'static {
    /// The application that watched is gone: the watch ends.
    fn is_stopped(&self) -> bool;

    /// Whether a file changed since it was read last. Asks the system; `false` while the file has never
    /// been read.
    fn has_changed(&self) -> bool;

    /// Reads the files again; ends when they are read.
    fn reload(self: Arc<Self>) -> BoxFuture<'static, ()>;
}

/// Starts a task that reads the files of `watched` again whenever one of them changes, for as long as
/// `watched` exists and is not told to stop.
pub(crate) fn watch<W: Watched>(watched: &Arc<W>, runtime: &Arc<dyn Runtime>, interval: Duration) {
    let watched: Weak<W> = Arc::downgrade(watched);
    let timers = runtime.clone();
    runtime.spawn(Box::pin(async move {
        loop {
            timers.timer(interval).await;
            let Some(store) = watched.upgrade() else {
                return;
            };
            if store.is_stopped() {
                return;
            }
            if store.has_changed() {
                // The store must not be kept alive by the watch while it reads.
                store.reload().await;
            }
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::testing::TempDir;

    #[test]
    fn ui6_a_stamp_changes_with_the_file() {
        let dir = TempDir::new();
        let file = dir.path("settings.toml");
        assert_eq!(Stamp::of(&file), Stamp::Missing);
        fs::write(&file, "a = 1").unwrap();
        let first = Stamp::of(&file);
        assert!(
            matches!(first, Stamp::Present { length: 5, .. }),
            "{first:?}"
        );
        assert_eq!(Stamp::of(&file), first, "nothing changed");
        fs::write(&file, "a = 22").unwrap();
        assert_ne!(Stamp::of(&file), first, "longer");

        // An editor that writes a new file and renames it over the old one: the same length and time.
        let before = Stamp::of(&file);
        let new = dir.path("new.toml");
        fs::write(&new, "a = 33").unwrap();
        let modified = fs::metadata(&file).unwrap().modified().unwrap();
        fs::File::options()
            .write(true)
            .open(&new)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        fs::rename(&new, &file).unwrap();
        let after = Stamp::of(&file);
        assert!(
            matches!(after, Stamp::Present { length: 6, .. }),
            "{after:?}"
        );
        if cfg!(unix) {
            assert_ne!(after, before, "another file");
        }

        fs::remove_file(&file).unwrap();
        assert_eq!(Stamp::of(&file), Stamp::Missing);
        assert_eq!(Stamp::of(&dir.path("a/b/settings.toml")), Stamp::Missing);
    }
}
