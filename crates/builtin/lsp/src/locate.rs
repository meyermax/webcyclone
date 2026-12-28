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

use crate::{
    BUNDLED, EXECUTABLE, Kind, Lsp, MEMORY, NATIVE, PACKAGE_FOLDER, PINNED, WHICH, tsserver,
};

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
    /// Of TypeScript 5 and 6 the folder with its scripts, absolute: `path` is Node.js then.
    pub(crate) library: Option<String>,
    /// The version of the project, when this one answers in its place.
    pub(crate) instead_of: Option<String>,
}

impl Program {
    /// A program that speaks as a language server.
    pub(crate) fn new(
        path: String,
        arguments: Vec<String>,
        version: String,
        origin: Origin,
    ) -> Self {
        Self {
            path,
            arguments,
            version,
            origin,
            library: None,
            instead_of: None,
        }
    }

    /// The compiler of the same version: the program and what comes before its own arguments.
    pub(crate) fn compiler(&self) -> (&str, Option<String>) {
        let script = self.library.as_ref();
        (
            &self.path,
            script.map(|library| format!("{library}/tsc.js")),
        )
    }
}

/// The arguments of TypeScript 7.
fn arguments() -> Vec<String> {
    vec!["--lsp".into(), "--stdio".into()]
}

/// The arguments of TypeScript 5 and 6. It does not download types from npm by itself, and says what is wrong only when it is
/// asked. The plugins that `tsconfig.json` names are code of the project.
fn arguments_of_the_old(library: &str, is_trusted: bool) -> Vec<String> {
    let mut arguments = vec![
        format!("{library}/{TSSERVER}"),
        "--disableAutomaticTypingAcquisition".into(),
        "--noGetErrOnBackgroundUpdate".into(),
        "--useInferredProjectPerProjectRoot".into(),
    ];
    if is_trusted {
        arguments.push("--allowLocalPluginLoads".into());
    }
    arguments
}

/// The script of the server of TypeScript 5 and 6 in the folder `lib` of its package.
const TSSERVER: &str = "tsserver.js";
/// Node.js that runs the files of the project (R18).
const OF_THE_RUNS: &str = "runs.node";

impl Lsp {
    /// The server to run; `None` when there is none, and the user is told why.
    pub(crate) async fn program(&self) -> Result<Option<Program>, ApiError> {
        if let Some(server) = self.described() {
            return self.described_program(server).await;
        }
        let mut version = None;
        let mut of_project = match &self.wanted_version() {
            Wanted::Project => {
                let (nearest, found) = self.of_project().await;
                version = nearest;
                found
            }
            Wanted::Bundled => None,
            Wanted::At(folder) => {
                let found = self.in_the_folder(folder).await;
                if found.is_none() {
                    self.tell_no_package(folder)?;
                }
                found
            }
        };
        let is_trusted = self.host.project.is_trusted();
        if let Some(program) = of_project.take_if(|program| !self.may_run(program, is_trusted)) {
            version = Some(program.version);
        }
        if of_project.is_some() {
            return Ok(of_project);
        }
        // An older one speaks another language than TypeScript 7: the person sees that the answers may differ.
        let instead_of = version.clone();
        let instead_of = instead_of.filter(|version| tsserver::numbers(version)[0] < 7);
        if NATIVE.is_some()
            && let Some(directory) = self.host.downloads.find(self.ids.package.clone()).await?
        {
            let path = format!("{directory}/package/lib/{EXECUTABLE}");
            let origin = Origin::Downloaded(path.clone());
            return Ok(Some(Program {
                instead_of,
                ..Program::new(path, arguments(), PINNED.into(), origin)
            }));
        }
        // Trust is the way to the one of the project, unless it is there and lacks something else.
        self.tell_missing(version.as_deref().filter(|_| !is_trusted))?;
        Ok(None)
    }

    /// TypeScript of the nearest package above a file, if it may run; `None`: the one that answers for the whole project does.
    pub(crate) async fn program_for(&self, path: &str) -> Option<Program> {
        if self.wanted_version() != Wanted::Project {
            return None;
        }
        let is_trusted = self.host.project.is_trusted();
        let (_, found) = self.nearest(path).await;
        found.filter(|program| self.may_run(program, is_trusted))
    }

    /// Whether a program may run now. What the person named outside of the project is a program of the person.
    fn may_run(&self, program: &Program, is_trusted: bool) -> bool {
        if !is_trusted && !matches!(program.origin, Origin::System(_)) {
            return false;
        }
        let is_missing = |(node, is_missing): &(String, bool)| *is_missing && *node == program.path;
        program.library.is_none() || !self.state().node.as_ref().is_some_and(is_missing)
    }

    /// Node.js for TypeScript of the project: the one for the tools, else the one that runs its files (R18), else the first
    /// one in `PATH`. Bun and Deno are no Node.js.
    pub(crate) fn node_of_the_project(&self) -> String {
        let named = |key| self.text_setting(key);
        let of_the_runs = || {
            let named = named(OF_THE_RUNS)?;
            let name = named.rsplit(['/', '\\']).next().unwrap_or_default();
            name.starts_with("node").then_some(named)
        };
        let node = named(crate::prettier::NODE).or_else(of_the_runs);
        node.unwrap_or_else(|| "node".to_owned())
    }

    /// Another Node.js is chosen than the one that TypeScript of the project was started with.
    pub(crate) fn has_another_node(&self) -> bool {
        let known = self.state().node.as_ref().map(|(node, _)| node.clone());
        known.is_some_and(|node| node != self.node_of_the_project())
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

    /// TypeScript of the project, whether it may run or not: of the nearest package above the file in front, else above
    /// another open one; and its version, also when it is too old to be asked. Reads only what the project shows through the
    /// API; nothing of it runs here.
    async fn of_project(&self) -> (Option<String>, Option<Program>) {
        let active = self.host.documents.active().map(|active| active.path);
        let open = self.host.documents.open_documents().into_iter();
        let open = open.filter(|document| self.serves_document(document));
        let mut open: Vec<String> = open.map(|document| document.path).collect();
        open.sort_by_key(|path| Some(path) != active.as_ref());
        self.nearest(open.first().map_or("", String::as_str)).await
    }

    async fn nearest(&self, path: &str) -> (Option<String>, Option<Program>) {
        for directory in directories_above(path) {
            let folder = join(directory, "node_modules/typescript");
            if let Some(version) = self.version_in(&folder).await {
                // The nearest one counts, also when it is an older one.
                return (Some(version), self.in_the_folder(&folder).await);
            }
        }
        (None, None)
    }

    /// The version of the package in a folder.
    pub(crate) async fn version_in(&self, folder: &str) -> Option<String> {
        let package = format!("{folder}/package.json");
        version_of(&self.host.documents.read(package).await.ok()?)
    }

    /// TypeScript 5 or 6 whose package is in a folder, with Node.js that runs it.
    async fn old_one(&self, folder: &str, version: String) -> Option<Program> {
        if !self.has(&format!("{folder}/lib"), TSSERVER).await {
            return None;
        }
        let script = format!("{folder}/lib/{TSSERVER}");
        let origin = match folder.starts_with('/') {
            true => Origin::System(script),
            false => Origin::Project(script),
        };
        let library = format!("{}/lib", self.absolute(folder).await);
        let arguments = arguments_of_the_old(&library, self.host.project.is_trusted());
        Some(Program {
            library: Some(library),
            ..Program::new(self.node_of_the_project(), arguments, version, origin)
        })
    }

    /// TypeScript whose package `typescript` is in a folder. Of TypeScript 7 it is the program that Node finds from there.
    async fn in_the_folder(&self, folder: &str) -> Option<Program> {
        let version = self.version_in(folder).await?;
        let numbers = tsserver::numbers(&version);
        if numbers[0] < 7 {
            let is_known = numbers >= tsserver::OLDEST;
            return match is_known {
                true => self.old_one(folder, version).await,
                false => None,
            };
        }
        let (platform, _) = NATIVE?;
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
            if !self.has(&format!("{place}/lib"), EXECUTABLE).await {
                continue;
            }
            // The package of another version would answer for this one.
            if self.version_in(&place).await.as_ref() == Some(&version) {
                let path = format!("{place}/lib/{EXECUTABLE}");
                let origin = match path.starts_with('/') {
                    true => Origin::System(path.clone()),
                    false => Origin::Project(path.clone()),
                };
                return Some(Program::new(path, arguments(), version, origin));
            }
        }
        None
    }

    /// Whether a folder of a package has a file. The project shows its own directories only: what is elsewhere is known by
    /// the package, and the start says the rest.
    async fn has(&self, folder: &str, name: &str) -> bool {
        if folder.starts_with('/') {
            return true;
        }
        let entries = self.host.project.read_directory(folder.to_owned());
        entries.await.is_ok_and(|entries| {
            let mut entries = entries.into_iter();
            entries.any(|entry| entry.name == name && entry.kind == EntryKind::File)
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
