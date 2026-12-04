//! Which server runs (NAV-1, SEC-2): TypeScript 7 of the project when the project is trusted, otherwise the
//! pinned version that was downloaded; without either the user is asked.
//!
//! TypeScript 7 finds its program in the package of the platform, `@typescript/typescript-<platform>`, the
//! way Node resolves it from `node_modules/typescript` (`typescript/lib/getExePath.js`): next to it with npm,
//! Yarn and Bun, inside it when versions differ, in `node_modules/.pnpm` with pnpm. Only the project's own
//! `node_modules` is looked at: what is above the root is not the project.

use serde_json::Value;
use webcyclone_plugin_api::{errors::ApiError, project::EntryKind};

use crate::{EXECUTABLE, Lsp, NATIVE, PINNED};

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
        let of_project = self.of_project().await;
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

    /// TypeScript 7 in `node_modules` of the project, whether it may run or not. Reads only what the
    /// project shows through the API; nothing of it runs here.
    async fn of_project(&self) -> Option<Program> {
        let (platform, _) = NATIVE?;
        let package = self
            .host
            .documents
            .read("node_modules/typescript/package.json".into())
            .await
            .ok()?;
        let version = version_of(&package)?;
        let major: u32 = version.split('.').next()?.parse().ok()?;
        if major < 7 {
            // Through Node: not at this stage (docs/backlog.md).
            return None;
        }
        let name = format!("typescript-{platform}");
        let places = [
            format!("node_modules/typescript/node_modules/@typescript/{name}"),
            format!("node_modules/@typescript/{name}"),
            format!(
                "node_modules/.pnpm/@typescript+{name}@{version}/node_modules/@typescript/{name}"
            ),
        ];
        for place in places {
            let entries = self
                .host
                .project
                .read_directory(format!("{place}/lib"))
                .await;
            let has_program = entries.is_ok_and(|entries| {
                let mut entries = entries.into_iter();
                entries.any(|entry| entry.name == EXECUTABLE && entry.kind == EntryKind::File)
            });
            if !has_program {
                continue;
            }
            let package = self
                .host
                .documents
                .read(format!("{place}/package.json"))
                .await;
            // The package of another version would answer for this one.
            if package
                .ok()
                .and_then(|package| version_of(&package))
                .as_deref()
                == Some(&version)
            {
                return Some(Program {
                    path: format!("{place}/lib/{EXECUTABLE}"),
                    arguments: arguments(),
                    origin: Origin::Project(format!("{place}/lib/{EXECUTABLE}")),
                    version,
                });
            }
        }
        None
    }
}

fn version_of(package: &str) -> Option<String> {
    let package: Value = serde_json::from_str(package).ok()?;
    package.get("version")?.as_str().map(str::to_owned)
}
