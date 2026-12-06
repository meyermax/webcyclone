//! `docs.*`: the documentation for agents, `docs/agent` in the binary (plan of stage 5, decision 4;
//! docs/decisions/0100). The resources of MCP give the same pages; [`crate::documentation`] has them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::{
    table::{Example, Kind, Limits, MIB, Runs, Scope, Source, methods},
    types::Nothing,
};

/// The pages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DocsListAnswer {
    /// In the order of reading: the overview first.
    pub pages: Vec<DocPage>,
}

/// A page of the documentation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DocPage {
    /// What `docs.get` takes, from the root of the documentation: `README.md`, `recipes/first-command.md`.
    pub path: String,
    /// Its first heading.
    pub title: String,
    /// What it is about: the first sentence of the page, on one line.
    pub about: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocsGetInput {
    /// A path from `docs.list`, or the file of a plugin a page links, from the root of the documentation. Without
    /// it: `README.md`, the overview.
    #[serde(default)]
    pub path: Option<String>,
}

/// A page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DocsGetAnswer {
    pub path: String,
    /// Its text: Markdown for a page.
    pub text: String,
}

methods! {
    DocsList(Nothing) -> DocsListAnswer {
        name: "docs.list",
        summary: "The pages of the documentation for agents.",
        text: "The overview, a page for each extension point of plugins with a minimal working plugin, recipes, the \
               list of the error codes, what is closed to an agent and the reference of these methods: each page \
               with its path, its title and a line about it, the overview first, then in the order the pages link \
               each other. Read `README.md` first with `docs.get`. The same pages are the resources of MCP of the \
               bridge.",
        kind: Kind::Read(&[Source::Documentation]),
        scope: Scope::Application,
        runs: Runs::Server,
        limits: Limits::SMALL,
        example: Example {
            input: "{}",
            output: r#"{"pages":[{"path":"README.md","title":"WebCyclone for agents","about":"What an agent can do with a running WebCyclone and how."},{"path":"methods.md","title":"Methods of the control API <API_VERSION>","about":"Each method is a request of JSON-RPC 2.0 on the socket of WebCyclone, a tool of MCP with the same name (`webcyclone ctl mcp`) and a command, `webcyclone ctl <method>`."}]}"#,
        },
        errors: &[],
        since: "0.1.0",
    }

    DocsGet(DocsGetInput) -> DocsGetAnswer {
        name: "docs.get",
        summary: "A page of the documentation for agents.",
        text: "The same text as the resource of MCP `webcyclone://docs/<path>`: a page, or a file of a plugin a page \
               shows. Paths are from the root of the documentation: a link `../errors.md` of a page in `recipes/` \
               is `errors.md`. A path with `..`, `.`, `\\` or a leading `/` is `control.invalid-params`; a path the \
               documentation does not have is `docs.not-found` with the nearest paths. The documentation is part of \
               this build: nothing is read from the disk.",
        kind: Kind::Read(&[Source::Documentation]),
        scope: Scope::Application,
        runs: Runs::Server,
        limits: Limits { output: 4 * MIB, ..Limits::SMALL },
        example: Example {
            input: r#"{"path":"README.md"}"#,
            output: r##"{"path":"README.md","text":"# WebCyclone for agents\n"}"##,
        },
        errors: &[ErrorCode::DocsNotFound],
        since: "0.1.0",
    }
}
