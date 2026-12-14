//! The sandbox of the system that every build of a port runs in (SEC-1, docs/decisions/0124, 0127): `sandbox-exec`
//! of macOS with the profile below. The build reads only the toolchain, the closed set and its own copy, writes only
//! its `target`, runs only the programs of the toolchain, and has no network. Without it there is no build: a
//! source can make the compiler read any file of the person and put it into the module or into a message.
//!
//! `sandbox-exec` is a program of the system at its known place, never one of the `PATH` (SEC-2). The system calls it
//! deprecated; whether it works — is there, takes the profile, refuses what it should — a control run says before
//! each build (`check`).

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::{api::errors::ApiError, error::ErrorCode, system_programs::find_system_program};

/// The profile, given to `sandbox-exec -p` with its parameters (`-D`): what the build may do. `build-cargo.sb` of the
/// probe (docs/plans/stage-6/probe-toolchain) without what only a build script, a procedural macro or the linker of
/// the machine needs — running programs of `target` and the developer directory —: the base set has none of them
/// (addendum to docs/decisions/0124). The paths are real ones: the sandbox compares them after the links.
pub(super) const PROFILE: &str = r#"(version 1)
(deny default)
;; What every process of the system needs: dyld, libSystem, /dev/null; no directory of a user is in it.
(import "system.sb")
;; What system.sb lets every process read and a build needs none of: who the accounts of the computer are
;; (DarwinDirectory, passwd, master.passwd), the names of network services, the settings of logging, the eligibility of
;; the device. The later rule wins: these are refused although system.sb allows them.
(deny file-read* file-test-existence
    (subpath "/private/var/db/DarwinDirectory")
    (literal "/private/etc/passwd")
    (literal "/private/etc/master.passwd")
    (literal "/private/etc/protocols")
    (literal "/private/etc/services")
    (literal "/private/var/db/eligibilityd/eligibility.plist")
    (subpath "/Library/Preferences/Logging"))
;; A descriptor the process of the application holds without close-on-exec reaches cargo and the compiler: by its
;; path in /dev/fd a source would read a file the rules below refuse by its own path. A build opens nothing there.
(deny file-read* file-test-existence (subpath "/dev/fd"))
;; The time zone of the person — /etc/localtime leads into /private/var/db/timezone —: the TypeScript of a plugin has
;; none, and a constant would put it into a message of the compiler. Nothing of a build reads the local time.
(deny file-read* file-test-existence
    (literal "/private/etc/localtime")
    (subpath "/private/var/db/timezone"))
(allow process-fork)
(allow signal (target same-sandbox))
(allow sysctl-read)
;; The toolchain: cargo starts rustc, rustc starts rust-lld and wasm-component-ld.
(allow process-exec (subpath (param "TOOLCHAIN")))
(allow file-map-executable (subpath (param "TOOLCHAIN")))
(allow file-read* file-test-existence
    (subpath (param "TOOLCHAIN"))
    (subpath (param "SET"))
    (subpath (param "BUILD")))
;; Only the names that lead to these directories: rustc, cargo and dyld look at the parents.
(allow file-read-metadata file-test-existence
    (path-ancestors (param "TOOLCHAIN"))
    (path-ancestors (param "SET"))
    (path-ancestors (param "BUILD")))
;; cargo is linked with libcurl of the system, whose LibreSSL reads its configuration when it starts and stops cargo
;; without it; it never uses the network here.
(allow file-read* (literal "/private/etc/ssl/openssl.cnf"))
;; The build writes its target, nothing else.
(allow file-write* (subpath (param "TARGET")))
(deny network*)
"#;

/// The directories a build may read, the one it writes, and the programs it may run.
pub(super) struct Allowed<'a> {
    pub(super) toolchain: &'a Path,
    pub(super) set: &'a Path,
    pub(super) build: &'a Path,
    pub(super) target: &'a Path,
}

/// The program at its known place. Not macOS, or not there: `port.no-sandbox`.
pub(super) fn program(known: &Path) -> Result<PathBuf, ApiError> {
    if !cfg!(target_os = "macos") {
        return Err(no_sandbox(
            "a build of a port runs only on macOS: the sandbox of this system is not supported yet",
        ));
    }
    // Only the known place: no `PATH`, no directory of a project.
    find_system_program("sandbox-exec", &[known.to_owned()], None, None).map_err(|_| {
        no_sandbox(&format!(
            "the system has no {}, its sandbox",
            known.display()
        ))
    })
}

/// `sandbox-exec -p <profile> -D …` before the command of a build.
pub(super) fn command(program: &Path, allowed: &Allowed) -> Command {
    let mut command = Command::new(program);
    command.arg("-p").arg(PROFILE);
    for (name, path) in [
        ("TOOLCHAIN", allowed.toolchain),
        ("SET", allowed.set),
        ("BUILD", allowed.build),
        ("TARGET", allowed.target),
    ] {
        let mut parameter = OsString::from(format!("{name}="));
        parameter.push(path.as_os_str());
        command.arg("-D").arg(parameter);
    }
    command
}

/// The control run: in `scratch`, a file the profile allows is read under it and one it does not allow is refused. A
/// sandbox that is not there, does not take the profile or lets the second file be read: `port.no-sandbox`, and no
/// build runs. Two short processes; the scratch directory is removed.
pub(super) fn check(program: &Path, scratch: &Path) -> Result<(), ApiError> {
    let checked = check_in(program, scratch);
    let _ = fs::remove_dir_all(scratch);
    checked
}

fn check_in(program: &Path, scratch: &Path) -> Result<(), ApiError> {
    let disk = |error: io::Error| no_sandbox(&format!("its control run has no directory: {error}"));
    let inside = scratch.join("inside");
    let target = inside.join("target");
    crate::writes::create_dir_all(&target, None).map_err(disk)?;
    let scratch = scratch.canonicalize().map_err(disk)?;
    let (inside, target) = (
        scratch.join("inside"),
        scratch.join("inside").join("target"),
    );
    let allowed_file = inside.join("allowed");
    let refused_file = scratch.join("refused");
    for file in [&allowed_file, &refused_file] {
        let mut out = crate::writes::create(file).map_err(disk)?;
        io::Write::write_all(&mut out, MARKER.as_bytes()).map_err(disk)?;
    }
    // `/bin/cat` stands for the toolchain: the profile lets the programs of that directory run.
    let bin = Path::new("/bin");
    let allowed = Allowed {
        toolchain: bin,
        set: &inside,
        build: &inside,
        target: &target,
    };
    let run = |file: &Path| {
        command(program, &allowed)
            .arg(bin.join("cat"))
            .arg(file)
            .env_clear()
            .current_dir(&inside)
            .stdin(Stdio::null())
            .output()
    };
    let read = run(&allowed_file)
        .map_err(|error| no_sandbox(&format!("{} does not start: {error}", program.display())))?;
    if !read.status.success() || read.stdout != MARKER.as_bytes() {
        let told = String::from_utf8_lossy(&read.stderr);
        return Err(no_sandbox(&format!(
            "the sandbox of the system does not take the profile of the builds: {}",
            told.trim()
        )));
    }
    let refused = run(&refused_file)
        .map_err(|error| no_sandbox(&format!("{} does not start: {error}", program.display())))?;
    if refused.status.success() || refused.stdout == MARKER.as_bytes() {
        return Err(no_sandbox(
            "the sandbox of the system let a build read a file outside of what it may read",
        ));
    }
    // The same file as a descriptor the build inherits — its input here —, by its path in /dev/fd: refused too.
    let inherited = fs::File::open(&refused_file).map_err(disk)?;
    let through = command(program, &allowed)
        .arg(bin.join("cat"))
        .arg("/dev/fd/0")
        .env_clear()
        .current_dir(&inside)
        .stdin(Stdio::from(inherited))
        .output()
        .map_err(|error| no_sandbox(&format!("{} does not start: {error}", program.display())))?;
    if through.status.success() || through.stdout == MARKER.as_bytes() {
        return Err(no_sandbox(
            "the sandbox of the system let a build read a descriptor it inherits by its path in /dev/fd",
        ));
    }
    Ok(())
}

const MARKER: &str = "webcyclone sandbox check";

fn no_sandbox(why: &str) -> ApiError {
    ErrorCode::PortNoSandbox.error(
        "the sandbox of the system",
        why,
        "the sandbox of macOS, which every build of a port runs in",
        "nothing in the plugin: a port cannot be built on this computer, and its TypeScript runs",
    )
}
