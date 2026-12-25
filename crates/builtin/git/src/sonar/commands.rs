//! The commands of SonarQube (L30, docs/decisions/0209): the way in and out, the window, which project of the server it is,
//! the pages of an issue and of a rule in the browser. Only a person logs in and chooses the project.

use webcyclone_plugin_api::{
    background::BackgroundTask,
    commands::{Argument, Command, Parameter},
    dialogs::TextPrompt,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    languages::LanguageProvider,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    native_views::EditorView,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    storage::Store,
    texts::{Label, Message},
    tool_windows::{ContentKind, Dock, ToolWindow, WindowAction},
    values::{Value, ValueKind},
};

use super::{CHOSEN, Issue, Kind, Known, Of, Report};
use crate::{
    Git,
    review::{said, server::escaped},
};

/// Whose the issues in the editor are.
pub const PROVIDER: &str = "git.sonar";
/// Reads the server, or places the issues anew.
pub(crate) const TASK: &str = "git.read-sonar";
/// The tab of the login: the `editor-view` and its factory; its only tab has an empty key.
pub const LOGIN: &str = "git.sonar-login";
pub const WINDOW: &str = "git.sonarqube";
pub const TOGGLE: &str = "git.sonar-toggle";
pub const LOG_IN: &str = "git.sonar-log-in";
pub const LOG_OUT: &str = "git.sonar-log-out";
pub const REFRESH: &str = "git.sonar-refresh";
/// Shows the issues of the new code only, or all of them again.
pub const ONLY_NEW: &str = "git.sonar-only-new";
pub const CHOOSE: &str = "git.sonar-choose-project";
pub const SEARCH: &str = "git.sonar-search-projects";
const SEARCH_BY: &str = "git.sonar-search-projects-by";
const SEARCH_PROMPT: &str = "git.sonar-search-words";
pub const TAKE: &str = "git.sonar-take-project";
pub const BROWSE: &str = "git.sonar-browse";
pub const RULE: &str = "git.sonar-rule";

/// The arguments.
const ELEMENT: &str = "element";
const TEXT: &str = "text";
const KEY: &str = "key";

const IN_THE_WINDOW: &str = "tool-window == git.sonarqube";

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>, parameters: &[&str]| {
        let parameters = parameters.iter().map(|name| Parameter {
            name: (*name).into(),
            kind: ValueKind::Text,
            required: false,
        });
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters: parameters.collect(),
        })
    };
    let there = Some(IN_THE_WINDOW);
    let item = |command: &str, order| {
        Contribution::from(MenuItem {
            command: command.into(),
            menu: Menu::ToolWindow(WINDOW.into()),
            group: 10,
            order,
        })
    };
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    vec![
        ToolWindow {
            id: WINDOW.into(),
            title_key: "sonar.title".into(),
            location: Dock::Bottom,
            icon: Some(Icon::Action(ActionIcon::Locate)),
            toggle_command: TOGGLE.into(),
            content: ContentKind::Tree,
            open_at_start: false,
            actions: vec![
                action(REFRESH, ActionIcon::Refresh),
                action(ONLY_NEW, ActionIcon::Tag),
                action(CHOOSE, ActionIcon::Settings),
            ],
        }
        .into(),
        LanguageProvider {
            id: PROVIDER.into(),
            // Of every language: the issues are at lines.
            languages: Vec::new(),
            features: Vec::new(),
            completion_triggers: Vec::new(),
            signature_triggers: Vec::new(),
        }
        .into(),
        BackgroundTask {
            id: TASK.into(),
            at_start: false,
        }
        .into(),
        EditorView { id: LOGIN.into() }.into(),
        command(TOGGLE, "commands.sonar-toggle", None, &[]),
        command(LOG_IN, "commands.sonar-log-in", None, &[]),
        command(LOG_OUT, "commands.sonar-log-out", None, &[]),
        command(REFRESH, "commands.sonar-refresh", None, &[]),
        command(ONLY_NEW, "commands.sonar-only-new", None, &[]),
        command(CHOOSE, "commands.sonar-choose-project", None, &[]),
        command(SEARCH, "commands.sonar-search-projects", None, &[]),
        command(SEARCH_BY, "commands.sonar-search-projects", None, &[TEXT]),
        command(TAKE, "commands.sonar-take-project", None, &[KEY]),
        command(BROWSE, "commands.sonar-browse", there, &[ELEMENT]),
        command(RULE, "commands.sonar-rule", there, &[ELEMENT]),
        PickList {
            id: CHOOSE.into(),
            title_key: "sonar.choose".into(),
            placeholder_key: None,
        }
        .into(),
        TextPrompt {
            id: SEARCH_PROMPT.into(),
            title_key: "sonar.search".into(),
            placeholder_key: Some("sonar.search-placeholder".into()),
            command: SEARCH_BY.into(),
        }
        .into(),
        item(BROWSE, 10),
        item(RULE, 20),
    ]
}

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

/// The page of an analysis, or of an issue of it.
fn page(server: &str, report: &Report, issue: Option<&Issue>) -> String {
    let key = escaped(&report.project.key);
    let of = match &report.analysis.of {
        Of::Request(number) => format!("&pullRequest={}", escaped(number)),
        Of::Branch(name) => format!("&branch={}", escaped(name)),
        Of::Main(_) => String::new(),
    };
    match issue {
        None => format!("{server}/dashboard?id={key}{of}"),
        Some(issue) if issue.kind == Kind::Hotspot => {
            let own = escaped(&issue.key);
            format!("{server}/security_hotspots?id={key}{of}&hotspots={own}")
        }
        Some(issue) => {
            let own = escaped(&issue.key);
            format!("{server}/project/issues?id={key}{of}&issues={own}&open={own}")
        }
    }
}

fn page_of_the_rule(server: &str, rule: &str) -> String {
    let rule = escaped(rule);
    format!("{server}/coding_rules?open={rule}&rule_key={rule}")
}

fn row(label: Label, detail: Option<String>, command: &str, key: Option<&str>) -> PickItem {
    let key = key.map(|key| Argument::new(KEY, key));
    PickItem {
        label,
        detail,
        icon: None,
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments: key.into_iter().collect(),
        },
    }
}

impl Git {
    /// Runs a command of SonarQube; `None` when it is not one.
    pub(crate) async fn sonar_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let needs_an_account = [REFRESH, CHOOSE, SEARCH, SEARCH_BY];
        let command = match needs_an_account.contains(&command) && self.sonar().account().is_none()
        {
            true => LOG_IN,
            false => command,
        };
        let element = || text(arguments, ELEMENT).unwrap_or_default();
        let host = &self.host;
        Some(match command {
            TOGGLE => host.tool_windows.toggle(WINDOW.into()),
            LOG_IN => host.native_views.open(LOGIN.into(), String::new(), true),
            LOG_OUT => {
                let done = self.sonar().log_out().await;
                self.look_at_sonar(true);
                done
            }
            REFRESH => {
                self.look_at_sonar(true);
                Ok(())
            }
            ONLY_NEW => {
                {
                    let state = &mut *self.sonar().state();
                    state.only_new = !state.only_new;
                }
                self.look_at_sonar(true);
                Ok(())
            }
            CHOOSE => host
                .pick_lists
                .show(CHOOSE.into(), None, PickAnchor::Center),
            SEARCH => {
                let prompt = SEARCH_PROMPT.into();
                host.dialogs
                    .ask_text(prompt, String::new(), None, Vec::new())
            }
            SEARCH_BY => {
                let words = text(arguments, TEXT).filter(|words| !words.trim().is_empty());
                host.pick_lists
                    .show(CHOOSE.into(), words, PickAnchor::Center)
            }
            TAKE => {
                // Without a key the files of the project say it again.
                let key = text(arguments, KEY);
                let kept = host.storage.set(Store::Project, CHOSEN.into(), key);
                self.look_at_sonar(true);
                kept
            }
            BROWSE | RULE => {
                let page = self.page_of(&element(), command == RULE);
                match page {
                    Some(page) => host.system.open_url(page).await,
                    None => Ok(()),
                }
            }
            _ => return None,
        })
    }

    /// The page in the browser of a node of the window.
    fn page_of(&self, element: &str, is_of_the_rule: bool) -> Option<String> {
        let server = self.sonar().account()?.address;
        let Known::Reports(reports) = self.sonar().known() else {
            return None;
        };
        let issues = reports
            .iter()
            .flat_map(|report| report.issues.iter().map(move |issue| (report, issue)));
        let mut issues = issues.map(|(report, issue)| (super::window::id_of(issue), report, issue));
        if let Some((_, report, issue)) = issues.find(|(id, ..)| id == element) {
            return Some(match is_of_the_rule {
                true => page_of_the_rule(&server, &issue.rule),
                false => page(&server, report, Some(issue)),
            });
        }
        let is_of = |report: &&Report| super::window::is_of(element, report);
        let report = reports.iter().find(is_of).or(reports.first())?;
        (!is_of_the_rule).then(|| page(&server, report, None))
    }

    /// The items of the list of the projects; `None` for another list.
    pub(crate) async fn sonar_items(
        &self,
        list: &str,
        context: Option<&str>,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        if list != CHOOSE {
            return None;
        }
        let words = |key: &str| Label::Message(Message::new(key));
        let server = self.sonar().server().await;
        let found = match server {
            Ok(Some(server)) => server.projects(context.unwrap_or_default()).await,
            Ok(None) => Ok(Vec::new()),
            Err(trouble) => Err(trouble),
        };
        let mut items = match found {
            Ok(found) => {
                let rows = found.into_iter().map(|(key, name)| {
                    let detail = (key != name).then(|| key.clone());
                    row(Label::Data(name), detail, TAKE, Some(&key))
                });
                rows.collect()
            }
            Err(trouble) => vec![row(Label::Message(said(&trouble)), None, LOG_IN, None)],
        };
        let mut search = row(words("commands.sonar-search-projects"), None, SEARCH, None);
        search.pinned = true;
        items.push(search);
        if self.sonar().chosen().is_some() {
            let mut own = row(words("sonar.by-the-files"), None, TAKE, None);
            own.pinned = true;
            items.push(own);
        }
        Some(Ok(items))
    }

    pub(super) fn leave_the_login_of_sonar(&self) {
        let views = &self.host.native_views;
        // A tab that is not there is closed already.
        let _ = views.close(LOGIN.into(), String::new());
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{Analysis, Gate, Project},
        *,
    };

    /// L30: the pages of the server, whatever signs the names have.
    #[test]
    fn l30_the_pages_in_the_browser() {
        let issue = |kind| Issue {
            key: "AY-1".into(),
            rule: "typescript:S1".into(),
            path: "a.ts".into(),
            spot: None,
            message: String::new(),
            level: 1,
            kind,
        };
        let report = |of| Report {
            project: Project {
                key: "shop:api".into(),
                directory: String::new(),
            },
            analysis: Analysis {
                of,
                commit: None,
                date: None,
            },
            gate: Gate::default(),
            issues: Vec::new(),
            total: 0,
        };
        let server = "http://localhost:9000";
        let of_a_request = report(Of::Request("12".into()));
        assert_eq!(
            page(server, &of_a_request, None),
            "http://localhost:9000/dashboard?id=shop%3Aapi&pullRequest=12"
        );
        assert_eq!(
            page(server, &of_a_request, Some(&issue(Kind::Bug))),
            "http://localhost:9000/project/issues?id=shop%3Aapi&pullRequest=12&issues=AY-1&open=AY-1"
        );
        let of_a_branch = report(Of::Branch("card/pay".into()));
        assert_eq!(
            page(server, &of_a_branch, Some(&issue(Kind::Hotspot))),
            "http://localhost:9000/security_hotspots?id=shop%3Aapi&branch=card%2Fpay&hotspots=AY-1"
        );
        assert_eq!(
            page_of_the_rule(server, "typescript:S1"),
            "http://localhost:9000/coding_rules?open=typescript%3AS1&rule_key=typescript%3AS1"
        );
    }
}
