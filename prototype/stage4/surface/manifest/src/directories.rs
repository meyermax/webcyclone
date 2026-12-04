//! Where plugins are (PL-20) and which ones the host takes (SEC-2, PL-19).
//!
//! - Global: `<configuration directory>/plugins/<id>/` (`~/Library/Application Support/webcyclone/plugins` on
//!   macOS, `WEBCYCLONE_CONFIG_DIR` replaces it).
//! - Of a project: `<project>/.webcyclone/plugins/<id>/`, only in a trusted project.
//!
//! The folder of a plugin:
//!
//! ```text
//! <id>/
//!   plugin.toml          the manifest (PL-2)
//!   src/main.ts          the entry file; more files are joined by relative imports
//!   strings/en.toml      the texts, one file a language; English is required (QA-4)
//!   frozen/              made by Freeze (PL-21): plugin.qjs (bytecode), frozen.toml (api version,
//!                        permissions, hash of the sources); absent in a draft
//!   tests/               the recorded calls of stage 5 (AG-9)
//! ```
//!
//! What the plugin keeps (the data store, PL-13) and what a person allowed it (PL-15) are not in the folder:
//! they are in the data directory of the application, so that a copy of the folder carries neither, and an
//! agent that edits the folder grants nothing.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use webcyclone_plugin_api::errors::ApiError;

use crate::{
    error,
    permissions::PluginPlace,
    plugin_toml::{self, MANIFEST, PluginToml},
};

pub const PLUGINS: &str = "plugins";
pub const PROJECT_PLUGINS: &str = ".webcyclone/plugins";
pub const FROZEN: &str = "frozen";

/// Ids of the core and of the built-in plugins of the product, whatever this build has: a build without git
/// must not let a third-party plugin take `git`. Third-party ids have two segments at least, the first not
/// one of these (backlog 2026-11-25, docs/decisions/0015).
pub const RESERVED: &[&str] = &[
    // The core: crates/ui, ui/navigation, editor, app.
    "ui", "navigation", "editor", "app",
    // The built-in plugins: crates/builtin.
    "git", "lsp", "npm", "project-tree", "search", "terminal", "themes",
    // Names the product may need: the window Plugins, the host, the SDK, the settings.
    "webcyclone", "plugins", "plugin", "host", "sdk", "core", "settings", "system",
];

/// A plugin the host takes.
#[derive(Debug)]
pub struct Found {
    pub folder: PathBuf,
    pub place: PluginPlace,
    pub plugin: PluginToml,
    /// A frozen plugin loads its bytecode and does not watch its sources (PL-21).
    pub frozen: bool,
}

/// A plugin the host does not take, and why: the window Plugins lists them.
#[derive(Debug)]
pub struct Left {
    pub folder: PathBuf,
    pub why: ApiError,
}

#[derive(Debug, Default)]
pub struct Discovery {
    pub found: Vec<Found>,
    pub left: Vec<Left>,
}

pub struct Places<'a> {
    pub config_dir: Option<&'a Path>,
    /// The real root of the open project, and whether the user trusts it.
    pub project: Option<(&'a Path, bool)>,
    /// `--safe-mode` (PL-19): no third-party plugin is taken; they are listed as left.
    pub safe_mode: bool,
}

/// Finds the plugins of both places. Reads the disk: not for the thread that draws (AR-4).
pub fn discover(places: &Places) -> Discovery {
    let mut discovery = Discovery::default();
    let mut taken: BTreeMap<String, PathBuf> = BTreeMap::new();
    let global = places.config_dir.map(|dir| (dir.join(PLUGINS), PluginPlace::Global, true));
    let project = places.project.map(|(root, trusted)| {
        (root.join(PROJECT_PLUGINS), PluginPlace::Project(root.display().to_string()), trusted)
    });
    // Global first: a project does not hide a plugin the user installed (and its grants stay its own).
    for (directory, place, allowed) in global.into_iter().chain(project) {
        for folder in folders(&directory) {
            let why = if places.safe_mode {
                Some(error("plugin.safe-mode", folder.display().to_string(), "the application runs in safe mode", "a run without --safe-mode", "start the application without --safe-mode"))
            } else if !allowed {
                Some(error(
                    "plugin.untrusted-project",
                    folder.display().to_string(),
                    "the plugin belongs to a project that is not trusted (SEC-2); none of its code runs",
                    "a trusted project",
                    "trust the project (Trust Project) if you trust its plugins",
                ))
            } else {
                None
            };
            if let Some(why) = why {
                discovery.left.push(Left { folder, why });
                continue;
            }
            match take(&folder, &place, &taken) {
                Ok(found) => {
                    taken.insert(found.plugin.manifest.id.clone(), folder);
                    discovery.found.push(found);
                }
                Err(why) => discovery.left.push(Left { folder, why }),
            }
        }
    }
    discovery
}

/// The folders in a directory of plugins, sorted, without hidden ones.
fn folders(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    folders.sort();
    folders
}

fn take(folder: &Path, place: &PluginPlace, taken: &BTreeMap<String, PathBuf>) -> Result<Found, ApiError> {
    let plugin = plugin_toml::read_folder(folder)?;
    let id = plugin.manifest.id.clone();
    let name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let place_of = |what: &str| format!("{}, {what}", folder.join(MANIFEST).display());
    if name != id {
        return Err(error(
            "plugin.folder-mismatch",
            place_of("id"),
            format!("the folder is `{name}`, the id `{id}`"),
            "the folder named after the id of the plugin",
            format!("rename the folder to `{id}`"),
        ));
    }
    check_id(&id).map_err(|mut error| {
        error.place = place_of("id");
        error
    })?;
    if let Some(other) = taken.get(&id) {
        return Err(error(
            "plugin.duplicate",
            place_of("id"),
            format!("the plugin `{id}` is already taken from {}", other.display()),
            "one plugin with an id: the global one wins",
            "remove one of them or give this one another id",
        ));
    }
    let frozen = folder.join(FROZEN).is_dir();
    Ok(Found { folder: folder.to_owned(), place: place.clone(), plugin, frozen })
}

/// The rules for the id of a third-party plugin on top of the ones of the registry.
pub fn check_id(id: &str) -> Result<(), ApiError> {
    let first = id.split('.').next().unwrap_or_default();
    if !id.contains('.') {
        return Err(error(
            "plugin.short-id",
            format!("plugin {id}"),
            "the id of a third-party plugin has one segment",
            "two segments at least: the author and the name, `acme.hello`",
            format!("name it `<author>.{id}`"),
        ));
    }
    if RESERVED.contains(&first) {
        return Err(error(
            "plugin.reserved-id",
            format!("plugin {id}"),
            format!("`{first}` is a name of the core or of a built-in plugin"),
            format!("an id that does not start with one of {}", RESERVED.join(", ")),
            "start the id with the name of the author",
        ));
    }
    Ok(())
}
