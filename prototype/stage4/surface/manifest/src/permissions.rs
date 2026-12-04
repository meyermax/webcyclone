//! Permissions of third-party plugins (PL-14, PL-15, SEC-1, AG-5).
//!
//! Kinds: files (the project or named paths, to read or to write), network (hosts), processes (programs),
//! clipboard (to read, to write), secrets (the plugin's own), and — proposed here, a question to the owner —
//! commands of other plugins (`commands.execute` of `git.push` is a confused deputy otherwise).
//!
//! In `plugin.toml`:
//!
//! ```toml
//! [permissions]
//! files = { read = ["project", "~/notes"], write = ["project"] }
//! network = ["registry.npmjs.org"]
//! processes = ["eslint", "node_modules/.bin/eslint"]
//! clipboard = ["read", "write"]
//! secrets = true
//! commands = ["git.fetch"]
//! ```
//!
//! What a person allowed is kept by the core outside of the folder of the plugin (`Grants`): editing
//! `plugin.toml` gives nothing by itself.

use std::{
    collections::BTreeSet,
    fmt, fs, io,
    path::{Component, Path, PathBuf},
};

use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use toml::Spanned;
use webcyclone_plugin_api::errors::ApiError;

use crate::error;

/// One thing a plugin may do.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Permission {
    ReadFiles(FileScope),
    WriteFiles(FileScope),
    /// A host name, or `*.` and a domain for its subdomains.
    Network(String),
    /// A program: a name looked for in `PATH`, a path in the project or an absolute path.
    Process(String),
    ReadClipboard,
    WriteClipboard,
    /// The plugin's own secrets in the keychain of the system.
    Secrets,
    /// Proposal: a command of another plugin or of the core that does more than show something.
    Command(String),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileScope {
    /// The open project: its real root and everything under it, by real paths.
    Project,
    /// An absolute path or one that starts with `~/`, as written; the check resolves it.
    Path(String),
}

impl fmt::Display for Permission {
    /// The form kept in the grants and hashed into the fingerprint: one line, stable.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scope = |scope: &FileScope| match scope {
            FileScope::Project => "project".to_owned(),
            FileScope::Path(path) => path.clone(),
        };
        match self {
            Self::ReadFiles(s) => write!(f, "files.read:{}", scope(s)),
            Self::WriteFiles(s) => write!(f, "files.write:{}", scope(s)),
            Self::Network(host) => write!(f, "network:{host}"),
            Self::Process(program) => write!(f, "processes:{program}"),
            Self::ReadClipboard => f.write_str("clipboard.read"),
            Self::WriteClipboard => f.write_str("clipboard.write"),
            Self::Secrets => f.write_str("secrets"),
            Self::Command(command) => write!(f, "commands:{command}"),
        }
    }
}

impl Permission {
    /// The form of [`fmt::Display`] back.
    pub fn parse(text: &str) -> Option<Self> {
        let scope = |rest: &str| match rest {
            "project" => FileScope::Project,
            path => FileScope::Path(path.to_owned()),
        };
        Some(match text.split_once(':') {
            Some(("files.read", rest)) => Self::ReadFiles(scope(rest)),
            Some(("files.write", rest)) => Self::WriteFiles(scope(rest)),
            Some(("network", host)) => Self::Network(host.into()),
            Some(("processes", program)) => Self::Process(program.into()),
            Some(("commands", command)) => Self::Command(command.into()),
            None if text == "clipboard.read" => Self::ReadClipboard,
            None if text == "clipboard.write" => Self::WriteClipboard,
            None if text == "secrets" => Self::Secrets,
            _ => return None,
        })
    }

    /// What the dialog warns about: a program that runs any code, files outside of the project, secrets.
    pub fn is_dangerous(&self) -> bool {
        const INTERPRETERS: [&str; 10] = ["node", "sh", "bash", "zsh", "python", "python3", "deno", "bun", "npx", "npm"];
        match self {
            Self::Process(program) => INTERPRETERS.contains(&program.rsplit('/').next().unwrap_or(program)),
            Self::ReadFiles(FileScope::Path(_)) | Self::WriteFiles(FileScope::Path(_)) | Self::Secrets => true,
            _ => false,
        }
    }
}

/// What `plugin.toml` asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Requested(pub BTreeSet<Permission>);

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct RawPermissions {
    files: Option<RawFiles>,
    #[serde(default)]
    network: Vec<Spanned<String>>,
    #[serde(default)]
    processes: Vec<Spanned<String>>,
    #[serde(default)]
    clipboard: Vec<RawClipboard>,
    #[serde(default)]
    secrets: bool,
    #[serde(default)]
    commands: Vec<Spanned<String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawFiles {
    #[serde(default)]
    read: Vec<Spanned<String>>,
    #[serde(default)]
    write: Vec<Spanned<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RawClipboard {
    Read,
    Write,
}

impl Requested {
    pub(crate) fn parse(raw: RawPermissions, place: &str) -> Result<Self, ApiError> {
        let mut set = BTreeSet::new();
        let files = raw.files.unwrap_or_default();
        for (paths, write) in [(files.read, false), (files.write, true)] {
            for path in paths {
                let scope = file_scope(path.get_ref()).ok_or_else(|| {
                    error(
                        "permissions.invalid-path",
                        format!("{place}, files"),
                        format!("`{}` is not a place of files", path.get_ref()),
                        "`project`, an absolute path or one that starts with `~/`, without `.` and `..`",
                        "name the project or a directory by its full path",
                    )
                })?;
                set.insert(if write { Permission::WriteFiles(scope) } else { Permission::ReadFiles(scope) });
            }
        }
        for host in raw.network {
            let host = host.into_inner();
            if !is_host(&host) {
                return Err(error(
                    "permissions.invalid-host",
                    format!("{place}, network"),
                    format!("`{host}` is not a host name"),
                    "a host such as `registry.npmjs.org`, or `*.example.com` for its subdomains; no scheme, port or path",
                    "write the host alone",
                ));
            }
            set.insert(Permission::Network(host.to_ascii_lowercase()));
        }
        for program in raw.processes {
            let program = program.into_inner();
            if !is_program(&program) {
                return Err(error(
                    "permissions.invalid-program",
                    format!("{place}, processes"),
                    format!("`{program}` is not a program"),
                    "a name looked for in `PATH` (`eslint`), a path in the project (`node_modules/.bin/eslint`) or an absolute path, without `..`",
                    "name the program as the plugin starts it",
                ));
            }
            set.insert(Permission::Process(program));
        }
        for access in raw.clipboard {
            set.insert(match access {
                RawClipboard::Read => Permission::ReadClipboard,
                RawClipboard::Write => Permission::WriteClipboard,
            });
        }
        if raw.secrets {
            set.insert(Permission::Secrets);
        }
        for command in raw.commands {
            set.insert(Permission::Command(command.into_inner()));
        }
        Ok(Self(set))
    }

    /// SHA-256 of the sorted lines: whether the request changed, in one comparison.
    pub fn fingerprint(&self) -> String {
        let mut hash = Sha256::new();
        for permission in &self.0 {
            hash.update(permission.to_string().as_bytes());
            hash.update(b"\n");
        }
        hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

fn file_scope(text: &str) -> Option<FileScope> {
    if text == "project" {
        return Some(FileScope::Project);
    }
    let rest = text.strip_prefix("~/").or_else(|| text.strip_prefix('/'))?;
    let clean = !rest.is_empty() && rest.split('/').all(|name| !name.is_empty() && name != "." && name != "..");
    clean.then(|| FileScope::Path(text.to_owned()))
}

fn is_host(host: &str) -> bool {
    let host = host.strip_prefix("*.").unwrap_or(host);
    let labels_ok = host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    });
    !host.is_empty() && host.len() <= 253 && labels_ok
}

fn is_program(program: &str) -> bool {
    let names: Vec<&str> = program.trim_start_matches('/').split('/').collect();
    !program.is_empty() && names.iter().all(|name| !name.is_empty() && *name != "." && *name != "..")
}

/// Where a plugin was found: the grants of a project plugin are the project's (PL-20).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PluginPlace {
    Global,
    /// The real path of the root of the project.
    Project(String),
}

impl fmt::Display for PluginPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Global => f.write_str("global"),
            Self::Project(root) => write!(f, "project:{root}"),
        }
    }
}

/// What a person answered for a plugin: kept by the core, keyed by the id and the place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub id: String,
    pub place: PluginPlace,
    /// What the person allowed, also more than the plugin asks for now.
    pub granted: BTreeSet<Permission>,
    /// The person said no to this request: not asked again until the request changes.
    pub refused: Option<String>,
}

/// What the host does with a plugin that asks for `requested`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Runs with these: what it asks for and was given.
    Run(BTreeSet<Permission>),
    /// The person has to answer about `new`. `first` — the plugin has never been allowed anything: it is not
    /// loaded until then (decision 0068). Otherwise it runs with `meanwhile`, and a call that needs a new one
    /// ends with `permissions.not-granted`.
    Ask { new: BTreeSet<Permission>, first: bool, meanwhile: BTreeSet<Permission> },
    /// Refused this very request: not loaded, not asked again; the window Plugins offers to ask again.
    Refused,
}

pub fn decide(grant: Option<&Grant>, requested: &Requested) -> Decision {
    let granted = grant.map(|grant| grant.granted.clone()).unwrap_or_default();
    let new: BTreeSet<Permission> = requested.0.difference(&granted).cloned().collect();
    let meanwhile: BTreeSet<Permission> = requested.0.intersection(&granted).cloned().collect();
    if new.is_empty() {
        return Decision::Run(meanwhile);
    }
    if grant.and_then(|grant| grant.refused.as_deref()) == Some(requested.fingerprint().as_str()) {
        return Decision::Refused;
    }
    Decision::Ask { new, first: grant.is_none(), meanwhile }
}

/// The file of the grants of all plugins, in the data directory of the application (not in the configuration
/// directory, which is the git repository the agent changes in stage 5: AG-4, AG-5).
pub struct Grants {
    pub file: PathBuf,
}

const HEADER: &str = "# What a person allowed plugins to do (PL-15). Written by WebCyclone only: a change here is not a grant.\n";

impl Grants {
    pub fn read(&self) -> io::Result<Vec<Grant>> {
        let text = match fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let table: toml::Table = text.parse().map_err(io::Error::other)?;
        let plugins = table.get("plugin").and_then(toml::Value::as_array).cloned().unwrap_or_default();
        let grants = plugins.iter().filter_map(|plugin| {
            let id = plugin.get("id")?.as_str()?.to_owned();
            let place = match plugin.get("place")?.as_str()? {
                "global" => PluginPlace::Global,
                other => PluginPlace::Project(other.strip_prefix("project:")?.to_owned()),
            };
            let granted = plugin.get("granted")?.as_array()?;
            let granted = granted.iter().filter_map(|line| Permission::parse(line.as_str()?)).collect();
            let refused = plugin.get("refused").and_then(toml::Value::as_str).map(str::to_owned);
            Some(Grant { id, place, granted, refused })
        });
        Ok(grants.collect())
    }

    /// Replaces the grant of one plugin, under the lock other processes take too; the file is written whole.
    pub fn put(&self, grant: Grant) -> io::Result<()> {
        let lock = self.file.with_extension("lock");
        let held = webcyclone_core::lock_for_writing(&lock)?;
        let mut grants = self.read()?;
        grants.retain(|old| (old.id.as_str(), &old.place) != (grant.id.as_str(), &grant.place));
        grants.push(grant);
        let mut out = String::from(HEADER);
        for grant in &grants {
            let mut table = toml::Table::new();
            table.insert("id".into(), grant.id.clone().into());
            table.insert("place".into(), grant.place.to_string().into());
            let granted = grant.granted.iter().map(|p| toml::Value::String(p.to_string())).collect();
            table.insert("granted".into(), toml::Value::Array(granted));
            if let Some(refused) = &grant.refused {
                table.insert("refused".into(), refused.clone().into());
            }
            let mut document = toml::Table::new();
            document.insert("plugin".into(), toml::Value::Array(vec![toml::Value::Table(table)]));
            out.push('\n');
            out.push_str(&toml::to_string(&document).map_err(io::Error::other)?);
        }
        let partial = self.file.with_extension(format!("toml.{}", std::process::id()));
        let written = webcyclone_core::write_whole(&self.file, &partial, out.as_bytes());
        drop(held);
        written
    }
}

/// Whether a plugin may read or write a file, by the real path of the file: a symbolic link inside the
/// project that leads out of it is outside (docs/decisions/0012). A file that does not exist yet is checked
/// by the real path of its directory. Reads the disk: for the `async` functions of the services; the ones that
/// answer from memory (`documents.text`) check the real path the core found when the document was opened.
pub fn check_file(
    path: &Path,
    write: bool,
    allowed: &BTreeSet<Permission>,
    real_root: &Path,
    home: &Path,
) -> Result<PathBuf, ApiError> {
    let place = format!("file {}", path.display());
    let real = real_path(path).map_err(|reason| {
        error(
            "permissions.unknown-file",
            &place,
            format!("the real path cannot be found: {reason}"),
            "a file or a new file in a directory that exists",
            "check the path",
        )
    })?;
    let covers = |scope: &FileScope| match scope {
        FileScope::Project => real.starts_with(real_root),
        FileScope::Path(named) => {
            let named = match named.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None => PathBuf::from(named),
            };
            // A named place that does not exist covers nothing.
            fs::canonicalize(&named).is_ok_and(|named| real.starts_with(named))
        }
    };
    let allowed_here = allowed.iter().any(|permission| match permission {
        Permission::ReadFiles(scope) if !write => covers(scope),
        Permission::WriteFiles(scope) => covers(scope),
        _ => false,
    });
    if allowed_here {
        return Ok(real);
    }
    let kind = if write { "write" } else { "read" };
    Err(error(
        "permissions.not-granted",
        &place,
        format!("the plugin may not {kind} this file: its real path is {}", real.display()),
        format!("a file under a place the plugin may {kind}"),
        format!("add the place to `files.{kind}` in plugin.toml; a person confirms it in the IDE"),
    ))
}

/// The real path of a file, or of its directory and its name when the file does not exist yet.
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    if path.components().any(|component| matches!(component, Component::ParentDir)) {
        return Err(io::Error::other("`..` in the path"));
    }
    match fs::canonicalize(path) {
        Ok(real) => Ok(real),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(error);
            };
            Ok(fs::canonicalize(parent)?.join(name))
        }
        Err(error) => Err(error),
    }
}

/// What a function of the world that a third-party plugin calls needs (PL-14). Every function of every
/// imported interface has a row; the test `pl14_every_function_of_the_world_has_a_rule` reads the WIT files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// Nothing beyond the contribution or the number the call names being the plugin's own.
    Own,
    /// Nothing at all.
    Nothing,
    ReadFiles,
    WriteFiles,
    /// The program of the command is in `processes`; the project is trusted for a program inside it.
    Process,
    /// The host of the link or of the download is in `network`.
    Network,
    ReadClipboard,
    WriteClipboard,
    Secrets,
    /// Own commands and the commands of the core that only show something: nothing; others: `commands`.
    CommandOfOthers,
    /// Own settings and the core's: nothing; another plugin's: refused.
    SettingOfOthers,
    /// The interface stays closed to third-party plugins.
    BuiltInOnly,
}

/// `interface.function` → what it needs. Proposed new interfaces of 0.4.0 are at the end.
pub const RULES: &[(&str, Need)] = &[
    ("commands.execute", Need::CommandOfOthers),
    ("settings.get", Need::SettingOfOthers),
    ("tool-windows.refresh", Need::Own),
    ("tool-windows.show", Need::Own),
    ("tool-windows.toggle", Need::Own),
    ("tool-windows.select", Need::Own),
    ("project.root", Need::Nothing),
    ("project.read-directory", Need::ReadFiles),
    ("project.is-trusted", Need::Nothing),
    ("documents.open-documents", Need::ReadFiles),
    ("documents.active", Need::ReadFiles),
    ("documents.text", Need::ReadFiles),
    ("documents.read", Need::ReadFiles),
    ("documents.apply", Need::WriteFiles),
    ("documents.save", Need::WriteFiles),
    ("diagnostics.publish", Need::Own),
    ("search.add", Need::Own),
    ("status-bar.update", Need::Own),
    ("notifications.show", Need::Own),
    ("notifications.hide", Need::Own),
    ("background.start", Need::BuiltInOnly),
    ("background.sleep", Need::Nothing),
    ("background.finish-before-leaving", Need::BuiltInOnly),
    ("processes.start", Need::Process),
    ("processes.write", Need::Own),
    ("processes.close-input", Need::Own),
    ("processes.read", Need::Own),
    ("processes.kill", Need::Own),
    ("processes.finish-before-leaving", Need::Own),
    ("processes.resize", Need::Own),
    ("processes.foreground", Need::Own),
    ("downloads.fetch", Need::Network),
    ("downloads.find", Need::Own),
    ("native-views.open", Need::BuiltInOnly),
    ("native-views.close", Need::BuiltInOnly),
    ("vcs.set-statuses", Need::BuiltInOnly),
    ("vcs.bases-changed", Need::BuiltInOnly),
    ("vcs.watch", Need::BuiltInOnly),
    ("pick-lists.show", Need::Own),
    ("dialogs.ask-text", Need::Own),
    ("terminals.run", Need::Process),
    ("terminals.wait", Need::Own),
    ("terminals.stop", Need::Own),
    ("terminals.ended", Need::BuiltInOnly),
    ("system.open-url", Need::Network),
    // Proposed for 0.4.0.
    ("storage.get", Need::Own),
    ("storage.set", Need::Own),
    ("storage.keys", Need::Own),
    ("clipboard.read-text", Need::ReadClipboard),
    ("clipboard.write-text", Need::WriteClipboard),
    ("secrets.get", Need::Secrets),
    ("secrets.set", Need::Secrets),
    ("secrets.delete", Need::Secrets),
    ("dialogs.confirm", Need::Own),
    ("leaving.mark", Need::Own),
];
