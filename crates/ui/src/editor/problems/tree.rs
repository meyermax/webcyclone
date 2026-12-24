//! The rows of the window Problems (NAV-5, docs/decisions/0033, 0162, 0184): the problems by their files, in the order of
//! the text. The rules are the ones of `main` (`crates/editor/src/language/windows.rs`).

use std::collections::BTreeMap;

use rust_i18n::t;
use webcyclone_core::api::{
    diagnostics::{Diagnostic, Severity},
    icons::Icon,
    languages::{LanguageProvider, Location},
    text::{Position, Range},
    tool_windows::TreeNode,
};

use crate::editor::language::windows::{Counted, FILE, SUMMARY, Shared, counted};

/// The id of the node of a problem begins with it.
pub const PROBLEM: &str = "problem:";

/// The problems of the files, by their paths.
pub type ByFile = BTreeMap<String, Vec<Diagnostic>>;

/// What the window shows: no hints, by file, in the order of the text. A diagnostic that does not say who
/// found it is said to be of the plugin of its provider, in the language of the user: the one of a
/// third-party plugin too (PL-8).
pub fn problems(shared: &Shared) -> ByFile {
    let registry = shared.calls.registry();
    let locale = rust_i18n::locale().to_string();
    let source_of = |provider: &str| {
        let found = registry.find::<LanguageProvider>(provider)?;
        registry.plugin_name(found.plugin.as_str(), &locale)
    };
    let mut problems = BTreeMap::new();
    for (path, published) in shared.diagnostics.files() {
        let mut found: Vec<Diagnostic> = published
            .iter()
            .flat_map(|published| {
                let source = source_of(&published.provider);
                let diagnostics = published.diagnostics.iter().cloned();
                diagnostics.map(move |mut diagnostic| {
                    diagnostic.source = diagnostic.source.or_else(|| source.clone());
                    diagnostic
                })
            })
            .filter(|diagnostic| diagnostic.severity != Severity::Hint)
            .collect();
        if found.is_empty() {
            continue;
        }
        found.sort_by_key(|diagnostic| {
            (diagnostic.range.start, severity_order(diagnostic.severity))
        });
        problems.insert(path, found);
    }
    problems
}

fn severity_order(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Information => 2,
        Severity::Hint => 3,
    }
}

pub fn files(problems: &ByFile) -> Vec<TreeNode> {
    if problems.is_empty() {
        return Vec::new();
    }
    let count = |severity| {
        let all = problems.values().flatten();
        all.filter(|diagnostic| diagnostic.severity == severity)
            .count()
    };
    let parts = [
        (Counted::Errors, count(Severity::Error)),
        (Counted::Warnings, count(Severity::Warning)),
        (Counted::Notes, count(Severity::Information)),
    ];
    let parts = parts.into_iter().filter(|(_, count)| *count > 0);
    let parts: Vec<_> = parts.map(|(what, count)| counted(what, count)).collect();
    let summary = parts.join(&t!("editor.windows.separator"));
    let mut nodes = vec![TreeNode::new(SUMMARY, summary.as_str())];
    nodes.extend(problems.iter().map(|(path, found)| TreeNode {
        detail: Some(found.len().to_string()),
        icon: Some(Icon::File(path.clone())),
        expandable: true,
        expanded: true,
        ..TreeNode::new(format!("{FILE}{path}"), path.as_str())
    }));
    nodes
}

pub fn in_file(problems: &ByFile, path: &str) -> Vec<TreeNode> {
    let found = problems.get(path).map(Vec::as_slice).unwrap_or_default();
    let nodes = found.iter().map(|diagnostic| {
        let start = diagnostic.range.start;
        let message = diagnostic.message.lines().next().unwrap_or_default();
        // Who found it (PL-8), and its code.
        let source = match (&diagnostic.source, &diagnostic.code) {
            (Some(source), Some(code)) => format!(" {source}({code})"),
            (Some(source), None) => format!(" {source}"),
            (None, _) => String::new(),
        };
        // Stable while the window is refreshed: the place and the text, not an index.
        let id = format!(
            "{PROBLEM}{path}|{}|{}|{}",
            start.line,
            start.character,
            stable_hash(&diagnostic.message)
        );
        TreeNode {
            detail: Some(format!(
                "{}:{}{source}",
                start.line + 1,
                start.character + 1
            )),
            icon: Some(Icon::Severity(diagnostic.severity)),
            ..TreeNode::new(id, message)
        }
    });
    nodes.collect()
}

/// The place of a problem from the id of its node.
pub fn place(id: &str) -> Option<Location> {
    let mut parts = id.rsplitn(4, '|');
    let _hash = parts.next()?;
    let character = parts.next()?.parse().ok()?;
    let line = parts.next()?.parse().ok()?;
    let path = parts.next()?;
    let at = Position::new(line, character);
    Some(Location {
        path: path.to_owned(),
        range: Range::at(at),
    })
}

/// FNV-1a: the same in every run, unlike the hasher of the standard library.
fn stable_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::texts::Label;

    use super::*;

    /// QA-4 (finding 8 of the review of stage 2): the summary of Problems names what there is, without zeros; the English
    /// text of one is not the one of many.
    #[test]
    fn rs1_qa4_the_summary_of_problems_says_one_and_many() {
        let problem = |severity| Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            severity,
            message: "x".into(),
            code: None,
            source: None,
            tags: Vec::new(),
            related: Vec::new(),
        };
        let problems = BTreeMap::from([(
            "a.ts".to_owned(),
            vec![
                problem(Severity::Error),
                problem(Severity::Warning),
                problem(Severity::Warning),
            ],
        )]);
        assert_eq!(
            files(&problems)[0].label,
            Label::from("1 error, 2 warnings")
        );
        let notes = BTreeMap::from([("a.ts".to_owned(), vec![problem(Severity::Information)])]);
        assert_eq!(files(&notes)[0].label, Label::from("1 note"));
    }

    #[test]
    fn rs1_nav5_the_place_of_a_problem_is_in_its_id() {
        let id = format!("{PROBLEM}src/a|b.ts|3|7|{}", stable_hash("x"));
        let found = place(id.strip_prefix(PROBLEM).unwrap()).unwrap();
        assert_eq!(found.path, "src/a|b.ts");
        assert_eq!(found.range.start, Position::new(3, 7));
    }
}
