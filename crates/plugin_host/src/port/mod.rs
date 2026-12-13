//! The project of the port of a third-party plugin to Rust (AG-12, docs/decisions/0124, 0130): `rust/` of its folder,
//! begun from its snapshot.
//!
//! - `rust/src/lib.rs` — the start ([`stub`]): a function for each handler the contributions of the snapshot reach,
//!   written only when there is none: the sources of an earlier port are the start of the next one and are never
//!   written over.
//! - `rust/TASK.md` — the task, written anew at every port: the paths and the recordings may have changed. Its text is
//!   the control API's, given by the caller ([`begin`]): the host knows what it is made of ([`Facts`]), not its
//!   words.
//!
//! Nothing else is written into `rust/`: the build writes its `Cargo.toml` in a copy of its own (docs/decisions/0124).
//! `rust/` and `rust/src/` are directories of the folder of the plugin, not links: what is not is refused before
//! anything is written, as nothing of a plugin is read through a link. Every file is written whole — a hidden file,
//! then a rename — through `webcyclone_core::writes`, so a write the system refused this process is done again
//! (docs/decisions/0114).

pub mod handlers;
pub mod stub;

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

use webcyclone_core::{ErrorCode, api::errors::ApiError, api::manifest::Manifest, writes};

pub use stub::Reached;

use crate::{
    lifecycle::frozen::{FROZEN, Snapshot},
    recording::{self, replay},
};

/// The folder of the version in Rust in the folder of a plugin.
pub const RUST: &str = crate::lifecycle::port::RUST;
/// Its sources, `.rs` files only, `lib.rs` the root.
pub const SOURCES: &str = "rust/src";
/// The root of the sources, which the start writes.
pub const LIB_RS: &str = "lib.rs";
/// The task of the port, in `rust/`.
pub const TASK: &str = "rust/TASK.md";

/// A recording of the plugin, as the task names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recording {
    pub name: String,
    /// `recordings/<name>.json` of the folder of the plugin.
    pub file: PathBuf,
    /// The calls into the plugin it has, `activate` too.
    pub calls: usize,
    /// The handlers it calls, as the contract names them: `command-handler.run`.
    pub handlers: BTreeSet<&'static str>,
    /// Why a replay could not read it: then it calls no handler here.
    pub unreadable: Option<ApiError>,
}

/// What the task of a port is made of, read from the folder of the plugin and its snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct Facts {
    pub id: String,
    /// The folder of the plugin.
    pub folder: PathBuf,
    /// The manifest of the snapshot: the one of the version in Rust too.
    pub manifest: Manifest,
    /// The modules of the snapshot from the folder of the plugin, `frozen/src/main.ts`, in the order they run, the
    /// entry last.
    pub modules: Vec<String>,
    /// The handlers of the start: the ones the contributions reach, in the order of the SDK.
    pub handlers: Vec<Reached>,
    /// The recordings, by name.
    pub recordings: Vec<Recording>,
}

impl Facts {
    /// The handlers of the start that its contributions need and no recording calls, as the contract names them: the
    /// rule of the gate of a port.
    pub fn uncovered(&self) -> Vec<&'static str> {
        let called: BTreeSet<&str> = self
            .recordings
            .iter()
            .flat_map(|recording| recording.handlers.iter().copied())
            .collect();
        let handlers = self.handlers.iter().filter(|reached| reached.required);
        let handlers = handlers.map(|reached| reached.handler.name);
        handlers.filter(|name| !called.contains(name)).collect()
    }
}

/// What beginning a port did.
#[derive(Clone, Debug, PartialEq)]
pub struct Begun {
    pub facts: Facts,
    /// The files written into `rust/src/`, relative to it: `lib.rs`; none when it was there.
    pub written: Vec<String>,
    /// `rust/TASK.md`, written.
    pub task: PathBuf,
}

/// What the port of the frozen plugin `id` in `folder` starts from: its snapshot, the handlers the start has, its
/// recordings and what each calls. Reads the disk.
pub(crate) fn facts(folder: &Path, id: &str, snapshot: &Snapshot) -> Facts {
    let recordings = recording::list(folder)
        .into_iter()
        .map(|file| {
            let read = replay::read(folder, id, &file.name);
            let (handlers, unreadable) = match read {
                Ok(recorded) => (recorded.handlers(), None),
                Err(error) => (BTreeSet::new(), Some(error)),
            };
            Recording {
                name: file.name,
                file: file.file,
                calls: file.calls as usize,
                handlers,
                unreadable,
            }
        })
        .collect();
    Facts {
        id: id.to_owned(),
        folder: folder.to_owned(),
        manifest: snapshot.read.manifest.clone(),
        modules: snapshot
            .order
            .iter()
            .map(|path| format!("{FROZEN}/{path}"))
            .collect(),
        handlers: stub::reached(&snapshot.read.manifest),
        recordings,
    }
}

/// The start of the sources of the snapshot.
pub(crate) fn start_of(snapshot: &Snapshot) -> String {
    stub::lib_rs(stub::Of {
        manifest: &snapshot.read.manifest,
        modules: &snapshot.modules,
        order: &snapshot.order,
        main: snapshot.main.as_deref(),
    })
}

/// Writes `rust/` of the folder of the plugin `id`: `rust/src/lib.rs` with `start` unless it is there, and
/// `rust/TASK.md` with `task`. Waits for the disk and for the tries of a write the system refused this process: on a
/// thread of its own. The answer is what was written into `rust/src/`.
pub(crate) fn write(
    folder: &Path,
    id: &str,
    start: String,
    task: String,
) -> Result<Vec<String>, ApiError> {
    for path in [RUST, SOURCES] {
        let refused = match fs::symlink_metadata(folder.join(path)) {
            Ok(found) if found.file_type().is_symlink() => Some("is a link"),
            Ok(found) if !found.is_dir() => Some("is not a folder"),
            Ok(_) => None,
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(_) => Some("cannot be read"),
        };
        if let Some(why) = refused {
            return Err(unwritable(
                id,
                path,
                format!(
                    "`{path}` of the folder of the plugin {why}: the sources of a port are a folder of its own"
                ),
                format!(
                    "remove `{path}` or make it a folder of the plugin, not a link, then port it again"
                ),
            ));
        }
    }
    let (into, task_file) = (folder.to_owned(), folder.join(TASK));
    let written = writes::write(
        &task_file,
        writes::Place::Data,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || write_now(&into, &start, &task),
    );
    futures_lite::future::block_on(written).map_err(|error| {
        let fix = match writes::Failure::found_in(&error) {
            Some(writes::Failure::RefusedToProcess) => writes::refused_fix(
                "port the plugin again in a minute",
                "quit WebCyclone, start it again and port the plugin again",
            ),
            _ => "check the permissions and the free space of the disk, then port the plugin again"
                .to_owned(),
        };
        unwritable(
            id,
            RUST,
            format!("the project of the port cannot be written: {error}"),
            fix,
        )
    })
}

/// One try of [`write`]: an error carries why it failed (`writes::Failure::found_in`).
fn write_now(folder: &Path, start: &str, task: &str) -> io::Result<Vec<String>> {
    let failed =
        |error: io::Error, path: &Path| writes::failed_to_write(writes::Place::Data, path, error);
    let sources = folder.join(SOURCES);
    writes::create_dir_all(&sources, None).map_err(|error| failed(error, &sources))?;
    let mut written = Vec::new();
    let lib = sources.join(LIB_RS);
    let start_file = hidden(&sources, LIB_RS);
    whole(&start_file, start).map_err(|error| failed(error, &start_file))?;
    // A `lib.rs` that is there — of an earlier port, of the agent, one that came meanwhile — is never written over.
    match writes::rename_no_replace(&start_file, &lib) {
        Ok(()) => written.push(LIB_RS.to_owned()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            let _ = fs::remove_file(&start_file);
        }
        Err(error) => {
            let _ = fs::remove_file(&start_file);
            return Err(failed(error, &lib));
        }
    }
    let task_file = folder.join(TASK);
    let hidden = hidden(&folder.join(RUST), "TASK.md");
    whole(&hidden, task).map_err(|error| failed(error, &hidden))?;
    writes::rename(&hidden, &task_file).map_err(|error| {
        let _ = fs::remove_file(&hidden);
        failed(error, &task_file)
    })?;
    writes::wrote(writes::Place::Data);
    Ok(written)
}

/// Writes `text` into a new file.
fn whole(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write as _;
    let mut file = writes::create_new(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// A hidden name next to `name` in `dir` that no other write of this process takes: the builder copies no hidden
/// file, and the repository of the configuration commits none.
fn hidden(dir: &Path, name: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let count = WRITES.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".{name}.{}-{count}.tmp", std::process::id()))
}

fn unwritable(id: &str, path: &str, message: String, fix: String) -> ApiError {
    ErrorCode::PortUnwritable.error(
        format!("plugin {id}, {path}"),
        message,
        "a folder of the plugin that can be written, with `rust/` a folder of its own",
        fix,
    )
}
