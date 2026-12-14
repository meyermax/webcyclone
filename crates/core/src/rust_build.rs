//! The build of the sources in Rust of a plugin (AG-13, AG-6, SEC-1; docs/decisions/0124, 0127): `cargo` of the
//! toolchain WebCyclone installed, in a copy of the sources, offline, under the sandbox of the system and the watchdog.
//!
//! - **The copy.** `<data>/builds/<plugin>/`, one a plugin with its own `target` (a build reads only its own copy, not
//!   the module of another plugin). `src/` is the plugin's `rust/src/`: the plain files `.rs`, in directories that are
//!   not links and not hidden; links are not copied. `Cargo.toml` and `Cargo.lock` are the ones of the closed set,
//!   as they are ([`BuildSet`], which the application fills from the set it carries); an empty `HOME`, `CARGO_HOME` and
//!   `TMPDIR` of the copy; nothing else at its top. A missing `src/lib.rs` is said before `cargo` runs.
//! - **The command.** `env -i` with only those and `PATH` of the toolchain; `cargo build --offline --locked --release
//!   --target wasm32-wasip2 --message-format=json` — or `cargo check` —, the settings and the flags of the set (its
//!   source in place of crates.io, its object for the linker, its own remapping) and `--remap-path-prefix` of the
//!   copy: the bytes of the module do not depend on the directories. The `target` of a copy is for one version of the
//!   set: another one builds the copy anew.
//! - **The sandbox and the watchdog** — `sandbox.rs`, `watchdog.rs`: no sandbox, no build (`port.no-sandbox`); 60 s or
//!   1 GiB, `port.build-stopped`.
//! - **The result.** The module and its SHA-256, taken only when `cargo` ended with 0, the previous one removed before
//!   the build; or the messages of the compiler with their places in `rust/src/` (`messages.rs`). With them the
//!   fingerprint of the sources the copy has: what was built, not what `rust/src/` has by then.
//! - **One build of a plugin at a time.** The copy is one: a build holds the lock of the system on
//!   `<data>/builds/.<plugin>.lock` from the sources it writes into the copy to the module it reads out of it, and the
//!   next one — in this process or another — waits (review A of stage 6, finding 4).
//!
//! [`build`] blocks: for a thread of its own. [`build_in_background`] runs it on one and shows the operation (AR-4).

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};

use crate::{
    api::errors::ApiError,
    downloads::{on_thread, unique},
    error::ErrorCode,
    operations::{CoreText, OperationText, Operations},
    writes,
};

mod messages;
mod sandbox;
#[cfg(test)]
mod tests;
mod watchdog;

pub use messages::{Hint, Level, Message, Place};
pub use watchdog::{LIMITS, Limits, Stop, Stopped, begin, quit, running};

/// The directory of the copies in the data directory.
pub const BUILDS: &str = "builds";

/// Where the system keeps its sandbox.
pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// The target of the modules of plugins.
pub const TARGET: &str = "wasm32-wasip2";

/// At most this much of the sources is copied, or read for their fingerprint.
pub const MOST_SOURCES: u64 = 32 * 1024 * 1024;

/// How often a build that waits for the one before it looks at the lock of the copy.
const LOCK_POLL: Duration = Duration::from_millis(50);

/// Build the module, or only check the sources (what an agent asks while it ports).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Build,
    Check,
}

/// The closed set a build reads, as the application has it laid out (`plugin_host::set`, docs/decisions/0126, 0129):
/// the core knows none of its files, only what the copy and `cargo` are given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildSet {
    /// Where it is laid out: a build may read it, and nothing else of the person.
    pub dir: PathBuf,
    /// The `Cargo.toml` and the `Cargo.lock` of the copy, written there as they are.
    pub cargo_toml: String,
    pub cargo_lock: String,
    /// The settings of `cargo` for the set, each the value of one `--config`.
    pub cargo_config: Vec<String>,
    /// The flags of `rustc` the set needs, after the remapping of the copy.
    pub rustflags: Vec<String>,
    /// Its version, the SHA-256 of what the application carries: the `target` of a copy is for one version.
    pub version: String,
}

/// What to build, where, with what.
#[derive(Clone, Debug)]
pub struct BuildRequest {
    /// The id of the plugin: the name of its copy.
    pub plugin: String,
    /// `rust/src/` of the folder of the plugin.
    pub sources: PathBuf,
    /// The closed set, laid out.
    pub set: BuildSet,
    /// The root of the toolchain: `bin/cargo` is there.
    pub toolchain: PathBuf,
    /// `<data>/builds`.
    pub builds: PathBuf,
    pub mode: Mode,
    pub limits: Limits,
    /// The program of the sandbox: [`SANDBOX_EXEC`], another in the tests.
    pub sandbox: PathBuf,
}

impl BuildRequest {
    /// A build of `plugin` with the limits the owner chose and the sandbox of the system.
    pub fn new(
        plugin: &str,
        sources: &Path,
        set: BuildSet,
        toolchain: &Path,
        builds: &Path,
        mode: Mode,
    ) -> Self {
        Self {
            plugin: plugin.to_owned(),
            sources: sources.to_owned(),
            set,
            toolchain: toolchain.to_owned(),
            builds: builds.to_owned(),
            mode,
            limits: LIMITS,
            sandbox: PathBuf::from(SANDBOX_EXEC),
        }
    }
}

/// What a build gave.
#[derive(Clone, Debug)]
pub struct Built {
    /// The sources compile: no message of the level `error`, and `cargo` ended with 0.
    pub passed: bool,
    /// What the compiler said, in its order.
    pub messages: Vec<Message>,
    /// The module of a build that passed; `None` for a check.
    pub module: Option<Module>,
    /// How long `cargo` ran, on the clock.
    pub took: Duration,
    /// The time of the processor its processes used together.
    pub processor: Duration,
    /// The most resident memory of its process group at a look, in bytes, and the most processes in it.
    pub peak_memory: u64,
    pub most_processes: usize,
    /// The fingerprint of the sources it compiled ([`sources_fingerprint`]): of `src/` of its copy, taken under the
    /// lock of the copy. A gate records this one: `rust/src/` may have changed while it was built.
    pub sources: String,
}

/// The module a build made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    /// In `target` of the copy.
    pub path: PathBuf,
    /// In hex.
    pub sha256: String,
    pub bytes: u64,
}

/// Whether a build can run on this computer: the sandbox of the system is there and works (`port-info`'s
/// `machine.sandbox`). Two short processes in a scratch directory of `builds`.
pub fn sandbox_works(builds: &Path) -> Result<(), ApiError> {
    check_sandbox(Path::new(SANDBOX_EXEC), builds)
}

fn check_sandbox(program: &Path, builds: &Path) -> Result<(), ApiError> {
    let program = sandbox::program(program)?;
    sandbox::check(
        &program,
        &builds.join(format!(".sandbox-check-{}", unique())),
    )
}

/// Builds or checks, on this thread: it waits for `cargo`. `stop` ends it from outside.
pub fn build(request: &BuildRequest, stop: &Stop) -> Result<Built, ApiError> {
    own_directories(request)?;
    plain_id(request)?;
    check_sandbox(&request.sandbox, &request.builds)?;
    let program = sandbox::program(&request.sandbox)?;
    // Held to the end of the build: from the sources written into the copy to the module read out of it.
    let _copy_is_ours = lock_copy(request, stop)?;
    let copy = prepare(request)?;
    let sources = sources_fingerprint(&copy.join("src")).map_err(|error| {
        infrastructure(
            request,
            &format!("the sources of the copy cannot be read: {error}"),
        )
    })?;
    if let Some(missing) = no_root(&request.sources) {
        return Ok(Built {
            passed: false,
            messages: vec![missing],
            module: None,
            took: Duration::ZERO,
            processor: Duration::ZERO,
            peak_memory: 0,
            most_processes: 0,
            sources,
        });
    }
    let real = |path: &Path| {
        path.canonicalize()
            .map_err(|error| infrastructure(request, &format!("{}: {error}", path.display())))
    };
    let (toolchain, set, copy) = (
        real(&request.toolchain)?,
        real(&request.set.dir)?,
        real(&copy)?,
    );
    let target = copy.join("target");
    let mut command = sandbox::command(
        &program,
        &sandbox::Allowed {
            toolchain: &toolchain,
            set: &set,
            build: &copy,
            target: &target,
        },
    );
    command.arg(toolchain.join("bin").join("cargo"));
    command.args(cargo_arguments(request.mode, &copy, &request.set));
    command
        .env_clear()
        .env("HOME", copy.join("home"))
        .env("PATH", toolchain.join("bin"))
        .env("TMPDIR", format!("{}/", copy.join("tmp").display()))
        .env("CARGO_HOME", copy.join("cargo-home"))
        .env("CARGO_NET_OFFLINE", "true")
        .current_dir(&copy);
    let watched = watchdog::watch(command, request.limits, stop)
        .map_err(|error| infrastructure(request, &format!("cargo does not start: {error}")))?;
    if watched.left > 0 {
        return Err(infrastructure(
            request,
            &format!(
                "{} processes of the build are left after its end",
                watched.left
            ),
        ));
    }
    if let Some(stopped) = watched.stopped {
        return Err(stopped_error(
            request,
            stopped,
            watched.took,
            watched.processor,
        ));
    }
    let lines = String::from_utf8_lossy(&watched.stdout);
    let read = messages::read(&lines, &copy.join("Cargo.toml"), &copy);
    let mut messages = read.messages;
    let exited = watched.status.is_some_and(|status| status.success());
    let has_error = messages.iter().any(|message| message.level == Level::Error);
    if !exited && !has_error {
        // An error of cargo itself — of the set or of the files WebCyclone writes, not of the sources — comes only as
        // text.
        let told = String::from_utf8_lossy(&watched.stderr);
        let told: Vec<&str> = told
            .lines()
            .filter(|line| line.trim_start().starts_with("error"))
            .collect();
        messages.push(Message {
            level: Level::Error,
            code: None,
            message: match told.is_empty() {
                true => format!("cargo ended with {:?}", watched.status),
                false => told.join("\n"),
            },
            place: None,
            label: None,
            hints: Vec::new(),
        });
    }
    let passed = exited && !has_error;
    let module = match (passed, request.mode) {
        (true, Mode::Build) => Some(module(request, &read.artifacts)?),
        _ => None,
    };
    Ok(Built {
        passed,
        messages,
        module,
        took: watched.took,
        processor: watched.processor,
        peak_memory: watched.peak_memory,
        most_processes: watched.most_processes,
        sources,
    })
}

/// The id of the plugin is the name of its copy and of the lock of the copy: nothing but a plain name.
fn plain_id(request: &BuildRequest) -> Result<(), ApiError> {
    let plugin = &request.plugin;
    let plain = !plugin.is_empty()
        && !plugin.starts_with('.')
        && plugin
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character));
    match plain {
        true => Ok(()),
        false => Err(infrastructure(
            request,
            "the id of the plugin is not a name of a directory",
        )),
    }
}

/// One build of a plugin at a time, in this process or in another: its copy is one, from the sources written into it
/// to the module read out of it, or a build that begins meanwhile writes its sources over the ones a build waiting for
/// `cargo` is to compile (review A of stage 6, finding 4). The lock of the system on `<builds>/.<plugin>.lock`, which
/// goes with the returned file and with a process that ends. A build waits for the one before it; stopped meanwhile —
/// by the person, by the end of the application — it ends without building.
fn lock_copy(request: &BuildRequest, stop: &Stop) -> Result<fs::File, ApiError> {
    let file = request.builds.join(format!(".{}.lock", request.plugin));
    let disk = |error: io::Error| {
        let error = writes::failed_to_write(writes::Place::Data, &file, error);
        infrastructure(request, &format!("{}: {error}", file.display()))
    };
    writes::create_dir_all(&request.builds, None).map_err(disk)?;
    let mut options = fs::OpenOptions::new();
    let handle =
        writes::open(options.create(true).truncate(false).write(true), &file).map_err(disk)?;
    let began = Instant::now();
    loop {
        match handle.try_lock() {
            Ok(()) => return Ok(handle),
            Err(fs::TryLockError::WouldBlock) => {
                if let Some(stopped) = stop.stopped() {
                    return Err(stopped_error(
                        request,
                        stopped,
                        began.elapsed(),
                        Duration::ZERO,
                    ));
                }
                std::thread::sleep(LOCK_POLL);
            }
            Err(fs::TryLockError::Error(error)) => return Err(disk(error)),
        }
    }
}

/// The fingerprint of sources of a port: SHA-256 of the paths and the bytes of the plain files `.rs` of `src`, in
/// directories that are neither links nor hidden, by the order of the paths — what a build copies, by the same rules
/// (a name that is not UTF-8 is not copied, and not counted). The record of a gate names the one of the copy it built
/// ([`Built::sources`]); the host compares it with the one of `rust/src/` of the folder. A size is looked at before a
/// file is read: sources past [`MOST_SOURCES`] are an error, not a read of a file of any size.
pub fn sources_fingerprint(src: &Path) -> io::Result<String> {
    fn walk(
        dir: &Path,
        base: &Path,
        total: &mut u64,
        found: &mut Vec<(String, Vec<u8>)>,
    ) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(text) = name.to_str() else {
                continue;
            };
            let kind = entry.file_type()?;
            if text.starts_with('.') || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                walk(&entry.path(), base, total, found)?;
            } else if kind.is_file() && text.ends_with(".rs") {
                let path = entry.path();
                let bytes = read_within(&path, total)?;
                let relative = path.strip_prefix(base).unwrap_or(&path);
                found.push((relative.to_string_lossy().into_owned(), bytes));
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    if fs::symlink_metadata(src).is_ok_and(|metadata| metadata.is_dir()) {
        walk(src, src, &mut 0, &mut found)?;
    }
    found.sort();
    let mut digest = Sha256::new();
    for (path, bytes) in found {
        digest.update(path.as_bytes());
        digest.update([0]);
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(&bytes);
    }
    Ok(digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// A file of the sources, read only when the sources stay within [`MOST_SOURCES`] with it: its size is looked at first,
/// and what is read is no more than that size and one byte — a file that grows meanwhile is not read to its end.
fn read_within(path: &Path, total: &mut u64) -> io::Result<Vec<u8>> {
    let too_big = || {
        io::Error::other(format!(
            "the sources are bigger than {} MiB",
            MOST_SOURCES / 1024 / 1024
        ))
    };
    let size = fs::metadata(path)?.len();
    if total.saturating_add(size) > MOST_SOURCES {
        return Err(too_big());
    }
    let mut bytes = Vec::new();
    io::Read::read_to_end(
        &mut io::Read::take(fs::File::open(path)?, size.saturating_add(1)),
        &mut bytes,
    )?;
    *total += bytes.len() as u64;
    if *total > MOST_SOURCES {
        return Err(too_big());
    }
    Ok(bytes)
}

/// [`build`] on a thread of its own, shown as an operation of `operations` named after `name` with a button that
/// stops it; dropping the future stops it too.
pub async fn build_in_background(
    request: BuildRequest,
    name: &str,
    operations: Option<&Operations>,
) -> Result<Built, ApiError> {
    let stop = Stop::new();
    let operation = operations.map(|operations| {
        let name = name.to_owned();
        let title = match request.mode {
            Mode::Build => CoreText::BuildingPort { name },
            Mode::Check => CoreText::CheckingPort { name },
        };
        let operation = operations.begin(OperationText::Core(title));
        let stopping = stop.clone();
        operation.set_stop(Some(std::sync::Arc::new(move || stopping.by_person())));
        operation
    });
    let _stopped_when_dropped = StopOnDrop(stop.clone());
    let running = stop.clone();
    let built = on_thread("build", move || build(&request, &running)).await?;
    if built.is_err()
        && let Some(operation) = operation
    {
        operation.fail();
    }
    built
}

struct StopOnDrop(Stop);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.by_person();
    }
}

/// The arguments of `cargo` after the program.
fn cargo_arguments(mode: Mode, copy: &Path, set: &BuildSet) -> Vec<String> {
    let flags = std::iter::once(format!("--remap-path-prefix={}=plugin", copy.display()))
        .chain(set.rustflags.iter().cloned());
    let flags: Vec<toml::Value> = flags.map(toml::Value::String).collect();
    let mut arguments: Vec<String> = [
        match mode {
            Mode::Build => "build",
            Mode::Check => "check",
        },
        "--offline",
        "--locked",
        "--release",
        "--target",
        TARGET,
        "--message-format=json",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    arguments.push(format!(
        "--config=build.rustflags={}",
        toml::Value::Array(flags)
    ));
    arguments.extend(
        set.cargo_config
            .iter()
            .map(|config| format!("--config={config}")),
    );
    arguments
}

/// The names a copy has at its top; anything else there is removed before a build.
const COPY_NAMES: [&str; 7] = [
    "src",
    "target",
    "Cargo.toml",
    "Cargo.lock",
    "home",
    "cargo-home",
    "tmp",
];

/// The file in `target` of a copy that names the version of the set its build is of.
const SET_OF_TARGET: &str = "webcyclone-set";

/// Makes the copy of a build: its directories, the sources of the plugin, the files of the set; removes the previous
/// module, and `target` when it is of another set. Returns the copy.
fn prepare(request: &BuildRequest) -> Result<PathBuf, ApiError> {
    plain_id(request)?;
    let copy = request.builds.join(&request.plugin);
    let disk = |path: &Path, error: io::Error| {
        let error = writes::failed_to_write(writes::Place::Data, path, error);
        infrastructure(request, &format!("{}: {error}", path.display()))
    };
    writes::create_dir_all(&copy, None).map_err(|error| disk(&copy, error))?;
    if let Ok(entries) = fs::read_dir(&copy) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let known = COPY_NAMES.iter().any(|known| name.as_os_str() == *known);
            if !known || matches!(name.to_str(), Some("src" | "home" | "cargo-home" | "tmp")) {
                remove(&entry.path());
            }
        }
    }
    // cargo takes a package of a source for what its version says, and the SDK of a new set has the same version: a
    // copy built with another set is built anew (docs/decisions/0126, question 1).
    let target = copy.join("target");
    let of_set = fs::read_to_string(target.join(SET_OF_TARGET)).ok();
    if of_set.as_deref() != Some(request.set.version.as_str()) {
        remove(&target);
    }
    for empty in ["home", "cargo-home", "tmp", "target"] {
        let directory = copy.join(empty);
        writes::create_dir_all(&directory, None).map_err(|error| disk(&directory, error))?;
    }
    let mut total = 0;
    copy_sources(&request.sources, &copy.join("src"), &mut total).map_err(|error| {
        infrastructure(request, &format!("the sources cannot be copied: {error}"))
    })?;
    let set = &request.set;
    for (file, text) in [
        (copy.join("Cargo.toml"), &set.cargo_toml),
        (copy.join("Cargo.lock"), &set.cargo_lock),
        (target.join(SET_OF_TARGET), &set.version),
    ] {
        write_file(&file, text.as_bytes()).map_err(|error| disk(&file, error))?;
    }
    // A module of an earlier build is never taken for this one.
    let release = copy.join("target").join(TARGET).join("release");
    for directory in [release.clone(), release.join("deps")] {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "wasm")
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    Ok(copy)
}

fn remove(path: &Path) {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => {
            let _ = fs::remove_dir_all(path);
        }
        Ok(_) => {
            let _ = fs::remove_file(path);
        }
        Err(_) => {}
    }
}

fn write_file(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut out = writes::create(file)?;
    io::Write::write_all(&mut out, bytes)
}

/// Copies the plain files `.rs` of `from` into `to`, and the directories that are neither links nor hidden; nothing
/// else.
fn copy_sources(from: &Path, to: &Path, total: &mut u64) -> io::Result<()> {
    writes::create_dir_all(to, None)?;
    let Ok(entries) = fs::read_dir(from) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(text) = name.to_str() else {
            continue;
        };
        // The kind of the entry itself: a link is a link, wherever it leads.
        let kind = entry.file_type()?;
        if text.starts_with('.') || kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copy_sources(&entry.path(), &to.join(&name), total)?;
        } else if kind.is_file() && text.ends_with(".rs") {
            let bytes = read_within(&entry.path(), total)?;
            write_file(&to.join(&name), &bytes)?;
        }
    }
    Ok(())
}

/// `rust/` and `rust/src/` of the plugin are directories of its own: nothing of a plugin is read through a link — the
/// rule of the host for `rust/` (docs/decisions/0125) —, or a link `rust/src -> <a directory of the person>` would make
/// the compiler read the sources of anybody, whose lines come back in its messages. A folder of a plugin comes from
/// others. `port.no-project` before anything is read; a missing `rust/src/` is said as sources without their root.
fn own_directories(request: &BuildRequest) -> Result<(), ApiError> {
    let sources = request.sources.as_path();
    let rust = sources.parent().unwrap_or(sources);
    for (directory, name) in [(rust, "rust"), (sources, "rust/src")] {
        let why = match fs::symlink_metadata(directory) {
            Ok(metadata) if metadata.file_type().is_symlink() => "is a symbolic link",
            Ok(metadata) if !metadata.is_dir() => "is not a directory",
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound && name == "rust/src" => continue,
            Err(_) => "is not there",
        };
        return Err(ErrorCode::PortNoProject.error(
            format!("the build of {}, {name}", request.plugin),
            format!("{name} of the plugin {why}: nothing of a plugin is read through a link"),
            format!("{name} a directory of the folder of the plugin itself"),
            "make rust/src a directory of the plugin with the files .rs of the port, not a link; then repeat",
        ));
    }
    Ok(())
}

/// The message for sources without their root, which `cargo` would say only as text and without a place.
fn no_root(sources: &Path) -> Option<Message> {
    let root = sources.join("lib.rs");
    let plain = fs::symlink_metadata(&root).is_ok_and(|metadata| metadata.is_file());
    (!plain).then(|| Message {
        level: Level::Error,
        code: None,
        message:
            "the sources have no root: rust/src/lib.rs is not there or is not a file of its own"
                .into(),
        place: Some(Place {
            path: "rust/src/lib.rs".into(),
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 1,
        }),
        label: None,
        hints: vec![Hint {
            level: Level::Help,
            message: "write the root of the crate into rust/src/lib.rs; links are not built".into(),
            place: None,
            replacement: None,
        }],
    })
}

/// The module among the files of the artifact of the plugin, with its SHA-256.
fn module(request: &BuildRequest, artifacts: &[String]) -> Result<Module, ApiError> {
    let path = artifacts
        .iter()
        .map(PathBuf::from)
        .find(|file| {
            file.extension()
                .is_some_and(|extension| extension == "wasm")
        })
        .ok_or_else(|| {
            infrastructure(
                request,
                "cargo made no module: the Cargo.toml of the set is not a cdylib",
            )
        })?;
    let bytes = fs::read(&path)
        .map_err(|error| infrastructure(request, &format!("{}: {error}", path.display())))?;
    let sha256 = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(Module {
        path,
        sha256,
        bytes: bytes.len() as u64,
    })
}

/// A plugin without its own `rust/`, as the host read its folder: it has no port to check or build.
pub fn no_port(plugin: &str, folder: &Path) -> ApiError {
    ErrorCode::PortNoProject.error(
        format!("plugin {plugin}"),
        format!(
            "{} has no directory rust/ of its own: the plugin has no port to Rust",
            folder.display()
        ),
        "rust/src/ with the files .rs of the port in the folder of the plugin",
        "begin the port first; write its sources into rust/src/ of the folder of the plugin",
    )
}

/// The closed set could not be laid out in the data directory: the disk, not the sources.
pub fn set_not_laid_out(plugin: &str, directory: &Path, error: &io::Error) -> ApiError {
    ErrorCode::PortBuildFailed.error(
        format!(
            "the build of {plugin}, the closed set in {}",
            directory.display()
        ),
        format!("the closed set of the build cannot be laid out: {error}"),
        "the closed set of WebCyclone in its data directory",
        "check the disk and repeat; if it fails again, it is a defect of WebCyclone, not of the sources",
    )
}

/// The application has no data directory, where a build copies the sources.
pub fn no_data_directory(plugin: &str) -> ApiError {
    ErrorCode::PortBuildFailed.error(
        format!("the build of {plugin}"),
        "the application has no directory for its data",
        "a data directory of WebCyclone",
        "start WebCyclone with a home directory",
    )
}

/// A build that could not run as it should: the disk, the set, the start of `cargo`. Not the sources of the plugin.
fn infrastructure(request: &BuildRequest, why: &str) -> ApiError {
    ErrorCode::PortBuildFailed.error(
        format!("the build of {}", request.plugin),
        why,
        "a copy of the sources built with the closed set of WebCyclone",
        "check the disk and repeat; if it fails again, it is a defect of WebCyclone, not of the sources",
    )
}

fn stopped_error(
    request: &BuildRequest,
    stopped: Stopped,
    took: Duration,
    processor: Duration,
) -> ApiError {
    let (why, fix) = match stopped {
        Stopped::Time(limit) => (
            format!(
                "the build used more than {} s of the processor and was stopped after {:.1} s",
                limit.as_secs(),
                took.as_secs_f64()
            ),
            "look for a constant whose evaluation does not end, such as a loop in a const",
        ),
        Stopped::Wall(limit) => (
            format!(
                "the build ran longer than {} s on the clock with {:.1} s of the processor and was stopped: the \
                 computer gave it too little of its processor",
                limit.as_secs(),
                processor.as_secs_f64()
            ),
            "nothing in the sources: repeat when the computer is less busy",
        ),
        Stopped::Memory(bytes) => (
            format!(
                "the build took {} MiB of memory, more than {} MiB, and was stopped after {:.1} s",
                bytes / 1024 / 1024,
                request.limits.memory / 1024 / 1024,
                took.as_secs_f64()
            ),
            "look for a recursion of macros or a type that grows without end",
        ),
        Stopped::Person => (
            "a person stopped the build".to_owned(),
            "repeat when the person allows it",
        ),
        Stopped::Quit => ("WebCyclone quit during the build".to_owned(), "repeat"),
    };
    ErrorCode::PortBuildStopped.error(
        format!("the build of {}", request.plugin),
        why,
        "a build that ends within its limits",
        fix,
    )
}
