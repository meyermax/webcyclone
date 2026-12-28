//! Where the issues of the server are in the text of the person (L30, docs/decisions/0209): the server looked at a commit, so
//! each goes to the line where its code is now, as the notes of a review do ([`crate::review::mode`]). An issue whose
//! lines are other ones since is not shown there: whoever corrects it sees it go, and the next analysis says whether it did.

use std::collections::{BTreeMap, BTreeSet};

use webcyclone_plugin_api::{
    diagnostics::{Diagnostic, Severity},
    text::{Position, Range},
};

use super::{Issue, Kind, Known, Places, commands::PROVIDER};
use crate::{
    Git,
    diff::{Difference, Group},
};

const SOURCE: &str = "SonarQube";

/// The issues of a file at the lines that its text has now.
#[derive(Default)]
struct Placed {
    version: Option<u32>,
    issues: Vec<Diagnostic>,
    /// The line of each issue by its key.
    lines: BTreeMap<String, u32>,
}

impl Git {
    /// The text of files of the project is another one.
    pub(crate) fn files_of_sonar<'a>(&self, paths: impl Iterator<Item = &'a str>) {
        {
            let state = &mut *self.sonar().state();
            let ours = paths.filter(|path| state.placed.contains_key(*path));
            let ours: BTreeSet<String> = ours.map(str::to_owned).collect();
            if ours.is_empty() {
                return;
            }
            match &mut state.places {
                Places::All => {}
                Places::Of(files) => files.extend(ours),
                places @ Places::None => *places = Places::Of(ours),
            }
        }
        // Without it the issues stay where they are.
        let _ = self.host.background.start(super::commands::TASK.into());
    }

    pub(crate) fn place_the_issues_again(&self) {
        {
            let state = &mut *self.sonar().state();
            if !matches!(state.known, Known::Reports(_)) {
                return;
            }
            state.places = Places::All;
        }
        // Without it the issues stay where they are.
        let _ = self.host.background.start(super::commands::TASK.into());
    }

    /// Nobody is logged in any more.
    pub(super) fn forget_the_issues(&self) {
        let placed = {
            let state = &mut *self.sonar().state();
            state.branch = None;
            std::mem::take(&mut state.placed)
        };
        for path in placed.into_keys() {
            self.publish_the_issues(path, Placed::default());
        }
        self.window_of_sonar_changed();
    }

    /// Puts each issue at the line where its code is now: the ones of `only` these files, or all of them.
    pub(super) async fn place_the_issues(&self, only: Option<&BTreeSet<String>>) {
        let reports = match self.sonar().known() {
            Known::Reports(reports) => reports,
            _ => Default::default(),
        };
        let mut files: BTreeMap<String, Placed> = BTreeMap::new();
        if let Some(location) = self.location() {
            for report in reports.iter() {
                // Without the commit nobody knows which lines the server means.
                let Some(commit) = &report.analysis.commit else {
                    continue;
                };
                let mut of_files: BTreeMap<String, Vec<&Issue>> = BTreeMap::new();
                for issue in &report.issues {
                    let name = report.in_repository(issue);
                    of_files.entry(name).or_default().push(issue);
                }
                for (name, issues) in of_files {
                    let path = location.in_project(&name);
                    let path = path.filter(|path| only.is_none_or(|only| only.contains(path)));
                    let Some(path) = path else {
                        continue;
                    };
                    let placed = self.placed(commit, &name, &path, &issues).await;
                    // Two projects of the server may have the same file.
                    let there = files.entry(path).or_default();
                    there.version = placed.version.or(there.version);
                    there.issues.extend(placed.issues);
                    there.lines.extend(placed.lines);
                }
            }
        }
        let gone: Vec<String> = {
            let state = &mut *self.sonar().state();
            let is_gone = |path: &&String| only.is_none() && !files.contains_key(*path);
            let gone: Vec<String> = state.placed.keys().filter(is_gone).cloned().collect();
            for path in &gone {
                state.placed.remove(path);
            }
            let lines = files.iter();
            let lines = lines.map(|(path, placed)| (path.clone(), placed.lines.clone()));
            state.placed.extend(lines);
            gone
        };
        for path in gone {
            self.publish_the_issues(path, Placed::default());
        }
        for (path, placed) in files {
            self.publish_the_issues(path, placed);
        }
        self.window_of_sonar_changed();
    }

    fn publish_the_issues(&self, path: String, placed: Placed) {
        let diagnostics = &self.host.diagnostics;
        // A provider that is gone has no issues either.
        let _ = diagnostics.publish(PROVIDER.into(), path, placed.version, placed.issues);
    }

    async fn placed(&self, commit: &str, name: &str, path: &str, issues: &[&Issue]) -> Placed {
        // The commit is not here, or the file is gone.
        let Some(sides) = self.against_the_file(commit, name, path).await else {
            return Placed::default();
        };
        let mut placed = Placed {
            version: sides.version,
            ..Placed::default()
        };
        let lines = crate::review::mode::lines_of(&sides);
        let difference = Difference::new(sides.old, sides.new);
        for issue in issues {
            let Some(range) = range_now(issue, difference.groups(), &lines) else {
                continue;
            };
            placed.lines.insert(issue.key.clone(), range.start.line);
            placed.issues.push(diagnostic(issue, range));
        }
        placed
    }
}

/// How far a line of the text that was analysed went; `None`: it is another one, or it is gone.
fn line_now(line: u32, groups: &[Group]) -> Option<u32> {
    let old = line as usize;
    let mut now = old;
    for group in groups {
        if old < group.old.start {
            break;
        }
        if old < group.old.end {
            return None;
        }
        now = group.new.end + (old - group.old.end);
    }
    u32::try_from(now).ok()
}

/// The place of an issue in the text as it is now.
fn range_now(issue: &Issue, groups: &[Group], lines: &[String]) -> Option<Range> {
    let Some(spot) = issue.spot else {
        // Of the whole file: at its start.
        return Some(Range::at(Position::new(0, 0)));
    };
    let first = line_now(spot.first, groups)?;
    let text = |line: u32| lines.get(line as usize).map(String::as_str);
    let units = |text: &str| u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX);
    let of_the_line = text(first)?;
    let end_of = |line: u32| units(text(line).unwrap_or_default().trim_end());
    // The end may have changed while the start stayed: then the issue is at its first line.
    let last = line_now(spot.last, groups)
        .filter(|last| last - first.min(*last) == spot.last - spot.first);
    let (last, to) = match (last, spot.to) {
        (Some(last), Some(to)) => (last, to.min(end_of(last))),
        (Some(last), None) => (last, end_of(last)),
        (None, _) => (first, end_of(first)),
    };
    let from = match spot.to {
        Some(_) => spot.from,
        // A whole line without its indentation.
        None => units(&of_the_line[..of_the_line.len() - of_the_line.trim_start().len()]),
    };
    let (start, end) = (Position::new(first, from), Position::new(last, to));
    Some(Range::new(start, end.max(start)))
}

fn diagnostic(issue: &Issue, range: Range) -> Diagnostic {
    Diagnostic {
        range,
        severity: match (issue.kind, issue.level) {
            // A question to a person, not a mistake.
            (Kind::Hotspot, _) | (_, 4..) => Severity::Information,
            // An error is what the compiler says.
            _ => Severity::Warning,
        },
        message: issue.message.clone(),
        code: Some(issue.rule.clone()),
        source: Some(SOURCE.into()),
        tags: Vec::new(),
        related: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{super::Spot, *};

    fn issue(first: u32, from: u32, last: u32, to: Option<u32>) -> Issue {
        Issue {
            key: "a".into(),
            rule: "typescript:S1".into(),
            path: "a.ts".into(),
            spot: Some(Spot {
                first,
                from,
                last,
                to,
            }),
            message: "No.".into(),
            level: 2,
            kind: Kind::Smell,
        }
    }

    fn at(range: Option<Range>) -> Option<(u32, u32, u32, u32)> {
        range.map(|range| {
            let (start, end) = (range.start, range.end);
            (start.line, start.character, end.line, end.character)
        })
    }

    /// L30: an issue goes with its lines; one whose first line changed is gone, one whose end changed is at its first line.
    #[test]
    fn l30_an_issue_goes_with_its_code() {
        let text = ["new", "new", "  let a = 1;", "", "  b(", "    2);"].map(str::to_owned);
        // Two lines came before everything, and the line 2 of the analysed text is another one.
        let groups = [
            Group {
                old: 0..0,
                new: 0..2,
            },
            Group {
                old: 1..2,
                new: 3..4,
            },
        ];
        let now = |issue: &Issue| at(range_now(issue, &groups, &text));
        assert_eq!(now(&issue(0, 6, 0, Some(7))), Some((2, 6, 2, 7)));
        // The line is shorter than the server says.
        assert_eq!(now(&issue(0, 6, 0, Some(70))), Some((2, 6, 2, 12)));
        assert_eq!(
            now(&issue(0, 0, 0, None)),
            Some((2, 2, 2, 12)),
            "the whole line"
        );
        assert_eq!(now(&issue(1, 0, 1, None)), None);
        assert_eq!(now(&issue(2, 2, 3, Some(6))), Some((4, 2, 5, 6)));
        assert_eq!(now(&issue(0, 6, 1, Some(1))), Some((2, 6, 2, 12)));
        assert_eq!(now(&issue(9, 0, 9, None)), None, "below the end");
        let whole = Issue {
            spot: None,
            ..issue(0, 0, 0, None)
        };
        assert_eq!(now(&whole), Some((0, 0, 0, 0)));
    }
}
