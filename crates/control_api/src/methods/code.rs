//! `code.*`: what the language servers of a project know about its code (L12, LG-145, docs/decisions/0212): what a name is and
//! where it is declared, where it is used, who calls a function and whom it calls. An agent asks about any file of the
//! project, open in the editor or not; the answers are the ones the editor shows the person. Names are looked for with
//! `search.results`, by the source of the symbols.
//!
//! And what it changes there (L13, LG-146): a name in the whole project, the look of files. The person is asked about each
//! call ([`crate::question`]).
//!
//! Reading the code of a project is the owner's task L12: `Source::Code` came with it. Changing it with the consent of the
//! person is the task L13: `Effect::ProjectFiles`.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    errors::invalid_params,
    methods::diagnostics::FileDiagnostics,
    table::{Effect, Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods},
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

/// The most files of one call of [`CodeFormat`]: a person reads their names.
pub const MOST_FILES: usize = 100;
/// The longest new name, in characters.
const LONGEST_NAME: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeRenameInput {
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
    /// The new name.
    pub to: String,
}

/// A file that was changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChangedFile {
    /// Relative to the root of the project with `/`.
    pub path: String,
    /// How many places of it.
    pub places: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodeRenameAnswer {
    /// By path.
    pub files: Vec<ChangedFile>,
    /// The ones of them whose change is in the editor only: the person had something there that is not saved.
    pub unsaved: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeFormatInput {
    /// Files of the project, relative to its root with `/`, or absolute; 100 at most.
    #[schemars(length(min = 1, max = 100))]
    pub paths: Vec<String>,
}

/// A file that nobody formatted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NotFormatted {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodeFormatAnswer {
    /// The files that look different now.
    pub changed: Vec<String>,
    /// The ones of them whose change is in the editor only: the person had something there that is not saved.
    pub unsaved: Vec<String>,
    /// The files that stay as they were, with the reason. The rest was formatted already.
    pub failed: Vec<NotFormatted>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeCheckInput {
    /// Files of the project, relative to its root with `/`, or absolute; 100 at most.
    #[schemars(length(min = 1, max = 100))]
    pub paths: Vec<String>,
}

/// A linter that did not look at the files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NotChecked {
    /// The command of the plugin that runs it, such as `lsp.inspect-code`.
    pub by: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodeCheckAnswer {
    /// By path, then by provider: only files with problems.
    pub files: Vec<FileDiagnostics>,
    /// The size of the answer cut the list.
    pub truncated: bool,
    /// The linters that did not look, with the reason.
    pub failed: Vec<NotChecked>,
}

/// The new name as it is written into the code: one word. What the language does not take the server refuses.
pub fn new_name(method: &str, to: &str) -> Result<String, ApiError> {
    let is_whole = !to.is_empty() && to.chars().count() <= LONGEST_NAME;
    let is_a_word = |sign: char| {
        !sign.is_whitespace() && webcyclone_core::is_shown_text(sign.encode_utf8(&mut [0; 4]))
    };
    match is_whole && to.chars().all(is_a_word) {
        true => Ok(to.to_owned()),
        false => Err(invalid_params(
            method,
            format!("`to` is {to:?}, not a name of 1 to {LONGEST_NAME} characters without spaces"),
        )),
    }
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

    /// The server renames nothing there.
    pub fn not_renamed(method: &str, path: &str, why: &ApiError) -> ApiError {
        ErrorCode::LanguagesNoProvider.error(
            format!("{method}, params.path {path:?}"),
            format!("the name cannot be renamed: {}", why.message),
            "the name of something that the project declares",
            "give the line and the name of a declaration or of a use, and another new name",
        )
    }

    /// The new name is taken: `places` are `path:line` with what is wrong there.
    pub fn name_taken(method: &str, to: &str, places: &[String]) -> ApiError {
        const NAMED: usize = 5;
        let more = match places.len().saturating_sub(NAMED) {
            0 => String::new(),
            more => format!("; and {more} more"),
        };
        let named = places.iter().take(NAMED).cloned().collect::<Vec<_>>();
        ErrorCode::ControlNameTaken.error(
            format!("{method}, params.to {to:?}"),
            format!("the new name meets another one: {}{more}", named.join("; ")),
            "a name that is free wherever the renamed thing is used",
            "choose another name",
        )
    }
}

/// The time of a method that asks the person: the question, then the work.
const ASKING: Limits = Limits {
    input: 64 * KIB,
    output: MIB,
    time: Duration::from_secs(300),
};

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

    CodeRename(CodeRenameInput) -> CodeRenameAnswer {
        name: "code.rename",
        summary: "Renames something of the code in the whole project, after the person agrees in WebCyclone.",
        text: "As Rename of the editor: the name and all of its uses, through imports, and nothing else that is called the \
               same. The place is given as in code.symbol. WebCyclone shows the person the files and the changes and \
               waits for the answer up to four minutes, each time: tell the person before you call. Nothing is changed \
               without it: `control.person-refused`, `control.person-silent`. The change is one step of undo for the \
               person, and it is in what your last turn changed. Comments, strings and the name of the file stay. Files \
               that are open in the editor are saved, except the ones in `unsaved`: read those with documents.text. \
               `control.name-taken`: the new name means something else at one of the places. The project has to be \
               trusted. Outside of the project nothing is renamed.",
        kind: Kind::Act(&[Effect::ProjectFiles]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: ASKING,
        example: Example {
            input: r#"{"path":"src/total.ts","line":2,"name":"total","to":"sum"}"#,
            output: r#"{"files":[{"path":"src/cart.ts","places":2},{"path":"src/total.ts","places":1}],"unsaved":[]}"#,
        },
        errors: CHANGES,
        since: "0.13.0",
    }

    CodeFormat(CodeFormatInput) -> CodeFormatAnswer {
        name: "code.format",
        summary: "Formats files with the formatter of the project, after the person agrees in WebCyclone.",
        text: "As Reformat Code of the editor: with Prettier or another formatter that the project has, else with the \
               language server. WebCyclone shows the person the names of the files and waits for the answer up to four \
               minutes, each time; the formatter runs after it. Nothing is changed without it: \
               `control.person-refused`, `control.person-silent`. All of the files are one step of undo for the person. \
               Files that are open in the editor are saved, except the ones in `unsaved`. The project has to be trusted.",
        kind: Kind::Act(&[Effect::ProjectFiles]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: ASKING,
        example: Example {
            input: r#"{"paths":["src/cart.ts","src/total.ts"]}"#,
            output: r#"{"changed":["src/cart.ts"],"unsaved":[],"failed":[]}"#,
        },
        errors: CHANGES,
        since: "0.13.0",
    }

    CodeCheck(CodeCheckInput) -> CodeCheckAnswer {
        name: "code.check",
        summary: "Runs the linters of the project over files and gives what is wrong there, after the person agrees.",
        text: "ESLint of the project looks through the files as they are on the disk; the answer has what the language servers \
               know of them too. WebCyclone shows the person the names of the files and waits for the answer up to four \
               minutes, each time: tell the person before you call. Nothing runs without it: \
               `control.person-refused`, `control.person-silent`. What is known already diagnostics.list says without a \
               question. `failed` names a linter that did not look, such as in a project without ESLint. The project \
               has to be trusted.",
        kind: Kind::Act(&[Effect::Program]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 64 * KIB, output: 4 * MIB, time: Duration::from_secs(600) },
        example: Example {
            input: r#"{"paths":["src/cart.ts"]}"#,
            output: r#"{"files":[{"path":"src/cart.ts","provider":"lsp.eslint","diagnostics":[{"range":{"start":{"line":0,"character":4},"end":{"line":0,"character":9}},"severity":"warning","message":"'total' is never used","code":"no-unused-vars","source":"eslint"}]}],"truncated":false,"failed":[]}"#,
        },
        errors: CHANGES,
        since: "0.13.0",
    }
}

const CHANGES: &[ErrorCode] = &[
    ErrorCode::ControlPersonRefused,
    ErrorCode::ControlPersonSilent,
    ErrorCode::ControlChangedMeanwhile,
    ErrorCode::ControlNameTaken,
    ErrorCode::ProjectUntrusted,
    ErrorCode::ProjectOutsideRoot,
    ErrorCode::ProjectInvalidPath,
    ErrorCode::ProjectOpening,
    ErrorCode::LanguagesNoProvider,
];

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

    /// L13: the new name is a word, and one that is seen.
    #[test]
    fn l13_lg146_a_new_name_is_a_word() {
        let named = |to: &str| new_name("code.rename", to);
        for name in ["sum", "$sum_1", "сумма"] {
            assert_eq!(named(name).as_deref(), Ok(name));
        }
        let long = "a".repeat(LONGEST_NAME + 1);
        for name in ["", "a b", "a\n", "a\u{200b}b", "\u{202e}ba", &long] {
            let refused = named(name).unwrap_err();
            assert_eq!(refused.code, "control.invalid-params", "{name:?}");
        }
    }

    #[test]
    fn l12_lg145_a_long_line_is_cut() {
        assert_eq!(shown("  let a;\t"), "let a;");
        let long = "д".repeat(LONGEST_LINE + 1);
        assert_eq!(shown(&long).chars().count(), LONGEST_LINE + 1);
        assert!(shown(&long).ends_with('…'));
    }
}
