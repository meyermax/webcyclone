//! The build of the sources in Rust of a plugin (AG-13, AG-6, SEC-1; docs/decisions/0124, 0127): `cargo` of the
//! toolchain WebCyclone installed, in a copy of the sources, offline, under the sandbox of the system and the watchdog.
//!
//! - **The copy.** `<data>/builds/<plugin>/`, one a plugin with its own `target` (a build reads only its own copy, not
//!   the module of another plugin). `src/` is the plugin's `rust/src/`: the plain files `.rs`, in directories that are
//!   not links and not hidden; links are not copied. `Cargo.toml` and `Cargo.lock` come from the templates of the
//!   closed set (`template/`; `@SET@` in the first is the real path of the set); an empty `HOME`, `CARGO_HOME` and
//!   `TMPDIR` of the copy; nothing else at its top. A missing `src/lib.rs` is said before `cargo` runs.
//! - **The command.** `env -i` with only those and `PATH` of the toolchain; `cargo build --offline --locked --release
//!   --target wasm32-wasip2 --message-format=json` — or `cargo check` —, the vendored crates of the set (`vendor/`)
//!   in place of crates.io and its objects (`native/`) for the linker, and `--remap-path-prefix` of the copy and the
//!   set: the bytes of the module do not depend on the directories.
//! - **The sandbox and the watchdog** — `sandbox.rs`, `watchdog.rs`: no sandbox, no build (`port.no-sandbox`); 60 s or
//!   1 GiB, `port.build-stopped`.
//! - **The result.** The module and its SHA-256, taken only when `cargo` ended with 0, the previous one removed before
//!   the build; or the messages of the compiler with their places in `rust/src/` (`messages.rs`).
//!
//! [`build`] blocks: for a thread of its own. [`build_in_background`] runs it on one and shows the operation (AR-4).

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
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

/// At most this much of the sources is copied.
const MOST_SOURCES: u64 = 32 * 1024 * 1024;

/// Build the module, or only check the sources (what an agent asks while it ports).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Build,
    Check,
}

/// What to build, where, with what.
#[derive(Clone, Debug)]
pub struct BuildRequest {
    /// The id of the plugin: the name of its copy.
    pub plugin: String,
    /// `rust/src/` of the folder of the plugin.
    pub sources: PathBuf,
    /// The closed set: `template/Cargo.toml`, `template/Cargo.lock`, and what they name; `vendor/` and `native/`
    /// when it has them.
    pub set: PathBuf,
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
        set: &Path,
        toolchain: &Path,
        builds: &Path,
        mode: Mode,
    ) -> Self {
        Self {
            plugin: plugin.to_owned(),
            sources: sources.to_owned(),
            set: set.to_owned(),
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
    /// How long `cargo` ran.
    pub took: Duration,
    /// The most resident memory of its process group at a look, in bytes, and the most processes in it.
    pub peak_memory: u64,
    pub most_processes: usize,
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
    check_sandbox(&request.sandbox, &request.builds)?;
    let program = sandbox::program(&request.sandbox)?;
    let copy = prepare(request)?;
    if let Some(missing) = no_root(&request.sources) {
        return Ok(Built {
            passed: false,
            messages: vec![missing],
            module: None,
            took: Duration::ZERO,
            peak_memory: 0,
            most_processes: 0,
        });
    }
    let real = |path: &Path| {
        path.canonicalize()
            .map_err(|error| infrastructure(request, &format!("{}: {error}", path.display())))
    };
    let (toolchain, set, copy) = (real(&request.toolchain)?, real(&request.set)?, real(&copy)?);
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
    command.args(cargo_arguments(request.mode, &copy, &set));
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
        return Err(stopped_error(request, stopped, watched.took));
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
        peak_memory: watched.peak_memory,
        most_processes: watched.most_processes,
    })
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
        let operation = operations.begin(OperationText::Core(CoreText::BuildingPort {
            name: name.to_owned(),
        }));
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
fn cargo_arguments(mode: Mode, copy: &Path, set: &Path) -> Vec<String> {
    let mut flags = vec![
        format!("--remap-path-prefix={}=plugin", copy.display()),
        format!("--remap-path-prefix={}=set", set.display()),
    ];
    let native = set.join("native");
    if native.is_dir() {
        flags.extend(["-L".to_owned(), format!("native={}", native.display())]);
    }
    let flags: Vec<toml::Value> = flags.into_iter().map(toml::Value::String).collect();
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
    let vendor = set.join("vendor");
    if vendor.is_dir() {
        let vendor = toml::Value::String(vendor.display().to_string());
        arguments.push("--config=source.crates-io.replace-with=\"vendored\"".into());
        arguments.push(format!("--config=source.vendored.directory={vendor}"));
    }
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

/// Makes the copy of a build: its directories, the sources of the plugin, the files of the templates; removes the
/// previous module. Returns the copy.
fn prepare(request: &BuildRequest) -> Result<PathBuf, ApiError> {
    let plugin = &request.plugin;
    let plain = !plugin.is_empty()
        && !plugin.starts_with('.')
        && plugin
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character));
    if !plain {
        return Err(infrastructure(
            request,
            "the id of the plugin is not a name of a directory",
        ));
    }
    let copy = request.builds.join(plugin);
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
    for empty in ["home", "cargo-home", "tmp", "target"] {
        let directory = copy.join(empty);
        writes::create_dir_all(&directory, None).map_err(|error| disk(&directory, error))?;
    }
    let mut total = 0;
    copy_sources(&request.sources, &copy.join("src"), &mut total).map_err(|error| {
        infrastructure(request, &format!("the sources cannot be copied: {error}"))
    })?;
    let set = request
        .set
        .canonicalize()
        .map_err(|error| infrastructure(request, &format!("the set: {error}")))?;
    let template = |name: &str| {
        fs::read_to_string(set.join("template").join(name)).map_err(|error| {
            infrastructure(request, &format!("the template {name} of the set: {error}"))
        })
    };
    let manifest = template("Cargo.toml")?.replace("@SET@", &set.display().to_string());
    let lock = template("Cargo.lock")?;
    for (name, text) in [("Cargo.toml", manifest), ("Cargo.lock", lock)] {
        let file = copy.join(name);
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
            let bytes = fs::read(entry.path())?;
            *total += bytes.len() as u64;
            if *total > MOST_SOURCES {
                return Err(io::Error::other(format!(
                    "the sources are bigger than {} MiB",
                    MOST_SOURCES / 1024 / 1024
                )));
            }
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
                "cargo made no module: the template of the set is not a cdylib",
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

/// A build that could not run as it should: the disk, the set, the start of `cargo`. Not the sources of the plugin.
fn infrastructure(request: &BuildRequest, why: &str) -> ApiError {
    ErrorCode::PortBuildFailed.error(
        format!("the build of {}", request.plugin),
        why,
        "a copy of the sources built with the closed set of WebCyclone",
        "check the disk and repeat; if it fails again, it is a defect of WebCyclone, not of the sources",
    )
}

fn stopped_error(request: &BuildRequest, stopped: Stopped, took: Duration) -> ApiError {
    let (why, fix) = match stopped {
        Stopped::Time(limit) => (
            format!(
                "the build ran longer than {} s and was stopped after {:.1} s",
                limit.as_secs(),
                took.as_secs_f64()
            ),
            "look for a constant whose evaluation does not end, such as a loop in a const",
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
