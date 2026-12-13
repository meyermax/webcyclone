//! The closed set of the versions of plugins in Rust (AG-13, docs/decisions/0124, 0126): what cargo builds a port
//! with, offline, under the sandbox of the system. The application carries it as one archive, `set.tar.gz`, and lays
//! it out in its data before a build:
//!
//! - `vendor/` — the directory source of cargo in place of crates.io (`source.crates-io.replace-with`):
//!   - `webcyclone-plugin-sdk/` — the SDK of a plugin in Rust (`crates/plugin_sdk`): the bindings of the world as a
//!     file, its handlers. A package of the source and not a path: the id of a package of a path is its directory, and
//!     the bytes of a module built with it would depend on where the set is laid out — on the home of the person;
//!   - `wit-bindgen/` — the runtime of the bindings, wit-bindgen 0.63.0 of crates.io without its build script;
//! - `native/` — the ready object of wit-bindgen that its build script gave rustc, linked by `#[link]` from its source;
//! - `copy/Cargo.toml`, `copy/Cargo.lock` — what the copy of the plugin is built with: the plugin has only its
//!   `src/*.rs`, the package and its settings are the application's.
//!
//! Nothing of it is compiled for the machine: no procedural macro, no build script, so cargo needs no linker of the
//! machine and no standard library of it (the addendum to docs/decisions/0124). The archive is written by
//! `scripts/update-plugin-api.sh` from the files of the repository; a test compares them.

use std::{
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

/// The archive, written by `scripts/update-plugin-api.sh`.
pub const ARCHIVE: &[u8] = include_bytes!("../../set.tar.gz");

/// The name of the package of the copy: the module of a build is `target/wasm32-wasip2/release/plugin.wasm`, whatever
/// the plugin.
pub const PACKAGE: &str = "plugin";

/// Where cargo writes the module, relative to the copy.
pub const MODULE: &str = "target/wasm32-wasip2/release/plugin.wasm";

/// Where the SDK is in the set.
pub const SDK: &str = "vendor/webcyclone-plugin-sdk";

/// The directory in the data of the application where the set is laid out: `<data>/rust-sets/rust-set-<sha>/`.
pub const SETS: &str = "rust-sets";

/// The prefix of the directory of a laid out set: the start of the SHA-256 of its archive follows.
const PREFIX: &str = "rust-set-";

/// SHA-256 of the archive, in hex: a laid out set is named by it, so a new application lays out its own.
pub fn sha256() -> &'static str {
    static SHA: OnceLock<String> = OnceLock::new();
    SHA.get_or_init(|| crate::sha256_hex(ARCHIVE))
}

/// The files of the archive, `vendor/webcyclone-plugin-sdk/src/lib.rs` and its bytes, in the order of their paths.
pub fn files() -> &'static [(String, Vec<u8>)] {
    static FILES: OnceLock<Vec<(String, Vec<u8>)>> = OnceLock::new();
    FILES.get_or_init(|| unpack(ARCHIVE).expect("the archive of the set is the one the tests read"))
}

/// The files of an archive of a set.
pub fn unpack(archive: &[u8]) -> io::Result<Vec<(String, Vec<u8>)>> {
    let mut files = Vec::new();
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries()? {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() {
            return Err(io::Error::other("the set has only files"));
        }
        let path = entry.path()?.to_string_lossy().replace('\\', "/");
        if !is_relative(&path) {
            return Err(io::Error::other(format!("a path outside the set: {path}")));
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        files.push((path, bytes));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(files)
}

/// An archive of files, the same bytes for the same files: in the order of their paths, without times, owners or
/// directories.
pub fn pack(files: &[(String, Vec<u8>)]) -> io::Result<Vec<u8>> {
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|left, right| left.0.cmp(&right.0));
    let gzip = flate2::GzBuilder::new().write(Vec::new(), flate2::Compression::best());
    let mut tar = tar::Builder::new(gzip);
    tar.mode(tar::HeaderMode::Deterministic);
    for (path, bytes) in sorted {
        let mut header = tar::Header::new_ustar();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(0);
        header.set_uid(0);
        header.set_gid(0);
        header.set_entry_type(tar::EntryType::Regular);
        tar.append_data(&mut header, path, bytes.as_slice())?;
    }
    tar.into_inner()?.finish()
}

fn is_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// A set laid out in a directory.
#[derive(Clone, Debug)]
pub struct Set {
    dir: PathBuf,
}

impl Set {
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The SDK, the one dependency of the copy.
    pub fn sdk(&self) -> PathBuf {
        self.dir.join(SDK)
    }

    /// The directory source of cargo in place of crates.io.
    pub fn vendor(&self) -> PathBuf {
        self.dir.join("vendor")
    }

    /// Where rustc finds the ready object of wit-bindgen: `-L native=`.
    pub fn native(&self) -> PathBuf {
        self.dir.join("native")
    }

    /// The `Cargo.toml` of the copy of a plugin: the package [`PACKAGE`] of `src/lib.rs`, a `cdylib` without a build
    /// script and without other targets, `unsafe` forbidden, the SDK of the set its only dependency, the profile of
    /// the release; a workspace of its own. The same for every plugin and every directory.
    pub fn cargo_toml(&self) -> io::Result<String> {
        fs::read_to_string(self.dir.join("copy/Cargo.toml"))
    }

    /// The `Cargo.lock` of the copy: the package, the SDK, wit-bindgen; `--locked` refuses any other.
    pub fn cargo_lock(&self) -> io::Result<String> {
        fs::read_to_string(self.dir.join("copy/Cargo.lock"))
    }

    /// The settings of cargo for a build with the set, each for `--config`: crates.io is the set, offline. A copy built
    /// with another set — of another version of the application — is built anew: cargo takes a package of a source
    /// for what its version says, and the SDK of a new set has the same version.
    pub fn cargo_config(&self) -> Vec<String> {
        vec![
            "source.crates-io.replace-with=\"set\"".to_owned(),
            format!("source.set.directory=\"{}\"", toml_text(&self.vendor())),
        ]
    }

    /// The flags of rustc a build with the set needs: where the object of wit-bindgen is, and the set by a name that
    /// does not depend on its directory, so that the bytes of a module do not either.
    pub fn rustflags(&self) -> Vec<String> {
        vec![
            "-L".to_owned(),
            format!("native={}", self.native().display()),
            format!("--remap-path-prefix={}=set", self.dir.display()),
        ]
    }

    /// What the builder of the core builds a copy with (docs/decisions/0129): the files of the copy, the settings and
    /// the flags, and the version of the set. Reads the two files of the copy.
    pub fn build_set(&self) -> io::Result<webcyclone_core::rust_build::BuildSet> {
        Ok(webcyclone_core::rust_build::BuildSet {
            dir: self.dir.clone(),
            cargo_toml: self.cargo_toml()?,
            cargo_lock: self.cargo_lock()?,
            cargo_config: self.cargo_config(),
            rustflags: self.rustflags(),
            version: sha256().to_owned(),
        })
    }
}

/// The checksum of the SDK as a package of the source: what `copy/Cargo.lock` says of it and its `.cargo-checksum.json`.
/// SHA-256 of its files — paths and bytes —, so that another SDK is another package for cargo.
pub fn sdk_checksum(files: &[(String, Vec<u8>)]) -> String {
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|left, right| left.0.cmp(&right.0));
    let mut all = Vec::new();
    for (path, bytes) in sorted {
        all.extend_from_slice(path.as_bytes());
        all.push(0);
        all.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        all.extend_from_slice(bytes);
    }
    crate::sha256_hex(&all)
}

/// A path inside a string of TOML in double quotes.
fn toml_text(path: &Path) -> String {
    path.display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

/// Lays the set out in `parent` (a directory of the data of the application) and returns it: in
/// `rust-set-<the start of its SHA-256>`, written anew when anything there is not the file of the archive — one missing,
/// changed, added, or a link —, through a temporary directory and one rename, so nobody sees half a set. Sets of other
/// archives there, from an earlier version of the application, are removed.
pub fn lay_out(parent: &Path) -> io::Result<Set> {
    let dir = parent.join(format!("{PREFIX}{}", &sha256()[..16]));
    if !is_intact(&dir)? {
        fs::create_dir_all(parent)?;
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let temporary = parent.join(format!(
            ".{PREFIX}{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let written = write(&temporary).and_then(|()| {
            if dir.exists() {
                fs::remove_dir_all(&dir)?;
            }
            fs::rename(&temporary, &dir)
        });
        if written.is_err() {
            let _ = fs::remove_dir_all(&temporary);
        }
        // Another build laid it out meanwhile: that one is good if it is whole.
        if let Err(error) = written
            && !is_intact(&dir)?
        {
            return Err(error);
        }
    }
    for entry in fs::read_dir(parent)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(PREFIX) && entry.path() != dir {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(Set { dir })
}

fn write(dir: &Path) -> io::Result<()> {
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    for (path, bytes) in files() {
        let file = dir.join(path);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&file, bytes)?;
    }
    Ok(())
}

/// Whether `dir` has the files of the archive and nothing else, byte for byte, without links.
pub fn is_intact(dir: &Path) -> io::Result<bool> {
    if !dir.is_dir() {
        return Ok(false);
    }
    let mut found = Vec::new();
    if !walk(dir, "", &mut found)? {
        return Ok(false);
    }
    found.sort();
    let files = files();
    if found.len() != files.len() {
        return Ok(false);
    }
    for (path, (expected, bytes)) in found.iter().zip(files) {
        if path != expected || fs::read(dir.join(path))? != *bytes {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The files under `dir`; `false` when there is something else than files and directories.
fn walk(dir: &Path, relative: &str, found: &mut Vec<String>) -> io::Result<bool> {
    for entry in fs::read_dir(dir.join(relative))? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = match relative.is_empty() {
            true => name,
            false => format!("{relative}/{name}"),
        };
        if kind.is_dir() {
            if !walk(dir, &path, found)? {
                return Ok(false);
            }
        } else if kind.is_file() {
            found.push(path);
        } else {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
