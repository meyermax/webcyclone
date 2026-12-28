//! The port of a third-party plugin to Rust (stage 6, AG-12…AG-17, docs/decisions/0125): where its state comes from.
//!
//! The state is the one of the contract, `plugins.port-state`, from the host to the window Plugins and the control
//! API without a second definition. Each case has one source, and the host gives only the ones whose source exists:
//!
//! | Case | Source | Since |
//! | --- | --- | --- |
//! | `none` | no directory `rust/` in the folder of the plugin | step 2 |
//! | `project` | the directory `rust/` | step 2 |
//! | `active` | the record of the gate in the data of the application matches the folder and this build | step 6 |
//! | `stale` | the record is there and does not match: why, as an error | step 6 |
//! | `fell-back` | the memory of the fall back in the data of the application, until the next port turned on | step 7 |
//! | `suggested` | not the host: the service `plugins` of the application, from the busiest window of the code of the plugin (`Account::busiest_code_time`) and the setting `plugins.port-threshold` | step 8 |
//!
//! The gate trusts only its own record: the mark and the module in the folder of the plugin are for the person and for
//! another computer, where the module is replayed again before it runs (docs/decisions/0125, section 8).
//!
//! Until those steps the host never says `active`, `stale` or `fell-back`: no version in Rust runs anywhere yet. It
//! never says `suggested`: the threshold is a setting of the person, which the host does not read; it tells the ones
//! who hear of the statuses when a plugin reaches it (`ProjectPlugins::tell_when_code_reaches`).

use std::path::Path;

use webcyclone_core::{
    ErrorCode,
    api::{errors::ApiError, plugins::PortState},
};

/// The directory of the folder of a plugin with its sources in Rust: `rust/src/*.rs` (docs/decisions/0124).
pub const RUST: &str = "rust";

/// What the folder of a plugin says of its port now: `rust/` is a directory — not a link to one, as nothing of a
/// plugin is read through a link — or it is not.
pub(crate) fn of_folder(folder: &Path) -> PortState {
    let is_project = std::fs::symlink_metadata(folder.join(RUST)).is_ok_and(|found| found.is_dir());
    match is_project {
        true => PortState::Project,
        false => PortState::None,
    }
}

/// The module a gate turned on, in the folder of the plugin: for the person and for another computer. The host runs it
/// only when its bytes are the ones the record of this computer checked.
pub const MODULE: &str = "rust/plugin.wasm";

/// The mark next to it: what was checked, as the record says it (docs/decisions/0131).
pub const MARK: &str = "rust/rust.toml";

/// The directory of the records of the gate in the data of the application: `<data>/port-gates/<id>.toml`.
pub const RECORDS: &str = "port-gates";

/// What the gate checked when it turned the version in Rust of a plugin on (AG-14, docs/decisions/0125, section 8;
/// 0131): the record in the data of the application, which no plugin and no file of the configuration reaches. While
/// all of it is what the plugin is, its module runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The fingerprint of the snapshot of the TypeScript it was compared with (`frozen/`).
    pub snapshot: String,
    /// The fingerprint of `rust/src/` it was built from ([`sources_fingerprint`]).
    pub sources: String,
    /// The SHA-256 of the module, in hex.
    pub module: String,
    /// The version of the contract of plugins it was built for.
    pub contract: String,
    /// The version of the compiler of Rust that built it.
    pub compiler: String,
    /// The version of the closed set it was built with.
    pub set: String,
    /// The recordings it replayed, by name.
    pub recordings: Vec<String>,
}

impl Checked {
    /// The file of the record of the plugin `id` in the data directory `data`.
    pub fn file(data: &Path, id: &str) -> std::path::PathBuf {
        data.join(RECORDS).join(format!("{id}.toml"))
    }

    /// The record of the plugin, if there is one that reads.
    pub fn read(data: &Path, id: &str) -> Option<Self> {
        Self::parse(&std::fs::read_to_string(Self::file(data, id)).ok()?)
    }

    /// Its text: the record, and the mark in the folder of the plugin.
    pub fn text(&self, id: &str) -> String {
        let mut table = toml::Table::new();
        let text = |value: &str| toml::Value::String(value.to_owned());
        table.insert("plugin".into(), text(id));
        table.insert("snapshot".into(), text(&self.snapshot));
        table.insert("sources".into(), text(&self.sources));
        table.insert("module".into(), text(&self.module));
        table.insert("contract".into(), text(&self.contract));
        table.insert("compiler".into(), text(&self.compiler));
        table.insert("set".into(), text(&self.set));
        let recordings = self.recordings.iter().map(|name| text(name)).collect();
        table.insert("recordings".into(), toml::Value::Array(recordings));
        format!(
            "# What the gate checked when it turned the version in Rust of {id} on (docs/decisions/0131).\n{}",
            toml::to_string(&table).unwrap_or_default()
        )
    }

    pub fn parse(text: &str) -> Option<Self> {
        let table: toml::Table = text.parse().ok()?;
        let text = |key: &str| table.get(key)?.as_str().map(str::to_owned);
        let recordings = table.get("recordings")?.as_array()?;
        Some(Self {
            snapshot: text("snapshot")?,
            sources: text("sources")?,
            module: text("module")?,
            contract: text("contract")?,
            compiler: text("compiler")?,
            set: text("set")?,
            recordings: recordings
                .iter()
                .map(|name| name.as_str().map(str::to_owned))
                .collect::<Option<_>>()?,
        })
    }
}

/// The fingerprint of the sources of the port in `rust/src/` of `folder`: the rule of the builder
/// ([`webcyclone_core::rust_build::sources_fingerprint`]), whose copy the record of the gate names.
pub fn sources_fingerprint(folder: &Path) -> std::io::Result<String> {
    webcyclone_core::rust_build::sources_fingerprint(&folder.join(RUST).join("src"))
}

/// What the folder of a global plugin, its snapshot (`None`: not frozen) and the record of the gate in the data of the
/// application say of its port, and the module that runs it when it is `active`.
pub(crate) struct Judged {
    pub(crate) state: PortState,
    pub(crate) module: Option<crate::Module>,
}

/// The state of the port of a global plugin and its module, by the record of the gate (docs/decisions/0131): `none`
/// without `rust/`; `project` without a record; `active` while the record matches the snapshot, the sources, the
/// module in the folder and the contract of this build — the module is the bytes of the folder with the SHA-256 of the
/// record —; else `stale` with what differs. Reads the disk: not on the thread that draws.
pub(crate) fn judge(
    folder: &Path,
    data: Option<&Path>,
    id: &str,
    snapshot: Option<&str>,
) -> Judged {
    let not_active = |state| Judged {
        state,
        module: None,
    };
    if of_folder(folder) == PortState::None {
        return not_active(PortState::None);
    }
    let Some(checked) = data.and_then(|data| Checked::read(data, id)) else {
        return not_active(PortState::Project);
    };
    // Neither the module nor the mark in the folder: the change that wrote them was rolled back, or never made — the
    // port is turned off, not broken.
    let there = |path: &str| std::fs::symlink_metadata(folder.join(path)).is_ok();
    if !there(MODULE) && !there(MARK) {
        return not_active(PortState::Project);
    }
    let stale = |code: ErrorCode, why: String, fix: &str| {
        not_active(PortState::Stale(code.error(
            format!("plugin {id}, its version in Rust"),
            why,
            "the version in Rust the gate checked: the same snapshot, sources, module and contract",
            fix,
        )))
    };
    let again = "turn the version in Rust on again: its sources stay";
    let Some(snapshot) = snapshot else {
        return stale(
            ErrorCode::PortStale,
            "the plugin is not frozen: its TypeScript draft runs".into(),
            "freeze the plugin; the same snapshot turns its version in Rust on again, another one needs it turned on again",
        );
    };
    if snapshot != checked.snapshot {
        return stale(
            ErrorCode::PortStale,
            "the snapshot of its TypeScript changed since its version in Rust was checked".into(),
            again,
        );
    }
    if checked.contract != webcyclone_core::api::VERSION {
        return stale(
            ErrorCode::PortOtherContract,
            format!(
                "its module is built for the contract {}, the application has {}",
                checked.contract,
                webcyclone_core::api::VERSION
            ),
            again,
        );
    }
    match sources_fingerprint(folder) {
        Ok(sources) if sources == checked.sources => {}
        _ => {
            return stale(
                ErrorCode::PortStale,
                "its sources in rust/src changed since its version in Rust was checked".into(),
                again,
            );
        }
    }
    let bytes = match std::fs::symlink_metadata(folder.join(MODULE)) {
        Ok(metadata) if metadata.is_file() => std::fs::read(folder.join(MODULE)).ok(),
        _ => None,
    };
    let Some(bytes) = bytes else {
        return stale(
            ErrorCode::PluginModuleRefused,
            format!("its module {MODULE} is not in its folder"),
            again,
        );
    };
    let module = crate::Module::new(&checked.module, bytes);
    if crate::sha256_hex(module.bytes()) != checked.module {
        return stale(
            ErrorCode::PluginModuleRefused,
            format!("its module {MODULE} is not the one the gate checked: its bytes changed"),
            again,
        );
    }
    // The module failed in its work here before: its TypeScript runs until it is turned on anew.
    if let Some(fell_back) = data.and_then(|data| FellBack::read(data, id))
        && fell_back.module == checked.module
    {
        return not_active(PortState::FellBack(fell_back.reason));
    }
    Judged {
        state: PortState::Active,
        module: Some(module),
    }
}

/// What `judge` says, but for a module that failed a moment ago: its memory may not be on the disk yet. Asked before the disk
/// is read, so that the memory is in one of the two places all along.
pub(crate) fn unless_it_falls(
    falling: impl FnOnce() -> Option<FellBack>,
    judge: impl FnOnce() -> Judged,
) -> Judged {
    let falling = falling();
    let judged = judge();
    let sha = judged.module.as_ref().map(crate::Module::sha256);
    match falling.filter(|fell_back| sha == Some(&*fell_back.module)) {
        Some(fell_back) => Judged {
            state: PortState::FellBack(fell_back.reason),
            module: None,
        },
        None => judged,
    }
}

/// A draft: its version in Rust is compared with its snapshot, and runs in place of it.
pub fn not_frozen(id: &str) -> ApiError {
    ErrorCode::PluginNotFrozen.error(
        format!("plugin {id}"),
        "the plugin is not frozen: its version in Rust is compared with its snapshot",
        "a frozen plugin",
        "freeze the plugin first",
    )
}

/// The handlers its contributions need that no recording calls: the version in Rust is not turned on unchecked.
pub fn uncovered_handlers(id: &str, uncovered: &[String]) -> ApiError {
    ErrorCode::PortUncoveredHandlers.error(
        format!("plugin {id}, recordings/"),
        format!(
            "no recording calls {} of the handlers its contributions need: {}",
            uncovered.len(),
            uncovered.join(", ")
        ),
        "every handler its contributions need called by at least one recording",
        "record the scenarios that call them on its TypeScript (recording.start), then turn it on again",
    )
}

/// The compiler did not build the module: its messages are in the answer.
pub fn build_failed(id: &str, errors: usize) -> ApiError {
    ErrorCode::PortBuildFailed.error(
        format!("plugin {id}, rust/src"),
        format!("the compiler did not build the module: {errors} errors"),
        "sources that build",
        "fix the errors at their places in rust/src, then turn it on again",
    )
}

/// Recordings replayed against the module differ: the differences are in the answer, each with its place.
pub fn replay_differs(id: &str, differing: &[String], total: usize) -> ApiError {
    let first = differing.first().map(String::as_str).unwrap_or_default();
    ErrorCode::PortReplayDiffers.error(
        format!("plugin {id}, recordings/{first}.json"),
        format!(
            "the version in Rust differs from {} recordings of {total}: {}",
            differing.len(),
            differing.join(", ")
        ),
        "a version in Rust that does what the recordings have",
        "make the sources in Rust do what the TypeScript did at each difference, then turn it on again",
    )
}

/// Recordings its frozen TypeScript does not pass: made on other code than the snapshot, they check nothing
/// (review A of stage 6, finding 2). The replays against the TypeScript are in the answer.
pub fn recordings_of_other_code(id: &str, differing: &[String]) -> ApiError {
    let first = differing.first().map(String::as_str).unwrap_or_default();
    ErrorCode::PortRecordingOfOtherCode.error(
        format!("plugin {id}, recordings/{first}.json"),
        format!(
            "its frozen TypeScript does not replay {} recordings as they were recorded: {} — they were made on other \
             code than its snapshot, and no version in Rust is checked against them",
            differing.len(),
            differing.join(", ")
        ),
        "recordings its frozen TypeScript, the specification of the port, replays without a difference",
        "see where with plugins.test; delete a recording of behaviour the plugin no longer has and record the \
         scenario again on this snapshot, then turn it on again",
    )
}

impl Checked {
    /// Writes the record of the plugin `id` into the data directory `data`, whole: a new file renamed over the one
    /// before. Through the calls of `core::writes` (REL-1): a refusal of the system is said as one, and tried again by
    /// [`webcyclone_core::writes::write`].
    pub fn write(&self, data: &Path, id: &str) -> std::io::Result<()> {
        use std::io::Write as _;
        use webcyclone_core::writes::{self, Place};
        let file = Self::file(data, id);
        let failed = |error| writes::failed_to_write(Place::Data, &file, error);
        let dir = data.join(RECORDS);
        writes::create_dir_all(&dir, None).map_err(failed)?;
        let temporary = dir.join(format!(".{id}.toml.new"));
        let mut out = writes::create(&temporary).map_err(failed)?;
        out.write_all(self.text(id).as_bytes()).map_err(failed)?;
        out.sync_all().map_err(failed)?;
        writes::rename(&temporary, &file).map_err(failed)?;
        // A record written anew is a version in Rust turned on anew: what failed before is forgotten.
        match std::fs::remove_file(FellBack::file(data, id)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(failed(error)),
            _ => Ok(()),
        }
    }
}

/// The record of the gate could not be written into the data of the application: the version in Rust stays off.
pub fn record_not_written(id: &str, dir: &Path, error: &std::io::Error) -> ApiError {
    ErrorCode::PortBuildFailed.error(
        format!("plugin {id}, the record of the gate in {}", dir.display()),
        format!("what the gate checked cannot be written: {error}"),
        "the data directory of WebCyclone, writable",
        "check the disk and turn it on again; its TypeScript runs meanwhile",
    )
}

/// The module the build made cannot be read.
pub fn module_unreadable(id: &str, path: &Path, error: &std::io::Error) -> ApiError {
    ErrorCode::PortBuildFailed.error(
        format!("plugin {id}, the module built in {}", path.display()),
        format!("the module the build made cannot be read: {error}"),
        "the module of the build",
        "check the disk and turn it on again; if it fails again, it is a defect of WebCyclone, not of the sources",
    )
}

/// The directory of the memories of fall-backs in the data of the application: `<data>/port-fell-backs/<id>.toml`. A
/// directory of their own, not a name beside the records of the gate: every name of a file there would be the record
/// of some valid id (`<id>.fell-back` is one; review A of stage 6, finding 6).
pub const FELL_BACKS: &str = "port-fell-backs";

/// The memory of a fall-back (AG-16, docs/decisions/0133): the version in Rust of a plugin failed in its work, and its
/// frozen TypeScript runs. In [`FELL_BACKS`] of the data of the application; a module whose SHA-256 it
/// names does not run again — not after a reading of the folder, a start of the application, in another project —
/// until a successful `plugins.port-activate` writes a record anew and takes it away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FellBack {
    /// The SHA-256 of the module that failed.
    pub module: String,
    /// Why: the error of the call it failed in, with its place in `rust/src/`.
    pub reason: ApiError,
}

impl FellBack {
    /// The file of the memory of the plugin `id` in the data directory `data`.
    pub fn file(data: &Path, id: &str) -> std::path::PathBuf {
        data.join(FELL_BACKS).join(format!("{id}.toml"))
    }

    /// The memory of the plugin, if there is one that reads.
    pub fn read(data: &Path, id: &str) -> Option<Self> {
        let table: toml::Table = std::fs::read_to_string(Self::file(data, id))
            .ok()?
            .parse()
            .ok()?;
        let text = |key: &str| table.get(key)?.as_str().map(str::to_owned);
        let number = |key: &str| u32::try_from(table.get(key)?.as_integer()?).ok();
        let source = match (text("source"), number("line"), number("character")) {
            (Some(path), Some(line), Some(character)) => {
                Some(webcyclone_core::api::errors::SourcePlace {
                    path,
                    position: webcyclone_core::api::text::Position { line, character },
                })
            }
            _ => None,
        };
        Some(Self {
            module: text("module")?,
            reason: ApiError {
                code: text("code")?,
                place: text("place")?,
                message: text("message")?,
                expected: text("expected")?,
                fix: text("fix")?,
                source,
            },
        })
    }

    /// Writes the memory of the plugin `id`, whole, through `core::writes` (REL-1), as [`Checked::write`].
    pub fn write(&self, data: &Path, id: &str) -> std::io::Result<()> {
        use std::io::Write as _;
        use webcyclone_core::writes::{self, Place};
        let mut table = toml::Table::new();
        let text = |value: &str| toml::Value::String(value.to_owned());
        table.insert("plugin".into(), text(id));
        table.insert("module".into(), text(&self.module));
        let reason = &self.reason;
        table.insert("code".into(), text(&reason.code));
        table.insert("place".into(), text(&reason.place));
        table.insert("message".into(), text(&reason.message));
        table.insert("expected".into(), text(&reason.expected));
        table.insert("fix".into(), text(&reason.fix));
        if let Some(source) = &reason.source {
            table.insert("source".into(), text(&source.path));
            table.insert(
                "line".into(),
                toml::Value::Integer(source.position.line.into()),
            );
            table.insert(
                "character".into(),
                toml::Value::Integer(source.position.character.into()),
            );
        }
        let body = format!(
            "# The version in Rust of {id} failed in its work and its TypeScript runs (docs/decisions/0133): this module \
             does not run again until it is turned on anew.\n{}",
            toml::to_string(&table).unwrap_or_default()
        );
        let file = Self::file(data, id);
        let failed = |error| writes::failed_to_write(Place::Data, &file, error);
        let dir = data.join(FELL_BACKS);
        writes::create_dir_all(&dir, None).map_err(failed)?;
        let temporary = dir.join(format!(".{id}.toml.new"));
        let mut out = writes::create(&temporary).map_err(failed)?;
        out.write_all(body.as_bytes()).map_err(failed)?;
        out.sync_all().map_err(failed)?;
        writes::rename(&temporary, &file).map_err(failed)
    }
}

/// The reason of a fall-back: the error of the call the version in Rust failed in — its code, place and message, the
/// place of a panic in `rust/src/` —, and what to do, which says that the TypeScript starts anew.
pub fn fell_back_reason(id: &str, error: ApiError) -> ApiError {
    ApiError {
        fix: format!(
            "its frozen TypeScript runs again, from its start as after a reload: what the version in Rust kept in memory \
             is gone. Fix the sources in rust/src — an exception of the TypeScript is an Err, never a panic — and turn \
             the version in Rust of {id} on again"
        ),
        ..error
    }
}

/// Writes the module and the mark of a version in Rust a person turned on into `rust/` of the folder of the plugin,
/// each whole — a hidden file, then a rename — through `core::writes` (REL-1): what a person changes in the folder is
/// the person's, as the start of a port (docs/decisions/0130, 0133). An agent's are a change of the repository of the
/// configuration instead (`plugins.port-activate`).
pub fn write_turned_on(folder: &Path, module: &[u8], mark: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    use webcyclone_core::writes::{self, Place};
    let rust = folder.join(RUST);
    let one = |name: &str, bytes: &[u8]| -> std::io::Result<()> {
        let file = folder.join(name);
        let failed = |error| writes::failed_to_write(Place::Data, &file, error);
        let hidden = rust.join(format!(
            ".{}.{}.tmp",
            file.file_name().unwrap_or_default().to_string_lossy(),
            std::process::id()
        ));
        let mut out = writes::create(&hidden).map_err(failed)?;
        out.write_all(bytes).map_err(failed)?;
        out.sync_all().map_err(failed)?;
        writes::rename(&hidden, &file).map_err(|error| {
            let _ = std::fs::remove_file(&hidden);
            failed(error)
        })
    };
    one(MODULE, module)?;
    one(MARK, mark.as_bytes())?;
    writes::wrote(Place::Data);
    Ok(())
}

/// The module and the mark of a version in Rust a person turned on could not be written into the folder.
pub fn module_not_written(id: &str, dir: &Path, error: &std::io::Error) -> ApiError {
    ErrorCode::PortBuildFailed.error(
        format!("plugin {id}, {}", dir.display()),
        format!("the module of its version in Rust cannot be written into its folder: {error}"),
        "a folder of the plugin that can be written",
        "check the permissions and the free space of the disk, then turn it on again; its TypeScript runs meanwhile",
    )
}

/// The module and the mark were written, and the folder read again does not run the version in Rust: something
/// changed the folder meanwhile.
pub fn not_on_after_writing(id: &str, folder: &Path) -> ApiError {
    ErrorCode::PortStale.error(
        format!("plugin {id}, {}", folder.join(RUST).display()),
        "the folder of the plugin read again does not run its version in Rust: it changed while it was turned on",
        "the module and the mark just written, with the snapshot and the sources that were checked",
        "turn the version in Rust on again",
    )
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// AG-16: a module that failed does not run again while its memory is being written; another one does, and so does the same
    /// one when nothing says that it failed.
    #[test]
    fn ag16_a_module_that_fails_now_is_not_active() {
        let place = tempfile::tempdir().unwrap();
        let (folder, data) = (place.path().join("acme.one"), place.path().join("data"));
        fs::create_dir_all(folder.join("rust/src")).unwrap();
        fs::write(folder.join("rust/src/lib.rs"), "// the port\n").unwrap();
        fs::write(folder.join(MODULE), "a module").unwrap();
        let module = crate::sha256_hex(b"a module");
        let checked = Checked {
            snapshot: crate::sha256_hex(b"a snapshot"),
            sources: sources_fingerprint(&folder).unwrap(),
            module: module.clone(),
            contract: webcyclone_core::api::VERSION.to_owned(),
            compiler: "1.100.0".to_owned(),
            set: crate::sha256_hex(b"a set"),
            recordings: Vec::new(),
        };
        checked.write(&data, "acme.one").unwrap();
        let judged = |falling: Option<&str>| {
            let falling = falling.map(|module| FellBack {
                module: module.to_owned(),
                reason: not_frozen("acme.one"),
            });
            unless_it_falls(
                || falling,
                || judge(&folder, Some(&data), "acme.one", Some(&checked.snapshot)),
            )
        };
        for other in [None, Some("another")] {
            let judged = judged(other);
            assert_eq!(judged.state, PortState::Active);
            assert!(judged.module.is_some());
        }
        let fallen = judged(Some(&module));
        assert_eq!(fallen.state, PortState::FellBack(not_frozen("acme.one")));
        assert!(fallen.module.is_none());
    }
}
