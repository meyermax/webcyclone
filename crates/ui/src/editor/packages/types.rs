//! The packages with the types of a library (L18, LG-017, docs/decisions/0210): which one is missing, by what the server says is
//! wrong, and what the package manager is asked for. Nothing is installed before the person chooses it.

use rust_i18n::t;
use webcyclone_core::api::{commands::Argument, diagnostics::Diagnostic};

use super::{
    installed::{Install, Manager},
    plugin::{INSTALL_TYPES, NAME},
};
use crate::editor::{
    Editor,
    refactor::intentions::list::{Refactoring, Row},
};

const SCOPE: &str = "@types/";

/// Whether it is the name of a package with types: it goes to a program as a word of its command line.
pub fn is_a_name(name: &str) -> bool {
    let rest = name.strip_prefix(SCOPE).unwrap_or_default();
    let is_of_a_name = |letter: u8| letter.is_ascii_alphanumeric() || b"._-".contains(&letter);
    !rest.is_empty() && !rest.starts_with(['.', '-']) && rest.bytes().all(is_of_a_name)
}

/// The package with the types of a module: the one of `@scope/name` is `@types/scope__name`.
fn of_a_module(module: &str) -> Option<String> {
    let mut parts = module.split('/');
    let first = parts.next()?;
    let name = match first.strip_prefix('@') {
        Some(scope) => format!("{SCOPE}{scope}__{}", parts.next()?),
        None => format!("{SCOPE}{first}"),
    };
    is_a_name(&name).then_some(name)
}

/// The package whose lack a problem is about.
fn missing_in(problem: &Diagnostic) -> Option<String> {
    match problem.code.as_deref()? {
        // "Could not find a declaration file for module 'x'."
        "7016" => {
            let (_, after) = problem.message.split_once("module '")?;
            let (module, _) = after.split_once('\'')?;
            of_a_module(module)
        }
        // "Cannot find name 'process'. Do you need to install type definitions for node? Try `npm i --save-dev @types/node`."
        "2580" | "2581" | "2582" | "2591" | "2592" | "2593" => {
            let (_, after) = problem.message.split_once(SCOPE)?;
            let end =
                after.find(|letter: char| !(letter.is_alphanumeric() || "_-".contains(letter)));
            let name = format!("{SCOPE}{}", &after[..end.unwrap_or(after.len())]);
            is_a_name(&name).then_some(name)
        }
        _ => None,
    }
}

/// What the list of ⌥⏎ has about the types that the code at the caret lacks.
pub(in crate::editor) fn rows(editor: &Editor) -> Vec<Row> {
    let problems = &editor.language.problems;
    // The problems may be the ones of the text before.
    let front = editor.front();
    let Some(tab) = front.filter(|tab| tab.version == problems.version()) else {
        return Vec::new();
    };
    let caret = tab.edit.focus;
    let here = problems
        .found()
        .iter()
        .filter(|(_, range)| range.start <= caret && caret <= range.end);
    let mut names: Vec<String> = here
        .filter_map(|(problem, _)| missing_in(problem))
        .collect();
    names.sort();
    names.dedup();
    let rows = names.into_iter().map(|name| {
        let title = t!("editor.packages.install_types", name = name).into_owned();
        let args = vec![Argument::new(NAME, name)];
        Row::Command(Refactoring::new(title, INSTALL_TYPES, args))
    });
    rows.collect()
}

/// The words after the name of the manager. The types are for the person who writes the code, not for who runs it.
pub fn arguments(install: &Install, name: &str) -> Vec<String> {
    let words: &[&str] = match install.manager {
        Manager::Npm => &["install", "--save-dev"],
        Manager::Yarn => &["add", "--dev"],
        Manager::Bun => &["add", "--dev"],
        // In the root of several packages it wants to be told that the root is meant.
        Manager::Pnpm if install.directory.join("pnpm-workspace.yaml").is_file() => {
            &["add", "--save-dev", "--workspace-root"]
        }
        Manager::Pnpm => &["add", "--save-dev"],
    };
    let words = words.iter().copied().chain([name]);
    words.map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{
        diagnostics::Severity,
        text::{Position, Range},
    };

    use super::*;

    fn problem(code: &str, message: &str) -> Diagnostic {
        let at = Position {
            line: 0,
            character: 0,
        };
        Diagnostic {
            range: Range { start: at, end: at },
            severity: Severity::Error,
            message: message.into(),
            code: Some(code.into()),
            source: None,
            tags: Vec::new(),
            related: Vec::new(),
        }
    }

    /// LG-017: the package with the types, by what the server says; a name that would be an option of the manager is none.
    #[test]
    fn l18_lg017_the_package_with_the_types() {
        let of = |code: &str, message: &str| missing_in(&problem(code, message));
        let module = |module: &str| {
            of(
                "7016",
                &format!(
                    "Could not find a declaration file for module '{module}'. '/p/x.js' implicitly has an 'any' type."
                ),
            )
        };
        assert_eq!(module("lodash").as_deref(), Some("@types/lodash"));
        assert_eq!(module("lodash/fp").as_deref(), Some("@types/lodash"));
        assert_eq!(module("@acme/shop").as_deref(), Some("@types/acme__shop"));
        for wrong in ["./local", "--global", "@acme", "a b", ""] {
            assert_eq!(module(wrong), None, "{wrong}");
        }
        let node = "Cannot find name 'process'. Do you need to install type definitions for node? Try `npm i --save-dev @types/node`.";
        assert_eq!(of("2580", node).as_deref(), Some("@types/node"));
        assert_eq!(of("2304", node), None);
        let runner = "Try `npm i --save-dev @types/jest` or `npm i --save-dev @types/mocha`.";
        assert_eq!(of("2582", runner).as_deref(), Some("@types/jest"));
    }

    /// LG-017: each manager in its own words.
    #[test]
    fn l18_lg017_the_words_of_the_manager() {
        let root = tempfile::tempdir().unwrap();
        let words = |manager: Manager| {
            let install = Install {
                manager,
                directory: root.path().to_owned(),
            };
            arguments(&install, "@types/a").join(" ")
        };
        assert_eq!(words(Manager::Npm), "install --save-dev @types/a");
        assert_eq!(words(Manager::Yarn), "add --dev @types/a");
        assert_eq!(words(Manager::Pnpm), "add --save-dev @types/a");
        std::fs::write(root.path().join("pnpm-workspace.yaml"), "").unwrap();
        assert_eq!(
            words(Manager::Pnpm),
            "add --save-dev --workspace-root @types/a"
        );
    }
}
