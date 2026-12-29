//! What a person allows a third-party plugin, one thing at a time (PL-14, PL-15, docs/decisions/0078): the form
//! that the file of the grants keeps, that the question to the person lists, and the checks of a call that need
//! no disk — a program, a host, a command.

use std::{collections::BTreeSet, fmt};

use sha2::{Digest as _, Sha256};

use crate::{
    api::{
        errors::ApiError,
        manifest::{ClipboardAccess, FileScope, Permissions},
    },
    error::ErrorCode,
};

/// One thing a third-party plugin may do.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Permission {
    ReadFiles(Scope),
    WriteFiles(Scope),
    /// A host, or `*.` and a domain for its subdomains.
    Network(String),
    /// A program as `process-command.program` writes it.
    Process(String),
    ReadClipboard,
    WriteClipboard,
    /// Its own secrets in the keychain of the system.
    Secrets,
    /// A command of another plugin or of the core.
    Command(String),
}

/// Where files are, see `manifest.file-scope`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// The open project, by its real root.
    Project,
    /// As written: an absolute path or one that starts with `~/`.
    Path(String),
}

impl Permission {
    /// Every one that `permissions` names.
    pub fn all(permissions: &Permissions) -> BTreeSet<Permission> {
        let mut all = BTreeSet::new();
        let scope = |scope: &FileScope| match scope {
            FileScope::Project => Scope::Project,
            FileScope::Path(path) => Scope::Path(path.clone()),
        };
        all.extend(
            permissions
                .files
                .read
                .iter()
                .map(scope)
                .map(Self::ReadFiles),
        );
        all.extend(
            permissions
                .files
                .write
                .iter()
                .map(scope)
                .map(Self::WriteFiles),
        );
        all.extend(permissions.network.iter().cloned().map(Self::Network));
        all.extend(permissions.processes.iter().cloned().map(Self::Process));
        all.extend(permissions.clipboard.iter().map(|access| match access {
            ClipboardAccess::Read => Self::ReadClipboard,
            ClipboardAccess::Write => Self::WriteClipboard,
        }));
        if permissions.secrets {
            all.insert(Self::Secrets);
        }
        all.extend(permissions.commands.iter().cloned().map(Self::Command));
        all
    }

    /// The record of the contract with these.
    pub fn permissions<'a>(all: impl IntoIterator<Item = &'a Permission>) -> Permissions {
        let mut permissions = Permissions::default();
        let scope = |scope: &Scope| match scope {
            Scope::Project => FileScope::Project,
            Scope::Path(path) => FileScope::Path(path.clone()),
        };
        for permission in all {
            match permission {
                Self::ReadFiles(s) => permissions.files.read.push(scope(s)),
                Self::WriteFiles(s) => permissions.files.write.push(scope(s)),
                Self::Network(host) => permissions.network.push(host.clone()),
                Self::Process(program) => permissions.processes.push(program.clone()),
                Self::ReadClipboard => permissions.clipboard.push(ClipboardAccess::Read),
                Self::WriteClipboard => permissions.clipboard.push(ClipboardAccess::Write),
                Self::Secrets => permissions.secrets = true,
                Self::Command(command) => permissions.commands.push(command.clone()),
            }
        }
        permissions
    }

    /// The form of [`fmt::Display`] back; `None` for what is not one.
    pub fn parse(text: &str) -> Option<Self> {
        let scope = |rest: &str| match rest {
            "project" => Some(Scope::Project),
            "" => None,
            path => Some(Scope::Path(path.to_owned())),
        };
        let some = |rest: &str| (!rest.is_empty()).then(|| rest.to_owned());
        match text.split_once(':') {
            Some(("files.read", rest)) => scope(rest).map(Self::ReadFiles),
            Some(("files.write", rest)) => scope(rest).map(Self::WriteFiles),
            Some(("network", host)) => some(host).map(Self::Network),
            Some(("processes", program)) => some(program).map(Self::Process),
            Some(("commands", command)) => some(command).map(Self::Command),
            None if text == "clipboard.read" => Some(Self::ReadClipboard),
            None if text == "clipboard.write" => Some(Self::WriteClipboard),
            None if text == "secrets" => Some(Self::Secrets),
            _ => None,
        }
    }

    /// What a person is warned about (PL-15, docs/decisions/0084): any program — it runs whatever the plugin
    /// passes to it in its arguments, `git -c alias.x=!sh` and `env sh` alike —, files outside of the project,
    /// writing files, secrets, the clipboard written — what a person pastes next is what the plugin chose — and a
    /// command of another plugin, which acts with the rights of that one.
    pub fn is_dangerous(&self) -> bool {
        match self {
            Self::Process(_)
            | Self::ReadFiles(Scope::Path(_))
            | Self::WriteFiles(_)
            | Self::Secrets
            | Self::WriteClipboard
            | Self::Command(_) => true,
            Self::ReadFiles(Scope::Project) | Self::Network(_) | Self::ReadClipboard => false,
        }
    }

    /// Whether `granted` gives this one: writing files gives reading them.
    pub fn is_in(&self, granted: &BTreeSet<Permission>) -> bool {
        match self {
            Self::ReadFiles(scope) => {
                granted.contains(self) || granted.contains(&Self::WriteFiles(scope.clone()))
            }
            _ => granted.contains(self),
        }
    }
}

impl fmt::Display for Permission {
    /// One line, stable: the file of the grants keeps it, the fingerprint of a request hashes it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scope = |scope: &Scope| match scope {
            Scope::Project => "project".to_owned(),
            Scope::Path(path) => path.clone(),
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

/// SHA-256 of the sorted lines of a request, in hex: whether it is the one a person refused.
pub fn fingerprint(requested: &BTreeSet<Permission>) -> String {
    let mut hash = Sha256::new();
    for permission in requested {
        hash.update(permission.to_string().as_bytes());
        hash.update(b"\n");
    }
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// What `permissions` gives and the plugin still asks for: what it runs with. Writing a place gives reading it.
pub fn granted_of(requested: &Permissions, granted: &BTreeSet<Permission>) -> Permissions {
    let requested = Permission::all(requested);
    let kept: Vec<Permission> = requested
        .into_iter()
        .filter(|permission| permission.is_in(granted))
        .collect();
    Permission::permissions(&kept)
}

/// Whether the program is one that `processes` names, compared as written.
pub fn allows_program(granted: &Permissions, program: &str) -> bool {
    granted.processes.iter().any(|named| named == program)
}

/// Whether the command is one that `commands` names.
pub fn allows_command(granted: &Permissions, command: &str) -> bool {
    granted.commands.iter().any(|named| named == command)
}

/// The host of a link with a scheme, in lower case, without the user and the port: `https://u@A.example:8080/x`
/// → `a.example`. `None` when it has no host, such as `mailto:`, or one that others may read otherwise: a browser takes a
/// `\` for a `/`, so `https://a.example\@b.example` goes to `a.example`.
pub fn host_of(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('\\') {
        return None;
    }
    let host = authority.rsplit('@').next().unwrap_or_default();
    let (host, is_address) = match host.strip_prefix('[') {
        // An address of IPv6.
        Some(inside) => (inside.split(']').next().unwrap_or_default(), true),
        None => (host.split(':').next().unwrap_or_default(), false),
    };
    let is_of_a_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '.' | '_');
    let is_of_an_address = |c: char| c.is_ascii_hexdigit() || matches!(c, ':' | '.');
    let is_read = host.chars().all(|c| match is_address {
        true => is_of_an_address(c),
        false => is_of_a_name(c),
    });
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    (is_read && !host.is_empty()).then_some(host)
}

/// Whether `network` names the host: as it is, or `*.domain` for its subdomains (not the domain itself).
pub fn allows_host(granted: &Permissions, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    granted.network.iter().any(|named| {
        let named = named.to_ascii_lowercase();
        match named.strip_prefix("*.") {
            Some(domain) => host
                .strip_suffix(domain)
                .is_some_and(|sub| sub.len() > 1 && sub.ends_with('.')),
            None => named == host,
        }
    })
}

/// The line of `plugin.toml` that asks for a permission, for the `fix` of an error.
pub fn line_of(permission: &Permission) -> String {
    let scope = |scope: &Scope| match scope {
        Scope::Project => "\"project\"".to_owned(),
        Scope::Path(path) => format!("{{ path = \"{path}\" }}"),
    };
    match permission {
        Permission::ReadFiles(s) => format!("files = {{ read = [{}] }}", scope(s)),
        Permission::WriteFiles(s) => format!("files = {{ write = [{}] }}", scope(s)),
        Permission::Network(host) => format!("network = [\"{host}\"]"),
        Permission::Process(program) => format!("processes = [\"{program}\"]"),
        Permission::ReadClipboard => "clipboard = [\"read\"]".to_owned(),
        Permission::WriteClipboard => "clipboard = [\"write\"]".to_owned(),
        Permission::Secrets => "secrets = true".to_owned(),
        Permission::Command(command) => format!("commands = [\"{command}\"]"),
    }
}

/// `permissions.not-granted`: the plugin may not do this. `needed` is the permission that would allow it, if one
/// does; `asked` says whether the manifest asks for it already (a person has not allowed it) or not.
pub fn not_granted(
    plugin: &str,
    function: &str,
    named: &str,
    message: &str,
    needed: Option<&Permission>,
    asked: bool,
) -> ApiError {
    let place = match named {
        "" => format!("plugin {plugin}, {function}"),
        named => format!("plugin {plugin}, {function}, {named}"),
    };
    let (expected, fix) = match needed {
        Some(needed) => (
            format!("the permission {needed}"),
            match asked {
                true => "plugin.toml asks for it and a person has not allowed it: they answer in the window \
                         of the plugin's permissions"
                    .to_owned(),
                false => format!(
                    "add `{}` under `[permissions]` in plugin.toml; a person confirms it in WebCyclone",
                    line_of(needed)
                ),
            },
        ),
        None => (
            "a function that is open to third-party plugins".to_owned(),
            "no permission allows it to a third-party plugin".to_owned(),
        ),
    };
    ErrorCode::PermissionsNotGranted.error(
        place,
        format!("the plugin {plugin} may not {message}"),
        expected,
        fix,
    )
}
