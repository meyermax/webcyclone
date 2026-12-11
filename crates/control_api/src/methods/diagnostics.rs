//! `diagnostics.*`: what the language providers of a project published about its files (AG-2;
//! `core::DiagnosticsStore`, `diagnostics.wit`).

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    errors::invalid_params,
    table::{Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, Spec, methods},
    types::Range,
};

/// The diagnostics given when `limit` is not.
pub const DEFAULT_LIMIT: u32 = 1000;
/// The most `limit` may be.
pub const MOST_LIMIT: u32 = 10_000;

impl DiagnosticsListInput {
    /// How many diagnostics to give at most: `limit`, which is 1 to [`MOST_LIMIT`].
    pub fn limit(&self) -> Result<usize, ApiError> {
        match self.limit.unwrap_or(DEFAULT_LIMIT) {
            limit @ 1..=MOST_LIMIT => Ok(limit as usize),
            limit => Err(invalid_params(
                <DiagnosticsList as Spec>::METHOD.name,
                format!("`limit` is {limit}, not 1 to {MOST_LIMIT}"),
            )),
        }
    }

    /// The least severe diagnostic to give.
    pub fn severity(&self) -> Severity {
        self.severity.unwrap_or(Severity::Hint)
    }
}

/// The refusals of `diagnostics.list`, in the words of the control API.
pub mod refusals {
    use super::{ApiError, ErrorCode};

    /// `path` names a file outside of the project.
    pub fn outside_root(path: &str) -> ApiError {
        ErrorCode::ProjectOutsideRoot.error(
            format!("diagnostics.list, params.path {path:?}"),
            "the file is outside of the root of the project",
            "a file of the project, relative to its root or absolute inside it",
            "name a file of the project, or leave `path` out for every file",
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticsListInput {
    /// Only this file: relative to the root of the project, or absolute. Without it: every file.
    #[serde(default)]
    pub path: Option<String>,
    /// The least severe to give: `error` gives errors only. Without it: `hint`, everything.
    #[serde(default)]
    pub severity: Option<Severity>,
    /// At most this many diagnostics, the files in the order of their paths: 1000 without it, at most 10000.
    #[serde(default)]
    #[schemars(range(min = 1, max = 10000))]
    pub limit: Option<u32>,
}

/// How bad a diagnostic is, the worst first.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    Error,
    Warning,
    Information,
    /// Shown in the editor only.
    Hint,
}

/// The diagnostics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiagnosticsListAnswer {
    /// By path, then by provider.
    pub files: Vec<FileDiagnostics>,
    /// There were more: `limit`, or the size of the answer, cut the list.
    pub truncated: bool,
}

/// What one provider published about one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileDiagnostics {
    pub path: String,
    /// The id of the language provider that published them.
    pub provider: String,
    /// The version of the open document the ranges belong to; absent when they are about the file on the disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    pub diagnostics: Vec<Diagnostic>,
}

/// A diagnostic.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Diagnostic {
    pub range: Range,
    pub severity: Severity,
    /// In the language of the provider.
    pub message: String,
    /// `2304`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Who found it: `ts`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// `unnecessary` (faded), `deprecated` (struck out).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<Tag>,
    /// Other places that explain it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Related>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Tag {
    Unnecessary,
    Deprecated,
}

/// A place that explains a diagnostic.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Related {
    pub path: String,
    pub range: Range,
    pub message: String,
}

methods! {
    DiagnosticsList(DiagnosticsListInput) -> DiagnosticsListAnswer {
        name: "diagnostics.list",
        summary: "The diagnostics the language providers of a project published: errors, warnings, hints.",
        text: "What the window Problems and the editor show, by file and provider, the ranges in lines and UTF-16 \
               code units from zero of the version of the document named (`version`; without it, of the file on the \
               disk). A file with nothing to say is not listed. The files of the project only: what a provider \
               published about a file outside of its root, or behind a link of the project that leads out of it, is \
               not given, and such a `path` is `project.outside-root`. `limit` is 1 to 10000; `truncated` says that \
               it, or the size of the answer (16 MiB), cut the list: narrow it with `path` or `severity`. The \
               diagnostics of a plugin under development appear when its provider publishes them for an open \
               document. Language servers start one at a time in WebCyclone, and by themselves only for a project on \
               the screen: the call starts the ones of its project that wait and gives what they say once their start \
               is over, waiting up to 4 s; if it is not over by then, or while the documents of a project of the last \
               run are opening again, the call is `project.opening`: call again in a moment. Reading changes nothing \
               else.",
        kind: Kind::Read(&[Source::Diagnostics]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 16 * MIB, time: Duration::from_secs(5) },
        example: Example {
            input: r#"{"path":"src/cart.ts","severity":"warning"}"#,
            output: r#"{"files":[{"path":"src/cart.ts","provider":"lsp-typescript.diagnostics","version":17,"diagnostics":[{"range":{"start":{"line":3,"character":6},"end":{"line":3,"character":11}},"severity":"error","message":"Cannot find name 'totl'.","code":"2304","source":"ts"}]}],"truncated":false}"#,
        },
        errors: &[
            ErrorCode::ProjectOutsideRoot,
            ErrorCode::ProjectInvalidPath,
            ErrorCode::ProjectOpening,
        ],
        since: "0.1.0",
    }
}
