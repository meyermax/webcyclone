//! `code.*`: what the language servers of a project know about its code (L12, LG-145, docs/decisions/0212): what a name is and
//! where it is declared, where it is used, who calls a function and whom it calls. An agent asks about any file of the
//! project, open in the editor or not; the answers are the ones the editor shows the person. Names are looked for with
//! `search.results`, by the source of the symbols.
//!
//! Reading the code of a project is the owner's task L12: `Source::Code` came with it.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    errors::invalid_params,
    table::{Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods},
    types::Range,
};

/// The places given when `limit` is not, and the most it may be.
pub const DEFAULT_LIMIT: u32 = 200;
pub const MOST_LIMIT: u32 = 2000;
/// Of a longer line a part is given, in characters.
pub const LONGEST_LINE: usize = 200;

/// A name in a file of the project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeSymbolInput {
    /// Relative to the root of the project with `/`, or absolute. The file does not have to be open.
    pub path: String,
    /// The line of the name, from zero, in the text of the editor when the file is open there.
    pub line: u32,
    /// The name as it stands in the line: its first place there that is a whole word. Or give `character`.
    #[serde(default)]
    pub name: Option<String>,
    /// A place in the name: UTF-16 code units from the start of the line.
    #[serde(default)]
    pub character: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeUsagesInput {
    /// Relative to the root of the project with `/`, or absolute. The file does not have to be open.
    pub path: String,
    /// The line of the name, from zero, in the text of the editor when the file is open there.
    pub line: u32,
    /// The name as it stands in the line: its first place there that is a whole word. Or give `character`.
    #[serde(default)]
    pub name: Option<String>,
    /// A place in the name: UTF-16 code units from the start of the line.
    #[serde(default)]
    pub character: Option<u32>,
    /// At most this many places: 200 without it, at most 2000.
    #[serde(default)]
    #[schemars(range(min = 1, max = 2000))]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeCallsInput {
    /// Relative to the root of the project with `/`, or absolute. The file does not have to be open.
    pub path: String,
    /// The line of the name of the function, from zero, in the text of the editor when the file is open there.
    pub line: u32,
    /// The name as it stands in the line: its first place there that is a whole word. Or give `character`.
    #[serde(default)]
    pub name: Option<String>,
    /// A place in the name: UTF-16 code units from the start of the line.
    #[serde(default)]
    pub character: Option<u32>,
    /// `incoming`, who calls the function — so without it —, or `outgoing`, whom it calls.
    #[serde(default)]
    pub direction: Option<Direction>,
    /// At most this many functions: 200 without it, at most 2000.
    #[serde(default)]
    #[schemars(range(min = 1, max = 2000))]
    pub limit: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    #[default]
    Incoming,
    Outgoing,
}

/// A place in the code of the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodePlace {
    /// Relative to the root of the project with `/`.
    pub path: String,
    pub range: Range,
    /// The line where it begins, without the spaces around it; a part of a long one.
    pub text: String,
}

/// What a name is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodeSymbolAnswer {
    /// Its type and its documentation, Markdown, as the editor shows them under the pointer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documentation: Option<String>,
    /// Where it is declared.
    pub declarations: Vec<CodePlace>,
    /// How many of its declarations are outside of the project, such as in the library of the language.
    pub outside: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodeUsagesAnswer {
    /// By path and place, the declaration too.
    pub usages: Vec<CodePlace>,
    /// There were more: `limit` or the size of the answer cut the list.
    pub truncated: bool,
}

/// A function that calls the one that was asked about, or that it calls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodeCall {
    pub name: String,
    /// Its class or its module, in the words of the provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Its name where it is declared.
    pub declaration: CodePlace,
    /// Where the calls are: of `incoming` in the file of this function, of `outgoing` in the file asked about.
    pub calls: Vec<Range>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodeCallsAnswer {
    /// The functions, of the project only.
    pub functions: Vec<CodeCall>,
    /// There were more: `limit` or the size of the answer cut the list.
    pub truncated: bool,
}

/// How many to give at most.
pub fn limit(method: &str, given: Option<u32>) -> Result<usize, ApiError> {
    match given.unwrap_or(DEFAULT_LIMIT) {
        limit @ 1..=MOST_LIMIT => Ok(limit as usize),
        limit => Err(invalid_params(
            method,
            format!("`limit` is {limit}, not 1 to {MOST_LIMIT}"),
        )),
    }
}

/// The place of a name in a text, in UTF-16 code units; a refusal says what is wrong with the line.
pub fn place_in(
    method: &str,
    text: &str,
    line: u32,
    name: Option<&str>,
    character: Option<u32>,
) -> Result<u32, ApiError> {
    let wrong = |words: String| Err(invalid_params(method, words));
    let found = usize::try_from(line).ok();
    let Some(found) = found.and_then(|line| text.split('\n').nth(line)) else {
        return wrong(format!(
            "the file has no line {line}: lines are counted from zero"
        ));
    };
    match (name.filter(|name| !name.is_empty()), character) {
        (_, Some(character)) => Ok(character),
        (None, None) => wrong("neither `name` nor `character` says where in the line it is".into()),
        (Some(name), None) => match whole_word(found, name) {
            Some(at) => Ok(units(&found[..at])),
            None => wrong(format!(
                "the line {line} has no `{name}`: {:?}",
                shown(found)
            )),
        },
    }
}

fn units(text: &str) -> u32 {
    let units: usize = text.chars().map(char::len_utf16).sum();
    u32::try_from(units).unwrap_or(u32::MAX)
}

fn whole_word(line: &str, name: &str) -> Option<usize> {
    let is_part = |sign: char| sign.is_alphanumeric() || sign == '_' || sign == '$';
    let mut found = line.match_indices(name).map(|(at, _)| at);
    found.find(|at| {
        let before = line[..*at].chars().next_back();
        let after = line[at + name.len()..].chars().next();
        !before.is_some_and(is_part) && !after.is_some_and(is_part)
    })
}

/// A line of the code as an answer has it.
pub fn shown(line: &str) -> String {
    let line = line.trim();
    match line.char_indices().nth(LONGEST_LINE) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line.to_owned(),
    }
}

/// The refusals of `code.*`.
pub mod refusals {
    use super::{ApiError, ErrorCode};

    /// `path` names a file outside of the project, by its name or by its real path.
    pub fn outside_root(method: &str, path: &str) -> ApiError {
        ErrorCode::ProjectOutsideRoot.error(
            format!("{method}, params.path {path:?}"),
            "the file is outside of the root of the project",
            "a file of the project, relative to its root or absolute inside it",
            "name a file of the project",
        )
    }

    /// No language server of the project knows this language, or it cannot say this.
    pub fn no_provider(method: &str, path: &str, why: &ApiError) -> ApiError {
        ErrorCode::LanguagesNoProvider.error(
            format!("{method}, params.path {path:?}"),
            format!(
                "no language server answers this about the file: {}",
                why.message
            ),
            "a file of a language whose server runs, such as TypeScript",
            "look for the name in the text: search.results with the source search.text",
        )
    }
}

const LIMITS: Limits = Limits {
    input: 4 * KIB,
    output: 4 * MIB,
    // A server that has to load the project first takes its time.
    time: Duration::from_secs(60),
};

methods! {
    CodeSymbol(CodeSymbolInput) -> CodeSymbolAnswer {
        name: "code.symbol",
        summary: "What a name in the code is: its type, its documentation and where it is declared.",
        text: "Give the file, the line from zero and the `name` as it stands there, or `character` in UTF-16 code \
               units. The file does not have to be open; of an open one the text of the editor is meant, with what is \
               not saved. The answer comes from the language server of the project, so it knows imports, types and \
               shadowed names, which a search in the text does not. `outside` counts the declarations that are not in \
               the project. To find a name without a place, call search.results with the source `lsp.symbols`. \
               `project.opening`: the servers are starting, call again in a moment. Reading changes nothing.",
        kind: Kind::Read(&[Source::Code]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: LIMITS,
        example: Example {
            input: r#"{"path":"src/cart.ts","line":4,"name":"total"}"#,
            output: r#"{"documentation":"```ts\nfunction total(items: Item[]): number\n```","declarations":[{"path":"src/total.ts","range":{"start":{"line":2,"character":16},"end":{"line":2,"character":21}},"text":"export function total(items: Item[]): number {"}],"outside":0}"#,
        },
        errors: ERRORS,
        since: "0.12.0",
    }

    CodeUsages(CodeUsagesInput) -> CodeUsagesAnswer {
        name: "code.usages",
        summary: "Where a name is used in the whole project, with the line of each place.",
        text: "As Find Usages of the editor: the uses of this very name, through imports and renames, and not of other \
               things that are called the same. The place is given as in code.symbol. The declaration is among them. \
               The first question about a big project takes as long as its server needs to load it. `truncated` says \
               that `limit` cut the list. Uses outside of the project, and in files with passwords and keys, are not \
               given. Reading changes nothing.",
        kind: Kind::Read(&[Source::Code]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: LIMITS,
        example: Example {
            input: r#"{"path":"src/total.ts","line":2,"name":"total"}"#,
            output: r#"{"usages":[{"path":"src/cart.ts","range":{"start":{"line":4,"character":9},"end":{"line":4,"character":14}},"text":"return total(items);"}],"truncated":false}"#,
        },
        errors: ERRORS,
        since: "0.12.0",
    }

    CodeCalls(CodeCallsInput) -> CodeCallsAnswer {
        name: "code.calls",
        summary: "Who calls a function, or whom it calls, in the whole project.",
        text: "One level of the tree of calls: ask about a function of the answer to go on, by its `declaration`. The \
               place is given as in code.symbol. With `direction` `outgoing` the functions that it calls, and `calls` \
               are the places in the file asked about. What is not a function has none. Functions outside of the \
               project are not given. Reading changes nothing.",
        kind: Kind::Read(&[Source::Code]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: LIMITS,
        example: Example {
            input: r#"{"path":"src/total.ts","line":2,"name":"total","direction":"incoming"}"#,
            output: r#"{"functions":[{"name":"checkout","declaration":{"path":"src/cart.ts","range":{"start":{"line":3,"character":16},"end":{"line":3,"character":24}},"text":"export function checkout(items: Item[]) {"},"calls":[{"start":{"line":4,"character":9},"end":{"line":4,"character":14}}]}],"truncated":false}"#,
        },
        errors: ERRORS,
        since: "0.12.0",
    }
}

const ERRORS: &[ErrorCode] = &[
    ErrorCode::ProjectOutsideRoot,
    ErrorCode::ProjectInvalidPath,
    ErrorCode::ProjectOpening,
    ErrorCode::LanguagesNoProvider,
    ErrorCode::ControlAnswerTooLarge,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l12_lg145_a_name_in_a_line() {
        let text = "import a;\nconst 👋sum = sum1 + sum; // sum\n";
        let at = |line, name: &str| place_in("code.symbol", text, line, Some(name), None);
        // `sum1` and `👋sum` are other words for the eye: a hand is no letter, so the second one begins a word.
        assert_eq!(at(1, "sum"), Ok(8));
        assert_eq!(at(1, "sum1"), Ok(14));
        assert_eq!(at(0, "a"), Ok(7));
        for (line, name) in [(1, "su"), (0, "sum"), (9, "a"), (1, "")] {
            let refused = at(line, name).unwrap_err();
            assert_eq!(
                refused.code, "control.invalid-params",
                "{line} {name}: {refused:?}"
            );
        }
        let given = place_in("code.symbol", text, 1, None, Some(3));
        assert_eq!(given, Ok(3));
        assert_eq!(limit("code.usages", None), Ok(200));
        assert!(
            limit("code.usages", Some(0)).is_err() && limit("code.usages", Some(2001)).is_err()
        );
    }

    #[test]
    fn l12_lg145_a_long_line_is_cut() {
        assert_eq!(shown("  let a;\t"), "let a;");
        let long = "д".repeat(LONGEST_LINE + 1);
        assert_eq!(shown(&long).chars().count(), LONGEST_LINE + 1);
        assert!(shown(&long).ends_with('…'));
    }
}
