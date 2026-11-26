//! Unpacking a `.tar.gz` without leaving its directory (SEC-3).
//!
//! Only files and directories are unpacked. A path with `..`, a root or a drive, a symbolic or a hard
//! link and a special file make the whole archive refused: through any of them a file outside of the
//! directory would be written.

use std::{
    fs,
    io::{self, BufReader, Read},
    path::{Component, Path, PathBuf},
};

use tar::EntryType;

/// More than this is not what a plugin downloads.
const MAX_UNPACKED: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;

/// Unpacks `archive` into the empty directory `into`. What is unpacked before an error stays: the caller
/// removes the directory.
pub(super) fn unpack(
    archive: &Path,
    into: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    let file = fs::File::open(archive).map_err(|error| error.to_string())?;
    let decoder = flate2::read::GzDecoder::new(BufReader::new(file));
    let mut archive = tar::Archive::new(decoder);
    let mut unpacked = 0_u64;
    let entries = archive.entries().map_err(|error| error.to_string())?;
    for (index, entry) in entries.enumerate() {
        if cancelled() {
            return Err("the download was cancelled".into());
        }
        if index >= MAX_ENTRIES {
            return Err(format!("it has more than {MAX_ENTRIES} entries"));
        }
        let mut entry = entry.map_err(|error| error.to_string())?;
        let path = entry
            .path()
            .map_err(|error| error.to_string())?
            .into_owned();
        let kind = entry.header().entry_type();
        if kind == EntryType::XGlobalHeader {
            continue;
        }
        let relative = inside(&path)?;
        let target = into.join(&relative);
        match kind {
            EntryType::Directory => {
                fs::create_dir_all(&target).map_err(|error| place(&path, &error))?
            }
            EntryType::Regular | EntryType::Continuous => {
                let size = entry.header().size().map_err(|error| error.to_string())?;
                unpacked = unpacked.saturating_add(size);
                if unpacked > MAX_UNPACKED {
                    return Err(format!("it has more than {MAX_UNPACKED} bytes"));
                }
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|error| place(&path, &error))?;
                }
                let mut file = fs::File::create(&target).map_err(|error| place(&path, &error))?;
                let mut limited = (&mut entry).take(size);
                io::copy(&mut limited, &mut file).map_err(|error| place(&path, &error))?;
                let mode = entry.header().mode().unwrap_or(0o644);
                set_mode(&target, mode).map_err(|error| place(&path, &error))?;
            }
            other => {
                return Err(format!(
                    "`{}` is {}: links and special files are not unpacked",
                    path.display(),
                    describe(other)
                ));
            }
        }
    }
    Ok(())
}

/// The path inside the directory: only names.
fn inside(path: &Path) -> Result<PathBuf, String> {
    let mut relative = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => relative.push(name),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "`{}` leads out of the directory it is unpacked into",
                    path.display()
                ));
            }
        }
    }
    if relative.as_os_str().is_empty() {
        return Err(format!("`{}` has no name", path.display()));
    }
    Ok(relative)
}

fn place(path: &Path, error: &io::Error) -> String {
    format!("`{}`: {error}", path.display())
}

fn describe(kind: EntryType) -> &'static str {
    match kind {
        EntryType::Symlink => "a symbolic link",
        EntryType::Link => "a hard link",
        EntryType::Char | EntryType::Block => "a device",
        EntryType::Fifo => "a pipe",
        _ => "an entry of an unknown kind",
    }
}

/// Executable stays executable; nothing else of the mode is kept.
#[cfg(unix)]
fn set_mode(file: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if mode & 0o111 != 0 { 0o755 } else { 0o644 };
    fs::set_permissions(file, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_file: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}
