//! The install of a toolchain: its archives downloaded one after another by the service `downloads`, then its root
//! laid out from them by the `manifest.in` of each archive (the format of rust-installer: `components` names the
//! components, `<component>/manifest.in` has a line `file:<path>` or `dir:<path>` for what it installs) in a directory
//! of its own, which is renamed to the root when it is complete. The files get a second name in the root, not a copy:
//! the same volume, no time and no room; the downloaded directories are removed when the root is there, the toolchains
//! of other versions too.
//!
//! The layout is a write of the data of the application: a try the system refused this process is done again whole
//! (docs/decisions/0114). A person stops the install with the button of its operation; the application stops it when
//! it quits.

use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use super::{Inner, Pinned};
use crate::{
    api::errors::ApiError,
    downloads::{RemoveOnDrop, unique},
    error::ErrorCode,
    operations::{CoreText, Operation, OperationText},
    writes::{self, Failure, Kind, Patience, Place},
};

/// Whether a toolchain is complete at `root`: what its builds run is there. The root gets its name only when it is.
pub(super) fn is_complete(root: &Path) -> bool {
    root.join("bin").join("cargo").is_file() && root.join("bin").join("rustc").is_file()
}

/// Downloads and lays out the toolchain of `inner` unless it is there; returns its root.
pub(super) async fn install(
    inner: &Inner,
    cancelled: Arc<AtomicBool>,
) -> Result<PathBuf, ApiError> {
    let pinned = &inner.pinned;
    let Some(toolchains) = inner.toolchains.clone() else {
        return Err(failed(
            pinned,
            "the application has no directory for its data".into(),
            "start WebCyclone with a home directory",
        ));
    };
    let root = toolchains.join(pinned.name());
    // Stops the tries of the layout too, when a person stops the install.
    let stop = writes::Stop::new();
    let operation = inner.operations.as_ref().map(|operations| {
        let operation = operations.begin(OperationText::Core(CoreText::InstallingRust {
            version: pinned.version.clone(),
        }));
        let (stopping, stopping_writes) = (cancelled.clone(), stop.clone());
        operation.set_stop(Some(Arc::new(move || {
            stopping.store(true, Ordering::SeqCst);
            stopping_writes.stop();
        })));
        operation
    });
    let installed = steps(
        inner,
        &toolchains,
        &root,
        &cancelled,
        &stop,
        operation.as_ref(),
    )
    .await;
    if installed.is_err()
        && let Some(operation) = operation
    {
        operation.fail();
    }
    installed
}

async fn steps(
    inner: &Inner,
    toolchains: &Path,
    root: &Path,
    cancelled: &Arc<AtomicBool>,
    stop: &writes::Stop,
    operation: Option<&Operation>,
) -> Result<PathBuf, ApiError> {
    let pinned = &inner.pinned;
    if is_complete(root) {
        remove_others(toolchains, &pinned.name());
        return Ok(root.to_owned());
    }
    let total = pinned.download_bytes().max(1) as f32;
    let mut done = 0;
    let mut unpacked = Vec::new();
    for archive in &pinned.archives {
        if let Some(operation) = operation {
            let file = Pinned::file_of(archive).to_owned();
            let detail = OperationText::Core(CoreText::Downloading { download: file });
            operation.report(Some(detail), Some(done as f32 / total));
        }
        if cancelled.load(Ordering::SeqCst) {
            return Err(stopped(pinned));
        }
        let download = Pinned::download(archive);
        let directory = inner
            .downloads
            .fetch_pinned(download, cancelled.clone())
            .await?;
        done += archive.bytes;
        unpacked.push(directory);
    }
    if cancelled.load(Ordering::SeqCst) {
        return Err(stopped(pinned));
    }
    if let Some(operation) = operation {
        operation.report(None, Some(1.0));
    }
    let (into, name, from) = (toolchains.to_owned(), pinned.name(), unpacked.clone());
    let laid_out = writes::write(
        root,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        Some(stop),
        move || lay_out(&into, &name, &from),
    );
    if let Err(error) = laid_out.await {
        if writes::is_replaced(&error) || cancelled.load(Ordering::SeqCst) {
            return Err(stopped(pinned));
        }
        return Err(unwritable(pinned, root, &error));
    }
    // Everything downloaded has a name in the root now.
    for directory in unpacked {
        let _ = fs::remove_dir_all(directory);
    }
    remove_others(toolchains, &pinned.name());
    Ok(root.to_owned())
}

/// One try of the layout: under the lock of the toolchains, which another process of WebCyclone takes too, a
/// directory of its own gets every file the archives install, and the name of the root when it is complete.
fn lay_out(toolchains: &Path, name: &str, unpacked: &[PathBuf]) -> io::Result<()> {
    let written = |path: &Path, error: io::Error| writes::failed_to_write(Place::Data, path, error);
    writes::create_dir_all(toolchains, None).map_err(|error| written(toolchains, error))?;
    let _locked = crate::paths::lock_for_writing(&toolchains.with_extension("lock"))?;
    let root = toolchains.join(name);
    if is_complete(&root) {
        return Ok(());
    }
    remove_leftovers(toolchains);
    let partial = toolchains.join(format!(".partial-{name}-{}", unique()));
    writes::create_dir_all(&partial, None).map_err(|error| written(&partial, error))?;
    let _partial = RemoveOnDrop(partial.clone());
    for directory in unpacked {
        let top = only_directory(directory)?;
        let components = fs::read_to_string(top.join("components"))?;
        for component in components.split_whitespace() {
            let component = top.join(relative(component)?);
            let manifest = fs::read_to_string(component.join("manifest.in"))?;
            for line in manifest
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
            {
                if let Some(file) = line.strip_prefix("file:") {
                    let file = relative(file)?;
                    link(&component.join(&file), &partial.join(&file))?;
                } else if let Some(tree) = line.strip_prefix("dir:") {
                    let tree = relative(tree)?;
                    link_tree(&component.join(&tree), &partial.join(&tree))?;
                } else {
                    return Err(io::Error::other(format!(
                        "{}: a line of manifest.in that is neither file: nor dir: — {line}",
                        component.display()
                    )));
                }
            }
        }
    }
    if !is_complete(&partial) {
        return Err(io::Error::other(
            "the archives have no bin/cargo and bin/rustc: they are not the toolchain",
        ));
    }
    match writes::rename(&partial, &root) {
        Ok(()) => Ok(()),
        // Another process of WebCyclone was faster.
        Err(_) if is_complete(&root) => Ok(()),
        Err(error) => Err(written(&root, error)),
    }
}

/// The one directory an archive of rust-installer has at its top, named as the archive.
fn only_directory(unpacked: &Path) -> io::Result<PathBuf> {
    let mut found = None;
    for entry in fs::read_dir(unpacked)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            if found.is_some() {
                return Err(io::Error::other(format!(
                    "{}: more than one directory at the top of the archive",
                    unpacked.display()
                )));
            }
            found = Some(entry.path());
        }
    }
    found.ok_or_else(|| {
        io::Error::other(format!(
            "{}: the archive has no directory",
            unpacked.display()
        ))
    })
}

/// A path of a manifest: names only, nothing that leaves the directory.
fn relative(path: &str) -> io::Result<PathBuf> {
    let path = Path::new(path);
    let names = path
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    if !names || path.as_os_str().is_empty() {
        return Err(io::Error::other(format!(
            "`{}` of a manifest leads out of its directory",
            path.display()
        )));
    }
    Ok(path.to_owned())
}

/// The file `from` gets the second name `to`; the directories above `to` are made.
fn link(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        writes::create_dir_all(parent, None)
            .map_err(|error| writes::failed_to_write(Place::Data, parent, error))?;
    }
    // Only files: the unpacking of the downloads made no links.
    if !fs::symlink_metadata(from)?.is_file() {
        return Err(io::Error::other(format!(
            "{} is not a file",
            from.display()
        )));
    }
    writes::hard_link(from, to).map_err(|error| writes::failed_to_write(Place::Data, to, error))
}

/// Every file under the directory `from` gets its name under `to`.
fn link_tree(from: &Path, to: &Path) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            link_tree(&entry.path(), &to.join(entry.file_name()))?;
        } else {
            link(&entry.path(), &to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// What a layout that did not end left behind: under the lock, nobody lays out now.
fn remove_leftovers(toolchains: &Path) {
    let Ok(entries) = fs::read_dir(toolchains) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(".partial-") {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// The toolchains of other versions: the one of this build is installed, the others are not built with any more.
fn remove_others(toolchains: &Path, name: &str) {
    let Ok(entries) = fs::read_dir(toolchains) else {
        return;
    };
    for entry in entries.flatten() {
        let other = entry.file_name().to_string_lossy().into_owned();
        if other.starts_with("rust-") && other != name && entry.path().is_dir() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn failed(pinned: &Pinned, reason: String, fix: &str) -> ApiError {
    ErrorCode::DownloadsFailed.error(
        format!("the compiler of Rust {}", pinned.version),
        reason,
        "the compiler of Rust downloaded and laid out",
        fix,
    )
}

fn stopped(pinned: &Pinned) -> ApiError {
    failed(
        pinned,
        "the download was cancelled".into(),
        "allow it again when the compiler of Rust is needed",
    )
}

/// What to do follows from why the layout failed (docs/decisions/0047, 0114).
fn unwritable(pinned: &Pinned, root: &Path, error: &io::Error) -> ApiError {
    let fix = match Failure::found_in(error) {
        Some(Failure::NoRoom) => "make room on the disk, then repeat".to_owned(),
        Some(Failure::ReadOnlyDisk) => {
            "the directory of the data of WebCyclone is on a disk that can only be read".to_owned()
        }
        Some(Failure::NotPermitted) => {
            "let the user write the directory of the data of WebCyclone, then repeat".to_owned()
        }
        Some(Failure::RefusedToProcess) => writes::refused_fix(
            "repeat in a minute",
            "quit WebCyclone, start it again and repeat",
        ),
        Some(Failure::Other) | None => "check the disk, then repeat".to_owned(),
    };
    failed(
        pinned,
        format!("{} cannot be laid out: {error}", root.display()),
        &fix,
    )
}
