//! The frozen plugin in its folder (PL-21, docs/decisions/0069, question 15; 0079).
//!
//! `frozen/` of the folder of a plugin holds `frozen.toml` — the format, the version of the plugin, the version of
//! the API, the permissions its manifest asked for, the entry, the modules and the fingerprint — and the snapshot
//! of what the plugin was made of: `plugin.toml`, `strings/<locale>.toml`, the TypeScript of the modules of its
//! graph and the files of the grammars of its languages (the module and the queries, docs/decisions/0080), at their
//! paths. A frozen plugin is registered and run from the snapshot only: edits of its sources and
//! of its `plugin.toml` do not reach it. Its bytecode is not here: it is a cache in the data of the application
//! (`super::bytecode`), made again from the snapshot.
//!
//! The snapshot is checked against its fingerprint whenever it is read: a snapshot edited by hand, a file cut by a
//! power loss, a `frozen.toml` that says other than its snapshot are not loaded. `frozen/` appears whole or not
//! at all: it is written into a hidden folder and renamed; a freeze that stops on the way leaves at most a hidden
//! folder, which nothing reads and the next freeze removes.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read as _},
    path::{Component, Path},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use webcyclone_core::{
    ErrorCode, Registry,
    api::{self as api, errors::ApiError},
};
use webcyclone_plugin_typescript::{Limits, fingerprint};

use crate::{
    Code, Link, SourceFile,
    manifest::{self, MANIFEST, ManifestFiles, ReadManifest},
};

/// The folder of the frozen plugin in the folder of the plugin.
pub const FROZEN: &str = "frozen";
/// Its description; the folder of a plugin with `frozen/frozen.toml` is frozen.
pub const FROZEN_TOML: &str = "frozen.toml";
/// The format of `frozen.toml` this build writes and reads.
pub const FORMAT: i64 = 1;
/// The hidden folders a freeze writes into and an unfreeze moves `frozen/` to: nothing reads them, the next freeze
/// removes them.
const HIDDEN: &str = ".frozen-";

/// Called after each file of a snapshot is written, with its path in `frozen/`; an error stops the freeze as a
/// failed write would. For tests (`ProcessPlugins::between_frozen_files`).
pub type FreezeSeam = Arc<dyn Fn(&str) -> io::Result<()> + Send + Sync>;

/// A frozen plugin as its folder has it, checked against its fingerprint.
#[derive(Debug, PartialEq)]
pub(crate) struct Snapshot {
    /// Of its modules, `plugin.toml` and the texts, by their paths without `frozen/`.
    pub(crate) fingerprint: String,
    /// The manifest of the snapshot: what the plugin contributes and asks for.
    pub(crate) read: ReadManifest,
    /// The TypeScript of its modules by their paths without `frozen/`; none without code.
    pub(crate) modules: BTreeMap<String, String>,
    /// The paths of `modules` in the order of the graph, the entry last, as `frozen.toml` lists them.
    pub(crate) order: Vec<String>,
    /// The entry, a key of `modules`.
    pub(crate) main: Option<String>,
}

/// What a freeze writes: the files of the manifest and of the modules as the draft that loaded had them.
pub(crate) struct Material {
    pub(crate) read: ReadManifest,
    pub(crate) manifest_files: ManifestFiles,
    /// The files of the grammars of its languages, as the folder has them (docs/decisions/0080).
    pub(crate) grammars: GrammarFiles,
    pub(crate) modules: BTreeMap<String, String>,
    /// The modules in the order of the graph, the entry last.
    pub(crate) order: Vec<String>,
    pub(crate) main: Option<String>,
}

impl Material {
    /// The texts and the files of the snapshot.
    pub(crate) fn texts(&self) -> impl Iterator<Item = &[u8]> {
        let texts = self.modules.values().chain(self.manifest_files.values());
        let grammars = self.grammars.values().map(Vec::as_slice);
        texts.map(String::as_bytes).chain(grammars)
    }

    /// The fingerprint `frozen.toml` gets (docs/decisions/0072, section 8).
    pub(crate) fn fingerprint(&self) -> String {
        snapshot_fingerprint(&self.modules, &self.manifest_files, &self.grammars)
    }
}

/// The files of the grammars of the languages of a plugin by their paths: modules of WASM and queries.
pub(crate) type GrammarFiles = BTreeMap<String, Vec<u8>>;

/// The largest file of a grammar a snapshot takes: the limit of a module of the host of grammars.
const GRAMMAR_FILE_BYTES: u64 = 32 << 20;

fn snapshot_fingerprint(
    modules: &BTreeMap<String, String>,
    manifest: &ManifestFiles,
    grammars: &GrammarFiles,
) -> String {
    let texts = modules.iter().chain(manifest.iter());
    let texts = texts.map(|(path, text)| (path.as_str(), text.as_bytes()));
    let grammars = grammars
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.as_slice()));
    fingerprint(texts.chain(grammars))
}

/// The files of the grammars of the languages of `manifest` in `folder`: regular files inside of it, at most
/// [`GRAMMAR_FILE_BYTES`] each (docs/decisions/0080). Reads the disk.
pub(crate) fn grammar_files(
    folder: &Path,
    manifest: &api::manifest::Manifest,
) -> io::Result<GrammarFiles> {
    let mut files = GrammarFiles::new();
    for contribution in &manifest.contributions {
        let api::manifest::Contribution::Language(language) = contribution else {
            continue;
        };
        let Some(grammar) = &language.grammar else {
            continue;
        };
        for path in [
            Some(&grammar.module),
            Some(&grammar.highlights),
            grammar.folds.as_ref(),
            grammar.structure.as_ref(),
            grammar.injections.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            let inside = Path::new(path)
                .components()
                .all(|component| matches!(component, Component::Normal(_)));
            if !inside || path.contains('\\') {
                return Err(io::Error::other(format!(
                    "`{path}` is not a path inside the folder"
                )));
            }
            let file = folder.join(path);
            let metadata = fs::symlink_metadata(&file)?;
            if !metadata.file_type().is_file() || metadata.len() > GRAMMAR_FILE_BYTES {
                return Err(io::Error::other(format!(
                    "`{path}` is not a file of at most {GRAMMAR_FILE_BYTES} bytes"
                )));
            }
            files.insert(path.clone(), fs::read(&file)?);
        }
    }
    Ok(files)
}

/// The same for a freeze: its error is the one of a freeze.
pub(crate) fn grammar_files_to_freeze(
    folder: &Path,
    id: &str,
    manifest: &api::manifest::Manifest,
) -> Result<GrammarFiles, ApiError> {
    grammar_files(folder, manifest).map_err(|error| {
        failed(
            id,
            format!("the files of a grammar cannot be read: {error}"),
            "build the grammar into the folder of the plugin, then freeze it again",
        )
    })
}

/// A path of the snapshot, from the folder of the plugin: `frozen/src/main.ts`. The engine names the modules of a
/// frozen plugin so: the places of its exceptions are in its snapshot.
pub(crate) fn in_snapshot(path: &str) -> String {
    format!("{FROZEN}/{path}")
}

/// The JavaScript of a draft with the paths of the snapshot, for the engine.
pub(crate) fn snapshot_code(code: &Code) -> Option<(Vec<SourceFile>, String, Vec<Link>)> {
    let Code::Source { files, main, links } = code else {
        return None;
    };
    let files = files.iter().map(|file| SourceFile {
        path: in_snapshot(&file.path),
        text: file.text.clone(),
    });
    let links = links.iter().map(|link| Link {
        module: in_snapshot(&link.module),
        specifier: link.specifier.clone(),
        target: match link.target == webcyclone_plugin_typescript::SDK_MODULE {
            true => link.target.clone(),
            false => in_snapshot(&link.target),
        },
    });
    Some((files.collect(), in_snapshot(main), links.collect()))
}

fn place(id: &str) -> String {
    format!("plugin {id}, {FROZEN}/{FROZEN_TOML}")
}

/// The snapshot is not what was frozen.
fn mismatch(id: &str, message: impl Into<String>) -> ApiError {
    ErrorCode::PluginFrozenMismatch.error(
        place(id),
        message,
        "the snapshot as the plugin was frozen: its files match the fingerprint in frozen.toml",
        "unfreeze the plugin to run its sources, then freeze it again if you want it frozen; do not edit the files \
         of frozen/",
    )
}

/// `frozen.toml` of a format or an API this build does not understand.
fn unsupported(id: &str, message: impl Into<String>, expected: impl Into<String>) -> ApiError {
    ErrorCode::PluginFrozenUnsupported.error(
        place(id),
        message,
        expected,
        "unfreeze the plugin to run its sources with this build, then freeze it again",
    )
}

/// Reads the frozen plugin of `folder` and checks it against its fingerprint. Reads the disk: not for the thread
/// that draws (AR-4). `id` is the name of the folder.
pub(crate) fn read(folder: &Path, id: &str) -> Result<Snapshot, ApiError> {
    let frozen = folder.join(FROZEN);
    let text = read_regular(&frozen.join(FROZEN_TOML), manifest::MAX_FILE)
        .map_err(|error| mismatch(id, format!("frozen.toml cannot be read: {error}")))?;
    let table: toml::Table = toml::from_str(&text)
        .map_err(|error| mismatch(id, format!("frozen.toml is not TOML: {}", error.message())))?;
    let integer = |key: &str| table.get(key).and_then(toml::Value::as_integer);
    let text_of = |key: &str| table.get(key).and_then(toml::Value::as_str);
    let format = integer("format").ok_or_else(|| mismatch(id, "frozen.toml has no `format`"))?;
    if format != FORMAT {
        return Err(unsupported(
            id,
            format!("frozen.toml has the format {format}, this build reads the format {FORMAT}"),
            format!("`format = {FORMAT}`"),
        ));
    }
    let required =
        |key: &str| text_of(key).ok_or_else(|| mismatch(id, format!("frozen.toml has no `{key}`")));
    let api_version = required("api-version")?;
    if !Registry::supports_api(api_version) {
        return Err(unsupported(
            id,
            format!(
                "the plugin was frozen for the API {api_version}, this build has the API {}",
                api::VERSION
            ),
            format!(
                "a version of the API that {} is compatible with",
                api::VERSION
            ),
        ));
    }
    let recorded = required("fingerprint")?;
    let main = text_of("main").map(str::to_owned);
    let order = table
        .get("modules")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| mismatch(id, "frozen.toml has no `modules`"))?;
    let limits = Limits::default();
    let mut modules = BTreeMap::new();
    let mut listed = Vec::new();
    let mut total = 0;
    for module in order {
        let path = module
            .as_str()
            .filter(|path| is_module_path(path))
            .ok_or_else(|| mismatch(id, format!("`{module}` is not a module of the plugin")))?;
        if modules.len() >= limits.files {
            return Err(mismatch(
                id,
                "frozen.toml lists more modules than a plugin has",
            ));
        }
        let text = read_regular(&frozen.join(path), limits.file_bytes as u64)
            .map_err(|error| mismatch(id, format!("{FROZEN}/{path}: {error}")))?;
        total += text.len();
        if total > limits.plugin_bytes {
            return Err(mismatch(
                id,
                "the modules of the snapshot are bigger than a plugin",
            ));
        }
        modules.insert(path.to_owned(), text);
        listed.push(path.to_owned());
    }
    if main
        .as_ref()
        .is_some_and(|main| !modules.contains_key(main))
    {
        return Err(mismatch(
            id,
            "the entry of frozen.toml is not one of its modules",
        ));
    }
    let (read, files) =
        manifest::read_with_files(&frozen, id, &format!("{FROZEN}/")).map_err(|error| {
            let message = format!(
                "the manifest of the snapshot cannot be read: {}",
                error.message
            );
            let mut wrapped = mismatch(id, message);
            wrapped.source = error.source;
            wrapped
        })?;
    let grammars = grammar_files(&frozen, &read.manifest)
        .map_err(|error| mismatch(id, format!("a file of a grammar of {FROZEN}/: {error}")))?;
    if snapshot_fingerprint(&modules, &files, &grammars) != recorded {
        return Err(mismatch(
            id,
            "the snapshot is not the one that was frozen: a file of frozen/ was changed, added or removed",
        ));
    }
    let manifest = &read.manifest;
    let permissions = |text: &str| -> Option<toml::Value> {
        let table: toml::Table = toml::from_str(text).ok()?;
        table.get("permissions").cloned()
    };
    let says = [
        ("id", text_of("id") == Some(id) && manifest.id == id),
        (
            "version",
            text_of("version") == Some(manifest.version.as_str()),
        ),
        ("api-version", api_version == manifest.api_version),
        ("main", main == manifest.main),
        (
            "permissions",
            table.get("permissions").cloned()
                == files.get(MANIFEST).and_then(|text| permissions(text)),
        ),
    ];
    if let Some((key, _)) = says.iter().find(|(_, right)| !right) {
        return Err(mismatch(
            id,
            format!("`{key}` of frozen.toml is not the one of the manifest of its snapshot"),
        ));
    }
    Ok(Snapshot {
        fingerprint: recorded.to_owned(),
        read,
        modules,
        order: listed,
        main,
    })
}

/// Whether the sources of the folder are not what was frozen: `plugin.toml`, the texts and the modules of the
/// snapshot as the folder has them now (PL-21; the window Plugins says "the draft differs"). A module the draft
/// adds is an edit of a module of the snapshot, which imports it. Reads the disk.
pub(crate) fn draft_differs(folder: &Path, id: &str, snapshot: &Snapshot) -> bool {
    let Ok((_, files)) = manifest::read_with_files(folder, id, "") else {
        return true;
    };
    let limits = Limits::default();
    let mut modules = BTreeMap::new();
    for path in snapshot.modules.keys() {
        match read_regular(&folder.join(path), limits.file_bytes as u64) {
            Ok(text) => modules.insert(path.clone(), text),
            Err(_) => return true,
        };
    }
    let Ok(grammars) = grammar_files(folder, &snapshot.read.manifest) else {
        return true;
    };
    snapshot_fingerprint(&modules, &files, &grammars) != snapshot.fingerprint
}

/// A path of a module as the converter makes it: relative, with `/`, inside the folder, a `.ts` file.
fn is_module_path(path: &str) -> bool {
    let relative = Path::new(path);
    path.ends_with(".ts")
        && !path.contains('\\')
        && !path.contains('\0')
        && relative
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

/// A regular file of at most `limit` bytes as UTF-8: a link, a folder or a pipe is not one, so nothing waits for it.
fn read_regular(path: &Path, limit: u64) -> io::Result<String> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_file() {
        return Err(io::Error::other("not a file"));
    }
    if metadata.len() > limit {
        return Err(io::Error::other(format!("more than {limit} bytes")));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other(format!("more than {limit} bytes")));
    }
    String::from_utf8(bytes).map_err(|_| io::Error::other("not UTF-8"))
}

/// The text of `frozen.toml`.
fn description(id: &str, material: &Material) -> String {
    let manifest = &material.read.manifest;
    let mut table = toml::Table::new();
    table.insert("format".into(), FORMAT.into());
    table.insert("id".into(), id.into());
    table.insert("version".into(), manifest.version.clone().into());
    table.insert("api-version".into(), manifest.api_version.clone().into());
    if let Some(main) = &material.main {
        table.insert("main".into(), main.clone().into());
    }
    let modules = material.order.iter().cloned().map(toml::Value::from);
    table.insert("modules".into(), toml::Value::Array(modules.collect()));
    table.insert("fingerprint".into(), material.fingerprint().into());
    let asked = material.manifest_files.get(MANIFEST).and_then(|text| {
        let table: toml::Table = toml::from_str(text).ok()?;
        table.get("permissions").cloned()
    });
    if let Some(asked) = asked {
        table.insert("permissions".into(), asked);
    }
    format!(
        "# The plugin is frozen (docs/decisions/0079): it runs from the snapshot in this folder, not from its sources.\n\
         # Unfreeze it to run its sources again. Do not edit these files: a snapshot that does not match its\n\
         # fingerprint is not loaded.\n{table}"
    )
}

static WRITES: AtomicU64 = AtomicU64::new(0);

/// A hidden name in the folder of the plugin that no other freeze of this process or of another one takes.
fn hidden(folder: &Path, what: &str) -> std::path::PathBuf {
    let count = WRITES.fetch_add(1, Ordering::SeqCst);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.subsec_nanos());
    folder.join(format!(
        "{HIDDEN}{what}-{}-{count}-{nanos}",
        std::process::id()
    ))
}

fn failed(id: &str, message: impl Into<String>, fix: &str) -> ApiError {
    ErrorCode::PluginFreezeFailed.error(
        format!("plugin {id}, {FROZEN}"),
        message,
        "a folder of the plugin the application can write",
        fix,
    )
}

/// Writes `frozen/` whole: into a hidden folder, renamed when every file is there. Reads and writes the disk.
pub(crate) fn write(
    folder: &Path,
    id: &str,
    material: &Material,
    seam: Option<&FreezeSeam>,
) -> Result<(), ApiError> {
    let target = folder.join(FROZEN);
    if fs::symlink_metadata(&target).is_ok() {
        return Err(failed(
            id,
            "the folder of the plugin has `frozen/` already",
            "remove `frozen/` from the folder of the plugin: it is the place of the frozen plugin",
        ));
    }
    remove_hidden(folder);
    let temporary = hidden(folder, "new");
    let mut files: Vec<(String, &str)> = vec![(FROZEN_TOML.to_owned(), "")];
    let description = description(id, material);
    files[0].1 = &description;
    files.extend(
        material
            .manifest_files
            .iter()
            .map(|(path, text)| (path.clone(), text.as_str())),
    );
    files.extend(
        material
            .modules
            .iter()
            .map(|(path, text)| (path.clone(), text.as_str())),
    );
    let grammars = material.grammars.iter();
    let files = files
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_bytes()));
    let files: Vec<(&str, &[u8])> = files
        .chain(grammars.map(|(path, bytes)| (path.as_str(), bytes.as_slice())))
        .collect();
    let written = (|| -> io::Result<()> {
        fs::create_dir(&temporary)?;
        for (path, bytes) in &files {
            let file = temporary.join(path);
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent)?;
            }
            write_file(&file, bytes)?;
            if let Some(seam) = seam {
                seam(path)?;
            }
        }
        fs::rename(&temporary, &target)
    })();
    written.map_err(|error| {
        let _ = fs::remove_dir_all(&temporary);
        failed(
            id,
            format!("the snapshot could not be written: {error}"),
            "check that the folder of the plugin can be written, then freeze it again",
        )
    })
}

/// Removes `frozen/`: renamed away at once, so the plugin is a draft whatever happens next, then deleted.
pub(crate) fn remove(folder: &Path, id: &str) -> Result<(), ApiError> {
    let target = folder.join(FROZEN);
    if !target.join(FROZEN_TOML).is_file() {
        return Err(ErrorCode::PluginNotFrozen.error(
            format!("plugin {id}"),
            "the plugin is not frozen: it runs from its sources",
            "a plugin with frozen/frozen.toml",
            "freeze the plugin first",
        ));
    }
    let gone = hidden(folder, "old");
    rename(&target, &gone).map_err(|error| {
        failed(
            id,
            format!("frozen/ could not be removed: {error}"),
            "check that the folder of the plugin can be written, then unfreeze it again",
        )
    })?;
    // What is left is hidden and removed by the next freeze.
    let _ = fs::remove_dir_all(&gone);
    Ok(())
}

/// What an earlier freeze or unfreeze left when it stopped on the way.
fn remove_hidden(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(HIDDEN) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// A file written whole; a program of data protection may refuse the first write into a new file once
/// (docs/decisions/0046): it is tried again, not worked around.
pub(crate) fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    retried(|| fs::write(path, bytes))
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    retried(|| fs::rename(from, to))
}

fn retried(mut work: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let mut attempt = 0;
    loop {
        match work() {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && attempt < 2 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pl21_sec1_a_module_of_frozen_toml_stays_in_the_snapshot() {
        for good in ["src/main.ts", "main.ts", "a/b/c.ts"] {
            assert!(is_module_path(good), "{good}");
        }
        for bad in [
            "../main.ts",
            "/etc/main.ts",
            "src/../../main.ts",
            "./main.ts",
            "src/main.js",
            "src\\main.ts",
            "",
            "src//main.ts.",
        ] {
            assert!(!is_module_path(bad), "{bad}");
        }
    }
}
