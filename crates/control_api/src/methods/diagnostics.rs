//! `diagnostics.*`: what the language providers of a project published about its files (AG-2;
//! `core::DiagnosticsStore`, `diagnostics.wit`).

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    table::{Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods},
    types::Range,
};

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
    /// There were more than `limit`.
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
               columns from zero of the version of the document named. A file with nothing to say is not listed. \
               `truncated` says that `limit` cut the list: narrow it with `path` or `severity`. The diagnostics of a \
               plugin under development appear when its provider publishes them for an open document.",
        kind: Kind::Read(&[Source::Diagnostics]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 16 * MIB, time: Duration::from_secs(5) },
        example: Example {
            input: r#"{"path":"src/cart.ts","severity":"warning"}"#,
            output: r#"{"files":[{"path":"src/cart.ts","provider":"lsp-typescript.diagnostics","version":17,"diagnostics":[{"range":{"start":{"line":3,"character":6},"end":{"line":3,"character":11}},"severity":"error","message":"Cannot find name 'totl'.","code":"2304","source":"ts"}]}],"truncated":false}"#,
        },
        errors: &[],
        since: "0.1.0",
    }
}
