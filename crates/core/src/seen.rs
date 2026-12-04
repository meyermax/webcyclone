//! What the watchers of the system remember of the files they told about, so that a file is told about only
//! when something of it changed that somebody reads: its content or its mode.
//!
//! The system tells about more than that. A change of an extended attribute is a change of the file for it
//! (FSEvents: `ItemXattrMod`, and with it every flag the file got lately, `ItemModified` too; inotify:
//! `IN_ATTRIB`). A program of data protection writes its attribute on files that are only read, and a status of
//! git reads every file whose times are not the ones of the index: told about such a file, the plugin read the
//! status again, the status read the file again, and the attribute was written again — 18 statuses a second
//! and half a core for as long as the project was open (found on the machine of the owner, 2026-12-03,
//! docs/decisions/0066).
//!
//! What cannot be seen this way: a content written with the same size and the time of the last write put back.
//! Git and the documents (`disk::Stamp`) do not see it either.

use std::{collections::HashMap, fs, path::Path, path::PathBuf};

use crate::documents::disk::Stamp;

/// More files than this are forgotten all at once: each of them is told about once more, and no more.
const MOST: usize = 50_000;

/// See the module. The watcher of the folder of the global plugins outside of every project uses it too
/// (docs/decisions/0076).
#[derive(Default)]
pub struct Seen {
    /// By the path the system named; `None` for what was not there.
    files: HashMap<PathBuf, Option<Look>>,
}

/// What of a file somebody reads, without its content.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Look {
    stamp: Stamp,
    /// The kind of the file and its permissions: git keeps whether a file can be run.
    mode: u32,
}

impl Look {
    fn of(metadata: &fs::Metadata) -> Self {
        Self {
            stamp: Stamp::of(metadata),
            mode: mode(metadata),
        }
    }
}

#[cfg(unix)]
fn mode(metadata: &fs::Metadata) -> u32 {
    use std::os::unix::fs::MetadataExt as _;

    metadata.mode()
}

#[cfg(not(unix))]
fn mode(metadata: &fs::Metadata) -> u32 {
    let kind = metadata.file_type();
    u32::from(kind.is_dir())
        | u32::from(kind.is_symlink()) << 1
        | u32::from(metadata.permissions().readonly()) << 2
}

impl Seen {
    /// Whether the file is not what it was when the system told about it the last time, and remembers what it is
    /// now. `metadata` is of the file itself, not of what a symbolic link leads to; `None` when nothing is there.
    /// A file the system tells about for the first time is news.
    pub fn is_news(&mut self, path: &Path, metadata: Option<&fs::Metadata>) -> bool {
        let look = metadata.map(Look::of);
        if let Some(before) = self.files.get_mut(path) {
            return std::mem::replace(before, look) != look;
        }
        if self.files.len() >= MOST {
            self.files.clear();
        }
        self.files.insert(path.to_owned(), look);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_news(seen: &mut Seen, path: &Path) -> bool {
        seen.is_news(path, fs::symlink_metadata(path).ok().as_ref())
    }

    #[test]
    fn ar4_a_file_is_news_when_its_content_or_its_mode_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.ts");
        let mut seen = Seen::default();
        // Not there, and told about: news once.
        assert!(is_news(&mut seen, &path));
        assert!(!is_news(&mut seen, &path));
        fs::write(&path, "").unwrap();
        assert!(is_news(&mut seen, &path), "created");
        assert!(!is_news(&mut seen, &path), "the same file");
        // Only read: the time of the last access is nothing anybody reads.
        fs::read(&path).unwrap();
        assert!(!is_news(&mut seen, &path), "read");
        fs::write(&path, "let a;").unwrap();
        assert!(is_news(&mut seen, &path), "written");
        assert!(!is_news(&mut seen, &path));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            assert!(is_news(&mut seen, &path), "can be run now");
            assert!(!is_news(&mut seen, &path));
        }
        // Another file under the name.
        let other = dir.path().join("b.ts");
        fs::write(&other, "let a;").unwrap();
        fs::rename(&other, &path).unwrap();
        assert!(is_news(&mut seen, &path), "replaced");
        fs::remove_file(&path).unwrap();
        assert!(is_news(&mut seen, &path), "removed");
        assert!(!is_news(&mut seen, &path), "still not there");
    }

    #[test]
    fn ar4_what_is_remembered_has_a_bound() {
        let mut seen = Seen::default();
        for file in 0..MOST + 10 {
            assert!(seen.is_news(Path::new(&format!("/nowhere/{file}")), None));
        }
        assert!(seen.files.len() <= MOST, "{}", seen.files.len());
    }
}
