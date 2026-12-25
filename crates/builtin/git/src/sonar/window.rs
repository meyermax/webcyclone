//! The window SonarQube (L30, docs/decisions/0209): a tree with the quality gate of each project and what fails it, the files
//! with their issues, the places to review. Enter and a double click on an issue open its line.

use std::collections::BTreeMap;

use webcyclone_plugin_api::{
    BoxFuture,
    commands::Argument,
    diagnostics::Severity,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    texts::{Label, Message},
    tool_window_handler::ToolWindowHandler,
    tool_windows::{FormContent, ListItem, TablePage, TableSort, ToolWindowEvent, TreeNode},
};

use super::{
    Issue, Kind, Known, Of, Report,
    commands::{CHOOSE, LOG_IN, REFRESH, WINDOW},
};
use crate::{Git, diff::files::OPEN_FILE, review::said};

/// The ids of the nodes: the word, and the key of the project, the path or the key of the issue after it.
const LOG_IN_NODE: &str = "log-in";
const CHOOSE_NODE: &str = "choose";
const RETRY_NODE: &str = "retry";
const REPORT: &str = "report:";
const FILE: &str = "file:";
const REVIEW: &str = "review:";
const ISSUE: &str = "issue:";
const CONDITION: &str = "condition:";

pub(super) fn id_of(issue: &Issue) -> String {
    format!("{ISSUE}{}", issue.key)
}

/// Whether a node that is no issue is of a report.
pub(super) fn is_of(element: &str, report: &Report) -> bool {
    let key = report.project.key.as_str();
    let rest = [REPORT, REVIEW, CONDITION];
    let rest = rest.iter().find_map(|word| element.strip_prefix(word));
    rest.is_some_and(|rest| rest == key || rest.starts_with(&format!("{key} ")))
}

fn node(id: String, label: Label) -> TreeNode {
    TreeNode {
        id,
        label,
        matches: Vec::new(),
        detail: None,
        icon: None,
        expandable: false,
        expanded: false,
        busy: false,
        path: None,
        check: None,
    }
}

fn words(key: &str) -> Label {
    Label::Message(Message::new(key))
}

/// The metrics that a gate of the new code usually has, in words; another one is its name.
fn metric(name: &str) -> Label {
    let key = match name {
        "new_coverage" => "sonar.metrics.new-coverage",
        "coverage" => "sonar.metrics.coverage",
        "new_duplicated_lines_density" => "sonar.metrics.new-duplication",
        "duplicated_lines_density" => "sonar.metrics.duplication",
        "new_violations" => "sonar.metrics.new-issues",
        "new_security_hotspots_reviewed" => "sonar.metrics.new-hotspots-reviewed",
        "new_reliability_rating" => "sonar.metrics.new-reliability",
        "new_security_rating" => "sonar.metrics.new-security",
        "new_maintainability_rating" => "sonar.metrics.new-maintainability",
        name => return Label::Data(name.replace('_', " ")),
    };
    words(key)
}

/// A value of a metric: a rating is a letter, a share has no more than a digit after the point.
fn value(metric: &str, value: &str) -> String {
    let number = value.parse::<f64>().ok();
    match number {
        Some(rating) if metric.ends_with("_rating") => match rating as u8 {
            1 => "A".into(),
            2 => "B".into(),
            3 => "C".into(),
            4 => "D".into(),
            _ => "E".into(),
        },
        Some(share) if metric.ends_with("coverage") || metric.ends_with("_density") => {
            let rounded = format!("{share:.1}");
            format!("{}%", rounded.strip_suffix(".0").unwrap_or(&rounded))
        }
        _ => value.to_owned(),
    }
}

fn of_the_report(report: &Report) -> TreeNode {
    let key = &report.project.key;
    let (state, icon) = match report.gate.is_passed {
        Some(true) => ("sonar.gate-passed", None),
        Some(false) => ("sonar.gate-failed", Some(Icon::Severity(Severity::Error))),
        None => ("sonar.no-gate", None),
    };
    let of = match &report.analysis.of {
        Of::Request(number) => format!("PR {number}"),
        Of::Branch(name) | Of::Main(name) => name.clone(),
    };
    let day = report.analysis.date.as_deref();
    let day = day.and_then(|date| date.get(..10)).map(str::to_owned);
    let detail = [Some(of), Some(key.clone()), day];
    let has_conditions = !report.gate.failed.is_empty();
    TreeNode {
        detail: Some(detail.into_iter().flatten().collect::<Vec<_>>().join(" · ")),
        icon,
        expandable: has_conditions,
        expanded: has_conditions,
        ..node(format!("{REPORT}{key}"), words(state))
    }
}

/// How an issue is called beside its rule.
fn level(issue: &Issue) -> &'static str {
    match (issue.kind, issue.level) {
        (Kind::Hotspot, _) => "review",
        (_, 0) => "blocker",
        (_, 1) => "high",
        (_, 2) => "medium",
        (_, 3) => "low",
        _ => "info",
    }
}

fn of_the_issue(issue: &Issue, line: Option<u32>) -> TreeNode {
    let icon = match (issue.kind, issue.level) {
        (Kind::Hotspot, _) | (_, 4..) => Severity::Information,
        (_, 0 | 1) => Severity::Error,
        _ => Severity::Warning,
    };
    let rule = issue.rule.rsplit(':').next().unwrap_or_default();
    // Without a place in the text of now it is told where it was.
    let line = line.or(issue.spot.map(|spot| spot.first));
    let line = line
        .map(|line| format!("{} · ", line + 1))
        .unwrap_or_default();
    TreeNode {
        detail: Some(format!("{line}{rule} · {}", level(issue))),
        icon: Some(Icon::Severity(icon)),
        ..node(id_of(issue), Label::Data(issue.message.clone()))
    }
}

/// The issues of the files, or the places to review, by the paths in the repository.
fn by_files(reports: &[Report]) -> BTreeMap<String, Vec<&Issue>> {
    let mut files: BTreeMap<String, Vec<&Issue>> = BTreeMap::new();
    for report in reports {
        let issues = report.issues.iter();
        for issue in issues.filter(|issue| issue.kind != Kind::Hotspot) {
            let path = report.in_repository(issue);
            files.entry(path).or_default().push(issue);
        }
    }
    files
}

fn places_to_review(report: &Report) -> impl Iterator<Item = &Issue> {
    let issues = report.issues.iter();
    issues.filter(|issue| issue.kind == Kind::Hotspot)
}

impl Git {
    pub(super) fn window_of_sonar_changed(&self) {
        // A window that is hidden asks when it is shown.
        let _ = self.host.tool_windows.refresh(WINDOW.into(), None);
    }

    /// Where an issue is in the text of now.
    fn line_of(&self, issue: &Issue) -> Option<u32> {
        let state = self.sonar().state();
        let mut files = state.placed.values();
        files.find_map(|lines| lines.get(&issue.key).copied())
    }

    fn nodes_of_sonar(&self, parent: Option<&str>) -> Vec<TreeNode> {
        let reports = match self.sonar().known() {
            Known::Reports(reports) => reports,
            Known::Nothing | Known::Reading => {
                let mut reading = node("reading".into(), words("sonar.reading"));
                reading.busy = true;
                return vec![reading];
            }
            Known::NoAccount => {
                return vec![node(LOG_IN_NODE.into(), words("sonar.no-account"))];
            }
            Known::NoProject => {
                return vec![node(CHOOSE_NODE.into(), words("sonar.no-project"))];
            }
            Known::Failed(trouble) => {
                let mut failed = node(RETRY_NODE.into(), Label::Message(said(&trouble)));
                failed.icon = Some(Icon::Severity(Severity::Error));
                return vec![failed];
            }
        };
        let row = |issue: &&Issue| of_the_issue(issue, self.line_of(issue));
        match parent {
            None => self.top_of_sonar(&reports),
            Some(id) => {
                if let Some(path) = id.strip_prefix(FILE) {
                    let files = by_files(&reports);
                    let issues = files.get(path).map(Vec::as_slice).unwrap_or_default();
                    return issues.iter().map(row).collect();
                }
                let Some(report) = reports.iter().find(|report| is_of(id, report)) else {
                    return Vec::new();
                };
                if id.starts_with(REVIEW) {
                    return places_to_review(report).map(|issue| row(&issue)).collect();
                }
                let conditions = report.gate.failed.iter().map(|condition| {
                    let sign = if condition.is_at_least { '<' } else { '>' };
                    let name = condition.metric.as_str();
                    let id = format!("{CONDITION}{} {name}", report.project.key);
                    let (actual, wanted) = (&condition.actual, &condition.wanted);
                    TreeNode {
                        detail: Some(format!(
                            "{} {sign} {}",
                            value(name, actual),
                            value(name, wanted)
                        )),
                        ..node(id, metric(name))
                    }
                });
                conditions.collect()
            }
        }
    }

    fn top_of_sonar(&self, reports: &[Report]) -> Vec<TreeNode> {
        let mut nodes: Vec<TreeNode> = reports.iter().map(of_the_report).collect();
        // The branch of the person was not analysed: what stands here is of the main one.
        let is_of_another = |report: &Report| match &report.analysis.of {
            Of::Main(name) => self.branch_of_sonar().is_some_and(|branch| branch != *name),
            _ => false,
        };
        if reports.iter().any(is_of_another) {
            nodes.push(node("another".into(), words("sonar.not-analysed")));
        }
        let location = self.location();
        for (path, issues) in by_files(reports) {
            let in_project = location.as_ref().and_then(|it| it.in_project(&path));
            nodes.push(TreeNode {
                detail: Some(issues.len().to_string()),
                icon: Some(Icon::File(path.clone())),
                expandable: true,
                path: in_project,
                ..node(format!("{FILE}{path}"), Label::Data(path))
            });
        }
        for report in reports {
            let count = places_to_review(report).count();
            if count == 0 {
                continue;
            }
            nodes.push(TreeNode {
                detail: Some(count.to_string()),
                icon: Some(Icon::Action(ActionIcon::Locked)),
                expandable: true,
                ..node(
                    format!("{REVIEW}{}", report.project.key),
                    words("sonar.to-review"),
                )
            });
        }
        let known: usize = reports.iter().map(|report| report.issues.len()).sum();
        let total: usize = reports.iter().map(|report| report.total).sum();
        if known == 0 {
            nodes.push(node("nothing".into(), words("sonar.nothing")));
        } else if total > known {
            let more = Message::new("sonar.more").with("count", (total - known).to_string());
            nodes.push(node("more".into(), Label::Message(more)));
        }
        nodes
    }

    /// Opens the line of an issue, or does what a node is about.
    fn go_from_sonar(&self, id: &str) -> Result<(), ApiError> {
        let run = |command: &str| self.host.commands.execute(command.into(), Vec::new());
        match id {
            LOG_IN_NODE => return run(LOG_IN),
            CHOOSE_NODE => return run(CHOOSE),
            RETRY_NODE => return run(REFRESH),
            _ => {}
        }
        let Known::Reports(reports) = self.sonar().known() else {
            return Ok(());
        };
        let found = reports.iter().find_map(|report| {
            let mut issues = report.issues.iter();
            let issue = issues.find(|issue| id_of(issue) == id)?;
            Some((report.in_repository(issue), issue))
        });
        let Some((name, issue)) = found else {
            return Ok(());
        };
        let path = self.location().and_then(|it| it.in_project(&name));
        let Some(path) = path else {
            return Ok(());
        };
        let line = self.line_of(issue);
        let line = line
            .or(issue.spot.map(|spot| spot.first))
            .unwrap_or_default();
        let place = [("line", i64::from(line)), ("character", 0)];
        let place = place.map(|(name, value)| Argument::new(name, value));
        let mut arguments = vec![Argument::new("path", path)];
        arguments.extend(place);
        self.host.commands.execute(OPEN_FILE.into(), arguments)
    }

    fn no_such_window(&self, window: &str) -> ApiError {
        crate::actions::unexpected(&format!("tool window {window}"))
    }
}

impl ToolWindowHandler for Git {
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            if window != WINDOW {
                return Err(self.no_such_window(&window));
            }
            // Shown for the first time: the server is asked now.
            if parent.is_none() && self.sonar().known() == Known::Nothing {
                self.look_at_sonar(true);
            }
            Ok(self.nodes_of_sonar(parent.as_deref()))
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move { Err(self.no_such_window(&window)) })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move { Err(self.no_such_window(&window)) })
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(async move { Err(self.no_such_window(&window)) })
    }

    fn form(&self, window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(async move { Err(self.no_such_window(&window)) })
    }

    fn event(&self, window: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ToolWindowEvent::Activated(id) if window == WINDOW => self.go_from_sonar(&id),
                _ => Ok(()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L30: the values of a gate as a person reads them.
    #[test]
    fn l30_the_values_of_the_quality_gate() {
        for (metric, given, expected) in [
            ("new_coverage", "61.23456", "61.2%"),
            ("new_coverage", "80", "80%"),
            ("new_duplicated_lines_density", "3.0", "3%"),
            ("new_reliability_rating", "3", "C"),
            ("new_violations", "4", "4"),
            ("coverage", "", ""),
        ] {
            assert_eq!(value(metric, given), expected, "{metric} {given}");
        }
        assert_eq!(metric("sqale_index"), Label::Data("sqale index".into()));
    }
}
