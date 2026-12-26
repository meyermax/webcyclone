//! Which server runs (NAV-1, SEC-2): TypeScript 7 of the project when the project is trusted, otherwise the
//! pinned version that was downloaded; without either the user is asked. The person may want the pinned one, or name the
//! folder of another package (L2, docs/decisions/0210).
//!
//! In a repository of several packages it is the TypeScript of the package that the file in front is in: the nearest
//! `node_modules/typescript` above it. The server is one for the project, so it stays the one it started with.
//!
//! TypeScript 7 finds its program in the package of the platform, `@typescript/typescript-<platform>`, the
//! way Node resolves it from `node_modules/typescript` (`typescript/lib/getExePath.js`): next to it with npm,
//! Yarn and Bun, inside it when versions differ, in `node_modules/.pnpm` with pnpm. Only the project's own
//! `node_modules` is looked at: what is above the root is not the project.

use webcyclone_plugin_api::{errors::ApiError, project::EntryKind, values::Value};

use crate::{BUNDLED, EXECUTABLE, Kind, Lsp, MEMORY, NATIVE, PACKAGE_FOLDER, PINNED, WHICH};

/// In megabytes.
const LEAST_MEMORY: u32 = 256;

/// Which TypeScript the person wants.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// The one of the project, else the downloaded one.
    #[default]
    Project,
    Bundled,
    /// The one of the package in a folder: relative to the root or absolute.
    At(String),
}

/// Where the program of the server is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// The path relative to the root.
    Project(String),
    /// The absolute path.
    Downloaded(String),
    /// A program of the system or of the folder of a plugin, as it is started (a described server).
    System(String),
}

pub(crate) struct Program {
    pub(crate) path: String,
    pub(crate) arguments: Vec<String>,
    pub(crate) version: String,
    pub(crate) origin: Origin,
}

/// The arguments of TypeScript 7.
fn arguments() -> Vec<String> {
    vec!["--lsp".into(), "--stdio".into()]
}

impl Lsp {
    /// The server to run; `None` when there is none, and the user is told why.
    pub(crate) async fn program(&self) -> Result<Option<Program>, ApiError> {
        if let Some(server) = self.described() {
            return self.described_program(server).await;
        }
        let of_project = match &self.wanted_version() {
            Wanted::Project => self.of_project().await,
            Wanted::Bundled => None,
            Wanted::At(folder) => {
                let found = self.in_the_folder(folder).await;
                if found.is_none() {
                    self.tell_no_package(folder)?;
                }
                found
            }
        };
        // What the person named outside of the project is a program of the person.
        if let Some(program) = &of_project
            && program.path.starts_with('/')
        {
            return Ok(of_project);
        }
        if let Some(program) = &of_project
            && self.host.project.is_trusted()
        {
            return Ok(Some(Program {
                path: program.path.clone(),
                arguments: arguments(),
                version: program.version.clone(),
                origin: Origin::Project(program.path.clone()),
            }));
        }
        if NATIVE.is_some()
            && let Some(directory) = self.host.downloads.find(self.ids.package.clone()).await?
        {
            let path = format!("{directory}/package/lib/{EXECUTABLE}");
            return Ok(Some(Program {
                origin: Origin::Downloaded(path.clone()),
                arguments: arguments(),
                path,
                version: PINNED.into(),
            }));
        }
        let version = of_project.as_ref().map(|program| program.version.as_str());
        self.tell_missing(version)?;
        Ok(None)
    }

    /// What the settings say now.
    pub(crate) fn wanted_version(&self) -> Wanted {
        // Only the server of TypeScript has the settings: a described server says its own program.
        if !matches!(self.kind, Kind::TypeScript) {
            return Wanted::Project;
        }
        let text = |key: &str| match self.host.settings.get(key.into()) {
            Ok(Value::Text(text)) => text.trim().trim_end_matches('/').to_owned(),
            _ => String::new(),
        };
        let folder = text(PACKAGE_FOLDER);
        match (folder.is_empty(), text(WHICH) == BUNDLED) {
            (false, _) => Wanted::At(folder),
            (true, true) => Wanted::Bundled,
            (true, false) => Wanted::Project,
        }
    }

    /// How much memory the server is started with, in megabytes; `None`: nobody limits it.
    pub(crate) fn wanted_memory(&self) -> Option<u32> {
        if !matches!(self.kind, Kind::TypeScript) {
            return None;
        }
        match self.host.settings.get(MEMORY.into()) {
            Ok(Value::Integer(megabytes)) => {
                // Less than this is not enough to load the types of the language itself.
                let megabytes = u32::try_from(megabytes).ok().filter(|it| *it > 0)?;
                Some(megabytes.max(LEAST_MEMORY))
            }
            _ => None,
        }
    }

    /// TypeScript 7 of the project, whether it may run or not: of the nearest package above the file in front, else above
    /// another open one. Reads only what the project shows through the API; nothing of it runs here.
    async fn of_project(&self) -> Option<Program> {
        let active = self.host.documents.active().map(|active| active.path);
        let open = self.host.documents.open_documents().into_iter();
        let open = open.filter(|document| self.serves(&document.language));
        let mut open: Vec<String> = open.map(|document| document.path).collect();
        open.sort_by_key(|path| Some(path) != active.as_ref());
        let path = open.first().map_or("", String::as_str);
        for directory in directories_above(path) {
            let folder = join(directory, "node_modules/typescript");
            if self.version_in(&folder).await.is_some() {
                // The nearest one counts, also when it is an older one.
                return self.in_the_folder(&folder).await;
            }
        }
        None
    }

    /// The version of the package in a folder.
    async fn version_in(&self, folder: &str) -> Option<String> {
        let package = format!("{folder}/package.json");
        version_of(&self.host.documents.read(package).await.ok()?)
    }

    /// TypeScript 7 whose package `typescript` is in a folder, with the program that Node finds from there.
    async fn in_the_folder(&self, folder: &str) -> Option<Program> {
        let (platform, _) = NATIVE?;
        let version = self.version_in(folder).await?;
        let major: u32 = version.split('.').next()?.parse().ok()?;
        if major < 7 {
            // Through Node: not at this stage (docs/backlog.md).
            return None;
        }
        let name = format!("typescript-{platform}");
        let mut places = vec![format!("{folder}/node_modules/@typescript/{name}")];
        // `node_modules` of the folder, and of every directory above it.
        for directory in directories_above(folder) {
            if directory.ends_with("node_modules") {
                places.push(format!("{directory}/@typescript/{name}"));
                places.push(format!(
                    "{directory}/.pnpm/@typescript+{name}@{version}/node_modules/@typescript/{name}"
                ));
            } else {
                let modules = join(directory, "node_modules");
                places.push(format!("{modules}/@typescript/{name}"));
                places.push(format!(
                    "{modules}/.pnpm/@typescript+{name}@{version}/node_modules/@typescript/{name}"
                ));
            }
        }
        for place in places {
            if !self.has_program(&place).await {
                continue;
            }
            // The package of another version would answer for this one.
            if self.version_in(&place).await.as_ref() == Some(&version) {
                let path = format!("{place}/lib/{EXECUTABLE}");
                let origin = match path.starts_with('/') {
                    true => Origin::System(path.clone()),
                    false => Origin::Project(path.clone()),
                };
                return Some(Program {
                    path,
                    arguments: arguments(),
                    origin,
                    version,
                });
            }
        }
        None
    }

    /// Whether the package of the platform in a folder has its program. The project shows its own directories only: what
    /// is elsewhere is known by the package, and the start says the rest.
    async fn has_program(&self, place: &str) -> bool {
        if place.starts_with('/') {
            return true;
        }
        let entries = self.host.project.read_directory(format!("{place}/lib"));
        entries.await.is_ok_and(|entries| {
            let mut entries = entries.into_iter();
            entries.any(|entry| entry.name == EXECUTABLE && entry.kind == EntryKind::File)
        })
    }
}

/// The directories that a path is in, from the nearest one; the root of the project is empty.
pub(crate) fn directories_above(path: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(path);
    std::iter::from_fn(move || {
        let path = rest?;
        let above = path.rsplit_once('/').map_or("", |(above, _)| above);
        rest = (!above.is_empty()).then_some(above);
        Some(above)
    })
}

pub(crate) fn join(directory: &str, name: &str) -> String {
    match directory {
        "" => name.to_owned(),
        _ => format!("{directory}/{name}"),
    }
}

fn version_of(package: &str) -> Option<String> {
    let package: serde_json::Value = serde_json::from_str(package).ok()?;
    package.get("version")?.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LG-008: from the nearest directory to the root of the project; of an absolute path not further than its first one.
    #[test]
    fn l2_lg008_the_directories_above_a_file() {
        let above = |path| directories_above(path).collect::<Vec<_>>();
        assert_eq!(
            above("packages/a/src/x.ts"),
            ["packages/a/src", "packages/a", "packages", ""]
        );
        assert_eq!(above("x.ts"), [""]);
        assert_eq!(above(""), [""]);
        assert_eq!(above("/opt/ts/typescript"), ["/opt/ts", "/opt", ""]);
        assert_eq!(join("", "a"), "a");
    }
}
