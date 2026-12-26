//! `search.*`: what a search source of a third-party plugin gives Search Everywhere and Find in Files (AG-2, review B
//! of stage 5, finding A3; decision of the owner 0106, question 5; docs/decisions/0107). The source is asked as the
//! palette asks it — the same call of `search-handler`, the same limit of results, the same cut of long labels, the
//! results in the order the palette shows them — and what choosing a result would open is given as data: nothing is
//! opened or run. The code the search makes run is a call of the agent (docs/decisions/0102).

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::{
    methods::tool_windows::Span,
    table::{Example, KIB, Kind, Limits, Runs, Scope, Source, methods},
    types::{Error, Range, Value},
};

/// The results a search asks for when `limit` is not given: what a tab of one kind of Search Everywhere asks.
pub const DEFAULT_LIMIT: u32 = 100;
/// How long a search waits for the source to end when `seconds` is not given.
pub const DEFAULT_SECONDS: u32 = 10;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchResultsInput {
    /// The id of the search source: `id` of its `[[search-source]]`, such as `acme.scripts.find`.
    pub source: String,
    /// What the person would type: not empty — for a source of the kind `text` it may be spaces.
    pub text: String,
    /// How many results the source is asked for, 1 to 100: 100 without it, as on the tab of its kind; the tab "All"
    /// asks 8.
    #[serde(default)]
    #[schemars(range(min = 1, max = 100))]
    pub limit: Option<u32>,
    /// How long the code of the source may search, 1 to 60 seconds: 10 without it. A source that has not ended by
    /// then is cancelled, and the answer has what it gave, with `ended: false`.
    #[serde(default)]
    #[schemars(range(min = 1, max = 60))]
    pub seconds: Option<u32>,
    /// For a source of the kind `text`, as Find in Files asks: only inside this directory of the project.
    #[serde(default)]
    pub directory: Option<String>,
    #[serde(default)]
    pub match_case: Option<bool>,
    #[serde(default)]
    pub whole_word: Option<bool>,
    #[serde(default)]
    pub regular_expression: Option<bool>,
    /// Masks of file names, such as `*.ts`; one that starts with `!` leaves files out.
    #[serde(default)]
    pub files: Option<Vec<String>>,
}

impl SearchResultsInput {
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(DEFAULT_LIMIT)
    }

    pub fn seconds(&self) -> u32 {
        self.seconds.unwrap_or(DEFAULT_SECONDS)
    }
}

/// What the source found, as the palette shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SearchResultsAnswer {
    pub source: String,
    /// The id of the plugin of the source.
    pub plugin: String,
    /// The `kind` of the source: the tab of Search Everywhere that shows it, or Find in Files for `text`.
    pub kind: SearchKind,
    /// The bigger `rank` first; of equal ones, the one the source added first.
    pub results: Vec<SearchResult>,
    /// The source ended within `seconds`.
    pub ended: bool,
    /// Why the source did not find everything: the error it ended with, which the palette notes under the results. Not
    /// `error`: a refusal of `ctl` is an object with `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_error: Option<Error>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SearchKind {
    Files,
    Symbols,
    Actions,
    Text,
}

/// One result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SearchResult {
    /// Of more than 500 UTF-16 code units a part around the first match, the rest `…`.
    pub label: String,
    /// The parts of `label` that match, in UTF-16 code units.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matches: Vec<Span>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What the icon stands for: `file:<name>`, `directory`, `symbol:<kind>`, `severity:<severity>`, `action:<name>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub rank: i32,
    /// What choosing it does.
    pub target: Target,
}

/// What choosing a result does, as data: `file` opens `path`; `location` opens `path` at `range`; `command` runs
/// `command` with `arguments`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Target {
    pub kind: TargetKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<Range>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<Argument>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TargetKind {
    File,
    Location,
    Command,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Argument {
    pub name: String,
    pub value: Value,
}

methods! {
    SearchResults(SearchResultsInput) -> SearchResultsAnswer {
        name: "search.results",
        summary: "Finds files, symbols and text in a project, or asks a search source of a third-party plugin.",
        text: "Asks the source for `text` as Search Everywhere does on the tab of its kind (Find in Files for the \
               kind `text`, with its options) — `search` of its `searchHandler`, with `limit` results at most — and \
               answers the results in the order the palette shows them: the bigger `rank` first, labels cut past 500 \
               UTF-16 code units. `target` is what choosing the result does — the file, the place in it, or the \
               command with its arguments — as data: nothing is opened or run. The code of the source searches up \
               to `seconds`; one still searching then is cancelled, as when the person types on, and `ended` is \
               false. \
               `plugin_error` is the error the source ended with; the results before it are kept, as the palette keeps them. \
               The sources of WebCyclone that look through the project are `search.files` (files by a part of their \
               names), `lsp.symbols` (functions, classes and other names of the whole project, by the language server) \
               and `search.text` (lines of the files); a file outside of the project, or with passwords and keys, is \
               not among their results. Its other sources are `plugin.built-in`. The search runs as your call: the code gets neither the \
               clipboard nor the secrets. A plugin that waits for permissions, for the window or loads is refused as \
               its command is (`plugin.not-now`, `plugin.loading`). Opens no palette and changes nothing.",
        kind: Kind::Read(&[Source::Shown, Source::Code]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 1024 * KIB, time: Duration::from_secs(70) },
        example: Example {
            input: r#"{"source":"acme.scripts.find","text":"bui"}"#,
            output: r#"{"source":"acme.scripts.find","plugin":"acme.scripts","kind":"symbols","results":[{"label":"build","matches":[{"start":0,"end":3}],"detail":"package.json","rank":0,"target":{"kind":"location","path":"package.json","range":{"start":{"line":4,"character":5},"end":{"line":4,"character":10}}}}],"ended":true}"#,
        },
        errors: &[
            ErrorCode::SearchUnknown,
            ErrorCode::PluginBuiltIn,
            ErrorCode::PluginNotNow,
            ErrorCode::PluginLoading,
            ErrorCode::ProjectOutsideRoot,
        ],
        since: "0.8.0",
    }
}

/// The refusals of `search.results`.
pub mod refusals {
    use webcyclone_core::{ErrorCode, api::errors::ApiError};

    /// No such source among the sources of the third-party plugins of the project; `known` are theirs.
    pub fn unknown<'a>(source: &str, known: impl IntoIterator<Item = &'a str>) -> ApiError {
        let near = webcyclone_core::nearest::nearest(source, known, 3);
        let fix = match near.is_empty() {
            true => "no third-party plugin of the project has a search source: add a `[[search-source]]` to \
                     plugin.toml"
                .to_owned(),
            false => format!(
                "take the id from `[[search-source]]` of plugin.toml; {}",
                webcyclone_core::nearest::the_nearest(&near)
            ),
        };
        ErrorCode::SearchUnknown.error(
            format!("search source {source}"),
            format!("no third-party plugin of the project has a search source `{source}`"),
            "the id of a `[[search-source]]` of a third-party plugin of the project",
            fix,
        )
    }

    /// The source is one of WebCyclone or of a built-in plugin, and not one that looks through the code.
    pub fn built_in(source: &str, plugin: &str) -> ApiError {
        ErrorCode::PluginBuiltIn.error(
            format!("search source {source}"),
            format!(
                "the source is of `{plugin}`, a part of WebCyclone, and looks for what the person does, not for the \
                 code of the project"
            ),
            "search.files, lsp.symbols, search.text, or a search source of a third-party plugin",
            "take one of these sources",
        )
    }

    /// Search Everywhere asks no source for this text.
    pub fn nothing_typed(source: &str) -> ApiError {
        crate::errors::invalid_params(
            "search.results",
            format!(
                "`text` is empty or only spaces: Search Everywhere asks no source `{source}` for nothing typed — only \
                 a source of the kind `text` gets spaces"
            ),
        )
    }
}
