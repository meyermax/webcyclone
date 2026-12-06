//! The saves of a person that every process of WebCyclone with this directory of the settings sees (AG-4, review A
//! of stage 5, finding O2, docs/decisions/0102). A project opened from the command line while WebCyclone runs is a
//! process of its own: a file of the configuration the person saved there is theirs also for the agent of the other
//! process.
//!
//! A save is a line of a file in the directory of git — in the data directory, which no watcher of WebCyclone looks
//! at, so writing it wakes no process at rest (docs/decisions/0066) —: the path relative to the working tree and the
//! fingerprint of its bytes as they were saved, written under the lock of the repository between processes. The next
//! operation of any process, which holds that lock, takes every save whose file still has those bytes as the
//! person's, and empties the file: a file changed after the save (by an agent) is not the person's any more. At most
//! [`MOST`] saves are kept, the latest of each path.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use sha2::{Digest, Sha256};

/// The name of the file in the directory of git.
pub const SAVES: &str = "webcyclone-saves";

/// The most saves the file keeps; the oldest go first.
pub const MOST: usize = 1024;

/// A file of the configuration, or a folder of it, as its bytes are now: the files of a folder by their names. A
/// path that is not there has a fingerprint of its own.
pub(crate) fn fingerprint(path: &Path) -> String {
    let mut hasher = Sha256::new();
    add(&mut hasher, path, "");
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn add(hasher: &mut Sha256, path: &Path, name: &str) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        hasher.update(format!("missing {name}\n"));
        return;
    };
    if metadata.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        entries.sort();
        hasher.update(format!("folder {name}\n"));
        for entry in entries {
            let child = entry
                .file_name()
                .map(|child| child.to_string_lossy().into_owned())
                .unwrap_or_default();
            add(hasher, &entry, &format!("{name}/{child}"));
        }
        return;
    }
    let bytes = fs::read(path).unwrap_or_default();
    hasher.update(format!("file {name} {}\n", bytes.len()));
    hasher.update(&bytes);
}

/// The saves in the file: `(path, fingerprint)`, the oldest first. A line that is not one is left out.
fn read(file: &Path) -> Vec<(String, String)> {
    let Ok(text) = fs::read_to_string(file) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let (fingerprint, path) = line.split_once(' ')?;
            let is_hash =
                fingerprint.len() == 64 && fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit());
            (is_hash && !path.is_empty()).then(|| (path.to_owned(), fingerprint.to_owned()))
        })
        .collect()
}

fn write(file: &Path, saves: &[(String, String)]) -> io::Result<()> {
    if saves.is_empty() {
        return match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    let text: String = saves
        .iter()
        .map(|(path, fingerprint)| format!("{fingerprint} {path}\n"))
        .collect();
    let partial = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&partial, text)?;
    fs::rename(&partial, file)
}

/// Writes the save of `relative` with its bytes now, under the lock of the repository `lock` that the caller holds.
pub(crate) fn note(git_dir: &Path, work_tree: &Path, relative: &str) -> io::Result<()> {
    let file = git_dir.join(SAVES);
    let mut saves = read(&file);
    saves.retain(|(path, _)| path != relative);
    saves.push((relative.to_owned(), fingerprint(&work_tree.join(relative))));
    let extra = saves.len().saturating_sub(MOST);
    saves.drain(..extra);
    write(&file, &saves)
}

/// Takes the saves of every process: the paths whose files still have the bytes saved. The file is emptied. The
/// caller holds the lock of the repository.
pub(crate) fn take(git_dir: &Path, work_tree: &Path) -> Vec<String> {
    let file = git_dir.join(SAVES);
    let saves = read(&file);
    if saves.is_empty() {
        return Vec::new();
    }
    let _ = write(&file, &[]);
    saves
        .into_iter()
        .filter(|(path, saved)| fingerprint(&work_tree.join(path)) == *saved)
        .map(|(path, _)| path)
        .collect()
}

/// How long a save waits for the lock of the repository that an operation of another process holds.
pub(crate) const WAIT: Duration = Duration::from_secs(15);
