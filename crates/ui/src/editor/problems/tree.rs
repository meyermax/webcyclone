//! The rows of the window Problems (NAV-5, docs/decisions/0033, 0162, 0184): the problems by their files, in the order of
//! the text. The rules are the ones of `main` (`crates/editor/src/language/windows.rs`).

use std::collections::BTreeMap;

use rust_i18n::t;
use webcyclone_core::{
    DiagnosticsStore,
    api::{
        diagnostics::{Diagnostic, Severity},
        icons::Icon,
        languages::{LanguageProvider, Location},
        text::{Position, Range},
        tool_windows::TreeNode,
    },
};

use super::options::Options;
use crate::editor::language::windows::{Counted, FILE, SUMMARY, Shared, counted};

/// The id of the node of a problem begins with it.
pub const PROBLEM: &str = "problem:";
/// The one of the problems of a severity in a file: `severity:0|src/a.ts`.
const OF_SEVERITY: &str = "severity:";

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
        in_order(&mut found);
        problems.insert(path, found);
    }
    problems
}

/// By their places, at one place the worst one first.
fn in_order(found: &mut [Diagnostic]) {
    found.sort_by_key(|problem| (problem.range.start, severity_order(problem.severity)));
}

pub fn severity_order(severity: Severity) -> u8 {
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

/// The rows under a row: of a file, of a severity in it (`grouped`), of a problem.
pub fn below(problems: &ByFile, parent: &str, grouped: bool) -> Vec<TreeNode> {
    if let Some(path) = parent.strip_prefix(FILE) {
        return match grouped {
            true => severities(problems, path),
            false => in_file(problems, path),
        };
    }
    match of_severity(problems, parent) {
        Some((path, found)) => rows(path, &found),
        None => details(problems, parent),
    }
}

/// The severities of the problems of a file (Group by Severity).
fn severities(problems: &ByFile, path: &str) -> Vec<TreeNode> {
    let found = problems.get(path).map(Vec::as_slice).unwrap_or_default();
    let all = [
        (Counted::Errors, Severity::Error),
        (Counted::Warnings, Severity::Warning),
        (Counted::Notes, Severity::Information),
    ];
    let nodes = all.into_iter().filter_map(|(what, severity)| {
        let found = found.iter().filter(|problem| problem.severity == severity);
        let count = found.count();
        let id = format!("{OF_SEVERITY}{}|{path}", severity_order(severity));
        (count > 0).then(|| TreeNode {
            icon: Some(Icon::Severity(severity)),
            expandable: true,
            expanded: true,
            ..TreeNode::new(id, counted(what, count))
        })
    });
    nodes.collect()
}

/// The problems of the row of a severity, with their file.
fn of_severity<'a>(problems: &'a ByFile, id: &str) -> Option<(&'a str, Vec<&'a Diagnostic>)> {
    let (order, path) = id.strip_prefix(OF_SEVERITY)?.split_once('|')?;
    let order: u8 = order.parse().ok()?;
    let (path, found) = problems.get_key_value(path)?;
    let found = found.iter();
    let found = found.filter(|problem| severity_order(problem.severity) == order);
    Some((path, found.collect()))
}

pub fn in_file(problems: &ByFile, path: &str) -> Vec<TreeNode> {
    let found = problems.get(path).into_iter().flatten();
    rows(path, &found.collect::<Vec<_>>())
}

fn rows(path: &str, found: &[&Diagnostic]) -> Vec<TreeNode> {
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
        TreeNode {
            expandable: !details_of(diagnostic).is_empty(),
            detail: Some(format!(
                "{}:{}{source}",
                start.line + 1,
                start.character + 1
            )),
            icon: Some(Icon::Severity(diagnostic.severity)),
            ..TreeNode::new(id_of(path, diagnostic), message)
        }
    });
    nodes.collect()
}

fn id_of(path: &str, diagnostic: &Diagnostic) -> String {
    id_at(path, diagnostic.range.start, &diagnostic.message)
}

fn id_at(path: &str, at: Position, said: &str) -> String {
    let (line, character) = (at.line, at.character);
    format!("{PROBLEM}{path}|{line}|{character}|{}", stable_hash(said))
}

/// What a problem says after the first line of its message, and the places it names: the path of the place when it is not
/// the problem's own.
fn details_of(diagnostic: &Diagnostic) -> Vec<(&str, Option<&Location>)> {
    let lines = diagnostic.message.lines().skip(1).map(|line| (line, None));
    let related = diagnostic.related.iter();
    let related = related.map(|related| (related.message.as_str(), Some(&related.location)));
    lines.chain(related).collect()
}

/// The rest of a problem, under its row (NV-105): Enter on a line opens the place it is about.
fn details(problems: &ByFile, id: &str) -> Vec<TreeNode> {
    let Some((path, problem)) = problem_of(problems, id) else {
        return Vec::new();
    };
    let details = details_of(problem).into_iter().enumerate();
    details
        .map(|(number, (said, place))| {
            let at = place.map_or(problem.range.start, |place| place.range.start);
            let path = place.map_or(path, |place| place.path.as_str());
            // Two lines of two problems may say the same.
            let node = TreeNode::new(id_at(path, at, &format!("{id} {number}")), said.trim());
            let line = at.line + 1;
            TreeNode {
                detail: place.map(|_| format!("{path}:{line}:{}", at.character + 1)),
                ..node
            }
        })
        .collect()
}

/// The problem of a row, with its file.
fn problem_of<'a>(problems: &'a ByFile, id: &str) -> Option<(&'a str, &'a Diagnostic)> {
    let path = place(id.strip_prefix(PROBLEM)?)?.path;
    let (path, found) = problems.get_key_value(&path)?;
    let mut found = found.iter();
    Some((path, found.find(|problem| id_of(path, problem) == id)?))
}

/// The text of a problem, of all the ones of a file or of all of them, by the id of the row: a paragraph for each, which
/// begins as a line of a compiler does, so that a person and an agent find the place.
pub fn text_of(problems: &ByFile, id: &str) -> String {
    let all = || {
        let files = problems.iter();
        files.flat_map(|(path, found)| found.iter().map(move |problem| (path.as_str(), problem)))
    };
    let chosen: Vec<_> = match id.strip_prefix(FILE) {
        Some(path) => all().filter(|(of, _)| *of == path).collect(),
        None if id == SUMMARY => all().collect(),
        None => match of_severity(problems, id) {
            Some((path, found)) => found.into_iter().map(|problem| (path, problem)).collect(),
            None => problem_of(problems, id).into_iter().collect(),
        },
    };
    let texts = chosen.into_iter().map(|(path, problem)| {
        let at = problem.range.start;
        let severity = match problem.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Information | Severity::Hint => "note",
        };
        let source = problem.source.as_deref().unwrap_or_default();
        let code = problem.code.as_ref().map(|code| format!("({code})"));
        let by = format!("{source}{}", code.unwrap_or_default());
        let by = match by.is_empty() {
            true => by,
            false => format!(" {by}"),
        };
        let (line, character, said) = (at.line + 1, at.character + 1, &problem.message);
        let mut text = format!("{path}:{line}:{character}: {severity}{by}: {said}\n");
        for related in &problem.related {
            let (place, at) = (&related.location.path, related.location.range.start);
            let (line, character) = (at.line + 1, at.character + 1);
            text += &format!("  {place}:{line}:{character}: {}\n", related.message);
        }
        text
    });
    texts.collect()
}

/// The place a row is about, for the code beside the list (N7): all that a problem covers, and of a file or of a
/// severity in it the first problem that is shown.
pub fn place_of(store: &DiagnosticsStore, options: &Options, id: &str) -> Option<Location> {
    let shown = |path: &str| {
        let published = store.of(path).into_iter();
        let found = published.flat_map(|published| published.diagnostics.to_vec());
        let mut found: Vec<Diagnostic> = found
            .filter(|problem| options.shows(problem.severity))
            .collect();
        in_order(&mut found);
        options.sort(&mut found);
        ByFile::from([(path.to_owned(), found)])
    };
    if let Some(rest) = id.strip_prefix(PROBLEM) {
        let place = place(rest)?;
        let all = shown(&place.path);
        // A line under a problem names a place of its own.
        let range = problem_of(&all, id).map_or(place.range, |(_, problem)| problem.range);
        return Some(Location { range, ..place });
    }
    let of_a_severity = || Some(id.strip_prefix(OF_SEVERITY)?.split_once('|')?.1);
    let path = id.strip_prefix(FILE).or_else(of_a_severity)?;
    let all = shown(path);
    let first = match of_severity(&all, id) {
        Some((_, found)) => found.first().copied(),
        None => all.get(path)?.first(),
    };
    Some(Location {
        path: path.to_owned(),
        range: first?.range,
    })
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
