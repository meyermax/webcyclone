//! The bytecode of frozen plugins, a cache in the data of the application (PL-21, docs/decisions/0069, question
//! 15; 0079): `<plugin cache>/bytecode/<id>/<engine>-<fingerprint>.wcbc`. Bytecode is bound to the build of the
//! engine module and is made again from the snapshot of the plugin when it is not here, so it never travels with
//! the plugin and never is in its folder.
//!
//! A file says the SHA-256 of the engine module, the fingerprint of the snapshot and the SHA-256 of the bytecode
//! after it; a file that does not say what it should — another engine, another snapshot, a byte changed, cut
//! short — is not used, and the bytecode is made again (PL-16, REL-1). A plugin keeps one file: a new one removes
//! the others of its folder; an unfreeze removes them all; a folder nobody used for [`UNUSED`] goes with the next
//! write. So the cache does not grow beyond the plugins that are frozen.

use std::{
    fs,
    io::Read as _,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

use sha2::{Digest, Sha256};

use super::frozen::write_file;
use crate::{engine_sha256, lock};

/// The first line of a file of the cache.
const MAGIC: &str = "webcyclone bytecode 1";
/// More is not bytecode of a plugin: the limits of a plugin are 16 MiB of TypeScript.
const MAX_FILE: u64 = 256 << 20;
/// A folder of a plugin nobody loaded from for so long goes.
pub(crate) const UNUSED: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The cache of the process. Every method reads or writes the disk: call it on a thread of its own (AR-4).
pub(crate) struct BytecodeCache {
    /// `None`: no cache, the bytecode is made at every load.
    folder: Option<PathBuf>,
    /// The SHA-256 of the engine module, or what a test says it is.
    engine: Mutex<String>,
}

impl BytecodeCache {
    pub(crate) fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            engine: Mutex::new(engine_sha256().to_owned()),
        }
    }

    /// For tests: as if the engine module were another build.
    pub(crate) fn pretend_engine(&self, engine: &str) {
        *lock(&self.engine) = engine.to_owned();
    }

    fn engine(&self) -> String {
        lock(&self.engine).clone()
    }

    /// The folder of a plugin, when its id is a name of a folder (a segment of an id: letters, digits, `.`, `-`).
    fn of(&self, id: &str) -> Option<PathBuf> {
        let fits = !id.is_empty()
            && !id.starts_with('.')
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-');
        let folder = self.folder.as_ref()?;
        fits.then(|| folder.join(id))
    }

    fn file(&self, id: &str, fingerprint: &str) -> Option<PathBuf> {
        let engine = self.engine();
        let name = format!(
            "{}-{}.wcbc",
            engine.get(..16).unwrap_or(&engine),
            fingerprint.get(..16).unwrap_or(fingerprint)
        );
        Some(self.of(id)?.join(name))
    }

    /// The bytecode of the snapshot with this fingerprint for this engine, if a whole one is here.
    pub(crate) fn read(&self, id: &str, fingerprint: &str) -> Option<Vec<u8>> {
        let file = self.file(id, fingerprint)?;
        let metadata = fs::symlink_metadata(&file).ok()?;
        if !metadata.file_type().is_file() || metadata.len() > MAX_FILE {
            return None;
        }
        let mut bytes = Vec::new();
        fs::File::open(&file)
            .ok()?
            .take(MAX_FILE)
            .read_to_end(&mut bytes)
            .ok()?;
        let bytecode = parse(&bytes, &self.engine(), fingerprint)?.to_vec();
        // Used: the folder is not old.
        if let Ok(opened) = fs::File::options().write(true).open(&file) {
            let _ = opened.set_modified(SystemTime::now());
        }
        Some(bytecode)
    }

    /// Keeps the bytecode of the snapshot with this fingerprint, the only file of the plugin; an error is not told:
    /// the bytecode is made again at the next load.
    pub(crate) fn write(&self, id: &str, fingerprint: &str, bytecode: &[u8]) {
        let Some(file) = self.file(id, fingerprint) else {
            return;
        };
        let Some(folder) = file.parent() else {
            return;
        };
        let _ = fs::create_dir_all(folder);
        let mut bytes = header(&self.engine(), fingerprint, bytecode).into_bytes();
        bytes.extend_from_slice(bytecode);
        static WRITES: AtomicU64 = AtomicU64::new(0);
        let count = WRITES.fetch_add(1, Ordering::SeqCst);
        let temporary = folder.join(format!(".{}-{count}.tmp", std::process::id()));
        let written = write_file(&temporary, &bytes).and_then(|()| fs::rename(&temporary, &file));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
            return;
        }
        if let Ok(entries) = fs::read_dir(folder) {
            for entry in entries.flatten() {
                if entry.path() != file && !entry.file_name().to_string_lossy().starts_with('.') {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        if let Some(all) = &self.folder {
            remove_unused(all, SystemTime::now());
        }
    }

    /// The plugin is no longer frozen here: its bytecode goes.
    pub(crate) fn forget(&self, id: &str) {
        if let Some(folder) = self.of(id) {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

/// What a file says before its bytecode.
fn header(engine: &str, fingerprint: &str, bytecode: &[u8]) -> String {
    let sum: String = Sha256::digest(bytecode)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{MAGIC}\nengine {engine}\nfingerprint {fingerprint}\nsha256 {sum}\n")
}

/// The bytecode of a file of the cache when the file says it is of this engine and this snapshot and its bytes
/// are whole.
fn parse<'a>(bytes: &'a [u8], engine: &str, fingerprint: &str) -> Option<&'a [u8]> {
    let mut rest = bytes;
    let mut line = || -> Option<&'a str> {
        let end = rest.iter().position(|byte| *byte == b'\n')?;
        let text = std::str::from_utf8(&rest[..end]).ok()?;
        rest = &rest[end + 1..];
        Some(text)
    };
    let (magic, of_engine, of_snapshot, sum) = (line()?, line()?, line()?, line()?);
    let expected = header(engine, fingerprint, rest);
    (format!("{magic}\n{of_engine}\n{of_snapshot}\n{sum}\n") == expected).then_some(rest)
}

/// Removes the folders of plugins whose files nobody used for [`UNUSED`].
fn remove_unused(all: &Path, now: SystemTime) {
    let Ok(folders) = fs::read_dir(all) else {
        return;
    };
    for folder in folders.flatten() {
        let Ok(files) = fs::read_dir(folder.path()) else {
            continue;
        };
        let used = files
            .flatten()
            .filter_map(|file| file.metadata().ok()?.modified().ok())
            .max();
        let old = used.is_none_or(|used| now.duration_since(used).is_ok_and(|age| age > UNUSED));
        if old {
            let _ = fs::remove_dir_all(folder.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PL-16, REL-1: a file of the cache is used only when it is whole and of this engine and this snapshot.
    #[test]
    fn pl16_a_file_of_the_cache_is_whole_and_of_its_engine_and_snapshot() {
        let bytecode = b"WCBC bytes of a plugin".to_vec();
        let mut file = header("e1", "f1", &bytecode).into_bytes();
        file.extend_from_slice(&bytecode);
        assert_eq!(parse(&file, "e1", "f1"), Some(bytecode.as_slice()));
        assert_eq!(parse(&file, "e2", "f1"), None, "another engine");
        assert_eq!(parse(&file, "e1", "f2"), None, "another snapshot");
        assert_eq!(
            parse(&file[..file.len() - 1], "e1", "f1"),
            None,
            "cut short"
        );
        for position in [0, 10, file.len() - 3] {
            let mut changed = file.clone();
            changed[position] ^= 0x20;
            assert_eq!(parse(&changed, "e1", "f1"), None, "a byte at {position}");
        }
        assert_eq!(parse(b"", "e1", "f1"), None);
    }

    /// PL-21: the cache keeps one file a plugin, its folder goes with an unfreeze, and a folder nobody used for a
    /// month goes with the next write of any plugin.
    #[test]
    fn pl21_the_cache_keeps_one_file_a_plugin_and_forgets() {
        let data = tempfile::tempdir().unwrap();
        let cache = BytecodeCache::new(Some(data.path().to_owned()));
        cache.write("acme.a", "f1", b"one");
        cache.write("acme.a", "f2", b"two");
        let files = |id: &str| -> Vec<String> {
            let entries = fs::read_dir(data.path().join(id)).map(|entries| entries.flatten());
            let names = entries
                .into_iter()
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned());
            names.collect()
        };
        assert_eq!(files("acme.a").len(), 1);
        assert_eq!(
            cache.read("acme.a", "f2").as_deref(),
            Some(b"two".as_slice())
        );
        assert_eq!(cache.read("acme.a", "f1"), None);
        cache.pretend_engine("another");
        assert_eq!(cache.read("acme.a", "f2"), None, "another engine");

        let old = data.path().join("acme.old");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("x.wcbc"), b"x").unwrap();
        let month = SystemTime::now() - UNUSED - Duration::from_secs(60);
        fs::File::options()
            .write(true)
            .open(old.join("x.wcbc"))
            .unwrap()
            .set_modified(month)
            .unwrap();
        cache.write("acme.b", "f1", b"three");
        assert!(!old.exists(), "unused for a month");
        assert!(data.path().join("acme.b").exists());
        cache.forget("acme.b");
        assert!(!data.path().join("acme.b").exists());
        assert_eq!(
            BytecodeCache::new(Some(data.path().to_owned())).of("../x"),
            None
        );
    }
}
