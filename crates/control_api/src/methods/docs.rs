//! `docs.*`: the documentation for agents, `docs/agent` in the binary (plan of stage 5, decision 4). The resources
//! of MCP give the same pages.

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
    /// What `docs.get` takes: `index.md`, `methods.md`.
    pub path: String,
    /// Its first heading.
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocsGetInput {
    /// A path from `docs.list`. Without it: `index.md`, the overview.
    #[serde(default)]
    pub path: Option<String>,
}

/// A page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DocsGetAnswer {
    pub path: String,
    /// Its Markdown.
    pub text: String,
}

methods! {
    DocsList(Nothing) -> DocsListAnswer {
        name: "docs.list",
        summary: "The pages of the documentation for agents.",
        text: "The overview, a page for each extension point of plugins with a minimal working plugin, recipes, the \
               list of the error codes and the reference of these methods. Read `index.md` first with `docs.get`.",
        kind: Kind::Read(&[Source::Documentation]),
        scope: Scope::Application,
        runs: Runs::Server,
        limits: Limits::SMALL,
        example: Example {
            input: "{}",
            output: r#"{"pages":[{"path":"index.md","title":"WebCyclone for agents"},{"path":"methods.md","title":"Methods of the control API"}]}"#,
        },
        errors: &[],
        since: "0.1.0",
    }

    DocsGet(DocsGetInput) -> DocsGetAnswer {
        name: "docs.get",
        summary: "A page of the documentation for agents.",
        text: "The same text as the file in `docs/agent` and the resource of MCP with that path. An unknown path is \
               `docs.not-found` with the list of the pages.",
        kind: Kind::Read(&[Source::Documentation]),
        scope: Scope::Application,
        runs: Runs::Server,
        limits: Limits { output: 4 * MIB, ..Limits::SMALL },
        example: Example {
            input: r#"{"path":"index.md"}"#,
            output: r##"{"path":"index.md","text":"# WebCyclone for agents\n"}"##,
        },
        errors: &[ErrorCode::DocsNotFound],
        since: "0.1.0",
    }
}
